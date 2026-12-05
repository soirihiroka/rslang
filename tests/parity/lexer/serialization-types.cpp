#include "core/slang-blob.h"
#include "slang/serialization/slang-serialize-ir-types.h"
#include "slang/serialization/slang-serialize-types.h"

#include <cstddef>
#include <cstring>
#include <iostream>
#include <string>
#include <type_traits>

using namespace Slang;

static void bytes(const void* data, size_t size)
{
    constexpr char digits[] = "0123456789abcdef";
    const auto* content = static_cast<const uint8_t*>(data);
    for (size_t i = 0; i < size; ++i)
        std::cout << digits[content[i] >> 4] << digits[content[i] & 15];
}

static void tag(FourCC::RawValue value)
{
    bytes(&value, sizeof(value));
}

static void writeTags()
{
    std::cout << "tags";
    for (const auto value : {
             SerialBinary::kRiffFourCc,
             SerialBinary::kContainerFourCc,
             SerialBinary::kStringTableFourCc,
             SerialBinary::kModuleListFourCc,
             SerialBinary::kEntryPointFourCc,
             SerialBinary::kEntryPointListFourCc,
             SerialBinary::kModuleFourCC,
             SerialBinary::kObjectFourCC,
             SerialBinary::kPairFourCC,
             SerialBinary::kArrayFourCC,
             SerialBinary::kDictionaryFourCC,
             SerialBinary::kNullFourCC,
             SerialBinary::kStringFourCC,
             SerialBinary::kTrueFourCC,
             SerialBinary::kFalseFourCC,
             SerialBinary::kInt32FourCC,
             SerialBinary::kUInt32FourCC,
             SerialBinary::kFloat32FourCC,
             SerialBinary::kInt64FourCC,
             SerialBinary::kUInt64FourCC,
             SerialBinary::kFloat64FourCC,
             SerialBinary::kDirectoryFourCC,
             SerialBinary::kFileFourCC,
             SerialBinary::kNameFourCC,
             SerialBinary::kPathFourCC,
             SerialBinary::kDataFourCC,
             SerialBinary::kMangledNameFourCC,
             SerialBinary::kProfileFourCC,
             IRSerialBinary::kInstFourCc,
             IRSerialBinary::kChildRunFourCc,
             IRSerialBinary::kExternalOperandsFourCc,
             IRSerialBinary::kUInt32RawSourceLocFourCc,
             IRSerialBinary::kDebugSourceLocRunFourCc,
             PropertyKeys<Module>::Digest,
             PropertyKeys<Module>::ASTModule,
             PropertyKeys<Module>::FileDependencies,
             PropertyKeys<IRModule>::IRModule,
         })
    {
        std::cout << '\t';
        tag(value);
    }
    std::cout << '\n';
}

static void writeStringTable()
{
    List<UnownedStringSlice> entries;
    const std::string literal("x\000\377", 3);
    const std::string shortText(127, 's');
    const std::string longText(128, 'l');
    const std::string threeByteText(2048, 't');
    const std::string fourByteText(65536, 'f');
    for (auto text : {&literal, &shortText, &longText, &threeByteText, &fourByteText, &literal})
        entries.add(UnownedStringSlice(text->data(), text->size()));
    entries.add(toSlice(""));

    List<char> table;
    SerialStringTableUtil::encodeStringTable(entries.getArrayView(), table);
    std::cout << "stringBytes\t" << table.getCount() << '\t';
    bytes(table.getBuffer(), table.getCount());
    std::cout << '\n';

    List<UnownedStringSlice> decoded;
    SerialStringTableUtil::decodeStringTable(table.getBuffer(), table.getCount(), decoded);
    List<UnownedStringSlice> appended;
    appended.add(toSlice("seed"));
    SerialStringTableUtil::appendDecodedStringTable(table.getBuffer(), table.getCount(), appended);

    StringSlicePool remapped(StringSlicePool::Style::Default);
    remapped.add(toSlice("seed"));
    List<StringSlicePool::Handle> handles;
    SerialStringTableUtil::calcStringSlicePoolMap(decoded, remapped, handles);
    std::cout << "strings\t" << decoded.getCount() << '\t' << appended.getCount() << '\t'
              << appended[0].getLength();
    for (Index i = 0; i < decoded.getCount(); ++i)
        std::cout << '\t' << (decoded[i].begin() != nullptr) << ':' << decoded[i].getLength() << ':'
                  << StringSlicePool::asIndex(handles[i]);
    std::cout << '\n';

    StringSlicePool direct(StringSlicePool::Style::Default);
    direct.add(toSlice("discard"));
    SerialStringTableUtil::decodeStringTable(table.getBuffer(), table.getCount(), direct);
    SerialStringTableUtil::encodeStringTable(direct, table);
    std::cout << "pool\t" << direct.getSlicesCount() << '\t' << table.getCount() << '\t';
    bytes(table.getBuffer(), table.getCount());
    std::cout << '\n';

    const char noncanonical[]{char(0x80), char(0xc0), char(0x80), char(0xc2), 'x', 1, 'A'};
    SerialStringTableUtil::decodeStringTable(noncanonical, sizeof(noncanonical), decoded);
    std::cout << "noncanonical";
    for (const auto& string : decoded)
        std::cout << '\t' << string.getLength();
    std::cout << '\n';

    constexpr auto longSize = 0x20'0000;
    std::string extended(longSize + 5, 'w');
    const char prefix[]{char(0xf8), char(0x88), char(0x80), char(0x80), char(0x80)};
    std::memcpy(extended.data(), prefix, sizeof(prefix));
    UnownedStringSlice payload(extended.data() + sizeof(prefix), size_t(longSize));
    SerialStringTableUtil::encodeStringTable(makeConstArrayViewSingle(payload), table);
    SerialStringTableUtil::decodeStringTable(extended.data(), extended.size(), decoded);
    std::cout << "extended\t" << table.getCount() << '\t'
              << (table.getCount() == longSize &&
                  std::memcmp(table.getBuffer(), payload.begin(), longSize) == 0)
              << '\t' << decoded.getCount() << '\t' << decoded[2].getLength() << '\t'
              << (decoded[2] == payload) << '\n';
}

static void writeRiffArrays()
{
    constexpr auto arrayTag = SLANG_FOUR_CC('A', 'r', 'r', ' ');
    constexpr auto emptyTag = SLANG_FOUR_CC('E', 'm', 'p', 't');
    constexpr auto invalidTag = SLANG_FOUR_CC('B', 'a', 'd', ' ');
    constexpr auto trailingTag = SLANG_FOUR_CC('T', 'a', 'i', 'l');
    constexpr auto shortTag = SLANG_FOUR_CC('S', 'h', 'r', 't');
    constexpr auto zeroTag = SLANG_FOUR_CC('Z', 'e', 'r', 'o');

    RIFF::Builder builder;
    RIFF::BuildCursor cursor(builder);
    cursor.beginListChunk(SerialBinary::kContainerFourCc);
    List<uint32_t> source;
    source.add(0xab01ff00);
    source.add(0);
    source.add(0x11223344);
    const List<uint32_t> empty;
    const auto written = SerialRiffUtil::writeArrayChunk(arrayTag, source, cursor);
    const auto emptyStatus = SerialRiffUtil::writeArrayChunk(emptyTag, empty, cursor);

    const uint32_t wrongCount = 2;
    cursor.beginDataChunk(invalidTag);
    cursor.addData(&wrongCount, sizeof(wrongCount));
    cursor.addData(source.getBuffer(), sizeof(uint32_t));
    cursor.endChunk();

    const uint32_t one = 1;
    cursor.beginDataChunk(trailingTag);
    cursor.addData(&one, sizeof(one));
    cursor.addData(source.getBuffer(), sizeof(uint32_t) + 1);
    cursor.endChunk();

    cursor.beginDataChunk(shortTag);
    cursor.addData(&one, sizeof(one) - 1);
    cursor.endChunk();
    const uint32_t zero = 0;
    cursor.addDataChunk(zeroTag, &zero, sizeof(zero));
    cursor.endChunk();

    ComPtr<ISlangBlob> blob;
    const auto blobStatus = builder.writeToBlob(blob.writeRef());
    auto* root = RIFF::RootChunk::getFromBlob(blob);
    std::cout << "arrayBytes\t" << written << '\t' << emptyStatus << '\t' << blobStatus << '\t'
              << (root->findDataChunk(emptyTag) != nullptr) << '\t';
    bytes(blob->getBufferPointer(), blob->getBufferSize());
    std::cout << '\n';

    for (const auto value : {arrayTag, invalidTag, trailingTag, shortTag})
    {
        List<uint32_t> output;
        output.add(0x1234);
        const auto status = SerialRiffUtil::readArrayChunk(root->findDataChunk(value), output);
        std::cout << "arrayRead\t" << status;
        for (const auto element : output)
            std::cout << '\t' << element;
        std::cout << '\n';
    }
}

static void writeIrRecords()
{
    using Inst = IRSerialData::Inst;
    using InstIndex = IRSerialData::InstIndex;
    using PayloadType = Inst::PayloadType;

    std::cout << "layout" << '\t' << sizeof(Inst) << '\t' << alignof(Inst) << '\t'
              << offsetof(Inst, m_op) << '\t' << offsetof(Inst, m_payloadType) << '\t'
              << offsetof(Inst, m_pad0) << '\t' << offsetof(Inst, m_resultTypeIndex) << '\t'
              << offsetof(Inst, m_payload) << '\t' << sizeof(IRSerialData::InstRun) << '\t'
              << alignof(IRSerialData::InstRun) << '\t' << sizeof(IRSerialData::SourceLocRun)
              << '\t' << alignof(IRSerialData::SourceLocRun) << '\t'
              << sizeof(IRSerialData::PayloadInfo) << '\t' << sizeof(SerialBinary::ArrayHeader)
              << '\t' << sizeof(SerialStringData::StringIndex) << '\n';

    IRSerialData data;
    std::cout << "new\t" << data.calcSizeInBytes() << '\t' << data.m_insts.getCount() << '\t';
    bytes(data.m_insts.getBuffer(), sizeof(Inst));
    std::cout << '\n';

    for (uint32_t value = 100; value <= 103; ++value)
        data.m_externalOperands.add(InstIndex(value));
    for (uint8_t index = 0; index < uint8_t(PayloadType::CountOf); ++index)
    {
        Inst entry{};
        entry.m_op = 117;
        entry.m_payloadType = PayloadType(index);
        entry.m_resultTypeIndex = InstIndex(41);
        entry.m_payload.m_operands[0] = InstIndex(1);
        entry.m_payload.m_operands[1] = InstIndex(3);
        if (entry.m_payloadType == PayloadType::OperandExternal)
            entry.m_payload.m_externalOperand = {IRSerialData::ArrayIndex(1), 3};

        Inst padded = entry;
        padded.m_pad0 = 255;
        Inst changedLow = entry;
        changedLow.m_payload.m_operands[0] = InstIndex(2);
        Inst changedHigh = entry;
        changedHigh.m_payload.m_operands[1] = InstIndex(4);
        Inst changedType = entry;
        changedType.m_resultTypeIndex = InstIndex(42);
        const auto payloadInfo = IRSerialData::s_payloadInfos[index];
        const InstIndex* operands;
        const auto count = data.getOperands(entry, &operands);

        std::cout << "entry\t" << unsigned(index) << '\t' << unsigned(payloadInfo.m_numOperands)
                  << '\t' << unsigned(payloadInfo.m_numStrings) << '\t' << entry.getNumOperands()
                  << '\t' << (entry == padded) << '\t' << (entry == changedLow) << '\t'
                  << (entry == changedHigh) << '\t' << (entry == changedType) << '\t';
        bytes(&entry, sizeof(Inst));
        for (int operand = 0; operand < count; ++operand)
            std::cout << '\t' << uint32_t(operands[operand]);
        std::cout << '\n';
        data.m_insts.add(entry);
    }

    data.m_childRuns.add({InstIndex(1), InstIndex(2), 3});
    data.m_rawSourceLocs.add(IRSerialData::RawSourceLoc(7));
    data.m_debugSourceLocRuns.add({13, InstIndex(1), 2});
    data.m_stringTable.add('x');
    IRSerialData other = data;
    const bool equal = other == data;
    other.m_childRuns[0].m_numChildren = 4;
    std::cout << "data\t" << data.calcSizeInBytes() << '\t' << equal << '\t' << (other == data);
    data.clear();
    std::cout << '\t' << data.calcSizeInBytes() << '\t' << data.m_insts.getCount() << '\t';
    bytes(data.m_insts.getBuffer(), sizeof(Inst));
    std::cout << '\n';
}

int writeSourceLocations();
int writeBlobBuilder();
int readFossilFixture();
int writeFossilCodecFixture();
int readFossilCodecFixture();
int traceFossilCodecContexts();

int main(int argc, char* argv[])
{
    if (argc == 2 && std::strcmp(argv[1], "source-loc") == 0)
        return writeSourceLocations();
    if (argc == 2 && std::strcmp(argv[1], "blob-builder") == 0)
        return writeBlobBuilder();
    if (argc == 2 && std::strcmp(argv[1], "fossil") == 0)
        return readFossilFixture();
    if (argc == 2 && std::strcmp(argv[1], "fossil-codec-write") == 0)
        return writeFossilCodecFixture();
    if (argc == 2 && std::strcmp(argv[1], "fossil-codec-read") == 0)
        return readFossilCodecFixture();
    if (argc == 2 && std::strcmp(argv[1], "fossil-codec-contexts") == 0)
        return traceFossilCodecContexts();
    writeTags();
    writeStringTable();
    writeRiffArrays();
    writeIrRecords();
}
