//! Suspended call chains and task scheduling.

use super::state::*;

impl<'a> Vm<'a> {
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
    pub(crate) fn resume_chain(&self, frames: Vec<Cont>) -> Result<(), String> {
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
                    value = Some(v);
                    k += 1;
                }
                Ok(Outcome::Yielded) => {
                    // Slept again: the sleep op pushed a fresh task containing the current
                    // frame; attach the still-suspended outer frames behind it.
                    let rest: Vec<Cont> = frames[k + 1..].to_vec();
                    self.append_chain(rest);
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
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
                if let Err(e) = self.resume_chain(task.frames) {
                    if self.serve {
                        let mut log = self.err_log.borrow_mut();
                        if log.len() < 5000 {
                            log.push(e);
                        }
                    }
                }
            }
        }
    }

}
