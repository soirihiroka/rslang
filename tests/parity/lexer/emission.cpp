// Compare emitter tables at Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "slang/emission/slang-emit-metal.h"
#include "slang/emission/slang-emit-precedence.h"
#include "slang/emission/slang-extension-tracker.h"

#include <iostream>
using namespace Slang;

namespace
{
void dump(UnownedStringSlice value)
{
    std::cout << value.getLength() << ':';
    std::cout.write(value.begin(), value.getLength());
}
struct MetalPrelude : MetalSourceEmitter
{
    static void print()
    {
        for (const char* text :
             {kMetalBuiltinPreludeMatrixCompMult,
              kMetalBuiltinPreludeMatrixReshape,
              kMetalBuiltinPreludeVectorReshape,
              kMetalBuiltinPreludeMatrixFmod,
              kMetalBuiltinPreludeSimdgroupMatrixOps,
              kMetalBuiltinPreludeLogging,
              kMetalBuiltinPreludeTextureFence})
        {
            dump(UnownedStringSlice(text));
        }
    }
};
void print(const ShaderExtensionTracker& tracker)
{
    std::cout << int(tracker.getRequiredProfileVersion()) << " "
              << tracker.getSPIRVVersion().getRawValue() << "\n";
    for (auto ext : tracker.getExtensions())
    {
        dump(ext);
        std::cout << int(*ext.end()) << " ";
    }
    StringBuilder buf;
    buf.append("prefix\n");
    tracker.appendExtensionRequireLinesForGLSL(buf);
    tracker.appendExtensionRequireLinesForWGSL(buf);
    dump(buf.getUnownedSlice());
    std::cout << "\n";
}
void info(const EmitOpInfo& i)
{
    std::cout << (i.op ? i.op : "<context>") << ' ' << int(i.leftPrecedence) << ' '
              << int(i.rightPrecedence) << '\n';
}
} // namespace
int printEmissionCases()
{
    for (int i = 0; i < int(EmitOp::CountOf); ++i)
    {
        auto outer = getInfo(EmitOp(i));
        info(outer);
        for (int j = 0; j < int(EmitOp::CountOf); ++j)
        {
            auto inner = getInfo(EmitOp(j));
            info(leftSide(outer, inner));
            info(rightSide(outer, inner));
        }
    }
    for (int i = 0; i <= kIROpCount; ++i)
    {
        std::cout << int(getEmitOpForOp(IROp(i))) << ' '
                  << int(getEmitOpForOp(IROp(i | (3 << kIROpMeta_OtherShift)))) << '\n';
    }
    for (int i = 0; i < int(BaseType::CountOfPrimitives); ++i)
    {
        ShaderExtensionTracker tracker;
        tracker.requireBaseTypeExtension(BaseType(i));
        tracker.requireBaseTypeExtension(BaseType(i));
        print(tracker);
    }
    ShaderExtensionTracker tracker;
    auto custom = UnownedStringSlice::fromLiteral("GL_external");
    tracker.requireExtension(custom);
    tracker.requireBaseTypeExtension(BaseType::IntPtr);
    tracker.requireBaseTypeExtension(BaseType::Half);
    tracker.requireBaseTypeExtension(BaseType::UInt8);
    tracker.requireExtension(custom);
    tracker.requireBaseTypeExtension(BaseType::UInt64);
    tracker.requireExtension(UnownedStringSlice::fromLiteral(""));
    tracker.requireExtension(UnownedStringSlice::fromLiteral("GL_X\0suffix"));
    tracker.requireVersion(ProfileVersion::GLSL_450);
    tracker.requireVersion(ProfileVersion::GLSL_330);
    tracker.requireSPIRVVersion(SemanticVersion(1, 6, 1));
    tracker.requireSPIRVVersion(SemanticVersion(1, 6));
    print(tracker);
    MetalPrelude::print();
    return 0;
}
