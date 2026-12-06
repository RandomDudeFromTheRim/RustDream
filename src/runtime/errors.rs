//! Runtime error reports with source locations, and the grouped error-site summary.
//!
//! Worlds compiled with `#define DEBUG` (/tg/station is) carry `DbgFile`/`DbgLine`
//! before each statement. Each frame remembers the last pair it executed, and the VM
//! keeps a trace stack of the active calls (proc, src, usr, args, current line).
//!
//! The report is built once, where the error starts, while the whole stack is still
//! there. Its body matches dd.exe 516's format (checked with a probe), so a reduced
//! repro can be diffed against the oracle:
//!
//! ```text
//! runtime error: Cannot read null.vars
//! proc name: inner (/obj/thing/proc/inner)
//!   source file: t.dme,10
//!   usr: null
//!   src: the thingy (/obj/thing)
//!   src.loc: the turf (1,1,1) (/turf)
//!   call stack:
//! the thingy (/obj/thing): inner("hello", 3)
//! top()
//! world: New()
//! ```
//!
//! The same body becomes `/exception.desc` when the error is caught, and the error
//! site fills `file` and `line`, as in dd.exe.
//!
//! An uncaught error prints the full report the first time its site (message, file,
//! line) is seen; repeats print the two-line short form. With `--error-sites`, every
//! site's count, first tick, sample report and call chain *with per-frame lines*
//! (ours, not dd.exe's) is printed as `ERROR-SITE {json}`, most frequent first, when
//! the run ends or a boot guard stops it.

use super::state::*;
use std::collections::HashMap;

/// Inline argument snapshot for `TraceFrame`: avoids a heap allocation on
/// every proc call for the 0–4 argument common case.
#[derive(Clone)]
pub(crate) enum TraceArgs {
    Inline([Val; 4], u8),
    Heap(Vec<Val>),
}

impl TraceArgs {
    #[inline]
    fn from_slice(args: &[Val]) -> Self {
        if args.len() <= 4 {
            let mut buf = [Val::null(); 4];
            buf[..args.len()].copy_from_slice(args);
            Self::Inline(buf, args.len() as u8)
        } else {
            Self::Heap(args.to_vec())
        }
    }

    #[inline]
    pub(crate) fn as_slice(&self) -> &[Val] {
        match self {
            Self::Inline(buf, len) => &buf[..*len as usize],
            Self::Heap(v) => v.as_slice(),
        }
    }
}

/// One active call, parallel to `Vm::call_stack`.
#[derive(Clone)]
pub(crate) struct TraceFrame {
    pub(crate) proc: usize,
    pub(crate) src: Val,
    pub(crate) args: TraceArgs,
    pub(crate) file: u32,
    pub(crate) line: u32,
}

impl TraceFrame {
    #[inline]
    pub(crate) fn of(proc: usize, f: &Frame) -> Self {
        Self {
            proc,
            src: f.src,
            args: TraceArgs::from_slice(&f.args),
            file: f.dbg_file,
            line: f.dbg_line,
        }
    }
}

/// Where an in-flight error started.
pub(crate) struct ErrorOrigin {
    pub(crate) message: String,
    pub(crate) proc: String,
    pub(crate) file: Option<String>,
    pub(crate) line: u32,
    /// dd.exe's report body (everything after the `runtime error:` line).
    pub(crate) desc: String,
    /// Innermost first: `proc (file:line)`.
    pub(crate) chain: Vec<String>,
}

#[derive(Default)]
pub(crate) struct ErrorSite {
    pub(crate) count: u64,
    pub(crate) first_tick: u64,
    pub(crate) proc: String,
    pub(crate) desc: String,
    pub(crate) chain: Vec<String>,
}

pub(crate) type ErrorSites = HashMap<(String, String, u32), ErrorSite>;

pub(crate) const NO_FILE: u32 = u32::MAX;

impl<'a> Vm<'a> {
    #[inline]
    pub(crate) fn push_trace_frame(&self, proc: usize, f: &Frame) -> (u32, u32) {
        let saved = (
            self.cur_dbg_file.replace(f.dbg_file),
            self.cur_dbg_line.replace(f.dbg_line),
        );
        let mut trace = self.trace.borrow_mut();
        if let Some(caller) = trace.last_mut() {
            caller.file = saved.0;
            caller.line = saved.1;
        }
        trace.push(TraceFrame::of(proc, f));
        saved
    }

    #[inline]
    pub(crate) fn pop_trace_frame(&self, saved: (u32, u32)) {
        self.trace.borrow_mut().pop();
        self.cur_dbg_file.set(saved.0);
        self.cur_dbg_line.set(saved.1);
    }

    #[inline]
    pub(crate) fn note_dbg_file(&self, f: &mut Frame, id: u32) {
        f.dbg_file = id;
        self.cur_dbg_file.set(id);
        if f.has_proc_ref.get()
            && let Some(reference) = f.proc_ref.borrow().as_ref()
        {
            reference.file.set(id);
        }
    }

    #[inline]
    pub(crate) fn note_dbg_line(&self, f: &mut Frame, line: u32) {
        f.dbg_line = line;
        self.cur_dbg_line.set(line);
        if f.has_proc_ref.get()
            && let Some(reference) = f.proc_ref.borrow().as_ref()
        {
            reference.line.set(line);
        }
    }

    /// Record where `error` started, unless an error already in flight has an origin
    /// (errors surface innermost frame first, so the first capture is the real site).
    pub(crate) fn capture_error_origin(&self, f: &Frame, error: &str) {
        if self.error_origin.borrow().is_some() {
            return;
        }
        let origin = self.build_origin(f, error);
        *self.error_origin.borrow_mut() = Some(origin);
    }

    pub(crate) fn take_error_origin(&self, f: &Frame, error: &str) -> ErrorOrigin {
        self.error_origin.borrow_mut().take().unwrap_or_else(|| self.build_origin(f, error))
    }

    fn build_origin(&self, f: &Frame, error: &str) -> ErrorOrigin {
        let message = error.strip_prefix("CRASH: ").unwrap_or(error).to_owned();
        let proc = self.cur_proc.get();
        let path = self.proc_paths.get(proc).cloned().unwrap_or_else(|| "<unknown>".into());
        let name = path.rsplit('/').next().unwrap_or("").to_owned();
        let file = (f.dbg_file != NO_FILE).then(|| self.string_of(f.dbg_file));
        let mut desc = format!("proc name: {name} ({path})\n");
        if let Some(file) = &file {
            desc.push_str(&format!("  source file: {file},{}\n", f.dbg_line));
        }
        desc.push_str(&format!("  usr: {}\n", self.describe_val(f, f.usr)));
        desc.push_str(&format!("  src: {}\n", self.describe_val(f, f.src)));
        if f.src.tag == 0x29 && matches!(object_tag(f, f.src.data), 0x08 | 0x09 | 0x0A) {
            let loc = object_loc(f, f.src.data).map_or_else(Val::null, Val::object);
            desc.push_str(&format!("  src.loc: {}\n", self.describe_val(f, loc)));
        }
        desc.push_str("  call stack:");
        let trace = self.trace.borrow();
        let mut chain = Vec::new();
        for (rev_i, t) in trace.iter().rev().enumerate() {
            let tpath = self.proc_paths.get(t.proc).map_or("<unknown>", String::as_str);
            let tname = tpath.rsplit('/').next().unwrap_or("");
            let args: Vec<String> = t.args.as_slice().iter().map(|a| self.describe_arg(f, *a)).collect();
            let call = format!("{tname}({})", args.join(", "));
            desc.push('\n');
            if t.src.tag == 0 {
                desc.push_str(&call);
            } else {
                desc.push_str(&format!("{}: {call}", self.describe_val(f, t.src)));
            }
            let (tfile, tline) = if rev_i == 0 { (f.dbg_file, f.dbg_line) } else { (t.file, t.line) };
            let at = if tfile == NO_FILE { String::new() } else { format!(" ({}:{tline})", self.string_of(tfile)) };
            chain.push(format!("{tpath}{at}"));
        }
        ErrorOrigin { message, proc: path, file, line: f.dbg_line, desc, chain }
    }

    /// dd.exe's `src:` / call-stack rendering: `the thingy (/obj/thing)`,
    /// `the turf (1,1,1) (/turf)`, `world`, `null`.
    fn describe_val(&self, f: &Frame, v: Val) -> String {
        if v == WORLD {
            return "world".into();
        }
        if v.tag == 0 {
            return "null".into();
        }
        if v.tag == 0x29 {
            let class = f.objects.borrow().get(v.data as usize).map(|o| o.class_id as usize);
            let path = class.and_then(|c| self.class_paths.get(c)).cloned().unwrap_or_default();
            // The text a plain "[v]" embed produces (code 1): "the thingy".
            let mut text = self.render_interpolation(v, 1, 0);
            if object_tag(f, v.data) == 0x0A
                && let Some((x, y, z)) = atom_coords(f, v.data)
            {
                text.push_str(&format!(" ({x},{y},{z})"));
            }
            return format!("{text} ({path})");
        }
        self.render_val(&v)
    }

    /// A place where dd.exe does something rustyond does not implement, so execution
    /// continues with a stand-in value. It is reported and counted like a runtime error
    /// (message prefixed `[rustyond]`) but doesn't unwind, so control flow matches dd.exe
    /// as far as the stand-in allows.
    pub(crate) fn diagnose(&self, f: &Frame, message: String) {
        let origin = self.build_origin(f, &format!("[rustyond] {message}"));
        self.print_runtime_error(&origin);
    }

    /// dd.exe's report when a proc runs out of loop budget and is switched to
    /// background: two lines of advice, then the usual proc description.
    pub(crate) fn print_loop_warning(&self, f: &Frame) {
        let origin = self.build_origin(f, "");
        eprintln!(
            "Infinite loop suspected--switching proc to background.\n\
             If it is not an infinite loop, either do 'set background=1' or set world.loop_checks=0.\n{}",
            origin.desc
        );
    }

    pub(crate) fn describe_arg(&self, f: &Frame, v: Val) -> String {
        if v.tag == 0x06 {
            return format!("\"{}\"", self.render_val(&v));
        }
        self.describe_val(f, v)
    }

    /// Count an uncaught error's site and report whether this is its first occurrence.
    pub(crate) fn record_error_site(&self, origin: &ErrorOrigin) -> bool {
        let key = (origin.message.clone(), origin.file.clone().unwrap_or_else(|| origin.proc.clone()), origin.line);
        let mut sites = self.error_sites.borrow_mut();
        let first = !sites.contains_key(&key);
        let site = sites.entry(key).or_insert_with(|| ErrorSite {
            first_tick: self.now.get(),
            proc: origin.proc.clone(),
            desc: origin.desc.clone(),
            chain: origin.chain.clone(),
            ..Default::default()
        });
        site.count += 1;
        first
    }

    /// Print an uncaught error and count its site.
    pub(crate) fn print_runtime_error(&self, origin: &ErrorOrigin) {
        let first = self.record_error_site(origin);
        if first {
            eprintln!("runtime error: {}\n{}", origin.message, origin.desc);
        } else {
            eprintln!("runtime error: {}\nproc name: {}", origin.message, origin.proc);
        }
    }

    /// `ERROR-SITE {json}` lines, most frequent first (`--error-sites`).
    pub(crate) fn print_error_sites(&self) {
        if !self.error_sites_enabled {
            return;
        }
        let sites = self.error_sites.borrow();
        let mut rows: Vec<_> = sites.iter().collect();
        rows.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(b.0)));
        let total: u64 = rows.iter().map(|(_, s)| s.count).sum();
        println!("ERROR-SITES total={total} distinct={}", rows.len());
        for ((message, file, line), site) in rows {
            println!("ERROR-SITE {}", serde_json::json!({
                "count": site.count, "message": message, "file": file, "line": line,
                "proc": site.proc, "first_tick": site.first_tick,
                "chain": site.chain, "report": site.desc,
            }));
        }
    }
}
