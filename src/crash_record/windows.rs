use std::ffi::c_void;
use std::fs::File;
use std::io::{Cursor, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

// Only the documented prefix of EXCEPTION_RECORD is needed.
#[repr(C)]
struct ExceptionRecord {
    code: u32,
    flags: u32,
    next: *const ExceptionRecord,
    address: *const c_void,
}

#[repr(C)]
struct ExceptionPointers {
    record: *const ExceptionRecord,
    context: *const c_void,
}

#[repr(C)]
struct MemoryRegion {
    base: *const c_void,
    allocation_base: *const c_void,
    allocation_protect: u32,
    partition: u16,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

type Filter = unsafe extern "system" fn(*const ExceptionPointers) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> Option<Filter>;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcess() -> isize;
    fn VirtualQuery(address: *const c_void, buffer: *mut MemoryRegion, size: usize) -> usize;
    fn K32GetMappedFileNameW(process: isize, address: *const c_void, name: *mut u16, max: u32) -> u32;
    fn WriteFile(
        file: *mut c_void,
        buffer: *const c_void,
        size: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
}

static FILE: OnceLock<File> = OnceLock::new();
static PREVIOUS: OnceLock<Option<Filter>> = OnceLock::new();
static REPORTING: AtomicBool = AtomicBool::new(false);

fn write_module(line: &mut impl Write, address: *const c_void) {
    let mut region = std::mem::MaybeUninit::uninit();
    let size = size_of::<MemoryRegion>();
    // SAFETY: VirtualQuery receives a valid output buffer and treats the address
    // as a query key. It does not dereference it.
    if unsafe { VirtualQuery(address, region.as_mut_ptr(), size) } != size {
        return;
    }
    // SAFETY: VirtualQuery reported that it filled the structure.
    let region = unsafe { region.assume_init() };
    if region.kind != 0x0100_0000 { // MEM_IMAGE
        return;
    }
    let _ = write!(line, " rva={:#x}", (address as usize).saturating_sub(region.allocation_base as usize));
    let mut path = [0u16; 512];
    // SAFETY: The current process and image mapping are inputs, and path is a
    // bounded writable buffer. This query does not use the DLL loader lock.
    let n = unsafe { K32GetMappedFileNameW(GetCurrentProcess(), region.allocation_base, path.as_mut_ptr(), path.len() as u32) };
    if n == 0 || n as usize >= path.len() {
        return;
    }
    let path = &path[..n as usize];
    if let Some(name) = path.rsplit(|c| *c == b'\\' as u16).next() {
        let _ = write!(line, " module=");
        for ch in char::decode_utf16(name.iter().copied()).take(48) {
            let ch = ch.ok().filter(|ch| !ch.is_control()).unwrap_or('?');
            let _ = write!(line, "{ch}");
        }
    }
}

pub(super) fn install(file: File) {
    if FILE.set(file).is_err() {
        return;
    }
    // SAFETY: The registered callback and pre-opened append handle live until process exit.
    let previous = unsafe { SetUnhandledExceptionFilter(Some(capture)) };
    let _ = PREVIOUS.set(previous);
}

unsafe extern "system" fn capture(info: *const ExceptionPointers) -> i32 {
    if !REPORTING.swap(true, Ordering::Relaxed) {
        // SAFETY: Windows supplies a live exception structure during this callback.
        let record = unsafe { info.as_ref().and_then(|info| info.record.as_ref()) };
        if let (Some(record), Some(file)) = (record, FILE.get()) {
            let tick = super::TICK.try_with(std::cell::Cell::get).unwrap_or_default();
            let proc = super::PROC.try_with(std::cell::Cell::get).unwrap_or_default();
            let mut buffer = [0; 512];
            let mut line = Cursor::new(buffer.as_mut_slice());
            // SAFETY: These Windows functions return identifiers for the calling process/thread.
            let (pid, tid) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
            let _ = write!(
                line,
                "native exception code={:#010x} pc={:p} pid={pid} tid={tid} tick={tick} proc={proc:?}",
                record.code, record.address
            );
            write_module(&mut line, record.address);
            let _ = writeln!(line);
            let len = line.position() as u32;
            let mut written = 0;
            // SAFETY: The handle is synchronous and stays open. WriteFile consumes the stack
            // buffer before it returns. There is no allocation or Rust lock in the fault path.
            unsafe {
                WriteFile(file.as_raw_handle(), buffer.as_ptr().cast(), len, &mut written, std::ptr::null_mut());
            }
        }
        REPORTING.store(false, Ordering::Relaxed);
    }
    if let Some(previous) = PREVIOUS.get().copied().flatten() {
        // SAFETY: This is the previous process filter supplied by Windows.
        unsafe { previous(info) }
    } else {
        0 // EXCEPTION_CONTINUE_SEARCH
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::process::CommandExt;

    const STATUS: u32 = 0xe152_4443;
    const CHILD: &str = "RUSTYOND_NATIVE_FAULT_TEST_CHILD";

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn RaiseException(code: u32, flags: u32, count: u32, arguments: *const usize);
        fn GetErrorMode() -> u32;
        fn SetErrorMode(mode: u32) -> u32;
    }

    #[test]
    fn native_fault_child() {
        if std::env::var_os(CHILD).is_none() {
            return;
        }
        super::super::install();
        super::super::tick(42);
        let _proc = super::super::ProcScope::enter(17);
        // SAFETY: The owned test child raises a noncontinuable software exception.
        // Suppress the OS error dialog for this child only.
        unsafe {
            SetErrorMode(GetErrorMode() | 0x0002);
            RaiseException(STATUS, 1, 0, std::ptr::null());
        }
        panic!("native fault unexpectedly returned");
    }

    #[test]
    fn native_fault_persists_context_and_exit_status() {
        let name = format!("rustdream-native-fault-{}.txt", std::process::id());
        let path = std::env::temp_dir().join(name);
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_record::windows::tests::native_fault_child", "--nocapture"])
            .env(CHILD, "1")
            .env("RUSTYOND_CRASH_LOG", &path)
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        let report = std::fs::read_to_string(&path);
        let _ = std::fs::remove_file(path);
        assert_eq!(result.status.code().map(|code| code as u32), Some(STATUS));
        let report = report.unwrap();
        assert!(report.contains("native exception code=0xe1524443"), "{report}");
        assert!(report.contains("tick=42 proc=Some(17)"), "{report}");
        assert!(report.contains(" rva=") && report.contains(" module="), "{report}");
    }
}
