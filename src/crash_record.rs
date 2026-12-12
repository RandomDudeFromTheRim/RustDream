use std::cell::Cell;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
mod windows;

static ENABLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TICK: Cell<u64> = const { Cell::new(0) };
    static PROC: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(crate) fn install() {
    let Some(path) = std::env::var_os("RUSTYOND_CRASH_LOG") else { return };
    let file = match OpenOptions::new().append(true).create(true).open(&path) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("[crash] cannot open {path:?}: {error}");
            return;
        }
    };
    #[cfg(windows)]
    match file.try_clone() {
        Ok(handle) => windows::install(handle),
        Err(error) => eprintln!("[crash] cannot duplicate log handle for native exceptions: {error}"),
    }
    let file = Mutex::new(file);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let current = std::thread::current();
        let tick = TICK.try_with(Cell::get).unwrap_or_default();
        let proc = PROC.try_with(Cell::get).unwrap_or_default();
        if let Ok(mut output) = file.try_lock() {
            let _ = writeln!(
                output,
                "pid={} thread={:?} tick={tick} proc={proc:?} {info}",
                std::process::id(),
                current.name(),
            );
        }
        previous(info);
    }));
    ENABLED.store(true, Ordering::Relaxed);
}

pub(crate) fn tick(tick: u64) {
    if ENABLED.load(Ordering::Relaxed) {
        TICK.set(tick);
    }
}

pub(crate) struct ProcScope(Option<Option<usize>>);

impl ProcScope {
    pub(crate) fn enter(proc: usize) -> Self {
        Self(ENABLED.load(Ordering::Relaxed).then(|| PROC.replace(Some(proc))))
    }
}

impl Drop for ProcScope {
    fn drop(&mut self) {
        if let Some(previous) = self.0 {
            PROC.set(previous);
        }
    }
}
