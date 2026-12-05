#include "core/slang-string-util.h"
#include "core/slang-type-text-util.h"

#include <iostream>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

void catalog(const char* name, ConstArrayView<NamesDescriptionValue> entries)
{
    for (const auto& entry : entries)
        std::cout << name << '\t' << entry.value << '\t' << entry.names << '\t'
                  << entry.description << '\n';
}

template<typename T>
void writeNameValueCases(const char* label, ConstArrayView<T> options)
{
    for (const auto* query : {"", "alpha", "alt", "comma,inside", "end", "missing"})
        std::cout << label << "\tvalue\t" << query << '\t'
                  << NameValueUtil::findValue(options, UnownedStringSlice(query), -91) << '\n';
    for (int value : {1, 2, 3, 4, 5, -7})
    {
        std::cout << label << "\tname\t" << value << '\t';
        writeHex(NameValueUtil::findName(options, value, UnownedStringSlice("default")));
        std::cout << '\n';
    }
    for (auto kind : {NameValueUtil::NameKind::First, NameValueUtil::NameKind::All})
    {
        List<UnownedStringSlice> appended;
        appended.add(UnownedStringSlice("prior"));
        NameValueUtil::appendNames(kind, options, appended);
        for (const auto& names : {appended, NameValueUtil::getNames(kind, options)})
        {
            std::cout << label << "\tnames";
            for (auto name : names)
            {
                std::cout << '\t';
                writeHex(name);
            }
            std::cout << '\n';
        }
    }
}
}

void writeTypeTextCases()
{
    using namespace Slang;
    for (const auto& target : TypeTextUtil::getCompileTargetInfos())
    {
        std::cout << "target\t" << int(target.target) << '\t' << target.extensions << '\t'
                  << target.names << '\t' << (target.description ? target.description : "-")
                  << '\n';
        auto checkAliases = [&](const char* label, const char* names, auto find)
        {
            List<UnownedStringSlice> aliases;
            StringUtil::split(UnownedStringSlice(names), ',', aliases);
            for (auto alias : aliases)
            {
                std::cout << label << '\t';
                writeHex(alias);
                std::cout << '\t' << int(find(alias)) << '\n';
            }
        };
        checkAliases("name", target.names, TypeTextUtil::findCompileTargetFromName);
        checkAliases("extension", target.extensions, TypeTextUtil::findCompileTargetFromExtension);
    }
    catalog("language", TypeTextUtil::getLanguageInfos());
    catalog("version", TypeTextUtil::getLanguageVersionInfos());
    catalog("compiler", TypeTextUtil::getCompilerInfos());
    catalog("archive", TypeTextUtil::getArchiveTypeInfos());
    catalog("debug format", TypeTextUtil::getDebugInfoFormatInfos());
    catalog("line directive", TypeTextUtil::getLineDirectiveInfos());
    catalog("fp mode", TypeTextUtil::getFloatingPointModeInfos());
    catalog("fp denorm", TypeTextUtil::getFpDenormalModeInfos());
    catalog("bitfield", TypeTextUtil::getBitfieldPackingRulesInfos());
    catalog("opt", TypeTextUtil::getOptimizationLevelInfos());
    catalog("debug", TypeTextUtil::getDebugLevelInfos());
    catalog("filesystem", TypeTextUtil::getFileSystemTypeInfos());
    for (int id = -1; id <= 99; ++id)
    {
        std::cout << "id\t" << id << '\t';
        writeHex(TypeTextUtil::getCompileTargetName(SlangCompileTarget(id)));
        std::cout << '\t';
        writeHex(TypeTextUtil::getScalarTypeName(slang::TypeReflection::ScalarType(id)));
        std::cout << '\t';
        writeHex(TypeTextUtil::getDebugInfoFormatName(SlangDebugInfoFormat(id)));
        std::cout << '\t';
        writeHex(TypeTextUtil::getPassThroughName(SlangPassThrough(id)));
        std::cout << '\t';
        writeHex(TypeTextUtil::getPassThroughAsHumanText(SlangPassThrough(id)));
        std::cout << '\n';
    }
    for (const auto* query : {"", "unknown", "none", "C", "C++", "slang", "cu", "SPIRV",
                              "legacy", "default", "2018", "2025", "202a", "02025", "2025u", "202A", "2026", "202b",
                              "latest", "202c", "next", "2027", "default-format", "dwarf",
                              "vs", "cpp", "spirv-link", "riff-lz4", "zip", "bool", "half",
                              "float_e4m3", "float_e5m2", "bfloat16", "float", "obj", "ll"})
    {
        UnownedStringSlice name(query);
        auto format = SLANG_DEBUG_INFO_FORMAT_COFF;
        auto compiler = SLANG_PASS_THROUGH_DXC;
        auto formatStatus = TypeTextUtil::findDebugInfoFormat(name, format);
        auto compilerStatus = TypeTextUtil::findPassThrough(name, compiler);
        std::cout << "query\t" << query << '\t' << int(TypeTextUtil::findSourceLanguage(name))
                  << '\t' << int(TypeTextUtil::findLanguageVersion(name))
                  << '\t' << int(TypeTextUtil::findPassThrough(name))
                  << '\t' << int(TypeTextUtil::findArchiveType(name))
                  << '\t' << int(TypeTextUtil::findScalarType(name))
                  << '\t' << int(TypeTextUtil::findCompileTargetFromExtension(name))
                  << '\t' << int(TypeTextUtil::findCompileTargetFromName(name))
                  << '\t' << int(SLANG_SUCCEEDED(formatStatus)) << '\t' << int(format)
                  << '\t' << int(SLANG_SUCCEEDED(compilerStatus)) << '\t' << int(compiler)
                  << '\n';
    }

    const NameValue single[] = {{1, "alpha"}, {2, "comma,inside"}, {3, ""}, {4, "alt\0ignored"}};
    const NamesValue many[] = {{1, "alpha,alt"}, {2, ",alpha,,end,"}, {3, ""}, {4, "end\0,ignored"}};
    const NamesDescriptionValue described[] = {
        {1, "alpha,alt", nullptr}, {1, "end", "later"}, {2, ",alpha,,end,", ""},
        {3, "", "empty names"}, {4, "end\0,ignored", "visible\0ignored"}};
    writeNameValueCases("single", makeConstArrayView(single));
    writeNameValueCases("many", makeConstArrayView(many));
    writeNameValueCases("described", makeConstArrayView(described));
    const NameValue nullSingle[] = {{5, nullptr}};
    const NamesValue nullMany[] = {{5, nullptr}};
    const NamesDescriptionValue nullDescribed[] = {{5, nullptr, nullptr}};
    writeNameValueCases("null single", makeConstArrayView(nullSingle));
    writeNameValueCases("null many", makeConstArrayView(nullMany));
    writeNameValueCases("null described", makeConstArrayView(nullDescribed));
    for (int value : {1, 2, 3, 4, 5})
    {
        std::cout << "description\t" << value << '\t';
        writeHex(NameValueUtil::findDescription(
            makeConstArrayView(described), value, UnownedStringSlice("default")));
        std::cout << '\n';
    }
}
