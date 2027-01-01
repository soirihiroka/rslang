// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-downstream-compiler-set.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    castable::ComPtr,
    downstream_compiler::{Compiler, DownstreamCompilerDesc, PassThrough},
    profile::SourceLanguage,
    shared_library::SharedLibraryInterface,
};

/// Compiler slots, per-language preferences and extra loaded libraries.
/// Declaration order keeps libraries alive through both sets of releases.
#[derive(Default)]
pub struct DownstreamCompilerSet {
    slots: Vec<Compiler>,
    count: usize,
    defaults: [Compiler; SourceLanguage::CountOf as usize],
    libraries: Vec<ComPtr<SharedLibraryInterface>>,
}
impl DownstreamCompilerSet {
    pub fn compilers(&self) -> &[Compiler] {
        &self.slots[..self.count]
    }
    pub fn compiler_descs(&self) -> Vec<DownstreamCompilerDesc> {
        self.compilers().iter().map(Compiler::desc).collect()
    }
    fn find_index(&self, desc: DownstreamCompilerDesc) -> Option<usize> {
        self.compilers().iter().position(|item| item.desc() == desc)
    }
    pub fn compiler(&self, desc: DownstreamCompilerDesc) -> Option<&Compiler> {
        self.find_index(desc).map(|i| &self.slots[i])
    }
    pub fn default_compiler(&self, language: SourceLanguage) -> &Compiler {
        &self.defaults[language as usize]
    }
    pub fn set_default_compiler(&mut self, language: SourceLanguage, compiler: &Compiler) {
        self.defaults[language as usize] = compiler.clone();
    }
    pub fn has_compiler(&self, kind: PassThrough) -> bool {
        self.compilers().iter().any(|item| item.desc().kind == kind)
    }
    pub fn add_compiler(&mut self, compiler: &Compiler) {
        let slot = self.find_index(compiler.desc()).unwrap_or(self.count);
        if slot == self.slots.len() {
            self.slots.push(compiler.clone());
        } else {
            self.slots[slot] = compiler.clone();
        }
        if slot == self.count {
            self.count += 1;
        }
    }
    pub fn remove(&mut self, kind: PassThrough) {
        // List::fastRemoveAt moves the final ComPtr by swapping its pointers.
        // Removed owners survive in inactive slots until overwritten or dropped.
        let mut i = 0;
        while i < self.count {
            if self.slots[i].desc().kind == kind {
                self.count -= 1;
                self.slots.swap(i, self.count);
            } else {
                i += 1;
            }
        }
    }
    pub fn clear(&mut self) {
        self.count = 0;
    }
    pub fn has_shared_library(&self, library: &ComPtr<SharedLibraryInterface>) -> bool {
        self.libraries
            .iter()
            .any(|item| item.get() == library.get())
    }
    pub fn add_shared_library(&mut self, library: &ComPtr<SharedLibraryInterface>) {
        assert!(!library.is_null());
        if !self.has_shared_library(library) {
            self.libraries.push(library.clone());
        }
    }
}
