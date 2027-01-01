// Paired allocator contracts for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-slice-allocator.h"
#include "core/slang-allocator.h"
#include "core/slang-internally-linked-list.h"

#include <cstring>
#include <vector>

using namespace Slang;

extern "C" size_t inspectAllocators(size_t* out, size_t capacity)
{
    std::vector<size_t> trace;
    auto emit = [&](size_t value) { trace.push_back(value); };

    FreeList slots(3, 1, 2);
    emit(slots.getElementSize());
    emit(slots.getBlockSize());
    auto a = static_cast<uint8_t*>(slots.allocate());
    emit(slots.isValidAllocation(a));
    emit(slots.isValidAllocation(a + 1));
    emit(slots.isValidAllocation(a + slots.getElementSize()));
    auto b = static_cast<uint8_t*>(slots.allocate());
    emit(b - a);
    auto c = slots.allocate();
    slots.deallocate(a);
    slots.deallocate(b);
    emit(slots.isValidAllocation(a));
    emit(slots.allocate() == b);
    emit(slots.allocate() == a);
    slots.deallocateAll();
    emit(slots.isValidAllocation(c));
    emit(slots.allocate() == c);
    FreeList other;
    slots.swapWith(other);
    emit(other.isValidAllocation(c));
    other.reset();
    emit(other.getBlockSize());

    MemoryArena arena(61, 1);
    auto state = [&]()
    {
        emit(arena.calcTotalMemoryUsed());
        emit(arena.calcTotalMemoryAllocated());
    };
    emit(arena.getBlockPayloadSize());
    emit(arena.getBlockAlignment());
    emit(arena.allocateCurrentUnaligned(1) == nullptr);
    auto first = static_cast<uint8_t*>(arena.allocateUnaligned(3));
    emit(static_cast<uint8_t*>(arena.allocate(1)) - first);
    auto cursor = arena.getCursor();
    emit(arena.allocateCurrentUnaligned(60) == nullptr);
    emit(arena.isValid(cursor, 1));
    state();
    auto odd = arena.allocate(79);
    emit(arena.isValid(cursor, 1));
    state();
    auto next = arena.allocateAndZero(16);
    emit(static_cast<uint8_t*>(next)[15]);
    state();
    arena.rewindToCursor(odd);
    emit(arena.allocate(79) == odd);
    state();
    arena.rewindToCursor(cursor);
    emit(arena.allocateCurrentUnaligned(55) == cursor);
    emit(arena.allocate(1) == next);
    state();
    auto external = StandardAllocator::allocate(24);
    arena.addExternalBlock(external, 24);
    emit(arena.isValid(external, 24));
    state();
    arena.rewindToCursor(nullptr);
    state();
    emit(arena.allocate(4) == first);
    arena.reset();
    state();
    arena.init(33, 32);
    emit(arena.getBlockPayloadSize());
    emit(uintptr_t(arena.allocateAligned(80, 64)) % 64);
    state();
    arena.deallocateAll();
    state();

    struct Elem : InternallyLinkedListNode<Elem>
    {
        int id;
    };
    Elem nodes[5];
    for (int i = 0; i < 5; ++i)
        nodes[i].id = i;
    InternallyLinkedList<Elem> list, tail;
    list.append(tail);
    list.add(nodes);
    list.add(nodes + 2);
    list.insertAfter(nodes, nodes + 1);
    tail.add(nodes + 3);
    list.append(tail);
    list.insertAfter(nodes + 3, nodes + 4);
    emit(list.getFirst()->id);
    emit(list.getLast()->id);
    emit(tail.getLast()->id);
    for (auto node : list)
        emit(node->id);
    for (auto node : tail)
        emit(node->id);

    SliceAllocator slices;
    List<String> words;
    words.add(String("ab"));
    words.add(String());
    words.add(String("cde"));
    auto views = slices.allocate(words);
    auto copied = SliceUtil::toList(views);
    emit(sizeof(TerminatedCharSlice));
    emit(alignof(TerminatedCharSlice));
    emit(slices.getArena().calcTotalMemoryUsed());
    for (auto& word : copied)
        emit(word.getLength());
    if (trace.size() <= capacity)
        memcpy(out, trace.data(), trace.size() * sizeof(size_t));
    return trace.size();
}

extern "C" void inspectBlobSlice(ISlangBlob* blob, size_t* out, const TerminatedCharSlice* rust)
{
    TerminatedCharSlice direct;
    SliceAllocator allocator;
    StringBuilder storage;
    storage << "seed";
    *out++ = SliceUtil::getTerminated(blob, direct) != nullptr;
    auto a = SliceUtil::toTerminatedCharSlice(allocator, blob);
    auto b = SliceUtil::toTerminatedCharSlice(storage, blob);
    *out++ = a.count;
    *out++ = a.begin() == blob->getBufferPointer();
    *out++ = b.begin() == blob->getBufferPointer();
    *out++ = allocator.getArena().calcTotalMemoryUsed();
    *out++ = storage.getLength();
    *out++ = a == b;
    *out++ = a == *rust && rust->begin()[rust->count] == 0;
}
