// Exercises contracts from tools/slang-unit-test/unit-test-{free-list,memory-arena,slice-allocator}.cpp
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
use rslang::{
    free_list::FreeList,
    memory_arena::MemoryArena,
    random_generator::{DefaultRandomGenerator, RandomGenerator},
    slice_allocator::{SliceAllocator, SliceUtil},
};
use std::{ptr, slice};

#[test]
fn free_list_retains_live_values_across_random_reuse() {
    let mut pool = FreeList::default();
    pool.init(size_of::<i32>(), size_of::<usize>(), 10);
    let mut rng = DefaultRandomGenerator::new(0x24343);
    let mut live = Vec::new();
    for value in 0..1000i32 {
        for _ in 0..rng.next_int32_up_to(20) {
            let data = pool.allocate().cast::<i32>();
            assert!(!data.is_null());
            unsafe {
                data.write(value);
            }
            live.push((data, value));
        }
        for _ in 0..live.len().min(rng.next_int32_up_to(19) as usize) {
            let index = rng.next_int32_up_to(live.len() as i32) as usize;
            let (data, expected) = live.swap_remove(index);
            assert_eq!(unsafe { data.read() }, expected);
            assert!(pool.is_valid_allocation(data.cast()));
            unsafe {
                pool.deallocate(data.cast());
            }
            assert!(!pool.is_valid_allocation(data.cast()));
        }
    }
    pool.init(9, 8, 2);
    let first = pool.allocate();
    let second = pool.allocate();
    assert_eq!(second.addr() - first.addr(), 9);
    unsafe {
        pool.deallocate(second);
    }
    assert_eq!(pool.allocate(), second);
    pool.init(4, 128, 2);
    assert_eq!(pool.allocate().addr() % 128, 0);
}

#[test]
fn bulk_release_after_an_individual_free_never_reissues_a_live_slot() {
    let mut pool = FreeList::new(8, 8, 2);
    let a = pool.allocate();
    let b = pool.allocate();
    unsafe {
        pool.deallocate(a);
    }
    pool.deallocate_all();
    let first = pool.allocate();
    let second = pool.allocate();
    assert_eq!((first, second), (a, b));
    assert_ne!(first, second);
    assert!(pool.is_valid_allocation(first));
    assert!(pool.is_valid_allocation(second));
}

#[test]
fn arena_alignment_contents_and_rewind() {
    let mut rng = DefaultRandomGenerator::new(0x5346536a);
    for (mode, alignment) in [1, 32, MemoryArena::MIN_ALIGNMENT, 16]
        .into_iter()
        .enumerate()
    {
        let mut arena = MemoryArena::new(1024, alignment);
        let mut live: Vec<(*mut u8, usize, u8)> = Vec::new();
        for i in 0..10000 {
            let action = rng.next_int32() & 0x3ff;
            if action < 5 && !live.is_empty() {
                match action {
                    0 => assert!(
                        arena.calc_total_memory_allocated() >= arena.calc_total_memory_used()
                    ),
                    1 => {
                        arena.deallocate_all();
                        live.clear();
                    }
                    2 => {
                        arena.reset();
                        live.clear();
                    }
                    3 => {
                        arena.rewind_to_cursor(ptr::null());
                        live.clear();
                    }
                    _ => {
                        let n = rng.next_int32_up_to(live.len() as i32) as usize;
                        arena.rewind_to_cursor(live[n].0);
                        live.truncate(n);
                    }
                }
            } else {
                let mut n = (rng.next_uint32() as usize & 255) + 1;
                if rng.next_uint32() & 255 < 2 {
                    n += 1024;
                } else if rng.next_uint32() & 255 < 2 {
                    n = 1024 / 3 + 10;
                }
                let value = rng.next_int32() as u8;
                let data = match mode {
                    0 => arena.allocate_unaligned(n),
                    1 => {
                        n = (n & !(alignment - 1)) + alignment;
                        arena.allocate_unaligned(n)
                    }
                    2 => arena.allocate(n),
                    _ => arena.allocate_aligned(n, alignment),
                };
                assert!(!data.is_null());
                assert_eq!(data.addr() % alignment, 0);
                unsafe {
                    data.write_bytes(value, n);
                }
                live.push((data, n, value));
            }
            if i % 100 == 0 || i == 9999 {
                for &(data, n, value) in &live {
                    assert!(arena.is_valid(data, n));
                    assert!(
                        unsafe { slice::from_raw_parts(data, n) }
                            .iter()
                            .all(|&v| v == value)
                    );
                }
            }
        }
    }
}

#[test]
fn typed_allocations_and_swap_preserve_alignment_and_storage() {
    let mut arena = MemoryArena::new(128, 32);
    let mut other = MemoryArena::default();
    assert!(arena.allocate_array::<u32>(0).is_null());
    assert!(arena.allocate_and_zero_array::<u64>(0).is_null());
    assert!(arena.allocate_and_copy_array::<u32>(&[]).is_null());
    let _ = arena.allocate_unaligned(3);
    arena.adjust_to_block_alignment();
    assert_eq!(arena.cursor().addr() % 32, 0);
    let array = arena.allocate_and_copy_array(&[1u32, 2, 3]);
    let zero = arena.allocate_and_zero_array::<u64>(6);
    let single = arena.allocate_for::<u16>();
    assert_eq!(single.addr() % MemoryArena::MIN_ALIGNMENT, 0);
    arena.swap_with(&mut other);
    assert_eq!(arena.calc_total_memory_allocated(), 0);
    assert!(other.is_valid(array.cast(), 12));
    assert_eq!(unsafe { slice::from_raw_parts(array, 3) }, &[1, 2, 3]);
    assert_eq!(unsafe { slice::from_raw_parts(zero, 6) }, &[0; 6]);
}

#[test]
#[should_panic(expected = "array size overflow")]
fn array_size_overflow_is_checked_before_allocation() {
    MemoryArena::new(64, 8).allocate_array::<u32>(usize::MAX / 4 + 1);
}

#[test]
fn slice_allocations_own_independent_terminated_bytes() {
    let mut alloc = SliceAllocator::default();
    let mut input = *b"snapshot-me";
    let saved = alloc.allocate(&input);
    let raw = alloc.allocate_raw(64);
    assert!(alloc.arena().is_valid(raw, 64));
    input.fill(b'X');
    let list = alloc.allocate_list(&[b"a\0b".as_slice(), b"", &input[2..5]]);
    assert_eq!(saved.terminated(), b"snapshot-me\0");
    assert_eq!(list[0].terminated(), b"a\0b\0");
    assert_eq!(list[1].terminated(), b"\0");
    assert_eq!(list[2].terminated(), b"XXX\0");
    assert_eq!(SliceUtil::to_list(list)[0], b"a\0b");
    assert!(alloc.arena().is_valid(saved.bytes().as_ptr(), 12));
    alloc.deallocate_all();
    assert_eq!(alloc.arena().calc_total_memory_used(), 0);
    assert!(alloc.allocate_list::<&str>(&[]).is_empty());
    assert_eq!(alloc.allocate_c_str(c"fresh").bytes(), b"fresh");
}

#[test]
fn external_blocks_shorter_than_the_alignment_contribute_only_usable_bytes() {
    let mut storage = rslang::blob::ScopedAllocation::default();
    let base = storage.allocate(1);
    // Choose an alignment that this malloc address cannot satisfy.
    let alignment = 2usize << base.addr().trailing_zeros();
    let mut arena = MemoryArena::new(128, alignment);
    let mut anchor = rslang::blob::ScopedAllocation::default();
    anchor.allocate(1);
    arena.add_external_block(anchor);
    arena.add_external_block(storage);
    assert!(!arena.is_valid(base, 1));
    assert_eq!(arena.calc_total_memory_used(), 0);
    assert_eq!(arena.calc_total_memory_allocated(), 2);
}
