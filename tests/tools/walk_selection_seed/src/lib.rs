use std::ffi::{CStr, c_char, c_int, c_void};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(name: *const c_char) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

// Test-only seed control of the CRT already used by the hosting engine. The
// fixture warms up native walking first so first-use seeding has finished.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn seed_walk(argc: c_int, argv: *const *const c_char) -> *const c_char {
    if argc != 1 || argv.is_null() { return c"bad arguments".as_ptr(); }
    // SAFETY: call_ext supplies argc readable, NUL-terminated argument strings.
    let seed = unsafe { CStr::from_ptr(*argv) }.to_str().ok().and_then(|s| s.parse::<u32>().ok());
    let Some(seed) = seed else { return c"bad seed".as_ptr() };
    // The pinned native engine imports the utility API set, forwarded to UCRT.
    for name in [c"api-ms-win-crt-utility-l1-1-0.dll", c"ucrtbase.dll"] {
        // SAFETY: valid constant C strings; the module is already loaded.
        let module = unsafe { GetModuleHandleA(name.as_ptr()) };
        if module.is_null() { continue; }
        let address = unsafe { GetProcAddress(module, c"srand".as_ptr()) };
        if address.is_null() { continue; }
        // SAFETY: srand's exported C signature accepts one unsigned seed.
        let srand: unsafe extern "C" fn(u32) = unsafe { std::mem::transmute(address) };
        unsafe { srand(seed); }
        return c"seeded".as_ptr();
    }
    c"CRT not loaded".as_ptr()
}
