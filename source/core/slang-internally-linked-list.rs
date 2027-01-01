// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-internally-linked-list.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::cell::Cell;

/// The link lives with the payload. Nodes need no separate allocation.
pub struct Node<'a, T> {
    pub value: T,
    next: Cell<Option<&'a Self>>,
}

impl<'a, T> Node<'a, T> {
    pub const fn new(value: T) -> Self {
        Self {
            value,
            next: Cell::new(None),
        }
    }
}

pub type InternallyLinkedListNode<'a, T> = Node<'a, T>;

pub struct InternallyLinkedList<'a, T> {
    first: Option<&'a Node<'a, T>>,
    last: Option<&'a Node<'a, T>>,
}

impl<T> Default for InternallyLinkedList<'_, T> {
    fn default() -> Self {
        Self {
            first: None,
            last: None,
        }
    }
}

impl<'a, T> InternallyLinkedList<'a, T> {
    pub fn first(&self) -> Option<&'a Node<'a, T>> {
        self.first
    }
    pub fn last(&self) -> Option<&'a Node<'a, T>> {
        self.last
    }

    /// A node may participate in only one chain at a time.
    pub fn add(&mut self, node: &'a Node<'a, T>) {
        self.link(node, node);
    }

    fn link(&mut self, first: &'a Node<'a, T>, last: &'a Node<'a, T>) {
        debug_assert_eq!(self.first.is_some(), self.last.is_some());
        if let Some(tail) = self.last {
            tail.next.set(Some(first));
        } else {
            self.first = Some(first);
        }
        self.last = Some(last);
    }

    pub fn insert_after(&mut self, existing: &'a Node<'a, T>, new: &'a Node<'a, T>) {
        if self.last.is_some_and(|n| std::ptr::eq(n, existing)) {
            self.add(new);
        } else {
            new.next.set(existing.next.replace(Some(new)));
        }
    }

    /// Splice the links in place. The source still refers to the same nodes.
    pub fn append(&mut self, other: &Self) {
        if let Some(first) = other.first {
            self.link(first, other.last.unwrap());
        }
    }

    pub fn iter(&self) -> Iter<'a, T> {
        Iter(self.first)
    }
}

pub struct Iter<'a, T>(Option<&'a Node<'a, T>>);

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a Node<'a, T>;

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.0?;
        self.0 = node.next.get();
        Some(node)
    }
}

impl<'a, T> IntoIterator for &InternallyLinkedList<'a, T> {
    type Item = &'a Node<'a, T>;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
