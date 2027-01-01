// Native RTTI checks for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    blob::{INVALID_ARG, OUT_OF_MEMORY},
    include_system::OK,
    json_native::NativeOptional,
    json_value::JsonValue,
    make_struct_rtti,
    rtti_info::{
        Field, FieldDefault, GetRttiInfo, RttiInfo, Shape, StructBuilder, TypeFuncs, TypeFuncsMap,
    },
    rtti_util::*,
    slang_string::{SlangString, StringBuilder, UnownedStringSlice},
};
use std::{
    collections::HashMap,
    fmt::Write,
    mem::{MaybeUninit, offset_of, size_of_val},
    sync::Arc,
};

#[repr(C)]
struct Row {
    label: SlangString,
    values: RttiList<i32>,
}
make_struct_rtti!(Row,label:SlangString,values:RttiList<i32> =>Field::OPTIONAL);

#[test]
fn strided_records_share_strings_and_deep_copy_lists() {
    let ty = Row::rtti();
    assert!(ty.identical(&std::thread::spawn(Row::rtti).join().unwrap()));
    let Shape::Struct {
        fields,
        ignore_unknown_fields,
        ..
    } = &ty.shape
    else {
        unreachable!()
    };
    assert!(*ignore_unknown_fields);
    assert_eq!(fields[1].flags, Field::OPTIONAL);
    assert!(has_dtor(&ty) && !can_zero_init(&ty) && !can_memcpy(&ty));
    let rows = [
        Row {
            label: SlangString::new(b"abc"),
            values: vec![1, 2].into(),
        },
        Row {
            label: SlangString::new(b"def"),
            values: vec![3].into(),
        },
    ];
    let mut dst = MaybeUninit::<[Row; 2]>::uninit();
    let mut map = TypeFuncsMap::default();
    let stride = size_of::<Row>() as isize;
    unsafe {
        ctor_array(&mut map, &ty, dst.as_mut_ptr().cast(), stride, 2);
        assert!(is_default(FieldDefault::Normal, &ty, dst.as_ptr().cast()));
        copy_array(
            &mut map,
            &ty,
            dst.as_mut_ptr().cast(),
            rows.as_ptr().cast(),
            stride,
            2,
        );
        for (a, b) in dst.assume_init_ref().iter().zip(&rows) {
            assert_eq!(a.label.bytes().as_ptr(), b.label.bytes().as_ptr());
            assert_eq!(a.values.values(), b.values.values());
            assert_ne!(a.values.values().as_ptr(), b.values.values().as_ptr());
        }
        dtor_array(&mut map, &ty, dst.as_mut_ptr().cast(), stride, 2);
    }
    assert_eq!(
        Arc::strong_count(rows[0].label.representation().unwrap()),
        1
    );
}

#[test]
fn list_retains_initialized_capacity_after_shrinking() {
    let mut map = TypeFuncsMap::default();
    let ty = RttiList::<SlangString>::rtti();
    let mut dst = RttiList::from(vec![SlangString::new(b"old"), SlangString::new(b"tail")]);
    let original = dst.values()[1].clone();
    let src = RttiList::from(vec![SlangString::new(b"x")]);
    let funcs = map.get(&ty);
    unsafe {
        funcs.copy.unwrap()(
            &mut map,
            &ty,
            (&raw mut dst).cast(),
            (&raw const src).cast(),
            1,
        );
    }
    assert_eq!(dst.values(), src.values());
    assert_eq!(dst.capacity(), 2);
    assert_eq!(Arc::strong_count(original.representation().unwrap()), 2);
    drop(dst);
    assert_eq!(Arc::strong_count(original.representation().unwrap()), 1);
    let mut list = RttiList::<i32>::default();
    for (count, result) in [(-1, INVALID_ARG), (isize::MAX, OUT_OF_MEMORY), (3, OK)] {
        assert_eq!(
            unsafe { set_list_count(&mut map, &i32::rtti(), (&raw mut list).cast(), count) },
            result
        );
    }
    assert_eq!(list.values(), [0, 0, 0]);
}

#[test]
fn handles_registered_custom_types_and_optional_storage() {
    let mut map = TypeFuncsMap::default();
    let json = JsonValue::rtti();
    assert!(!map.get(&json).is_valid());
    let Shape::Other { funcs, .. } = &json.shape else {
        unreachable!()
    };
    map.add(&json, *funcs);
    let ty = NativeOptional::<JsonValue>::rtti();
    let mut dst = MaybeUninit::<NativeOptional<JsonValue>>::uninit();
    let source = NativeOptional::from(JsonValue::integer(99, Default::default()));
    let stride = size_of_val(&source) as isize;
    unsafe {
        ctor_array(&mut map, &ty, dst.as_mut_ptr().cast(), stride, 1);
        assert!(is_default(FieldDefault::Normal, &ty, dst.as_ptr().cast()));
        assert!(is_default(
            FieldDefault::Normal,
            &json,
            (&raw const dst.assume_init_ref().value).cast()
        ));
        copy_array(
            &mut map,
            &ty,
            dst.as_mut_ptr().cast(),
            (&raw const source).cast(),
            stride,
            1,
        );
        assert!(is_default(FieldDefault::One, &ty, dst.as_ptr().cast()));
        assert!(!dst.assume_init_ref().value.is_default());
        dtor_array(&mut map, &ty, dst.as_mut_ptr().cast(), stride, 1);
    }
}

fn describe(out: &mut String, ty: &RttiInfo, layout: bool) {
    let mut name = StringBuilder::default();
    ty.append(&mut name);
    write!(
        out,
        "{} {} ",
        std::str::from_utf8(name.bytes()).unwrap(),
        ty.kind as u8
    )
    .unwrap();
    if layout {
        write!(out, "{} {} ", ty.alignment, ty.size).unwrap();
    }
    for b in [
        ty.kind.is_integral(),
        ty.kind.is_float(),
        ty.kind.is_built_in(),
        ty.kind.is_named(),
    ] {
        write!(out, "{}", u8::from(b)).unwrap();
    }
    out.push(' ');
    for b in [
        can_memcpy(ty),
        can_zero_init(ty),
        has_dtor(ty),
        default_type_funcs(ty).is_valid(),
    ] {
        write!(out, "{}", u8::from(b)).unwrap();
    }
    out.push('\n');
}
fn numeric<T: Default + GetRttiInfo>(out: &mut String) {
    let ty = T::rtti();
    let mut storage = T::default();
    let ptr = (&raw mut storage).cast::<u8>();
    let value = |out: &mut String| unsafe {
        write!(
            out,
            "{} {}",
            as_double(&ty, ptr).to_bits(),
            u8::from(as_bool(&ty, ptr))
        )
        .unwrap();
        for default in [
            FieldDefault::Normal,
            FieldDefault::One,
            FieldDefault::MinusOne,
        ] {
            write!(out, "{}", u8::from(is_default(default, &ty, ptr))).unwrap();
        }
        out.push('\n');
    };
    if ty.kind.is_integral() {
        for n in [0, 1, -1, i64::MIN, i64::MAX, 4294967295] {
            assert_eq!(unsafe { set_int(n, &ty, ptr) }, OK);
            write!(out, "{} ", unsafe { get_int64(&ty, ptr) }).unwrap();
            value(out);
        }
    }
    for d in [0., -0., 1., -1., -13.75, 1.00000001, 4294967295.75] {
        assert_eq!(unsafe { set_from_double(d, &ty, ptr) }, OK);
        value(out);
    }
}

#[repr(C)]
struct Base {
    a: i32,
}
#[repr(C)]
struct Record {
    base: Base,
    value: f32,
}
fn arrays(out: &mut String, ty: &RttiInfo) {
    let mut map = TypeFuncsMap::default();
    let record = |a, value| Record {
        base: Base { a },
        value,
    };
    let source = [record(-1, 1.), record(2, 3.), record(-1, -0.25)];
    let mut dest = [record(20, 77.), record(21, 78.), record(22, 79.)];
    let show = |out: &mut String, rows: &[Record]| {
        for row in rows {
            writeln!(
                out,
                "{} {} {}",
                row.base.a,
                row.value.to_bits(),
                u8::from(unsafe {
                    is_default(FieldDefault::Normal, ty, std::ptr::from_ref(row).cast())
                })
            )
            .unwrap();
        }
    };
    let stride = size_of::<Record>() as isize;
    unsafe {
        ctor_array(&mut map, &i32::rtti(), dest.as_mut_ptr().cast(), stride, 3);
        show(out, &dest);
        let off = offset_of!(Record, value);
        copy_array(
            &mut map,
            &f32::rtti(),
            dest.as_mut_ptr().cast::<u8>().add(off),
            source.as_ptr().cast::<u8>().add(off),
            stride,
            3,
        );
        show(out, &dest);
        copy_array(
            &mut map,
            ty,
            dest.as_mut_ptr().cast(),
            source.as_ptr().cast(),
            stride,
            3,
        );
        show(out, &dest);
    }
    let ty = RttiList::<i32>::rtti();
    map.add(&i32::rtti(), TypeFuncs::for_type::<i32>());
    let funcs = map.get(&ty);
    let mut dst = RttiList::<i32>::default();
    for count in [5, 2, 3, 0] {
        let src = RttiList::from((0..count).map(|i| 10 * count + i).collect::<Vec<i32>>());
        unsafe {
            funcs.copy.unwrap()(
                &mut map,
                &ty,
                (&raw mut dst).cast(),
                (&raw const src).cast(),
                1,
            );
        }
        write!(out, "{} {}", dst.values().len(), dst.capacity()).unwrap();
        for x in dst.values() {
            write!(out, " {x}").unwrap();
        }
        out.push('\n');
    }
    for count in [-1, 0, 3, isize::MAX] {
        let mut fresh = RttiList::<i32>::default();
        let status =
            unsafe { set_list_count(&mut map, &i32::rtti(), (&raw mut fresh).cast(), count) };
        writeln!(
            out,
            "{status} {} {}",
            fresh.values().len(),
            fresh.capacity()
        )
        .unwrap();
    }
}

#[test]
#[ignore = "requires pinned native RTTI probe"]
fn reflected_values_and_metadata_match_slang() {
    let mut base = StructBuilder::<Base>::new("Base", None);
    base.add_field("a", i32::rtti(), 0, FieldDefault::MinusOne.combine(0));
    let mut child = StructBuilder::<Record>::new("Record", Some(base.make()));
    child.add_field(
        "value",
        f32::rtti(),
        offset_of!(Record, value),
        FieldDefault::One.combine(Field::OPTIONAL),
    );
    child.ignore_unknown_fields();
    let record = child.make();
    let mut out = String::new();
    for ty in [
        i32::rtti(),
        u32::rtti(),
        i64::rtti(),
        u64::rtti(),
        f32::rtti(),
        f64::rtti(),
        bool::rtti(),
        SlangString::rtti(),
        UnownedStringSlice::rtti(),
        <*const f32>::rtti(),
        Option::<Arc<i32>>::rtti(),
        <[[i32; 3]; 2]>::rtti(),
        RttiList::<SlangString>::rtti(),
        RttiList::<RttiList<f64>>::rtti(),
        NativeOptional::<i32>::rtti(),
        NativeOptional::<RttiList<i32>>::rtti(),
        record.clone(),
    ] {
        describe(&mut out, &ty, true);
    }
    describe(&mut out, &HashMap::<i32, SlangString>::rtti(), false);
    describe(&mut out, &JsonValue::rtti(), false);
    numeric::<i32>(&mut out);
    numeric::<u32>(&mut out);
    numeric::<i64>(&mut out);
    numeric::<u64>(&mut out);
    numeric::<f32>(&mut out);
    numeric::<f64>(&mut out);
    arrays(&mut out, &record);
    let native = std::process::Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("rtti")
        .output()
        .unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(out, String::from_utf8(native.stdout).unwrap());
}

#[test]
fn recursive_descriptors_resolve_to_the_published_record() {
    #[repr(C)]
    struct Node {
        next: *const Node,
        children: RttiList<Node>,
    }
    make_struct_rtti!(Node, next: *const Node, children: RttiList<Node>);
    let node = Node::rtti();
    let Shape::Struct { fields, .. } = &node.shape else {
        unreachable!()
    };
    let Shape::Pointer(next) = &fields[0].ty.shape else {
        unreachable!()
    };
    let Shape::List(child) = &fields[1].ty.shape else {
        unreachable!()
    };
    assert!(next().identical(&node));
    assert!(child().identical(&node));
    let mutable = <*mut Node>::rtti();
    assert!(!mutable.identical(&fields[0].ty));
    let Shape::Pointer(target) = &mutable.shape else {
        unreachable!()
    };
    assert!(target().identical(&node));
}

#[test]
fn zero_initialization_clears_padding_before_owning_fields() {
    #[repr(C)]
    struct Named {
        flag: bool,
        name: SlangString,
    }
    make_struct_rtti!(Named, flag: bool, name: SlangString);
    let mut records = MaybeUninit::<[Named; 2]>::uninit();
    let ty = Named::rtti();
    assert!(can_zero_init(&ty) && has_dtor(&ty));
    unsafe {
        let p = records.as_mut_ptr().cast::<u8>();
        p.write_bytes(0xcd, size_of::<[Named; 2]>());
        ctor_array(&mut TypeFuncsMap::default(), &ty, p, ty.size as isize, 2);
        for i in 0..2 {
            for j in 1..offset_of!(Named, name) {
                assert_eq!(*p.add(i * size_of::<Named>() + j), 0);
            }
        }
        for row in records.assume_init() {
            assert!(!row.flag && row.name.is_empty());
        }
    }
}

#[test]
fn failed_list_growth_releases_the_temporary_and_preserves_the_destination() {
    let mut map = TypeFuncsMap::default();
    let mut custom = TypeFuncs::for_type::<SlangString>();
    custom.copy = Some(|_, _, dst, src, _| {
        unsafe { (*dst.cast::<SlangString>()).clone_from(&*src.cast::<SlangString>()) };
        panic!("copy failed");
    });
    map.add(&SlangString::rtti(), custom);
    let info = RttiList::<SlangString>::rtti();
    let copy = map.get(&info).copy.unwrap();
    let mut dst = RttiList::from(vec![SlangString::new(b"original")]);
    let src = RttiList::from(vec![SlangString::new(b"clone"), SlangString::default()]);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        copy(
            &mut map,
            &info,
            (&raw mut dst).cast(),
            (&raw const src).cast(),
            1,
        );
    }));
    assert!(result.is_err());
    assert_eq!(dst.values()[0].bytes(), b"original");
    assert_eq!(
        Arc::strong_count(src.values()[0].representation().unwrap()),
        1
    );
}

#[test]
#[should_panic(expected = "field offset overflow")]
fn rejects_wrapping_field_offsets() {
    StructBuilder::<Base>::new("Base", None).add_field("a", i32::rtti(), usize::MAX, 0);
}
