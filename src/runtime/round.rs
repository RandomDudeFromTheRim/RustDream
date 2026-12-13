use super::state::*;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
fn private_resident_bytes() -> Option<u64> {
    let report = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    let kib = |key| report.lines().find_map(|line| {
        line.strip_prefix(key)?.split_whitespace().next()?.parse::<u64>().ok()
    });
    let total = kib("Private_Clean:")? + kib("Private_Dirty:")? + kib("Private_Hugetlb:").unwrap_or(0);
    Some(total * 1024)
}

#[cfg(not(target_os = "linux"))]
fn private_resident_bytes() -> Option<u64> {
    None
}

fn soak_sample(vm: &Vm<'_>, start: Instant, samples: &mut Vec<u64>, overruns: u64) {
    samples.sort_unstable();
    let percentile = |q: usize| {
        let rank = (samples.len() * q).div_ceil(100);
        rank.checked_sub(1).map(|i| samples[i])
    };
    let (rss, private, _) = super::progress::process_memory();
    println!("ROUND soak_sample {}", serde_json::json!({
        "wall_ms": start.elapsed().as_millis() as u64,
        "tick": vm.now.get(), "world_ds": vm.world.time.get(),
        "rss_bytes": rss, "private_bytes": private,
        "private_resident_bytes": private_resident_bytes(),
        "runtime_errors_capped": vm.err_log.borrow().len(),
        "ticks_in_window": samples.len(), "p95_tick_us": percentile(95), "p99_tick_us": percentile(99),
        "overruns_in_window": overruns,
    }));
    samples.clear();
}


impl Vm<'_> {
    /// Exercise the game's own lobby-to-playing transition without a client.
    pub(crate) fn headless_round(&self, timeout: u64, simulate: u64, soak: Option<Duration>) -> Result<(), String> {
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
        let debug = field("Debug2")?;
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
        for _ in 0..timeout {
            self.drain();
            self.world_tick();
            // GAME_STATE_PLAYING and setup_done are both written by ticker.setup().
            if read_state() == (3.0, true) {
                println!(
                    "ROUND playing tick={} ticks_to_playing={}",
                    self.now.get(),
                    self.now.get() - start
                );
                if let Some(duration) = soak {
                    let start = Instant::now();
                    let deadline = start + duration;
                    let first_tick = self.now.get();
                    let mut sample_at = start + Duration::from_secs(30);
                    let mut samples = Vec::new();
                    let mut overruns = 0;
                    soak_sample(self, start, &mut samples, overruns);
                    while Instant::now() < deadline {
                        let tick_start = Instant::now();
                        let period = Duration::from_secs_f64(
                            (f64::from(self.world.tick_lag.get()) / 10.0).max(0.001),
                        );
                        self.advance_tick();
                        self.drain();
                        self.world_tick();
                        if read_state() != (3.0, true) || self.reboot_pending() {
                            return Err(format!("round ended or restarted at tick {}", self.now.get()));
                        }
                        let active = tick_start.elapsed();
                        samples.push(active.as_micros() as u64);
                        overruns += u64::from(active > period);
                        let now = Instant::now();
                        if now >= sample_at && deadline.saturating_duration_since(now) >= Duration::from_secs(1) {
                            soak_sample(self, start, &mut samples, overruns);
                            sample_at = now + Duration::from_secs(30);
                            overruns = 0;
                        }
                        let next_tick = (tick_start + period).min(deadline);
                        if let Some(wait) = next_tick.checked_duration_since(Instant::now()) {
                            std::thread::sleep(wait);
                        }
                    }
                    soak_sample(self, start, &mut samples, overruns);
                    println!("ROUND soak_complete {}", serde_json::json!({
                        "elapsed_ms": start.elapsed().as_millis() as u64,
                        "first_tick": first_tick, "final_tick": self.now.get(),
                    }));
                    return Ok(());
                }
                for _ in 0..simulate {
                    self.advance_tick();
                    self.drain();
                    self.world_tick();
                    if read_state() != (3.0, true) {
                        return Err(format!(
                            "ticker left playing state at tick {}: {:?}",
                            self.now.get(),
                            read_state()
                        ));
                    }
                }
                println!(
                    "ROUND simulated_ticks={simulate} final_tick={}",
                    self.now.get()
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
