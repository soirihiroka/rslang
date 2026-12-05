#include "core/slang-semantic-version.h"
#include "core/slang-uint-set.h"

#include <iostream>
#include <limits>
#include <string>

namespace
{
using namespace Slang;

void printVersion(SemanticVersion version)
{
    StringBuilder spelling;
    version.append(spelling);
    std::cout << version.getRawValue() << '\t' << version.getHashCode() << '\t'
              << version.isSet() << '\t' << spelling.getBuffer() << '\n';
}

void printSet(UIntSet& set)
{
    std::cout << set.getCount() << '\t' << set.getHashCode() << '\t' << set.countElements()
              << '\t' << set.getLSBZero() << '\t' << set.isEmpty() << "\tbits";
    for (const auto word : set.getBuffer())
        std::cout << '\t' << word;
    std::cout << "\tvalues";
    for (const auto word : set.getElements<UInt>())
        std::cout << '\t' << word;
    std::cout << "\titer";
    for (const auto word : set)
        std::cout << '\t' << word;
    std::cout << '\n';
}

UIntSet readSet()
{
    Index count;
    std::cin >> count;
    UIntSet result;
    for (Index index = 0; index < count; ++index)
    {
        uint64_t block;
        std::cin >> block;
        result.addRawElement(block, index);
    }
    return result;
}

void writeSetCase()
{
    auto first = readSet();
    auto second = readSet();
    std::cout << (first == second) << '\t' << first.contains(second) << '\t'
              << second.contains(first) << '\t' << UIntSet::hasIntersection(first, second) << '\t'
              << first.contains(31) << '\t' << first.contains(190) << '\n';
    printSet(first);
    printSet(second);

    UIntSet result;
    UIntSet::calcUnion(result, first, second);
    printSet(result);
    UIntSet::calcIntersection(result, first, second);
    printSet(result);
    UIntSet::calcSubtract(result, first, second);
    printSet(result);

    result = first;
    result.unionWith(second);
    printSet(result);
    result = first;
    result.intersectWith(second);
    printSet(result);
    result = first;
    result.subtractWith(second);
    printSet(result);

    result.swapWith(first);
    first.add(result.getCount() + 3);
    first.remove(31);
    first.remove(first.getCount() + 20);
    printSet(first);
    first.resize(63);
    printSet(first);
    first.setAll();
    first.addRange(List<UInt>{3, 64, 199});
    printSet(first);
    first.resizeAndUnsetAll(130);
    printSet(first);
    first.clearAndDeallocate();
    printSet(first);
    first.add(300);
    first.resize(std::numeric_limits<UInt>::max());
    printSet(first);
}
}

void writeCoreValueCases()
{
    using namespace Slang;
    char mode;
    while (std::cin >> mode)
    {
        if (mode == 'p')
        {
            int separator;
            std::string encoded;
            std::cin >> separator >> encoded;
            std::string input;
            if (encoded != "-")
            {
                for (size_t index = 0; index < encoded.size(); index += 2)
                    input.push_back(char(std::stoul(encoded.substr(index, 2), nullptr, 16)));
            }
            SemanticVersion version(4, 3, 2);
            const auto status = SemanticVersion::parse(
                UnownedStringSlice(input.data(), input.size()), char(separator), version);
            std::cout << SLANG_SUCCEEDED(status) << '\t';
            printVersion(version);
        }
        else if (mode == 'm')
        {
            int kind;
            uint64_t raw;
            Index count;
            std::cin >> kind >> raw >> count;
            auto version = SemanticVersion::fromRaw(raw);
            MatchSemanticVersion match(MatchSemanticVersion::Kind(kind), version);
            List<SemanticVersion> versions;
            for (Index index = 0; index < count; ++index)
            {
                std::cin >> raw;
                versions.add(SemanticVersion::fromRaw(raw));
            }
            StringBuilder spelling;
            match.append(spelling);
            std::cout << spelling.getBuffer() << '\t' << match.hasVersion() << '\t'
                      << match.hasCompleteVersion() << '\n';
            printVersion(SemanticVersion::getEarliest(versions.getBuffer(), count));
            printVersion(SemanticVersion::getLatest(versions.getBuffer(), count));
            printVersion(MatchSemanticVersion::findAnyBest(versions.getBuffer(), count, match));
            std::cout << "compat";
            for (const auto candidate : versions)
            {
                std::cout << '\t' << version.isBackwardsCompatibleWith(candidate)
                          << '\t' << candidate.isBackwardsCompatibleWith(version);
            }
            std::cout << '\n';
        }
        else if (mode == 's')
            writeSetCase();
    }
}
