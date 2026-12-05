use std::{
    env,
    fmt::Write as _,
    mem::{align_of, size_of},
    process::Command,
    ptr, slice,
};

use rslang::offset_container::{
    MAX_OFFSET, MemoryOffsetBase, Offset32Array, Offset32Ptr, OffsetContainer, OffsetString,
    START_OFFSET,
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Record {
    text: Offset32Ptr<OffsetString>,
    values: Offset32Array<u32>,
    id: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PaddedRecord {
    tag: u8,
    padding: [u8; 3],
    value: u32,
}

fn hex(out: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
}

fn bit(value: bool) -> u8 {
    u8::from(value)
}

fn print_size_encoding(out: &mut String) {
    for length in [
        0, 1, 251, 252, 255, 256, 65535, 65536, 16777215, 16777216, MAX_OFFSET,
    ] {
        let mut bytes = [0; OffsetString::MAX_SIZE_ENCODING];
        let used = OffsetString::encode_size(length, &mut bytes);
        let (decoded, rest) = OffsetString::decode_size(&bytes[..used]).unwrap();
        assert!(rest.is_empty());
        hex(out, &bytes[..used]);
        writeln!(
            out,
            ":{decoded}:{}",
            OffsetString::allocation_size(length).unwrap()
        )
        .unwrap();
    }
}

fn print_record(out: &mut String) {
    let mut container = OffsetContainer::new();
    let base = container.as_base();
    writeln!(
        out,
        "{}:{}:{}",
        base.bytes().len(),
        container.capacity(),
        bit(base.first() == Some(base.bytes()[START_OFFSET as usize..].as_ptr().cast()))
    )
    .unwrap();

    let record = container.new_object::<Record>();
    let values = container.new_array::<u32>(3);
    let text = container.new_string(b"A\0B");
    {
        let item = unsafe { container.as_mut(record.as_reference()) };
        writeln!(
            out,
            "{}:{}:{}:{}:{}:{}",
            size_of::<Record>(),
            align_of::<Record>(),
            record.raw(),
            bit(item.text.is_null()),
            item.values.len(),
            item.id
        )
        .unwrap();
        *item = Record {
            text,
            values,
            id: -14,
        };
    }
    for (index, value) in values.iter().enumerate() {
        unsafe { *container.as_mut(value) = 17 + index as u32 };
    }
    write!(
        out,
        "{}:{}:{}:",
        values.begin().raw(),
        values.end().raw(),
        text.raw()
    )
    .unwrap();
    let base = container.as_base();
    let bytes = base.bytes();
    assert_eq!(bytes.len(), 8 + 16 + 12 + 5);
    // The record's four scalar fields, array elements, string and prefix fill this range.
    hex(out, unsafe {
        slice::from_raw_parts(bytes.as_ptr().cast(), bytes.len())
    });
    out.push('\n');

    let string = container.new_string(&[b'x'; 252]);
    let empty = container.new_c_string(Some(c""));
    let null = container.new_c_string(None);
    let relocated = container.allocate_and_zero(2500, 1).unwrap();
    let base = container.as_base();
    let string = unsafe { slice::from_raw_parts(base.as_raw(string).unwrap().cast(), 255) };
    let empty = unsafe { slice::from_raw_parts(base.as_raw(empty).unwrap().cast(), 2) };
    writeln!(
        out,
        "{}:{}:{}:{}:{}:{}:{}:{}",
        base.get_offset(string.as_ptr()).unwrap(),
        OffsetString::get_slice(string).unwrap().len(),
        base.get_offset(empty.as_ptr()).unwrap(),
        OffsetString::get_slice(empty).unwrap().len(),
        bit(null.is_null()),
        base.get_offset(relocated.as_ptr()).unwrap(),
        base.bytes().len(),
        container.capacity()
    )
    .unwrap();

    container.fix_alignment(32);
    let last = container.allocate_aligned(1024, 16).unwrap();
    let base = container.as_base();
    let item = unsafe { &*base.as_raw(record).unwrap() };
    let value = unsafe { *base.as_raw_reference(item.values.at(2)) };
    let string = unsafe { slice::from_raw_parts(base.as_raw(item.text).unwrap().cast(), 5) };
    write!(
        out,
        "{}:{}:{}:{}:{}:",
        base.get_offset(last.as_ptr()).unwrap(),
        base.bytes().len(),
        container.capacity(),
        item.id,
        value
    )
    .unwrap();
    hex(out, OffsetString::get_slice(string).unwrap());
    out.push(':');
    out.push_str(OffsetString::get_c_str(string).unwrap().to_str().unwrap());
    out.push('\n');

    let count = base.bytes().len();
    let original = base.bytes().as_ptr();
    for alignment in [0, 3, 5] {
        write!(
            out,
            "{}:",
            bit(container.allocate_aligned(1, alignment).is_none())
        )
        .unwrap();
    }
    if usize::BITS > u32::BITS {
        let wide_alignment = (1u64 << 33) as usize;
        write!(
            out,
            "{}:",
            bit(container.allocate_aligned(1, wide_alignment).is_none())
        )
        .unwrap();
    }
    let overflow = container.allocate(usize::MAX);
    let offset_overflow = container.allocate(MAX_OFFSET as usize);
    let huge = container.new_array::<u32>(MAX_OFFSET as usize);
    let zero = container.new_array::<u32>(0);
    let base = container.as_base();
    writeln!(
        out,
        "{}:{}:{}:{}:{}:{}",
        bit(overflow.is_none()),
        bit(offset_overflow.is_none()),
        huge.len(),
        zero.len(),
        bit(base.bytes().len() == count),
        bit(base.bytes().as_ptr() == original)
    )
    .unwrap();
}

fn print_padded_record(out: &mut String) {
    let mut container = OffsetContainer::new();
    let offset = container.new_object::<PaddedRecord>();
    let record = unsafe { container.as_mut(offset.as_reference()) };
    record.tag = 7;
    record.value = 0x1234_5678;
    let base = container.as_base();
    let storage = base.bytes();
    assert_eq!(storage.len(), 16);
    // The prefix and every byte of PaddedRecord, including its explicit padding, are initialized.
    let bytes = unsafe { slice::from_raw_parts(storage.as_ptr().cast(), storage.len()) }.to_vec();
    let mut reloaded = MemoryOffsetBase::default();
    reloaded.set(&bytes);
    let item = unsafe { reloaded.as_base().as_raw(offset).unwrap().read_unaligned() };
    hex(out, &bytes);
    writeln!(out, ":{}:{}", item.tag, item.value).unwrap();
}

fn print_bounds(out: &mut String) {
    let bytes = [0; 16];
    let mut memory = MemoryOffsetBase::default();
    let base = memory.as_base();
    write!(
        out,
        "{}:{}:",
        bit(base.first().is_none()),
        bit(base.as_raw(Offset32Ptr::<u8>::from_raw(1)).is_none())
    )
    .unwrap();
    memory.set(&bytes);
    let base = memory.as_base();
    for offset in [0, 8, 12, 13, 16, 17, MAX_OFFSET] {
        let pointer = Offset32Ptr::<u32>::from_raw(offset);
        write!(out, "{}:", bit(base.as_raw(pointer).is_some())).unwrap();
    }
    writeln!(
        out,
        "{}:{}",
        base.as_pointer(bytes[9..].as_ptr()).unwrap().raw(),
        base.get_offset(ptr::null::<u8>()).unwrap()
    )
    .unwrap();
}

#[test]
#[ignore = "requires the offset container probe built from pinned Slang"]
fn offset_encoding_allocation_and_bounds_match_pinned_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").unwrap();
    let output = Command::new(probe)
        .arg("offset-container")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let cpp = String::from_utf8(output.stdout).unwrap();
    let mut rust = String::new();
    print_size_encoding(&mut rust);
    print_record(&mut rust);
    print_padded_record(&mut rust);
    print_bounds(&mut rust);
    assert_eq!(rust.lines().count(), cpp.lines().count(), "{rust}\n{cpp}");
    for (index, (actual, expected)) in rust.lines().zip(cpp.lines()).enumerate() {
        assert_eq!(actual, expected, "offset container case {}", index + 1);
    }
}

#[test]
fn offset_string_views_reject_truncation_and_typed_allocations_stay_aligned() {
    assert!(OffsetString::decode_size(&[]).is_none());
    assert!(OffsetString::decode_size(&[255, 15, 0]).is_none());
    assert!(OffsetString::get_slice(&[4, b'a']).is_none());
    assert!(OffsetString::get_c_str(&[1, b'a']).is_none());

    #[repr(align(64))]
    #[derive(Clone, Copy, Default)]
    struct Aligned(u64);

    let mut container = OffsetContainer::new();
    let object = container.new_object::<Aligned>();
    unsafe { container.as_mut(object.as_reference()).0 = 19 };
    container.allocate(4096).unwrap();
    let record = container.as_base().as_raw(object).unwrap();
    assert!(record.is_aligned());
    assert_eq!(unsafe { (*record).0 }, 19);
}

#[test]
fn offset_reference_access_traps_at_the_end_of_an_array_or_buffer() {
    let array = Offset32Array::<u32>::new(Offset32Ptr::from_raw(START_OFFSET), 1);
    assert!(std::panic::catch_unwind(|| array.at(1)).is_err());

    let storage = [0; 16];
    let mut memory = MemoryOffsetBase::default();
    memory.set(&storage);
    let end = Offset32Ptr::<u32>::from_raw(16).as_reference();
    assert!(std::panic::catch_unwind(|| memory.as_base().as_raw_reference(end)).is_err());
}
