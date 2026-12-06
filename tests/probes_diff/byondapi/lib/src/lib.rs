//! byondapi test library: every `byond:` function here exercises one or more Byond_*
//! exports and returns a value the probe compares between dd.exe and rustyond. Results
//! never contain raw reference ids, which differ between the two servers.

#![allow(non_snake_case, clippy::missing_safety_doc, unused_unsafe, unused_doc_comments)]

use std::ffi::{CStr, CString, c_char, c_void};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct V {
    pub ty: u8,
    pub junk: [u8; 3],
    pub data: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Xyz {
    x: i16,
    y: i16,
    z: i16,
    junk: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PixLoc {
    x: f32,
    y: f32,
    z: i16,
    junk: i16,
}

type Callback = extern "C" fn(*mut c_void) -> V;

#[cfg_attr(all(windows, target_arch = "x86"), link(name = "byondcore", kind = "raw-dylib", import_name_type = "undecorated"))]
#[cfg_attr(all(windows, not(target_arch = "x86")), link(name = "byondcore", kind = "raw-dylib"))]
unsafe extern "C" {
    fn Byond_LastError() -> *const c_char;
    fn Byond_GetVersion(version: *mut u32, build: *mut u32);
    fn Byond_GetDMBVersion() -> u32;
    fn ByondValue_Clear(v: *mut V);
    fn ByondValue_Type(v: *const V) -> u8;
    fn ByondValue_IsNull(v: *const V) -> bool;
    fn ByondValue_IsNum(v: *const V) -> bool;
    fn ByondValue_IsStr(v: *const V) -> bool;
    fn ByondValue_IsList(v: *const V) -> bool;
    fn ByondValue_IsTrue(v: *const V) -> bool;
    fn ByondValue_GetNum(v: *const V) -> f32;
    fn ByondValue_GetRef(v: *const V) -> u32;
    fn ByondValue_SetNum(v: *mut V, f: f32);
    fn ByondValue_SetStr(v: *mut V, s: *const c_char);
    fn ByondValue_SetStrId(v: *mut V, id: u32);
    fn ByondValue_SetRef(v: *mut V, ty: u8, r: u32);
    fn ByondValue_Equals(a: *const V, b: *const V) -> bool;
    fn Byond_ThreadSync(cb: Callback, data: *mut c_void, block: bool) -> V;
    fn Byond_GetStrId(s: *const c_char) -> u32;
    fn Byond_AddGetStrId(s: *const c_char) -> u32;
    fn Byond_ReadVar(loc: *const V, name: *const c_char, out: *mut V) -> bool;
    fn Byond_ReadVarByStrId(loc: *const V, name: u32, out: *mut V) -> bool;
    fn Byond_WriteVar(loc: *const V, name: *const c_char, val: *const V) -> bool;
    fn Byond_WriteVarByStrId(loc: *const V, name: u32, val: *const V) -> bool;
    fn Byond_CreateList(out: *mut V) -> bool;
    fn Byond_ReadList(loc: *const V, list: *mut V, len: *mut u32) -> bool;
    fn Byond_WriteList(loc: *const V, list: *const V, len: u32) -> bool;
    fn Byond_ReadListAssoc(loc: *const V, list: *mut V, len: *mut u32) -> bool;
    fn Byond_ReadListIndex(loc: *const V, idx: *const V, out: *mut V) -> bool;
    fn Byond_WriteListIndex(loc: *const V, idx: *const V, val: *const V) -> bool;
    fn Byond_ReadPointer(ptr: *const V, out: *mut V) -> bool;
    fn Byond_WritePointer(ptr: *const V, val: *const V) -> bool;
    fn Byond_CallProc(src: *const V, name: *const c_char, arg: *const V, n: u32, out: *mut V) -> bool;
    fn Byond_CallProcByStrId(src: *const V, name: u32, arg: *const V, n: u32, out: *mut V) -> bool;
    fn Byond_CallGlobalProc(name: *const c_char, arg: *const V, n: u32, out: *mut V) -> bool;
    fn Byond_CallGlobalProcByStrId(name: u32, arg: *const V, n: u32, out: *mut V) -> bool;
    fn Byond_ToString(src: *const V, buf: *mut c_char, len: *mut u32) -> bool;
    fn Byond_Return(waiting: *const V, val: *const V) -> bool;
    fn Byond_Block(a: *const Xyz, b: *const Xyz, list: *mut V, len: *mut u32) -> bool;
    fn ByondValue_IsType(src: *const V, ty: *const c_char) -> bool;
    fn Byond_Length(src: *const V, out: *mut V) -> bool;
    fn Byond_LocateIn(ty: *const V, list: *const V, out: *mut V) -> bool;
    fn Byond_LocateXYZ(xyz: *const Xyz, out: *mut V) -> bool;
    fn Byond_New(ty: *const V, arg: *const V, n: u32, out: *mut V) -> bool;
    fn Byond_NewArglist(ty: *const V, arglist: *const V, out: *mut V) -> bool;
    fn Byond_Refcount(src: *const V, out: *mut u32) -> bool;
    fn Byond_XYZ(src: *const V, out: *mut Xyz) -> bool;
    fn Byond_PixLoc(src: *const V, out: *mut PixLoc) -> bool;
    fn Byond_BoundPixLoc(src: *const V, dir: u8, out: *mut PixLoc) -> bool;
    fn ByondValue_IncRef(src: *const V);
    fn ByondValue_DecRef(src: *const V);
    fn ByondValue_DecTempRef(src: *const V);
    fn Byond_TestRef(src: *mut V) -> bool;
    fn Byond_CRASH(msg: *const c_char);
}

const NULL: V = V { ty: 0, junk: [0; 3], data: 0 };

fn cs(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn s(text: &str) -> V {
    let mut v = NULL;
    let c = cs(text);
    unsafe { ByondValue_SetStr(&mut v, c.as_ptr()) };
    v
}

fn n(x: f32) -> V {
    let mut v = NULL;
    unsafe { ByondValue_SetNum(&mut v, x) };
    v
}

fn last_error() -> String {
    let p = unsafe { Byond_LastError() };
    if p.is_null() { "<null>".into() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

fn err() -> V {
    s(&format!("ERR:{}", last_error()))
}

/// Text of a value through Byond_ToString, growing the buffer as the API asks.
fn text(v: &V) -> String {
    let mut len = 0u32;
    if unsafe { Byond_ToString(v, std::ptr::null_mut(), &mut len) } {
        return String::new();
    }
    if len == 0 {
        return format!("<tostring failed: {}>", last_error());
    }
    let mut buf = vec![0u8; len as usize];
    if !unsafe { Byond_ToString(v, buf.as_mut_ptr().cast(), &mut len) } {
        return format!("<tostring failed: {}>", last_error());
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

unsafe fn args<'a>(argc: u32, argv: *const V) -> &'a [V] {
    if argc == 0 || argv.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(argv, argc as usize) } }
}

fn arg(a: &[V], i: usize) -> V {
    a.get(i).copied().unwrap_or(NULL)
}

fn name_of(v: &V) -> CString {
    cs(&text(v))
}

fn bool_text(b: bool) -> V {
    n(if b { 1.0 } else { 0.0 })
}

/// A new list holding `items`.
fn list_of(items: &[V]) -> V {
    let mut l = NULL;
    unsafe {
        if !Byond_CreateList(&mut l) {
            return err();
        }
        if !Byond_WriteList(&l, items.as_ptr(), items.len() as u32) {
            return err();
        }
    }
    l
}

macro_rules! export {
    ($name:ident, |$a:ident| $body:block) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(argc: u32, argv: *const V) -> V {
            let $a = unsafe { args(argc, argv) };
            unsafe { $body }
        }
    };
}

export!(echo, |a| { arg(a, 0) });

export!(argcount, |a| { n(a.len() as f32) });

export!(kinds, |a| {
    let parts: Vec<String> = a
        .iter()
        .map(|v| {
            format!(
                "{:02x}:{}{}{}{}{}",
                ByondValue_Type(v),
                ByondValue_IsNull(v) as u8,
                ByondValue_IsNum(v) as u8,
                ByondValue_IsStr(v) as u8,
                ByondValue_IsList(v) as u8,
                ByondValue_IsTrue(v) as u8
            )
        })
        .collect();
    s(&parts.join(";"))
});

export!(nums, |a| {
    let mut sum = 0.0f32;
    let mut parts = Vec::new();
    for v in a {
        let x = ByondValue_GetNum(v);
        sum += x;
        let r = if ByondValue_IsNum(v) || ByondValue_IsNull(v) { ByondValue_GetRef(v).to_string() } else { "-".into() };
        parts.push(format!("{x}/{r}"));
    }
    s(&format!("{} sum={sum}", parts.join(",")))
});

export!(tostr, |a| {
    let parts: Vec<String> = a
        .iter()
        .map(|v| {
            let mut len = 1u32;
            let mut one = [0 as c_char; 1];
            let small = Byond_ToString(v, one.as_mut_ptr(), &mut len);
            format!("{}/{}:{}", small as u8, len, text(v))
        })
        .collect();
    s(&parts.join("|"))
});

export!(strids, |a| {
    let _ = a;
    let missing = Byond_GetStrId(cs("byondapi_probe_never_seen_9z").as_ptr());
    let added = Byond_AddGetStrId(cs("byondapi_probe_added_1").as_ptr());
    let again = Byond_GetStrId(cs("byondapi_probe_added_1").as_ptr());
    let mut v = NULL;
    ByondValue_SetStrId(&mut v, added);
    let mut none = NULL;
    ByondValue_SetStrId(&mut none, 0xFFFF);
    s(&format!(
        "missing={:x} same={} text={} type={:02x} none={:02x}/{}",
        missing,
        (added == again) as u8,
        text(&v),
        ByondValue_Type(&v),
        ByondValue_Type(&none),
        ByondValue_GetRef(&none)
    ))
});

export!(readvar, |a| {
    let mut out = NULL;
    if Byond_ReadVar(&arg(a, 0), name_of(&arg(a, 1)).as_ptr(), &mut out) { out } else { err() }
});

export!(readvar_id, |a| {
    let mut out = NULL;
    let id = Byond_GetStrId(name_of(&arg(a, 1)).as_ptr());
    if Byond_ReadVarByStrId(&arg(a, 0), id, &mut out) { out } else { err() }
});

export!(writevar, |a| {
    if Byond_WriteVar(&arg(a, 0), name_of(&arg(a, 1)).as_ptr(), &arg(a, 2)) { n(1.0) } else { err() }
});

export!(writevar_id, |a| {
    let id = Byond_AddGetStrId(name_of(&arg(a, 1)).as_ptr());
    if Byond_WriteVarByStrId(&arg(a, 0), id, &arg(a, 2)) { n(1.0) } else { err() }
});

export!(callproc, |a| {
    let mut out = NULL;
    let rest = if a.len() > 2 { &a[2..] } else { &[] };
    if Byond_CallProc(&arg(a, 0), name_of(&arg(a, 1)).as_ptr(), rest.as_ptr(), rest.len() as u32, &mut out) { out } else { err() }
});

export!(callproc_id, |a| {
    let mut out = NULL;
    let rest = if a.len() > 2 { &a[2..] } else { &[] };
    let id = Byond_GetStrId(name_of(&arg(a, 1)).as_ptr());
    if Byond_CallProcByStrId(&arg(a, 0), id, rest.as_ptr(), rest.len() as u32, &mut out) { out } else { err() }
});

export!(callglobal, |a| {
    let mut out = NULL;
    let rest = if a.len() > 1 { &a[1..] } else { &[] };
    if Byond_CallGlobalProc(name_of(&arg(a, 0)).as_ptr(), rest.as_ptr(), rest.len() as u32, &mut out) { out } else { err() }
});

export!(callglobal_id, |a| {
    let mut out = NULL;
    let rest = if a.len() > 1 { &a[1..] } else { &[] };
    let id = Byond_GetStrId(name_of(&arg(a, 0)).as_ptr());
    if Byond_CallGlobalProcByStrId(id, rest.as_ptr(), rest.len() as u32, &mut out) { out } else { err() }
});

export!(newobj, |a| {
    let mut out = NULL;
    let rest = if a.len() > 1 { &a[1..] } else { &[] };
    if Byond_New(&arg(a, 0), rest.as_ptr(), rest.len() as u32, &mut out) { out } else { err() }
});

export!(newarglist, |a| {
    let mut out = NULL;
    if Byond_NewArglist(&arg(a, 0), &arg(a, 1), &mut out) { out } else { err() }
});

export!(mklist, |a| { list_of(a) });

/// Byond_ReadList with a size query first; returns "need=N" and the items reversed.
export!(readlist, |a| {
    let l = arg(a, 0);
    let mut len = 0u32;
    let first = Byond_ReadList(&l, std::ptr::null_mut(), &mut len);
    if !first && len == 0 {
        return err();
    }
    let need = len;
    let mut items = vec![NULL; len as usize];
    if len > 0 && !Byond_ReadList(&l, items.as_mut_ptr(), &mut len) {
        return err();
    }
    items.truncate(len as usize);
    items.reverse();
    items.insert(0, s(&format!("first={} need={need}", first as u8)));
    list_of(&items)
});

export!(readassoc, |a| {
    let l = arg(a, 0);
    let mut len = 0u32;
    let first = Byond_ReadListAssoc(&l, std::ptr::null_mut(), &mut len);
    if !first && len == 0 {
        return err();
    }
    let need = len;
    let mut items = vec![NULL; len as usize];
    if len > 0 && !Byond_ReadListAssoc(&l, items.as_mut_ptr(), &mut len) {
        return err();
    }
    items.truncate(len as usize);
    items.insert(0, s(&format!("first={} need={need}", first as u8)));
    list_of(&items)
});

export!(writelist, |a| {
    let rest = if a.len() > 1 { &a[1..] } else { &[] };
    if Byond_WriteList(&arg(a, 0), rest.as_ptr(), rest.len() as u32) { n(1.0) } else { err() }
});

export!(listget, |a| {
    let mut out = NULL;
    if Byond_ReadListIndex(&arg(a, 0), &arg(a, 1), &mut out) { out } else { err() }
});

export!(listset, |a| {
    if Byond_WriteListIndex(&arg(a, 0), &arg(a, 1), &arg(a, 2)) { n(1.0) } else { err() }
});

export!(length, |a| {
    let mut out = NULL;
    if Byond_Length(&arg(a, 0), &mut out) { out } else { err() }
});

export!(locatein, |a| {
    let mut out = NULL;
    let list = arg(a, 1);
    let lp: *const V = if a.len() > 1 { &list } else { std::ptr::null() };
    if Byond_LocateIn(&arg(a, 0), lp, &mut out) { out } else { err() }
});

fn xyz_arg(a: &[V], i: usize) -> Xyz {
    let g = |k: usize| ByondValue_GetNumSafe(&arg(a, i + k)) as i16;
    Xyz { x: g(0), y: g(1), z: g(2), junk: 0 }
}

#[allow(non_snake_case)]
fn ByondValue_GetNumSafe(v: &V) -> f32 {
    unsafe { ByondValue_GetNum(v) }
}

export!(locatexyz, |a| {
    let mut out = NULL;
    let c = xyz_arg(a, 0);
    let ok = Byond_LocateXYZ(&c, &mut out);
    if ok { out } else { err() }
});

export!(block, |a| {
    let (c1, c2) = (xyz_arg(a, 0), xyz_arg(a, 3));
    let mut len = 0u32;
    let first = Byond_Block(&c1, &c2, std::ptr::null_mut(), &mut len);
    if !first && len == 0 {
        return err();
    }
    let need = len;
    let mut items = vec![NULL; len as usize];
    if len > 0 && !Byond_Block(&c1, &c2, items.as_mut_ptr(), &mut len) {
        return err();
    }
    items.truncate(len as usize);
    items.insert(0, s(&format!("first={} need={need}", first as u8)));
    list_of(&items)
});

export!(istype, |a| { bool_text(ByondValue_IsType(&arg(a, 0), name_of(&arg(a, 1)).as_ptr())) });

export!(xyz, |a| {
    let mut c = Xyz::default();
    if Byond_XYZ(&arg(a, 0), &mut c) { s(&format!("{},{},{}", c.x, c.y, c.z)) } else { err() }
});

export!(pixloc, |a| {
    let mut p = PixLoc::default();
    if Byond_PixLoc(&arg(a, 0), &mut p) { s(&format!("{},{},{}", p.x, p.y, p.z)) } else { err() }
});

export!(boundpixloc, |a| {
    let mut p = PixLoc::default();
    let dir = ByondValue_GetNum(&arg(a, 1)) as u8;
    if Byond_BoundPixLoc(&arg(a, 0), dir, &mut p) { s(&format!("{},{},{}", p.x, p.y, p.z)) } else { err() }
});

export!(refcount, |a| {
    let mut r = 0u32;
    if Byond_Refcount(&arg(a, 0), &mut r) { n(r as f32) } else { err() }
});

/// Refcount around an IncRef/DecRef pair: "before,after inc,after dec".
export!(increfs, |a| {
    let v = arg(a, 0);
    let mut r = [0u32; 3];
    Byond_Refcount(&v, &mut r[0]);
    ByondValue_IncRef(&v);
    Byond_Refcount(&v, &mut r[1]);
    ByondValue_DecRef(&v);
    Byond_Refcount(&v, &mut r[2]);
    ByondValue_DecTempRef(&v);
    s(&format!("{},{},{}", r[0], r[1], r[2]))
});

/// TestRef on the argument and on a forged reference of the same type.
export!(testref, |a| {
    let mut v = arg(a, 0);
    let ok = Byond_TestRef(&mut v);
    let mut bogus = NULL;
    ByondValue_SetRef(&mut bogus, ByondValue_Type(&arg(a, 0)), 0x00FF_FF00);
    let bad = Byond_TestRef(&mut bogus);
    s(&format!("{}:{:02x} {}:{:02x}", ok as u8, ByondValue_Type(&v), bad as u8, ByondValue_Type(&bogus)))
});

export!(equals, |a| { bool_text(ByondValue_Equals(&arg(a, 0), &arg(a, 1))) });

export!(version, |a| {
    let _ = a;
    let (mut v, mut b) = (0u32, 0u32);
    Byond_GetVersion(&mut v, &mut b);
    s(&format!("{v}.{b} dmb={}", Byond_GetDMBVersion()))
});

export!(crash, |a| {
    Byond_CRASH(name_of(&arg(a, 0)).as_ptr());
    s("after crash")
});

/// The error text of calls that must fail.
export!(errors, |a| {
    let _ = a;
    let mut out = NULL;
    let mut parts = Vec::new();
    let null = NULL;
    let num = n(3.0);
    parts.push(format!("readnull={}", Byond_ReadVar(&null, cs("x").as_ptr(), &mut out) as u8));
    parts.push(last_error());
    parts.push(format!("readnum={}", Byond_ReadVar(&num, cs("x").as_ptr(), &mut out) as u8));
    parts.push(last_error());
    parts.push(format!("callnull={}", Byond_CallProc(&null, cs("f").as_ptr(), std::ptr::null(), 0, &mut out) as u8));
    parts.push(last_error());
    parts.push(format!("global={}", Byond_CallGlobalProc(cs("no_such_proc_zz").as_ptr(), std::ptr::null(), 0, &mut out) as u8));
    parts.push(last_error());
    let mut len = 0u32;
    parts.push(format!("readlist={}/{len}", Byond_ReadList(&num, std::ptr::null_mut(), &mut len) as u8));
    parts.push(last_error());
    parts.push(format!("listget={}", Byond_ReadListIndex(&num, &num, &mut out) as u8));
    parts.push(last_error());
    parts.push(format!("ptr={}", Byond_ReadPointer(&num, &mut out) as u8));
    parts.push(last_error());
    parts.push(format!("wptr={}", Byond_WritePointer(&num, &num) as u8));
    parts.push(last_error());
    ByondValue_Clear(&mut out);
    s(&parts.join("|"))
});

struct SyncArgs {
    obj: V,
    name: CString,
}

extern "C" fn sync_read(data: *mut c_void) -> V {
    let a = unsafe { &*(data as *const SyncArgs) };
    let mut out = NULL;
    if unsafe { Byond_ReadVar(&a.obj, a.name.as_ptr(), &mut out) } { out } else { err() }
}

/// Byond_ThreadSync from the main thread runs the callback right away.
export!(threadsync, |a| {
    let mut sa = SyncArgs { obj: arg(a, 0), name: name_of(&arg(a, 1)) };
    Byond_ThreadSync(sync_read, (&mut sa as *mut SyncArgs).cast(), true)
});

macro_rules! export_await {
    ($name:ident, |$a:ident, $w:ident| $body:block) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(argc: u32, argv: *const V, $w: V) {
            let $a = unsafe { args(argc, argv) };
            unsafe { $body }
        }
    };
}

fn sum(a: &[V]) -> f32 {
    a.iter().map(|v| unsafe { ByondValue_GetNum(v) }).sum()
}

// byond,await: the proc sleeps until Byond_Return.
export_await!(aw_now, |a, waiting| {
    let r = n(sum(a));
    Byond_Return(&waiting, &r);
});

export_await!(aw_kind, |a, waiting| {
    let _ = a;
    let r = s(&format!("{:02x} list={} true={}", ByondValue_Type(&waiting), ByondValue_IsList(&waiting) as u8, ByondValue_IsTrue(&waiting) as u8));
    Byond_Return(&waiting, &r);
});

struct Sendable(V, f32);
unsafe impl Send for Sendable {}

extern "C" fn make_num(data: *mut c_void) -> V {
    n(unsafe { *(data as *const f32) })
}

// Returns from another thread: ThreadSync (blocking) makes the value, then Byond_Return.
export_await!(aw_thread, |a, waiting| {
    let job = Sendable(waiting, sum(a));
    std::thread::spawn(move || {
        let job = job;
        let mut total = job.1 * 10.0;
        let v = unsafe { Byond_ThreadSync(make_num, (&mut total as *mut f32).cast(), true) };
        unsafe {
            Byond_Return(&job.0, &v);
            ByondValue_DecRef(&v);
        }
    });
});

// Returns from another thread with a value made there (no other sync call).
export_await!(aw_thread_plain, |a, waiting| {
    let job = Sendable(waiting, sum(a));
    std::thread::spawn(move || {
        let job = job;
        let v = n(job.1 + 0.5);
        unsafe { Byond_Return(&job.0, &v) };
    });
});

/// ThreadSync without blocking from another thread, then Byond_Return from the callback.
extern "C" fn return_from_sync(data: *mut c_void) -> V {
    let job = unsafe { Box::from_raw(data as *mut Sendable) };
    let v = n(job.1 * 2.0);
    unsafe { Byond_Return(&job.0, &v) };
    NULL
}

export_await!(aw_thread_async, |a, waiting| {
    let job = Sendable(waiting, sum(a));
    std::thread::spawn(move || {
        let job = Box::new(job);
        unsafe { Byond_ThreadSync(return_from_sync, Box::into_raw(job).cast(), false) };
    });
});

/// A second Byond_Return on the same waiting proc fails.
export_await!(aw_twice, |a, waiting| {
    let one = n(1.0);
    let first = Byond_Return(&waiting, &one);
    let second = Byond_Return(&waiting, &one);
    let _ = (a, first, second);
    TWICE.store(u32::from(first) | (u32::from(second) << 1), std::sync::atomic::Ordering::SeqCst);
});

static TWICE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(99);

export!(twice_result, |a| {
    let _ = a;
    n(TWICE.load(std::sync::atomic::Ordering::SeqCst) as f32)
});

/// One value-taking call on a forged reference: `badref(type, op)`. Returns "1" when
/// the call succeeded, else "0:" and the error it left. dd.exe raises a runtime error
/// for some of these, so the probe makes one call per call_ext() inside a `try`.
export!(badref, |a| {
    let mut bogus = NULL;
    ByondValue_SetRef(&mut bogus, ByondValue_GetNum(&arg(a, 0)) as u8, 0x00FF_FF00);
    let mut out = NULL;
    let three = n(3.0);
    let mut len = 0u32;
    let mut xyz = Xyz::default();
    let mut rc = 0u32;
    let ok = match ByondValue_GetNum(&arg(a, 1)) as u32 {
        0 => Byond_ReadVar(&bogus, cs("foo").as_ptr(), &mut out),
        1 => Byond_WriteVar(&bogus, cs("foo").as_ptr(), &three),
        2 => Byond_CallProc(&bogus, cs("add").as_ptr(), std::ptr::null(), 0, &mut out),
        3 => Byond_ReadList(&bogus, std::ptr::null_mut(), &mut len),
        4 => Byond_WriteList(&bogus, &three, 1),
        5 => Byond_ReadListIndex(&bogus, &three, &mut out),
        6 => Byond_Length(&bogus, &mut out),
        7 => Byond_XYZ(&bogus, &mut xyz),
        8 => Byond_Refcount(&bogus, &mut rc),
        _ => false,
    };
    ByondValue_Clear(&mut out);
    s(&if ok { "1".to_owned() } else { format!("0:{}", last_error()) })
});

/// Worker-thread calls: `thread_start(obj, mode)` starts a thread and returns at once;
/// the thread makes one call that waits for the server thread. Mode 0: ReadVar.
/// Mode 1: a blocking ThreadSync. Mode 2: a non-blocking ThreadSync (its callback runs
/// later on the server thread). `thread_result()` reads what was logged so far.
static THREAD_LOG: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn log_line(line: String) {
    THREAD_LOG.lock().unwrap().push(line);
}

extern "C" fn sync_note(data: *mut c_void) -> V {
    let obj = unsafe { *(data as *const V) };
    let mut out = NULL;
    let ok = unsafe { Byond_ReadVar(&obj, cs("foo").as_ptr(), &mut out) };
    let t = if ok { text(&out) } else { last_error() };
    log_line(format!("async:{t}"));
    n(77.0)
}

export!(thread_start, |a| {
    THREAD_LOG.lock().unwrap().clear();
    let job = Sendable(arg(a, 0), ByondValue_GetNum(&arg(a, 1)));
    std::thread::spawn(move || {
        let job = job;
        let obj = job.0;
        if job.1 as u32 == 3 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Every line is formatted before the log is locked: text() makes a Byondapi
        // call that waits for the server thread, which may be in thread_result.
        match job.1 as u32 {
            0 => {
                let mut out = NULL;
                let ok = unsafe { Byond_ReadVar(&obj, cs("foo").as_ptr(), &mut out) };
                let t = if ok { text(&out) } else { last_error() };
                log_line(format!("read:{}:{t}", ok as u8));
            }
            1 => {
                let mut sa = SyncArgs { obj, name: cs("foo") };
                let v = unsafe { Byond_ThreadSync(sync_read, (&mut sa as *mut SyncArgs).cast(), true) };
                let line = format!("sync:{:02x}:{}", unsafe { ByondValue_Type(&v) }, unsafe { ByondValue_GetNum(&v) });
                log_line(line);
            }
            _ => {
                let boxed = Box::leak(Box::new(obj));
                let r = unsafe { Byond_ThreadSync(sync_note, (boxed as *mut V).cast(), false) };
                let line = format!("nonblock-ret:{:02x}", unsafe { ByondValue_Type(&r) });
                log_line(line);
            }
        }
    });
    n(1.0)
});

export!(thread_result, |a| {
    let _ = a;
    let mut log = THREAD_LOG.lock().unwrap().clone();
    // The non-blocking callback and the thread's own last line race; sort them.
    log.sort();
    s(&log.join("|"))
});
