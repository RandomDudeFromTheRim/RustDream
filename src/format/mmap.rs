//! Read-only file mapping for immutable DMB/RSC inputs.
//!
//! The runtime only reads these archives, and both are parsed through byte
//! slices. Mapping them keeps their bytes file-backed instead of charging the
//! process for a private copy of every compiled string, sound and icon.

use std::io;
use std::path::Path;

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(unix)]
use std::ffi::{c_char, c_int, c_void, CString};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;

#[cfg(windows)]
type Handle = *mut c_void;
#[cfg(windows)]
const INVALID_HANDLE_VALUE: Handle = usize::MAX as Handle;
#[cfg(windows)]
const GENERIC_READ: u32 = 0x8000_0000;
#[cfg(windows)]
const FILE_SHARE_READ: u32 = 0x0000_0001;
#[cfg(windows)]
const OPEN_EXISTING: u32 = 3;
#[cfg(windows)]
const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
#[cfg(windows)]
const PAGE_READONLY: u32 = 0x0000_0002;
#[cfg(windows)]
const FILE_MAP_READ: u32 = 0x0000_0004;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *mut c_void,
        disposition: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn CreateFileMappingW(
        file: Handle,
        security: *mut c_void,
        protect: u32,
        high: u32,
        low: u32,
        name: *const u16,
    ) -> Handle;
    fn MapViewOfFile(
        mapping: Handle,
        access: u32,
        high: u32,
        low: u32,
        bytes: usize,
    ) -> *const c_void;
    fn UnmapViewOfFile(base: *const c_void) -> i32;
    fn GetFileSizeEx(file: Handle, size: *mut i64) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

#[cfg(unix)]
const O_RDONLY: c_int = 0;
#[cfg(unix)]
const SEEK_SET: c_int = 0;
#[cfg(unix)]
const SEEK_END: c_int = 2;
#[cfg(unix)]
const PROT_READ: c_int = 1;
#[cfg(unix)]
const MAP_PRIVATE: c_int = 2;
#[cfg(unix)]
const MAP_FAILED: *mut c_void = usize::MAX as *mut c_void;

#[cfg(unix)]
unsafe extern "C" {
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn lseek(fd: c_int, offset: i64, whence: c_int) -> i64;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
}

pub(crate) struct MappedFile {
    ptr: *const u8,
    len: usize,
    #[cfg(windows)]
    mapping: *mut c_void,
}

// The mapping is immutable and never mutated through this handle.
unsafe impl Send for MappedFile {}
unsafe impl Sync for MappedFile {}

impl MappedFile {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        #[cfg(windows)]
        {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            let file = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ,
                    std::ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                )
            };
            if file == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }

            let empty = || Self {
                ptr: std::ptr::NonNull::<u8>::dangling().as_ptr(),
                len: 0,
                mapping: std::ptr::null_mut(),
            };

            let mut size = 0i64;
            if unsafe { GetFileSizeEx(file, &mut size) } == 0 || size <= 0 {
                unsafe { CloseHandle(file) };
                return Ok(empty());
            }

            let mapping = unsafe {
                CreateFileMappingW(
                    file,
                    std::ptr::null_mut(),
                    PAGE_READONLY,
                    0,
                    0,
                    std::ptr::null(),
                )
            };
            unsafe { CloseHandle(file) };
            if mapping.is_null() {
                return Err(io::Error::last_os_error());
            }

            let ptr = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
            if ptr.is_null() {
                let err = io::Error::last_os_error();
                unsafe { CloseHandle(mapping) };
                return Err(err);
            }
            Ok(Self {
                ptr: ptr as *const u8,
                len: size as usize,
                mapping,
            })
        }

        #[cfg(unix)]
        {
            let name = CString::new(path.as_os_str().as_bytes())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL"))?;
            let fd = unsafe { open(name.as_ptr(), O_RDONLY) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let len = unsafe { lseek(fd, 0, SEEK_END) };
            if len < 0 {
                let err = io::Error::last_os_error();
                unsafe { close(fd) };
                return Err(err);
            }
            unsafe { lseek(fd, 0, SEEK_SET) };
            if len == 0 {
                unsafe { close(fd) };
                return Ok(Self {
                    ptr: std::ptr::NonNull::<u8>::dangling().as_ptr(),
                    len: 0,
                });
            }
            let ptr = unsafe { mmap(std::ptr::null_mut(), len as usize, PROT_READ, MAP_PRIVATE, fd, 0) };
            unsafe { close(fd) };
            if ptr == MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            Ok(Self {
                ptr: ptr as *const u8,
                len: len as usize,
            })
        }
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for MappedFile {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            if !self.mapping.is_null() {
                unsafe {
                    UnmapViewOfFile(self.ptr as *const c_void);
                    CloseHandle(self.mapping);
                }
            }
        }
        #[cfg(unix)]
        {
            if self.len != 0 {
                unsafe { munmap(self.ptr as *mut c_void, self.len) };
            }
        }
    }
}
