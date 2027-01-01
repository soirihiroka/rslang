// Parity inputs for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    math_int_ops::{MathIntOps as M, MathIntResult as R, MathIntType as T, MathIntValue as V},
    random_generator::{self, Mt19937RandomGenerator, RandomGenerator},
};
use std::{fmt::Write as _, process::Command};

fn native_rows(mode: &str) -> String {
    let probe = std::env::var_os("SLANG_LEXER_PROBE").unwrap();
    let output = Command::new(probe).arg(mode).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn results(row: &mut String, values: impl IntoIterator<Item = R>) {
    for result in values {
        let ty = result.value.ty();
        write!(
            row,
            "{},{},{},{}\t",
            ty.width(),
            u8::from(ty.is_signed()),
            result.value.unsigned_value(),
            result.flags
        )
        .unwrap();
    }
}

#[test]
fn signed_remainder_and_wide_product_flags_are_independent_of_the_wrapped_value() {
    let min = V::new(T::INT64, i64::MIN);
    let minus_one = V::new(T::INT8, -1);
    assert_eq!(
        M::div(T::INT64, min, minus_one),
        R {
            value: min,
            flags: R::OVERFLOW | R::TARGET_DEFINED
        }
    );
    assert_eq!(
        M::rem(T::INT64, min, minus_one),
        R {
            value: V::new(T::INT64, 0),
            flags: R::TARGET_DEFINED
        }
    );
    let max = V::new(T::UINT64, u64::MAX);
    assert_eq!(
        M::mul(T::UINT64, max, max),
        R {
            value: V::new(T::UINT64, 1),
            flags: R::OVERFLOW
        }
    );
    assert_eq!(
        M::div(T::UINT64, min, V::default()),
        R {
            value: max,
            flags: R::UNDEFINED
        }
    );
}

#[test]
#[ignore = "requires pinned native core probe"]
fn integer_values_operations_and_flags_match_slang() {
    let reference = native_rows("math-int-ops");
    let mut lines = reference.lines();
    let types = [
        T::NULL,
        T::BOOL,
        T::INT8,
        T::INT16,
        T::INT32,
        T::INT64,
        T::UINT8,
        T::UINT16,
        T::UINT32,
        T::UINT64,
        T::new(1, true),
        T::new(7, true),
        T::new(37, false),
        T::new(63, true),
    ];
    let inputs = [
        0,
        1,
        2,
        7,
        8,
        31,
        32,
        63,
        64,
        127,
        128,
        255,
        256,
        0x7fffffff,
        0x80000000,
        0xabcdef0123456789,
        i64::MAX as u64,
        1 << 63,
        u64::MAX - 1,
        u64::MAX,
    ];
    let mut row = String::new();
    for a_type in types {
        for raw in inputs {
            let a = V::new(a_type, raw);
            row.clear();
            write!(
                row,
                "{a}\t{}{}{}{}",
                u8::from(a.has_value()),
                u8::from(a.is_zero()),
                u8::from(a.is_negative()),
                u8::from(a.is_positive())
            )
            .unwrap();
            assert_eq!(row, lines.next().unwrap(), "{a:?}");
            for b_type in [T::INT64, T::UINT64, T::INT8] {
                for y in inputs {
                    let b = V::new(b_type, y);
                    row.clear();
                    results(
                        &mut row,
                        [
                            M::comp_eql(a, b),
                            M::comp_neq(a, b),
                            M::comp_geq(a, b),
                            M::comp_leq(a, b),
                            M::comp_greater(a, b),
                            M::comp_less(a, b),
                            M::logical_not(a),
                            M::logical_and(a, b),
                            M::logical_or(a, b),
                            M::ternary_conditional(a, b, a),
                            M::cast_to_bool(a),
                        ],
                    );
                    assert_eq!(row, lines.next().unwrap(), "{a} and {b}");
                    for t in [a_type, b_type, T::UINT8, T::INT64] {
                        row.clear();
                        results(
                            &mut row,
                            [
                                M::cast(t, a),
                                M::add(t, a, b),
                                M::sub(t, a, b),
                                M::mul(t, a, b),
                                M::div(t, a, b),
                                M::rem(t, a, b),
                                M::neg(t, a),
                                M::bitwise_and(t, a, b),
                                M::bitwise_or(t, a, b),
                                M::bitwise_xor(t, a, b),
                                M::bitwise_not(t, a),
                                M::lsh(t, a, b),
                                M::rsh(t, a, b),
                            ],
                        );
                        assert_eq!(row, lines.next().unwrap(), "{a} and {b}, result {t:?}");
                    }
                }
            }
        }
        if a_type.width() != 0 {
            let limit = 2f64.powi(i32::from(a_type.width()) - i32::from(a_type.is_signed()));
            row.clear();
            results(
                &mut row,
                [
                    0.0,
                    -0.0,
                    0.1,
                    -0.9,
                    -1.5,
                    127.9,
                    255.99,
                    limit,
                    -limit,
                    limit.next_down(),
                    (-limit).next_down(),
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NAN,
                ]
                .map(|value| M::convert_float_value(a_type, value)),
            );
            assert_eq!(row, lines.next().unwrap(), "floats to {a_type:?}");
        }
    }
    assert_eq!(lines.next(), None);
}

#[test]
fn random_bulk_and_scalar_draws_match_across_twists() {
    let mut scalar = Mt19937RandomGenerator::default();
    let mut bulk = scalar.clone();
    let mut words = [0; 1250];
    bulk.next_int32s(&mut words);
    for value in words {
        assert_eq!(scalar.next_int32(), value);
    }
    bulk.reset(21452);
    assert_eq!(bulk.next_int32(), words[0]);
}

#[test]
#[ignore = "requires pinned native core probe"]
fn random_sequences_ranges_and_aligned_bytes_match_slang() {
    let reference = native_rows("random-generator");
    let mut lines = reference.lines();
    let mut initial = Mt19937RandomGenerator::default();
    assert_eq!(initial.next_int32().to_string(), lines.next().unwrap());
    for seed in [0, 1, -1, i32::MIN, i32::MAX, 21452] {
        let mut rng = random_generator::create(seed);
        let mut batch = [0; 623];
        rng.next_int32s(&mut batch);
        for value in batch {
            assert_eq!(value.to_string(), lines.next().unwrap(), "seed {seed}");
        }
        let mut copy = rng.clone();
        let mut more = [0; 630];
        copy.next_int32s(&mut more);
        for value in more {
            assert_eq!(
                format!("{value}\t{}", rng.next_int32()),
                lines.next().unwrap(),
                "seed {seed}"
            );
        }
        rng.reset(seed);
        for _ in 0..32 {
            let row = format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                rng.next_int64(),
                u8::from(rng.next_bool()),
                rng.next_unit_float32().to_bits(),
                rng.next_int32_up_to(1),
                rng.next_int64_up_to(i64::MAX),
                rng.next_int32_in_range(i32::MIN, i32::MAX),
                rng.next_uint32_in_range(3, u32::MAX),
                rng.next_int64_in_range(-1000000000000, 1234567890123),
                rng.next_int32_in_range(19, 17),
                rng.next_uint32_in_range(3, 4),
                rng.next_int64_in_range(6, 6),
                rng.next_int32_up_to(77)
            );
            assert_eq!(row, lines.next().unwrap(), "seed {seed}");
        }
        #[repr(align(4))]
        struct Buffer([u8; 24]);
        for offset in 0..4 {
            for size in 0..=19 {
                let mut data = Buffer([0; 24]);
                rng.next_data(&mut data.0[offset..offset + size]);
                let mut row = String::new();
                for byte in data.0 {
                    write!(row, "{byte}\t").unwrap();
                }
                write!(row, "{}", rng.next_uint32()).unwrap();
                assert_eq!(
                    row,
                    lines.next().unwrap(),
                    "seed {seed}, offset {offset}, size {size}"
                );
            }
        }
    }
    assert_eq!(lines.next(), None);
}
