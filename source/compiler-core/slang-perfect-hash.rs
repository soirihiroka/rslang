// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-perfect-hash.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{ffi::c_char, io::Write};

use crate::source_loc::c_string_prefix;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HashParams {
    pub salt_table: Vec<u32>,
    pub dest_table: Vec<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum HashFindResult {
    Success,
    NonUniqueKeys,
    UnavoidableHashCollision,
}

fn hash(word: &[u8], salt: u32, buckets: u32) -> usize {
    let value = word.iter().fold(salt, |value, &byte| {
        // Native C++ promotes char with the signedness of the host compiler's ABI.
        value.wrapping_mul(0x0100_0193) ^ (byte as c_char as i32 as u32)
    });
    (value % buckets) as usize
}

pub fn minimal_perfect_hash<B: AsRef<[u8]>>(
    strings: &[B],
    params: &mut HashParams,
) -> HashFindResult {
    for (index, string) in strings.iter().enumerate() {
        let prefix = c_string_prefix(string.as_ref());
        if strings[index + 1..]
            .iter()
            .any(|other| prefix == c_string_prefix(other.as_ref()))
        {
            return HashFindResult::NonUniqueKeys;
        }
    }

    assert!(strings.len() < u32::MAX as usize);
    let count = strings.len();
    let bucket_count = count as u32;
    let mut buckets: Vec<Vec<&[u8]>> = vec![Vec::new(); count];
    for string in strings {
        let string = string.as_ref();
        buckets[hash(string, 0, bucket_count)].push(string);
    }
    buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.len()));

    params.salt_table.clear();
    params.salt_table.resize(count, 0);
    params.dest_table.resize_with(count, Vec::new);
    for destination in &mut params.dest_table {
        destination.clear();
    }

    let mut reserved = vec![false; count];
    for bucket in buckets.iter().take_while(|bucket| !bucket.is_empty()) {
        let mut salt = 1_u32;
        loop {
            reserved.fill(false);
            let collision = bucket.iter().any(|word| {
                let index = hash(word, salt, bucket_count);
                if !params.dest_table[index].is_empty() || reserved[index] {
                    true
                } else {
                    reserved[index] = true;
                    false
                }
            });
            if !collision {
                break;
            }
            salt = salt.wrapping_add(1);
            if salt > 10_000_u32.wrapping_mul(bucket_count) {
                return HashFindResult::UnavoidableHashCollision;
            }
        }
        for word in bucket {
            params.salt_table[hash(word, 0, bucket_count)] = salt;
            params.dest_table[hash(word, salt, bucket_count)].extend_from_slice(word);
        }
    }
    HashFindResult::Success
}

pub fn perfect_hash_to_embeddable_cpp<B: AsRef<[u8]>>(
    params: &HashParams,
    value_type: &[u8],
    function_name: &[u8],
    values: &[B],
) -> Vec<u8> {
    let count = params.salt_table.len();
    assert_eq!(count, params.dest_table.len());
    assert_eq!(count, values.len());
    let value_type = c_string_prefix(value_type);
    let function_name = c_string_prefix(function_name);
    let mut cpp = b"bool ".to_vec();
    cpp.extend_from_slice(function_name);
    cpp.extend_from_slice(b"(const UnownedStringSlice& str, ");
    cpp.extend_from_slice(value_type);
    cpp.extend_from_slice(b"& value)\n{\n");

    writeln!(
        cpp,
        "    static const unsigned tableSalt[{}] = {{",
        count as i32
    )
    .unwrap();
    cpp.extend_from_slice(b"       ");
    for (index, salt) in params.salt_table.iter().enumerate() {
        write!(cpp, " {}", *salt as i32).unwrap();
        if index + 1 != count {
            cpp.push(b',');
            if index % 16 == 15 {
                cpp.extend_from_slice(b"\n       ");
            }
        }
    }
    cpp.extend_from_slice(b"\n    };\n\n    using KV = std::pair<const char*, ");
    cpp.extend_from_slice(value_type);
    cpp.extend_from_slice(b">;\n\n");
    writeln!(cpp, "    static const KV words[{}] =", count as i32).unwrap();
    cpp.extend_from_slice(b"    {\n");
    for (word, value) in params.dest_table.iter().zip(values) {
        cpp.extend_from_slice(b"        {\"");
        cpp.extend_from_slice(c_string_prefix(word));
        cpp.extend_from_slice(b"\", ");
        cpp.extend_from_slice(c_string_prefix(value.as_ref()));
        cpp.extend_from_slice(b"},\n");
    }

    cpp.extend_from_slice(
        b"    };\n\n    static const auto hash = [](const UnownedStringSlice& str, UInt32 salt){\n\
          \x20       UInt32 h = salt;\n\
          \x20       for (const char c : str)\n\
          \x20           h = (h * 0x01000193) ^ c;\n",
    );
    writeln!(cpp, "        return h % {};", count as i32).unwrap();
    cpp.extend_from_slice(
        b"    };\n\n    const auto i = hash(str, tableSalt[hash(str, 0)]);\n\
          \x20   if(str == words[i].first)\n\
          \x20   {\n\
          \x20       value = words[i].second;\n\
          \x20       return true;\n\
          \x20   }\n\
          \x20   else\n\
          \x20   {\n\
          \x20       return false;\n\
          \x20   }\n}\n\n",
    );
    cpp
}
