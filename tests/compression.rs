use rslang::{
    deflate_compression_system::DeflateCompressionSystem,
    include_system::{FAIL, OK},
    lz4_compression_system::{
        CompressionStyle, CompressionSystem, CompressionSystemType, Lz4CompressionSystem,
    },
};

const TEXT: &[u8] = b"Some text to compress\0";

fn systems() -> [&'static CompressionSystem; 2] {
    [
        DeflateCompressionSystem::singleton(),
        Lz4CompressionSystem::singleton(),
    ]
}

#[test]
fn compression_round_trips_and_preserves_decode_size_behavior() {
    for system in systems() {
        for input in [b"".as_slice(), TEXT, b"a\0b\xffc"] {
            let blob = system
                .compress(&CompressionStyle::default(), input)
                .unwrap();
            let encoded = blob.buffer().unwrap();
            let mut decoded = vec![0; input.len()];
            assert_eq!(system.decompress(encoded, &mut decoded), OK);
            assert_eq!(decoded, input);

            let mut oversized = vec![0xA5; input.len() + 1];
            if system.system_type() == CompressionSystemType::DEFLATE {
                assert_eq!(system.decompress(encoded, &mut oversized), OK);
                assert_eq!(&oversized[..input.len()], input);
                assert_eq!(oversized[input.len()], 0xA5);
            } else {
                assert_eq!(system.decompress(encoded, &mut oversized), FAIL);
            }

            assert_eq!(system.decompress(&[0xFF], &mut decoded), FAIL);
            assert_eq!(system.decompress(&[], &mut decoded), FAIL);
        }
    }
}

#[cfg(target_os = "linux")]
mod parity {
    use std::{env, ffi::CString, mem, os::unix::ffi::OsStrExt, ptr};

    use rslang::{
        blob::{INVALID_ARG, SlangBlob},
        castable::{ComPtr, NO_INTERFACE},
        include_system::SlangResult,
        lz4_compression_system::CompressionStyleType,
        platform::SharedLibrary,
    };

    use super::*;

    type NativeSystem = unsafe extern "C" fn(u32) -> *mut CompressionSystem;
    type Describe = unsafe extern "C" fn(*mut CompressionSystem, *mut u32);
    type Compress = unsafe extern "C" fn(
        *mut CompressionSystem,
        *const CompressionStyle,
        *const u8,
        usize,
        *mut *mut SlangBlob,
    ) -> SlangResult;
    type Decompress = unsafe extern "C" fn(
        *mut CompressionSystem,
        *const u8,
        usize,
        *mut u8,
        usize,
    ) -> SlangResult;

    #[test]
    #[ignore = "requires a C++ caller built against pinned Slang's compression interfaces"]
    fn compressed_bytes_and_com_calls_match_pinned_slang() {
        let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let probe = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
        let get_native = probe.symbol(c"getNativeCompressionSystem");
        let describe = probe.symbol(c"describeCompressionSystem");
        let compress = probe.symbol(c"compressThroughInterface");
        let decompress = probe.symbol(c"decompressThroughInterface");
        for function in [get_native, describe, compress, decompress] {
            assert!(!function.is_null());
        }
        let get_native: NativeSystem = unsafe { mem::transmute(get_native) };
        let describe: Describe = unsafe { mem::transmute(describe) };
        let compress: Compress = unsafe { mem::transmute(compress) };
        let decompress: Decompress = unsafe { mem::transmute(decompress) };

        let mut state = 0x8c13_0d5f_u32;
        let large: Vec<_> = (0..70_000)
            .map(|index| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                if index % 2048 < 1024 {
                    0xab
                } else {
                    state as u8
                }
            })
            .collect();
        let styles = [
            CompressionStyle::default(),
            CompressionStyle {
                kind: CompressionStyleType::BEST_SPEED,
                level: 1.0,
            },
            CompressionStyle {
                kind: CompressionStyleType::BEST_COMPRESSION,
                level: 1.0,
            },
            CompressionStyle {
                kind: CompressionStyleType::LEVEL,
                level: 0.375,
            },
        ];

        for rust in systems() {
            let kind = rust.system_type().0 as u32;
            let rust = ptr::from_ref(rust).cast_mut();
            let native = unsafe { get_native(kind) };
            assert!(!native.is_null());
            assert_eq!(native, unsafe { get_native(kind) });
            let mut expected = [0; 14];
            let mut actual = [0; 14];
            unsafe {
                describe(native, expected.as_mut_ptr());
                describe(rust, actual.as_mut_ptr());
            }
            assert_eq!(
                expected,
                [
                    kind,
                    size_of::<CompressionStyle>() as u32,
                    align_of::<CompressionStyle>() as u32,
                    mem::offset_of!(CompressionStyle, level) as u32,
                    CompressionStyleType::DEFAULT.0 as u32,
                    1.0_f32.to_bits(),
                    1,
                    1,
                    0,
                    1,
                    0,
                    1,
                    NO_INTERFACE as u32,
                    1,
                ]
            );
            assert_eq!(actual, expected);

            let compare_decode = |encoded: &[u8], size: usize| {
                let decode = |system| {
                    let empty_input = 0u8;
                    let input = if encoded.is_empty() {
                        &raw const empty_input
                    } else {
                        encoded.as_ptr()
                    };
                    let mut output = vec![0xA5; size];
                    let mut empty_output = 0u8;
                    let destination = if size == 0 {
                        &raw mut empty_output
                    } else {
                        output.as_mut_ptr()
                    };
                    let status =
                        unsafe { decompress(system, input, encoded.len(), destination, size) };
                    (status, output)
                };
                let expected = decode(native);
                let actual = decode(rust);
                assert_eq!(actual, expected, "decoder output size {size}");
                actual
            };
            for input in [b"".as_slice(), TEXT, b"a\0b\xffc", large.as_slice()] {
                let empty_input = 0u8;
                let source = if input.is_empty() {
                    &raw const empty_input
                } else {
                    input.as_ptr()
                };
                let mut default_bytes = Vec::new();
                for (index, style) in styles.iter().enumerate() {
                    let mut expected = ComPtr::default();
                    let mut actual = ComPtr::default();
                    unsafe {
                        assert_eq!(
                            compress(native, style, source, input.len(), expected.write_ref()),
                            OK
                        );
                        assert_eq!(
                            compress(rust, style, source, input.len(), actual.write_ref()),
                            OK
                        );
                    }
                    let encoded = expected.buffer().unwrap();
                    assert_eq!(actual.buffer().unwrap(), encoded);
                    if index == 0 {
                        default_bytes.extend_from_slice(encoded);
                    } else {
                        assert_eq!(encoded, default_bytes);
                    }
                }

                let (status, actual) = compare_decode(&default_bytes, input.len());
                assert_eq!(status, OK);
                assert_eq!(actual, input);
                compare_decode(&default_bytes, input.len() + 1);
                if !input.is_empty() {
                    compare_decode(&default_bytes, input.len() - 1);
                }
                compare_decode(&[0xFF], input.len());
                compare_decode(&default_bytes[..default_bytes.len() / 2], input.len());
                default_bytes.push(0xA5);
                let (trailing_status, trailing_output) =
                    compare_decode(&default_bytes, input.len());
                if kind == CompressionSystemType::DEFLATE.0 as u32 {
                    assert_eq!(trailing_status, OK);
                    assert_eq!(trailing_output, input);
                } else {
                    assert_eq!(trailing_status, FAIL);
                }
            }

            let mut blob = ComPtr::default();
            unsafe {
                assert_eq!(
                    compress(rust, ptr::null(), ptr::null(), 0, blob.write_ref()),
                    OK
                );
                let encoded = blob.buffer().unwrap();
                assert_eq!(
                    decompress(rust, encoded.as_ptr(), encoded.len(), ptr::null_mut(), 0),
                    OK
                );
                assert_eq!(
                    decompress(rust, ptr::null(), 1, ptr::null_mut(), 0),
                    INVALID_ARG
                );
            }
        }

        let lz4 = Lz4CompressionSystem::singleton();
        let existing = lz4.compress(&CompressionStyle::default(), TEXT).unwrap();
        let mut out = existing.get();
        let rust = ptr::from_ref(lz4).cast_mut();
        let too_large = i32::MAX as usize + 1;
        unsafe {
            assert_eq!(
                compress(rust, ptr::null(), TEXT.as_ptr(), too_large, &mut out),
                FAIL
            );
            assert_eq!(out, existing.get());
            assert_eq!(
                decompress(rust, TEXT.as_ptr(), too_large, ptr::null_mut(), 0),
                FAIL
            );
        }
    }
}
