#![cfg(target_os = "linux")]

#[path = "parity/lexer/allocator-abi.rs"]
mod allocator_abi;

#[path = "parity/lexer/writer-abi.rs"]
mod writer_abi;

use std::{
    cell::Cell,
    ffi::{CStr, CString, c_void},
    mem,
    os::unix::ffi::OsStrExt,
    ptr,
};

use rslang::{
    blob::{
        ListBlob, RawBlob, ScopeBlob, ScopedAllocation, SlangBlob, StaticBlob, StringBlob,
        UnownedRawBlob,
    },
    castable::{
        BoxValue, BoxValueType, ComPtr, NO_INTERFACE, SlangCastable, SlangInterface, SlangUnknown,
        SlangUnknownVTable, SlangUuid, get_castable,
    },
};

const BYTES: &[u8] = b"A\0B\xff";
const FIRST: SlangUuid = SlangUuid::new(0x91234002, 0, 0, [0; 8]);
const SECOND: SlangUuid = SlangUuid::new(0x91234003, 0, 0, [0; 8]);

struct Probe(*mut c_void);

impl Probe {
    fn open() -> Self {
        let path = std::env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if library.is_null() {
            let diagnostic = unsafe { CStr::from_ptr(libc::dlerror()) };
            panic!("{}", diagnostic.to_string_lossy());
        }
        Self(library)
    }

    fn symbol(&self, name: &CStr) -> *mut c_void {
        let function = unsafe { libc::dlsym(self.0, name.as_ptr()) };
        assert!(
            !function.is_null(),
            "missing native ABI probe symbol {name:?}"
        );
        function
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        unsafe { libc::dlclose(self.0) };
    }
}

type NativeBlob = unsafe extern "C" fn(u32, *mut u64);
type InspectBlob = unsafe extern "C" fn(*mut SlangBlob, *mut u64);
type NativeFixture = unsafe extern "C" fn(*mut u64);
type InspectAdapter = unsafe extern "C" fn(*mut SlangCastable, *mut SlangUnknown, *mut u64);
type InspectBox = unsafe extern "C" fn(*mut SlangCastable, *mut u64);

fn bytes_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(14695981039346656037, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
    })
}

#[test]
#[ignore = "requires a C++ caller built against pinned Slang's public headers"]
fn native_caller_matches_blob_ownership_casts_and_buffers() {
    let probe = Probe::open();
    let native: NativeBlob = unsafe { mem::transmute(probe.symbol(c"inspectNativeBlob")) };
    let inspect: InspectBlob = unsafe { mem::transmute(probe.symbol(c"inspectBlob")) };
    let static_blob = StaticBlob::new(BYTES);
    for kind in 0..12 {
        let mut observed = [0; 27];
        let blob = match kind {
            0 => StringBlob::create(BYTES),
            1 => StringBlob::create(b""),
            2 => {
                let mut bytes = BYTES.to_vec();
                let blob = StringBlob::move_create(&mut bytes);
                observed[24] = bytes.len() as u64;
                blob
            }
            3 => ListBlob::create(&BYTES.repeat(4)),
            4 => {
                let mut bytes = [BYTES, b"\0"].concat();
                let blob = ListBlob::move_create_with_size(&mut bytes, BYTES.len());
                observed[24] = bytes.len() as u64;
                blob
            }
            5 => RawBlob::create(BYTES),
            6 => RawBlob::create(b""),
            7 => {
                let mut allocation = ScopedAllocation::default();
                let pointer = allocation.allocate_terminated(BYTES.len());
                assert!(!pointer.is_null());
                unsafe { ptr::copy_nonoverlapping(BYTES.as_ptr(), pointer, BYTES.len()) };
                let blob = unsafe { RawBlob::move_create(&mut allocation) };
                observed[24] = allocation.size_in_bytes() as u64;
                observed[25] = u64::from(blob.buffer_pointer() == pointer.cast_const());
                blob
            }
            8 => unsafe { UnownedRawBlob::create(BYTES.as_ptr(), BYTES.len()) },
            9 => unsafe { ComPtr::from_borrowed(static_blob.get()) },
            10 => {
                let original = StringBlob::create(BYTES);
                let scope = RawBlob::create(BYTES).query::<SlangUnknown>().unwrap();
                let blob = ScopeBlob::create(&original, &scope);
                observed[24] = u64::from(blob.buffer_pointer() == original.buffer_pointer());
                blob
            }
            11 => unsafe { UnownedRawBlob::create(ptr::null(), 0) },
            _ => unreachable!(),
        };
        let mut expected = [0; 27];
        unsafe {
            native(kind, expected.as_mut_ptr());
            inspect(blob.get(), observed.as_mut_ptr());
        }
        assert_eq!(observed, expected, "blob kind {kind}");
    }
}

#[repr(C)]
struct MockUnknown {
    interface: SlangUnknown,
    references: Cell<u32>,
    queries: Cell<u32>,
}

impl MockUnknown {
    const VTABLE: SlangUnknownVTable = SlangUnknownVTable {
        query_interface: Self::query_interface,
        add_ref: Self::add_ref,
        release: Self::release,
    };

    fn new() -> Self {
        Self {
            interface: SlangUnknown {
                vtable: &Self::VTABLE,
            },
            references: Cell::new(1),
            queries: Cell::new(0),
        }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> i32 {
        let object = unsafe { &*this.cast::<Self>() };
        object.queries.set(object.queries.get() + 1);
        if matches!(unsafe { *uuid }, SlangUnknown::UUID | FIRST | SECOND) {
            object.references.set(object.references.get() + 1);
            unsafe { out.write(this) };
            0
        } else {
            NO_INTERFACE
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let object = unsafe { &*this.cast::<Self>() };
        let count = object.references.get() + 1;
        object.references.set(count);
        count
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let object = unsafe { &*this.cast::<Self>() };
        let count = object.references.get() - 1;
        object.references.set(count);
        count
    }
}

#[repr(transparent)]
struct FixtureValue(u32);

impl BoxValueType for FixtureValue {
    const UUID: SlangUuid = SlangUuid::new(0x91234004, 0, 0, [0, 1, 2, 3, 4, 5, 6, 7]);
}

#[test]
#[ignore = "requires a C++ caller built against pinned Slang's public headers"]
fn native_caller_matches_adapter_cache_and_boxed_value_dispatch() {
    let probe = Probe::open();
    let native_adapter: NativeFixture =
        unsafe { mem::transmute(probe.symbol(c"inspectNativeAdapter")) };
    let inspect_adapter: InspectAdapter =
        unsafe { mem::transmute(probe.symbol(c"inspectAdapter")) };
    let native_box: NativeFixture =
        unsafe { mem::transmute(probe.symbol(c"inspectNativeBoxValue")) };
    let inspect_box: InspectBox = unsafe { mem::transmute(probe.symbol(c"inspectBoxValue")) };

    let mut mock = MockUnknown::new();
    let owner = unsafe { ComPtr::from_owned(ptr::from_mut(&mut mock).cast::<SlangUnknown>()) };
    let castable = get_castable(&owner);
    let mut adapter = [0; 13];
    let mut expected = [0; 13];
    unsafe {
        native_adapter(expected.as_mut_ptr());
        inspect_adapter(castable.get(), owner.get(), adapter.as_mut_ptr());
    }
    adapter[10] = u64::from(mock.queries.get());
    adapter[11] = u64::from(mock.references.get());
    drop(castable);
    adapter[12] = u64::from(mock.references.get());
    assert_eq!(adapter, expected);

    let boxed = BoxValue::create(FixtureValue(0xf00d));
    let castable = boxed.query::<SlangCastable>().unwrap();
    let mut observed = [0; 5];
    let mut expected = [0; 5];
    unsafe {
        native_box(expected.as_mut_ptr());
        inspect_box(castable.get(), observed.as_mut_ptr());
    }
    assert_eq!(observed, expected);
}

#[test]
#[ignore = "requires the pinned Slang allocation comparison library"]
fn checks_raw_allocation_and_aliased_output_against_native() {
    let probe = Probe::open();
    let native: NativeFixture =
        unsafe { mem::transmute(probe.symbol(c"inspectNativeRawAllocation")) };
    let mut expected = [0; 21];
    unsafe { native(expected.as_mut_ptr()) };
    let mut allocation = ScopedAllocation::default();
    let initial = allocation.allocate_terminated(BYTES.len());
    assert!(!initial.is_null());
    unsafe { ptr::copy_nonoverlapping(BYTES.as_ptr(), initial, BYTES.len()) };
    let mut actual = [0; 21];
    actual[0] = allocation.size_in_bytes() as u64;
    actual[1] = allocation.capacity_in_bytes() as u64;
    actual[2] = u64::from(unsafe { allocation.is_terminated() });
    allocation.reallocate(32);
    actual[3] = allocation.size_in_bytes() as u64;
    assert!(!allocation.data().is_null());
    actual[4] = bytes_hash(unsafe { std::slice::from_raw_parts(allocation.data(), 4) });
    let mut swapped = ScopedAllocation::default();
    allocation.swap(&mut swapped);
    actual[5] = u64::from(allocation.data().is_null());
    actual[6] = swapped.capacity_in_bytes() as u64;
    let pointer = swapped.detach();
    actual[7] = u64::from(swapped.data().is_null());
    unsafe { allocation.attach(pointer, 32) };
    actual[8] = u64::from(allocation.data() == pointer);
    actual[9] = u64::from(allocation.allocate_terminated(usize::MAX).is_null());
    actual[10] = allocation.size_in_bytes() as u64;
    actual[11] = allocation.capacity_in_bytes() as u64;

    let mut blob = RawBlob::create(BYTES);
    actual[12] = unsafe {
        RawBlob::try_create_raw(blob.buffer_pointer().cast(), blob.buffer_size(), &mut blob)
    } as u32 as u64;
    actual[13] = bytes_hash(blob.buffer().unwrap());
    actual[14] = unsafe { RawBlob::try_create_raw(ptr::null(), 1, &mut blob) } as u32 as u64;
    actual[15] = u64::from(blob.is_null());
    actual[16] = unsafe { RawBlob::try_create_raw(BYTES.as_ptr().cast(), usize::MAX, &mut blob) }
        as u32 as u64;
    actual[17] = u64::from(blob.is_null());
    unsafe { allocation.attach(ptr::null_mut(), 32) };
    allocation.reallocate(0);
    actual[18] = u64::from(!allocation.data().is_null());
    actual[19] = allocation.size_in_bytes() as u64;
    allocation.allocate(8);
    allocation.reallocate(0);
    actual[20] = u64::from(!allocation.data().is_null());
    assert_eq!(actual, expected);
}

// Compare names, invocation counts, elapsed milliseconds, summary text and the pinned COM ABI.
#[test]
#[ignore = "requires the pinned C++ caller"]
fn profiler_snapshot_matches_slang() {
    use rslang::performance_profiler::{PerformanceProfiler, SlangProfiler};
    use std::time::Duration;

    type Native = unsafe extern "C" fn(*mut u64, *mut u8, usize) -> usize;
    type Inspect = unsafe extern "C" fn(*mut SlangProfiler, *mut u64);
    let probe = Probe::open();
    let native: Native = unsafe { mem::transmute(probe.symbol(c"inspectNativeProfiler")) };
    let inspect: Inspect = unsafe { mem::transmute(probe.symbol(c"inspectProfiler")) };
    let mut expected = [0; 47];
    let mut summary = [0; 2048];
    let size = unsafe { native(expected.as_mut_ptr(), summary.as_mut_ptr(), summary.len()) };

    let a = CString::new("repeat").unwrap();
    let b = a.clone();
    let long = CString::new(vec![b'z'; 600]).unwrap();
    let profiler = PerformanceProfiler::default();
    for _ in 0..50 {
        profiler.enter_function(&a);
    }
    for _ in 0..51 {
        profiler.enter_function(&b);
    }
    profiler.enter_function(&long);
    let mut ctx = profiler.enter_function(c"timed");
    profiler.enter_function(c"");
    let mut report = b"prefix\n".to_vec();
    profiler.get_result(&mut report);
    ctx.start_time -= Duration::from_millis(2500);
    profiler.exit_function(ctx);
    let snapshot = profiler.snapshot();
    profiler.clear();
    profiler.get_result(&mut report);
    profiler.dispose();
    let mut observed = [0; 47];
    unsafe { inspect(snapshot.get(), observed.as_mut_ptr()) };
    let tls = PerformanceProfiler::get_profiler();
    tls.dispose();
    {
        rslang::slang_profile!();
    }
    {
        rslang::slang_profile!();
    }
    let scopes = tls.snapshot();
    observed[44] = scopes.entry_count() as u64;
    observed[45] = scopes.entry_invocation_times(0).into();
    observed[46] = u64::from(scopes.entry_name(0) == Some(c"profiler_snapshot_matches_slang"));
    tls.dispose();
    assert_eq!(observed, expected);
    assert_eq!(report, &summary[..size]);
}
