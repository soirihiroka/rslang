// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-markdown.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, c_char, c_int},
    ptr::NonNull,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarkdownCodeBlock {
    pub content: Vec<u8>,
    pub start_line: i32,
    pub start_column: i32,
}

pub fn has_literate_file_extension(path: &[u8]) -> bool {
    path.ends_with(b".md")
}

pub fn maybe_strip_literate_file_extension(path: &[u8]) -> &[u8] {
    path.strip_suffix(b".md").unwrap_or(path)
}

pub fn extract_slang_code_blocks(source: &[u8]) -> Vec<MarkdownCodeBlock> {
    let Some(document) = CmarkDocument::parse(source) else {
        return Vec::new();
    };

    let mut blocks = Vec::new();
    // The document owns every node and its string storage throughout this loop.
    // The output copies code bytes before the document is freed.
    unsafe {
        let mut next = cmark_node_first_child(document.0.as_ptr());
        while let Some(node) = NonNull::new(next) {
            let node = node.as_ptr();
            next = cmark_node_next(node);
            if cmark_node_get_type(node) != CMARK_NODE_CODE_BLOCK {
                continue;
            }
            let info = cmark_node_get_fence_info(node);
            if !info.is_null() && !matches!(CStr::from_ptr(info).to_bytes(), b"" | b"slang") {
                continue;
            }
            let literal = cmark_node_get_literal(node);
            if literal.is_null() {
                continue;
            }
            let (mut fence_length, mut fence_offset, mut fence_char) = (0, 0, 0);
            let fenced =
                cmark_node_get_fenced(node, &mut fence_length, &mut fence_offset, &mut fence_char)
                    != 0;
            blocks.push(MarkdownCodeBlock {
                content: CStr::from_ptr(literal).to_bytes().to_vec(),
                start_line: cmark_node_get_start_line(node) + i32::from(fenced),
                start_column: cmark_node_get_start_column(node),
            });
        }
    }
    blocks
}

struct CmarkDocument(NonNull<CmarkNode>);

impl CmarkDocument {
    fn parse(source: &[u8]) -> Option<Self> {
        let buffer = if source.is_empty() {
            c"".as_ptr()
        } else {
            source.as_ptr().cast()
        };
        // The pinned parser reads this buffer synchronously and owns the returned tree.
        let document = unsafe { cmark_parse_document(buffer, source.len(), CMARK_OPT_SOURCEPOS) };
        NonNull::new(document).map(Self)
    }
}

impl Drop for CmarkDocument {
    fn drop(&mut self) {
        // This is the sole owning handle returned by cmark_parse_document.
        unsafe { cmark_node_free(self.0.as_ptr()) };
    }
}

// The ABI declarations and values below come from the pinned cmark-gfm header.
const CMARK_OPT_SOURCEPOS: c_int = 1 << 1;
const CMARK_NODE_CODE_BLOCK: c_int = 0x8005;

#[repr(C)]
struct CmarkNode {
    _opaque: [u8; 0],
}

unsafe extern "C" {
    fn cmark_parse_document(buffer: *const c_char, len: usize, options: c_int) -> *mut CmarkNode;
    fn cmark_node_free(node: *mut CmarkNode);
    fn cmark_node_first_child(node: *mut CmarkNode) -> *mut CmarkNode;
    fn cmark_node_next(node: *mut CmarkNode) -> *mut CmarkNode;
    fn cmark_node_get_type(node: *mut CmarkNode) -> c_int;
    fn cmark_node_get_fence_info(node: *mut CmarkNode) -> *const c_char;
    fn cmark_node_get_literal(node: *mut CmarkNode) -> *const c_char;
    fn cmark_node_get_fenced(
        node: *mut CmarkNode,
        length: *mut c_int,
        offset: *mut c_int,
        character: *mut c_char,
    ) -> c_int;
    fn cmark_node_get_start_line(node: *mut CmarkNode) -> c_int;
    fn cmark_node_get_start_column(node: *mut CmarkNode) -> c_int;
}
