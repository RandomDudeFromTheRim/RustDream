//! Suspended call chains and task scheduling.

use super::state::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct BootAudit {
    errors: BTreeMap<(String, String), (u64, u64, Vec<String>, Vec<String>)>,
    attempted: BTreeSet<u32>,
    fired: BTreeSet<String>,
    initializers: Vec<(u64, String)>,
    initializer_outcomes: Vec<(u64, String, String)>,
    first_reagent_lookup: bool,
}

impl Vm<'_> {
    pub(crate) fn audit_initializer_outcome(&self, proc: usize, outcome: &str) {
        let Some(audit) = &self.boot_audit else { return };
        if let Some(path) = self.proc_paths.get(proc)
            && path.starts_with("/datum/controller/global_vars/proc/InitGlobal")
        {
            audit.borrow_mut().initializer_outcomes.push((self.now.get(), path.clone(), outcome.to_owned()));
        }
    }

    pub(crate) fn report_frame_error(&self, proc: usize, frame: &Frame, error: &str) {
        self.audit_initializer_outcome(proc, "failed");
        self.audit_error(proc, frame, error);
        if self.serve {
            let mut log = self.err_log.borrow_mut();
            if log.len() < 5000 {
                log.push(error.to_owned());
            }
        }
        let path = self.proc_paths.get(proc).map_or("<unknown>", String::as_str);
        eprintln!("runtime error: {}\nproc name: {path}", error.strip_prefix("CRASH: ").unwrap_or(error));
    }

    pub(crate) fn audit_error(&self, proc: usize, frame: &Frame, error: &str) {
        let Some(audit) = &self.boot_audit else { return };
        let proc = self.proc_paths.get(proc).cloned().unwrap_or_default();
        let mut audit = audit.borrow_mut();
        let entry = audit.errors.entry((proc, error.to_owned())).or_insert_with(|| {
            let describe = |v: &Val| {
                let class = if v.tag == 0x29 {
                    self.objects.borrow().get(v.data as usize)
                        .and_then(|slot| self.class_paths.get(slot.class_id as usize)).cloned()
                } else { None };
                format!("tag={:#04x} data={} value={:?} class={class:?}", v.tag, v.data, self.render_val(v))
            };
            (0, self.now.get(), frame.args.iter().take(8).map(describe).collect(),
                self.call_stack.borrow().iter().filter_map(|i| self.proc_paths.get(*i)).cloned().collect())
        });
        entry.0 += 1;
    }

    pub(crate) fn audit_call(&self, proc: &str, args: &[Val]) {
        let Some(audit) = &self.boot_audit else { return };
        if proc.starts_with("/datum/controller/global_vars/proc/InitGlobal")
            || matches!(proc, "/proc/init_chemical_reagent_list" | "/proc/init_chemical_reaction_list" | "/proc/build_chemical_reactions_lists")
        {
            audit.borrow_mut().initializers.push((self.now.get(), proc.to_owned()));
        }
        if proc == "/datum/controller/master/proc/init_subsystem" {
            if let Some(arg) = args.first().filter(|arg| arg.tag == 0x29) {
                audit.borrow_mut().attempted.insert(arg.data);
            }
        } else if proc.contains("/subsystem/") && proc.ends_with("/fire") {
            audit.borrow_mut().fired.insert(proc.to_owned());
        }
    }

    pub(crate) fn audit_reagent_lookup(&self, proc: usize, frame: &Frame) {
        let Some(audit) = &self.boot_audit else { return };
        if self.proc_paths.get(proc).is_none_or(|p| p != "/proc/find_reagent_object_from_type") {
            return;
        }
        let mut audit = audit.borrow_mut();
        if audit.first_reagent_lookup { return; }
        let key = frame.args.first().copied();
        let describe = |value: Val| serde_json::json!({
            "tag":value.tag,"data":value.data,"text":self.render_val(&value)
        });
        let global = |name: &str| {
            let globals = self.globals.borrow();
            self.var_names.iter().enumerate().filter_map(|(slot, &id)| {
                if self.strings.get(id as usize).is_none_or(|s| s != name) {
                    return None;
                }
                let value = globals.get(slot).copied().unwrap_or_else(Val::null);
                let positional = self.dmlists.borrow();
                let assoc = self.assoc.borrow();
                let items = if value.tag == 0x28 {
                    positional.get(value.data as usize).map_or(&[][..], Vec::as_slice)
                } else { &[] };
                let entries = if value.tag == 0x28 {
                    assoc.get(value.data as usize).map_or(&[][..], Vec::as_slice)
                } else { &[] };
                let matches = |candidate| key.is_some_and(|needle| val_eq(&needle, &candidate));
                Some(serde_json::json!({
                    "slot":slot, "is_null":value.tag == 0, "value":describe(value),
                    "length":items.len()+entries.len(), "positional_count":items.len(), "assoc_count":entries.len(),
                    "equal_key":items.iter().copied().any(matches) ||
                        entries.iter().any(|&((tag,data),_)| matches(Val{tag,data})),
                    "sample_keys":items.iter().copied().chain(entries.iter().map(|&((tag,data),_)| Val{tag,data}))
                        .take(6).map(describe).collect::<Vec<_>>()
                }))
            }).collect::<Vec<_>>()
        };
        let snapshot = serde_json::json!({
            "tick": self.now.get(), "lookup_key":key.map(describe),
            "registry":global("chemical_reagents_list"), "reactions":global("chemical_reactions_list"),
            "initializers":audit.initializers,
            "call_chain":self.call_stack.borrow().iter().filter_map(|i| self.proc_paths.get(*i)).collect::<Vec<_>>()
        });
        eprintln!("AUDIT-REAGENT {snapshot}");
        audit.first_reagent_lookup = true;
    }

    pub(crate) fn print_boot_audit(&self) {
        let Some(audit) = &self.boot_audit else { return };
        let audit = audit.borrow();
        let mut errors: Vec<_> = audit.errors.iter().collect();
        errors.sort_by_key(|(key, (count, ..))| (std::cmp::Reverse(*count), *key));
        println!("AUDIT total={} distinct={}", errors.iter().map(|(_, row)| row.0).sum::<u64>(), errors.len());
        for ((proc, message), (count, tick, args, callers)) in errors {
            println!("AUDIT-ERROR {}", serde_json::json!({
                "proc":proc,"message":message,"count":count,"first_tick":tick,"args":args,"callers":callers
            }));
        }
        for (tick, proc, outcome) in &audit.initializer_outcomes {
            println!("AUDIT-INIT {}", serde_json::json!({"tick":tick,"proc":proc,"outcome":outcome}));
        }
        let initialized = self.strings.iter().position(|s| s == "initialized").map(|id| id as u32);
        for &id in &audit.attempted {
            if let Some(object) = self.objects.borrow().get(id as usize) {
                let status = initialized.and_then(|field| object.fields.get(&field)).is_some_and(Val::truthy);
                println!("AUDIT-SUBSYSTEM {} id={id} initialized={status}", self.class_paths[object.class_id as usize]);
            }
        }
        println!("AUDIT-FIRE {:?}", audit.fired);
    }
}

impl<'a> Vm<'a> {
    pub(crate) fn record_completion(&self, proc: usize) {
        if self.proc_paths.get(proc).is_some_and(|path| path == "/datum/controller/master/Initialize")
            && self.master_completed.get().is_none()
        {
            self.master_completed.set(Some(self.now.get()));
        }
    }

    pub(crate) fn advance_tick(&self) {
        self.now.set(self.now.get() + 1);
        self.world.time.set(self.world.time.get() + f64::from(self.world.tick_lag.get()));
    }

    pub(crate) fn suspend_frame(&self, words: &[u32], pc: usize, stack: &[Val], f: &Frame, action: ResumeAction) {
        let cont = Cont {
            words: words.to_vec(),
            pc,
            stack: stack.to_vec(),
            f: f.clone(),
            proc: self.cur_proc.get(),
            action,
        };
        let mut p = self.pending.borrow_mut();
        if let Some(t) = p.last_mut() {
            t.frames.push(cont);
        }
    }

    /// Append already-suspended outer frames to the newest task (re-suspension while resuming).
    pub(crate) fn append_chain(&self, rest: Vec<Cont>) {
        if rest.is_empty() {
            return;
        }
        let mut p = self.pending.borrow_mut();
        if let Some(t) = p.last_mut() {
            t.frames.extend(rest);
        }
    }

    /// Resume a suspended call chain from the innermost frame outward. `frames[0]` is the
    /// deepest proc; each finishing frame's value is delivered to its caller's continuation.
    pub(crate) fn resume_chain(&self, frames: Vec<Cont>) {
        let mut frames = frames;
        let mut value: Option<Val> = None;
        let mut k = 0;
        while k < frames.len() {
            let mut c = frames[k].clone();
            if let Some(v) = value.take() {
                match c.action {
                    ResumeAction::Push => c.stack.push(v),
                    ResumeAction::PushSetFlag => {
                        c.f.flag = v.truthy();
                        c.stack.push(v);
                    }
                    ResumeAction::PushConst(kv) => c.stack.push(kv),
                    ResumeAction::None | ResumeAction::Discard => {}
                }
            }
            let prev_proc = self.cur_proc.get();
            self.cur_proc.set(c.proc);
            self.call_stack.borrow_mut().push(c.proc);
            self.suspended.set(false);
            let out = self.exec(&c.words, &mut c.f, 0, &mut c.stack, c.pc);
            self.call_stack.borrow_mut().pop();
            self.cur_proc.set(prev_proc);
            if std::env::var("DM_DEBUG_MI").is_ok() {
                if let Some(pp) = self.proc_paths.get(c.proc) {
                    if pp.ends_with("/datum/controller/master/Initialize") {
                        eprintln!(
                            "[miframe] pc={} now={} out={:?}",
                            c.pc,
                            self.now.get(),
                            match &out {
                                Ok(Outcome::Done(_)) => "done",
                                Ok(Outcome::Yielded) => "yielded",
                                Err(_) => "err",
                            }
                        );
                    }
                }
            }
            match out {
                Ok(Outcome::Done(v)) => {
                    self.audit_initializer_outcome(c.proc, "returned");
                    self.record_completion(c.proc);
                    value = Some(v);
                    k += 1;
                }
                Ok(Outcome::Yielded) => {
                    // Slept again: the sleep op pushed a fresh task containing the current
                    // frame; attach the still-suspended outer frames behind it.
                    let rest: Vec<Cont> = frames[k + 1..].to_vec();
                    self.append_chain(rest);
                    return;
                }
                Err(e) => {
                    self.report_frame_error(c.proc, &c.f, &e);
                    value = Some(c.f.dot);
                    k += 1;
                }
            }
        }
    }

    pub(crate) fn drain(&self) {
        let now = self.now.get();
        for _ in 0..50_000 {
            let next = {
                let mut p = self.pending.borrow_mut();
                match p.iter().position(|t| t.wake <= now) {
                    Some(i) => Some(p.remove(i)),
                    None => None,
                }
            };
            let Some(mut task) = next else { break };
            if let Some((i, a, srcv)) = task.call.take() {
                self.resume_slot.set(true);
                let _ = self.call(i, a, 0, srcv);
            } else {
                self.resume_chain(task.frames);
            }
        }
    }

}
