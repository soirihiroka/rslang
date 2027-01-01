// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-performance-profiler.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    cell::RefCell,
    ffi::{CStr, c_char, c_long, c_void},
    ptr,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};

// Match std::chrono::high_resolution_clock on the supported toolchains.
// GNU libstdc++ uses system_clock. MSVC and Apple libc++ use steady_clock.
#[cfg(not(target_env = "gnu"))]
use std::time::Instant as ProfileClock;
#[cfg(target_env = "gnu")]
use std::time::SystemTime as ProfileClock;

use indexmap::IndexMap;

use crate::{
    castable::{ComPtr, NO_INTERFACE, SlangInterface, SlangUnknownVTable, SlangUuid},
    include_system::{OK, SlangResult},
};

#[derive(Clone, Copy, Default)]
pub struct FuncProfileInfo {
    pub invocation_count: i32,
    pub duration_ns: i64,
}

#[derive(Clone, Copy)]
pub struct FuncProfileContext<'a> {
    pub name: &'a CStr,
    pub start_time: ProfileClock,
}

/// Slang uses the address of the function name as its key. Equal spellings
/// in distinct allocations must have separate entries in first-seen order.
#[derive(Default)]
pub struct PerformanceProfiler<'a> {
    data: RefCell<IndexMap<*const c_char, (&'a CStr, FuncProfileInfo)>>,
}

thread_local! {
    static PROFILER: Rc<PerformanceProfiler<'static>> = Rc::default();
}

impl PerformanceProfiler<'static> {
    pub fn get_profiler() -> Rc<Self> {
        PROFILER.with(Rc::clone)
    }
}

impl<'a> PerformanceProfiler<'a> {
    pub fn enter_function(&self, name: &'a CStr) -> FuncProfileContext<'a> {
        let mut data = self.data.borrow_mut();
        let (_, info) = data
            .entry(name.as_ptr())
            .or_insert((name, FuncProfileInfo::default()));
        info.invocation_count += 1;
        FuncProfileContext {
            name,
            start_time: ProfileClock::now(),
        }
    }

    pub fn exit_function(&self, context: FuncProfileContext<'_>) {
        let end = ProfileClock::now();
        #[cfg(target_env = "gnu")]
        let elapsed = match end.duration_since(context.start_time) {
            Ok(d) => d.as_nanos() as i64,
            Err(e) => -(e.duration().as_nanos() as i64),
        };
        #[cfg(not(target_env = "gnu"))]
        let elapsed = if end >= context.start_time {
            (end - context.start_time).as_nanos() as i64
        } else {
            -((context.start_time - end).as_nanos() as i64)
        };
        let mut data = self.data.borrow_mut();
        let (_, info) = data
            .get_mut(&context.name.as_ptr())
            .expect("profiled function must be active");
        info.duration_ns += elapsed;
    }

    pub fn get_result(&self, out: &mut Vec<u8>) {
        let mut buffer = [0 as c_char; 512];
        for &(name, info) in self.data.borrow().values() {
            let ms = (info.duration_ns / 1000) as f64 / 1000.0;
            let count = info.invocation_count;
            // SAFETY: both formats match the C arguments, and snprintf writes
            // at most 512 bytes, including the terminating NUL.
            let n = unsafe {
                if count > 50 {
                    libc::snprintf(
                        buffer.as_mut_ptr(),
                        buffer.len(),
                        c"[*] %30s \t%d \t%8.2fms \t%8.4fms/op\n".as_ptr(),
                        name.as_ptr(),
                        count,
                        ms,
                        ms / f64::from(count),
                    )
                } else {
                    libc::snprintf(
                        buffer.as_mut_ptr(),
                        buffer.len(),
                        c"[*] %30s \t%d \t%8.2fms\n".as_ptr(),
                        name.as_ptr(),
                        count,
                        ms,
                    )
                }
            };
            assert!(n >= 0);
            let line = unsafe { CStr::from_ptr(buffer.as_ptr()) };
            out.extend_from_slice(line.to_bytes());
        }
    }

    pub fn clear(&self) {
        self.data.borrow_mut().clear();
    }
    pub fn dispose(&self) {
        *self.data.borrow_mut() = IndexMap::new();
    }

    pub fn snapshot(&self) -> ComPtr<SlangProfiler> {
        let entries = self
            .data
            .borrow()
            .values()
            .map(|&(name, info)| {
                let mut bytes = [0u8; 256];
                let n = name.to_bytes().len().min(255);
                bytes[..n].copy_from_slice(&name.to_bytes()[..n]);
                ProfileInfo { name: bytes, info }
            })
            .collect();
        let snapshot = Box::new(Snapshot {
            interface: SlangProfiler {
                vtable: &PROFILER_VTABLE,
            },
            references: AtomicU32::new(1),
            entries,
        });
        unsafe { ComPtr::from_owned(Box::into_raw(snapshot).cast()) }
    }
}

#[must_use = "keep the profiling guard for the duration of the operation"]
pub struct PerformanceProfilerFuncRAIIContext {
    profiler: Rc<PerformanceProfiler<'static>>,
    context: FuncProfileContext<'static>,
}

impl PerformanceProfilerFuncRAIIContext {
    pub fn new(name: &'static CStr) -> Self {
        let profiler = PerformanceProfiler::get_profiler();
        let context = profiler.enter_function(name);
        Self { profiler, context }
    }
}

impl Drop for PerformanceProfilerFuncRAIIContext {
    fn drop(&mut self) {
        self.profiler.exit_function(self.context);
    }
}

#[macro_export]
macro_rules! slang_profile_section {
    ($name:ident) => {
        let _section = $crate::performance_profiler::PerformanceProfilerFuncRAIIContext::new(
            ::std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes())
                .unwrap(),
        );
    };
}

// Like C++ __func__, each function has one name with static storage duration.
// Only the macro uses this table. Direct calls retain the caller's pointer.
#[doc(hidden)]
pub fn function_name(marker: &'static str) -> &'static CStr {
    use std::{
        collections::HashMap,
        ffi::CString,
        sync::{LazyLock, Mutex},
    };
    static NAMES: LazyLock<Mutex<HashMap<&'static str, &'static CStr>>> =
        LazyLock::new(Default::default);
    let path = marker.strip_suffix("::marker").unwrap();
    let mut names = NAMES.lock().unwrap();
    *names.entry(path).or_insert_with(|| {
        let name = CString::new(path.rsplit("::").next().unwrap()).unwrap();
        Box::leak(name.into_boxed_c_str())
    })
}

#[macro_export]
macro_rules! slang_profile {
    () => {
        let _profile = {
            fn marker() {}
            static NAME: ::std::sync::OnceLock<&'static ::std::ffi::CStr> =
                ::std::sync::OnceLock::new();
            let name = NAME.get_or_init(|| {
                $crate::performance_profiler::function_name(::std::any::type_name_of_val(&marker))
            });
            $crate::performance_profiler::PerformanceProfilerFuncRAIIContext::new(name)
        };
    };
}

#[repr(C)]
pub struct SlangProfilerVTable {
    pub unknown: SlangUnknownVTable,
    pub get_entry_count: unsafe extern "system" fn(*mut c_void) -> usize,
    pub get_entry_name: unsafe extern "system" fn(*mut c_void, u32) -> *const c_char,
    pub get_entry_time_ms: unsafe extern "system" fn(*mut c_void, u32) -> c_long,
    pub get_entry_invocation_times: unsafe extern "system" fn(*mut c_void, u32) -> u32,
}

#[repr(C)]
pub struct SlangProfiler {
    pub vtable: *const SlangProfilerVTable,
}

unsafe impl SlangInterface for SlangProfiler {
    const UUID: SlangUuid = SlangUuid::new(
        0x197772c7,
        0x0155,
        0x4b91,
        [0x84, 0xe8, 0x66, 0x68, 0xba, 0xff, 0x06, 0x19],
    );
}

struct ProfileInfo {
    name: [u8; 256],
    info: FuncProfileInfo,
}

#[repr(C)]
struct Snapshot {
    interface: SlangProfiler,
    references: AtomicU32,
    entries: Vec<ProfileInfo>,
}

unsafe extern "system" fn query_interface(
    raw: *mut c_void,
    guid: *const SlangUuid,
    out: *mut *mut c_void,
) -> SlangResult {
    // SlangProfiler::getInterface recognizes only its own interface.
    if unsafe { *guid } != SlangProfiler::UUID {
        return NO_INTERFACE;
    }
    unsafe {
        add_ref(raw);
        *out = raw;
    }
    OK
}

unsafe extern "system" fn add_ref(raw: *mut c_void) -> u32 {
    let snapshot = unsafe { &*raw.cast::<Snapshot>() };
    snapshot.references.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn release(raw: *mut c_void) -> u32 {
    let snapshot = unsafe { &*raw.cast::<Snapshot>() };
    let count = snapshot.references.fetch_sub(1, Ordering::AcqRel) - 1;
    if count == 0 {
        unsafe { drop(Box::from_raw(raw.cast::<Snapshot>())) };
    }
    count
}

unsafe extern "system" fn get_entry_count(raw: *mut c_void) -> usize {
    let snapshot = unsafe { &*raw.cast::<Snapshot>() };
    snapshot.entries.len()
}

unsafe extern "system" fn get_entry_name(raw: *mut c_void, index: u32) -> *const c_char {
    let snapshot = unsafe { &*raw.cast::<Snapshot>() };
    snapshot
        .entries
        .get(index as usize)
        .map_or(ptr::null(), |entry| entry.name.as_ptr().cast())
}

unsafe extern "system" fn get_entry_time_ms(raw: *mut c_void, index: u32) -> c_long {
    let snapshot = unsafe { &*raw.cast::<Snapshot>() };
    snapshot
        .entries
        .get(index as usize)
        .map_or(0, |entry| (entry.info.duration_ns / 1_000_000) as c_long)
}

unsafe extern "system" fn get_entry_invocation_times(raw: *mut c_void, index: u32) -> u32 {
    let snapshot = unsafe { &*raw.cast::<Snapshot>() };
    snapshot
        .entries
        .get(index as usize)
        .map_or(0, |entry| entry.info.invocation_count as u32)
}

static PROFILER_VTABLE: SlangProfilerVTable = SlangProfilerVTable {
    unknown: SlangUnknownVTable {
        query_interface,
        add_ref,
        release,
    },
    get_entry_count,
    get_entry_name,
    get_entry_time_ms,
    get_entry_invocation_times,
};

impl ComPtr<SlangProfiler> {
    fn profiler_table(&self) -> &SlangProfilerVTable {
        assert!(!self.is_null());
        unsafe { &*(*self.get()).vtable }
    }

    pub fn entry_count(&self) -> usize {
        unsafe { (self.profiler_table().get_entry_count)(self.get().cast()) }
    }

    pub fn entry_name(&self, index: u32) -> Option<&CStr> {
        let name = unsafe { (self.profiler_table().get_entry_name)(self.get().cast(), index) };
        if name.is_null() {
            None
        } else {
            Some(unsafe { CStr::from_ptr(name) })
        }
    }

    pub fn entry_time_ms(&self, index: u32) -> c_long {
        unsafe { (self.profiler_table().get_entry_time_ms)(self.get().cast(), index) }
    }

    pub fn entry_invocation_times(&self, index: u32) -> u32 {
        unsafe { (self.profiler_table().get_entry_invocation_times)(self.get().cast(), index) }
    }
}
