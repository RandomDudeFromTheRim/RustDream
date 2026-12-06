//! Admission and receive bounds adapted from voidcrew-engine's network limits.
//! These are operator policy, not additional BYOND protocol requirements.

use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct NetLimits {
    pub max_connections: usize,
    pub max_out_bytes: usize,
    pub max_preadmit: usize,
    pub max_preadmit_per_ip: usize,
    pub connects_per_window: usize,
    pub connect_window: Duration,
    pub tracked_ips: usize,
    pub preadmit_frame_bytes: usize,
    pub buffer_bytes: usize,
    pub total_buffer_bytes: usize,
    pub read_bytes_per_poll: usize,
    pub frames_per_poll: usize,
    pub accepts_per_poll: usize,
    pub max_active_transfers: usize,
    pub transfer_timeout: Duration,
    pub max_ids_per_message: usize,
    pub topics_per_tick: u32,
    pub mouse_per_tick: u32,
    pub list_requests_per_tick: u32,
    pub world_args_per_tick: u32,
    pub stat_tabs_per_tick: u32,
    pub commands_per_tick: u32,
    pub limit_loopback: bool,
}

impl Default for NetLimits {
    fn default() -> Self {
        Self {
            max_connections: 512,
            max_out_bytes: 8 * 1024 * 1024,
            max_preadmit: 64,
            max_preadmit_per_ip: 16,
            connects_per_window: 32,
            connect_window: Duration::from_secs(10),
            tracked_ips: 4096,
            preadmit_frame_bytes: 4096,
            buffer_bytes: super::frame::K_MAX_EXT_PAYLOAD + 12,
            total_buffer_bytes: 64 * 1024 * 1024,
            read_bytes_per_poll: 256 * 1024,
            frames_per_poll: 64,
            accepts_per_poll: 64,
            max_active_transfers: 64,
            transfer_timeout: Duration::from_secs(60),
            max_ids_per_message: 4096,
            topics_per_tick: 32,
            mouse_per_tick: 64,
            list_requests_per_tick: 16,
            world_args_per_tick: 1,
            stat_tabs_per_tick: 4,
            commands_per_tick: 64,
            limit_loopback: false,
        }
    }
}

impl NetLimits {
    pub fn from_args(args: &[String]) -> Result<Self, String> {
        let mut limits = Self::default();
        for (flag, value) in [
            ("--net-max-connections", &mut limits.max_connections),
            ("--net-max-out-bytes", &mut limits.max_out_bytes),
            ("--net-max-preadmit", &mut limits.max_preadmit),
            ("--net-max-preadmit-per-ip", &mut limits.max_preadmit_per_ip),
            ("--net-connects-per-window", &mut limits.connects_per_window),
            ("--net-tracked-ips", &mut limits.tracked_ips),
            (
                "--net-preadmit-frame-bytes",
                &mut limits.preadmit_frame_bytes,
            ),
            ("--net-buffer-bytes", &mut limits.buffer_bytes),
            ("--net-total-buffer-bytes", &mut limits.total_buffer_bytes),
            ("--net-read-bytes-per-poll", &mut limits.read_bytes_per_poll),
            ("--net-frames-per-poll", &mut limits.frames_per_poll),
            ("--net-accepts-per-poll", &mut limits.accepts_per_poll),
            ("--net-max-active-transfers", &mut limits.max_active_transfers),
            ("--net-max-ids-per-message", &mut limits.max_ids_per_message),
        ] {
            if let Some(at) = args.iter().position(|arg| arg == flag) {
                *value = args
                    .get(at + 1)
                    .and_then(|v| v.parse().ok())
                    .filter(|&v| v > 0)
                    .ok_or_else(|| format!("{flag} requires a positive integer"))?;
            }
        }
        for (flag, value) in [
            ("--net-topics-per-tick", &mut limits.topics_per_tick),
            ("--net-mouse-per-tick", &mut limits.mouse_per_tick),
            ("--net-list-requests-per-tick", &mut limits.list_requests_per_tick),
            ("--net-world-args-per-tick", &mut limits.world_args_per_tick),
            ("--net-stat-tabs-per-tick", &mut limits.stat_tabs_per_tick),
            ("--net-commands-per-tick", &mut limits.commands_per_tick),
        ] {
            if let Some(at) = args.iter().position(|arg| arg == flag) {
                *value = args
                    .get(at + 1)
                    .and_then(|v| v.parse().ok())
                    .filter(|&v| v > 0)
                    .ok_or_else(|| format!("{flag} requires a positive integer"))?;
            }
        }
        for (flag, target) in [
            ("--net-connect-window-seconds", &mut limits.connect_window),
            ("--net-transfer-timeout-secs", &mut limits.transfer_timeout),
        ] {
            if let Some(at) = args.iter().position(|arg| arg == flag) {
                let seconds = args
                    .get(at + 1)
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|&v| v > 0)
                    .ok_or_else(|| format!("{flag} requires a positive integer"))?;
                *target = Duration::from_secs(seconds);
            }
        }
        if limits.buffer_bytes <= 12 || limits.total_buffer_bytes <= 12 {
            return Err("receive buffer limits must exceed the 12-byte frame prefix/header".into());
        }
        limits.limit_loopback = args.iter().any(|arg| arg == "--net-limit-loopback");
        Ok(limits)
    }
}

pub(super) fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        _ => ip,
    }
}

pub(super) struct Admission {
    limits: NetLimits,
    hits: HashMap<IpAddr, VecDeque<Instant>>,
    sweep: Option<Instant>,
    last_log: Option<Instant>,
    suppressed: u64,
}

impl Admission {
    pub(super) fn new(limits: NetLimits) -> Self {
        Self {
            limits,
            hits: HashMap::new(),
            sweep: None,
            last_log: None,
            suppressed: 0,
        }
    }

    pub(super) fn check(
        &mut self,
        ip: IpAddr,
        total: usize,
        pre: usize,
        same_ip: usize,
        now: Instant,
    ) -> Result<(), &'static str> {
        if total >= self.limits.max_connections {
            return Err("connection capacity");
        }
        if pre >= self.limits.max_preadmit {
            return Err("pre-admission capacity");
        }
        let ip = normalize_ip(ip);
        if ip.is_loopback() && !self.limits.limit_loopback {
            return Ok(());
        }
        if same_ip >= self.limits.max_preadmit_per_ip {
            return Err("address pre-admission capacity");
        }
        if self
            .sweep
            .is_none_or(|last| now.saturating_duration_since(last) >= self.limits.connect_window)
        {
            let window = self.limits.connect_window;
            self.hits.retain(|_, hits| {
                while hits
                    .front()
                    .is_some_and(|&at| now.saturating_duration_since(at) >= window)
                {
                    hits.pop_front();
                }
                !hits.is_empty()
            });
            self.sweep = Some(now);
        }
        if !self.hits.contains_key(&ip) && self.hits.len() >= self.limits.tracked_ips {
            return Err("address tracking capacity");
        }
        let hits = self.hits.entry(ip).or_default();
        while hits
            .front()
            .is_some_and(|&at| now.saturating_duration_since(at) >= self.limits.connect_window)
        {
            hits.pop_front();
        }
        if hits.len() >= self.limits.connects_per_window {
            return Err("address connection rate");
        }
        hits.push_back(now);
        Ok(())
    }

    pub(super) fn log_due(&mut self, now: Instant) -> Option<u64> {
        if self
            .last_log
            .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_secs(60))
        {
            self.last_log = Some(now);
            Some(std::mem::take(&mut self.suppressed))
        } else {
            self.suppressed = self.suppressed.saturating_add(1);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_addresses_share_rate_history_and_expire() {
        let now = Instant::now();
        let mut gate = Admission::new(NetLimits {
            connects_per_window: 1,
            ..NetLimits::default()
        });
        assert!(
            gate.check("192.0.2.1".parse().unwrap(), 0, 0, 0, now)
                .is_ok()
        );
        assert!(
            gate.check("::ffff:192.0.2.1".parse().unwrap(), 0, 0, 0, now)
                .is_err()
        );
        assert!(
            gate.check(
                "192.0.2.1".parse().unwrap(),
                0,
                0,
                0,
                now + Duration::from_secs(10)
            )
            .is_ok()
        );
    }

    #[test]
    fn rotating_addresses_do_not_evict_unexpired_history() {
        let now = Instant::now();
        let mut gate = Admission::new(NetLimits {
            tracked_ips: 2,
            connects_per_window: 1,
            ..NetLimits::default()
        });
        for ip in ["192.0.2.1", "192.0.2.2"] {
            assert!(gate.check(ip.parse().unwrap(), 0, 0, 0, now).is_ok());
        }
        assert!(
            gate.check("192.0.2.3".parse().unwrap(), 0, 0, 0, now)
                .is_err()
        );
        assert!(
            gate.check("192.0.2.1".parse().unwrap(), 0, 0, 0, now)
                .is_err()
        );
        assert_eq!(gate.hits.len(), 2);
    }

    #[test]
    fn loopback_bypass_keeps_global_caps() {
        let mut gate = Admission::new(NetLimits::default());
        let now = Instant::now();
        let ip = "::ffff:127.0.0.1".parse().unwrap();
        assert!(gate.check(ip, 1, 1, 100, now).is_ok());
        assert!(gate.check(ip, 512, 1, 1, now).is_err());
        assert!(gate.check(ip, 1, 64, 1, now).is_err());
    }

    #[test]
    fn invalid_limit_arguments_fail_explicitly() {
        for args in [
            vec!["--net-max-connections"],
            vec!["--net-max-connections", "0"],
            vec!["--net-frames-per-poll", "--auto"],
            vec!["--net-max-active-transfers", "0"],
            vec!["--net-transfer-timeout-secs", "0"],
            vec!["--net-max-ids-per-message"],
        ] {
            assert!(
                NetLimits::from_args(&args.into_iter().map(str::to_owned).collect::<Vec<_>>())
                    .is_err()
            );
        }
    }

    #[test]
    fn transfer_and_id_limits_parse_cli_flags() {
        let args: Vec<String> = [
            "--net-max-active-transfers",
            "12",
            "--net-transfer-timeout-secs",
            "15",
            "--net-max-ids-per-message",
            "1024",
            "--net-topics-per-tick",
            "8",
            "--net-mouse-per-tick",
            "12",
            "--net-list-requests-per-tick",
            "6",
            "--net-world-args-per-tick",
            "2",
            "--net-stat-tabs-per-tick",
            "3",
            "--net-commands-per-tick",
            "16",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let limits = NetLimits::from_args(&args).unwrap();
        assert_eq!(limits.max_active_transfers, 12);
        assert_eq!(limits.transfer_timeout, Duration::from_secs(15));
        assert_eq!(limits.max_ids_per_message, 1024);
        assert_eq!(limits.topics_per_tick, 8);
        assert_eq!(limits.mouse_per_tick, 12);
        assert_eq!(limits.list_requests_per_tick, 6);
        assert_eq!(limits.world_args_per_tick, 2);
        assert_eq!(limits.stat_tabs_per_tick, 3);
        assert_eq!(limits.commands_per_tick, 16);
    }
}
