//! dd.exe's security modes, as far as rustyond enforces them.
//!
//! dd.exe takes `-trusted`, `-safe` or `-ultrasafe`; without one it picks a mode itself
//! ("Auto-safety mode: ultrasafe" for a world run from its own folder). Only `trusted`
//! allows `shell()`: in `safe` and `ultrasafe` it raises "Safety violation: tried to
//! use shell()" and `shell()` with no arguments is 0. File-access limits of the safe
//! modes are not enforced.
//!
//! rustyond defaults to `safe` like a dd.exe run without `-trusted`. The `--exec` and
//! `--exec-seq` probe drivers default to `trusted`, because tests/probes_diff/run_diff.ps1
//! runs the dd.exe oracle with `-trusted`; an explicit flag overrides either default.

use std::sync::atomic::{AtomicBool, Ordering};

static TRUSTED: AtomicBool = AtomicBool::new(false);

/// Reads the security flags from the command line.
pub(crate) fn configure(args: &[String]) {
    let has = |names: &[&str]| args.iter().any(|a| names.contains(&a.as_str()));
    let trusted = if has(&["-trusted", "--trusted"]) {
        true
    } else if has(&["-safe", "--safe", "-ultrasafe", "--ultrasafe"]) {
        false
    } else {
        has(&["--exec", "--exec-seq"])
    };
    TRUSTED.store(trusted, Ordering::Relaxed);
}

pub(crate) fn trusted() -> bool {
    TRUSTED.load(Ordering::Relaxed)
}

/// The error dd.exe raises for `shell(cmd)` outside trusted mode.
pub(crate) const SHELL_VIOLATION: &str = "Safety violation: tried to use shell()";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_defaults() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        configure(&args(&["world.dmb", "--listen", "1234"]));
        assert!(!trusted());
        configure(&args(&["world.dmb", "--exec", "3"]));
        assert!(trusted());
        configure(&args(&["world.dmb", "--exec", "3", "-safe"]));
        assert!(!trusted());
        configure(&args(&["world.dmb", "--listen", "1234", "-trusted"]));
        assert!(trusted());
        configure(&args(&[]));
    }
}
