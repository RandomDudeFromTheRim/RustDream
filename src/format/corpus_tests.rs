//! Walks every `.dmb` on the machine that the tests can find and checks that the
//! layout reader reaches the cache-file table exactly: the world block must end
//! where an ID-width count of 5-byte entries runs to EOF. A wrong version gate
//! anywhere in the walk (classes, strings, vars trailer, world block) moves that
//! offset, so this is the end-to-end check for every GEN/compatibility profile
//! present: built probe worlds (narrow, GEN 516 with several compatibility pairs),
//! /tg/station (large), and any older-compiler worlds under `.corpora`.
//!
//! The files are build output and may be absent; the test then checks what it has.
//! `RUSTYOND_DUMP_CLASSES=<file>` writes every class record's decoded fields, for
//! diffing a loader change.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::binary::try_parse_header;
use crate::format::compute_layout;

fn push_dmbs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 && p.file_name().is_some_and(|n| n != "work" && n != ".git" && n != "node_modules") {
                push_dmbs(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dmb")) {
            out.push(p);
        }
    }
}

/// Probe worlds of this checkout, plus /tg/station and `.corpora` worlds found next
/// to any ancestor directory (a worktree sits several levels below the main checkout).
fn local_dmbs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    for a in root.ancestors() {
        // This checkout and, from a worktree, the main checkout it hangs off.
        if a.join("Cargo.toml").is_file() {
            push_dmbs(&a.join("tests"), 2, &mut out);
        }
        let tg = a.join("tgstation").join("tgstation.dmb");
        if tg.is_file() && !out.contains(&tg) {
            out.push(tg);
        }
        push_dmbs(&a.join(".corpora"), 4, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

#[test]
fn every_local_dmb_walks_to_the_cache_table() {
    let mut dump = String::new();
    let mut checked = std::collections::BTreeMap::<String, usize>::new();
    let mut failures = Vec::new();
    for path in local_dmbs() {
        let Ok(data) = std::fs::read(&path) else { continue };
        let Ok(h) = try_parse_header(&data) else { continue };
        let Some(l) = compute_layout(&data, &h) else {
            failures.push(format!("{}: layout walk failed", path.display()));
            continue;
        };
        let id = if h.large { 4 } else { 2 };
        let at = l.cache_table;
        let count = data.get(at..at + id).map(|b| {
            let mut raw = [0u8; 4];
            raw[..id].copy_from_slice(b);
            u32::from_le_bytes(raw) as usize
        });
        if count.map(|n| at + id + 5 * n) != Some(data.len()) {
            failures.push(format!(
                "{}: world block ends at 0x{at:x}, cache table count {count:?} does not reach EOF 0x{:x}",
                path.display(),
                data.len()
            ));
            continue;
        }
        *checked
            .entry(format!("GEN {} compat {} {}{}", h.vgen, h.lhs, h.rhs, if h.large { " large" } else { "" }))
            .or_default() += 1;
        if std::env::var_os("RUSTYOND_DUMP_CLASSES").is_some() {
            let _ = writeln!(dump, "# {}", path.display());
            for (i, c) in l.class_list.iter().enumerate() {
                let _ = writeln!(
                    dump,
                    "{i} name={} parent={} obj={} flags={:x} atom={:x} dir={} icon={} state={} layer={} vt={} iv={} init={} vl={} ov={} wd={}",
                    c.name, c.parent, c.obj_name, c.flags, c.atom_flags, c.dir, c.icon, c.icon_state,
                    c.layer, c.var_table, c.initialized_vars, c.initializer, c.var_list, c.overrides,
                    c.wire_defaults
                );
            }
        }
    }
    if let Some(out) = std::env::var_os("RUSTYOND_DUMP_CLASSES") {
        std::fs::write(out, dump).unwrap();
    }
    eprintln!("walked: {checked:?}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
