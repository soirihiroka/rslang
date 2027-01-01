// Paired with com-allocators.cpp at Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use super::Probe;
use rslang::{
    blob::{ListBlob, RawBlob, ScopedAllocation, SlangBlob, StringBlob, UnownedRawBlob},
    free_list::FreeList,
    internally_linked_list::{InternallyLinkedList, Node},
    memory_arena::MemoryArena,
    slice_allocator::{SliceAllocator, SliceUtil, TerminatedCharSlice},
};
use std::{mem, ptr};

#[test]
#[ignore = "requires the pinned C++ caller"]
fn allocator_trace_matches_slang() {
    let probe = Probe::open();
    let native: unsafe extern "C" fn(*mut usize, usize) -> usize =
        unsafe { mem::transmute(probe.symbol(c"inspectAllocators")) };
    let mut expected = [0; 128];
    let count = unsafe { native(expected.as_mut_ptr(), expected.len()) };
    let mut trace = Vec::new();
    macro_rules! emit {
        ($value:expr) => {
            trace.push(($value) as usize)
        };
    }

    let mut slots = FreeList::new(3, 1, 2);
    emit!(slots.element_size());
    emit!(slots.block_size());
    let a = slots.allocate();
    emit!(slots.is_valid_allocation(a));
    emit!(slots.is_valid_allocation(a.wrapping_add(1)));
    emit!(slots.is_valid_allocation(a.wrapping_add(slots.element_size())));
    let b = slots.allocate();
    emit!(b.addr() - a.addr());
    let c = slots.allocate();
    unsafe {
        slots.deallocate(a);
        slots.deallocate(b);
    }
    emit!(slots.is_valid_allocation(a));
    emit!(slots.allocate() == b);
    emit!(slots.allocate() == a);
    slots.deallocate_all();
    emit!(slots.is_valid_allocation(c));
    emit!(slots.allocate() == c);
    let mut other = FreeList::default();
    slots.swap_with(&mut other);
    emit!(other.is_valid_allocation(c));
    other.reset();
    emit!(other.block_size());

    let mut arena = MemoryArena::new(61, 1);
    macro_rules! state {
        () => {{
            emit!(arena.calc_total_memory_used());
            emit!(arena.calc_total_memory_allocated());
        }};
    }
    emit!(arena.block_payload_size());
    emit!(arena.block_alignment());
    emit!(arena.allocate_current_unaligned(1).is_null());
    let first = arena.allocate_unaligned(3);
    emit!(arena.allocate(1).addr() - first.addr());
    let cursor = arena.cursor();
    emit!(arena.allocate_current_unaligned(60).is_null());
    emit!(arena.is_valid(cursor, 1));
    state!();
    let odd = arena.allocate(79);
    emit!(arena.is_valid(cursor, 1));
    state!();
    let next = arena.allocate_and_zero(16);
    emit!(unsafe { *next.add(15) });
    state!();
    arena.rewind_to_cursor(odd);
    emit!(arena.allocate(79) == odd);
    state!();
    arena.rewind_to_cursor(cursor);
    emit!(arena.allocate_current_unaligned(55) == cursor);
    emit!(arena.allocate(1) == next);
    state!();
    let mut storage = ScopedAllocation::default();
    let external = storage.allocate(24);
    arena.add_external_block(storage);
    emit!(arena.is_valid(external, 24));
    state!();
    arena.rewind_to_cursor(ptr::null());
    state!();
    emit!(arena.allocate(4) == first);
    arena.reset();
    state!();
    arena.init(33, 32);
    emit!(arena.block_payload_size());
    emit!(arena.allocate_aligned(80, 64).addr() % 64);
    state!();
    arena.deallocate_all();
    state!();

    let nodes = [0, 1, 2, 3, 4].map(Node::new);
    let mut list = InternallyLinkedList::default();
    let mut tail = InternallyLinkedList::default();
    list.append(&tail);
    list.add(&nodes[0]);
    list.add(&nodes[2]);
    list.insert_after(&nodes[0], &nodes[1]);
    tail.add(&nodes[3]);
    list.append(&tail);
    list.insert_after(&nodes[3], &nodes[4]);
    emit!(list.first().unwrap().value);
    emit!(list.last().unwrap().value);
    emit!(tail.last().unwrap().value);
    for node in &list {
        emit!(node.value);
    }
    for node in &tail {
        emit!(node.value);
    }

    let slices = SliceAllocator::default();
    let views = slices.allocate_list(&["ab", "", "cde"]);
    let copied = SliceUtil::to_list(views);
    emit!(size_of::<TerminatedCharSlice<'_>>());
    emit!(align_of::<TerminatedCharSlice<'_>>());
    emit!(slices.arena().calc_total_memory_used());
    for word in copied {
        emit!(word.len());
    }
    assert_eq!(trace, &expected[..count]);
}

#[test]
#[ignore = "requires the pinned C++ caller"]
fn blob_borrows_and_terminated_slice_abi_match_slang() {
    let probe = Probe::open();
    let inspect: unsafe extern "C" fn(*mut SlangBlob, *mut usize, *const TerminatedCharSlice<'_>) =
        unsafe { mem::transmute(probe.symbol(c"inspectBlobSlice")) };
    let bytes = b"x\0y";
    let blobs = [
        ListBlob::create(b""),
        ListBlob::create(b"\0"),
        ListBlob::create(b"x\0y\0"),
        ListBlob::create(bytes),
        RawBlob::create(bytes),
        StringBlob::create(bytes),
        unsafe { UnownedRawBlob::create(bytes.as_ptr(), bytes.len()) },
    ];
    let retained = unsafe { SliceUtil::to_com_ptr_list(SliceUtil::as_com_slice(&blobs)) };
    drop(blobs);
    for blob in retained {
        let allocator = SliceAllocator::default();
        let mut storage = b"seed\0".to_vec();
        let direct = SliceUtil::get_terminated(&blob);
        let a = SliceUtil::to_terminated_char_slice(&allocator, &blob);
        let b = SliceUtil::to_terminated_in_storage(&mut storage, &blob);
        let mut expected = [0; 8];
        unsafe {
            inspect(blob.get(), expected.as_mut_ptr(), &a);
        }
        let ptr = blob.buffer_pointer();
        let observed = [
            direct.is_some() as usize,
            a.bytes().len(),
            (a.bytes().as_ptr() == ptr) as usize,
            (b.bytes().as_ptr() == ptr) as usize,
            allocator.arena().calc_total_memory_used(),
            // Both paths preserve a trailing zero in storage.
            if direct.is_some() { 4 } else { b.bytes().len() },
            (a == b) as usize,
            1,
        ];
        assert_eq!(observed, expected);
        assert_eq!(storage.len() - 1, expected[5]);
        if direct.is_some() {
            assert_eq!(storage, b"seed\0");
        }
    }
}
