// Exercises the pinned generic fossil codec at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "slang/serialization/slang-serialize-fossil.h"

#include <iostream>
#include <iterator>
#include <vector>

namespace FossilTest
{
using namespace Slang;

struct Node
{
    int32_t id = 0;
    String name;
    Node* next = nullptr;
};

template<typename S>
void serialize(const S& serializer, Node& value)
{
    SLANG_SCOPED_SERIALIZER_VARIANT(serializer);
    serialize(serializer, value.id);
    serialize(serializer, value.name);
    serialize(serializer, value.next);
}

struct Document
{
    String label;
    String emptyLabel;
    Node* first = nullptr;
    Node* alias = nullptr;
    Node* missing = nullptr;
    List<uint32_t> numbers;
    List<uint32_t> emptyNumbers;
    OrderedDictionary<uint32_t, uint32_t> mapping;
    std::optional<int32_t> present;
    std::optional<int32_t> absent;
};

template<typename S>
void serialize(const S& serializer, Document& value)
{
    SLANG_SCOPED_SERIALIZER_STRUCT(serializer);
    serialize(serializer, value.label);
    serialize(serializer, value.emptyLabel);
    serialize(serializer, value.first);
    Slang::serializeUniquePtr(serializer, value.alias);
    serialize(serializer, value.missing);
    serialize(serializer, value.numbers);
    serialize(serializer, value.emptyNumbers);
    serialize(serializer, value.mapping);
    serialize(serializer, value.present);
    serialize(serializer, value.absent);
}

struct TraceContext
{
    int label;
    List<int>* log;
};

struct Stamp
{
    int32_t value = 0;
};

template<typename S>
void serialize(const S& serializer, Stamp& stamp)
{
    serialize(serializer, stamp.value);
    auto* context = serializer.getContext();
    context->log->add(context->label * 100 + stamp.value);
}
} // namespace FossilTest

int writeFossilCodecFixture()
{
    using namespace Slang;
    using namespace FossilTest;

    Node a{4, "repeat", nullptr};
    Node b{9, "repeat", &a};
    a.next = &b;
    Document document;
    document.label = "repeat";
    document.first = &a;
    document.alias = &a;
    document.numbers.add(42);
    document.numbers.add(7);
    document.mapping.add(4, 11);
    document.mapping.add(9, 12);
    document.present = -15;

    BlobBuilder builder;
    {
        Fossil::SerialWriter writer(builder);
        Serializer<Fossil::SerialWriter, void> serializer(&writer);
        serialize(serializer, document);
    }
    ComPtr<ISlangBlob> blob;
    builder.writeToBlob(blob.writeRef());
    std::cout.write(static_cast<const char*>(blob->getBufferPointer()), blob->getBufferSize());
    return 0;
}

int readFossilCodecFixture()
{
    using namespace Slang;
    using namespace FossilTest;

    const std::vector<char> bytes(
        (std::istreambuf_iterator<char>(std::cin)),
        std::istreambuf_iterator<char>());
    const auto root = Fossil::getRootValue(bytes.data(), bytes.size());
    Document document;
    Fossil::ReadContext context;
    {
        Fossil::SerialReader reader(context, root);
        Serializer<Fossil::SerialReader, void> serializer(&reader);
        serialize(serializer, document);
    }
    Node* first = document.first;
    Node* next = first->next;
    std::cout << document.label.getBuffer() << '\t' << document.emptyLabel.getLength() << '\n';
    std::cout << first->id << ':' << first->name.getBuffer() << '\t' << next->id << ':'
              << next->name.getBuffer() << '\t' << (next->next == first) << '\t'
              << (document.alias == first) << '\t' << (document.missing == nullptr) << '\n';
    for (uint32_t number : document.numbers)
        std::cout << number << '\t';
    std::cout << document.emptyNumbers.getCount() << '\n';
    for (const auto& pair : document.mapping)
        std::cout << pair.key << ':' << pair.value << '\t';
    std::cout << document.present.value_or(0) << '\t' << document.absent.has_value() << '\n';
    delete next;
    delete first;
    return 0;
}

int traceFossilCodecContexts()
{
    using namespace Slang;
    using namespace FossilTest;

    BlobBuilder builder;
    List<int> writes;
    TraceContext leftWrite{1, &writes};
    TraceContext rightWrite{2, &writes};
    Stamp a{41};
    Stamp b{92};
    Stamp* left = &a;
    Stamp* right = &b;
    {
        Fossil::SerialWriter writer(builder);
        Serializer<Fossil::SerialWriter, TraceContext> lhs(&writer, &leftWrite);
        Serializer<Fossil::SerialWriter, TraceContext> rhs(&writer, &rightWrite);
        SLANG_SCOPED_SERIALIZER_STRUCT(lhs);
        serialize(lhs, left);
        serialize(rhs, right);
    }
    for (int stamp : writes)
        std::cout << stamp << '\t';
    std::cout << '\n';

    ComPtr<ISlangBlob> image;
    builder.writeToBlob(image.writeRef());
    const auto tuple = Fossil::as<FossilizedRecordVal>(Fossil::getRootValue(image));
    const auto field = [&](Index index)
    {
        auto pointer = Fossil::as<FossilizedPtr<void>>(Fossil::getAddress(tuple->getField(index)));
        return pointer->getTargetValPtr();
    };
    List<int> reads;
    TraceContext leftRead{1, &reads};
    TraceContext rightRead{2, &reads};
    left = nullptr;
    right = nullptr;
    Fossil::ReadContext state;
    {
        Fossil::SerialReader first(
            state,
            field(0),
            Fossil::SerialReader::InitialStateType::PseudoPtr);
        Serializer<Fossil::SerialReader, TraceContext> lhs(&first, &leftRead);
        serialize(lhs, left);
        {
            Fossil::SerialReader second(
                state,
                field(1),
                Fossil::SerialReader::InitialStateType::PseudoPtr);
            Serializer<Fossil::SerialReader, TraceContext> rhs(&second, &rightRead);
            serialize(rhs, right);
        }
        std::cout << reads.getCount() << '\n';
    }
    for (int stamp : reads)
        std::cout << stamp << '\t';
    std::cout << '\n';
    delete left;
    delete right;
    return 0;
}
