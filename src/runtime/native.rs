//! Native extension libraries for `call_ext` (BYOND's original string interface).
//!
//! A library function in this interface has the C signature
//! `const char *fn(int argc, const char **argv)`: every DM argument arrives as text, and the
//! returned text becomes the DM result. The library owns the returned buffer, which stays
//! valid until its next call, so it is copied immediately.
//!
//! The runtime is 64-bit, so it can only load 64-bit libraries. tgstation's DM code names
//! libraries by their 32-bit names (`rust_g`, `rust_g.dll`, `librust_g.so`), and
//! rust_g publishes 64-bit builds as `rust_g64.dll` / `librust_g64.so` (tgstation's own
//! `rust_g.dm` uses those names under OpenDream). Compatibility mapping: for a library
//! named `<stem><ext>`, try `<stem>64<ext>` first, then the name as given.
//!
//! Functions named `byond:...` / `byond,await:...` use Byondapi (runtime/byondapi.rs),
//! which finds its exports through [`resolve`]. A leading `@` (stdcall on 32-bit BYOND)
//! is ignored, since x64 has one calling convention.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

type StringFn = unsafe extern "C" fn(c_int, *const *const c_char) -> *const c_char;
type Symbol = *mut c_void;

#[derive(Debug)]
pub(crate) enum NativeError {
    /// No candidate file could be loaded; each entry is `path: reason`.
    Load(Vec<String>),
    /// The library loaded but does not export the function.
    MissingFunction { library: PathBuf, function: String },
}

impl std::fmt::Display for NativeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NativeError::Load(tried) => write!(f, "cannot load library (tried {})", tried.join("; ")),
            NativeError::MissingFunction { library, function } => {
                write!(f, "{} does not export {function:?}", library.display())
            }
        }
    }
}

struct Library {
    path: PathBuf,
    handle: *mut c_void,
    functions: HashMap<String, Option<Symbol>>,
}

thread_local! {
    /// Loaded libraries keyed by the name DM code used; libraries are never unloaded,
    /// matching BYOND, which keeps them until the world shuts down.
    static LIBRARIES: RefCell<HashMap<String, Result<Library, Vec<String>>>> = RefCell::new(HashMap::new());
    static WORKDIR_SET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WARNED: RefCell<std::collections::HashSet<String>> = RefCell::new(Default::default());
}

/// Report a failed native call once per library (load failures) or once per
/// function (missing exports), so a hot call site does not flood the log.
pub(crate) fn warn_once(library: &str, function: &str, err: &NativeError) {
    let key = match err {
        NativeError::MissingFunction { .. } => format!("{library}\u{0}{function}"),
        NativeError::Load(_) => library.to_string(),
    };
    if WARNED.with(|w| w.borrow_mut().insert(key)) {
        eprintln!("[native] call_ext({library:?}, {function:?}): {err}");
    }
}

#[cfg(windows)]
const NATIVE_EXT: &str = ".dll";
#[cfg(not(windows))]
const NATIVE_EXT: &str = ".so";

/// File names to try for `library`, in order: the 64-bit variant first, then as given.
/// A name without an extension gets the platform's extension, as in BYOND.
pub(crate) fn candidate_names(library: &str) -> Vec<String> {
    let (dir, file) = match library.rfind(['/', '\\']) {
        Some(i) => (&library[..=i], &library[i + 1..]),
        None => ("", library),
    };
    let (stem, ext) = match file.rfind('.') {
        Some(i) if i > 0 => (&file[..i], &file[i..]),
        _ => (file, NATIVE_EXT),
    };
    let mut out = Vec::new();
    let mut push_pair = |prefix: &str| {
        if !stem.ends_with("64") {
            out.push(format!("{dir}{prefix}{stem}64{ext}"));
        }
        out.push(format!("{dir}{prefix}{stem}{ext}"));
    };
    push_pair("");
    #[cfg(not(windows))]
    if !stem.starts_with("lib") && ext == NATIVE_EXT {
        push_pair("lib");
    }
    out
}

/// Libraries covered by a compatibility shim: rust_g's file-function fallback, and the
/// Lua libraries whose fexists() rustyond reports true (execute.rs 0xf7). A call into
/// one that can't be loaded gives null with a one-time warning instead of dd.exe's
/// runtime error, for both the string interface and Byondapi. On /tg/station the
/// shipped dreamluau.dll is 32-bit, which a 64-bit rustyond cannot load.
pub(crate) fn shimmed_library(library: &str) -> bool {
    let file_name = library.rsplit(['/', '\\']).next().unwrap_or("");
    matches!(file_name, "rust_g" | "rust_g.dll" | "librust_g.so")
        || matches!(
            file_name.trim_end_matches(".dll").trim_end_matches(".so"),
            "auxlua" | "dreamluau" | "libauxlua" | "libdreamluau"
        )
}

fn load(base_dir: &str, library: &str) -> Result<Library, Vec<String>> {
    // Any library may import byondcore.dll (Byondapi), whichever interface first loads
    // it, so the generated byondcore.dll goes in before the first load.
    super::byondapi::prepare_loader();
    let mut tried = Vec::new();
    for name in candidate_names(library) {
        // Prefer the world's folder (where tgstation keeps rust_g); otherwise let the
        // system loader search its usual paths for a bare name.
        let local = Path::new(base_dir).join(&name);
        let attempts: Vec<PathBuf> = if local.exists() {
            // POSIX dlopen treats a bare filename without `/` as a system search path
            // and ignores the current working directory. Prefix `./` so a local file loads.
            #[cfg(unix)]
            let local = if local.components().count() == 1 {
                Path::new(".").join(local)
            } else {
                local
            };
            vec![local]
        } else if !name.contains(['/', '\\']) {
            vec![PathBuf::from(&name)]
        } else {
            tried.push(format!("{}: not found", local.display()));
            continue;
        };
        for path in attempts {
            match sys::open(&path) {
                Ok(handle) => return Ok(Library { path, handle, functions: HashMap::new() }),
                Err(reason) => tried.push(format!("{}: {reason}", path.display())),
            }
        }
    }
    Err(tried)
}

/// DreamDaemon runs with the world's folder as its working directory, and libraries such
/// as rust_g resolve their relative file paths against it. Match that before the first
/// native call.
fn ensure_workdir(base_dir: &str) {
    WORKDIR_SET.with(|set| {
        if !set.get() {
            set.set(true);
            if !base_dir.is_empty() {
                if let Err(e) = std::env::set_current_dir(base_dir) {
                    eprintln!("[native] cannot change working directory to {base_dir:?}: {e}");
                }
            }
        }
    });
}

/// The address of `function` in `library`, loading the library on first use.
pub(crate) fn resolve(base_dir: &str, library: &str, function: &str) -> Result<*mut c_void, NativeError> {
    ensure_workdir(base_dir);
    LIBRARIES.with(|libs| {
        let mut libs = libs.borrow_mut();
        let entry = libs.entry(library.to_string()).or_insert_with(|| load(base_dir, library));
        let lib = entry.as_mut().map_err(|tried| NativeError::Load(tried.clone()))?;
        let handle = lib.handle;
        let symbol = *lib.functions.entry(function.to_string()).or_insert_with(|| {
            let name = CString::new(function).ok()?;
            let p = sys::symbol(handle, &name);
            (!p.is_null()).then_some(p)
        });
        symbol.ok_or_else(|| NativeError::MissingFunction { library: lib.path.clone(), function: function.to_string() })
    })
}

/// A host-configured extension path, independent of DM library search and cwd handling.
pub(super) fn load_exact_symbols<const N: usize>(path: &Path, names: [&CStr; N]) -> Result<[*mut c_void; N], String> {
    let path = path.canonicalize().map_err(|error| error.to_string())?;
    let handle = sys::open(&path)?;
    let mut pointers = [std::ptr::null_mut(); N];
    for (pointer, name) in pointers.iter_mut().zip(names) {
        *pointer = sys::symbol(handle, name);
        if pointer.is_null() {
            return Err(format!("{} does not export {name:?}", path.display()));
        }
    }
    Ok(pointers)
}

/// Call `function` in `library` with already-rendered text arguments.
pub(crate) fn call(base_dir: &str, library: &str, function: &str, args: &[String]) -> Result<String, NativeError> {
    let function = function.strip_prefix('@').unwrap_or(function);
    let symbol = resolve(base_dir, library, function)?;
    // SAFETY: an export called through the string interface has its signature; that
    // is the contract DM code relies on when calling it.
    let fptr = unsafe { std::mem::transmute::<*mut c_void, StringFn>(symbol) };
    {
        // DM text cannot contain NUL, so truncating at one only drops what BYOND would drop.
        let owned: Vec<CString> = args
            .iter()
            .map(|a| CString::new(a.split('\0').next().unwrap_or("")).unwrap_or_default())
            .collect();
        let argv: Vec<*const c_char> = owned.iter().map(|s| s.as_ptr()).collect();
        // SAFETY: argv points at `argc` valid NUL-terminated strings that outlive the call.
        let ret = unsafe { fptr(argv.len() as c_int, argv.as_ptr()) };
        if ret.is_null() {
            return Ok(String::new());
        }
        // SAFETY: the library returns a NUL-terminated buffer valid until its next call.
        Ok(unsafe { CStr::from_ptr(ret) }.to_string_lossy().into_owned())
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::{c_char, c_void, CStr};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    pub(super) fn open(path: &Path) -> Result<*mut c_void, String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 path.
        let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
        if handle.is_null() {
            // SAFETY: plain thread-local error query.
            let code = unsafe { GetLastError() };
            let hint = match code {
                126 => " (file or one of its dependencies not found)",
                193 => " (not a 64-bit library)",
                _ => "",
            };
            Err(format!("LoadLibraryW error {code}{hint}"))
        } else {
            Ok(handle)
        }
    }

    pub(super) fn symbol(handle: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: `handle` came from LoadLibraryW and is never freed.
        unsafe { GetProcAddress(handle, name.as_ptr()) }
    }
}

#[cfg(unix)]
mod sys {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    const RTLD_NOW: c_int = 2;

    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }

    pub(super) fn open(path: &Path) -> Result<*mut c_void, String> {
        let c = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: `c` is a NUL-terminated path.
        let handle = unsafe { dlopen(c.as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            // SAFETY: dlerror returns a thread-local message or null.
            let msg = unsafe { dlerror() };
            Err(if msg.is_null() {
                "dlopen failed".into()
            } else {
                unsafe { CStr::from_ptr(msg) }.to_string_lossy().into_owned()
            })
        } else {
            Ok(handle)
        }
    }

    pub(super) fn symbol(handle: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: `handle` came from dlopen and is never closed.
        unsafe { dlsym(handle, name.as_ptr()) }
    }
}

/// The error of a call_ext to a function the library does not export: the system
/// text for ERROR_PROC_NOT_FOUND, untrimmed (the engine formats it with
/// FormatMessageW and keeps its trailing CRLF; probe callextmissing).
pub(crate) fn missing_procedure_error() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn FormatMessageW(flags: u32, source: *const std::ffi::c_void, code: u32,
                language: u32, buffer: *mut u16, size: u32, arguments: *const std::ffi::c_void) -> u32;
        }
        let mut buffer = [0u16; 1024];
        // SAFETY: writable UTF-16 buffer; FROM_SYSTEM uses no source or inserts.
        let len = unsafe { FormatMessageW(0x1200, std::ptr::null(), 127, 0,
            buffer.as_mut_ptr(), buffer.len() as u32, std::ptr::null()) };
        if len != 0 { return String::from_utf16_lossy(&buffer[..len as usize]); }
    }
    "The specified procedure could not be found.".to_owned()
}

#[cfg(test)]
mod tests {
    use super::candidate_names;

    #[test]
    fn maps_32bit_names_to_64bit_first() {
        #[cfg(windows)]
        {
            assert_eq!(candidate_names("rust_g"), vec!["rust_g64.dll", "rust_g.dll"]);
            assert_eq!(candidate_names("lib/dir.v2/thing"), vec!["lib/dir.v2/thing64.dll", "lib/dir.v2/thing.dll"]);
        }
        #[cfg(not(windows))]
        {
            assert_eq!(
                candidate_names("rust_g"),
                vec!["rust_g64.so", "rust_g.so", "librust_g64.so", "librust_g.so"]
            );
            assert_eq!(
                candidate_names("lib/dir.v2/thing"),
                vec![
                    "lib/dir.v2/thing64.so",
                    "lib/dir.v2/thing.so",
                    "lib/dir.v2/libthing64.so",
                    "lib/dir.v2/libthing.so",
                ]
            );
        }
        assert_eq!(candidate_names("rust_g.dll"), vec!["rust_g64.dll", "rust_g.dll"]);
        assert_eq!(candidate_names("./librust_g.so"), vec!["./librust_g64.so", "./librust_g.so"]);
        assert_eq!(candidate_names("rust_g64.dll"), vec!["rust_g64.dll"]);
    }
}
