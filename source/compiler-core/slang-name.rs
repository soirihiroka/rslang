// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-name.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    borrow::Borrow,
    collections::HashSet,
    ffi::CStr,
    hash::{Hash, Hasher},
    sync::Arc,
};

/// An interned spelling. Name equality compares identity within a pool.
#[derive(Clone, Debug)]
pub struct Name(Arc<[u8]>);

impl Name {
    pub fn text(&self) -> &[u8] {
        spelling(&self.0)
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Name {}

/// Returns the owned spelling of a name, or an empty string for an absent name.
pub fn get_text(name: Option<&Name>) -> Vec<u8> {
    get_unowned_text(name).to_vec()
}

pub fn get_unowned_text(name: Option<&Name>) -> &[u8] {
    name.map_or(&[], Name::text)
}

pub fn get_c_str(name: Option<&Name>) -> Option<&CStr> {
    name.map(|name| CStr::from_bytes_until_nul(&name.0).expect("name storage ends in NUL"))
}

#[derive(Eq, PartialEq)]
struct NameBytes(Arc<[u8]>);

impl Borrow<[u8]> for NameBytes {
    fn borrow(&self) -> &[u8] {
        spelling(&self.0)
    }
}

impl Hash for NameBytes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        spelling(&self.0).hash(state);
    }
}

fn spelling(terminated: &[u8]) -> &[u8] {
    &terminated[..terminated.len() - 1]
}

#[derive(Default)]
pub struct NamePool {
    names: HashSet<NameBytes>,
}

impl NamePool {
    pub fn intern(&mut self, text: impl AsRef<[u8]>) -> Name {
        let text = text.as_ref();
        if let Some(name) = self.lookup(text) {
            return name;
        }
        let mut terminated = Vec::with_capacity(text.len() + 1);
        terminated.extend_from_slice(text);
        terminated.push(0);
        let name: Arc<[u8]> = terminated.into();
        self.names.insert(NameBytes(Arc::clone(&name)));
        Name(name)
    }

    pub fn lookup(&self, text: impl AsRef<[u8]>) -> Option<Name> {
        self.names
            .get(text.as_ref())
            .map(|entry| Name(Arc::clone(&entry.0)))
    }
}
