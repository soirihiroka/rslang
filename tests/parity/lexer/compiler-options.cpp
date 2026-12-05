#include "compiler-core/slang-diagnostic-sink.h"
#include "slang/slang-compiler-options.h"
#include "slang/slang-hlsl-to-vulkan-layout-options.h"

#include <algorithm>
#include <cstddef>
#include <iostream>
#include <string>
#include <vector>

namespace
{
using namespace Slang;
using Name = slang::CompilerOptionName;
using Kind = HLSLToVulkanLayoutOptions::Kind;

void writeHex(UnownedStringSlice bytes)
{
    for (unsigned char byte : bytes)
        std::cout << "0123456789abcdef"[byte >> 4] << "0123456789abcdef"[byte & 15];
}

String readString()
{
    std::string hex, bytes;
    std::cin >> hex;
    if (hex != "-")
    {
        for (size_t i = 0; i < hex.size(); i += 2)
            bytes.push_back(char(std::stoi(hex.substr(i, 2), nullptr, 16)));
    }
    return String(UnownedStringSlice(bytes.data(), bytes.size()));
}

CompilerOptionSet readOptions(bool api)
{
    size_t count;
    std::cin >> count;
    CompilerOptionSet options;
    List<slang::CompilerOptionEntry> entries;
    List<String> stringPool;
    for (size_t i = 0; i < count; ++i)
    {
        int name, kind;
        CompilerOptionValue value;
        std::cin >> name >> kind >> value.intValue >> value.intValue2;
        value.kind = slang::CompilerOptionValueKind(kind);
        value.stringValue = readString();
        value.stringValue2 = readString();
        if (api)
        {
            slang::CompilerOptionEntry entry = {};
            entry.name = Name(name);
            entry.value.kind = value.kind;
            entry.value.intValue0 = value.intValue;
            entry.value.intValue1 = value.intValue2;
            stringPool.add(value.stringValue);
            entry.value.stringValue0 = stringPool.getLast().getBuffer();
            stringPool.add(value.stringValue2);
            entry.value.stringValue1 = stringPool.getLast().getBuffer();
            entries.add(entry);
        }
        else
        {
            options.add(Name(name), value);
        }
    }
    if (api)
        options.load(uint32_t(entries.getCount()), entries.getBuffer());
    return options;
}

void printOptions(CompilerOptionSet& options)
{
    DigestBuilder<SHA1> builder;
    builder.append(uint32_t(0x10203040));
    options.buildHash(builder);
    auto digest = builder.finalize();
    writeHex(UnownedStringSlice(reinterpret_cast<const char*>(digest.data), sizeof(digest.data)));
    std::cout << ' ' << options.getIntOption(Name::Optimization) << ' '
              << int(options.getLanguageVersion()) << ' ' << options.getTargetFlags() << ' '
              << int(options.getMatrixLayoutMode()) << ' ' << options.getProfile().raw << '\n';
    for (auto& entry : options.options)
    {
        std::cout << int(entry.key) << '[';
        for (const auto& value : entry.value)
        {
            std::cout << int(value.kind) << ':' << value.intValue << ':' << value.intValue2 << ':';
            writeHex(value.stringValue.getUnownedSlice());
            std::cout << ':';
            writeHex(value.stringValue2.getUnownedSlice());
            std::cout << ',';
        }
        std::cout << ']';
    }
    std::cout << '\n';

    SerializedOptionsData serialized;
    options.serialize(&serialized);
    // Native string records are appended to this result on each call.
    options.serialize(&serialized);
    std::cout << serialized.entries.getCount() << '/' << serialized.stringPool.getCount() << ' ';
    for (auto& entry : serialized.entries)
    {
        std::cout << int(entry.name) << ':' << int(entry.value.kind) << ':' << entry.value.intValue0
                  << ':' << entry.value.intValue1 << ':';
        writeHex(UnownedStringSlice(entry.value.stringValue0));
        std::cout << ':';
        writeHex(UnownedStringSlice(entry.value.stringValue1));
        std::cout << ',';
    }
    std::cout << '\n';
}

void printMergedOptions()
{
    const auto tool = readString();
    auto base = readOptions(false);
    auto incoming = readOptions(false);
    printOptions(base);
    printOptions(incoming);
    auto overridden = base;
    overridden.overrideWith(incoming);
    printOptions(overridden);
    auto inherited = base;
    inherited.inheritFrom(incoming);
    printOptions(inherited);
    auto copy = overridden.copyWithoutLevelLocalOptions();
    printOptions(copy);
    auto args = overridden.getDownstreamArgs(tool);
    for (auto& arg : args)
    {
        writeHex(arg.getUnownedSlice());
        std::cout << ',';
    }
    std::cout << '\n';
}

void printMethods()
{
    auto options = readOptions(true);
    printOptions(options);
    uint32_t setFlags, addFlags, version;
    int matrix;
    std::cin >> setFlags >> addFlags >> matrix >> version;
    options.setTargetFlags(setFlags);
    printOptions(options);
    options.addTargetFlags(addFlags);
    options.setMatrixLayoutMode(MatrixLayoutMode(matrix));
    options.setProfileVersion(ProfileVersion(version));
    printOptions(options);
}

void printLayout(HLSLToVulkanLayoutOptions& layout)
{
    auto globals = layout.getGlobalsBinding();
    std::cout << layout.isReset() << ' ' << layout.hasState() << ' '
              << layout.canInferBindings() << ' ' << layout.hasGlobalsBinding() << ' '
              << layout.getKindShiftEnabledFlags() << ' ' << globals.set << ' ' << globals.index
              << ' ' << layout.shouldEmitSPIRVReflectionInfo() << ' ' << layout.shouldUseGLLayout()
              << ' ' << layout.getUseOriginalEntryPointName() << '\n';
    for (int kind = 0; kind < int(Kind::CountOf); ++kind)
    {
        for (Index set : {-1, 0, 1, 2, 3, 0x00ffffff})
        {
            const auto k = Kind(kind);
            const auto binding = layout.inferBinding(k, {set, 4});
            std::cout << layout.canInferBindingForKind(k) << ':' << layout.canInfer(k, set) << ':'
                      << layout.getShift(k, set) << ':' << binding.set << ':' << binding.index << ',';
        }
    }
    std::cout << '\n';
}

void printLayouts()
{
    auto options = readOptions(false);
    auto second = readOptions(false);
    int extraKind, extraSet;
    std::cin >> extraKind >> extraSet;
    HLSLToVulkanLayoutOptions layout;
    printLayout(layout);
    layout.loadFromOptionSet(options);
    printLayout(layout);
    if (extraKind >= int(Kind::CountOf))
    {
        auto binding = layout.inferBinding(Kind(extraKind), {extraSet, 4});
        std::cout << layout.getShift(Kind(extraKind), extraSet) << ' ' << binding.set << ' '
                  << binding.index << '\n';
    }
    layout.reset();
    printLayout(layout);
    layout.loadFromOptionSet(second);
    printLayout(layout);
}

void printDiagnosticOptions()
{
    auto options = readOptions(false);
    DiagnosticSink target, output;
    target.setFlags(0);
    output.setFlags(0);
    applySettingsToDiagnosticSink(&target, &output, options);
    std::cout << target.getFlags() << ' ' << int(target.getDiagnosticFormat()) << ' '
              << int(target.getDiagnosticColorMode()) << ' '
              << int(target.getEnabledWarningLevels()) << ' ' << output.getErrorCount() << ' ';
    writeHex(output.outputBuffer.getUnownedSlice());
    std::cout << '\n';
    std::vector<std::pair<int, int>> overrides;
    for (const auto& entry : target.getSeverityOverrides())
        overrides.emplace_back(entry.first, int(entry.second));
    std::sort(overrides.begin(), overrides.end());
    for (const auto& entry : overrides)
        std::cout << entry.first << ':' << entry.second << ',';
    std::cout << '\n';
}

void printAbi()
{
    using RawValue = slang::CompilerOptionValue;
    using Entry = slang::CompilerOptionEntry;
    std::cout << sizeof(Name) << ' ' << alignof(Name) << ' '
              << sizeof(slang::CompilerOptionValueKind) << ' ' << sizeof(RawValue) << ' '
              << alignof(RawValue) << ' ' << sizeof(Entry) << ' ' << alignof(Entry) << ' '
              << offsetof(Entry, name) << ' ' << offsetof(Entry, value) << ' '
              << offsetof(RawValue, kind) << ' ' << offsetof(RawValue, intValue0) << ' '
              << offsetof(RawValue, intValue1) << ' ' << offsetof(RawValue, stringValue0) << ' '
              << offsetof(RawValue, stringValue1) << ' ' << int(Name::CountOf) << '\n';
    for (auto& info : HLSLToVulkanLayoutOptions::getKindInfos())
    {
        std::cout << info.value << ':';
        writeHex(UnownedStringSlice(info.names));
        std::cout << ':';
        writeHex(UnownedStringSlice(info.description));
        std::cout << ',';
    }
    std::cout << '\n';
    for (int category = 0; category < int(SLANG_PARAMETER_CATEGORY_COUNT); ++category)
        std::cout << int(HLSLToVulkanLayoutOptions::getKind(slang::ParameterCategory(category))) << ',';
    std::cout << '\n';
}
} // namespace

int printCompilerOptionCases()
{
    for (char code; std::cin >> code;)
    {
        switch (code)
        {
        case 'A':
            printAbi();
            break;
        case 'O':
            printMergedOptions();
            break;
        case 'M':
            printMethods();
            break;
        case 'V':
            printLayouts();
            break;
        case 'D':
            printDiagnosticOptions();
            break;
        default:
            return 2;
        }
        if (!std::cin)
            return 2;
    }
    return 0;
}
