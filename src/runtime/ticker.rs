//! The server tick's engine-side pieces: `world/Tick`, `world.cpu`/`map_cpu`,
//! the per-frame loop budget (`set background`, `world.loop_checks`), and the
//! checks dd.exe makes before it runs a verb a client sent.
//!
//! Proc settings come from the DMB proc header (pinned with dm.exe 516 output):
//! the flags byte, or the extended word when that byte has 0x80, carries
//! `proc_flags`. The `src` setting is two bytes: the range (`0xff` none given,
//! `0x7d` default view size, `0x7f` not a range) and the kind below. A verb
//! argument descriptor is four words: the `as` type mask, the `in` clause
//! (kind in the low byte, range in the high byte), the name, and an extra input
//! type (1 `command_text`, 2 `color`).

use super::state::*;

/// `set src` kinds in the proc header and the low byte of an argument's `in` clause.
pub(crate) mod src_kind {
    pub(crate) const DEFAULT: u8 = 0x00;
    pub(crate) const VIEW: u8 = 0x01;
    pub(crate) const OVIEW: u8 = 0x02;
    pub(crate) const USR_LOC: u8 = 0x03;
    pub(crate) const USR_GROUP: u8 = 0x04;
    pub(crate) const RANGE: u8 = 0x05;
    pub(crate) const ORANGE: u8 = 0x06;
    pub(crate) const USR_CONTENTS: u8 = 0x08;
    pub(crate) const WORLD: u8 = 0x10;
    pub(crate) const USR: u8 = 0x20;
    /// `in list(...)`: an expression proc the compiler generates.
    pub(crate) const LIST_EXPR: u8 = 0x40;
}

/// `as` type bits of a verb argument descriptor's first word.
#[allow(dead_code)] // the full bit set documents the DMB encoding
pub(crate) mod arg_type {
    pub(crate) const MOB: u32 = 0x01;
    pub(crate) const OBJ: u32 = 0x02;
    pub(crate) const TEXT: u32 = 0x04;
    pub(crate) const NUM: u32 = 0x08;
    pub(crate) const FILE: u32 = 0x10;
    pub(crate) const TURF: u32 = 0x20;
    pub(crate) const KEY: u32 = 0x40;
    pub(crate) const NULL: u32 = 0x80;
    pub(crate) const AREA: u32 = 0x100;
    pub(crate) const ICON: u32 = 0x200;
    pub(crate) const SOUND: u32 = 0x400;
    pub(crate) const MESSAGE: u32 = 0x800;
    pub(crate) const ANYTHING: u32 = 0x1000;
    pub(crate) const PASSWORD: u32 = 0x8000;
    /// Fourth descriptor word.
    pub(crate) const EXTRA_COMMAND_TEXT: u32 = 1;
    pub(crate) const EXTRA_COLOR: u32 = 2;
}

/// A source range clause: `set src in view(1)`, `arg as mob in oview()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RangeClause {
    pub(crate) kind: u8,
    /// `None` for the default (`view()`, the world's view size).
    pub(crate) distance: Option<u8>,
}

impl RangeClause {
    pub(crate) fn new(kind: u8, range: u8) -> Self {
        let distance = match range {
            0x7d | 0x7f | 0xff => None,
            n => Some(n),
        };
        Self { kind, distance }
    }
}

/// What a verb argument the client sent was, once its wire ref is resolved.
#[derive(Clone, Copy, Debug)]
pub(crate) enum SentArg {
    Text(Val),
    Number(f32),
    /// An atom (or null when the ref did not resolve).
    Atom(Val),
}

impl<'a> Vm<'a> {
    /// `world/Tick()`: runs after sleepers and queued commands, just before map
    /// information is sent. The tick never waits on it (it has `waitfor = 0`
    /// built in), so a sleep inside it just leaves its task queued.
    pub(crate) fn run_world_tick(&self) {
        let Some(proc) = self.world_proc("Tick") else { return };
        let saved = self.suspended.get();
        if let Err(error) = self.call(proc, Vec::new(), 0, WORLD) {
            eprintln!("[tick] /world/Tick error: {error}");
        }
        self.suspended.set(saved);
    }

    /// Store `world.cpu` and `world.map_cpu` for the tick period that just
    /// ended: the share of `period` spent running procs plus sending map data,
    /// and the map-sending share alone.
    pub(crate) fn record_tick_cpu(&self, busy: std::time::Duration, map: std::time::Duration, period: std::time::Duration) {
        let period = period.as_secs_f64().max(1e-6);
        self.world.cpu.set((busy.as_secs_f64() / period * 100.0) as f32);
        self.world.map_cpu.set((map.as_secs_f64() / period * 100.0) as f32);
    }

    /// One back-jump of a loop (`JmpLoop`, `JnzLoop`, `JzLoop`, `TRY_JMP`):
    /// count down the frame's loop budget. When it runs out a foreground proc
    /// prints dd.exe's warning, becomes a background proc and parks; a
    /// background proc refills its slice until its 50 ms deadline passes and
    /// then parks. A parked proc resumes at `resume_pc` after the other events
    /// already due this tick. Returns true when the frame parked.
    pub(crate) fn loop_back_jump(&self, words: &[u32], f: &mut Frame, stack: &[Val], resume_pc: usize) -> bool {
        // dd.exe parks on the back-jump that leaves one unit of budget: a
        // spinning `for` loop stops after 1048575 increments (loopbudget t1).
        let slice = &mut f.loop_slice;
        slice.left = slice.left.saturating_sub(1);
        if slice.left > 1 {
            return false;
        }
        if slice.background {
            if slice.deadline.is_some_and(|d| std::time::Instant::now() < d) {
                slice.left = LoopSlice::BACKGROUND_SLICE;
                return false;
            }
        } else {
            slice.background = true;
            self.print_loop_warning(f);
        }
        f.loop_slice = LoopSlice::background_now();
        self.pending.borrow_mut().push(TaskState {
            frames: vec![Cont {
                words: words.to_vec(),
                pc: resume_pc,
                stack: stack.to_vec(),
                f: f.clone(),
                proc: self.cur_proc.get(),
                action: ResumeAction::None,
            }],
            wake: self.now.get(),
            winget: None,
            prompt: None,
        });
        true
    }

    /// The class a verb proc belongs to.
    fn verb_class(&self, proc: usize) -> Option<u32> {
        self.proc_class.get(proc).copied()
    }

    fn class_inherits(&self, mut class: u32, ancestor: u32) -> bool {
        for _ in 0..4096 {
            if class == ancestor {
                return true;
            }
            match self.class_parents.get(class as usize).copied() {
                Some(p) if p != 0xFFFF && p as u32 != class => class = p as u32,
                _ => return false,
            }
        }
        false
    }

    fn verb_name(&self, proc: usize) -> &str {
        self.proc_paths.get(proc).and_then(|p| p.rsplit('/').next()).unwrap_or("")
    }

    /// Whether `src` has the verb `proc`: its `verbs` list holds that proc, or
    /// a verb of the same name that `proc` overrides or that overrides `proc`.
    /// (rustyond's class `verbs` lists omit override entries that dd.exe lists,
    /// see verbaccess probe, so an override is matched to its base verb.)
    pub(crate) fn object_has_verb(&self, src: Val, proc: usize) -> bool {
        let Some(list) = self.field_by_name(src, "verbs").filter(|v| v.tag == 0x28) else {
            return false;
        };
        let items = self.dmlists.borrow().get(list.data as usize).cloned().unwrap_or_default();
        let name = self.verb_name(proc);
        let class = self.verb_class(proc);
        items.iter().filter(|v| v.tag == 0x26).any(|v| {
            let other = v.data as usize;
            if other == proc {
                return true;
            }
            if self.verb_name(other) != name {
                return false;
            }
            match (class, self.verb_class(other)) {
                (Some(a), Some(b)) => self.class_inherits(a, b) || self.class_inherits(b, a),
                _ => false,
            }
        })
    }

    /// The atoms a range clause covers for `usr`. `None` means every atom
    /// (`world`).
    pub(crate) fn range_clause_items(&self, clause: RangeClause, usr: Val) -> Option<Vec<Val>> {
        if usr.tag != 0x29 {
            return Some(Vec::new());
        }
        let f = self.standalone_frame(usr, 0);
        let dist = clause.distance.map_or_else(Val::null, |d| Val::num(f32::from(d)));
        let items = match clause.kind {
            src_kind::VIEW => self.range_items(&f, dist, usr, false, true),
            src_kind::OVIEW => self.range_items(&f, dist, usr, true, true),
            src_kind::RANGE => self.range_items(&f, dist, usr, false, false),
            src_kind::ORANGE => self.range_items(&f, dist, usr, true, false),
            src_kind::USR_LOC => match object_loc(&f, usr.data) {
                Some(loc) => {
                    let mut out = vec![Val::object(loc)];
                    out.extend(f.contents.borrow().get(loc).iter().copied().map(Val::object));
                    out
                }
                None => Vec::new(),
            },
            src_kind::USR_CONTENTS => f.contents.borrow().get(usr.data).iter().copied().map(Val::object).collect(),
            src_kind::USR => vec![usr],
            src_kind::USR_GROUP => self
                .field_by_name(usr, "group")
                .filter(|v| v.tag == 0x28)
                .and_then(|l| self.dmlists.borrow().get(l.data as usize).cloned())
                .unwrap_or_default(),
            src_kind::WORLD => return None,
            _ => Vec::new(),
        };
        Some(items)
    }

    /// The `src` a verb runs on, or why dd.exe would not run it. `sent` is the
    /// object the client named; `client` is the invoking client and `usr` its mob.
    ///
    /// A `set src = List` verb takes its src from the list, not from the
    /// command; `set src in List` needs the named src to be in the list.
    pub(crate) fn resolve_verb_src(&self, proc: usize, sent: Val, client: Val, usr: Val) -> Result<Val, String> {
        let Some(info) = self.procs.get(proc) else { return Err("unknown proc".into()) };
        let equals = info.settings() & proc_flags::SRC_EQUALS != 0;
        let class_path = self.verb_class(proc)
            .and_then(|c| self.class_paths.get(c as usize))
            .map_or("", String::as_str);
        if class_path == "/client" || class_path.starts_with("/client/") {
            return if self.object_has_verb(client, proc) {
                Ok(client)
            } else {
                Err("not in client.verbs".into())
            };
        }
        let mut clause = RangeClause::new(info.src, info.head);
        let mut equals = equals;
        if clause.kind == src_kind::DEFAULT {
            // The defaults by src type: mob `src = usr`, obj `src in usr`,
            // turf and area `src = view(0)`.
            let tag = class_type_tag(class_path);
            clause = match tag {
                0x08 => { equals = true; RangeClause { kind: src_kind::USR, distance: None } }
                0x09 => { equals = false; RangeClause { kind: src_kind::USR_CONTENTS, distance: None } }
                0x0A | 0x0B => { equals = true; RangeClause { kind: src_kind::VIEW, distance: Some(0) } }
                _ => return Err(format!("verb on {class_path} has no default src")),
            };
        }
        // `in usr` and `in world` mean their contents.
        if !equals && clause.kind == src_kind::USR {
            clause.kind = src_kind::USR_CONTENTS;
        }
        let candidates = self.range_clause_items(clause, usr);
        let class = self.verb_class(proc);
        let usable = |v: Val| {
            v.tag == 0x29
                && class.is_none_or(|c| {
                    self.objects.borrow().get(v.data as usize).is_some_and(|slot| self.class_inherits(slot.class_id, c))
                })
                && self.object_has_verb(v, proc)
        };
        if equals {
            if usable(sent) && candidates.as_ref().is_none_or(|c| c.contains(&sent)) {
                return Ok(sent);
            }
            // dd.exe picks the src from the list. When several qualify it picks
            // one at random; rustyond takes the first (a known difference).
            return match candidates {
                Some(items) => items.into_iter().find(|&v| usable(v))
                    .ok_or_else(|| "no src in range".to_string()),
                None => Err("no src named".into()),
            };
        }
        if !usable(sent) {
            return Err("src does not have this verb".into());
        }
        if candidates.is_some_and(|c| !c.contains(&sent)) {
            return Err("src out of range".into());
        }
        Ok(sent)
    }

    /// Check and convert one verb argument against its descriptor, as dd.exe
    /// does before it calls the verb. `Err` refuses the whole command.
    pub(crate) fn convert_verb_arg(&self, desc: &[u32], sent: SentArg, usr: Val) -> Result<Val, String> {
        let mask = desc.first().copied().unwrap_or(0);
        let clause = desc.get(1).map(|&w| RangeClause::new((w & 0xff) as u8, ((w >> 8) & 0xff) as u8));
        let extra = desc.get(3).copied().unwrap_or(0);
        let textual = mask & (arg_type::TEXT | arg_type::MESSAGE | arg_type::KEY | arg_type::PASSWORD | arg_type::ANYTHING) != 0
            || extra == arg_type::EXTRA_COMMAND_TEXT
            || extra == arg_type::EXTRA_COLOR;
        // An argument with no `as` type is `as anything` to the parser.
        let untyped = mask == 0 && extra == 0;
        match sent {
            SentArg::Number(n) => {
                if mask & (arg_type::NUM | arg_type::ANYTHING) != 0 || untyped {
                    Ok(Val::num(n))
                } else {
                    Err(format!("number for an argument of type {mask:#x}"))
                }
            }
            SentArg::Text(v) => {
                if textual || untyped {
                    Ok(v)
                } else {
                    Err(format!("text for an argument of type {mask:#x}"))
                }
            }
            SentArg::Atom(v) if v.tag == 0 => {
                if mask & (arg_type::NULL | arg_type::ANYTHING) != 0 || untyped {
                    Ok(Val::null())
                } else {
                    Err("null for an argument that is not `as null`".into())
                }
            }
            SentArg::Atom(v) => {
                let tag = if v.tag == 0x29 {
                    let f = self.standalone_frame(usr, 0);
                    object_tag(&f, v.data)
                } else {
                    0
                };
                let bit = match tag {
                    0x08 => arg_type::MOB,
                    0x09 => arg_type::OBJ,
                    0x0A => arg_type::TURF,
                    0x0B => arg_type::AREA,
                    _ => 0,
                };
                if bit == 0 || (mask & (bit | arg_type::ANYTHING) == 0 && !untyped) {
                    return Err(format!("atom for an argument of type {mask:#x}"));
                }
                if let Some(clause) = clause
                    && clause.kind != src_kind::LIST_EXPR
                    && clause.kind != src_kind::DEFAULT
                {
                    let clause = if clause.kind == src_kind::USR {
                        RangeClause { kind: src_kind::USR_CONTENTS, distance: None }
                    } else {
                        clause
                    };
                    if self.range_clause_items(clause, usr).is_some_and(|items| !items.contains(&v)) {
                        return Err("argument out of range".into());
                    }
                }
                Ok(v)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_word_uses_extended_flags() {
        // dm.exe 516: `set instant = 1` -> flags 0x80, ext 0x284;
        // `set background = 1` -> 0x80 / 0x184; plain -> 0x04; hidden -> 0x05.
        assert_eq!(ProcInfo::settings_of(0x80, 0x284) & proc_flags::INSTANT, proc_flags::INSTANT);
        assert_eq!(ProcInfo::settings_of(0x80, 0x184) & proc_flags::BACKGROUND, proc_flags::BACKGROUND);
        assert_eq!(ProcInfo::settings_of(0x80, 0x184) & proc_flags::WAITFOR, proc_flags::WAITFOR);
        assert_eq!(ProcInfo::settings_of(0x80, 0x180) & proc_flags::WAITFOR, 0);
        assert_eq!(ProcInfo::settings_of(0x05, 0) & proc_flags::HIDDEN, proc_flags::HIDDEN);
        assert_eq!(ProcInfo::settings_of(0x04, 0) & (proc_flags::INSTANT | proc_flags::BACKGROUND), 0);
    }

    #[test]
    fn range_clause_decodes_default_and_explicit_ranges() {
        assert_eq!(RangeClause::new(src_kind::VIEW, 0x7d).distance, None);
        assert_eq!(RangeClause::new(src_kind::VIEW, 0x01).distance, Some(1));
        assert_eq!(RangeClause::new(src_kind::RANGE, 0x03).distance, Some(3));
        assert_eq!(RangeClause::new(src_kind::WORLD, 0x7f).distance, None);
    }

    #[test]
    fn background_slice_refills_ten() {
        let s = LoopSlice::new(true, LOOP_BUDGET);
        assert!(s.background);
        assert_eq!(s.left, LoopSlice::BACKGROUND_SLICE);
        let s = LoopSlice::new(false, LOOP_BUDGET);
        assert_eq!(s.left, LOOP_BUDGET);
        assert!(s.deadline.is_none());
    }
}
