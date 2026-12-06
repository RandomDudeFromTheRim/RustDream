use super::state::*;

impl Vm<'_> {
    /// Exercise the game's own lobby-to-playing transition without a client.
    pub(crate) fn headless_round(&self, timeout: u64, simulate: u64) -> Result<(), String> {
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
