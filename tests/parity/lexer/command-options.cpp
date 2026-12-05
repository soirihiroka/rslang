#include "core/slang-command-options-writer.h"

#include <iostream>
#include <string_view>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;
using Kind = CommandOptions::CategoryKind;
using Lookup = CommandOptions::LookupKind;
using Style = CommandOptionsWriter::Style;
using User = CommandOptions::UserValue;

void fillCatalog(CommandOptions& catalog)
{
    CommandOptions::InputLink links[] = {
        {"Guide [reference]", "https://example.invalid/guide"},
        {"Syntax", "https://example.invalid/syntax"},
    };
    catalog.addCategory(Kind::Option, "general", "Uses <format>, (-target), and -help.\r\n Example & [literal]", User(90));
    catalog.add("-help,-h", "", "Show help.", User(1));
    catalog.add("-D?...,--define?...", "<format> [value]", "Set a macro.\nSecond line\n", User(2), "Define <macro>", links, 2);
    catalog.add("-Dmode...", "", "Set a mode.", User(3));
    catalog.add("-DmodeExact", "", "", User(4));
    catalog.add("-Q", "", "", User(5));
    catalog.add("-format", "<format>", "Use <format> or -t, then -target.", User(6));
    const UnownedStringSlice directNames[] = {toSlice("-x"), toSlice("--x-alias")};
    catalog.add(directNames, 2, "", "An explicitly flagged prefix.", User(7), CommandOptions::Flag::CanPrefix);

    catalog.addCategory(Kind::Option, "target", "Choose an output:", User(91));
    catalog.add("-target,-t", "<format> <level> <format> <<missing> <invalid/format>", "Choose a target. (-format), -Dextra and <general>.", User(8));
    catalog.add("-line", "", "A\n\r\nB\rC\n   \n", User(9));

    catalog.addCategory(Kind::Value, "format", "Supported [formats] & names.", User(92));
    const NameValue formats[] = {{12, "spirv"}, {5, "hlsl"}, {12, "spv"}, {5, "directx"}};
    catalog.addValuesWithAliases(makeConstArrayView(formats));
    const NamesValue formatList[] = {{23, "wgsl,webgpu"}};
    catalog.addValues(makeConstArrayView(formatList));

    catalog.addCategory(Kind::Value, "level", "", User(93));
    const CommandOptions::ValuePair levels[] = {{"normal", "Ordinary"}, {"verbose", "See (-target), <format>."}};
    catalog.addValues(levels, 2);
    const NamesDescriptionValue described[] = {{5, "spirv,brief", "A short level"}};
    catalog.addValues(makeConstArrayView(described));

    catalog.addCategory(Kind::Option, "Repro", "", User(94));
    catalog.add("-save-repro", "", "Save a repro.", User(10));
    catalog.addCategory(Kind::Option, "Internal", "", User(95));
    catalog.add("-internal", "", "Internal option.", User(11));
    catalog.addCategory(Kind::Value, "target&flags", "Escaped <text>.", User(96));
    catalog.addValue("flags[0]", "literal with [brackets]", User(14));

    // Returning to a populated, closed category cannot extend its option span.
    catalog.setCategory("general");
    catalog.add("-late", "", "Out of category order.", User(12));
}

void printKey(CommandOptions::NameKey key)
{
    std::cout << int(key.kind) << ':' << key.nameIndex;
}

void printCatalog(CommandOptions& catalog)
{
    for (Index index = 0; index < catalog.getCategories().getCount(); ++index)
    {
        const auto& category = catalog.getCategories()[index];
        std::cout << index << ' ' << int(category.kind) << ' ' << int(category.userValue) << ' '
                  << category.optionStartIndex << ':' << category.optionEndIndex << ' ';
        writeHex(catalog.getFirstNameForCategory(index));
        std::cout << ' ';
        writeHex(category.description);
        std::cout << ' ';
        printKey(catalog.getNameKeyForCategory(index));
        List<UnownedStringSlice> names;
        catalog.getCategoryOptionNames(index, names);
        for (auto name : names)
        {
            std::cout << ' ';
            writeHex(name);
        }
        std::cout << '\n';
    }
    for (Index index = 0; index < catalog.getOptions().getCount(); ++index)
    {
        const auto& option = catalog.getOptionAt(index);
        std::cout << index << ' ' << int(option.userValue) << ' ' << option.categoryIndex << ' '
                  << option.flags << ' ' << option.linkStartIndex << ':' << option.linkEndIndex << ' ';
        for (auto field : {option.names, catalog.getFirstNameForOption(index),
                           option.displayName, option.usage, option.description})
        {
            writeHex(field);
            std::cout << ' ';
        }
        printKey(catalog.getNameKeyForOption(index));
        for (auto& link : catalog.getLinksForOption(option))
        {
            std::cout << ' ';
            writeHex(link.text);
            std::cout << '=';
            writeHex(link.url);
        }
        std::cout << '\n';
    }
}

void printLookups(CommandOptions& catalog)
{
    for (auto name : {"-help", "-h", "-H", "-D", "-Dlong", "--definex", "-Dmodefast",
                      "-DmodeExact", "-Q", "-Qtail", "-xextra", "--x-aliasmore", "-late", "-unknown"})
    {
        CommandOptions::NameKey key{Lookup::Category, 987};
        std::cout << name << ' ' << catalog.findTargetIndexByName(Lookup::Option, UnownedStringSlice(name), &key)
                  << ' ';
        printKey(key);
        std::cout << '\n';
    }

    for (auto name : {"format", "FORMAT", "general", "target&flags", "target", "unknown"})
        std::cout << catalog.findCategoryByName(UnownedStringSlice(name)) << ':'
                  << catalog.findCategoryByCaseInsensitiveName(UnownedStringSlice(name)) << ',';
    std::cout << '\n';
    for (auto name : {"spirv", "directx", "spv", "brief", "normal", "wgsl", "missing"})
        std::cout << catalog.findOptionByCategoryUserValue(User(92), UnownedStringSlice(name)) << ':'
                  << catalog.findOptionByCategoryUserValue(User(93), UnownedStringSlice(name)) << ',';
    std::cout << '\n';
    for (int value : {0, 1, 7, 9, 12, 89, 92, 96, 97})
        std::cout << catalog.findOptionByUserValue(User(value)) << ':'
                  << catalog.findCategoryByUserValue(User(value)) << ':'
                  << catalog.findValueByUserValue(2, User(value)) << ',';
    std::cout << '\n';

    const auto usage = toSlice("<<format> <format> <level> <format> <invalid/format> <general> <FORMAT> <level");
    List<UnownedStringSlice> slices;
    catalog.splitUsage(usage, slices);
    for (auto slice : slices)
    {
        writeHex(slice);
        std::cout << ',';
    }
    std::cout << '\n';
    List<Index> categories;
    categories.add(99);
    categories.add(3);
    catalog.findCategoryIndicesFromUsage(usage, categories);
    for (auto value : categories)
        std::cout << value << ',';
    std::cout << '\n';
    for (auto kind : {Lookup::Category, Lookup::Option, CommandOptions::makeLookupKind(2)})
    {
        for (int start : {0, 1, 5, 12, 89, 90, 96})
        {
            for (int end : {start, start + 1, start + 5})
                std::cout << catalog.getOptionCountInRange(kind, User(start), User(end)) << ':'
                          << catalog.hasContiguousUserValueRange(kind, User(start), User(end)) << ',';
        }
        std::cout << '\n';
    }
}

void printWriters(CommandOptions& catalog)
{
    for (auto info : CommandOptionsWriter::getStyleInfos())
    {
        std::cout << info.value << ':';
        writeHex(UnownedStringSlice(info.names));
        std::cout << ':';
        writeHex(UnownedStringSlice(info.description));
        std::cout << ',';
    }
    std::cout << '\n';
    for (auto style : {Style::Text, Style::Markdown, Style::NoLinkMarkdown})
    {
        for (Index width : {13, 34, 120})
        {
            CommandOptionsWriter::Options options;
            options.style = style;
            options.lineLength = width;
            options.indent = (width == 34) ? toSlice("format") : toSlice("  ");
            auto writer = CommandOptionsWriter::create(options);
            writer->appendDescription(&catalog);
            writeHex(writer->getBuilder().getUnownedSlice());
            std::cout << '\n';
            auto single = CommandOptionsWriter::create(options);
            single->getBuilder() << "\n";
            single->appendDescriptionForCategory(&catalog, 1);
            single->appendDescriptionForCategory(&catalog, 2);
            writeHex(single->getBuilder().getUnownedSlice());
            std::cout << '\n';
        }
    }
}
} // namespace

void printCommandCatalogCases()
{
    CommandOptions options;
    fillCatalog(options);
    printCatalog(options);
    printLookups(options);
    printWriters(options);
}
