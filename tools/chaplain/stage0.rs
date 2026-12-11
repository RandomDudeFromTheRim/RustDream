use std::ffi::{CStr, c_char, c_void};
use std::ptr::{self, NonNull};

#[cfg_attr(windows, link(name = "chaplain_holyc", kind = "raw-dylib"))]
#[cfg_attr(target_os = "linux", link(name = "chaplain_holyc"))]
unsafe extern "C" {
    fn chaplain_holyc_abi_version() -> u32;
    fn chaplain_holyc_code_bytes(module: *const c_void) -> usize;
    fn chaplain_holyc_compile(
        source: *const c_char,
        callback: *const c_void,
        entry: *mut *const c_void,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut c_void;
    fn chaplain_holyc_free(module: *mut c_void);
}

// The upstream x64 emitter uses SysV for code it generates. The Rust host
// uses the OS C ABI for the compiler DLL, including on Windows.
#[cfg(target_arch = "x86_64")]
type Entry =
    unsafe extern "sysv64" fn(*mut u64, f32, u64, u64, u64, u64, u64, u64, u64, u64) -> f32;
#[cfg(target_arch = "aarch64")]
type Entry = unsafe extern "C" fn(*mut u64, f32, u64, u64, u64, u64, u64, u64, u64, u64) -> f32;

const ABI_ARGUMENTS: [u64; 8] = [1, 2, 3, 4, 5, 6, 0x1_0000_0007, 0x2_0000_0008];

fn accumulate(counter: *mut u64, value: f32, arguments: [u64; 8]) -> f32 {
    if arguments != ABI_ARGUMENTS {
        return f32::NAN;
    }
    // SAFETY: The caller passes a live, exclusively borrowed u64 to our test.
    unsafe { *counter = (*counter).wrapping_add(1) };
    value
}

#[cfg(target_arch = "x86_64")]
extern "sysv64" fn callback(
    counter: *mut u64,
    value: f32,
    a: u64,
    b: u64,
    c: u64,
    d: u64,
    e: u64,
    f: u64,
    g: u64,
    h: u64,
) -> f32 {
    accumulate(counter, value, [a, b, c, d, e, f, g, h])
}

#[cfg(target_arch = "aarch64")]
extern "C" fn callback(
    counter: *mut u64,
    value: f32,
    a: u64,
    b: u64,
    c: u64,
    d: u64,
    e: u64,
    f: u64,
    g: u64,
    h: u64,
) -> f32 {
    accumulate(counter, value, [a, b, c, d, e, f, g, h])
}

#[derive(Debug)]
struct Module {
    handle: NonNull<c_void>,
    entry: *const c_void,
}

impl Module {
    fn compile(source: &CStr) -> Result<Self, String> {
        let mut entry = ptr::null();
        let mut error = [0; 512];
        // SAFETY: The source is nul-terminated, the callback has the ABI of
        // generated code, and C may write only into the allocated outputs.
        let handle = unsafe {
            chaplain_holyc_compile(
                source.as_ptr(),
                callback as *const c_void,
                &mut entry,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        NonNull::new(handle)
            .map(|handle| Self { handle, entry })
            .ok_or_else(|| {
                // SAFETY: C uses snprintf into our zero-initialized buffer.
                unsafe { CStr::from_ptr(error.as_ptr()) }
                    .to_string_lossy()
                    .into_owned()
            })
    }

    unsafe fn run(&self, counter: &mut u64, input: f32) -> f32 {
        // SAFETY: This fixture defines ChaplainEntry with the Entry signature.
        // A shared borrow of the owner keeps the executable mapping live.
        let entry: Entry = unsafe { std::mem::transmute(self.entry) };
        let [a, b, c, d, e, f, g, h] = ABI_ARGUMENTS;
        unsafe { entry(counter, input, a, b, c, d, e, f, g, h) }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: This is the unique owner of the handle returned by C.
        unsafe { chaplain_holyc_free(self.handle.as_ptr()) };
    }
}

#[cfg(windows)]
fn page_state(address: *const c_void) -> (u32, u32) {
    use std::mem::{MaybeUninit, size_of};

    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: *mut c_void,
        allocation_base: *mut c_void,
        allocation_protect: u32,
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualQuery(
            address: *const c_void,
            output: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
    }

    let mut output = MaybeUninit::uninit();
    let length = size_of::<MemoryBasicInformation>();
    // SAFETY: VirtualQuery receives writable storage and does not dereference
    // the queried address. Check that it initialized the complete structure.
    assert_eq!(
        unsafe { VirtualQuery(address, output.as_mut_ptr(), length) },
        length
    );
    let output = unsafe { output.assume_init() };
    (output.state, output.protect)
}

#[cfg(target_os = "linux")]
fn page_permissions(address: *const c_void) -> Option<String> {
    std::fs::read_to_string("/proc/self/maps")
        .unwrap()
        .lines()
        .find_map(|line| {
            let mut columns = line.split_whitespace();
            let (start, end) = columns.next()?.split_once('-')?;
            let start = usize::from_str_radix(start, 16).ok()?;
            let end = usize::from_str_radix(end, 16).ok()?;
            if (start..end).contains(&(address as usize)) {
                columns.next().map(str::to_owned)
            } else {
                None
            }
        })
}

const SOURCE: &CStr = c"
extern \"c\" F32 ChaplainCallback(U64 *counter, F32 value,
                                  U64 a, U64 b, U64 c, U64 d,
                                  U64 e, U64 f, U64 g, U64 h);

F32 ChaplainEntry(U64 *counter, F32 input,
                  U64 a, U64 b, U64 c, U64 d, U64 e, U64 f, U64 g, U64 h) {
    F32 one = 1;
    F32 increased = input + one;
    return ChaplainCallback(counter, increased - input, a, b, c, d, e, f, g, h);
}
";

fn numeric_case() {
    let module = Module::compile(SOURCE).expect("compile HolyC in memory");
    // SAFETY: the module's owner keeps its mappings live.
    let bytes = unsafe { chaplain_holyc_code_bytes(module.handle.as_ptr()) };
    assert!(
        (1..=8 << 20).contains(&bytes),
        "invalid mapped code size: {bytes}"
    );
    let address = module.entry;
    #[cfg(windows)]
    assert_eq!(
        page_state(address),
        (0x1000, 0x20),
        "committed PAGE_EXECUTE_READ"
    );
    #[cfg(target_os = "linux")]
    assert_eq!(page_permissions(address).as_deref(), Some("r-xp"));

    let mut counter = 0;
    for input in [42.0_f32, 16_777_216.0, f32::from_bits(1)] {
        let expected = ((input + 1.0) - input).to_bits();
        // SAFETY: SOURCE declares the exact Rust Entry ABI and signature.
        let actual = unsafe { module.run(&mut counter, input) }.to_bits();
        assert_eq!(actual, expected);
        println!("input={:08x} result={actual:08x}", input.to_bits());
    }
    assert_eq!(counter, 3, "three calls from HolyC to Rust");
    drop(module);
    #[cfg(windows)]
    assert_eq!(page_state(address).0, 0x10000, "MEM_FREE after release");
    #[cfg(target_os = "linux")]
    assert!(page_permissions(address).is_none(), "mapping released");
}

fn main() {
    // SAFETY: the version query has no arguments or preconditions.
    assert_eq!(unsafe { chaplain_holyc_abi_version() }, 2);
    numeric_case();
    let active = Module::compile(SOURCE).expect("first live module");
    let error = Module::compile(c"F32 ChaplainEntry() { return F32; }").unwrap_err();
    assert!(error.contains("Unexpected keyword: F32"), "{error}");
    println!("invalid source diagnostic: {error}");
    let error = Module::compile(
        c"
        extern \"c\" F32 fabsf(F32 value);
        F32 ChaplainEntry(F32 value) { return fabsf(value); }
    ",
    )
    .unwrap_err();
    assert!(error.contains("HolyC JIT failed"), "{error}");
    numeric_case();
    // SAFETY: active was compiled from SOURCE, with the expected ABI.
    let mut counter = 0;
    assert_eq!(unsafe { active.run(&mut counter, 42.0) }, 1.0);
    assert_eq!(counter, 1);
    drop(active);

    let mut modules: Vec<_> = (0..64).map(|_| Module::compile(SOURCE).unwrap()).collect();
    let error = Module::compile(SOURCE).unwrap_err();
    assert!(error.contains("module count limit"), "{error}");
    modules.pop();
    modules.push(Module::compile(SOURCE).expect("released module made room"));
    println!(
        "HolyC code survived another compile, recovered from invalid source, and released native mappings"
    );
}
