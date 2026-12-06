//! Per-link lossless head-of-line intake budgets and chunked ID batching.
//!
//! At most one admitted command frame is held at the head of a link when a
//! per-tick work budget or the client's command backlog is full. Later input
//! stays untouched in the frame reader and TCP receive buffer until the next
//! service opportunity, without closing or dropping valid traffic.

use super::*;

#[derive(Clone, Copy)]
enum Budget {
    Topic,
    Mouse,
    List,
    World,
    Stat,
    Command,
}

#[derive(Default)]
pub(super) struct Intake {
    used: [u32; 6],
    admitted_this_poll: [u32; 6],
    pending: Option<Pending>,
    command_room: Option<usize>,
}

struct Pending {
    typ: u16,
    body: Vec<u8>,
    budget: Option<Budget>,
}

impl Pending {
    fn new(typ: u16, body: Vec<u8>) -> Self {
        let budget = match typ {
            C2S_TOPIC => Some(Budget::Topic),
            C2S_INPUT => match body.first() {
                Some(0 | 2) => Some(Budget::Command),
                Some(3..=8) => Some(Budget::Mouse),
                _ => None,
            },
            C2S_INPUT_EXPAND
            | C2S_INPUT_RESOLVE
            | C2S_VERB_EXPAND
            | C2S_LIST_RESOLVE
            | C2S_VERB_REQUEST => Some(Budget::List),
            C2S_ATOM_ARG_RESOLVE => {
                let text = body
                    .get(4..)
                    .unwrap_or_default()
                    .split(|&b| b == 0)
                    .next()
                    .unwrap_or_default();
                if atom_arg_ref_from_text(&String::from_utf8_lossy(text)).is_some() {
                    Some(Budget::List)
                } else {
                    Some(Budget::World)
                }
            }
            C2S_WORLD_ARG_EXPAND => Some(Budget::World),
            C2S_STAT_TAB => Some(Budget::Stat),
            _ => None,
        };
        Self { typ, body, budget }
    }
}

impl Intake {
    pub(super) fn blocked(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn begin_poll(&mut self) {
        self.admitted_this_poll.fill(0);
    }

    pub(super) fn advance_tick_after_poll(&mut self) {
        // Carry over events already admitted by the poll that started this tick
        // so a burst straddling a tick boundary cannot admit 2x the budget.
        self.used = self.admitted_this_poll;
    }

    #[cfg(test)]
    pub(super) fn new_tick(&mut self) {
        self.begin_poll();
        self.advance_tick_after_poll();
    }

    fn take(&mut self, budget: Budget, limits: &crate::net::limits::NetLimits) -> bool {
        let max = match budget {
            Budget::Topic => limits.topics_per_tick,
            Budget::Mouse => limits.mouse_per_tick,
            Budget::List => limits.list_requests_per_tick,
            Budget::World => limits.world_args_per_tick,
            Budget::Stat => limits.stat_tabs_per_tick,
            Budget::Command => limits.commands_per_tick,
        };
        let used = &mut self.used[budget as usize];
        if *used >= max {
            return false;
        }
        if let Budget::Command = budget
            && let Some(room) = &mut self.command_room
        {
            if *room == 0 {
                return false;
            }
            *room -= 1;
        }
        *used += 1;
        self.admitted_this_poll[budget as usize] += 1;
        true
    }
}

impl Server {
    pub(crate) fn set_command_room(&mut self, waiting: &crate::commands::CommandQueue) {
        for link in &mut self.clients {
            link.intake.command_room = Some(waiting.remaining(link.conn_id));
        }
    }

    pub(crate) fn advance_tick_after_poll(&mut self) {
        for link in &mut self.clients {
            link.intake.advance_tick_after_poll();
        }
    }

    #[cfg(test)]
    pub(crate) fn new_tick(&mut self) {
        for link in &mut self.clients {
            link.intake.new_tick();
        }
    }

    pub(super) fn receive_command(
        &mut self,
        idx: usize,
        typ: u16,
        plain: Vec<u8>,
    ) -> Result<(), String> {
        debug_assert!(!self.clients[idx].intake.blocked());
        self.clients[idx].intake.pending = Some(Pending::new(typ, plain));
        self.service_pending(idx)
    }

    pub(super) fn service_pending(&mut self, idx: usize) -> Result<(), String> {
        let c = &mut self.clients[idx];
        let Some(frame) = c.intake.pending.take() else {
            return Ok(());
        };
        let limits = &self.config.limits;
        if let Some(budget) = frame.budget
            && !c.intake.take(budget, limits)
        {
            c.intake.pending = Some(frame);
            return Ok(());
        }
        self.on_command(idx, frame.typ, &frame.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::limits::NetLimits;
    use crate::net::server::tests::MockClient;

    #[test]
    fn topic_burst_is_held_losslessly_across_ticks_and_survives_eof() {
        let mut limits = NetLimits::default();
        limits.topics_per_tick = 2;
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;

        // Send 4 topics in one burst, then close write half (EOF).
        for i in 0..4 {
            let href = format!("?n={i}\0");
            client.send_raw(C2S_TOPIC, href.as_bytes());
        }
        client.stream.shutdown(std::net::Shutdown::Write).unwrap();

        server.poll(Duration::from_millis(50)).unwrap();
        let first: Vec<String> = server.take_topics().into_iter().map(|t| t.href).collect();
        assert_eq!(first, vec!["n=0", "n=1"]);
        assert_eq!(server.clients.len(), 1, "EOF must not drop buffered topics while blocked");
        assert!(server.take_closed_connections().is_empty());

        // Same tick: budget stays full, nothing dropped.
        server.poll(Duration::from_millis(10)).unwrap();
        assert!(server.take_topics().is_empty());
        assert_eq!(server.clients.len(), 1);

        // Next tick: remaining 2 topics drain, then the EOF link closes cleanly.
        server.new_tick();
        server.poll(Duration::from_millis(50)).unwrap();
        let second: Vec<String> = server.take_topics().into_iter().map(|t| t.href).collect();
        assert_eq!(second, vec!["n=2", "n=3"]);
        assert_eq!(server.clients.len(), 0);
        assert_eq!(server.take_closed_connections(), vec![conn]);
    }

    #[test]
    fn advance_tick_after_poll_prevents_double_burst_across_tick_boundary() {
        let mut limits = NetLimits::default();
        limits.topics_per_tick = 2;
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);

        for i in 0..4 {
            client.send_raw(C2S_TOPIC, format!("?k={i}\0").as_bytes());
        }
        // Poll admits 2 topics right before the tick boundary.
        server.poll(Duration::from_millis(50)).unwrap();
        assert_eq!(server.take_topics().len(), 2);
        // Rolling the tick carries those 2 admitted topics into the new tick's budget.
        server.advance_tick_after_poll();
        server.poll(Duration::from_millis(10)).unwrap();
        assert!(server.take_topics().is_empty(), "must not admit a second full burst on boundary");
        // The following tick opens a fresh budget and admits the remaining 2.
        server.advance_tick_after_poll();
        server.poll(Duration::from_millis(50)).unwrap();
        let rest: Vec<String> = server.take_topics().into_iter().map(|t| t.href).collect();
        assert_eq!(rest, vec!["k=2", "k=3"]);
    }
}
