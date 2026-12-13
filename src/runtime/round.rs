use super::state::*;
use crate::slow_tick::{self, Stage, Tick};
use std::time::Instant;

impl Vm<'_> {
    /// Exercise the game's own lobby-to-playing transition without a client.
    pub(crate) fn headless_round(&self, timeout: u64, simulate: u64, debug_field: &str) -> Result<(), String> {
        let global = |name: &str| {
            let values = self.globals.borrow();
            self.var_names
                .iter()
                .enumerate()
                .find_map(|(slot, &id)| {
                    let value = values.get(slot).copied()?;
                    (value.tag == 0x29 && self.strings.get(id as usize).is_some_and(|s| s == name))
                        .then_some(value.data as usize)
                })
                .ok_or_else(|| format!("missing object global {name}"))
        };
        let field = |name: &str| {
            self.strings
                .iter()
                .position(|string| string == name)
                .map(|id| id as u32)
                .ok_or_else(|| format!("missing field {name}"))
        };

        let ticker = global("SSticker")?;
        let glob = global("GLOB")?;
        let state = field("current_state")?;
        let setup_done = field("setup_done")?;
        let immediately = field("start_immediately")?;
        let debug = field(debug_field)?;
        {
            let mut objects = self.objects.borrow_mut();
            objects.get_mut(glob).ok_or("missing GLOB object")?.fields.insert(debug, Val::num(1.0));
            objects.get_mut(ticker).ok_or("missing SSticker object")?.fields.insert(immediately, Val::num(1.0));
        }
        let read_state = || {
            let objects = self.objects.borrow();
            let Some(ticker) = objects.get(ticker) else { return (0.0, false) };
            let state = object_field_from(
                ticker,
                state,
                &self.class_defaults,
                self.class_tags_rc.as_slice(),
            ).unwrap_or_else(Val::null);
            let done = object_field_from(
                ticker,
                setup_done,
                &self.class_defaults,
                self.class_tags_rc.as_slice(),
            ).is_some_and(|v| v.truthy());
            (state.as_f32(), done)
        };
        println!(
            "ROUND requested tick={} state={:?}",
            self.now.get(),
            read_state()
        );
        self.begin_round_audit();
        let start = self.now.get();
        let setup = Instant::now();
        for _ in 0..timeout {
            self.drain();
            self.world_tick();
            // GAME_STATE_PLAYING and setup_done are both written by ticker.setup().
            if read_state() == (3.0, true) {
                println!(
                    "ROUND playing tick={} ticks_to_playing={} setup_seconds={:.6}",
                    self.now.get(),
                    self.now.get() - start,
                    setup.elapsed().as_secs_f64()
                );
                self.chaplain.report_checkpoint("playing");
                let slow_tick_threshold = slow_tick::threshold();
                let started = Instant::now();
                for _ in 0..simulate {
                    let mut timing = Tick::start(slow_tick_threshold);
                    self.advance_tick();
                    Tick::mark(&mut timing, Stage::Advance);
                    self.drain();
                    Tick::mark(&mut timing, Stage::Sleepers);
                    self.world_tick();
                    Tick::mark(&mut timing, Stage::World);
                    if read_state() != (3.0, true) {
                        return Err(format!(
                            "ticker left playing state at tick {}: {:?}",
                            self.now.get(),
                            read_state()
                        ));
                    }
                    Tick::mark(&mut timing, Stage::Bookkeeping);
                    if let Some(timing) = timing {
                        timing.finish("playing", self.now.get());
                    }
                }
                println!(
                    "ROUND simulated_ticks={simulate} final_tick={} active_seconds={:.6}",
                    self.now.get(),
                    started.elapsed().as_secs_f64()
                );
                return Ok(());
            }
            self.advance_tick();
        }
        Err(format!(
            "ticker did not complete setup by tick {}: {:?}",
            self.now.get(),
            read_state()
        ))
    }
}
