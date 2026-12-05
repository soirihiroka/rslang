#include "slang/ir/slang-ir-insts-stable-names.h"
#include "slang/ir/slang-ir.h"

#include <iostream>

using namespace Slang;

int main()
{
    std::cout << "limits\t" << kIROpCount << '\t' << kIROp_Invalid << '\t' << kIROpMask_OpMask
              << '\t' << kIROpMeta_OtherShift << '\t' << kInvalidStableName << '\n';

    UInt maxStableName = 0;
    const int32_t auxiliaryBits = 0x7 << kIROpMeta_OtherShift;
    for (int32_t value = 0; value < kIROpCount; ++value)
    {
        const auto opcode = IROp(value);
        const auto info = getIROpInfo(opcode);
        const auto encoded = IROp(value | auxiliaryBits);
        const auto encodedInfo = getIROpInfo(encoded);
        const auto stableName = getOpcodeStableName(opcode);
        if (stableName > maxStableName)
            maxStableName = stableName;
        std::cout << "op\t" << opcode << '\t' << info.name << '\t' << info.fixedArgCount << '\t'
                  << info.flags << '\t' << info.isHoistable() << '\t' << info.isGlobal() << '\t'
                  << stableName << '\t' << findIROp(UnownedStringSlice(info.name)) << '\t'
                  << getOpcodeStableName(encoded) << '\t' << encodedInfo.name << '\t'
                  << encodedInfo.fixedArgCount << '\t' << encodedInfo.flags << '\n';
    }
    for (UInt stableName = 0; stableName <= maxStableName + 2; ++stableName)
        std::cout << "stable\t" << stableName << '\t' << getStableNameOpcode(stableName) << '\n';
    std::cout << "invalid\t" << findIROp(toSlice("invalid")) << '\t'
              << findIROp(toSlice("not_an_ir_opcode")) << '\t' << getOpcodeStableName(kIROp_Invalid)
              << '\t' << getStableNameOpcode(kInvalidStableName) << '\t'
              << getStableNameOpcode(UInt(-1)) << '\n';
    std::cout << "ranges\t" << kIROp_FirstType << '\t' << kIROp_LastType << '\t'
              << kIROp_FirstBasicType << '\t' << kIROp_LastBasicType << '\t'
              << kIROp_FirstDecoration << '\t' << kIROp_LastDecoration << '\n';
}
