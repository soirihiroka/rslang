// Native test harness for Slang's internal capability tables and profile operations.
#include "slang/slang-capability.cpp"
#include "slang/slang-profile.h"

#include <iomanip>
#include <iostream>
#include <sstream>
#include <string>
#include <string_view>
#include <vector>

using namespace Slang;

namespace
{
void text(const char* begin, size_t count)
{
    for (size_t i = 0; i < count; ++i)
    {
        auto c = static_cast<unsigned char>(begin[i]);
        std::cout << "0123456789abcdef"[c >> 4] << "0123456789abcdef"[c & 15];
    }
}

void text(UnownedStringSlice string)
{
    text(string.begin(), string.getLength());
}

void words(const UIntSet& set)
{
    const auto& buffer = set.getBuffer();
    std::cout << buffer.getCount() << ':';
    for (auto word : buffer)
        std::cout << word << ',';
}

void printSet(const CapabilitySet& set)
{
    StringBuilder diagnostic;
    printDiagnosticArg(diagnostic, set);
    std::cout << set.isEmpty() << ' ' << set.isInvalid() << ' ' << set.getHashCode() << ' '
              << int(set.getUniquelyImpliedStageAtom()) << ' ';
    text(diagnostic.getUnownedSlice());
    std::cout << ' ';
    for (auto& target : set.getCapabilityTargetSets())
    {
        std::cout << int(target.first) << '=' << int(target.second.target) << '[';
        for (auto& stage : target.second.getShaderStageSets())
        {
            std::cout << int(stage.first) << '=' << int(stage.second.stage) << '(';
            if (stage.second.atomSet)
                words(*stage.second.atomSet);
            std::cout << ')';
        }
        std::cout << ']';
    }
    std::cout << '\n';
}

CapabilitySet readSet(std::istream& input)
{
    size_t count;
    input >> count;
    CapabilitySet result;
    for (size_t i = 0; i < count; ++i)
    {
        unsigned name;
        input >> name;
        result.join(CapabilitySet(CapabilityName(name)));
    }
    return result;
}

void printTables()
{
    std::cout << "A " << int(CapabilityAtom::Count) << ' ';
    words(getAtomSetOfTargets());
    std::cout << ' ';
    words(getAtomSetOfStages());
    std::cout << '\n';
    auto target = CapabilityAtom::hlsl;
    CapabilityAtomSet empty;
    CapabilityAtomSet both;
    both.add(UInt(CapabilityAtom::hlsl));
    both.add(UInt(CapabilityAtom::glsl));
    for (auto* set : {&empty, &both})
    {
        const auto found = hasTargetAtom(*set, target);
        std::cout << "H " << found << ' ' << int(target) << '\n';
    }
    std::cout << "V " << int(getLatestSpirvAtom()) << ' ' << int(getLatestMetalAtom()) << ' '
              << int(getLatestHlslAtom()) << ' ' << int(getLatestGlslAtom()) << '\n';
    for (int raw = 0; raw < int(CapabilityAtom::Count); ++raw)
    {
        auto atom = CapabilityAtom(raw);
        std::cout << "C " << raw << ' ' << isDirectChildOfAbstractAtom(atom) << ' '
                  << isSpirvVersionAtom(atom) << ' ' << isTargetVersionAtom(atom) << ' '
                  << isSpirvExtensionAtom(atom) << ' '
                  << getCUDASMVersionForAtom(atom).getRawValue() << '\n';
    }
    for (int raw = 0; raw < int(CapabilityName::Count); ++raw)
    {
        auto name = CapabilityName(raw);
        auto& info = _getInfo(name);
        std::cout << raw << ' ' << int(info.flavor) << ' ' << int(info.abstractBase) << ' '
                  << info.rank << ' ' << int(findCapabilityName(info.name)) << ' '
                  << isInternalCapabilityName(name) << ' ';
        CapabilityName stage;
        std::cout << (isStageAtom(name, stage) ? int(stage) : -1) << ' ';
        text(info.name);
        std::cout << ' ' << info.canonicalRepresentation.getCount() << ' ';
        for (auto set : info.canonicalRepresentation)
        {
            words(*set);
            std::cout << ' ';
        }
        std::cout << '\n';
    }
}

void printProfile(std::string_view name)
{
    std::cout << "P ";
    text(name.data(), name.size());
    auto profile = Profile::lookUp(UnownedStringSlice(name.data(), name.size()));
    std::cout << ' ' << profile.raw << ' ' << int(profile.getStage()) << ' '
              << int(profile.getVersion()) << ' ' << int(profile.getFamily()) << ' ';
    text(UnownedStringSlice(profile.getName()));
    std::cout << ' ';
    text(getHLSLProfileName(profile).getUnownedSlice());
    std::cout << ' ';
    printSet(profile.getCapabilityName());
}

void printProfiles()
{
#define PROFILE(TAG, NAME, STAGE, VERSION) printProfile(#NAME);
#define PROFILE_ALIAS(TAG, DEF, NAME) printProfile(#NAME);
#include "slang/slang-profile-defs.h"

    printProfile("invalid_profile_name");
    for (const auto& entry : getStageInfos())
    {
        auto stage = findStageByName(String(entry.name));
        std::cout << "S ";
        text(UnownedStringSlice(entry.name));
        std::cout << ' ' << int(stage) << ' ' << int(getAtomFromStage(stage)) << ' '
                  << isRaytracingStage(stage) << ' ';
        text(getStageText(stage));
        std::cout << ' ';
        text(UnownedStringSlice(getStageName(stage)));
        std::cout << '\n';
    }
}

void printOperations(const CapabilitySet& left, const CapabilitySet& right)
{
    std::cout << (left == right) << ' ' << left.isIncompatibleWith(right) << ' '
              << left.implies(right) << ' ' << int(left.atLeastOneSetImpliedInOther(right)) << ' '
              << left.joinWithOtherWillChangeThis(right) << '\n';
    auto copy = left;
    printSet(copy.join(right));
    copy = left;
    copy.unionWith(right);
    printSet(copy);
    copy = left;
    copy.nonDestructiveJoin(right);
    printSet(copy);
    copy = left;
    printSet(copy.getTargetsThisHasButOtherDoesNot(right));
    printSet(copy.getStagesThisHasButOtherDoesNot(right));
    for (auto options : {CheckCapabilityRequirementOptions::AvailableCanHaveSubsetOfAbstractAtoms,
                        CheckCapabilityRequirementOptions::MustHaveEqualAbstractAtoms})
    {
        CapabilityAtomSet failed;
        CheckCapabilityRequirementResult result;
        CapabilitySet::checkCapabilityRequirement(options, left, right, failed, result);
        std::cout << int(result) << ' ';
        words(failed);
        std::cout << '\n';
    }
}
} // namespace

int printCompilerOptionCases();
int printEmissionCases();

int main(int argc, char** argv)
{
    if (argc == 2 && std::string_view(argv[1]) == "compiler-options")
        return printCompilerOptionCases();
    if (argc == 2 && std::string_view(argv[1]) == "emission")
        return printEmissionCases();
    for (char command; std::cin >> command;)
    {
        if (command == 'T')
        {
            printTables();
        }
        else if (command == 'P')
        {
            printProfiles();
        }
        else if (command == 'O')
        {
            const auto left = readSet(std::cin);
            const auto right = readSet(std::cin);
            printOperations(left, right);
        }
        else if (command == 'B')
        {
            const auto left = readSet(std::cin);
            const auto right = readSet(std::cin);
            const auto target = readSet(std::cin);
            bool equal = false;
            auto better = left.isBetterForTarget(right, target, equal);
            std::cout << better << ' ' << equal << '\n';
        }
        else if (command == 'V')
        {
            const auto profile = readSet(std::cin);
            unsigned version;
            size_t count;
            std::cin >> version >> count;
            List<CapabilityName> requested;
            for (size_t i = 0; i < count; ++i)
            {
                unsigned name;
                std::cin >> name;
                requested.add(CapabilityName(name));
            }
            std::cout << doRequestedCapabilitiesRaiseTargetVersionAboveProfile(
                profile, requested, CapabilityAtom(version)) << '\n';
        }
        else if (command == 'G')
        {
            auto glsl = readSet(std::cin);
            auto spirv = readSet(std::cin);
            glsl.addSpirvVersionFromOtherAsGlslSpirvVersion(spirv);
            printSet(glsl);
        }
        else
        {
            return 2;
        }
        if (!std::cin)
            return 2;
    }
}
