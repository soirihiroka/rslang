// Exercises pinned Slang module serialization at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-diagnostic-sink.h"
#include "core/slang-performance-profiler.h"
#include "core/slang-blob.h"
#include "core/slang-render-api-util.h"
#include "core/slang-riff.h"
#include "core/slang-test-tool-util.h"
#include "core/slang-writer.h"
#include "slang/emission/slang-emit-base.h"
#include "slang/ir-passes/slang-check-out-of-bound-access.h"
#include "slang/ir-passes/slang-ir-lower-dynamic-dispatch-insts.h"
#include "slang/ir-passes/slang-ir-pytorch-cpp-binding.h"
#include "slang/ir-passes/slang-ir-translate-global-varying-var.h"
#include "slang/ir-passes/slang-ir-collect-global-uniforms.h"
#include "slang/ir-passes/slang-ir-coverage-instrument.h"
#include "slang/ir-passes/slang-ir-metadata.h"
#include "compiler-core/slang-artifact-associated-impl.h"
#include "slang/ir-passes/slang-ir-lower-append-consume-structured-buffer.h"
#include "slang/ir-passes/slang-ir-lower-cpu-resource-types.h"
#include "slang/ir-passes/slang-ir-lower-buffer-element-type.h"
#include "slang/ir-passes/slang-ir-byte-address-legalize.h"
#include "slang/ir-passes/slang-ir-legalize-resource-globals.h"
#include "slang/ir-passes/slang-ir-use-uninitialized-values.h"
#include "slang/ir-passes/slang-ir-synthesize-active-mask.h"
#include "slang/ir-passes/slang-ir-ray-tracing-legalize.h"
#include "slang/ir-passes/slang-ir-lower-binding-query.h"
#include "slang/ir-passes/slang-ir-fuse-satcoop.h"
#include "slang/ir-passes/slang-ir-lower-out-parameters.h"
#include "slang/ir-passes/slang-ir-specialize-resources.h"
#include "slang/ir-passes/slang-ir-inline.h"
#include "slang/ir-passes/slang-ir-specialize-resource-selections.h"
#include "slang/emission/slang-emit-hlsl.h"
#include "slang/ir-passes/slang-ir-obfuscate-loc.h"
#include "slang/emission/slang-emit-source-writer.h"
#include "slang/ir-passes/slang-ir-restructure-scoping.h"
#include "slang/ir-passes/slang-ir-restructure.h"
#include "slang/ir-passes/slang-ir-cuda-immutable-load.h"
#include "slang/ir-passes/slang-ir-simplify-for-emit.h"
#include "slang/ir-passes/slang-ir-float-non-uniform-resource-index.h"
#include "slang/ir-passes/slang-ir-liveness.h"
#include "slang/ir-passes/slang-ir-explicit-global-init.h"
#include "slang/ir-passes/slang-ir-constexpr.h"
#include "slang/ir-passes/slang-ir-check-unsupported-inst.h"
#include "slang/ir-passes/slang-ir-lower-result-type.h"
#include "slang/ir-passes/slang-ir-lower-reinterpret.h"
#include "slang/ir-passes/slang-ir-any-value-marshalling.h"
#include "slang/ir-passes/slang-ir-specialize-address-space.h"
#include "slang/ir-passes/slang-ir-eliminate-undefined-opaque-handles.h"
#include "slang/ir-passes/slang-ir-specialize-function-call.h"
#include "slang/ir-passes/slang-ir-defunctionalization.h"
#include "slang/ir-passes/slang-ir-specialize-arrays.h"
#include "slang/ir-passes/slang-ir-specialize-buffer-load-arg.h"
#include "slang/ir-passes/slang-ir-eliminate-multilevel-break.h"
#include "slang/ir-passes/slang-ir-loop-unroll.h"
#include "slang/ir-passes/slang-ir-ssa-simplification.h"
#include "slang/ir-passes/slang-ir-peephole.h"
#include "slang/ir-passes/slang-ir-sccp.h"
#include "slang/ir-passes/slang-ir-thread-switch-on-constant-phi.h"
#include "slang/ir-passes/slang-ir-ssa.h"
#include "slang/ir-passes/slang-ir-defer-buffer-load.h"
#include "slang/ir-passes/slang-ir-redundancy-removal.h"
#include "slang/ir-passes/slang-ir-single-return.h"
#include "slang/ir-passes/slang-ir-simplify-cfg.h"
#include "slang/ir-passes/slang-ir-legalize-matrix-types.h"
#include "slang/ir-passes/slang-ir-legalize-global-values.h"
#include "slang/ir-passes/slang-ir-lower-cuda-builtin-types.h"
#include "slang/ir-passes/slang-ir-any-value-inference.h"
#include "slang/ir-passes/slang-ir-lower-tuple-types.h"
#include "slang/ir-passes/slang-ir-loop-inversion.h"
#include "slang/ir-passes/slang-ir-resource-selection-diagnostics.h"
#include <spirv/unified1/spirv.h>
#include "slang/ir-passes/slang-ir-insert-debug-value-store.h"
#include "slang/ir-passes/slang-ir-bind-existentials.h"
#include "slang/ir-passes/slang-ir-lower-bit-cast.h"
#include "slang/ir-passes/slang-ir-extract-value-from-type.h"
#include "slang/ir-passes/slang-ir-ssa-register-allocate.h"
#include "slang/ir-passes/slang-ir-eliminate-phis.h"
#include "slang/ir-passes/slang-ir-legalize-binary-operator.h"
#include "slang/ir-passes/slang-ir-propagate-func-properties.h"
#include "slang/ir-passes/slang-ir-cleanup-void.h"
#include "slang/ir-passes/slang-ir-lower-optional-type.h"
#include "slang/ir-passes/slang-ir-entry-point-decorations.h"
#include "slang/ir-passes/slang-ir-lower-combined-texture-sampler.h"
#include "slang/ir-passes/slang-ir-variable-scope-correction.h"
#include "slang/ir-passes/slang-ir-addr-inst-elimination.h"
#include "slang/ir-passes/slang-ir-wrap-structured-buffers.h"
#include "slang/ir-passes/slang-ir-typeflow-set.h"
#include "slang/ir-passes/slang-ir-expand-autodiff-parameter-contexts.h"
#include "slang/ir-passes/slang-ir-glsl-liveness.h"
#include "slang/ir-passes/slang-ir-lower-defer.h"
#include "slang/ir-passes/slang-ir-autodiff-region.h"
#include "slang/ir-passes/slang-ir-detect-uninitialized-resources.h"
#include "slang/ir-passes/slang-ir-specialize-stage-switch.h"
#include "slang/ir-passes/slang-ir-late-require-capability.h"
#include "slang/slang-code-gen.h"
#include "slang/ir-passes/slang-ir-lower-l-value-cast.h"
#include "slang/ir-passes/slang-ir-legalize-image-subscript.h"
#include "slang/ir-passes/slang-ir-lower-glsl-ssbo-types.h"
#include "slang/ir-passes/slang-ir-lower-coopvec.h"
#include "slang/ir-passes/slang-ir-legalize-vector-types.h"
#include "slang/ir-passes/slang-ir-legalize-empty-array.h"
#include "slang/ir-passes/slang-ir-legalize-composite-select.h"
#include "slang/ir-passes/slang-ir-lower-dynamic-resource-heap.h"
#include "slang/layout-and-binding/slang-type-layout.h"
#include "slang/slang-linkable-impls.h"
#include "slang/ir-passes/slang-ir-lower-conditional-type.h"
#include "slang/ir-passes/slang-ir-lower-error-handling.h"
#include "slang/ir-passes/slang-ir-bit-field-accessors.h"
#include "slang/ir-passes/slang-ir-lower-expand-type.h"
#include "slang/ir-passes/slang-ir-lower-com-methods.h"
#include "slang/ir-passes/slang-ir-com-interface.h"
#include "slang/ir-passes/slang-ir-marshal-native-call.h"
#include "slang/ir-passes/slang-ir-dll-import.h"
#include "slang/ir-passes/slang-ir-dll-export.h"
#include "slang/ir-passes/slang-ir-early-raytracing-intrinsic-simplification.h"
#include "slang/ir-passes/slang-ir-lower-copy-logical.h"
#include "slang/ir-passes/slang-ir-lower-enum-type.h"
#include "slang/ir-passes/slang-ir-remove-unused-generic-param.h"
#include "slang/ir-passes/slang-ir-undo-param-copy.h"
#include "slang/ir-passes/slang-ir-call-graph.h"
#include "slang/ir-passes/slang-ir-check-optional-none-usage.h"
#include "slang/ir-passes/slang-ir-check-push-constant-blocks.h"
#include "slang/ir-passes/slang-ir-check-recursion.h"
#include "slang/ir-passes/slang-ir-check-shader-parameter-type.h"
#include "slang/ir-passes/slang-ir-check-specialize-generic-with-existential.h"
#include "slang/ir-passes/slang-ir-dce.h"
#include "slang/ir-passes/slang-ir-deduplicate-generic-children.h"
#include "slang/ir-passes/slang-ir-dominators.h"
#include "slang/ir-passes/slang-ir-entry-point-pass.h"
#include "slang/ir-passes/slang-ir-entry-point-raw-ptr-params.h"
#include "slang/ir-passes/slang-ir-fix-entrypoint-callsite.h"
#include "slang/ir-passes/slang-ir-hlsl-legalize.h"
#include "slang/ir-passes/slang-ir-init-local-var.h"
#include "slang/ir-passes/slang-ir-legalize-array-return-type.h"
#include "slang/ir-passes/slang-ir-legalize-mesh-outputs.h"
#include "slang/ir-passes/slang-ir-legalize-uniform-buffer-load.h"
#include "slang/ir-passes/slang-ir-lower-matrix-swizzle-store.h"
#include "slang/ir-passes/slang-ir-mesh-output-reads.h"
#include "slang/ir-passes/slang-ir-missing-return.h"
#include "slang/ir-passes/slang-ir-operator-shift-overflow.h"
#include "slang/ir-passes/slang-ir-reachability.h"
#include "slang/ir-passes/slang-ir-resolve-texture-format.h"
#include "slang/ir-passes/slang-ir-resolve-varying-input-ref.h"
#include "slang/ir-passes/slang-ir-specialize-matrix-layout.h"
#include "slang/ir-passes/slang-ir-specialize-target-switch.h"
#include "slang/ir-passes/slang-ir-string-hash.h"
#include "slang/ir-passes/slang-ir-strip-debug-info.h"
#include "slang/ir-passes/slang-ir-strip-default-construct.h"
#include "slang/ir-passes/slang-ir-strip-legalization-insts.h"
#include "slang/ir-passes/slang-ir-strip.h"
#include "slang/ir-passes/slang-ir-user-type-hint.h"
#include "slang/ir-passes/slang-ir-util-hlsl.h"
#include "slang/ir-passes/slang-ir-vk-invert-y.h"
#include "slang/ir-passes/slang-ir-wrap-cbuffer-element.h"
#include "slang/ir-passes/slang-legalize-types.h"
#include "slang/ir/slang-ir-clone.h"
#include "slang/ir/slang-ir-insts.h"
#include "slang/ir/slang-ir-layout.h"
#include "slang/ir/slang-ir-util.h"
#include "slang/ir/slang-ir-validate.h"
#include "slang/serialization/slang-serialize-ir.h"
#include "slang/serialization/slang-serialize-source-loc.h"
#include "slang/slang-global-session.h"
#include "slang/slang-module.h"
#include "slang/slang-session.h"
#include "slang/slang-target-program.h"
#include "slang/slang-target.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <initializer_list>
#include <iostream>
#include <iterator>
#include <unordered_map>
#include <vector>

using namespace Slang;

static constexpr char kSymbol[] = "ir_fixture_symbol";
static constexpr uint64_t kFloatBits = UINT64_C(0x7ff8000000000042);
static constexpr uintptr_t kPointerBits = static_cast<uintptr_t>(UINT64_C(0x00001234fedcba98));

static RefPtr<IRModule> makeModule(Session& session, SourceLoc sourceLoc)
{
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    module->setName(session.getNamePool()->getName(toSlice("ir_fixture")));

    auto* type = module->_allocateInst(kIROp_IntType, 0);
    auto* literal = module->_allocateInst<IRConstant>(kIROp_IntLit, 0);
    literal->value.intVal = -903;
    auto* flag = module->_allocateInst<IRConstant>(kIROp_BoolLit, 0);
    flag->value.intVal = 1;
    auto* floating = module->_allocateInst<IRConstant>(kIROp_FloatLit, 0);
    floating->value.floatVal = std::bit_cast<double>(kFloatBits);
    auto* pointer = module->_allocateInst<IRConstant>(kIROp_PtrLit, 0);
    pointer->value.ptrVal = reinterpret_cast<void*>(kPointerBits);
    auto* voidLiteral = module->_allocateInst<IRConstant>(kIROp_VoidLit, 0);

    constexpr size_t header =
        offsetof(IRConstant, value) + offsetof(IRConstant::StringValue, chars);
    auto* string = static_cast<IRConstant*>(
        module->_allocateInst(kIROp_StringLit, 0, header + sizeof(kSymbol) - 1));
    string->value.stringVal.numChars = sizeof(kSymbol) - 1;
    memcpy(string->value.stringVal.chars, kSymbol, sizeof(kSymbol) - 1);
    const char payload[]{'a', '\0', char(0xff)};
    auto* blob =
        static_cast<IRConstant*>(module->_allocateInst(kIROp_BlobLit, 0, header + sizeof(payload)));
    blob->value.stringVal.numChars = sizeof(payload);
    memcpy(blob->value.stringVal.chars, payload, sizeof(payload));

    auto* first = module->_allocateInst(kIROp_GlobalConstant, 1);
    auto* second = module->_allocateInst(kIROp_GlobalConstant, 1);
    auto* exportA = module->_allocateInst(kIROp_ExportDecoration, 1);
    auto* exportB = module->_allocateInst(kIROp_ExportDecoration, 1);
    for (auto* instruction :
         {static_cast<IRInst*>(literal),
          static_cast<IRInst*>(string),
          type,
          first,
          static_cast<IRInst*>(blob),
          static_cast<IRInst*>(flag),
          static_cast<IRInst*>(floating),
          static_cast<IRInst*>(pointer),
          static_cast<IRInst*>(voidLiteral),
          second})
        instruction->insertAtEnd(root);
    exportA->insertAtStart(first);
    exportB->insertAtStart(second);

    literal->typeUse.init(literal, type);
    first->typeUse.init(first, type);
    second->typeUse.init(second, type);
    first->getOperands()[0].init(first, literal);
    second->getOperands()[0].init(second, literal);
    exportA->getOperands()[0].init(exportA, string);
    exportB->getOperands()[0].init(exportB, string);
    first->sourceLoc = sourceLoc;
    second->sourceLoc = sourceLoc;
    return module;
}

static int writeModule()
{
    Session session;
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file =
        sources.createSourceFileWithString(PathInfo::makeFromString("ir.slang"), "ab\ncd\n");
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto module = makeModule(session, SourceLoc::fromRaw(view->getRange().begin.getRaw() + 4));

    RIFF::Builder builder;
    RIFF::BuildCursor cursor(builder);
    cursor.beginListChunk(SerialBinary::kContainerFourCc);
    SerialSourceLocWriter locWriter(&sources);
    writeSerializedModuleIR(cursor, module, &locWriter);
    SerialSourceLocData sourceData;
    locWriter.write(&sourceData);
    if (SLANG_FAILED(sourceData.writeTo(cursor)))
        return 1;
    cursor.endChunk();
    ComPtr<ISlangBlob> output;
    if (SLANG_FAILED(builder.writeToBlob(output.writeRef())))
        return 1;
    std::cout.write(
        static_cast<const char*>(output->getBufferPointer()),
        std::streamsize(output->getBufferSize()));
    return 0;
}

static int readModule()
{
    const std::vector<char> bytes(
        (std::istreambuf_iterator<char>(std::cin)),
        std::istreambuf_iterator<char>());
    const auto* root = RIFF::RootChunk::getFromBlob(bytes.data(), bytes.size());
    if (!root)
        return 2;
    const auto* ir = root->findDataChunk(PropertyKeys<IRModule>::IRModule);
    const auto* debug = root->findListChunk(SerialSourceLocData::kDebugFourCc);
    if (!ir || !debug)
        return 2;

    UInt64 version = 0;
    UInt64 format = 0;
    String compiler;
    String name;
    if (SLANG_FAILED(readSerializedModuleInfo(ir, &compiler, version, &name, &format)))
        return 3;
    std::cout << version << '\t' << format << '\t' << compiler.getBuffer() << '\t'
              << name.getBuffer() << '\n';

    SourceManager destination;
    destination.initialize(nullptr, nullptr);
    SerialSourceLocData sourceData;
    SerialSourceLocReader locReader;
    if (SLANG_FAILED(sourceData.readFrom(debug)) ||
        SLANG_FAILED(locReader.read(&sourceData, &destination)))
        return 4;
    Session session;
    RefPtr<IRModule> module;
    if (SLANG_FAILED(readSerializedModuleIR(ir, &session, &locReader, module)))
        return 5;
    auto symbols = module->findSymbolByMangledName(ImmutableHashedString(toSlice(kSymbol)));
    std::cout << "symbols\t" << symbols.getCount() << '\n';

    std::vector<IRInst*> instructions;
    std::unordered_map<IRInst*, int> indices;
    traverseInstsInSerializationOrder(
        module->getModuleInst(),
        [&](IRInst* inst)
        {
            indices[inst] = int(instructions.size());
            instructions.push_back(inst);
        });
    const auto indexOf = [&](IRInst* inst) { return inst ? indices.at(inst) : -1; };
    for (auto* inst : instructions)
    {
        std::cout << int(inst->getOp()) << '\t' << indexOf(inst->getParent()) << '\t'
                  << indexOf(inst->typeUse.get());
        for (UInt i = 0; i < inst->getOperandCount(); ++i)
            std::cout << '\t' << indexOf(inst->getOperand(i));
        if (inst->sourceLoc.isValid())
        {
            auto location = destination.getHumaneLoc(inst->sourceLoc);
            std::cout << '\t' << location.pathInfo.foundPath.getBuffer() << ':' << location.line
                      << ':' << location.column;
        }
        if (inst->getOp() == kIROp_IntLit || inst->getOp() == kIROp_BoolLit)
            std::cout << '\t' << static_cast<IRConstant*>(inst)->value.intVal;
        if (inst->getOp() == kIROp_FloatLit)
            std::cout << '\t'
                      << std::bit_cast<uint64_t>(static_cast<IRConstant*>(inst)->value.floatVal);
        if (inst->getOp() == kIROp_PtrLit)
            std::cout << '\t'
                      << reinterpret_cast<uintptr_t>(static_cast<IRConstant*>(inst)->value.ptrVal);
        if (inst->getOp() == kIROp_StringLit || inst->getOp() == kIROp_BlobLit)
        {
            auto text = static_cast<IRConstant*>(inst)->getStringSlice();
            std::cout << '\t' << text.getLength();
            for (char byte : text)
                std::cout << ':' << unsigned(uint8_t(byte));
        }
        std::cout << "\tuses";
        for (auto* use = inst->firstUse; use; use = use->nextUse)
        {
            auto* user = use->getUser();
            std::cout << ':' << indexOf(user) << ':';
            if (use == &user->typeUse)
                std::cout << 't';
            else
                std::cout << use - user->getOperands();
        }
        std::cout << '\n';
    }
    return 0;
}

static int exerciseBuilder()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    struct FloatCase
    {
        IROp op;
        double input;
    };
    const FloatCase cases[]{
        {kIROp_FloatType, std::bit_cast<double>(UINT64_C(0xfff0000840000000))},
        {kIROp_FloatType, -0.0},
        {kIROp_HalfType, 1023.5 / (1u << 24)},
        {kIROp_FloatE4M3Type, 15.0 / 1024.0},
        {kIROp_FloatE5M2Type, 7.0 / (1u << 17)},
        {kIROp_BFloat16Type, 1.0 + 1.0 / 256.0},
    };
    for (const auto& item : cases)
    {
        auto* type = builder.getType(item.op);
        auto* first = static_cast<IRConstant*>(builder.getFloatValue(type, item.input));
        auto* second = builder.getFloatValue(type, item.input);
        std::cout << int(item.op) << '\t' << std::bit_cast<uint64_t>(first->value.floatVal) << '\t'
                  << (first == second) << '\n';
    }

    auto* intType = builder.getIntType();
    auto* floatType = builder.getFloatType();
    auto* unsignedLength = builder.getIntValue(builder.getUIntType(), 8);
    auto* signedLength = builder.getIntValue(intType, 8);
    auto* array = builder.getArrayTypeBase(kIROp_ArrayType, floatType, unsignedLength);
    auto* equivalent = builder.getArrayTypeBase(kIROp_ArrayType, floatType, signedLength);
    std::cout << "array\t" << (array == equivalent) << '\t'
              << (array->getOperand(1) == signedLength) << '\n';

    auto* generated = builder.getArrayType(floatType, unsignedLength);
    auto* strided = builder.getArrayType(floatType, unsignedLength, signedLength);
    std::cout << "generated-array\t" << (generated == equivalent) << '\t'
              << (generated->getOperand(1) == unsignedLength) << '\t'
              << (strided->getOperand(1) == unsignedLength) << '\t'
              << (strided->getOperand(2) == signedLength) << '\n';

    auto* root = module->getModuleInst();
    auto* specRate = builder.getSpecConstRate();
    auto* constExpr = builder.getConstExprRate();
    auto* specInt = builder.getRateQualifiedType(specRate, intType);
    auto* constInt = builder.getRateQualifiedType(constExpr, intType);
    auto* specFloat = builder.getRateQualifiedType(specRate, floatType);
    const auto globalParam = [&](IRType* type)
    {
        auto* inst = module->_allocateInst(kIROp_GlobalParam, 0);
        inst->typeUse.init(inst, type);
        inst->insertAtEnd(root);
        return inst;
    };
    auto* specialization = globalParam(specInt);
    auto* runtime = globalParam(intType);
    auto* floatSpecialization = globalParam(specFloat);
    IRInst* constantArgs[]{specialization, signedLength};
    IRInst* mixedArgs[]{specialization, runtime};
    IRInst* floatingArgs[]{floatSpecialization, builder.getFloatValue(floatType, 0.5)};
    auto* sum = builder.createIntrinsicInst(constInt, kIROp_Add, 2, constantArgs);
    auto* sameSum = builder.createIntrinsicInst(intType, kIROp_Add, 2, constantArgs);
    auto* mixed = builder.createIntrinsicInst(intType, kIROp_Add, 2, mixedArgs);
    auto* floating = builder.createIntrinsicInst(floatType, kIROp_Add, 2, floatingArgs);
    std::cout << "spec\t" << (sum == sameSum) << '\t' << (sum->getFullType() == specInt) << '\t'
              << (sum->getParent() == root) << '\t' << (mixed->getParent() == nullptr) << '\t'
              << (floating->getParent() == nullptr) << '\n';
    return 0;
}

static int exerciseStructuredBuilder()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    auto* integer = builder.getIntType();
    auto* source = builder.emitDebugSource(toSlice("debug.slang"), toSlice("int f() {}"), true);
    auto* compilation = builder.emitDebugCompilationUnit(source);
    auto* name = builder.getStringValue(toSlice("f"));
    auto* line = builder.getIntValue(7);
    auto* column = builder.getIntValue(1);
    auto* function = builder.emitDebugFunction(name, line, column, source, integer, nullptr);
    auto* withParent = builder.emitDebugFunction(name, line, column, source, integer, compilation);
    auto* scope = builder.emitDebugLexicalBlock(source, line, column, function);
    auto* var = builder.emitDebugVar(integer, source, line, column, scope, nullptr);
    auto* parameter = builder.emitDebugVar(integer, source, line, column, scope, column);
    auto* inlineSite = builder.emitDebugInlinedAt(line, column, source, function, nullptr);
    auto* nested = builder.emitDebugInlinedAt(line, column, source, function, inlineSite);
    std::cout << "debug\t" << function->getOperandCount() << '\t' << withParent->getOperandCount()
              << '\t' << var->getOperandCount() << '\t' << parameter->getOperandCount() << '\t'
              << inlineSite->getOperandCount() << '\t' << nested->getOperandCount() << '\t'
              << (nested->getOperand(4) == inlineSite) << '\n';

    auto* shortType = builder.getArrayTypeBase(kIROp_ArrayType, integer, builder.getIntValue(2));
    auto* boundaryType =
        builder.getArrayTypeBase(kIROp_ArrayType, integer, builder.getIntValue(4096));
    auto* longType = builder.getArrayTypeBase(kIROp_ArrayType, integer, builder.getIntValue(4097));
    auto* array = builder.emitDefaultConstruct(shortType, false);
    auto* boundary = builder.emitDefaultConstruct(boundaryType, false);
    auto* deferred = builder.emitDefaultConstruct(longType, true);
    std::cout << "default\t" << int(array->getOp()) << '\t' << array->getOperandCount() << '\t'
              << (array->getOperand(0) == array->getOperand(1)) << '\t'
              << (builder.emitDefaultConstruct(longType, false) == nullptr) << '\t'
              << int(deferred->getOp()) << '\t' << boundary->getOperandCount() << '\n';

    auto* interfaceType = module->_allocateInst(kIROp_InterfaceType, 0);
    interfaceType->insertAtEnd(module->getModuleInst());
    IRInst* matrixArgs[]{interfaceType, column, line, line, column};
    auto* matrixType = builder.getType(kIROp_CoopMatrixType, 5, matrixArgs);
    auto* matrix = builder.emitDefaultConstruct(matrixType, false);
    std::cout << "coop\t" << int(matrix->getOp()) << '\t' << matrix->getOperandCount() << '\t'
              << (matrix->getOperand(0) == nullptr) << '\n';

    auto* heap = builder.emitSPIRVResourceDescriptorHeap();
    auto* value = builder.getIntValue(50);
    auto* alignment = builder.getIntValue(16);
    auto* defaultStore = builder.emitByteAddressBufferStore(heap, column, value);
    auto* alignedStore = builder.emitByteAddressBufferStore(heap, column, alignment, value);
    auto* nullAlignment = builder.emitByteAddressBufferStore(heap, column, nullptr, value);
    auto* defaultAlignment = cast<IRIntLit>(defaultStore->getOperand(2));
    std::cout << "resource\t" << defaultStore->getOperandCount() << '\t'
              << int(defaultAlignment->getDataType()->getOp()) << '\t'
              << defaultAlignment->getValue() << '\t' << (alignedStore->getOperand(2) == alignment)
              << '\t' << nullAlignment->getOperandCount() << '\t'
              << (nullAlignment->getOperand(2) == nullptr) << '\n';
    return 0;
}

static int exerciseCasts()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* f32 = builder.getFloatType();
    auto* i32 = builder.getIntType();
    auto* boolean = builder.getBoolType();
    auto* floating = builder.getFloatValue(f32, -2.75);
    auto* compared = builder.emitCast(boolean, floating);
    auto* constexprCompare = builder.emitConstexprCast(boolean, floating);
    auto* discarded = builder.emitCast(builder.getVoidType(), floating);
    auto* constType = builder.getRateQualifiedType(builder.getConstExprRate(), i32);
    auto* qualified = builder.emitCast(constType, floating, false);
    auto* string = builder.getStringValue(toSlice("x"));
    bool rejectsOther = builder.emitCast(i32, string, false) == nullptr;
    auto* builtin = builder.emitCast(i32, string, true);
    std::cout << "cast\t" << int(compared->getOp()) << '\t' << compared->getOperandCount() << '\t'
              << int(constexprCompare->getOp()) << '\t' << constexprCompare->getOperandCount()
              << '\t' << int(discarded->getOp()) << '\t' << int(qualified->getOp()) << '\t'
              << (qualified->getFullType() == constType) << '\t' << rejectsOther << '\t'
              << int(builtin->getOp()) << '\n';

    auto* enumType = module->_allocateInst(kIROp_EnumType, 1);
    enumType->getOperands()[0].init(enumType, i32);
    enumType->insertAtEnd(root);
    auto* rows = builder.getIntValue(2);
    auto* columns = builder.getIntValue(3);
    auto* layout = builder.getIntValue(1);
    IRInst* fromShape[]{enumType, rows, columns, layout};
    IRInst* toShape[]{f32, rows, columns, layout};
    auto* from = builder.getType(kIROp_MatrixType, 4, fromShape);
    auto* to = builder.getType(kIROp_MatrixType, 4, toShape);
    const auto global = [&](IRType* type)
    {
        auto* param = module->_allocateInst(kIROp_GlobalParam, 0);
        param->typeUse.init(param, type);
        param->insertAtEnd(root);
        return param;
    };
    auto* converted = builder.emitCast(to, global(from));
    auto* middle = converted->getOperand(0);
    auto* middleType = middle->getFullType();
    std::cout << "chain\t" << int(middle->getOp()) << '\t' << int(converted->getOp()) << '\t'
              << int(middleType->getOperand(0)->getOp()) << '\t'
              << (middleType->getOperand(1) == rows && middleType->getOperand(2) == columns &&
                  middleType->getOperand(3) == layout)
              << '\n';

    auto* vec3 = global(builder.getVectorType(i32, IRIntegerValue(3)));
    auto* shrink = builder.emitVectorReshape(builder.getVectorType(i32, IRIntegerValue(2)), vec3);
    auto* grow = builder.emitVectorReshape(builder.getVectorType(i32, IRIntegerValue(4)), vec3);
    auto* zero = cast<IRIntLit>(grow->getOperand(3));
    std::cout << "reshape\t" << int(shrink->getOp()) << '\t' << shrink->getOperandCount() << '\t'
              << int(grow->getOp()) << '\t' << grow->getOperandCount() << '\t' << zero->getValue()
              << '\n';

    IRInst* elements[]{rows, columns};
    auto* tuple = builder.emitMakeTuple(2, elements);
    std::cout << "tuple\t" << (builder.emitGetTupleElement(i32, tuple, UInt(1)) == columns);
    if constexpr (sizeof(UInt) == 8)
    {
        auto* wide = builder.emitGetTupleElement(i32, tuple, UInt(UINT64_C(0x100000000)));
        std::cout << '\t' << int(wide->getOp()) << '\t'
                  << cast<IRIntLit>(wide->getOperand(1))->getValue();
    }
    std::cout << '\n';
    return 0;
}

static int exerciseDeclarations()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* detached = builder.createGeneric();
    auto* generic = builder.emitGeneric();
    builder.setInsertInto(generic);
    auto* first = builder.emitBlock();
    auto* marker = builder.addDecoration(first, kIROp_KeepAliveDecoration);
    auto* sameMarker = builder.addDecoration(first, kIROp_KeepAliveDecoration);
    auto* ordinary = builder.emitVar(integer);
    auto* tail = builder.emitParam(integer);
    auto* head = builder.emitParamAtHead(integer);
    auto* second = builder.emitBlock();
    std::cout << "declarations\t" << (detached->getParent() == nullptr) << '\t'
              << (generic->getParent() == root) << '\t' << (marker == sameMarker) << '\t'
              << (first->getFirstParam() == head && head->getNextParam() == tail &&
                  first->getFirstOrdinaryInst() == ordinary)
              << '\t' << (first->getNextInst() == second && second->getParent() == generic) << '\t'
              << (builder.getBlock() == second) << '\n';

    builder.setInsertInto(root);
    auto* a = builder.createGlobalParam(integer);
    auto* b = builder.createFunc();
    builder.addDecoration(a, kIROp_HLSLExportDecoration);
    builder.addDecoration(a, kIROp_DownstreamModuleExportDecoration);
    builder.addDecoration(b, kIROp_DownstreamModuleExportDecoration);
    builder.addKnownBuiltinDecoration(a, KnownBuiltinDeclName::NullDifferential);
    builder.addAnnotation(a, AnnotationKind::ForwardDerivative, b);
    auto* linking = module->_getOrCreateLinkingInfo();
    auto exports = linking->getHLSLExports();
    std::cout << "link\t" << linking->getGlobalParams().getCount() << '\t' << exports.getCount()
              << '\t' << (exports[0] == a && exports[1] == b) << '\t'
              << linking->getKnownBuiltins().getCount() << '\t'
              << linking->getAnnotationsForTarget(a).getCount() << '\n';

    auto* inner = builder.getRateQualifiedType(builder.getConstExprRate(), integer);
    auto* ptr = builder.getPtrType(inner);
    auto* outer = builder.getRateQualifiedType(builder.getGroupSharedRate(), ptr);
    auto* address = builder.createGlobalParam(outer);
    auto* loaded = builder.emitLoad(address);
    auto* align = builder.getIntValue(16);
    auto* scope = builder.getIntValue(2);
    auto* aligned = builder.emitLoad(integer, address, align);
    auto* stored = builder.emitStore(address, loaded, align, scope);
    auto* copy = builder.emitCopyLogical(address, address, aligned);
    std::cout << "memory\t" << (loaded->getFullType() == integer) << '\t'
              << (stored->getFullType() == nullptr) << '\t' << stored->getOperandCount() << '\t'
              << (stored->getOperand(2) == aligned->getOperand(1)) << '\t'
              << int(stored->getOperand(3)->getOp()) << '\t' << copy->getOperandCount() << '\t'
              << (copy->getOperand(2) == aligned->getOperand(1)) << '\n';
    return 0;
}

static int exerciseControlFlow()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* function = builder.createFunc();
    builder.setInsertInto(function);
    auto* entry = builder.emitBlock();
    IRBlock* trueBlock = nullptr;
    IRBlock* falseBlock = nullptr;
    IRBlock* afterBlock = nullptr;
    auto* conditional =
        builder.emitIfElseWithBlocks(builder.getBoolValue(true), trueBlock, falseBlock, afterBlock);
    auto successors = entry->getSuccessors();
    auto first = successors.begin();
    auto second = first;
    ++second;
    std::cout << "if\t" << (entry->getTerminator() == conditional) << '\t'
              << (entry->getNextInst() == trueBlock && trueBlock->getNextInst() == afterBlock &&
                  afterBlock->getNextInst() == falseBlock)
              << '\t' << successors.getCount() << '\t'
              << (*first == trueBlock && *second == falseBlock) << '\t'
              << afterBlock->getPredecessors().getCount() << '\t'
              << (builder.getBlock() == trueBlock) << '\n';

    builder.emitBranch(afterBlock);
    auto* switchBreak = builder.createBlock();
    function->addBlock(switchBreak);
    builder.setInsertInto(falseBlock);
    auto* one = builder.getIntValue(1);
    auto* two = builder.getIntValue(2);
    IRInst* cases[]{one, afterBlock, two, afterBlock};
    builder.emitSwitch(one, switchBreak, afterBlock, 4, cases);
    std::cout << "switch\t" << falseBlock->getSuccessors().getCount() << '\t'
              << switchBreak->getPredecessors().getCount();
    auto incoming = afterBlock->getPredecessors();
    for (auto it = incoming.begin(); it != incoming.end(); ++it)
    {
        auto* use = it.getEdge().getUse();
        std::cout << '\t' << (*it == falseBlock ? 'f' : 't') << ':'
                  << use - use->getUser()->getOperands();
    }
    std::cout << '\n';

    std::cout << "reverse-switch";
    auto reversed = falseBlock->getSuccessors().reverse();
    for (auto it = reversed.begin(); it != reversed.end(); ++it)
        std::cout << '\t' << it.use - it.use->getUser()->getOperands();
    std::cout << '\n';

    builder.setInsertInto(root);
    auto* i32 = builder.getIntType();
    auto* array = builder.getArrayTypeBase(kIROp_ArrayType, i32, builder.getIntValue(8));
    auto* pointer = builder.getPtrType(array);
    auto* rate = builder.getRateQualifiedType(builder.getGroupSharedRate(), pointer);
    auto* storage = builder.createGlobalParam(rate);
    auto* element = builder.emitElementAddress(storage, one);
    auto* elementType = cast<IRPtrTypeBase>(element->getFullType());
    std::cout << "element\t" << int(element->getOp()) << '\t'
              << (elementType->getValueType() == i32) << '\t'
              << UInt64(elementType->getAddressSpace()) << '\t'
              << (elementType->getDataLayout() == nullptr) << '\n';

    const uint32_t rows[]{2, 1};
    const uint32_t columns[]{0, 3};
    auto* four = builder.getIntValue(4);
    IRInst* matrixShape[]{i32, four, four, builder.getIntValue(0)};
    auto* matrix = builder.getType(kIROp_MatrixType, 4, matrixShape);
    auto* dest = builder.emitVar(matrix);
    auto* vector = builder.getVectorType(i32, IRIntegerValue(2));
    IRInst* values[]{one, two};
    auto* source = builder.emitMakeVector(vector, 2, values);
    auto* store = builder.emitMatrixSwizzleStore(dest, source, 2, rows, columns);
    std::cout << "matrix-store\t" << (store->getFullType() == nullptr);
    for (UInt i = 2; i < store->getOperandCount(); ++i)
        std::cout << '\t' << cast<IRIntLit>(store->getOperand(i))->getValue();
    std::cout << '\n';
    return 0;
}

static int exerciseDominators()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    auto* function = builder.createFunc();
    std::vector<IRBlock*> blocks;
    for (int i = 0; i < 9; ++i)
    {
        auto* block = builder.createBlock();
        function->addBlock(block);
        blocks.push_back(block);
    }
    auto* condition = builder.getBoolValue(true);
    builder.setInsertInto(blocks[0]);
    auto* first = builder.emitVar(builder.getIntType());
    auto* second = builder.emitVar(builder.getIntType());
    builder.emitBranch(condition, blocks[1], blocks[2]);
    builder.setInsertInto(blocks[1]);
    builder.emitBranch(blocks[3]);
    builder.setInsertInto(blocks[2]);
    builder.emitBranch(condition, blocks[3], blocks[8]);
    builder.setInsertInto(blocks[3]);
    builder.emitBranch(condition, blocks[4], blocks[5]);
    builder.setInsertInto(blocks[4]);
    builder.emitReturn();
    builder.setInsertInto(blocks[5]);
    builder.emitMissingReturn();
    builder.setInsertInto(blocks[6]);
    builder.emitBranch(blocks[3]);
    builder.setInsertInto(blocks[7]);
    builder.emitBranch(blocks[7]);
    builder.setInsertInto(blocks[8]);
    builder.emitBranch(blocks[2]);

    auto blockNumber = [&](IRBlock* block)
    {
        for (size_t i = 0; i < blocks.size(); ++i)
            if (blocks[i] == block)
                return int(i);
        return -1;
    };
    auto printOrder = [&](const char* label, auto&& order)
    {
        std::cout << label;
        for (auto* block : order)
            std::cout << '\t' << blockNumber(block);
        std::cout << '\n';
    };
    List<IRBlock*> order;
    HashSet<IRBlock*> reachable;
    order.add(blocks[7]);
    computePostorder(function, order, reachable);
    printOrder("forward", order);
    printOrder("mirrored", getReverseMirroredPostorder(function));
    printOrder("reverse-cfg", getPostorderOnReverseCFG(function));
    std::cout << "reachable";
    for (auto* block : blocks)
        std::cout << '\t' << reachable.contains(block);
    std::cout << '\n';
    printOrder("discovery", reachable);
    auto* tree = module->findOrCreateDominatorTree(function);
    std::cout << "cache\t" << (tree != nullptr && module->findDominatorTree(function) == tree)
              << '\n';
    std::cout << "idom";
    for (auto* block : blocks)
        std::cout << '\t' << blockNumber(tree->getImmediateDominator(block));
    std::cout << '\n';
    printOrder("entry-children", tree->getImmediatelyDominatedBlocks(blocks[0]));
    printOrder("entry-descendants", tree->getProperlyDominatedBlocks(blocks[0]));
    printOrder("join-children", tree->getImmediatelyDominatedBlocks(blocks[3]));
    printOrder("dead-descendants", tree->getProperlyDominatedBlocks(blocks[6]));
    std::cout << "dominates\t" << tree->properlyDominates(blocks[6], blocks[6]) << '\t'
              << tree->dominates(blocks[6], blocks[4]) << '\t'
              << tree->immediatelyDominates(blocks[2], blocks[8]) << '\t'
              << tree->dominates(first, second) << '\t' << tree->dominates(second, first) << '\n';
    return 0;
}

static int exerciseStorageAndAsm()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* unsignedInt = builder.getUIntType();
    auto* one = builder.getIntValue(1);
    auto* two = builder.getIntValue(2);
    auto* iface = builder.createInterfaceType(0, nullptr);
    IRInst* interfaceOperand[]{iface};
    auto* comType = builder.getType(kIROp_ComPtrType, 1, interfaceOperand);
    auto* com = builder.createGlobalParam(comType);
    auto* ifaceValue = builder.createGlobalParam(iface);
    IRInst* bufferOperands[]{integer};
    auto* bufferType = builder.getType(kIROp_HLSLRWStructuredBufferType, 1, bufferOperands);
    auto* buffer = builder.createGlobalParam(bufferType);
    auto* wrappedBuffer =
        builder.createGlobalParam(builder.getAttributedType(bufferType, 0, nullptr));
    auto* function = builder.createFunc();
    builder.setInsertInto(function);
    auto* entry = builder.emitBlock();

    auto* config = builder.emitMakeStorageTypeLoweringConfig(
        AddressSpace::UserPointer,
        IRTypeLayoutRuleName::Std140,
        true);
    std::cout << "config\t" << int(config->getFullType()->getOp());
    for (UInt i = 0; i < config->getOperandCount(); ++i)
    {
        auto* operand = cast<IRIntLit>(config->getOperand(i));
        std::cout << '\t' << int(operand->getFullType()->getOp()) << ':' << operand->getValue();
    }
    std::cout << '\n';

    auto* external = builder.emitGlobalConstant(integer);
    auto* explicitNull = builder.emitGlobalConstant(integer, nullptr);
    auto* definition = builder.emitGlobalConstant(integer, one);
    std::cout << "global\t" << external->getOperandCount() << '\t'
              << (explicitNull->getOperandCount() == 1 && explicitNull->getOperand(0) == nullptr)
              << '\t' << (definition->getOperand(0) == one && definition->getParent() == root)
              << '\n';

    auto* local = builder.emitVar(integer);
    auto* load = builder.emitCastStorageToLogicalDeref(integer, local, config);
    auto* deref = builder.emitCastStorageToLogicalDeref(unsignedInt, local, config);
    auto* castValue = builder.emitCastStorageToLogical(unsignedInt, one, config);
    auto* size = builder.emitSizeOf(integer, builder.getDefaultBufferLayoutType());
    auto* shift = builder.emitShr(integer, two, one);
    auto* constShift = builder.emitConstexprShr(unsignedInt, two, one);
    auto* comparison = builder.emitLess(one, two);
    auto* mask = builder.emitWaveMaskMatch(unsignedInt, two, one);
    std::cout << "storage\t" << (builder.emitCastStorageToLogical(integer, one, config) == one)
              << '\t' << (load->getOperand(0) == local) << '\t'
              << (deref->getOperand(1) == config && castValue->getOperand(1) == config) << '\n';
    std::cout << "typed";
    for (auto* value : {load, deref, castValue, size, shift, constShift, comparison, mask})
        std::cout << '\t' << int(value->getOp()) << ':' << int(value->getFullType()->getOp());
    std::cout << '\n';

    auto* native = builder.emitGetNativePtr(ifaceValue);
    auto* fromCom = builder.emitGetNativePtr(com);
    auto* extractType = builder.emitExtractExistentialType(ifaceValue);
    auto* extractValue = builder.emitExtractExistentialValue(extractType, ifaceValue);
    auto* fromExtract = builder.emitGetNativePtr(extractValue);
    auto* managed = builder.emitVar(comType);
    auto* writeRef = builder.emitGetManagedPtrWriteRef(managed);
    std::cout << "native\t" << int(native->getFullType()->getOp()) << '\t'
              << (native->getFullType()->getOperand(0) == iface) << '\t'
              << (fromCom->getFullType() == native->getFullType()) << '\t'
              << (fromExtract->getOperand(0) == ifaceValue) << '\t'
              << (writeRef->getFullType()->getOperand(0) == native->getFullType()) << '\n';

    auto* elementPtr = builder.emitRWStructuredBufferGetElementPtr(buffer, one);
    auto* explicitPtrType = builder.getPtrType(unsignedInt);
    auto* explicitElementPtr =
        builder.emitRWStructuredBufferGetElementPtr(explicitPtrType, buffer, two);
    auto* marker = builder.emitNonUniformResourceIndexInst(one);
    auto* wrappedElement = builder.emitRWStructuredBufferGetElementPtr(wrappedBuffer, one);
    std::cout << "buffer\t" << (elementPtr->getFullType() == builder.getPtrType(integer)) << '\t'
              << (explicitElementPtr->getFullType() == explicitPtrType) << '\t'
              << (explicitElementPtr->getOperand(0) == buffer &&
                  explicitElementPtr->getOperand(1) == two)
              << '\t' << (marker->getFullType() == one->getFullType()) << '\t'
              << (wrappedElement->getFullType()->getOperand(0) == bufferType) << '\n';

    auto* asmBlock = builder.emitSPIRVAsm(integer);
    builder.setInsertInto(asmBlock);
    auto* opcode = builder.emitSPIRVAsmOperandLiteral(two);
    auto* detached = builder.createSPIRVAsmOperandInst(local);
    auto* attached = builder.emitSPIRVAsmOperandInst(local);
    auto* enumBare = builder.emitSPIRVAsmOperandEnum(one);
    auto* enumTyped = builder.emitSPIRVAsmOperandEnum(one, unsignedInt);
    auto* sample = builder.emitSPIRVAsmOperandSampledType(integer);
    auto* image = builder.emitSPIRVAsmOperandImageType(integer);
    auto* sampledImage = builder.emitSPIRVAsmOperandSampledImageType(integer);
    auto* result = builder.emitSPIRVAsmOperandResult();
    List<IRInst*> operands;
    operands.add(enumTyped);
    operands.add(result);
    auto* inst = builder.emitSPIRVAsmInst(opcode, operands);
    std::cout << "asm\t" << (asmBlock->getParent() == entry) << '\t'
              << (detached->getParent() == nullptr) << '\t' << (attached->getParent() == asmBlock)
              << '\t' << (attached->getFullType() == local->getFullType()) << '\t'
              << enumBare->getOperandCount() << '\t' << enumTyped->getOperandCount() << '\t'
              << (enumTyped->getOperand(1) == unsignedInt) << '\t'
              << int(sample->getFullType()->getOp()) << '\t' << int(image->getFullType()->getOp())
              << '\t' << int(sampledImage->getFullType()->getOp()) << '\t'
              << result->getOperandCount() << '\t'
              << (inst->getParent() == asmBlock && inst->getOperand(0) == opcode &&
                  inst->getOperand(1) == enumTyped && inst->getOperand(2) == result)
              << '\n';
    return 0;
}

static int exerciseLayouts()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    using Kind = LayoutResourceKind;

    IRTypeLayout::Builder scalarBuilder(&builder);
    scalarBuilder.addResourceUsage(Kind::Uniform, LayoutSize(1));
    scalarBuilder.addResourceUsage(Kind::ShaderResource, LayoutSize(2));
    scalarBuilder.addResourceUsage(Kind::Uniform, LayoutSize(3));
    scalarBuilder.addResourceUsage(Kind::DescriptorTableSlot, LayoutSize(0));
    scalarBuilder.addResourceUsage(Kind::MetalPayload, LayoutSize::invalid());
    scalarBuilder.addResourceUsage(Kind::MetalPayload, LayoutSize(4));
    scalarBuilder.addAlignment(Kind::Uniform, 4);
    scalarBuilder.addAlignment(Kind::ShaderResource, 8);
    scalarBuilder.addAlignment(Kind::DescriptorTableSlot, 16);
    scalarBuilder.addAlignment(Kind::MetalPayload, 2);
    scalarBuilder.addAlignment(Kind::PushConstantBuffer, 32);
    auto* scalar = scalarBuilder.build();
    std::cout << "sizes";
    for (auto* size : scalar->getSizeAttrs())
        std::cout << '\t' << uint32_t(size->getResourceKind()) << ':'
                  << size->getSize().unsafeGetRaw();
    std::cout << '\n';
    std::cout << "alignments";
    for (auto* alignment : scalar->getAlignmentAttrs())
        std::cout << '\t' << uint32_t(alignment->getResourceKind()) << ':'
                  << alignment->getAlignment() << ':' << alignment->getOperandCount();
    std::cout << '\n';

    IRTypeLayout::Builder scalarClone(&builder);
    scalarClone.addResourceUsageFrom(scalar);
    IRArrayTypeLayout::Builder arrayBuilder(&builder, scalar);
    arrayBuilder.addResourceUsage(Kind::Uniform, LayoutSize(20));
    arrayBuilder.addAlignment(Kind::Uniform, 16);
    auto* array = arrayBuilder.build();
    IRTypeLayout::Builder unboundedBuilder(&builder);
    unboundedBuilder.addResourceUsage(Kind::Uniform, LayoutSize::infinite());
    unboundedBuilder.addAlignment(Kind::Uniform, 32);
    auto* unbounded = unboundedBuilder.build();
    IRInst* alignmentArgs[]{builder.getIntValue(4), nullptr};
    auto* explicitNullAlignment =
        cast<IRTypeAlignmentAttr>(builder.getAttr(kIROp_TypeAlignmentAttr, 2, alignmentArgs));
    std::cout << "strides\t" << (scalarClone.build() == scalar) << '\t'
              << scalar->getStrideInBytes().unsafeGetRaw() << '\t'
              << array->getStrideInBytes().unsafeGetRaw() << '\t'
              << array->getElementStrideInBytes().unsafeGetRaw() << '\t'
              << (array->unwrapArray() == scalar) << '\t'
              << unbounded->getStrideInBytes().isInfinite() << '\t'
              << scalar->getAlignment(Kind::DescriptorTableSlot) << '\t'
              << uint32_t(explicitNullAlignment->getResourceKind()) << '\n';

    auto* wideSize =
        builder.getTypeSizeAttr(Kind::Uniform, LayoutSize::fromRaw(size_t(0x180000001ull)));
    auto* wideOffset = builder.getVarOffsetAttr(Kind::Uniform, UInt(0x180000001ull), 0);
    std::cout << "wide\t" << wideSize->getSize().unsafeGetRaw() << '\t' << wideOffset->getOffset()
              << '\n';

    IRVarLayout::Builder varBuilder(&builder, scalar);
    varBuilder.findOrAddResourceInfo(Kind::Uniform)->offset = LayoutOffset(0);
    auto* srv = varBuilder.findOrAddResourceInfo(Kind::ShaderResource);
    srv->offset = LayoutOffset(3);
    srv->space = 2;
    varBuilder.findOrAddResourceInfo(Kind::MetalAttribute)->offset = LayoutOffset::invalid();
    varBuilder.setSystemValueSemantic(String("SV_Position"), 0);
    varBuilder.setUserSemantic(String("TEXCOORD"), 3);
    varBuilder.setStage(Stage::Vertex);
    auto* var = varBuilder.build();
    std::cout << "offsets";
    for (auto* offset : var->getOffsetAttrs())
        std::cout << '\t' << uint32_t(offset->getResourceKind()) << ':' << offset->getOffset()
                  << ':' << offset->getSpace() << ':' << offset->getOperandCount();
    std::cout << '\n';
    IRVarLayout::Builder varClone(&builder, scalar);
    varClone.cloneEverythingButOffsetsFrom(var);
    auto* copy = varClone.build();
    auto* semantic = copy->findSystemValueSemanticAttr();
    std::cout << "var\t" << var->usesResourceKind(Kind::Uniform) << '\t'
              << var->usesResourceFromKinds(LayoutResourceKindFlag::make(Kind::ShaderResource))
              << '\t' << var->usesResourceKind(Kind::MetalAttribute) << '\t'
              << copy->getOffsetAttrs().getCount() << '\t' << uint32_t(copy->getStage()) << '\t'
              << semantic->getName().getLength() << '\t' << semantic->getIndex() << '\t'
              << int(var->getOperand(3)->getOp()) << '\t' << int(var->getOperand(4)->getOp())
              << '\t' << int(var->getOperand(5)->getOp()) << '\n';

    auto* key = builder.createStructKey();
    IRStructTypeLayout::Builder structBuilder(&builder);
    structBuilder.addField(key, var);
    auto* structure = structBuilder.build();
    auto* structVar = IRVarLayout::Builder(&builder, structure).build();
    IRParameterGroupTypeLayout::Builder groupBuilder(&builder);
    groupBuilder.setContainerVarLayout(copy);
    groupBuilder.setElementVarLayout(var);
    groupBuilder.setOffsetElementTypeLayout(structure);
    auto* group = groupBuilder.build();
    auto* groupVar = IRVarLayout::Builder(&builder, group).build();
    auto* directScope = builder.getEntryPointLayout(structVar, copy);
    auto* groupScope = builder.getEntryPointLayout(groupVar, copy);
    auto* function = builder.createFunc();
    auto* decoration = builder.addLayoutDecoration(function, directScope);
    builder.addHighLevelDeclDecoration(function, nullptr);
    std::cout << "scope\t" << (getScopeStructLayout(directScope) == structure) << '\t'
              << (getScopeStructLayout(groupScope) == structure) << '\t'
              << (structure->getFieldLayout(0) == var) << '\t'
              << (decoration->getLayout() == directScope) << '\t'
              << int(function->getFirstDecoration()->getOp()) << '\n';
    return 0;
}

static int exerciseIrDump()
{
    Session session;
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file =
        sources.createSourceFileWithString(PathInfo::makeFromString("ir.slang"), "ab\ncd\n");
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto mainLocation = SourceLoc::fromRaw(view->getRange().begin.getRaw() + 4);
    auto* includedFile = sources.createSourceFileWithString(
        PathInfo::makeFromString("included.slang"),
        "example\nlast");
    auto* includedView = sources.createSourceView(includedFile, nullptr, SourceLoc());
    auto includedLocation = SourceLoc::fromRaw(includedView->getRange().begin.getRaw() + 3);
    auto module = makeModule(session, mainLocation);
    auto* root = module->getModuleInst();

    auto emit = [&](IRInst* parent, IROp op, IRInst* ty, std::initializer_list<IRInst*> operands)
    {
        auto* inst = module->_allocateInst(op, Int(operands.size()));
        inst->insertAtEnd(parent);
        inst->typeUse.init(inst, ty);
        Int index = 0;
        for (auto* operand : operands)
            inst->getOperands()[index++].init(inst, operand);
        return inst;
    };
    auto* intLiteral = root->getFirstChild();
    auto* intType = intLiteral->getFullType();
    IRInst* blob = nullptr;
    for (auto* inst : module->getGlobalInsts())
        if (inst->getOp() == kIROp_BlobLit)
            blob = inst;
    IRBuilder builder(module);
    builder.setInsertInto(root);
    const char hintName[]{'9', '.', 'f', 'o', 'o', '_', char(0xff), '5'};
    auto* hint = builder.getStringValue(UnownedStringSlice(hintName, sizeof(hintName)));
    auto* rate = emit(root, kIROp_ConstExprRate, nullptr, {});
    auto* qualified = emit(root, kIROp_RateQualifiedType, nullptr, {rate, intType});
    auto* declaration = emit(root, kIROp_Func, intType, {});
    emit(declaration, kIROp_NameHintDecoration, nullptr, {hint});
    auto* generic = emit(root, kIROp_Generic, nullptr, {});
    auto* genericBlock = emit(generic, kIROp_Block, nullptr, {});
    auto* nested = emit(genericBlock, kIROp_Func, intType, {});
    emit(nested, kIROp_NameHintDecoration, nullptr, {hint});
    auto* first = emit(nested, kIROp_Block, nullptr, {});
    auto* second = emit(nested, kIROp_Block, nullptr, {});
    auto* parameter = emit(first, kIROp_Param, intType, {});
    emit(parameter, kIROp_NameHintDecoration, nullptr, {hint});
    emit(first, kIROp_Param, intType, {});
    auto* call = emit(first, kIROp_Call, intType, {declaration, parameter, nullptr});
    call->sourceLoc = includedLocation;
    emit(first, kIROp_Add, qualified, {parameter, intLiteral});
    auto* branch = emit(first, kIROp_UnconditionalBranch, nullptr, {second});
    branch->sourceLoc = includedLocation;

    auto* spirvAsm = emit(second, kIROp_SPIRVAsm, intType, {});
    auto* opcode = emit(spirvAsm, kIROp_SPIRVAsmOperandLiteral, intType, {intLiteral});
    auto* asmResult = emit(spirvAsm, kIROp_SPIRVAsmOperandResult, nullptr, {});
    emit(spirvAsm, kIROp_SPIRVAsmInst, nullptr, {opcode, asmResult});
    emit(second, kIROp_EmbeddedDownstreamIR, nullptr, {intLiteral, blob});
    emit(second, kIROp_Return, nullptr, {call})->sourceLoc = mainLocation;
    emit(genericBlock, kIROp_Return, nullptr, {nested});

    IRDumpOptions options;
    options.flags = IRDumpOptions::Flag::SourceLocations;
    StringBuilder output;
    output << "simplified\n";
    printSlangIRAssembly(output, module, options, &sources);
    output << "detailed\n";
    options.mode = IRDumpOptions::Mode::Detailed;
    printSlangIRAssembly(output, module, options, &sources);
    StringWriter writer(&output, WriterFlag::AutoFlush);
    dumpIR(nested, options, &sources, &writer);
    dumpIR(module, options, "labeled", nullptr, &writer);
    String literalText;
    intLiteral->dump(literalText);
    output << "literal=" << literalText << "\n";
    std::cout.write(output.getBuffer(), std::streamsize(output.getLength()));
    intLiteral->dump();
    return 0;
}

static int exerciseSideEffects()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* floatType = builder.getFloatType();
    auto* voidType = builder.getVoidType();
    auto* zero = builder.getIntValue(0);
    auto* one = builder.getIntValue(1);
    auto* floatZero = builder.getFloatValue(floatType, 0.0);
    auto* outType = builder.getType(kIROp_OutParamType, integer);
    auto* inoutType = builder.getType(kIROp_RefParamType, integer);
    auto makeCallee = [&](IRType* param, IROp decoration)
    {
        builder.setInsertInto(root);
        auto* callee = builder.createFunc();
        auto* signature = builder.getFuncType(param ? 1 : 0, param ? &param : nullptr, voidType);
        callee->setFullType(signature);
        if (decoration != kIROp_Nop)
            builder.addDecoration(callee, decoration);
        return callee;
    };
    auto* out = makeCallee(outType, kIROp_ReadNoneDecoration);
    auto* inout = makeCallee(inoutType, kIROp_ReadNoneDecoration);
    auto* pure = makeCallee(nullptr, kIROp_ReadNoneDecoration);
    auto* associated = makeCallee(nullptr, kIROp_ReadNoneDecoration);
    auto* unknown = makeCallee(nullptr, kIROp_Nop);
    auto* sideEffectFree = makeCallee(nullptr, kIROp_NoSideEffectDecoration);
    builder.addAnnotation(associated, AnnotationKind::ForwardDerivative, unknown);
    auto makeIgnoredParam = [&](IRType* paramType)
    {
        auto* callee = makeCallee(paramType, kIROp_ReadNoneDecoration);
        builder.setInsertInto(callee);
        builder.emitBlock();
        auto* param = builder.emitParam(paramType);
        builder.addDecoration(param, kIROp_IgnoreSideEffectsDecoration);
        builder.emitReturn();
        return callee;
    };
    auto* ignoreRef = makeIgnoredParam(inoutType);
    auto* ignoreOut = makeIgnoredParam(outType);

    builder.setInsertInto(root);
    auto* caller = builder.createFunc();
    builder.setInsertInto(caller);
    auto* entry = builder.emitBlock();
    auto callOne = [&](IRInst* callee, IRInst* value)
    {
        IRInst* args[]{value};
        return builder.emitCallInst(voidType, callee, 1, args);
    };
    auto* output = builder.emitVar(integer);
    builder.emitStore(output, one);
    auto* writeOut = callOne(out, output);
    auto* inoutVariable = builder.emitVar(integer);
    auto* writeInout = callOne(inout, inoutVariable);
    auto* observedVariable = builder.emitVar(integer);
    auto* writeObserved = callOne(out, observedVariable);
    auto* ordinaryLoad = builder.emitLoad(observedVariable);
    auto* callPure = builder.emitCallInst(voidType, pure, 0, nullptr);
    auto* callAssociated = builder.emitCallInst(voidType, associated, 0, nullptr);
    auto* callSideEffectFree = builder.emitCallInst(voidType, sideEffectFree, 0, nullptr);
    auto* callIgnored = builder.emitCallInst(voidType, unknown, 0, nullptr);
    builder.addDecoration(callIgnored, kIROp_IgnoreSideEffectsDecoration);

    auto* divZero = builder.emitDiv(integer, one, zero);
    auto* divNonzero = builder.emitDiv(integer, one, one);
    auto* divRuntime = builder.emitDiv(integer, one, ordinaryLoad);
    auto* divFloat = builder.emitDiv(floatType, floatZero, floatZero);
    auto* bufferType = builder.getType(kIROp_ConstantBufferType, integer);
    auto* buffer = builder.createGlobalParam(bufferType);
    auto* bufferLoad = builder.emitLoad(integer, buffer);
    auto* pointerType = builder.getPtrType(integer, AddressSpace::UniformConstant);
    auto* memory = builder.createGlobalParam(pointerType);
    auto* directLoad = builder.emitLoad(integer, memory);
    auto* sharedVariable = builder.createGlobalVar(integer);
    auto* callIgnoreRef = callOne(ignoreRef, sharedVariable);
    auto* callIgnoreOut = callOne(ignoreOut, sharedVariable);
    IRInst* arrayOperands[]{integer, builder.getIntValue(4)};
    auto* arrayType = builder.getType(kIROp_ArrayType, 2, arrayOperands);
    auto* arrayMemory =
        builder.createGlobalParam(builder.getPtrType(arrayType, AddressSpace::UniformConstant));
    IRInst* elementOperands[]{arrayMemory, zero};
    auto* element = builder.emitIntrinsicInst(pointerType, kIROp_GetElementPtr, 2, elementOperands);
    auto* elementLoad = builder.emitLoad(integer, element);
    auto* nullCall = builder.emitCallInst(voidType, nullptr, 0, nullptr);
    builder.emitReturn();

    builder.setInsertInto(root);
    auto* loopCaller = builder.createFunc();
    builder.setInsertInto(loopCaller);
    auto* loopEntry = builder.emitBlock();
    auto* body = builder.createBlock();
    auto* exit = builder.createBlock();
    loopCaller->addBlock(body);
    loopCaller->addBlock(exit);
    builder.setInsertInto(loopEntry);
    auto* carriedVariable = builder.emitVar(integer);
    builder.emitLoop(body, exit, body);
    builder.setInsertInto(body);
    auto* carried = callOne(inout, carriedVariable);
    builder.emitBranch(body);
    builder.setInsertInto(exit);
    builder.emitReturn();

    auto printEffects = [&](const char* label, std::initializer_list<IRInst*> instructions)
    {
        std::cout << label;
        Dictionary<IRInst*, bool> cache;
        for (auto* inst : instructions)
            std::cout << '\t' << inst->mightHaveSideEffects(SideEffectAnalysisOptions::None, &cache)
                      << ':'
                      << inst->mightHaveSideEffects(
                             SideEffectAnalysisOptions::UseDominanceTree,
                             &cache)
                      << ':' << isMovableInst(inst);
        std::cout << '\n';
    };
    printEffects(
        "calls",
        {writeOut,
         writeInout,
         writeObserved,
         callPure,
         callAssociated,
         callSideEffectFree,
         callIgnored,
         carried,
         callIgnoreRef,
         callIgnoreOut});
    printEffects(
        "operations",
        {divZero,
         divNonzero,
         divRuntime,
         divFloat,
         ordinaryLoad,
         bufferLoad,
         directLoad,
         elementLoad,
         entry});
    Dictionary<IRInst*, bool> nullCache;
    std::cout << "null\t"
              << nullCall->mightHaveSideEffects(SideEffectAnalysisOptions::None, &nullCache) << '\t'
              << nullCache.getCount() << '\n';
    return 0;
}

static int exerciseTargetIntrinsics()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    const CapabilitySet empty;
    const CapabilitySet hlsl(Slang::CapabilityName::hlsl);
    const CapabilitySet glsl(Slang::CapabilityName::glsl);
    const CapabilitySet metal(Slang::CapabilityName::metal);
    auto hlslFragment = hlsl;
    hlslFragment.join(CapabilitySet(Slang::CapabilityName::fragment));
    auto mixed = hlsl;
    mixed.unionWith(glsl);
    auto* mixedValue = cast<IRCapabilitySet>(builder.getCapabilityValue(mixed));
    auto decoded = mixedValue->getCaps();
    auto* wideAtom = builder.getIntValue(
        builder.getUInt64Type(),
        0x100000000ll + int(Slang::CapabilityName::hlsl));
    auto* wideConjunction = cast<IRCapabilitySet>(builder.createIntrinsicInst(
        builder.getCapabilitySetType(),
        kIROp_CapabilityConjunction,
        1,
        &wideAtom));
    auto narrowed = wideConjunction->getCaps();
    std::cout << "caps\t" << (mixedValue->getOp() == kIROp_CapabilityDisjunction) << '\t'
              << decoded.isIncompatibleWith(hlsl) << '\t' << decoded.isIncompatibleWith(glsl)
              << '\t' << decoded.isIncompatibleWith(metal) << '\t'
              << narrowed.isIncompatibleWith(hlsl) << '\t' << narrowed.isIncompatibleWith(glsl)
              << '\n';

    auto printDefinition = [&](const char* label, IRInst* callee, const CapabilitySet& caps)
    {
        UnownedStringSlice text;
        IRInst* source = nullptr;
        std::cout << label;
        if (findTargetIntrinsicDefinition(callee, caps, text, source))
        {
            std::cout << '\t' << int(source->getOp()) << '\t';
            std::cout.write(text.begin(), std::streamsize(text.getLength()));
        }
        std::cout << '\n';
    };

    auto* ranked = builder.createFunc();
    builder.addTargetIntrinsicDecoration(ranked, hlsl, toSlice("hlsl"));
    builder.addTargetIntrinsicDecoration(ranked, hlslFragment, toSlice("fragment-old"));
    builder.addTargetIntrinsicDecoration(ranked, hlslFragment, toSlice("fragment-new"));
    builder.addTargetIntrinsicDecoration(ranked, glsl, toSlice("glsl"));
    auto* prelude = builder.getStringValue(toSlice("include-hlsl"));
    builder.addDecoration(
        ranked,
        kIROp_RequirePreludeDecoration,
        builder.getCapabilityValue(hlsl),
        prelude);
    auto* any = findAnyTargetIntrinsicDecoration(ranked);
    auto* bestPrelude = as<IRRequirePreludeDecoration>(
        findBestTargetDecoration<IRRequirePreludeDecoration>(ranked, Slang::CapabilityName::hlsl));
    std::cout << "decoration\t" << (any && any->getDefinition() == toSlice("glsl")) << '\t'
              << (bestPrelude && bestPrelude->getPrelude() == toSlice("include-hlsl")) << '\n';
    printDefinition("rank-hlsl", ranked, hlsl);
    printDefinition("rank-fragment", ranked, hlslFragment);
    printDefinition("rank-glsl", ranked, glsl);
    printDefinition("rank-metal", ranked, metal);

    auto* filter = builder.createFunc();
    builder.addTargetIntrinsicDecoration(filter, empty, toSlice("default"));
    auto* boolean = builder.getBoolType();
    auto* wrappedBoolean = builder.getAttributedType(boolean, 0, nullptr);
    auto* wrappedInteger = builder.getAttributedType(builder.getIntType(), 0, nullptr);
    builder.addTargetIntrinsicDecoration(
        filter,
        hlsl,
        toSlice("wrapped-bool"),
        toSlice("boolean"),
        wrappedBoolean);
    builder.addTargetIntrinsicDecoration(
        filter,
        hlsl,
        toSlice("integral"),
        toSlice("integral"),
        wrappedInteger);
    builder.addTargetIntrinsicDecoration(
        filter,
        hlsl,
        toSlice("packed"),
        toSlice("floating"),
        builder.getType(kIROp_BFloat16Type));
    printDefinition("predicates", filter, hlsl);
    printDefinition("default", filter, glsl);

    auto* booleanFilter = builder.createFunc();
    builder.addTargetIntrinsicDecoration(
        booleanFilter,
        hlsl,
        toSlice("plain-bool"),
        toSlice("boolean"),
        boolean);
    printDefinition("boolean", booleanFilter, hlsl);
    auto* floatFilter = builder.createFunc();
    auto* wrappedFloat = builder.getAttributedType(builder.getFloatType(), 0, nullptr);
    builder.addTargetIntrinsicDecoration(
        floatFilter,
        hlsl,
        toSlice("floating"),
        toSlice("floating"),
        wrappedFloat);
    printDefinition("floating", floatFilter, hlsl);

    auto* body = builder.createFunc();
    builder.addTargetIntrinsicDecoration(body, empty, toSlice("generic-definition"));
    builder.addTargetDecoration(body, hlsl);
    builder.setInsertInto(body);
    builder.emitBlock();
    builder.emitReturn();
    builder.emitBlock();
    builder.emitGenericAsm(toSlice("first body"));
    builder.emitBlock();
    builder.emitGenericAsm(toSlice("second body"));
    printDefinition("marker", body, hlsl);
    printDefinition("unmarked", body, glsl);

    builder.setInsertInto(root);
    auto makeSpecialization = [&](IRInst* returned)
    {
        builder.setInsertInto(root);
        auto* generic = builder.emitGeneric();
        builder.setInsertInto(generic);
        builder.emitBlock();
        builder.emitReturn(returned);
        builder.setInsertInto(root);
        return builder.emitSpecializeInst(builder.getVoidType(), generic, 0, nullptr);
    };
    printDefinition("specialized-definition", makeSpecialization(ranked), hlslFragment);
    printDefinition("specialized-marker", makeSpecialization(body), hlsl);
    return 0;
}

static int exerciseIrDiagnostics()
{
    Session session;
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("callers.slang"),
        "a\nb\nc\nd\ne\nf\ng\nh\n");
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto location = [&](unsigned index)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + index * 2); };
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* intType = builder.getIntType();
    auto* floatType = builder.getFloatType();
    auto* zero = builder.getIntValue(intType, 0);
    auto* one = builder.getIntValue(intType, 1);
    auto* two = builder.getIntValue(intType, 2);
    auto* eight = builder.getIntValue(intType, 8);
    auto* padding = builder.getIntValue(intType, 255);
    auto makeType = [&](IROp op, std::initializer_list<IRInst*> operands)
    { return builder.getType(op, UInt(operands.size()), operands.begin()); };
    auto print = [](const char* label, IRInst* value)
    {
        StringBuilder text;
        printDiagnosticArg(text, value);
        auto slice = text.getUnownedSlice();
        std::cout << label << '\t';
        std::cout.write(slice.begin(), std::streamsize(slice.getLength()));
        std::cout << '\n';
    };

    auto* vector = makeType(kIROp_VectorType, {floatType, two});
    auto* operandType = makeType(kIROp_OptionalType, {vector});
    auto* coop = makeType(kIROp_CoopMatrixType, {floatType, two, eight, eight, one});
    auto* tensor = makeType(kIROp_TensorAddressingTensorViewType, {two, one, one, zero, padding});
    auto* multisample = makeType(kIROp_SubpassInputType, {floatType, one});
    auto* shape = builder.getType(kIROp_TextureShape2DType);
    auto* texture =
        makeType(kIROp_TextureType, {floatType, shape, one, one, eight, two, zero, one, zero});
    auto* interfaceType = builder.createInterfaceType(0, nullptr);
    auto* witness = builder.createWitnessTable(interfaceType, intType);
    builder.addNameHintDecoration(witness, toSlice("Witness"));
    auto* base = builder.emitGeneric();
    builder.addNameHintDecoration(base, toSlice("Base"));
    builder.setInsertInto(base);
    builder.emitBlock();
    builder.emitParam(builder.getTypeKind());
    auto* intParam = builder.emitParam(intType);
    builder.emitParam(witness->getDataType());
    builder.addNameHintDecoration(intParam, toSlice("MS"));
    auto* genericSubpass = makeType(kIROp_SubpassInputType, {floatType, intParam});
    auto* genericTexture = makeType(
        kIROp_TextureType,
        {floatType, shape, intParam, one, eight, one, zero, zero, zero});
    builder.emitReturn(genericSubpass);
    builder.setInsertInto(root);
    IRInst* specializationArgs[] = {intType, one, witness};
    auto* specialize =
        builder.emitSpecializeInst(builder.getTypeKind(), base, 3, specializationArgs);
    auto* linked = builder.createFunc();
    builder.addExportDecoration(linked, toSlice("_SLlinked"));
    print("linked", linked);
    builder.addNameHintDecoration(linked, toSlice("linked"));
    print("named", linked);
    print("wrapped", builder.getAttributedType(operandType, 0, nullptr));
    print("coop", coop);
    print("tensor", tensor);
    print("subpass", multisample);
    print("generic-subpass", genericSubpass);
    print("texture", texture);
    print("generic-texture", genericTexture);
    print("specialization", specialize);
    print("unnamed", builder.createParam(intType));
    print("none", nullptr);

    IRFunc* functions[7];
    IRBlock* blocks[7];
    for (unsigned index = 0; index < 7; ++index)
    {
        builder.setInsertInto(root);
        functions[index] = builder.createFunc();
        StringBuilder name;
        name << "func" << index;
        builder.addNameHintDecoration(functions[index], name.getUnownedSlice());
        builder.setInsertInto(functions[index]);
        blocks[index] = builder.emitBlock();
    }
    blocks[0]->sourceLoc = location(0);
    builder.setInsertInto(blocks[0]);
    auto* start = builder.emitReturn();
    builder.setInsertInto(blocks[6]);
    builder.emitCallInst(builder.getVoidType(), functions[0], 0, nullptr)->sourceLoc = location(7);
    for (unsigned index = 1; index < 7; ++index)
    {
        builder.setInsertInto(blocks[index]);
        builder.emitCallInst(builder.getVoidType(), functions[index - 1], 0, nullptr)->sourceLoc =
            location(index);
        builder.emitReturn();
    }
    std::cout << "position\t" << (getDiagnosticPos(start) == location(0)) << '\t'
              << getDiagnosticPos(static_cast<IRInst*>(nullptr)).isValid() << '\n';
    DiagnosticSink sink(&sources, nullptr);
    diagnoseCallStack(start, &sink);
    auto notes = sink.outputBuffer.getUnownedSlice();
    std::cout.write(notes.begin(), std::streamsize(notes.getLength()));
    return 0;
}

static int exerciseAddressAliasing()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    auto* function = builder.createFunc();
    auto* key = builder.createStructKey();
    auto* integer = builder.getIntType();
    auto* zero = builder.getIntValue(integer, 0);
    auto* one = builder.getIntValue(integer, 1);
    auto* two = builder.getIntValue(integer, 2);
    IRInst* innerOperands[] = {integer, two};
    auto* inner = builder.getType(kIROp_ArrayType, 2, innerOperands);
    IRInst* outerOperands[] = {inner, two};
    auto* outer = builder.getType(kIROp_ArrayType, 2, outerOperands);
    auto* structure = builder.createStructType();
    builder.createStructField(structure, key, outer);
    builder.setInsertInto(function);
    builder.emitBlock();
    auto* variable = builder.emitVar(structure);
    auto* field = builder.emitFieldAddress(variable, key);
    auto* element = builder.emitElementAddress(field, zero);
    auto* otherElement = builder.emitElementAddress(field, one);
    auto* last = builder.emitElementAddress(element, one);
    auto* samePrefix = builder.emitElementAddress(element, zero);
    auto* otherPrefix = builder.emitElementAddress(otherElement, one);
    auto* qualified = builder.getRateQualifiedType(builder.getConstExprRate(), last->getFullType());
    last->setFullType(qualified);
    std::cout << "alias\t" << canAddressesPotentiallyAlias(function, last, otherPrefix) << '\t'
              << canAddressesPotentiallyAlias(function, last, samePrefix) << '\t'
              << canAddressesPotentiallyAlias(function, last, field) << '\n';

    List<IRInst*> keys;
    keys.add(variable);
    keys.add(nullptr);
    List<IRInst*> types;
    types.add(nullptr);
    types.add(integer);
    auto* root = getRootAddr(last, keys, &types);
    std::cout << "chain\t" << (getRootAddr(last) == variable && root == variable) << '\t'
              << (keys.getCount() == 5 && keys[0] == key && keys[1] == zero && keys[2] == one &&
                  !keys[3] && keys[4] == variable)
              << '\t'
              << (types.getCount() == 5 && types[0] == field->getFullType() &&
                  types[1] == element->getFullType() && types[2] == qualified &&
                  types[3] == integer && !types[4])
              << '\n';
    return 0;
}

static int exerciseAddressEffects()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* voidType = builder.getVoidType();
    auto* ptr = builder.getPtrType(integer);
    auto* borrow = builder.getBorrowInParamType(integer, AddressSpace::Generic);
    auto* global = builder.createGlobalVar(integer);
    auto* opaque = builder.createFunc();
    auto* observer = builder.createFunc();
    auto* readNone = builder.createFunc();
    auto* consumer = builder.createFunc();
    auto* caller = builder.createFunc();
    builder.addDecoration(observer, kIROp_NoSideEffectDecoration);
    builder.addDecoration(readNone, kIROp_ReadNoneDecoration);
    builder.addDecoration(consumer, kIROp_ReadNoneDecoration);
    auto* textureShape = builder.getType(kIROp_TextureShape2DType);
    auto* zero = builder.getIntValue(integer, 0);
    auto* one = builder.getIntValue(integer, 1);
    IRInst* textureArgs[] = {integer, textureShape, zero, zero, zero, one, zero, zero, zero};
    auto* textureType = builder.getType(kIROp_TextureType, 9, textureArgs);
    auto* texture = builder.createGlobalParam(textureType);
    IRInst* coords[] = {zero, zero};
    auto* coordType = builder.getVectorType(integer, 2);

    builder.setInsertInto(caller);
    auto* entry = builder.emitBlock();
    auto* merge = builder.emitBlock();
    builder.setInsertInto(entry);
    auto* ordinaryParam = builder.emitParam(ptr);
    auto* borrowParam = builder.emitParam(borrow);
    auto* local = builder.emitVar(integer);
    auto* other = builder.emitVar(integer);
    auto* handles = builder.emitVar(textureType);
    auto* unknownCall = builder.emitCallInst(voidType, opaque, 0, nullptr);
    auto* observeCall = builder.emitCallInst(voidType, observer, 0, nullptr);
    auto* noReadCall = builder.emitCallInst(voidType, readNone, 0, nullptr);
    IRInst* args[] = {local};
    auto* passAddress = builder.emitCallInst(voidType, consumer, 1, args);
    auto* store = builder.emitStore(local, one);
    auto* coord = builder.emitIntrinsicInst(coordType, kIROp_MakeVector, 2, coords);
    auto intrinsic = [&](IRType* type, IROp op, std::initializer_list<IRInst*> operands)
    { return builder.emitIntrinsicInst(type, op, UInt(operands.size()), operands.begin()); };
    auto* imageSubscript = intrinsic(ptr, kIROp_ImageSubscript, {texture, coord, nullptr});
    auto* imageStore = intrinsic(voidType, kIROp_ImageStore, {texture, coord, one});
    auto* imageAtomic = intrinsic(integer, kIROp_AtomicAdd, {imageSubscript, one});
    auto* fence = intrinsic(voidType, kIROp_MetalTextureFence, {texture});
    auto* extension = intrinsic(
        voidType,
        kIROp_RequireTargetExtension,
        {builder.getStringValue(toSlice("test"))});
    IRInst* branchArgs[] = {borrowParam};
    auto* branch = builder.emitBranch(merge, 1, branchArgs);
    builder.setInsertInto(merge);
    auto* phi = builder.emitParam(borrow);
    auto* phiCall = builder.emitCallInst(voidType, opaque, 0, nullptr);
    builder.emitReturn();

    auto print = [&](const char* label, IRInst* inst, IRInst* address)
    {
        std::cout << label << '\t' << canInstHaveSideEffectAtAddress(caller, inst, address) << '\n';
    };
    auto printCall = [&](const char* label, IRCall* call, IRInst* address)
    {
        std::cout << label << '\t' << canInstHaveSideEffectAtAddress(caller, call, address) << '\t'
                  << canCallAccessAddress(caller, call, address) << '\n';
    };
    printCall("local", unknownCall, local);
    printCall("plain-param", unknownCall, ordinaryParam);
    printCall("borrow-param", unknownCall, borrowParam);
    printCall("phi", phiCall, phi);
    printCall("global-read", observeCall, global);
    printCall("global-read-none", noReadCall, global);
    printCall("passed-local", passAddress, local);
    printCall("distinct-local", passAddress, other);
    print("store-same", store, local);
    print("store-distinct", store, other);
    print("branch", branch, borrowParam);
    print("store-resource", imageStore, handles);
    print("store-texel", imageStore, imageSubscript);
    print("atomic-resource", imageAtomic, handles);
    print("atomic-texel", imageAtomic, imageSubscript);
    print("fence-resource", fence, handles);
    print("fence-texel", fence, imageSubscript);
    print("require-target", extension, local);
    return 0;
}

static int exerciseIrUtilities()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    auto* root = module->getModuleInst();
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* zero = builder.getIntValue(integer, 0);
    auto* one = builder.getIntValue(integer, 1);
    auto* two = builder.getIntValue(integer, 2);
    auto* firstKey = builder.createStructKey();
    auto* secondKey = builder.createStructKey();
    auto* absentKey = builder.createStructKey();
    IRInst* requirements[] = {
        builder.createInterfaceRequirementEntry(secondKey, two),
        builder.createInterfaceRequirementEntry(firstKey, one)};
    auto* interfaceType = builder.createInterfaceType(2, requirements);
    auto* witness = builder.createWitnessTable(interfaceType, integer);
    builder.createWitnessTableEntry(witness, firstKey, two);
    builder.createWitnessTableEntry(witness, secondKey, zero);
    auto* unitWitness = builder.createWitnessTable(builder.getVoidType(), integer);
    std::cout << "witness\t" << (findInterfaceRequirement(interfaceType, firstKey) == one) << '\t'
              << (findInterfaceRequirement(interfaceType, secondKey) == two) << '\t'
              << (findInterfaceRequirement(interfaceType, absentKey) == nullptr) << '\t'
              << (findWitnessTableEntry(witness, secondKey) == zero) << '\t'
              << (findWitnessTableEntry(witness, absentKey) == nullptr) << '\t'
              << (findWitnessTableEntry(unitWitness, absentKey) == builder.getVoidValue()) << '\n';

    auto* function = builder.createFunc();
    builder.addExportDecoration(function, toSlice("exported"));
    builder.addNameHintDecoration(function, toSlice("hint"));
    builder.addDecoration(function, kIROp_PublicDecoration);
    builder.addDecoration(function, kIROp_KeepAliveDecoration);
    removeLinkageDecorations(function);
    std::cout << "linkage\t"
              << (function->getFirstDecoration()->getOp() == kIROp_NameHintDecoration) << '\t'
              << (function->getFirstDecoration()->getNextInst() == nullptr) << '\n';

    builder.setInsertInto(function);
    auto* entry = builder.emitBlock();
    auto* coordType = builder.getVectorType(integer, 2);
    IRInst* vectorArgs[] = {zero, zero};
    auto* allZero = builder.emitIntrinsicInst(coordType, kIROp_MakeVector, 2, vectorArgs);
    vectorArgs[0] = one;
    auto* mixed = builder.emitIntrinsicInst(coordType, kIROp_MakeVector, 2, vectorArgs);
    auto* negativeZero = builder.getFloatValue(builder.getFloatType(), -0.0);
    std::cout << "numeric\t" << isZero(allZero) << '\t' << isZero(mixed) << '\t' << isOne(one)
              << '\t' << isZero(negativeZero) << '\t'
              << (getSwapSideComparisonOp(kIROp_Leq) == kIROp_Geq) << '\t'
              << (getSwapSideComparisonOp(kIROp_Add) == kIROp_Nop) << '\n';

    IRBlock* body = nullptr;
    IRBlock* onBreak = nullptr;
    auto* parameter = emitLoopBlocks(&builder, zero, two, body, onBreak);
    const bool preservedInsertion = builder.getBlock() == entry;
    auto* loop = as<IRLoop>(entry->getTerminator());
    auto* head = loop->getTargetBlock();
    auto* step = as<IRUnconditionalBranch>(loop->getContinueBlock()->getTerminator());
    auto incoming = getPhiArgs(parameter);
    std::cout << "loop\t" << preservedInsertion << '\t'
              << (head->getFirstParam() == parameter &&
                  body == as<IRIfElse>(head->getTerminator())->getTrueBlock())
              << '\t' << (onBreak == loop->getBreakBlock()) << '\t'
              << (incoming.getCount() == 2 && incoming[0] == step->getArg(0) && incoming[1] == zero)
              << '\n';
    removePhiArgs(parameter);
    std::cout << "phi\t" << (loop->getArgCount() == 0 && step->getArgCount() == 0) << '\n';

    builder.setInsertInto(root);
    auto* nestedFunction = builder.createFunc();
    builder.setInsertInto(nestedFunction);
    auto* nestedEntry = builder.emitBlock();
    auto* outerHead = builder.emitBlock();
    auto* innerHead = builder.emitBlock();
    auto* innerBreak = builder.emitBlock();
    auto* outerBreak = builder.emitBlock();
    builder.setInsertInto(nestedEntry);
    auto* outerLoop = as<IRLoop>(builder.emitLoop(outerHead, outerBreak, outerHead));
    builder.setInsertInto(outerHead);
    auto* innerLoop = as<IRLoop>(builder.emitLoop(innerHead, innerBreak, innerHead));
    builder.setInsertInto(innerHead);
    builder.emitBranch(outerBreak);
    builder.setInsertInto(innerBreak);
    builder.emitUnreachable();
    builder.setInsertInto(outerBreak);
    builder.emitReturn();
    bool hasOuterBreak = false;
    auto innerRegion = collectBlocksInRegion(nestedFunction, innerLoop, &hasOuterBreak);
    bool outerHasBreak = false;
    auto outerRegion = collectBlocksInRegion(nestedFunction, outerLoop, &outerHasBreak);
    std::cout << "regions\t" << hasOuterBreak << '\t'
              << (innerRegion.getCount() == 1 && innerRegion[0] == innerHead) << '\t'
              << outerHasBreak << '\t'
              << (outerRegion.getCount() == 2 && outerRegion[0] == outerHead &&
                  outerRegion[1] == innerHead)
              << '\n';

    builder.setInsertInto(root);
    auto* asmFunction = builder.createFunc();
    builder.setInsertInto(asmFunction);
    auto* asmBlock = builder.emitBlock();
    auto* var = builder.emitVar(integer);
    auto* asmValue = builder.emitSPIRVAsm(builder.getVoidType());
    builder.setInsertInto(asmValue);
    auto* firstLoad = builder.emitLoad(var);
    auto* operand = builder.emitSPIRVAsmOperandInst(firstLoad);
    auto* secondLoad = builder.emitLoad(var);
    List<IRInst*> asmOperands;
    asmOperands.add(operand);
    auto* instruction = builder.emitSPIRVAsmInst(zero, asmOperands);
    hoistInstOutOfASMBlocks(asmBlock);
    std::cout << "asm\t"
              << (var->getNextInst() == firstLoad && firstLoad->getNextInst() == secondLoad) << '\t'
              << (secondLoad->getNextInst() == asmValue) << '\t'
              << (asmValue->getFirstChild() == operand && operand->getNextInst() == instruction &&
                  instruction->getNextInst() == nullptr)
              << '\n';

    auto* half = builder.getType(kIROp_HalfType);
    auto* byte = builder.getType(kIROp_UInt8Type);
    auto* original = builder.getVectorType(half, 2);
    auto* replaced = as<IRVectorType>(replaceVectorElementType(original, integer));
    std::cout << "sampled\t" << (getSPIRVSampledElementType(original) == builder.getFloatType())
              << '\t' << (getSPIRVSampledElementType(byte) == builder.getUIntType()) << '\t'
              << (replaced && replaced->getElementType() == integer &&
                  replaced->getElementCount() == two)
              << '\n';
    return 0;
}

static int exerciseResourceTypes()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    auto* root = module->getModuleInst();
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* voidType = builder.getVoidType();
    auto* zero = builder.getIntValue(integer, 0);
    auto* one = builder.getIntValue(integer, 1);
    auto* two = builder.getIntValue(integer, 2);
    auto type = [&](IROp op, std::initializer_list<IRInst*> operands)
    { return builder.getType(op, UInt(operands.size()), operands.begin()); };
    auto* empty = builder.createStructType();
    auto* opaque = builder.createStructType();
    builder.addTargetIntrinsicDecoration(opaque, CapabilitySet(), toSlice("NativeOpaque"));
    auto* arrayOfEmpty = type(kIROp_ArrayType, {empty, two});
    auto* packed = builder.createStructType();
    builder.createStructField(packed, builder.createStructKey(), arrayOfEmpty);
    std::cout << "empty\t" << isStructEmpty(empty) << '\t' << isEmptyType(empty) << '\t'
              << isStructEmpty(opaque) << '\t' << isEmptyType(opaque) << '\t'
              << isStructEmpty(packed) << '\t' << isEmptyType(packed) << '\t'
              << isEmptyType(builder.getPtrType(empty)) << '\n';

    auto* shape = builder.getType(kIROp_TextureShape2DType);
    auto* texture =
        type(kIROp_TextureType, {integer, shape, zero, zero, zero, one, zero, zero, zero});
    auto* combined =
        type(kIROp_TextureType, {integer, shape, zero, zero, zero, one, zero, one, zero});
    auto* wrappedTexture = builder.getAttributedType(texture, 0, nullptr);
    auto* wrappedArray = builder.getRateQualifiedType(
        builder.getConstExprRate(),
        type(kIROp_ArrayType, {wrappedTexture, two}));
    auto* unbounded = type(kIROp_UnsizedArrayType, {texture});
    auto* append = type(kIROp_HLSLAppendStructuredBufferType, {integer});
    auto* unsizedBuffer = builder.getType(kIROp_HLSLUnsizedRWByteAddressBufferType);
    auto supported = [](IRInst* type)
    { return isResourceValueOrArrayTypeSupportedForPerInvocationReplacement(type); };
    std::cout << "resources\t" << isSingleResourceValueType(wrappedTexture) << '\t'
              << isSingleResourceValueType(wrappedArray) << '\t' << supported(wrappedArray) << '\t'
              << supported(combined) << '\t' << supported(unbounded) << '\t' << supported(append)
              << '\t' << isUnsizedBufferType(unsizedBuffer) << '\t' << supported(unsizedBuffer)
              << '\n';

    auto* global = builder.createGlobalVar(wrappedTexture);
    global->setFullType(builder.getAttributedType(global->getFullType(), 0, nullptr));
    const bool unmarked = isResourceGlobalCandidateForPerInvocationReplacement(global);
    builder.addDecoration(global, kIROp_FileOrNamespaceScopeMutableVarDecoration);
    const bool marked = isResourceGlobalCandidateForPerInvocationReplacement(global);
    const bool keepsPointee = getGlobalVarValueType(global) == wrappedTexture;
    global->setFullType(
        builder.getRateQualifiedType(builder.getConstExprRate(), global->getFullType()));
    std::cout << "global\t" << unmarked << '\t' << marked << '\t' << keepsPointee << '\t'
              << isResourceGlobalCandidateForPerInvocationReplacement(global) << '\n';

    auto* function = builder.createFunc();
    const bool unmarkedFunction = isShaderOrCudaKernelEntryPoint(function);
    builder.addDecoration(function, kIROp_CudaKernelDecoration);
    builder.setInsertInto(function);
    builder.emitBlock();
    auto* ptr = builder.getPtrType(integer);
    auto* outType = type(kIROp_OutParamType, {integer});
    auto* refType =
        builder.getRefParamType(integer, AccessQualifier::Read, AddressSpace::GroupShared);
    auto* wrappedRefType = builder.getAttributedType(refType, 0, nullptr);
    IRType* parameterTypes[] = {outType, wrappedRefType};
    auto* signature = builder.getFuncType(2, parameterTypes, voidType);
    auto* indirect = builder.emitParam(signature);
    auto* variable = builder.emitVar(integer);
    IRInst* args[] = {variable, variable};
    auto* call = builder.emitCallInst(voidType, indirect, 2, args);
    auto [info, valueType] = splitParameterDirectionAndType(wrappedRefType);
    std::cout << "call\t"
              << (findCallArgumentParameterType(call, call->getOperandUse(0)) == nullptr) << '\t'
              << (findCallArgumentParameterType(call, call->getOperandUse(1)) == outType) << '\t'
              << (findCallArgumentParameterType(call, call->getOperandUse(2)) == refType) << '\t'
              << (info.kind == ParameterDirectionInfo::Kind::Ref && valueType == integer) << '\t'
              << (fromDirectionAndType(&builder, info, valueType) == refType) << '\n';

    auto emit = [&](IRType* type, IROp op, std::initializer_list<IRInst*> operands)
    { return builder.emitIntrinsicInst(type, op, UInt(operands.size()), operands.begin()); };
    auto* projection = emit(ptr, kIROp_GetOffsetPtr, {variable, zero});
    auto* pointerCast = emit(ptr, kIROp_PtrCast, {projection});
    auto* valueCast = emit(integer, kIROp_BitCast, {projection});
    auto* query = emit(builder.getBoolType(), kIROp_IsInt, {variable});
    auto* store = builder.emitStore(variable, one);
    auto* constantBuffer =
        type(kIROp_ConstantBufferType, {integer, builder.getDefaultBufferLayoutType()});
    auto* ordinaryBuffer = builder.createGlobalParam(constantBuffer);
    auto* sbt = emit(constantBuffer, kIROp_GetOptiXSbtDataPtr, {});
    auto* forwardedSbt = emit(constantBuffer, kIROp_BitCast, {sbt});
    auto* layout = builder.getDefaultBufferLayoutType();
    auto* read = builder.getPoison(
        builder.getPtrType(integer, AccessQualifier::Read, AddressSpace::Generic, layout));
    auto* immutable = builder.getPoison(
        builder.getPtrType(integer, AccessQualifier::Immutable, AddressSpace::Generic, layout));
    auto* uniform = builder.getPoison(builder.getPtrType(integer, AddressSpace::Uniform));
    auto* textureHandle = type(kIROp_DescriptorHandleType, {wrappedTexture});
    auto* bufferHandle = type(kIROp_DescriptorHandleType, {unsizedBuffer});
    auto* node = type(kIROp_NodeOutputType, {packed});
    auto* emptyNode = builder.getType(kIROp_EmptyNodeOutputType);
    auto* assembly = builder.emitGenericAsm(toSlice("target text"));
    std::cout << "storage\t" << isAddressInst(projection) << '\t'
              << doesUserResultTransferStorageAccessFromUse(projection->getOperandUse(0)) << '\t'
              << doesUserResultTransferStorageAccessFromUse(projection->getOperandUse(1)) << '\t'
              << doesUserResultTransferStorageAccessFromUse(pointerCast->getOperandUse(0)) << '\t'
              << doesUserResultTransferStorageAccessFromUse(valueCast->getOperandUse(0)) << '\t'
              << doesUserResultTransferStorageAccessFromUse(store->getOperandUse(0)) << '\n';
    std::cout << "classifiers\t" << doesInstOnlyDependOnOperandTypes(query) << '\t'
              << doesInstOnlyDependOnOperandTypes(store) << '\t' << unmarkedFunction << '\t'
              << isShaderOrCudaKernelEntryPoint(function) << '\t'
              << (assembly && hasGenericAssemblyImplementation(function)) << '\t'
              << (getTypeStyle(kIROp_CharType) == kIROp_Invalid) << '\t'
              << (getTypeStyle(BaseType::Char) == kIROp_IntType) << '\n';
    std::cout << "immutability\t" << isPointerToImmutableLocation(ordinaryBuffer) << '\t'
              << isPointerToImmutableLocation(forwardedSbt) << '\t'
              << (peelAddressForwardingOps(forwardedSbt) == sbt) << '\t'
              << isPointerToImmutableLocation(read) << '\t'
              << isPointerToImmutableLocation(immutable) << '\t'
              << isPointerToImmutableLocation(uniform) << '\n';
    std::cout << "target-classes\t" << isDescriptorHandleRepresentedAsUInt64(textureHandle, false)
              << '\t' << isDescriptorHandleRepresentedAsUInt64(textureHandle, true) << '\t'
              << isDescriptorHandleRepresentedAsUInt64(bufferHandle, true) << '\t'
              << isWorkGraphRecordType(node) << '\t'
              << (getWorkGraphRecordElementType(node) == packed) << '\t'
              << isWorkGraphRecordType(emptyNode) << '\t'
              << (getWorkGraphRecordElementType(emptyNode) == nullptr) << '\t'
              << isImageSamplerOrAccelerationStructureType(texture) << '\t'
              << doesOpReadResourceContents(kIROp_ImageGatherOffset) << '\t'
              << doesOpProduceResourceContentAddress(kIROp_ImageSubscript) << '\n';
    return 0;
}

static int exerciseIrCloning()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    auto* root = module->getModuleInst();
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* floating = builder.getFloatType();
    auto* one = builder.getIntValue(integer, 1);
    auto* zero = builder.getIntValue(integer, 0);
    auto* name = builder.getStringValue(toSlice("cloneFixture"));
    auto* source = builder.emitDebugSource(toSlice("clone.slang"), toSlice("// fixture"), false);
    auto* debugType = builder.getFuncType(0, nullptr, builder.getVoidType());
    auto* debugFunction = builder.emitDebugFunction(name, one, zero, source, debugType);
    auto* lexicalScope = builder.emitDebugLexicalBlock(source, one, zero, debugFunction);
    auto* nestedScope = builder.emitDebugLexicalBlock(source, one, one, lexicalScope);
    auto* function = builder.createFunc();
    function->setFullType(debugType);
    builder.addDecoration(function, kIROp_DebugFuncDecoration, debugFunction);
    builder.addNameHintDecoration(function, name);
    builder.setInsertInto(function);
    auto* entry = builder.emitBlock();
    auto* exit = builder.emitBlock();
    builder.setInsertInto(entry);
    auto* extent = builder.emitParam(integer);
    auto* parameter = builder.emitParam(nullptr);
    IRInst* arrayOperands[] = {integer, extent};
    auto* array = builder.getType(kIROp_ArrayType, 2, arrayOperands);
    parameter->setFullType(array);
    parameter->sourceLoc = SourceLoc::fromRaw(71);
    builder.emitDebugScope(nestedScope, nullptr);
    IRInst* branchOperands[] = {parameter};
    builder.emitBranch(exit, 1, branchOperands)->sourceLoc = SourceLoc::fromRaw(72);
    builder.setInsertInto(exit);
    builder.emitParam(array);
    builder.emitReturn();

    builder.setInsertInto(root);
    IRCloneEnv local;
    auto* firstClone = as<IRFunc>(cloneInst(&local, &builder, function));
    auto* newEntry = firstClone->getFirstBlock();
    auto* newExit = firstClone->getLastBlock();
    auto* newExtent = newEntry->getFirstParam();
    auto* newParam = newExtent->getNextParam();
    auto* newArray = as<IRArrayType>(newParam->getFullType());
    auto* newBranch = as<IRUnconditionalBranch>(newEntry->getTerminator());
    std::cout << "flow\t" << (firstClone != function && lookUp(&local, function) == firstClone)
              << '\t' << (lookUp(&local, entry) == nullptr && lookUp(&local, extent) == nullptr)
              << '\t' << (newArray != array && newArray->getElementCount() == newExtent) << '\t'
              << (newBranch->getTargetBlock() == newExit && newBranch->getArg(0) == newParam)
              << '\t' << (newParam->sourceLoc.getRaw() == 71 && newBranch->sourceLoc.getRaw() == 72)
              << '\t' << (cloneInst(&local, &builder, function) == firstClone) << '\n';
    auto* newDebug = firstClone->findDecoration<IRDebugFuncDecoration>()->getDebugFunc();
    IRInst* scopeMarker = nullptr;
    for (auto* child : newEntry->getChildren())
    {
        if (child->getOp() == kIROp_DebugScope)
        {
            scopeMarker = child;
            break;
        }
    }
    if (!scopeMarker)
        return 1;
    auto* newNested = scopeMarker->getOperand(0);
    auto* newLexical = newNested->getOperand(3);
    std::cout << "debug\t" << (newDebug != debugFunction && newDebug->getParent() == root) << '\t'
              << (newNested != nestedScope && newLexical != lexicalScope) << '\t'
              << (newLexical->getOperand(3) == newDebug) << '\t'
              << (lookUp(&local, nestedScope) == nullptr) << '\n';

    IRCloneEnv shared;
    shared.squashChildrenMapping = true;
    shared.mapOldValToNew.add(extent, one);
    auto* secondClone = as<IRFunc>(cloneInst(&shared, &builder, function));
    auto* keptParam = secondClone->getFirstBlock()->getFirstParam();
    auto* remappedArray = as<IRArrayType>(keptParam->getFullType());
    std::cout << "squash\t" << (keptParam->getNextParam() == nullptr) << '\t'
              << (lookUp(&shared, entry) == secondClone->getFirstBlock()) << '\t'
              << (lookUp(&shared, parameter) == keptParam && lookUp(&shared, extent) == one) << '\t'
              << (remappedArray->getElementCount() == one) << '\t'
              << (lookUp(&shared, lexicalScope) != lexicalScope &&
                  lookUp(&shared, lexicalScope) != nullptr)
              << '\n';

    auto* generic = builder.emitGeneric();
    builder.addExportDecoration(generic, toSlice("_SLgeneric"));
    builder.setInsertInto(generic);
    builder.emitBlock();
    builder.emitReturn(builder.emitParam(builder.getTypeKind()));
    builder.setInsertInto(root);
    IRInst* specArgs[] = {integer, one};
    auto* specialization = builder.emitSpecializeInst(builder.getTypeKind(), generic, 2, specArgs);
    builder.addImportDecoration(specialization, toSlice("old-name"));
    IRCloneEnv specialized;
    specialized.mapOldValToNew.add(integer, floating);
    auto* specClone = cloneInst(&specialized, &builder, specialization);
    auto* specLinkage = specClone->findDecoration<IRLinkageDecoration>();
    auto symbol = specLinkage->getMangledName();
    std::cout << "specialized\t" << (specLinkage->getOp() == kIROp_ImportDecoration) << '\t';
    std::cout.write(symbol.begin(), std::streamsize(symbol.getLength()));
    std::cout << '\n';

    auto* interfaceType = builder.createInterfaceType(0, nullptr);
    auto* oldTable = builder.createWitnessTable(interfaceType, integer);
    auto* canonical = builder.createWitnessTable(interfaceType, floating);
    auto* oldKey = builder.createStructKey();
    auto* newKey = builder.createStructKey();
    builder.createWitnessTableEntry(oldTable, oldKey, integer);
    builder.createWitnessTableEntry(canonical, newKey, floating);
    IRCloneEnv dedup;
    dedup.mapOldValToNew.add(integer, floating);
    auto* returned = cloneInst(&dedup, &builder, oldTable);
    std::cout << "canonical\t" << (returned == canonical) << '\t'
              << (findWitnessTableEntry(canonical, oldKey) == nullptr) << '\t'
              << (findWitnessTableEntry(canonical, newKey) == floating) << '\n';

    auto* originalPtr = builder.getPtrType(integer);
    auto* mappedPtr = builder.getPtrType(floating);
    auto* originalLiteral =
        builder.getPtrValue(originalPtr, reinterpret_cast<void*>(uintptr_t(0x1234)));
    auto* existingLiteral =
        builder.getPtrValue(mappedPtr, reinterpret_cast<void*>(uintptr_t(0x1234)));
    originalLiteral->sourceLoc = SourceLoc::fromRaw(71);
    existingLiteral->sourceLoc = SourceLoc::fromRaw(72);
    IRCloneEnv ptrEnv;
    ptrEnv.mapOldValToNew.add(originalPtr, mappedPtr);
    auto* ptrClone = cloneInst(&ptrEnv, &builder, originalLiteral);
    std::cout << "pointer\t" << (ptrClone == existingLiteral) << '\t'
              << (ptrClone->getFullType() == mappedPtr) << '\t'
              << (ptrClone->sourceLoc.getRaw() == 72) << '\n';

    auto* argument = builder.createStructType();
    builder.addExportDecoration(argument, toSlice("_SLargument"));
    IRInst* sourceArgs[] = {integer};
    auto* unlinked = builder.emitSpecializeInst(builder.getTypeKind(), generic, 1, sourceArgs);
    IRCloneEnv linkedEnv;
    linkedEnv.mapOldValToNew.add(integer, argument);
    auto* linked = cloneInst(&linkedEnv, &builder, unlinked);
    auto* exported = linked->findDecoration<IRExportDecoration>();
    auto exportName = exported->getMangledName();
    std::cout << "export\t";
    std::cout.write(exportName.begin(), std::streamsize(exportName.getLength()));
    std::cout << '\n';
    IRCloneEnv ordered;
    ordered.mapOldValToNew.add(integer, nullptr);
    ordered.mapOldValToNew.add(floating, integer);
    ordered.mapOldValToNew.add(argument, argument);
    ordered.mapOldValToNew.remove(integer);
    auto iter = ordered.mapOldValToNew.begin();
    std::cout << "binding-order\t" << (iter->first == argument) << '\t'
              << ((++iter)->first == floating) << '\n';
    return 0;
}

static int exerciseGenericMigration()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    auto* root = module->getModuleInst();
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* one = builder.getIntValue(integer, 1);
    auto* src = builder.emitGeneric();
    builder.setInsertInto(src);
    auto* first = builder.emitBlock();
    auto* a = builder.emitParam(integer);
    auto* sum = builder.emitAdd(integer, a, one);
    auto* diff = builder.emitSub(integer, sum, one);
    builder.emitReturn(diff);

    builder.setInsertInto(root);
    auto* dst = builder.emitGeneric();
    builder.setInsertInto(dst);
    auto* second = builder.emitBlock();
    auto* b = builder.emitParam(integer);
    auto* earlier = builder.emitAdd(integer, b, one);
    auto* duplicate = builder.emitAdd(integer, b, one);
    auto* stop = builder.emitSub(integer, earlier, one);
    builder.emitReturn(stop);
    builder.setInsertBefore(stop);

    GenericChildrenMigrationContext migration;
    migration.init(src, dst, stop);
    auto* env = migration.getCloneEnv();
    std::cout << "seed\t" << (lookUp(env, src) == dst) << '\t' << (lookUp(env, first) == second)
              << '\t' << (migration.cloneInst(&builder, a) == b) << '\t'
              << (migration.cloneInst(&builder, one) == one) << '\n';
    auto* copiedSum = migration.cloneInst(&builder, sum);
    auto* copiedDiff = migration.cloneInst(&builder, diff);
    std::cout << "migrate\t" << (copiedSum == earlier) << '\t' << (lookUp(env, sum) == earlier)
              << '\t' << (copiedDiff != stop && copiedDiff->getNextInst() == stop) << '\t'
              << (copiedDiff->getOperand(0) == earlier) << '\t'
              << (migration.cloneInst(&builder, diff) == copiedDiff) << '\n';

    auto* indirect = builder.emitSub(integer, duplicate, one);
    auto* initial = migration.deduplicate(indirect);
    auto* repeated = migration.deduplicate(indirect);
    std::cout << "recursive\t" << (initial == indirect) << '\t'
              << (indirect->getOperand(0) == earlier) << '\t' << (repeated == copiedDiff) << '\t'
              << (migration.deduplicate(nullptr) == nullptr) << '\n';

    builder.setInsertInto(root);
    auto* source =
        builder.emitDebugSource(toSlice("migration.slang"), toSlice("// fixture"), false);
    auto* original = builder.createFunc();
    auto* target = builder.createFunc();
    auto* name = builder.getStringValue(toSlice("original"));
    builder.addNameHintDecoration(original, name);
    builder.addNameHintDecoration(original, toSlice("later"));
    builder.addImportDecoration(original, toSlice("_SLoriginal"));
    builder.addDebugLocationDecoration(original, source, 7, 3);
    builder.addDecoration(original, kIROp_KeepAliveDecoration);
    copyNameHintAndDebugDecorations(target, original);
    auto* debug = target->getFirstDecoration();
    auto* linkage = debug->getNextDecoration();
    auto* hint = linkage->getNextDecoration();
    std::cout << "decorations\t"
              << (debug->getOp() == kIROp_DebugLocationDecoration && debug->getOperand(0) == source)
              << '\t' << (linkage->getOp() == kIROp_ImportDecoration) << '\t'
              << (hint->getOp() == kIROp_NameHintDecoration && hint->getOperand(0) == name) << '\t'
              << (!hint->getNextDecoration() &&
                  debug != original->findDecoration<IRDebugLocationDecoration>())
              << '\n';
    builder.setInsertInto(original);
    auto* body = builder.emitBlock();
    builder.emitReturn();
    auto* head = original->getFirstDecoration();
    moveInstChildren(target, original);
    std::cout << "move\t" << (!original->getFirstDecorationOrChild()) << '\t'
              << (target->getFirstDecoration() == head) << '\t'
              << (target->getFirstBlock() == body && body->getParent() == target) << '\n';
    return 0;
}

static int exerciseDeadCode()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    auto* root = module->getModuleInst();
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* one = builder.getIntValue(integer, 1);
    auto* f = builder.createFunc();
    builder.addDecoration(f, kIROp_KeepAliveDecoration);
    auto* dead = builder.createFunc();
    auto* weak = builder.getWeakUse(dead);
    builder.addDecoration(weak, kIROp_KeepAliveDecoration);
    builder.addAnnotation(dead, AnnotationKind::ForwardDerivative, f);
    auto* exported = builder.createFunc();
    builder.addExportDecoration(exported, toSlice("_SLexported"));
    auto* imported = builder.createFunc();
    builder.addImportDecoration(imported, toSlice("_SLimported"));
    auto* global = builder.createGlobalParam(integer);
    builder.setInsertInto(f);
    auto* entry = builder.emitBlock();
    auto* merge = builder.emitBlock();
    auto* other = builder.emitBlock();
    auto* unreachableExit = builder.emitBlock();
    builder.setInsertInto(other);
    auto* carried = builder.emitAdd(integer, one, one);
    auto* unusedAddress = builder.emitVar(integer);
    builder.emitBranch(unreachableExit);
    builder.setInsertInto(unreachableExit);
    builder.emitReturn(carried);
    builder.setInsertInto(entry);
    auto* a = builder.emitParam(integer);
    auto* unused = builder.emitAdd(integer, a, one);
    auto* checkpoint = builder.emitReportCheckpointStore(integer, f, unusedAddress);
    IRInst* args[] = {unused, a};
    auto* branch = as<IRUnconditionalBranch>(builder.emitBranch(merge, 2, args));
    builder.setInsertInto(merge);
    auto* ignored = builder.emitParam(integer);
    auto* kept = builder.emitParam(integer);
    builder.emitReturn(kept);
    unused->scratchData = 2;
    other->scratchData = 1;
    IRDeadCodeEliminationOptions opts;
    opts.keepExportsAlive = true;
    opts.keepGlobalParamsAlive = false;
    auto changed = eliminateDeadCode(module.Ptr(), opts);
    std::cout << "phi\t" << changed << '\t' << (!unused->getParent() && !ignored->getParent())
              << '\t' << (branch->getArgCount() == 1 && branch->getArg(0) == a) << '\t'
              << (entry->getFirstParam() == a && merge->getFirstParam() == kept) << '\t'
              << (!other->getParent() && !unreachableExit->getParent() && !carried->getParent() &&
                  f->scratchData == 2)
              << '\n';
    std::cout << "detached\t" << (checkpoint->getOperand(2) == unusedAddress) << '\t'
              << (!unusedAddress->getParent() && !unusedAddress->getFullType()) << '\n';
    bool annotation = false;
    for (auto inst : module->getGlobalInsts())
        annotation |= inst->getOp() == kIROp_Annotation;
    std::cout << "roots\t" << (exported->getParent() == root && !imported->getParent()) << '\t'
              << (!global->getParent()) << '\t' << (!dead->getParent() && !annotation) << '\t'
              << (weak->getOperand(0) == getUnitPoisonVal(&builder)) << '\t'
              << (!eliminateDeadCode(module.Ptr(), opts)) << '\n';

    builder.setInsertInto(root);
    auto* type = builder.createStructType();
    builder.addDecoration(type, kIROp_OptimizableTypeDecoration);
    auto* key0 = builder.createStructKey();
    auto* key1 = builder.createStructKey();
    auto* key2 = builder.createStructKey();
    auto* key3 = builder.createStructKey();
    auto* field0 = builder.createStructField(type, key0, integer);
    auto* field1 = builder.createStructField(type, key1, integer);
    auto* field2 = builder.createStructField(type, key2, integer);
    auto* field3 = builder.createStructField(type, key3, integer);
    auto* body = builder.createFunc();
    builder.setInsertInto(body);
    builder.emitBlock();
    auto* left = builder.emitParam(integer);
    auto* right = builder.emitParam(integer);
    auto* variable = builder.emitVar(type);
    auto* store = builder.emitStore(builder.emitFieldAddress(variable, key0), left);
    auto* load = builder.emitLoad(builder.emitFieldAddress(variable, key3));
    IRInst* values[] = {left, right, left, load};
    auto* initial = builder.emitMakeStruct(type, 4, values);
    auto* extract = builder.emitFieldExtract(initial, key1);
    builder.emitReturn(extract);
    auto trimmed = trimOptimizableTypes(module.Ptr());
    auto* reduced = extract->getOperand(0);
    std::cout << "trim\t" << (trimmed && !trimOptimizableTypes(module.Ptr())) << '\t'
              << (!field0->getParent() && !field2->getParent() && !store->getParent()) << '\t'
              << (type->getFirstChild() == field1 && field1->getNextInst() == field3) << '\t'
              << (reduced != initial && reduced->getOperandCount() == 2) << '\t'
              << (reduced->getOperand(0) == right && reduced->getOperand(1) == load) << '\n';

    builder.setInsertInto(root);
    auto* gen = builder.emitGeneric();
    builder.setInsertInto(gen);
    auto* block = builder.emitBlock();
    auto* param = builder.emitParam(integer);
    auto* literal = builder.getIntValue(integer, 42);
    auto* before = builder.emitMul(integer, param, literal);
    auto* value = builder.emitAdd(integer, param, literal);
    auto* after = builder.emitSub(integer, value, literal);
    builder.emitReturn(after);
    IRInst* specialized = nullptr;
    auto* hoisted = as<IRGeneric>(hoistValueFromGeneric(builder, value, specialized, true));
    auto* ret = findGenericReturnVal(hoisted);
    auto* newParam = hoisted->getFirstBlock()->getFirstParam();
    std::cout << "hoist\t"
              << (hoisted->getNextInst() == gen && hoisted->getFullType() == builder.getTypeKind())
              << '\t'
              << (ret->getOp() == kIROp_Add && ret->getOperand(0) == newParam && newParam != param)
              << '\t' << (newParam->getNextInst() == ret && before->getParent() == block) << '\t'
              << (specialized->getOperand(0) == hoisted && specialized->getOperand(1) == param)
              << '\t' << (after->getOperand(0) == specialized && !value->getParent()) << '\n';
    builder.setInsertInto(root);
    auto* functionGeneric = builder.emitGeneric();
    builder.setInsertInto(functionGeneric);
    auto* genericEntry = builder.emitBlock();
    auto* typeParam = (IRType*)builder.emitParam(builder.getTypeKind());
    IRType* functionArgs[] = {typeParam};
    auto* signature = builder.getFuncType(1, functionArgs, typeParam);
    auto* nested = builder.createFunc();
    nested->setFullType(signature);
    builder.setInsertInto(nested);
    builder.emitBlock();
    auto* argument = builder.emitParam(typeParam);
    builder.emitReturn(argument);
    builder.setInsertInto(genericEntry);
    builder.emitReturn(nested);
    IRInst* untouched = nullptr;
    auto* lifted = as<IRGeneric>(hoistValueFromGeneric(builder, nested, untouched));
    auto* signatureGeneric = as<IRGeneric>(lifted->getFullType());
    auto* liftedFunction = findGenericReturnVal(lifted);
    auto* signatureResult = findGenericReturnVal(signatureGeneric);
    std::cout << "signature\t"
              << (untouched == nullptr && findGenericReturnVal(functionGeneric) == nested) << '\t'
              << (signatureResult->getOp() == kIROp_FuncType &&
                  liftedFunction->getFullType() != signatureResult)
              << '\t'
              << (findOuterGeneric(liftedFunction->getFullType()) == lifted &&
                  findOuterGeneric(signatureResult) == signatureGeneric)
              << '\n';
    builder.setInsertInto(root);
    auto* copiedEntry = as<IRFunc>(liftedFunction)->getFirstBlock();
    auto* copiedArg = copiedEntry->getFirstParam();
    std::cout << "identity\t"
              << (copiedArg != argument &&
                  (IRInst*)copiedArg->getFullType() == lifted->getFirstBlock()->getFirstParam())
              << '\t' << (copiedEntry->getTerminator()->getOperand(0) == copiedArg) << '\n';
    auto* untypedGeneric = builder.emitGeneric();
    builder.setInsertInto(untypedGeneric);
    builder.emitBlock();
    auto* untyped = builder.createFunc();
    builder.emitReturn(untyped);
    auto* newGeneric = hoistValueFromGeneric(builder, untyped, untouched);
    std::cout << "untyped\t" << (newGeneric != untyped && !newGeneric->getFullType()) << '\n';
    return 0;
}

static int exerciseThreadGroups()
{
    Session session;
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file =
        sources.createSourceFileWithString(PathInfo::makeFromString("groups.slang"), "a\nb\nc\n");
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto location = [&](unsigned index)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + 2 * index); };
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    auto* integer = builder.getIntType();
    auto* one = builder.getIntValue(integer, 1);
    auto* two = builder.getIntValue(integer, 2);
    auto* specType = ensureSpecConstRate(&builder, integer);
    auto* param = builder.createGlobalParam(specType);
    auto* missing = builder.createGlobalParam(specType);
    builder.addDefaultValueDecoration(param, one);
    auto* even = builder.createGlobalParam(specType);
    builder.addDefaultValueDecoration(even, two);
    auto* plain = builder.createFunc();
    auto* literal = builder.createFunc();
    builder.addNumThreadsDecoration(literal, two, one, one);
    auto* specialized = builder.createFunc();
    auto* threads = cast<IRNumThreadsDecoration>(
        builder.addNumThreadsDecoration(specialized, even, param, missing));
    auto* valid =
        cast<IRNumThreadsDecoration>(builder.addNumThreadsDecoration(plain, even, even, missing));
    std::cout << "modes\t" << int(inferDerivativeGroupMode(builder.createFunc())) << '\t'
              << int(inferDerivativeGroupMode(literal)) << '\t'
              << int(inferDerivativeGroupMode(specialized));
    builder.addDecoration(literal, kIROp_DerivativeGroupQuadDecoration);
    builder.addDecoration(specialized, kIROp_DerivativeGroupLinearDecoration);
    std::cout << '\t' << int(inferDerivativeGroupMode(literal)) << '\t'
              << int(inferDerivativeGroupMode(specialized)) << '\n';
    auto* constType = builder.getRateQualifiedType(builder.getConstExprRate(), integer);
    auto* runtime = builder.createGlobalParam(integer);
    IRInst* mixed[] = {param, runtime};
    IRInst* fixed[] = {param, two};
    auto* sum = builder.emitAdd(integer, param, two);
    std::cout
        << "rates\t" << (maybeAddRateType(&builder, specType, constType) == constType) << '\t'
        << (maybeAddRateType(&builder, specType, integer) == specType) << '\t'
        << (ensureSpecConstRate(&builder, constType) == specType) << '\t'
        << shouldHaveSpecConstRate(kIROp_Add, integer, 2, mixed) << '\t'
        << shouldHaveSpecConstRate(kIROp_Add, integer, 2, fixed) << '\t'
        << canOperationBeSpecConst(kIROp_Eql, builder.getBoolType(), nullptr, sum->getOperands())
        << '\t' << isSpecConstRateType(sum->getFullType()) << '\n';
    IRTypeLayout::Builder typeBuilder(&builder);
    IRVarLayout::Builder layout(&builder, typeBuilder.build());
    layout.findOrAddResourceInfo(LayoutResourceKind::SpecializationConstant)->offset =
        LayoutOffset(17);
    builder.addLayoutDecoration(param, layout.build());
    std::cout << "ids\t" << getSpecializationConstantId(param) << '\t'
              << getSpecializationConstantId(missing) << '\n';
    auto* vector = builder.getVectorType(integer, two);
    IRInst* shape[] = {integer, one, two, one};
    auto* matrix = builder.getType(kIROp_MatrixType, 4, shape);
    auto* structure = builder.createStructType();
    auto* key = builder.createStructKey();
    builder.createStructField(structure, key, matrix);
    std::cout << "shape\t" << getIRVectorElementSize(vector) << '\t'
              << getIRVectorElementSize(matrix) << '\t' << (getIRVectorBaseType(vector) == integer)
              << '\t' << (getElementType(builder, matrix) == vector) << '\t'
              << (getFieldType(structure, key) == matrix) << '\t'
              << (getFieldType(structure, builder.createStructKey()) == nullptr) << '\t'
              << (getUnsignedTypeFromSignedType(&builder, vector) ==
                  builder.getVectorType(builder.getUIntType(), two))
              << '\n';
    DiagnosticSink sink(&sources, nullptr);
    verifyComputeDerivativeGroupModifiers(&sink, location(0), true, true, nullptr);
    verifyComputeDerivativeGroupModifiers(&sink, location(0), true, false, valid);
    verifyComputeDerivativeGroupModifiers(&sink, location(0), false, true, valid);
    verifyComputeDerivativeGroupModifiers(&sink, location(1), true, true, threads);
    verifyComputeDerivativeGroupModifiers(&sink, location(2), false, true, threads);
    std::cout << "errors\t" << sink.getErrorCount() << '\n';
    auto diagnostics = sink.outputBuffer.getUnownedSlice();
    std::cout.write(diagnostics.begin(), std::streamsize(diagnostics.getLength()));
    return 0;
}

static int exerciseDefUse()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto* linkage = session->getBuiltinLinkage();
    RefPtr<Module> program = new Module(linkage);
    for (auto target : {CodeGenTarget::SPIRV, CodeGenTarget::CPPSource})
    {
        TargetRequest request(linkage, target);
        TargetProgram targetProgram(program, &request);
        auto module = IRModule::create(session);
        IRBuilder builder(module);
        builder.setInsertInto(module->getModuleInst());
        auto* integer = builder.getIntType();
        auto* one = builder.getIntValue(integer, 1);
        auto* condition = builder.getBoolValue(true);
        auto* function = builder.createFunc();
        builder.setInsertInto(function);
        auto* entry = builder.emitBlock();
        IRBlock* yes = nullptr;
        IRBlock* no = nullptr;
        IRBlock* after = nullptr;
        builder.emitIfElseWithBlocks(condition, yes, no, after);
        builder.setInsertInto(yes);
        auto* local = builder.emitVar(integer);
        auto* value = builder.emitAdd(integer, one, one);
        auto* address = builder.emitGetOffsetPtr(local, one);
        auto* next = builder.emitGetOffsetPtr(address, one);
        builder.emitStore(next, value);
        builder.emitBranch(after);
        builder.setInsertInto(no);
        builder.emitBranch(after);
        builder.setInsertInto(after);
        builder.emitStore(next, value);
        builder.emitStore(next, one);
        builder.emitReturn(builder.emitLoad(local));
        legalizeDefUse(function, &targetProgram);
        auto dump = [&](IRFunc* func)
        {
            std::unordered_map<IRInst*, int> indices;
            int index = 1;
            for (auto* block : func->getBlocks())
                for (auto* inst : block->getChildren())
                    indices[inst] = index++;
            for (auto* block : func->getBlocks())
            {
                std::cout << "block";
                for (auto* inst : block->getChildren())
                {
                    std::cout << '\t' << int(inst->getOp());
                    for (UInt i = 0; i < inst->getOperandCount(); ++i)
                        std::cout << ',' << indices[inst->getOperand(i)];
                }
                std::cout << '\n';
            }
        };
        std::cout << "local\t" << (local->getParent() == entry) << '\n';
        dump(function);

        builder.setInsertInto(module->getModuleInst());
        auto* loop = builder.createFunc();
        builder.setInsertInto(loop);
        auto* header = builder.emitBlock();
        auto* test = builder.emitBlock();
        auto* body = builder.emitBlock();
        auto* exit = builder.emitBlock();
        builder.setInsertInto(header);
        builder.emitLoop(test, exit, test);
        builder.setInsertInto(test);
        auto* inside = builder.emitVar(integer);
        auto* escaped = builder.emitVar(integer);
        builder.emitLoopTest(condition, body, exit);
        builder.setInsertInto(body);
        builder.emitStore(inside, one);
        builder.emitStore(escaped, one);
        builder.emitBranch(test);
        builder.setInsertInto(exit);
        builder.emitReturn(builder.emitLoad(escaped));
        legalizeDefUse(loop, &targetProgram);
        std::cout << "loop\t" << (inside->getParent() == test) << '\t'
                  << (escaped->getParent() == header) << '\n';
        dump(loop);
    }
    return 0;
}

static int exerciseDecoratedTypes()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    auto* root = module->getModuleInst();
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* zero = builder.getIntValue(integer, 0);
    auto* one = builder.getIntValue(integer, 1);
    auto* two = builder.getIntValue(integer, 2);
    for (uint32_t i = 0; i <= uint32_t(KnownBuiltinDeclName::COUNT) + 1; ++i)
    {
        auto* generic = builder.emitGeneric();
        builder.setInsertInto(generic);
        builder.emitBlock();
        auto* func = builder.createFunc();
        if (i != uint32_t(KnownBuiltinDeclName::COUNT))
            builder.addKnownBuiltinDecoration(func, KnownBuiltinDeclName(i));
        builder.emitReturn(func);
        builder.setInsertInto(root);
        auto name = getBuiltinFuncName(generic);
        std::cout << "builtin\t" << uint32_t(getBuiltinFuncEnum(generic)) << '\t';
        if (name.getLength())
            std::cout.write(name.begin(), std::streamsize(name.getLength()));
        std::cout << '\n';
    }
    auto* shape = builder.getType(kIROp_TextureShape2DType);
    for (auto* shadow : {zero, one})
    {
        IRInst* args[] = {integer, shape, one, one, two, one, shadow, one, two};
        auto* combined = builder.getType(kIROp_TextureType, 9, args);
        args[7] = zero;
        auto* texture = builder.getType(kIROp_TextureType, 9, args);
        auto* sampler = getSamplerTypeFromCombinedTextureSampler(combined);
        std::cout << "split\t" << (getTextureTypeFromCombinedTextureSampler(combined) == texture)
                  << '\t' << int(sampler->getOp()) << '\n';
    }
    auto* func = builder.createFunc();
    std::cout << "linkage\t" << getMangledName(func).getLength() << '\t';
    builder.addExportDecoration(func, toSlice("_SLpack"));
    auto name = getMangledName(func);
    std::cout.write(name.begin(), std::streamsize(name.getLength()));
    std::cout << '\n';
    builder.setInsertInto(func);
    builder.emitBlock();
    IRInst* values[]{one, two};
    IRInst* reversed[]{two, one};
    auto* tuple = builder.emitMakeTuple(2, values);
    auto* pack = builder.emitMakeValuePack(2, values);
    auto* ret = builder.emitReturn();
    for (auto* old : {tuple, pack})
    {
        old->sourceLoc = SourceLoc::fromRaw(71);
        auto* result = emitPackLike(module, old, makeArrayView(reversed, 2));
        std::cout << "pack\t" << int(result->getOp()) << '\t'
                  << (result->getFullType() == old->getFullType()) << '\t'
                  << (result->getNextInst() == old) << '\t' << result->sourceLoc.getRaw() << '\t'
                  << (result->getOperand(0) == two && result->getOperand(1) == one) << '\n';
    }
    std::cout << "absent\t" << (emitPackLike(module, ret, makeArrayView(values, 2)) == nullptr)
              << '\n';
    return 0;
}

static int exerciseLegalLayout()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    auto* integer = builder.getIntType();
    auto* two = builder.getIntValue(integer, 2);
    auto* sampler = builder.getType(kIROp_SamplerStateType);
    IRInst* arrayArgs[]{sampler, two};
    auto* array = builder.getType(kIROp_ArrayType, 2, arrayArgs);
    auto* runtime = builder.getType(kIROp_UnsizedArrayType, integer);
    IRInst* tupleArgs[]{runtime, array};
    auto* tuple = builder.getType(kIROp_TupleType, 2, tupleArgs);
    auto* recursive = builder.createStructType();
    builder.createStructField(recursive, builder.createStructKey(), recursive);
    builder.createStructField(recursive, builder.createStructKey(), tuple);
    auto* pointers = builder.getPtrType(tuple);
    auto* storage = builder.getPtrType(integer, AddressSpace::StorageBuffer);
    auto* user = builder.getPtrType(integer, AddressSpace::UserPointer);
    auto* resources = builder.getPtrType(builder.getPtrType(array));
    auto* nullable = builder.createStructType();
    builder.createStructField(nullable, builder.createStructKey(), nullptr);
    builder.createStructField(nullable, builder.createStructKey(), tuple);
    IRInst* nullArgs[]{nullptr, two};
    auto* nullPointer = builder.getType(kIROp_PtrType, 1, nullArgs);
    auto* nullArray = builder.getType(kIROp_ArrayType, 2, nullArgs);
    IRType* cases[]{
        integer,
        array,
        runtime,
        tuple,
        recursive,
        pointers,
        storage,
        user,
        resources,
        nullable,
        nullPointer,
        nullArray};
    for (auto* type : cases)
    {
        IRType* leaf = integer;
        auto opaque = isOpaqueType(type, &leaf);
        std::cout << "type\t" << opaque << '\t' << int(leaf->getOp()) << '\t' << isUnsizedType(type)
                  << '\t' << isPointerToResourceType(type) << '\n';
    }
    auto* located = builder.createGlobalParam(integer);
    located->sourceLoc = SourceLoc::fromRaw(31);
    auto* use = builder.emitAdd(integer, located, two);
    use->sourceLoc = SourceLoc::fromRaw(47);
    builder.emitAdd(integer, located, two);
    std::cout << "location\t" << findBestSourceLocFromUses(located).getRaw() << '\t'
              << findBestSourceLocFromUses(use).getRaw() << '\n';
    using Kind = LayoutResourceKind;
    IRTypeLayout::Builder scalarBuilder(&builder);
    scalarBuilder.addResourceUsage(Kind::ShaderResource, LayoutSize(1));
    auto* scalar = scalarBuilder.build();
    auto var = [&](IRTypeLayout* type, UInt index, UInt space, UInt reg, UInt sub)
    {
        IRVarLayout::Builder layout(&builder, type);
        auto* info = layout.findOrAddResourceInfo(Kind::ShaderResource);
        info->offset = LayoutOffset(index);
        info->space = space;
        layout.findOrAddResourceInfo(Kind::RegisterSpace)->offset = LayoutOffset(reg);
        layout.findOrAddResourceInfo(Kind::SubElementRegisterSpace)->offset = LayoutOffset(sub);
        return layout.build();
    };
    auto* outer = var(scalar, 10, 2, 200, 13);
    auto* container = var(scalar, 0, 0, 3, 0);
    auto* key = builder.createStructKey();
    IRStructTypeLayout::Builder fields(&builder);
    fields.addField(key, outer);
    auto* structure = fields.build();
    IRParameterGroupTypeLayout::Builder groupBuilder(&builder);
    groupBuilder.setContainerVarLayout(container);
    groupBuilder.setElementVarLayout(outer);
    groupBuilder.setOffsetElementTypeLayout(structure);
    auto* group = groupBuilder.build();
    auto* wrapped = IRArrayTypeLayout::Builder(&builder, group).build();
    auto* inner = var(group, 1, 4, 100, 5);
    LegalVarChain chain;
    LegalVarChainLink parent(chain, outer);
    LegalVarChainLink gap(parent, nullptr);
    LegalVarChainLink child(gap, inner);
    std::cout << "fields\t" << (getDerefTypeLayout(group) == structure) << '\t'
              << (getDerefTypeLayout(wrapped) == wrapped) << '\t'
              << (getFieldLayout(wrapped, key) == outer) << '\t'
              << (getFieldLayout(wrapped, builder.createStructKey()) == nullptr) << '\t'
              << (createVarLayout(&builder, child, nullptr) == nullptr) << '\n';
    scalarBuilder.addResourceUsage(Kind::RegisterSpace, LayoutSize(1));
    for (auto* ty : {scalar, scalarBuilder.build()})
    {
        auto* layout = createVarLayout(&builder, child, ty);
        auto* srv = layout->findOffsetAttr(Kind::ShaderResource);
        std::cout << "chain\t" << srv->getOffset() << '\t' << srv->getSpace() << '\t'
                  << layout->findOffsetAttr(Kind::RegisterSpace)->getOffset() << '\t'
                  << (createSimpleVarLayout(&builder, child.primaryChain, ty) == layout) << '\n';
    }
    return 0;
}

struct ProbeResourcePolicy : IRTypeLegalizationContext
{
    using IRTypeLegalizationContext::IRTypeLegalizationContext;
    bool isSpecialType(IRType* type) override
    {
        return as<IRPseudoPtrType>(type) || isResourceType(type);
    }
    bool isSimpleType(IRType*) override { return false; }
    LegalType createLegalUniformBufferType(IROp op, LegalType type, IRInst* layout) override
    {
        return createLegalUniformBufferTypeForResources(this, op, type, layout);
    }
};

static int exerciseLegalTypes()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto* linkage = session->getBuiltinLinkage();
    RefPtr<Module> program = new Module(linkage);
    TargetRequest request(linkage, CodeGenTarget::SPIRV);
    TargetProgram target(program, &request);
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("resources.slang"),
        "a\nb\nc\n");
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](unsigned index)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + index * 2); };
    DiagnosticSink sink(&sources, nullptr);
    auto module = IRModule::create(session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    ProbeResourcePolicy context(&target, module, &sink);
    auto* integer = builder.getIntType();
    auto* sampler = builder.getType(kIROp_SamplerStateType);
    auto* empty = builder.createStructType();
    auto* data = builder.createStructKey();
    auto* resource = builder.createStructKey();
    auto* absent = builder.createStructKey();
    resource->sourceLoc = loc(2);
    auto* original = builder.createStructType();
    original->sourceLoc = loc(0);
    builder.addNameHintDecoration(original, toSlice("Payload"));
    auto* originalField = builder.createStructField(original, data, integer);
    builder.addDecoration(originalField, kIROp_KeepAliveDecoration);
    builder.createStructField(original, resource, sampler);
    builder.createStructField(original, absent, empty);
    auto* group = builder.getType(kIROp_ConstantBufferType, original);
    builder.createGlobalParam(group)->sourceLoc = loc(1);
    auto result = legalizeType(&context, group);
    auto pair = result.getPair();
    auto* buffer = pair->ordinaryType.getSimple();
    auto* ordinary = cast<IRStructType>(buffer->getOperand(0));
    auto special = pair->specialType.getImplicitDeref()->valueType.getTuple();
    auto* field = findStructField(ordinary, data);
    std::cout << "ordinary\t" << (buffer->getOp() == kIROp_ConstantBufferType) << '\t'
              << (ordinary == original->getNextInst()) << '\t' << (ordinary->sourceLoc == loc(0))
              << '\t' << bool(ordinary->findDecoration<IRNameHintDecoration>()) << '\t'
              << bool(original->findDecoration<IRNameHintDecoration>()) << '\t'
              << (field->getFieldType() == integer) << '\t'
              << bool(field->findDecoration<IRKeepAliveDecoration>()) << '\t'
              << !originalField->findDecoration<IRKeepAliveDecoration>() << '\t'
              << (findStructField(ordinary, resource)->getFieldType() == builder.getVoidType())
              << '\t'
              << (findStructField(ordinary, absent)->getFieldType() == builder.getVoidType())
              << '\n';
    std::cout << "special\t" << special->elements.getCount() << '\t'
              << (special->elements[0].key == resource) << '\t'
              << (special->elements[0].type.getSimple() == sampler);
    for (auto* key : {data, resource, absent})
        std::cout << '\t' << pair->pairInfo->findElement(key)->flags;
    auto again = legalizeType(&context, group);
    std::cout << '\t' << (again.getPair().Ptr() == pair.Ptr()) << '\n';
    auto structure = legalizeType(&context, original);
    auto wrapped = createLegalUniformBufferTypeForExistentials(
                       &context,
                       kIROp_ConstantBufferType,
                       structure,
                       nullptr)
                       .getWrappedBuffer();
    auto* hoisted = cast<IRStructType>(wrapped->simpleType->getOperand(0));
    auto mapping = wrapped->elementInfo.getPair();
    auto first = mapping->ordinary.getSimple();
    auto moved = mapping->special.getTuple()->elements[0];
    auto second = moved.field.getSimple();
    std::cout << "wrapped\t" << (first->type == ordinary) << '\t' << (moved.key == resource) << '\t'
              << (second->type == sampler) << '\t'
              << (first->key != data && second->key != resource) << '\t'
              << (findStructField(hoisted, second->key)->getFieldType() == sampler) << '\n';
    auto nullable = createLegalUniformBufferTypeForExistentials(
                        &context,
                        kIROp_ConstantBufferType,
                        LegalType::simple(nullptr),
                        nullptr)
                        .getWrappedBuffer();
    auto* wrapper = cast<IRStructType>(nullable->simpleType->getOperand(0));
    auto nullField = nullable->elementInfo.getSimple();
    std::cout << "null-field\t" << (nullField->type == nullptr) << '\t'
              << (findStructField(wrapper, nullField->key)->getFieldType() == nullptr) << '\n';
    auto* address = builder.getPtrType(empty, AddressSpace::UserPointer);
    auto pointer = legalizeType(&context, address);
    auto* ptr = cast<IRPtrType>(pointer.getSimple());
    auto* simple = builder.getPtrType(empty);
    auto* structured = builder.getType(kIROp_HLSLStructuredBufferType, empty);
    auto replacement = legalizeType(&context, structured).getSimple();
    std::cout << "empty\t" << (ptr->getAddressSpace() == AddressSpace::UserPointer) << '\t'
              << (ptr->getValueType() == builder.getVoidType()) << '\t'
              << (legalizeType(&context, simple).flavor == LegalFlavor::none) << '\t'
              << (replacement->getOperand(0) == integer) << '\n';
    auto* node = builder.createStructType();
    auto* link = builder.getPtrType(node);
    builder.createStructField(node, builder.createStructKey(), link);
    auto* nullBuffer = builder.getType(kIROp_HLSLStructuredBufferType, (IRInst*)nullptr);
    auto* pseudo = builder.getType(kIROp_PseudoPtrType, (IRInst*)nullptr);
    auto* pointerToPseudo = builder.getPtrType(pseudo);
    auto* physicalToPseudo = builder.getPtrType(pseudo, AddressSpace::UserPointer);
    auto* expected = builder.getType(kIROp_PtrType, (IRInst*)nullptr);
    std::cout << "recursive\t" << (legalizeType(&context, node).getSimple() == node) << '\t'
              << (legalizeType(&context, link).getSimple() == link) << '\t'
              << (legalizeType(&context, nullBuffer).getSimple() == nullBuffer) << '\t'
              << (legalizeType(&context, pointerToPseudo).getSimple() == expected) << '\t'
              << (legalizeType(&context, physicalToPseudo).getSimple()->getOperand(0) == nullptr)
              << '\n';
    auto* aggregate = builder.createStructType();
    auto* key = builder.createStructKey();
    builder.createStructField(aggregate, key, pseudo);
    auto* count = builder.getIntValue(integer, 5);
    auto* array = builder.getArrayTypeBase(kIROp_ArrayType, aggregate, count);
    auto tuple = legalizeType(&context, array).getTuple();
    auto* nested = tuple->elements[0].type.getSimple();
    std::cout << "nested-null\t" << (tuple->elements[0].key == key) << '\t'
              << (nested->getOperand(0) == nullptr) << '\t' << (nested->getOperand(1) == count)
              << '\n';
    auto diagnostics = sink.outputBuffer.getUnownedSlice();
    std::cout.write(diagnostics.begin(), std::streamsize(diagnostics.getLength()));
    return 0;
}

static int exerciseSets()
{
    Session session;
    for (unsigned count : {0, 1, 2, 3, 16, 17, 18, 33, 65})
    {
        for (bool seeded : {false, true})
        {
            if (seeded && count < 2)
                continue;
            auto module = IRModule::create(&session);
            IRBuilder builder(module);
            builder.setInsertInto(module->getModuleInst());
            std::vector<IRInst*> values;
            HashSet<IRInst*> elements;
            std::unordered_map<IRInst*, unsigned> indices;
            for (unsigned i = 0; i < count; ++i)
            {
                auto* element = builder.createStructType();
                indices.emplace(element, i);
                values.push_back(element);
                elements.add(element);
            }
            if (seeded && count < 16)
                builder.getUniqueID(values.back());
            else if (seeded)
                for (auto index : {count - 1, 0u, count / 2, 4u})
                    builder.getUniqueID(values[index]);
            auto* set = builder.getSet(kIROp_TypeSet, elements);
            std::vector<IRInst*> ordered;
            std::cout << count << '\t' << seeded << '\t' << set->isSingleton();
            for (UInt i = 0; i < set->getCount(); ++i)
            {
                auto* value = set->getElement(i);
                ordered.push_back(value);
                std::cout << '\t' << indices.at(value);
            }
            auto* again =
                builder.getSetFromSortedElements(kIROp_TypeSet, ordered.size(), ordered.data());
            HashSet<IRInst*> reversed;
            for (auto it = values.rbegin(); it != values.rend(); ++it)
                reversed.add(*it);
            auto* reordered = builder.getSet(kIROp_TypeSet, reversed);
            std::cout << '\t' << (set == reordered) << '\t' << (set == again) << '\t'
                      << builder.getUniqueID(builder.createStructType()) << '\n';
        }
    }
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    builder.setInsertInto(module->getModuleInst());
    auto* integer = builder.getIntType();
    auto* unbounded = builder.getUnboundedTypeElement(integer);
    auto* missing = builder.getUninitializedTypeElement(integer);
    for (auto* element : {static_cast<IRInst*>(unbounded), static_cast<IRInst*>(missing)})
    {
        auto* set = builder.getSingletonSet(kIROp_TypeSet, element);
        std::cout << "element\t" << set->isSingleton() << '\t'
                  << (set->tryGetUnboundedElement() == element) << '\t'
                  << (set->tryGetUninitializedElement() == element) << '\n';
    }
    auto* second = builder.getUnboundedTypeElement(builder.getFloatType());
    auto* secondMissing = builder.getUninitializedTypeElement(builder.getFloatType());
    IRInst* ordered[] = {integer, second, unbounded, secondMissing, missing};
    for (auto* value : ordered)
        builder.getUniqueID(value);
    auto* mixed = builder.getSetFromSortedElements(kIROp_TypeSet, 5, ordered);
    auto* tag = builder.getSetTagType(mixed);
    std::cout << "mixed\t" << mixed->isUnbounded() << '\t' << mixed->containsUninitializedElement()
              << '\t' << (mixed->tryGetUnboundedElement() == second) << '\t'
              << (mixed->tryGetUninitializedElement() == secondMissing) << '\t'
              << (tag->getSet() == mixed) << '\t' << tag->isSingleton() << '\n';
    auto* witness = builder.getUninitializedWitnessTableElement(integer);
    auto* tables = cast<IRWitnessTableSet>(builder.getSingletonSet(kIROp_WitnessTableSet, witness));
    auto* types = cast<IRTypeSet>(builder.getSingletonSet(kIROp_TypeSet, integer));
    auto* single = builder.getTaggedUnionType(tables, types);
    auto* many = builder.getTaggedUnionType(tables, cast<IRTypeSet>(mixed));
    std::cout << "union\t" << single->isSingleton() << '\t' << many->isSingleton() << '\n';
    return 0;
}

static int exerciseSignatures()
{
    Session session;
    auto module = IRModule::create(&session);
    IRBuilder builder(module);
    auto* root = module->getModuleInst();
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* floating = builder.getFloatType();
    auto* zero = builder.getIntValue(integer, 0);
    auto* one = builder.getIntValue(integer, 1);
    auto* plain = builder.getFuncType(0, nullptr, integer);
    auto* func = builder.createFunc();
    func->setFullType(plain);
    fixUpDebugFuncType(func);
    auto* name = builder.getStringValue(toSlice("signature"));
    auto* source = builder.emitDebugSource(toSlice("func.slang"), toSlice("// fixture"), false);
    auto* parent = builder.emitDebugCompilationUnit(source);
    auto* old = builder.emitDebugFunction(name, one, zero, source, plain, parent);
    builder.addDecoration(old, kIROp_KeepAliveDecoration);
    builder.addDecoration(func, kIROp_DebugFuncDecoration, old);
    auto debug = [&]()
    {
        return cast<IRDebugFunction>(func->findDecoration<IRDebugFuncDecoration>()->getDebugFunc());
    };
    fixUpDebugFuncType(func);
    std::cout << "signature\t" << (debug() == old);
    builder.setInsertInto(func);
    auto* entry = builder.emitBlock();
    builder.setInsertInto(entry);
    builder.emitParam(integer);
    auto* qualified = ensureSpecConstRate(&builder, floating);
    builder.emitParam(qualified);
    fixUpFuncType(func);
    std::cout << '\t' << (func->getResultType() == integer) << '\t' << func->getParamCount() << '\t'
              << (func->getParamType(0) == integer) << '\t' << (func->getParamType(1) == qualified);
    fixUpFuncType(func, floating);
    fixUpDebugFuncType(func);
    auto* current = debug();
    fixUpDebugFuncType(func);
    std::cout << '\t' << (current != old) << '\t' << (debug() == current) << '\t'
              << (current->getDebugType() == func->getDataType()) << '\t'
              << (func->getResultType() == floating) << '\t'
              << (current->getParentScope() == parent) << '\t' << (current->getFile() == source)
              << '\t' << bool(current->findDecoration<IRKeepAliveDecoration>()) << '\t'
              << bool(old->findDecoration<IRKeepAliveDecoration>()) << '\n';
    builder.setInsertInto(root);
    IRInst* elements[] = {integer, floating};
    auto* pack = builder.getType(kIROp_TypePack, 2, elements);
    auto* empty = builder.getType(kIROp_TypePack);
    auto* nested = builder.getType(kIROp_TypePack, pack);
    auto* attr = builder.getAttr(kIROp_NoDiffAttr);
    IRType* params[] = {empty, pack, nested, integer};
    auto* packed = builder.getFuncType(4, params, integer, attr);
    auto* value = builder.createFunc();
    value->setFullType(packed);
    auto* expanded = maybeExpandConcreteFuncTypePacks(&builder, value, packed);
    std::cout << "packs\t" << (expanded == value->getFullType()) << '\t'
              << (expanded->getAttr() == attr) << '\t' << expanded->getParamCount() << '\t'
              << (expanded->getParamType(0) == integer) << '\t'
              << (expanded->getParamType(1) == floating) << '\t'
              << (expanded->getParamType(2) == pack) << '\t'
              << (expanded->getParamType(3) == integer) << '\t'
              << (maybeExpandConcreteFuncTypePacks(&builder, plain) == plain) << '\n';
    IRType* nullableParams[] = {pack};
    auto* nullable = builder.getFuncType(1, nullableParams, nullptr);
    auto* expandedNull = maybeExpandConcreteFuncTypePacks(&builder, nullable);
    fixUpFuncType(func, nullptr);
    fixUpFuncType(func);
    std::cout << "nullable\t" << (func->getResultType() == nullptr) << '\t'
              << expandedNull->getParamCount() << '\t' << (expandedNull->getOperand(0) == nullptr)
              << '\n';
    func->setFullType(nullptr);
    fixUpDebugFuncType(func);
    auto* noType = debug();
    fixUpDebugFuncType(func);
    std::cout << "untyped\t" << (noType->getDebugType() == nullptr) << '\t' << (noType == debug())
              << '\n';
    auto* size = builder.createGlobalParam(ensureSpecConstRate(&builder, integer));
    auto* array = builder.getArrayTypeBase(kIROp_ArrayType, integer, size);
    auto* unsized = builder.getArrayTypeBase(kIROp_UnsizedArrayType, integer, nullptr);
    std::cout << "sizes\t" << getArraySizeVal(array->getElementCount()) << '\t'
              << getArraySizeVal(one) << '\t' << (unsized->getElementCount() == nullptr) << '\n';
    auto* doubleType = builder.getType(kIROp_DoubleType);
    for (uint64_t bits :
         {UINT64_C(0),
          UINT64_C(0x8000000000000000),
          UINT64_C(0x7ff0000000000000),
          UINT64_C(0xfff0000000000000),
          UINT64_C(0x7ff8000000000001)})
    {
        auto* literal =
            cast<IRConstant>(builder.getFloatValue(doubleType, std::bit_cast<double>(bits)));
        std::cout << "kind\t" << int(literal->getFloatKind()) << '\t' << literal->isFinite() << '\t'
                  << literal->isValueEqual(cast<IRConstant>(builder.getFloatValue(doubleType, 0.0)))
                  << '\n';
    }
    auto* other = cast<IRConstant>(builder.getIntValue(builder.getUIntType(), 1));
    std::cout << "values\t" << cast<IRConstant>(one)->isValueEqual(other) << '\t'
              << cast<IRConstant>(one)->equal(other) << '\t'
              << (builder.getNullPtrValue(integer) == builder.getPtrValue(integer, nullptr))
              << '\n';
    return 0;
}

static int exerciseStrip()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    auto* integer = builder.getIntType();
    auto* one = builder.getIntValue(integer, 1);
    auto* source = builder.emitDebugSource(toSlice("strip.slang"), toSlice("// test"), false);
    auto* unit = builder.emitDebugCompilationUnit(source);
    auto* name = builder.getStringValue(toSlice("entry"));
    auto* signature = builder.getFuncType(0, nullptr, integer);
    auto* debug = builder.emitDebugFunction(name, one, one, source, signature, unit);
    auto* func = builder.createFunc();
    func->setFullType(signature);
    builder.addDecoration(func, kIROp_DebugFuncDecoration, debug);
    builder.addDecoration(func, kIROp_HighLevelDeclDecoration, one);
    builder.addNameHintDecoration(func, name);
    root->sourceLoc = SourceLoc::fromRaw(20);
    func->sourceLoc = SourceLoc::fromRaw(30);
    builder.setInsertInto(func);
    auto* block = builder.emitBlock();
    builder.setInsertInto(block);
    builder.emitDebugScope(debug, nullptr);
    builder.emitDebugNoScope();
    auto* result = builder.emitReturn(one);
    builder.addDecoration(result, kIROp_InParamProxyVarDecoration, one);
    result->sourceLoc = SourceLoc::fromRaw(40);
    auto count = [](IRInst* parent, IROp op)
    {
        unsigned n = 0;
        for (auto* child : parent->getDecorationsAndChildren())
            n += child->getOp() == op;
        return n;
    };
    IRStripOptions options;
    stripFrontEndOnlyInstructions(module, options);
    std::cout << "front\t" << count(func, kIROp_HighLevelDeclDecoration) << '\t'
              << count(func, kIROp_NameHintDecoration) << '\t'
              << count(result, kIROp_InParamProxyVarDecoration) << '\t'
              << result->sourceLoc.getRaw() << '\n';
    stripDebugInfo(module);
    std::cout << "debug\t" << count(func, kIROp_DebugFuncDecoration) << '\t'
              << count(block, kIROp_DebugScope) << '\t' << count(block, kIROp_DebugNoScope) << '\t'
              << count(root, kIROp_DebugFunction) << '\t' << count(root, kIROp_DebugCompilationUnit)
              << '\t' << count(root, kIROp_DebugSource) << '\t' << count(block, kIROp_Return)
              << '\t' << func->sourceLoc.getRaw() << '\n';
    options.shouldStripNameHints = true;
    options.stripSourceLocs = true;
    stripFrontEndOnlyInstructions(module, options);
    std::cout << "location\t" << count(func, kIROp_NameHintDecoration) << '\t'
              << root->sourceLoc.getRaw() << '\t' << func->sourceLoc.getRaw() << '\t'
              << result->sourceLoc.getRaw() << '\n';
    builder.setInsertInto(root);
    auto* key = builder.createStructKey();
    auto* ordinary = builder.createStructType();
    auto* com = builder.createStructType();
    builder.addDecoration(com, kIROp_ComInterfaceDecoration);
    auto* imported = builder.createWitnessTable(ordinary, integer);
    auto* retained = builder.createWitnessTable(com, integer);
    builder.addImportDecoration(imported, toSlice("_SLimport"));
    for (auto* table : {imported, retained})
    {
        builder.addDecoration(table, kIROp_KeepAliveDecoration);
        auto* extra = module->_allocateInst(kIROp_KeepAliveDecoration, 0);
        extra->insertAtStart(table);
        std::cout << "pins-before\t" << count(table, kIROp_KeepAliveDecoration) << '\n';
        builder.createWitnessTableEntry(table, key, one);
        auto* nested = builder.createWitnessTable(ordinary, builder.createStructType());
        nested->insertAtEnd(table);
    }
    auto* resultTable = builder.createWitnessTable(ordinary, builder.createStructType());
    auto* nestedResult = builder.createWitnessTable(ordinary, builder.createStructType());
    auto* associated = builder.createWitnessTableEntry(resultTable, key, nestedResult);
    nestedResult->insertAtEnd(resultTable);
    auto* outer = builder.emitGeneric();
    builder.addImportDecoration(outer, toSlice("_SLgeneric"));
    builder.setInsertInto(outer);
    auto* outerBlock = builder.emitBlock();
    auto* inner = builder.createGeneric();
    inner->insertAtEnd(outerBlock);
    builder.emitReturn(inner);
    builder.setInsertInto(inner);
    auto* innerBlock = builder.emitBlock();
    resultTable->insertAtEnd(innerBlock);
    builder.emitReturn(resultTable);
    builder.setInsertInto(root);
    auto* leaf = builder.createWitnessTable(ordinary, builder.createStructType());
    leaf->insertAtEnd(nestedResult);
    auto* alias = builder.emitGeneric();
    builder.addImportDecoration(alias, toSlice("_SLalias"));
    builder.setInsertInto(alias);
    builder.emitBlock();
    builder.emitReturn(nestedResult);
    builder.setInsertInto(root);
    stripImportedWitnessTable(module);
    std::cout << "alias\t" << (findInnerMostGenericReturnVal(alias) == nestedResult) << '\t'
              << count(nestedResult, kIROp_WitnessTable) << '\n';
    std::cout << "associated\t" << (associated->getOperand(1) == nestedResult) << '\t'
              << (nestedResult->getParent() == nullptr) << '\t'
              << (nestedResult->getFullType() == nullptr) << '\t'
              << (nestedResult->getOperand(0) == nullptr) << '\n';
    std::cout << "generic\t" << count(resultTable, kIROp_WitnessTable) << '\t'
              << count(resultTable, kIROp_WitnessTableEntry) << '\n';
    std::cout << "import\t" << count(imported, kIROp_WitnessTable) << '\t'
              << count(imported, kIROp_WitnessTableEntry) << '\t'
              << count(retained, kIROp_WitnessTable) << '\t'
              << count(imported, kIROp_ImportDecoration) << '\n';
    unpinWitnessTables(module);
    std::cout << "pins\t" << count(imported, kIROp_KeepAliveDecoration) << '\t'
              << count(retained, kIROp_KeepAliveDecoration) << '\n';
    auto* param = builder.createGlobalParam(integer);
    builder.addDecoration(param, kIROp_EntryPointParamDecoration, func);
    builder.addDecoration(param, kIROp_EntryPointParamDecoration, func);
    stripLegalizationOnlyInstructions(module);
    std::cout << "legal\t" << count(param, kIROp_EntryPointParamDecoration) << '\t'
              << (imported->getFirstDecorationOrChild() == nullptr) << '\t'
              << count(retained, kIROp_WitnessTableEntry) << '\t'
              << count(retained, kIROp_WitnessTable) << '\n';
    return 0;
}

static int exerciseChecks()
{
    Session session;
    auto module = IRModule::create(&session);
    auto* root = module->getModuleInst();
    IRBuilder builder(module);
    builder.setInsertInto(root);
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    const char* text = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
    auto* file =
        sources.createSourceFileWithString(PathInfo::makeFromString("checks.slang"), String(text));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](unsigned line)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + line * 2); };
    auto* integer = builder.getIntType();
    auto* optional = builder.getType(kIROp_OptionalType, integer);
    auto* count = builder.getIntValue(integer, 3);
    auto* last = builder.getIntValue(integer, 2);
    auto* negative = builder.getIntValue(integer, -1);
    auto* array = builder.getArrayTypeBase(kIROp_ArrayType, integer, count);
    auto* dynamic = builder.getArrayTypeBase(kIROp_UnsizedArrayType, integer, nullptr);
    auto* ptrArray = builder.getPtrType(array);
    auto* ptrInt = builder.getPtrType(integer);
    auto* signature = builder.getFuncType(0, nullptr, integer);
    auto* func = builder.createFunc();
    func->setFullType(signature);
    builder.setInsertInto(func);
    builder.emitBlock();
    auto* base = builder.emitParam(array);
    auto* pointer = builder.emitParam(ptrArray);
    auto* other = builder.emitParam(dynamic);
    auto* variable = builder.emitParam(integer);
    auto* maybe = builder.emitParam(optional);
    builder.emitElementExtract(integer, base, negative)->sourceLoc = loc(0);
    builder.emitElementAddress(ptrInt, pointer, count)->sourceLoc = loc(1);
    builder.emitElementExtract(integer, base, last)->sourceLoc = loc(2);
    builder.emitElementExtract(integer, base, variable)->sourceLoc = loc(3);
    builder.emitElementExtract(integer, other, negative)->sourceLoc = loc(4);
    IRInst* nullableIndex[] = {base, nullptr};
    builder.emitIntrinsicInst(integer, kIROp_GetElement, 2, nullableIndex)->sourceLoc = loc(4);
    auto* none = builder.emitMakeOptionalNone(optional);
    builder.emitGetOptionalValue(none)->sourceLoc = loc(5);
    builder.emitGetOptionalValue(maybe)->sourceLoc = loc(6);
    IRInst* args[] = {none};
    builder.emitIntrinsicInst(nullptr, kIROp_GetOptionalValue, 1, args)->sourceLoc = loc(2);
    builder.emitMissingReturn()->sourceLoc = loc(7);
    builder.setInsertInto(root);
    auto* generic = builder.emitGeneric();
    builder.setInsertInto(generic);
    auto* body = builder.emitBlock();
    auto* inner = builder.createFunc();
    inner->setFullType(signature);
    inner->insertAtEnd(body);
    builder.emitReturn(inner);
    builder.setInsertInto(inner);
    builder.emitBlock();
    auto* param = builder.emitParam(array);
    builder.emitElementExtract(integer, param, count)->sourceLoc = loc(3);
    builder.emitGetOptionalValue(builder.emitMakeOptionalNone(optional))->sourceLoc = loc(8);
    builder.emitMissingReturn()->sourceLoc = loc(9);
    auto report = [&](DiagnosticSink& sink)
    {
        std::cout << "errors\t" << sink.getErrorCount() << '\n';
        auto output = sink.outputBuffer.getUnownedSlice();
        std::cout.write(output.begin(), std::streamsize(output.getLength()));
    };
    DiagnosticSink basic(&sources, nullptr);
    checkForOutOfBoundAccess(module, &basic);
    checkForOptionalNoneUsage(module, &basic);
    report(basic);
    for (auto target :
         {CodeGenTarget::HLSL,
          CodeGenTarget::GLSL,
          CodeGenTarget::SPIRV,
          CodeGenTarget::SPIRVAssembly,
          CodeGenTarget::WGSL,
          CodeGenTarget::WGSLSPIRV,
          CodeGenTarget::WGSLSPIRVAssembly})
    {
        for (auto version : {SLANG_LANGUAGE_VERSION_2026, SLANG_LANGUAGE_VERSION_202C})
        {
            for (bool warnings : {false, true})
            {
                DiagnosticSink sink(&sources, nullptr);
                checkForMissingReturns(module, &sink, version, target, warnings);
                report(sink);
            }
        }
    }
    return 0;
}

static int exerciseValidate()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto* linkage = session->getBuiltinLinkage();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("validate.slang"),
        String("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n"));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int line)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + 2 * line); };
    auto report = [&](DiagnosticSink& sink, bool valid)
    {
        std::cout << "result\t" << valid << '\t' << sink.getErrorCount() << '\n';
        auto text = sink.outputBuffer.getUnownedSlice();
        std::cout.write(text.begin(), std::streamsize(text.getLength()));
    };
    auto module = IRModule::create(session);
    IRBuilder b(module);
    auto* root = module->getModuleInst();
    b.setInsertInto(root);
    auto* i = b.getIntType();
    auto* sampler = b.getType(kIROp_SamplerStateType);
    auto* one = b.getIntValue(i, 1);
    auto* two = b.getIntValue(i, 2);
    b.getVectorType(i, Slang::IRIntegerValue(0))->sourceLoc = loc(0);
    b.getVectorType(b.getType(kIROp_Int16Type), 2)->sourceLoc = loc(1);
    b.getVectorType(b.getType(kIROp_BoolType), 4)->sourceLoc = loc(2);
    b.getVectorType(sampler, 5)->sourceLoc = loc(3);
    b.getVectorType(i, -1)->sourceLoc = loc(4);
    IRInst* nullable[] = {nullptr, two};
    b.getType(kIROp_VectorType, 2, nullable)->sourceLoc = loc(6);
    auto* nullablePtr = b.getType(kIROp_PtrType, 1, nullable);
    b.createGlobalParam(b.getType(kIROp_HLSLStructuredBufferType, 1, nullable));
    b.createGlobalParam(b.getType(kIROp_HLSLStructuredBufferType, nullablePtr));
    IRInst* shape[] = {b.getFloatType(), one, two, one};
    b.getType(kIROp_MatrixType, 4, shape)->sourceLoc = loc(5);
    auto* node = b.createStructType();
    b.createStructField(node, b.createStructKey(), b.getPtrType(node));
    b.createStructField(node, b.createStructKey(), sampler);
    auto* buffer = b.getType(kIROp_HLSLStructuredBufferType, node);
    auto* array = b.getArrayTypeBase(kIROp_ArrayType, buffer, two);
    b.createGlobalParam(b.getPtrType(array))->sourceLoc = loc(0);
    b.createStructField(b.createStructType(), b.createStructKey(), buffer)->sourceLoc = loc(1);
    auto* dynamic = b.getArrayTypeBase(kIROp_UnsizedArrayType, i, nullptr);
    auto mark = [&](IRType* ty, int line)
    {
        auto* var = b.createGlobalVar(ty);
        var->sourceLoc = loc(line);
        b.addDecoration(var, kIROp_FileOrNamespaceScopeMutableVarDecoration);
    };
    mark(dynamic, 3);
    mark(sampler, 4);
    mark(node, 5);
    b.createGlobalVar(dynamic)->sourceLoc = loc(6);
    auto* ptr = b.getPtrType(i);
    auto* out = b.getType(kIROp_OutParamType, i);
    auto* func = b.createFunc();
    b.setInsertInto(func);
    auto* entry = b.emitBlock();
    auto* scalar = b.emitParam(i);
    auto* resource = b.emitParam(buffer);
    resource->sourceLoc = loc(2);
    auto* arg = b.emitParam(out);
    auto* local = b.emitVar(i);
    auto* device = b.emitVar(i, AddressSpace::StorageBuffer);
    auto* handle = b.emitVar(buffer);
    auto op = [&](IROp opcode, IRType* type, std::initializer_list<IRInst*> args, int line)
    {
        auto* inst = b.emitIntrinsicInst(type, opcode, UInt(args.size()), args.begin());
        inst->sourceLoc = loc(line);
        return inst;
    };
    auto* offset = op(kIROp_GetOffsetPtr, ptr, {device, one}, 0);
    op(kIROp_AtomicLoad, i, {offset}, 0);
    op(kIROp_AtomicAdd, i, {local, one}, 1);
    op(kIROp_AtomicLoad, i, {arg}, 2);
    auto* assume = op(kIROp_AssumeAddress, ptr, {local}, 3);
    auto* load = op(kIROp_Load, i, {assume}, 4);
    auto* second = op(kIROp_Load, i, {assume}, 4);
    op(kIROp_AssumeAddress, ptr, {scalar}, 5);
    op(kIROp_AssumeAddress, ptr, {arg}, 6);
    op(kIROp_AssumeAddress, ptr, {resource}, 7);
    op(kIROp_AssumeAddress, ptr, {handle}, 8);
    b.emitReturn(load);
    for (auto target :
         {CodeGenTarget::HLSL,
          CodeGenTarget::SPIRV,
          CodeGenTarget::WGSL,
          CodeGenTarget::WGSLSPIRVAssembly,
          CodeGenTarget::CPPSource,
          CodeGenTarget::Metal,
          CodeGenTarget::PTX})
    {
        TargetRequest req(linkage, target);
        DiagnosticSink vectors(&sources, nullptr);
        validateVectorsAndMatrices(module, &vectors, &req);
        report(vectors, true);
        DiagnosticSink buffers(&sources, nullptr);
        report(buffers, validateStructuredBufferResourceTypes(module, &buffers, &req));
    }
    DiagnosticSink unbound(&sources, nullptr);
    report(unbound, validateStructuredBufferResourceTypes(module, &unbound, nullptr));
    DiagnosticSink globals(&sources, nullptr);
    report(globals, validateMutableGlobalVariableTypes(module, &globals));
    for (bool skip : {false, true})
    {
        DiagnosticSink atomics(&sources, nullptr);
        validateAtomicOperations(module, skip, &atomics);
        report(atomics, true);
    }
    DiagnosticSink addresses(&sources, nullptr);
    validateAndRemoveAssumeAddress(module, true, &addresses);
    report(addresses, load->getOperand(0) == local && second->getOperand(0) == local);
    b.setInsertBefore(load);
    auto* unchecked = op(kIROp_AssumeAddress, ptr, {local}, 9);
    load->setOperand(0, unchecked);
    DiagnosticSink quiet(&sources, nullptr);
    validateAndRemoveAssumeAddress(module, false, &quiet);
    report(quiet, load->getOperand(0) == local);
    auto validate = [&]()
    {
        DiagnosticSink sink(&sources, nullptr);
        try
        {
            validateIRModule(module, &sink);
            report(sink, true);
        }
        catch (const AbortCompilationException&)
        {
            report(sink, false);
        }
    };
    validate();
    load->insertBefore(local);
    validate();
    load->insertBefore(entry->getTerminator());
    b.setInsertBefore(load);
    auto* scope = op(kIROp_DebugScope, nullptr, {i}, 9);
    validate();
    scope->removeAndDeallocate();
    scalar->sourceLoc = loc(6);
    scalar->insertBefore(load);
    validate();
    return 0;
}

static int exerciseFlow()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto* linkage = session->getBuiltinLinkage();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("flow.slang"),
        String("a\nb\nc\nd\ne\nf\ng\nh\n"));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int line)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + 2 * line); };
    auto module = IRModule::create(session);
    IRBuilder b(module);
    auto* root = module->getModuleInst();
    b.setInsertInto(root);
    auto* i = b.getIntType();
    auto* v = b.getVoidType();
    auto* one = b.getIntValue(i, 1);
    auto* direct = b.createStructType();
    auto* outer = b.createStructType();
    auto* inner = b.createStructType();
    auto* linked = b.createStructType();
    b.addNameHintDecoration(direct, toSlice("Direct"));
    b.addNameHintDecoration(outer, toSlice("Outer"));
    b.addNameHintDecoration(inner, toSlice("Inner"));
    b.createStructField(direct, b.createStructKey(), direct)->sourceLoc = loc(0);
    b.createStructField(direct, b.createStructKey(), direct)->sourceLoc = loc(1);
    b.createStructField(outer, b.createStructKey(), inner)->sourceLoc = loc(2);
    b.createStructField(inner, b.createStructKey(), b.getArrayTypeBase(kIROp_ArrayType, outer, one))
        ->sourceLoc = loc(3);
    b.createStructField(linked, b.createStructKey(), b.getPtrType(linked))->sourceLoc = loc(4);
    for (auto* ty : {direct, outer, inner, linked})
        std::cout << isTypeRecursive(ty);
    std::cout << '\n';
    auto* entry = b.createFunc();
    auto* kernel = b.createFunc();
    auto* helper = b.createFunc();
    auto* other = b.createFunc();
    auto* unused = b.createFunc();
    b.addNameHintDecoration(helper, toSlice("helper"));
    b.addNameHintDecoration(unused, toSlice("unused"));
    b.addDecoration(
        entry,
        kIROp_EntryPointDecoration,
        one,
        b.getStringValue(toSlice("main")),
        b.getStringValue(toSlice("flow")));
    b.addCudaKernelDecoration(kernel);
    auto* param = b.createGlobalParam(i);
    auto* unreferenced = b.createGlobalParam(i);
    auto* storage = b.createGlobalVar(i);
    auto* heap = b.emitSPIRVResourceDescriptorHeap();
    auto* samplers = b.emitSPIRVSamplerDescriptorHeap();
    b.setInsertInto(entry);
    auto* start = b.emitBlock();
    auto* head = b.emitBlock();
    auto* body = b.emitBlock();
    auto* done = b.emitBlock();
    auto* dead = b.emitBlock();
    b.setInsertInto(start);
    auto* first = b.emitCallInst(v, helper, 0, nullptr);
    auto* assembly = b.emitSPIRVAsm(v);
    b.setInsertInto(assembly);
    auto* ref = b.emitSPIRVAsmOperandInst(samplers);
    b.setInsertInto(start);
    b.emitBranch(head);
    b.setInsertInto(head);
    b.emitBranch(one, body, done);
    b.setInsertInto(body);
    auto* back = b.emitBranch(head);
    b.setInsertInto(done);
    auto* last = b.emitReturn();
    b.setInsertInto(dead);
    b.emitBranch(dead);
    b.setInsertInto(kernel);
    auto* outside = b.emitBlock();
    b.emitCallInst(v, helper, 0, nullptr);
    b.emitReturn();
    b.setInsertInto(helper);
    b.emitBlock();
    IRInst* args[] = {param, storage, heap};
    b.emitCallInst(v, other, 3, args);
    b.emitCallInst(v, helper, 0, nullptr)->sourceLoc = loc(6);
    b.emitReturn();
    b.setInsertInto(other);
    b.emitBlock();
    b.emitCallInst(v, helper, 0, nullptr)->sourceLoc = loc(5);
    b.emitReturn();
    b.setInsertInto(unused);
    b.emitBlock();
    b.emitCallInst(v, unused, 0, nullptr)->sourceLoc = loc(7);
    b.emitReturn();
    ReachabilityContext reach(entry);
    IRBlock* blocks[] = {start, head, body, done, dead, outside, nullptr};
    for (auto* from : blocks)
    {
        for (auto* to : blocks)
            std::cout << reach.isBlockReachable(from, to);
        std::cout << '\n';
    }
    IRInst* insts[] = {first, assembly, ref, back, last};
    for (auto* from : insts)
    {
        for (auto* to : insts)
            std::cout << reach.isInstReachable(from, to);
        std::cout << '\n';
    }
    Dictionary<IRInst*, HashSet<IRFunc*>> graph;
    HashSet<IRFunc*> prior;
    prior.add(kernel);
    graph.add(entry, _Move(prior));
    buildEntryPointReferenceGraph(graph, module);
    buildEntryPointReferenceGraph(graph, module);
    IRInst* nodes[] = {
        entry,
        kernel,
        helper,
        other,
        unused,
        param,
        unreferenced,
        storage,
        heap,
        samplers,
        assembly,
        ref};
    for (auto* node : nodes)
    {
        auto* callers = getReferencingEntryPoints(graph, node);
        std::cout << (callers != nullptr) << (callers ? callers->getCount() : 0)
                  << (callers && callers->contains(entry)) << (callers && callers->contains(kernel))
                  << '\n';
    }
    auto report = [&](DiagnosticSink& sink)
    {
        std::cout << "errors\t" << sink.getErrorCount() << '\n';
        auto text = sink.outputBuffer.getUnownedSlice();
        std::cout.write(text.begin(), std::streamsize(text.getLength()));
    };
    DiagnosticSink types(&sources, nullptr);
    checkForRecursiveTypes(module, &types);
    report(types);
    for (auto target : {CodeGenTarget::SPIRV, CodeGenTarget::CPPSource})
    {
        TargetRequest req(linkage, target);
        DiagnosticSink funcs(&sources, nullptr);
        checkForRecursiveFunctions(module, &req, &funcs);
        report(funcs);
    }
    return 0;
}

static int exerciseLayout()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto* linkage = session->getBuiltinLinkage();
    RefPtr<Module> program = new Module(linkage);
    TargetRequest request(linkage, CodeGenTarget::SPIRV);
    for (auto mode : {SLANG_MATRIX_LAYOUT_MODE_UNKNOWN, SLANG_MATRIX_LAYOUT_COLUMN_MAJOR})
    {
        TargetProgram target(program, &request);
        target.getOptionSet().setMatrixLayoutMode(Slang::MatrixLayoutMode(mode));
        auto module = IRModule::create(session);
        IRBuilder b(module);
        auto* root = module->getModuleInst();
        b.setInsertInto(root);
        IRType* i = b.getIntType();
        auto* u = b.getUIntType();
        auto* unknown = b.getIntValue(u, 0);
        auto* value = b.getIntValue(u, mode == SLANG_MATRIX_LAYOUT_COLUMN_MAJOR ? 2 : 1);
        auto* two = b.getIntValue(i, 2);
        auto* generic = b.emitGeneric();
        b.setInsertInto(generic);
        auto* block = b.emitBlock();
        auto* rows = b.emitParam(i);
        b.emitParam(u);
        IRInst* shape[] = {i, rows, two, unknown};
        auto* mat = b.getType(kIROp_MatrixType, 4, shape);
        shape[3] = value;
        auto* explicitLayout = b.getType(kIROp_MatrixType, 4, shape);
        auto* ret = b.emitReturn(mat);
        b.setInsertInto(root);
        IRInst* args[] = {two, unknown};
        auto* spec = b.emitSpecializeInst(b.getTypeKind(), generic, 2, args);
        auto* func = b.createFunc();
        b.setInsertInto(func);
        b.emitBlock();
        auto* user = b.emitReturn(unknown);
        specializeMatrixLayout(module, &target);
        std::cout << "matrix\t" << (explicitLayout->getParent() == block)
                  << (ret->getOperand(0) == explicitLayout) << (spec->getOperand(1) == two)
                  << (spec->getOperand(2) == value) << (user->getOperand(0) == unknown) << '\n';
    }
    auto module = IRModule::create(session);
    IRBuilder b(module);
    b.setInsertInto(module->getModuleInst());
    IRType* i = b.getIntType();
    IRType* f = b.getFloatType();
    auto* record = b.createStructType();
    b.addNameHintDecoration(record, toSlice("Record"));
    auto* keyA = b.createStructKey();
    auto* keyB = b.createStructKey();
    b.createStructField(record, keyA, i);
    b.createStructField(record, keyB, f);
    auto* buffer = b.createGlobalParam(b.getType(kIROp_ConstantBufferType, record));
    auto* scalar = b.createGlobalParam(b.getType(kIROp_ConstantBufferType, i));
    auto* named = b.createGlobalParam(record);
    auto* vector = b.createGlobalParam(b.getVectorType(f, 3));
    addUserTypeHintDecorations(module);
    addUserTypeHintDecorations(module);
    for (auto* param : {buffer, scalar, named, vector})
    {
        for (auto d : param->getDecorations())
        {
            if (d->getOp() != kIROp_UserTypeNameDecoration)
                continue;
            auto name = cast<IRStringLit>(d->getOperand(0))->getStringSlice();
            std::cout.write(name.begin(), std::streamsize(name.getLength()));
            std::cout << '\t';
        }
        std::cout << '\n';
    }
    auto* func = b.createFunc();
    b.setInsertInto(func);
    auto* block = b.emitBlock();
    auto* slot = b.emitVar(record);
    auto* first = b.emitDefaultConstructRaw(record);
    b.emitStore(slot, first);
    b.emitStore(slot, first);
    b.emitDefaultConstructRaw(i);
    auto* mixed = b.emitDefaultConstructRaw(record);
    auto* store = b.emitStore(slot, mixed);
    auto* ordinary = b.emitDefaultConstructRaw(i);
    auto* load = b.emitLoad(record, buffer);
    auto* scalarLoad = b.emitLoad(i, scalar);
    IRInst* args[] = {mixed, ordinary, load, scalarLoad};
    auto* call = b.emitCallInst(b.getVoidType(), func, 4, args);
    b.emitReturn(load);
    removeRawDefaultConstructors(module);
    legalizeUniformBufferLoad(module);
    auto* made = call->getOperand(3);
    std::cout << "construct\t" << (mixed->getParent() == block) << (mixed->firstUse == nullptr)
              << (call->getOperand(1) == store->getOperand(1))
              << (call->getOperand(1)->getOp() == kIROp_MakeStruct)
              << (call->getOperand(2) == ordinary) << '\n';
    std::cout << "load\t" << (made->getOp() == kIROp_MakeStruct) << (made->getFullType() == record)
              << (block->getTerminator()->getOperand(0) == made) << (load->getParent() == block)
              << (load->firstUse == nullptr) << (call->getOperand(4) == scalarLoad) << '\n';
    for (UInt index = 0; index < made->getOperandCount(); ++index)
    {
        auto* field = made->getOperand(index);
        auto* addr = field->getOperand(0);
        std::cout << "field\t" << (field->getOp() == kIROp_Load)
                  << (field->getFullType() == (index ? f : i))
                  << (addr->getOp() == kIROp_FieldAddress) << (addr->getOperand(0) == buffer)
                  << (addr->getOperand(1) == (index ? keyB : keyA)) << '\n';
    }
    for (auto child : block->getChildren())
        std::cout << int(child->getOp()) << ' ';
    std::cout << '\n';
    return 0;
}

static int exerciseSize()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto* linkage = session->getBuiltinLinkage();
    using Rule = IRTypeLayoutRuleName;
    for (int i = 0; i < int(Rule::_Count); ++i)
    {
        auto rule = Rule(i);
        auto op = getOpFromTypeLayoutRuleName(rule);
        std::cout << int(op) << '\t' << int(getTypeLayoutRuleNameFromOp(op, Rule::LLVM).value())
                  << '\n';
    }
    for (int scenario = 0; scenario < 3; ++scenario)
    {
        TargetRequest target(
            linkage,
            scenario == 2 ? CodeGenTarget::CPPSource : CodeGenTarget::SPIRV);
        if (scenario == 1)
            target.getOptionSet().addCapabilityAtom(Slang::CapabilityName::spvBindlessTextureNV);
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        IRType* i = b.getIntType();
        IRType* f = b.getFloatType();
        auto* one = b.getIntValue(i, 1);
        auto* two = b.getIntValue(i, 2);
        auto* three = b.getIntValue(i, 3);
        auto* boolean = b.getType(kIROp_BoolType);
        auto* byte = b.getType(kIROp_UInt8Type);
        auto* half = b.getType(kIROp_HalfType);
        auto* vec = b.getVectorType(f, IRIntegerValue(3));
        IRInst* packedArgs[] = {f, three};
        auto* packed = b.getType(kIROp_MetalPackedVectorType, 2, packedArgs);
        IRInst* matrixArgs[] = {f, two, three, one};
        auto* row = b.getType(kIROp_MatrixType, 4, matrixArgs);
        matrixArgs[3] = two;
        auto* col = b.getType(kIROp_MatrixType, 4, matrixArgs);
        auto* array = b.getArrayTypeBase(kIROp_ArrayType, vec, two);
        auto* empty = b.getArrayTypeBase(kIROp_ArrayType, vec, b.getIntValue(i, 0));
        auto* nullEmpty = b.getArrayTypeBase(kIROp_ArrayType, nullptr, b.getIntValue(i, 0));
        auto* tail = b.getArrayTypeBase(kIROp_UnsizedArrayType, half, nullptr);
        auto* record = b.createStructType();
        std::vector<IRStructField*> fields;
        IRType* members[] = {byte, boolean, vec, half, array, byte, tail};
        for (auto* member : members)
        {
            auto* key = b.createStructKey();
            if (fields.size() == 5)
                b.addDecoration(key, kIROp_VkStructOffsetDecoration, b.getIntValue(i, 97));
            fields.push_back(b.createStructField(record, key, member));
        }
        IRInst* tupleArgs[] = {byte, vec, boolean, half};
        auto* tuple = b.getType(kIROp_TupleType, 4, tupleArgs);
        auto* sampler = b.getType(kIROp_SamplerStateType);
        auto* structured = b.getType(kIROp_HLSLStructuredBufferType, i);
        auto* descriptor = b.getType(kIROp_DescriptorHandleType, sampler);
        auto* recursive = b.createStructType();
        b.createStructField(recursive, b.createStructKey(), recursive);
        auto* nested = b.createStructType();
        b.createStructField(nested, b.createStructKey(), recursive);
        auto* dynamic = b.createGlobalParam(i);
        IRInst* vectorArgs[] = {f, dynamic};
        auto* unknown = b.getType(kIROp_VectorType, 2, vectorArgs);
        IRType* types[] = {
            byte,
            boolean,
            half,
            vec,
            packed,
            row,
            col,
            array,
            empty,
            nullEmpty,
            tail,
            record,
            tuple,
            b.getType(kIROp_AtomicType, i),
            b.createEnumType(half),
            b.getType(kIROp_AnyValueType, three),
            b.createInterfaceType(0, nullptr),
            b.getType(kIROp_RTTIHandleType),
            b.getPtrType(i),
            b.getType(kIROp_HLSLUnsizedStructuredBufferType, i),
            structured,
            sampler,
            descriptor,
            unknown,
            recursive,
            b.getArrayTypeBase(kIROp_UnsizedArrayType, recursive, nullptr),
            b.getArrayTypeBase(kIROp_UnsizedArrayType, nested, nullptr)};
        for (int r = 0; r < int(Rule::_Count); ++r)
        {
            auto* rules = IRTypeLayoutRules::get(Rule(r));
            std::cout << "offsets\t" << int(rules->ruleName);
            for (auto* field : fields)
            {
                IRIntegerValue offset = -1;
                const auto result = getOffset(&target, rules, field, &offset);
                if (SLANG_FAILED(result))
                    return 1;
                std::cout << '\t' << offset;
            }
            std::cout << '\n';
            for (auto* type : types)
            {
                IRSizeAndAlignment size;
                auto result = getSizeAndAlignment(&target, rules, type, &size);
                if (result == SLANG_E_INTERNAL_FAIL)
                    std::cout << "recursive\n";
                else if (SLANG_FAILED(result))
                    std::cout << "unknown\n";
                else if (size.size == IRSizeAndAlignment::kIndeterminateSize)
                    std::cout << "unsized\t" << size.alignment << '\n';
                else
                    std::cout << size.size << '\t' << size.alignment << '\t' << size.getStride()
                              << '\n';
            }
        }
        auto count = [](IRInst* inst, IROp op)
        {
            int n = 0;
            for (auto d : inst->getDecorations())
                n += d->getOp() == op;
            return n;
        };
        std::cout << "cache\t" << count(record, kIROp_SizeAndAlignmentDecoration) << '\t'
                  << count(fields[1], kIROp_OffsetDecoration) << '\t'
                  << count(unknown, kIROp_SizeAndAlignmentDecoration) << '\n';
        if (scenario != 0)
            continue;
        SourceManager sources;
        sources.initialize(nullptr, nullptr);
        auto* file = sources.createSourceFileWithString(
            PathInfo::makeFromString("shift.slang"),
            String("a\nb\nc\nd\ne\nf\n"));
        auto* view = sources.createSourceView(file, nullptr, SourceLoc());
        auto* byteVec = b.getVectorType(byte, IRIntegerValue(3));
        auto* intVec = b.getVectorType(i, IRIntegerValue(3));
        matrixArgs[0] = byte;
        auto* byteMat = b.getType(kIROp_MatrixType, 4, matrixArgs);
        auto* fn = b.createFunc();
        b.setInsertInto(fn);
        b.emitBlock();
        auto* small = b.emitParam(byte);
        auto* wide = b.emitParam(i);
        auto* smallVec = b.emitParam(byteVec);
        auto* wideVec = b.emitParam(intVec);
        auto* mat = b.emitParam(byteMat);
        auto* unavailable = b.emitParam(b.getType(kIROp_StringType));
        auto shift = [&](IRInst* lhs, IRInst* rhs, int line)
        {
            IRInst* args[] = {lhs, rhs};
            b.emitIntrinsicInst(lhs->getDataType(), kIROp_Lsh, 2, args)->sourceLoc =
                SourceLoc::fromRaw(view->getRange().begin.getRaw() + 2 * line);
        };
        shift(small, b.getIntValue(i, 7), 0);
        shift(small, b.getIntValue(i, 8), 1);
        shift(smallVec, wideVec, 2);
        shift(mat, b.getIntValue(i, 9), 3);
        shift(wide, small, 4);
        shift(wide, b.getIntValue(i, 32), 5);
        for (auto* lhs : {wide, unavailable})
        {
            IRInst* args[] = {lhs, nullptr};
            b.emitIntrinsicInst(nullptr, kIROp_Lsh, 2, args);
        }
        b.emitReturn();
        DiagnosticSink sink(&sources, nullptr);
        checkForOperatorShiftOverflow(module, &sink);
        auto text = sink.outputBuffer.getUnownedSlice();
        std::cout.write(text.begin(), std::streamsize(text.getLength()));
    }
    return 0;
}

static int exerciseParams()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("params.slang"),
        String("a\nb\nc\nd\ne\nf\ng\nh\n"));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + 2 * n); };
    auto module = IRModule::create(session);
    auto* root = module->getModuleInst();
    IRBuilder b(module);
    b.setInsertInto(root);
    auto* i = b.getIntType();
    auto* one = b.getIntValue(i, 1);
    auto* v = b.getVoidType();
    auto* sampler = b.getType(kIROp_SamplerStateType);
    auto* inner = b.createStructType();
    b.createStructField(inner, b.createStructKey(), inner);
    b.createStructField(inner, b.createStructKey(), sampler);
    auto* buffer = b.getType(kIROp_ConstantBufferType, inner);
    auto* bad = b.getType(kIROp_ParameterBlockType, buffer);
    bad->sourceLoc = loc(0);
    b.createGlobalParam(bad)->sourceLoc = loc(1);
    b.createGlobalParam(bad);
    auto* both = b.createStructType();
    IRInst* inputArgs[] = {i, one};
    auto* input = b.getType(kIROp_SubpassInputType, 2, inputArgs);
    b.createStructField(both, b.createStructKey(), buffer);
    b.createStructField(both, b.createStructKey(), input);
    b.getType(kIROp_ParameterBlockType, both)->sourceLoc = loc(2);
    b.getType(kIROp_ParameterBlockType, b.getArrayTypeBase(kIROp_ArrayType, input, one));
    b.getType(kIROp_ParameterBlockType, b.getType(kIROp_ConstantBufferType, i));
    for (auto target :
         {CodeGenTarget::SPIRV,
          CodeGenTarget::Metal,
          CodeGenTarget::MetalLib,
          CodeGenTarget::MetalLibAssembly})
    {
        TargetRequest request(session->getBuiltinLinkage(), target);
        DiagnosticSink sink(&sources, nullptr);
        checkForInvalidShaderParameterType(module, &request, &sink);
        auto text = sink.outputBuffer.getUnownedSlice();
        std::cout << "metal\t" << sink.getErrorCount() << '\n';
        std::cout.write(text.begin(), std::streamsize(text.getLength()));
    }
    auto* uniforms = b.createStructType();
    for (auto name : {toSlice("k"), toSlice("scale")})
    {
        auto* key = b.createStructKey();
        b.addNameHintDecoration(key, name);
        b.createStructField(uniforms, key, i);
    }
    // Printing the generated block's parameter names only requires the keys.
    IRInst* keyOnly[] = {b.createStructKey()};
    b.addNameHintDecoration(keyOnly[0], toSlice("bias"));
    b.setInsertInto(uniforms);
    b.emitIntrinsicInst(nullptr, kIROp_StructField, 1, keyOnly);
    b.setInsertInto(root);
    auto* pc = b.createGlobalParam(i);
    b.addNameHintDecoration(pc, toSlice("push"));
    pc->sourceLoc = loc(3);
    auto* own = b.createGlobalParam(b.getType(kIROp_ConstantBufferType, uniforms));
    own->sourceLoc = loc(4);
    auto* ptr = b.createGlobalParam(b.getPtrType(uniforms));
    ptr->sourceLoc = loc(5);
    auto* ignored = b.createGlobalParam(i);
    auto* plain = IRTypeLayout::Builder(&b).build();
    IRVarLayout::Builder layout(&b, plain);
    layout.findOrAddResourceInfo(LayoutResourceKind::PushConstantBuffer)->offset = LayoutOffset(0);
    auto* bound = layout.build();
    b.addLayoutDecoration(pc, bound);
    auto* unbound = IRVarLayout::Builder(&b, plain).build();
    IRParameterGroupTypeLayout::Builder group(&b);
    group.setContainerVarLayout(bound);
    group.setElementVarLayout(unbound);
    group.setOffsetElementTypeLayout(plain);
    auto* wrapped = IRArrayTypeLayout::Builder(&b, group.build()).build();
    auto* outer = IRVarLayout::Builder(&b, wrapped).build();
    b.addLayoutDecoration(own, outer);
    b.addLayoutDecoration(ptr, bound);
    for (auto* param : {pc, own, ptr, ignored})
        std::cout << isPushConstantBlockByLayout(param);
    std::cout << '\n';
    auto* helper = b.createFunc();
    auto* mainFn = b.createFunc();
    auto* alt = b.createFunc();
    auto* solo = b.createFunc();
    auto* kernel = b.createFunc();
    b.addCudaKernelDecoration(kernel);
    auto entry = [&](IRFunc* func, UnownedStringSlice name, int line)
    {
        b.addNameHintDecoration(func, name);
        b.addDecoration(
            func,
            kIROp_EntryPointDecoration,
            one,
            b.getStringValue(name),
            b.getStringValue(toSlice("params")));
        func->sourceLoc = loc(line);
    };
    entry(mainFn, toSlice("main"), 4);
    entry(alt, toSlice("alt"), 5);
    entry(solo, toSlice("solo"), 6);
    struct Visit : PerEntryPointPass
    {
        void processEntryPointImpl(EntryPointInfo const& info) override
        {
            std::cout << (info.func->sourceLoc.getRaw() -
                          m_module->getModuleInst()->sourceLoc.getRaw())
                      << '\t' << (info.decoration->getParent() == info.func) << '\n';
        }
    };
    root->sourceLoc = loc(0);
    Visit().processModule(module);
    for (auto* fn : {mainFn, alt, solo, kernel})
    {
        b.setInsertInto(fn);
        b.emitBlock();
        IRInst* args[] = {pc, fn == alt ? ptr : own, ignored};
        b.emitCallInst(v, helper, fn == solo ? 1 : 3, args);
        b.emitReturn();
    }
    Dictionary<IRInst*, HashSet<IRFunc*>> graph;
    buildEntryPointReferenceGraph(graph, module);
    DiagnosticSink sink(&sources, nullptr);
    checkForMultiplePushConstantBlocksPerEntryPoint(
        module,
        graph,
        isPushConstantBlockByLayout,
        &sink);
    auto text = sink.outputBuffer.getUnownedSlice();
    std::cout.write(text.begin(), std::streamsize(text.getLength()));
    b.setInsertInto(root);
    auto* iface = b.createInterfaceType(0, nullptr);
    auto* key = b.createStructKey();
    b.setInsertInto(helper);
    auto* block = b.emitBlock();
    auto raw = [&](IROp op, std::initializer_list<IRInst*> operands)
    {
        auto* inst = module->_allocateInst(op, Int(operands.size()));
        inst->insertAtEnd(block);
        inst->typeUse.init(inst, nullptr);
        Int n = 0;
        for (auto arg : operands)
            inst->getOperands()[n++].init(inst, arg);
        return inst;
    };
    auto specialize = [&](IRInst* arg) { return raw(kIROp_Specialize, {mainFn, i, arg, iface}); };
    auto* direct = specialize(iface);
    raw(kIROp_Call, {direct});
    raw(kIROp_Call, {direct});
    IRInst* chain = iface;
    for (int n = 0; n < 16; ++n)
        chain =
            n % 2 ? raw(kIROp_LookupWitnessMethod, {chain, key}) : raw(kIROp_BuiltinCast, {chain});
    auto* depth16 = raw(kIROp_Specialize, {mainFn, chain});
    auto* depth17 = raw(kIROp_Specialize, {mainFn, raw(kIROp_BuiltinCast, {chain})});
    auto* eq = raw(kIROp_Specialize, {mainFn, raw(kIROp_TypeEqualityWitness, {iface, iface})});
    auto* plainEq = raw(kIROp_Specialize, {mainFn, raw(kIROp_TypeEqualityWitness, {i, iface})});
    auto* extract = raw(kIROp_Specialize, {mainFn, raw(kIROp_ExtractExistentialType, {pc})});
    auto* witness =
        raw(kIROp_Specialize, {mainFn, raw(kIROp_ExtractExistentialWitnessTable, {pc})});
    auto* make = raw(kIROp_Specialize, {mainFn, raw(kIROp_MakeExistential, {pc, iface})});
    addDecorationsForGenericsSpecializedWithExistentials(module, &sink);
    for (auto* inst : {direct, depth16, depth17, eq, plainEq, extract, witness, make})
    {
        int count = 0;
        for (auto d : inst->getDecorations())
            count += d->getOp() == kIROp_DisallowSpecializationWithExistentialsDecoration;
        std::cout << count;
    }
    std::cout << '\n';
    struct Mutate : PerEntryPointPass
    {
        IRFunc* added = nullptr;
        int visits = 0;

        void processEntryPointImpl(EntryPointInfo const& info) override
        {
            ++visits;
            if (!added)
            {
                IRBuilder builder(m_module);
                builder.setInsertAfter(info.func);
                added = builder.createFunc();
                auto* d = info.decoration;
                builder.addDecoration(
                    added,
                    kIROp_EntryPointDecoration,
                    d->getOperand(0),
                    d->getOperand(1),
                    d->getOperand(2));
            }
            else if (info.func == added)
                info.func->removeAndDeallocate();
        }
    } mutate;
    mutate.processModule(module);
    std::cout << "mutate\t" << mutate.visits << '\n';
    return 0;
}

static int exerciseOutputs()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto module = IRModule::create(session);
    auto* root = module->getModuleInst();
    IRBuilder b(module);
    b.setInsertInto(root);
    auto* i = b.getIntType();
    auto* v = b.getVoidType();
    auto* one = b.getIntValue(i, 1);
    auto* count = b.getIntValue(i, 4);
    auto* ptr = b.getPtrType(i);
    auto* buffer = b.getType(kIROp_ConstantBufferType, i);
    auto* array = b.getArrayTypeBase(kIROp_ArrayType, i, count);
    auto* arrayPtr = b.getPtrType(array);
    auto* record = b.createStructType();
    auto* key = b.createStructKey();
    b.createStructField(record, key, array);
    auto* recordPtr = b.getPtrType(record);
    auto* global = b.createGlobalParam(recordPtr);
    auto* entry = b.createFunc();
    auto* decl = b.createFunc();
    auto* clone = b.createFunc();
    auto* rate = b.getGroupSharedRate();
    auto* rated = b.getRateQualifiedType(rate, ptr);
    IRType* params[] = {ptr, i, buffer, rated};
    auto* original = b.getFuncType(4, params, v);
    for (auto* fn : {entry, decl})
    {
        fn->setFullType(original);
        b.addDecoration(
            fn,
            kIROp_EntryPointDecoration,
            one,
            b.getStringValue(toSlice("entry")),
            b.getStringValue(toSlice("outputs")));
    }
    b.setInsertInto(entry);
    auto* first = b.emitBlock();
    auto* address = b.emitParam(ptr);
    auto* value = b.emitParam(i);
    auto* cb = b.emitParam(buffer);
    auto* unused = b.emitParam(rated);
    auto* store = b.emitStore(address, value);
    auto* cbLoad = b.emitLoad(i, cb);
    auto* ptrLoad = b.emitLoad(i, address);
    b.emitReturn();
    convertEntryPointPtrParamsToRawPtrs(module);
    auto* cast = store->getOperand(0);
    auto* cbCast = cbLoad->getOperand(0);
    auto* lastCast = cbCast->getNextInst();
    auto* raw = b.getRawPointerType();
    auto* ratedRaw = b.getRateQualifiedType(rate, raw);
    IRType* changed[] = {raw, i, raw, ratedRaw};
    std::cout << "cast\t" << (entry->getDataType() == b.getFuncType(4, changed, v))
              << (unused->getFullType() == ratedRaw) << (unused->getRate() == rate)
              << (decl->getDataType() == original) << (first->getFirstOrdinaryInst() == cast)
              << (cast->getOp() == kIROp_BitCast) << (cast->getOperand(0) == address)
              << (cast->getDataType() == ptr) << (ptrLoad->getOperand(0) == cast)
              << (cast->getNextInst() == cbCast) << (cbCast->getOperand(0) == cb)
              << (cbCast->getDataType() == buffer) << (lastCast->getOperand(0) == unused)
              << (lastCast->getNextInst() == store) << '\n';
    b.setInsertInto(clone);
    b.emitBlock();
    auto* input = b.emitParam(recordPtr);
    auto* local = b.emitVar(record);
    auto* duplicate = b.emitVar(record);
    auto* unknown = b.emitVar(record);
    auto* init = b.emitLoad(record, global);
    b.emitStore(local, init);
    b.emitStore(duplicate, init);
    b.emitStore(duplicate, init);
    auto project = [&](IRInst* base)
    { return b.emitElementAddress(ptr, b.emitFieldAddress(arrayPtr, base, key), one); };
    auto resolve = [&](IRInst* base)
    {
        IRInst* args[] = {base};
        auto* ref = b.emitIntrinsicInst(ptr, kIROp_ResolveVaryingInputRef, 1, args);
        return b.emitLoad(i, ref);
    };
    auto* paramAddr = project(input);
    auto* direct = resolve(paramAddr);
    auto* projected = resolve(project(local));
    auto* ambiguous = resolve(project(duplicate));
    auto* unresolved = resolve(project(unknown));
    auto* globalAddr = project(global);
    auto* directGlobal = resolve(globalAddr);
    IRInst* innerArgs[] = {local};
    auto* inner = b.emitIntrinsicInst(recordPtr, kIROp_ResolveVaryingInputRef, 1, innerArgs);
    auto* nested = resolve(inner);
    auto* nullable = resolve(b.emitElementAddress(nullptr, local, nullptr));
    b.emitReturn();
    resolveVaryingInputRef(module);
    auto* hoisted = nested->getOperand(0);
    auto* replayed = nullable->getOperand(0);
    auto* gep = projected->getOperand(0);
    auto* field = gep->getOperand(0);
    std::cout << "varying\t" << (input->getDataType() == recordPtr)
              << (direct->getOperand(0) == paramAddr) << (directGlobal->getOperand(0) == globalAddr)
              << (gep->getOp() == kIROp_GetElementPtr) << (gep->getOperand(1) == one)
              << (gep->getDataType() == ptr) << (field->getOp() == kIROp_FieldAddress)
              << (field->getDataType() == arrayPtr) << (field->getOperand(0) == global)
              << (field->getOperand(1) == key) << (hoisted->getOp() == kIROp_ResolveVaryingInputRef)
              << (hoisted->getParent() == root) << (hoisted->getOperand(0) == global)
              << (replayed->getOp() == kIROp_GetElementPtr) << (replayed->getOperand(0) == global)
              << (replayed->getOperand(1) == nullptr) << (replayed->getFullType() == nullptr)
              << (ambiguous->getOperand(0)->getOp() == kIROp_ResolveVaryingInputRef)
              << (unresolved->getOperand(0)->getOp() == kIROp_ResolveVaryingInputRef) << '\n';

    b.setInsertInto(root);
    auto* mesh = b.createFunc();
    IRInst* shape[] = {i, count};
    IRType* outputs[] = {
        b.getType(kIROp_VerticesType, 2, shape),
        b.getType(kIROp_IndicesType, 2, shape),
        b.getType(kIROp_PrimitivesType, 2, shape)};
    auto* nonParam = b.createGlobalParam(outputs[0]);
    auto* out = b.getType(kIROp_OutParamType, i);
    IRType* modes[] = {out, ptr, ptr};
    auto* consumer = b.createFunc();
    consumer->setFullType(b.getFuncType(3, modes, v));
    b.setInsertInto(mesh);
    b.emitBlock();
    IRParam* outputParams[] = {
        b.emitParam(outputs[0]),
        b.emitParam(outputs[1]),
        b.emitParam(outputs[2])};
    auto* ordinary = b.emitParam(ptr);
    IRInst* args[] = {outputParams[0], one};
    auto* ref = b.emitIntrinsicInst(recordPtr, kIROp_MeshOutputRef, 2, args);
    auto* path = project(ref);
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("mesh.slang"),
        String("a\nb\nc\nd\n"));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + 2 * n); };
    b.emitLoad(record, ref)->sourceLoc = loc(0);
    b.emitLoad(i, path)->sourceLoc = loc(1);
    b.emitLoad(i, ordinary);
    IRInst* read[] = {ordinary, path, path};
    IRInst* write[] = {path, ordinary, ordinary, path};
    b.emitCallInst(v, consumer, 3, read)->sourceLoc = loc(2);
    b.emitCallInst(v, consumer, 4, write)->sourceLoc = loc(3);
    b.emitCallInst(v, clone, 3, read);
    b.emitReturn();
    DiagnosticSink sink(&sources, nullptr);
    checkForMeshOutputReads(module, &sink);
    auto text = sink.outputBuffer.getUnownedSlice();
    std::cout << "reads\t" << sink.getErrorCount() << '\n';
    std::cout.write(text.begin(), std::streamsize(text.getLength()));
    legalizeMeshOutputTypes(module);
    IROp expected[] = {
        kIROp_VerticesDecoration,
        kIROp_IndicesDecoration,
        kIROp_PrimitivesDecoration};
    std::cout << "mesh\t";
    for (int n = 0; n < 3; ++n)
    {
        auto* p = outputParams[n];
        auto* d = p->getFirstDecoration();
        std::cout << (p->getDataType() == array)
                  << (d && d->getOp() == expected[n] && d->getOperand(0) == count)
                  << (outputs[n]->firstUse == nullptr);
    }
    std::cout << (nonParam->getDataType() == array) << (nonParam->getFirstDecoration() == nullptr)
              << '\n';
    return 0;
}

static int exerciseSwitch()
{
    RefPtr<Session> session = new Session();
    session->init();
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* one = b.getIntValue(i, 1);
        auto* gen = b.emitGeneric();
        b.setInsertInto(gen);
        auto* block = b.emitBlock();
        auto* x = b.emitParam(i);
        auto* y = b.emitParam(i);
        auto* first = b.emitAdd(i, x, one);
        auto* second = b.emitAdd(i, x, one);
        auto* other = b.emitAdd(i, y, one);
        auto* use = b.emitSub(i, first, other);
        auto* repeated = b.emitSub(i, second, other);
        auto* reverse = b.emitSub(i, other, second);
        auto* ret = b.emitReturn(repeated);
        bool changed = deduplicateGenericChildren(module);
        bool again = deduplicateGenericChildren(gen);
        int n = 0;
        for (auto child : block->getChildren())
            ++n;
        std::cout << "dedup\t" << changed << again << (ret->getOperand(0) == use)
                  << (use->getOperand(0) == first) << (use->getOperand(1) == other)
                  << (first->firstUse && first->firstUse->getUser() == reverse &&
                      first->firstUse->nextUse && first->firstUse->nextUse->getUser() == use &&
                      !first->firstUse->nextUse->nextUse)
                  << '\t' << n << '\n';
    }

    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("switch.slang"),
        String("target\n"));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    using Cap = Slang::CapabilityName;
    auto run = [&](Cap target, std::initializer_list<IRIntegerValue> cases, bool nested)
    {
        TargetRequest request(session->getBuiltinLinkage(), CodeGenTarget::SPIRV);
        request.setTargetCaps(CapabilitySet(target));
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* signature = b.getFuncType(0, nullptr, b.getVoidType());
        if (nested)
        {
            auto* g = b.emitGeneric();
            b.setInsertInto(g);
            b.emitBlock();
        }
        auto* f = b.createFunc();
        f->setFullType(signature);
        if (nested)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto* first = b.emitBlock();
        auto* stop = b.emitBlock();
        b.emitReturn();
        std::vector<IRInst*> args{stop};
        std::vector<IRBlock*> labels;
        for (auto c : cases)
        {
            b.setInsertInto(f);
            auto* block = b.emitBlock();
            b.emitReturn();
            labels.push_back(block);
            auto* literal = b.getIntValue(c > INT32_MAX ? b.getType(kIROp_Int64Type) : i, c);
            if (getIntVal(literal) != c)
                std::abort();
            args.push_back(literal);
            args.push_back(block);
        }
        b.setInsertInto(first);
        b.emitIntrinsicInst(nullptr, kIROp_TargetSwitch, UInt(args.size()), args.data())
            ->sourceLoc = view->getRange().begin;
        DiagnosticSink sink(&sources, nullptr);
        specializeTargetSwitch(&request, module, &sink);
        auto* term = first->getTerminator();
        int index = -1;
        if (term->getOp() == kIROp_UnconditionalBranch)
            for (size_t n = 0; n < labels.size(); ++n)
                if (term->getOperand(0) == labels[n])
                    index = int(n);
        int blocks = 0;
        for (auto block : f->getBlocks())
            ++blocks;
        std::cout << int(term->getOp()) << '\t' << index << '\t' << blocks << '\t'
                  << sink.getErrorCount() << '\n';
        auto text = sink.outputBuffer.getUnownedSlice();
        std::cout.write(text.begin(), std::streamsize(text.getLength()));
    };
    run(Cap::hlsl, {0, int(Cap::metal), int(Cap::hlsl)}, false);
    run(Cap::hlsl, {0x100000000ll + int(Cap::hlsl), 0}, true);
    run(Cap::glsl, {int(Cap::metal)}, false);
    run(Cap::metal, {int(Cap::glsl), 0, 0}, false);
    run(Cap::spirv_1_0, {int(Cap::spirv_1_5)}, false);
    run(Cap::spirv_1_0, {int(Cap::spirv_1_5), 0}, false);
    run(Cap::spirv_1_5, {int(Cap::spirv_1_0), int(Cap::spirv_1_5)}, true);
    // tests/language-feature/capability/specializeTargetSwitch.slang, WILL_ERROR2
    run(Cap::_GLSL_130, {int(Cap::_GLSL_150)}, false);
    run(Cap::_GLSL_130, {int(Cap::_GLSL_150), 0}, false);
    run(Cap::metal, {}, false);
    return 0;
}

static void showFunction(IRInst* func, SourceManager& sources)
{
    IRDumpOptions options;
    options.mode = IRDumpOptions::Mode::Detailed;
    options.flags = IRDumpOptions::Flag::SourceLocations;
    StringBuilder output;
    StringWriter writer(&output);
    dumpIR(func, options, &sources, &writer);
    std::cout.write(output.getBuffer(), output.getLength());
}

static int exerciseFunctions()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("functions.slang"),
        String("getStringHash(g)\nvar\nout\n"));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int offset)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + offset); };
    // tests/diagnostics/get-string-hash-non-literal.slang lowers a static string to a load.
    {
        auto module = IRModule::create(session);
        StringSlicePool pool(StringSlicePool::Style::Default);
        addGlobalHashedStringLiterals(pool, module);
        pool.add(toSlice("aaa"));
        pool.add(toSlice("b\0c"));
        pool.add(toSlice("aaa"));
        addGlobalHashedStringLiterals(pool, module);
        StringSlicePool output(StringSlicePool::Style::Default);
        output.add(toSlice("existing"));
        findGlobalHashedStringLiterals(module, output);
        for (auto s : output.getAdded())
        {
            std::cout.write(s.begin(), s.getLength());
            std::cout << '\n';
        }
        auto* table = module->_getOrCreateLinkingInfo()->getGlobalHashedStringLiterals();
        std::cout << (table->findDecoration<IRKeepAliveDecoration>() != nullptr) << '\n';
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* lit = b.getStringValue(toSlice("aaa"));
        auto* global = b.createGlobalParam(b.getPtrType(lit->getDataType()));
        auto* f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, b.getVoidType()));
        b.setInsertInto(f);
        b.emitBlock();
        auto hash = [&](IRInst* operand)
        { return b.emitIntrinsicInst(b.getUIntType(), kIROp_GetStringHash, 1, &operand); };
        auto* good = hash(lit);
        std::cout << checkGetStringHashInsts(module, nullptr) << '\n';
        auto* bad = hash(b.emitLoad(global));
        bad->sourceLoc = loc(0);
        hash(b.emitLoad(global))->sourceLoc = loc(17);
        b.emitReturn();
        List<IRGetStringHash*> hashes;
        findGetStringHashInsts(module, hashes);
        DiagnosticSink sink(&sources, nullptr);
        std::cout << hashes.getCount() << (hashes[0] == good) << (hashes[1] == bad) << '\t'
                  << checkGetStringHashInsts(module, nullptr) << '\t'
                  << checkGetStringHashInsts(module, &sink) << '\t' << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    }
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* out = b.getOutParamType(i);
        auto* f = b.createFunc();
        IRType* params[] = {out, i, out};
        f->setFullType(b.getFuncType(3, params, i));
        b.setInsertInto(f);
        b.emitBlock();
        b.emitParam(out)->sourceLoc = loc(21);
        auto* input = b.emitParam(i);
        auto* last = b.emitParam(out);
        auto* a = b.emitVar(i);
        a->sourceLoc = loc(17);
        auto* stored = b.emitVar(i);
        b.emitStore(stored, input);
        auto* read = b.emitVar(i);
        auto* value = b.emitLoad(read);
        b.emitStore(last, value);
        auto* returned = b.emitVar(i);
        auto* ret = b.emitLoad(returned);
        b.emitReturn(ret);
        initializeOutParameters(module, f);
        initializeLocalVariables(module, f);
        showFunction(f, sources);
    }
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* two = b.getIntValue(i, 2);
        auto* array = b.getArrayTypeBase(kIROp_ArrayType, i, two);
        auto* fn = b.createFunc();
        IRType* args[] = {i, nullptr};
        fn->setFullType(b.getFuncType(2, args, array));
        auto* caller = b.createFunc();
        caller->setFullType(b.getFuncType(0, nullptr, b.getVoidType()));
        b.setInsertInto(fn);
        b.emitBlock();
        auto* input = b.emitParam(i);
        b.emitParam(nullptr);
        b.emitReturn(b.emitMakeArrayFromElement(array, input));
        b.setInsertInto(fn);
        b.emitBlock();
        b.emitReturn(b.emitMakeArrayFromElement(array, two));
        b.setInsertInto(fn);
        b.emitBlock();
        b.emitReturn(nullptr);
        b.setInsertInto(caller);
        b.emitBlock();
        auto* dest = b.emitVar(array);
        IRInst* values[] = {two, nullptr};
        for (int j = 0; j < 2; ++j)
            b.emitStore(dest, b.emitCallInst(array, fn, 2, values));
        b.emitReturn();
        legalizeArrayReturnType(module);
        showFunction(fn, sources);
        showFunction(caller, sources);
    }
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* vec = b.getVectorType(b.getFloatType(), 4);
        auto* ptr = b.getPtrType(vec);
        auto* one = b.getIntValue(b.getIntType(), 1);
        auto* arr = b.getArrayTypeBase(kIROp_ArrayType, vec, b.getIntValue(b.getIntType(), 2));
        auto* input = b.createGlobalParam(ptr);
        auto* output = b.createGlobalParam(ptr);
        auto* other = b.createGlobalParam(ptr);
        auto* positions = b.createGlobalParam(b.getPtrType(arr));
        b.addDecoration(input, kIROp_GLPositionInputDecoration);
        b.addDecoration(output, kIROp_GLPositionOutputDecoration);
        b.addDecoration(positions, kIROp_GLPositionOutputDecoration);
        auto* f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, b.getVoidType()));
        b.setInsertInto(f);
        b.emitBlock();
        auto* read = b.emitLoad(input);
        b.emitStore(output, read);
        auto* copy = b.emitLoad(output);
        b.emitStore(other, copy);
        auto* indexed = b.emitElementAddress(ptr, positions, one);
        b.emitStore(indexed, copy);
        b.emitStore(other, b.emitLoad(indexed));
        b.emitReturn();
        invertYOfPositionOutput(module);
        rcpWOfPositionInput(module);
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseHlsl()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("barrier.slang"),
        String("export void exportedWrite(groupshared uint scratch)\nBarrier(0xdead,0x81)\n"));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + n); };

    // tests/workgraphs/diag-barrier-flags-invalid.slang and
    // tests/diagnostics/groupshared-param/hlsl-call-boundary.slang.
    {
        auto module = IRModule::create(session);
        auto* root = module->getModuleInst();
        IRBuilder b(module);
        b.setInsertInto(root);
        auto* i = b.getIntType();
        auto* ptr = b.getPtrType(i);
        auto* v = b.getVoidType();
        auto* group = b.getRateQualifiedType(b.getGroupSharedRate(), i);
        CapabilitySet caps(Slang::CapabilityName::hlsl);
        std::cout << getKnownBarrierMemoryTypeFlags() << '\t' << getKnownBarrierSemanticFlags()
                  << '\t';
        for (uint32_t n = 0; n < 256; ++n)
            std::cout << isValidBarrierMemoryTypeFlags(n) << isValidBarrierSemanticFlags(n);
        std::cout << '\n';
        auto barrier = [&](IROp op, IRInst* value, int offset)
        {
            auto* inst = b.emitIntrinsicInst(i, op, 1, &value);
            inst->sourceLoc = loc(offset);
        };
        barrier(kIROp_GetEnumBarrierMemoryTypeFlags, b.getIntValue(i, 0), 60);
        barrier(kIROp_GetEnumBarrierSemanticFlags, b.getIntValue(i, 0), 67);
        barrier(
            kIROp_GetEnumBarrierMemoryTypeFlags,
            b.getIntValue(b.getType(kIROp_Int64Type), 0x100000001ll),
            60);
        for (int k = 0; k < 4; ++k)
        {
            b.setInsertInto(root);
            auto* f = b.createFunc();
            IRType* params[] = {group};
            f->setFullType(b.getFuncType(1, params, v));
            b.addNameHintDecoration(f, toSlice("exportedWrite"));
            if (k == 0)
            {
                b.addDecoration(f, kIROp_NoRefInlineDecoration);
                b.addDecoration(f, kIROp_HLSLExportDecoration);
                f->findDecoration<IRHLSLExportDecoration>()->sourceLoc = loc(0);
            }
            if (k == 1)
                b.addDecoration(f, kIROp_NoRefInlineDecoration);
            if (k == 3)
                b.addTargetIntrinsicDecoration(f, caps, toSlice("native"));
            b.setInsertInto(f);
            b.emitBlock();
            auto* p = b.emitParam(group);
            p->sourceLoc = loc(43);
            b.addNameHintDecoration(p, toSlice("scratch"));
            if (k == 2)
                b.addDecoration(p, kIROp_HLSLMeshPayloadDecoration);
            if (k == 0)
            {
                auto* literal = b.getIntValue(i, 0xdead);
                auto* first = b.emitOutImplicitCast(i, literal);
                auto* second = b.emitInOutImplicitCast(i, first);
                std::cout << (getBarrierFlagValueInst(second) == literal)
                          << isBarrierFlagValueCast(second, i, i);
                barrier(kIROp_GetEnumBarrierMemoryTypeFlags, second, 60);
                std::cout << isBarrierFlagValueCast(second, i, i)
                          << isBarrierFlagValueCast(second, ptr, i)
                          << isBarrierFlagValueCast(second, i, ptr);
                b.emitAdd(i, second, first);
                std::cout << isBarrierFlagValueCast(second, i, i) << '\n';
                auto* mask = b.emitOutImplicitCast(i, b.getIntValue(i, 0x81));
                barrier(kIROp_GetEnumBarrierSemanticFlags, mask, 67);
            }
            b.emitReturn();
        }
        b.setInsertInto(root);
        auto* generic = b.emitGeneric();
        b.setInsertInto(generic);
        b.emitBlock();
        auto* inner = b.createFunc();
        inner->setFullType(b.getFuncType(0, nullptr, v));
        b.emitReturn(inner);
        b.setInsertInto(inner);
        b.emitBlock();
        auto* invalid = b.emitOutImplicitCast(i, b.getIntValue(i, 0x81));
        barrier(kIROp_GetEnumBarrierMemoryTypeFlags, invalid, 60);
        b.emitReturn();
        DiagnosticSink sink(&sources, nullptr);
        validateBarrierFlagsForHLSL(module, &sink);
        validateGroupSharedParamsForHLSL(module, caps, &sink);
        std::cout << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    }
    for (bool kernel : {false, true})
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* v = b.getVoidType();
        auto* one = b.getIntValue(i, 1);
        auto* borrow = b.getBorrowInParamType(i, AddressSpace::Generic);
        IRType* types[] = {borrow};
        auto* signature = b.getFuncType(1, types, v);
        auto* entry = b.createFunc();
        entry->setFullType(signature);
        if (kernel)
            b.addDecoration(entry, kIROp_CudaKernelDecoration);
        else
            b.addDecoration(
                entry,
                kIROp_EntryPointDecoration,
                one,
                b.getStringValue(toSlice("main")),
                b.getStringValue(toSlice("example")));
        b.addDecoration(entry, kIROp_NumThreadsDecoration, one, one, one);
        b.addDecoration(entry, kIROp_KeepAliveDecoration);
        b.addDecoration(entry, kIROp_PublicDecoration);
        b.addNameHintDecoration(entry, toSlice("main"));
        auto* idle = b.createFunc();
        idle->setFullType(signature);
        b.addDecoration(idle, kIROp_CudaKernelDecoration);
        auto* helper = b.createFunc();
        IRType* higher[] = {signature};
        helper->setFullType(b.getFuncType(1, higher, v));
        auto* caller = b.createFunc();
        caller->setFullType(b.getFuncType(0, nullptr, v));
        b.setInsertInto(entry);
        b.emitBlock();
        b.emitParam(borrow);
        b.emitReturn();
        b.setInsertInto(caller);
        b.emitBlock();
        IRInst* higherArgs[] = {entry};
        auto* indirect = b.emitCallInst(v, helper, 1, higherArgs);
        IRInst* values[] = {one};
        auto* valueCall = b.emitCallInst(v, entry, 1, values);
        IRInst* pointers[] = {b.emitVar(i)};
        auto* pointerCall = b.emitCallInst(v, entry, 1, pointers);
        auto* mismatched = b.emitCallInst(v, entry, 0, nullptr);
        b.emitReturn();
        fixEntryPointCallsites(module);
        auto* copy = valueCall->getOperand(0);
        int functions = 0;
        for (auto inst : module->getGlobalInsts())
            if (as<IRFunc>(inst))
                ++functions;
        std::cout << functions << (copy != entry) << (copy == pointerCall->getOperand(0))
                  << (copy == mismatched->getOperand(0)) << (indirect->getOperand(0) == helper)
                  << (indirect->getOperand(1) == entry)
                  << (pointerCall->getOperand(1) == pointers[0])
                  << (valueCall->getOperand(1)->getOp() == kIROp_Var)
                  << bool(entry->findDecoration<IRKeepAliveDecoration>()) << '\n';
        showFunction(copy, sources);
        showFunction(caller, sources);
    }
    for (bool nested : {false, true})
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* four = b.getIntValue(i, 4);
        IRInst* shape[] = {i, four, four, b.getIntValue(i, 1)};
        auto* matrix = b.getType(kIROp_MatrixType, 4, shape);
        auto* vec = b.getVectorType(i, 4);
        IRType* types[] = {vec, i};
        auto* signature = b.getFuncType(2, types, b.getVoidType());
        if (nested)
        {
            auto* generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
        }
        auto* f = b.createFunc();
        f->setFullType(signature);
        if (nested)
            b.emitReturn(f);
        b.setInsertInto(f);
        b.emitBlock();
        auto* source = b.emitParam(vec);
        auto* scalar = b.emitParam(i);
        auto* dest = b.emitVar(matrix);
        uint32_t rows[] = {2, 0, 2, 1};
        uint32_t cols[] = {3, 2, 1, 0};
        b.emitMatrixSwizzleStore(dest, source, 4, rows, cols);
        b.emitMatrixSwizzleStore(dest, scalar, 1, rows, cols);
        uint32_t scalarRows[] = {3, 3};
        b.emitMatrixSwizzleStore(dest, scalar, 2, scalarRows, cols);
        b.emitReturn();
        lowerMatrixSwizzleStores(module);
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseResources()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (auto op : {kIROp_ArrayType, kIROp_UnsizedArrayType})
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* zero = b.getIntValue(i, 0);
        auto* one = b.getIntValue(i, 1);
        auto* shape = b.getType(kIROp_TextureShape2DType);
        IRInst* args[] = {i, shape, zero, zero, zero, one, zero, zero, zero};
        auto* old = b.getType(kIROp_TextureType, 9, args);
        args[8] = one;
        auto* expected = b.getType(kIROp_TextureType, 9, args);
        auto* count = op == kIROp_ArrayType ? b.getIntValue(i, 4) : nullptr;
        auto* array = b.getArrayTypeBase(op, old, count);
        auto* expectedArray = b.getArrayTypeBase(op, expected, count);
        auto* param = b.createGlobalParam(array);
        // The decoration may be unsigned, but canonical texture format operands are signed.
        auto* format = b.getIntValue(b.getUIntType(), 1);
        b.addDecoration(param, kIROp_FormatDecoration, format);
        auto* plain = b.createGlobalParam(old);
        auto* ignored = b.createGlobalParam(expected);
        b.addDecoration(ignored, kIROp_FormatDecoration, zero);
        auto* same = b.createGlobalParam(expected);
        b.addDecoration(same, kIROp_FormatDecoration, one);
        auto* single = b.createGlobalParam(old);
        b.addDecoration(single, kIROp_FormatDecoration, format);
        auto* f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, b.getVoidType()));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* indices[] = {param, zero};
        auto* extract = b.emitIntrinsicInst(old, kIROp_GetElement, 2, indices);
        auto* var = b.emitVar(old);
        b.emitStore(var, extract);
        auto* loaded = b.emitLoad(old, var);
        auto* arrayVar = b.emitVar(array);
        b.emitStore(arrayVar, param);
        IRInst* ptrArgs[] = {arrayVar, zero};
        auto* address = b.emitIntrinsicInst(b.getPtrType(old), kIROp_GetElementPtr, 2, ptrArgs);
        auto* indirect = b.emitLoad(old, address);
        auto* unchanged = b.emitIntrinsicInst(old, kIROp_BitCast, 1, &indices[0]);
        b.emitReturn();
        resolveTextureFormat(module);
        std::cout << (param->getFullType() == expectedArray) << (single->getFullType() == expected)
                  << (plain->getFullType() == old) << (ignored->getFullType() == expected)
                  << (same->getFullType() == expected) << (extract->getFullType() == expected)
                  << (var->getFullType()->getOperand(0) == expected)
                  << (loaded->getFullType() == expected)
                  << (arrayVar->getFullType()->getOperand(0) == expectedArray)
                  << (address->getFullType()->getOperand(0) == expected)
                  << (indirect->getFullType() == expected) << (unchanged->getFullType() == old)
                  << '\n';
        showFunction(f, sources);
    }
    for (auto op : {kIROp_ConstantBufferType, kIROp_ParameterBlockType})
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto* i = b.getIntType();
        auto* layout = b.getDefaultBufferLayoutType();
        auto* element = b.getType(kIROp_HLSLStructuredBufferType, i);
        IRInst* groupArgs[] = {element, layout};
        auto arity = op == kIROp_ConstantBufferType ? 2 : 1;
        auto* group = b.getType(op, arity, groupArgs);
        auto* first = b.createGlobalParam(group);
        auto* second = b.createGlobalParam(group);
        auto* four = b.getIntValue(i, 4);
        IRInst* dims[] = {i, four, four, b.getIntValue(i, 1)};
        IRType* allowed[] =
            {i, b.getVectorType(i, 4), b.getType(kIROp_MatrixType, 4, dims), b.createStructType()};
        IRInst* params[4];
        for (int n = 0; n < 4; ++n)
        {
            groupArgs[0] = allowed[n];
            params[n] = b.createGlobalParam(b.getType(op, arity, groupArgs));
        }
        auto* f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, b.getVoidType()));
        b.setInsertInto(f);
        b.emitBlock();
        auto* a = b.emitLoad(element, first);
        auto* c = b.emitLoad(element, second);
        auto* d = b.emitLoad(element, first);
        b.emitReturn();
        wrapCBufferElementsForMetal(module);
        auto* updated = first->getFullType();
        auto* wrapper = updated->getOperand(0);
        auto* field = a->getOperand(0)->getOperand(1);
        std::cout << (updated == second->getFullType())
                  << (updated->getOperandCount() == arity &&
                      (arity == 1 || updated->getOperand(1) == layout))
                  << (updated->getOp() == op) << (wrapper->getOp() == kIROp_StructType)
                  << (a->getOperand(0) != d->getOperand(0))
                  << (c->getOperand(0)->getOperand(1) == field);
        for (int n = 0; n < 4; ++n)
            std::cout << (params[n]->getFullType()->getOperand(0) == allowed[n]);
        for (auto* inst : {wrapper, field})
        {
            auto hint = inst->findDecoration<IRNameHintDecoration>()->getName();
            std::cout << '\t';
            std::cout.write(hint.begin(), hint.getLength());
        }
        std::cout << '\n';
        showFunction(f, sources);
    }
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        IRInst* nullElement[] = {nullptr};
        auto* param = b.createGlobalParam(b.getType(kIROp_ParameterBlockType, 1, nullElement));
        wrapCBufferElementsForMetal(module);
        auto* wrapper = param->getFullType()->getOperand(0);
        auto* field = wrapper->getFirstChild();
        auto name = wrapper->findDecoration<IRNameHintDecoration>()->getName();
        std::cout.write(name.begin(), name.getLength());
        std::cout << (field->getOperandCount() == 2 && field->getOperand(1) == nullptr) << '\n';
    }
    return 0;
}

static int exerciseTestTools(int argc, char** argv)
{
    using Tool = TestToolUtil;
    using Api = RenderApiUtil;
    auto* exe = argv[2];
    for (auto fn : {Tool::getExeDirectoryPath, Tool::getDllDirectoryPath, Tool::getRootPath})
    {
        String path;
        auto status = fn(exe, path);
        std::cout << status << '\t' << path.getBuffer() << '\n';
    }
    RefPtr<Session> session = new Session();
    session->init();
    std::cout << Tool::setSessionDefaultPreludeFromExePath(exe, session.Ptr()) << '\n';
    for (auto language : {SLANG_SOURCE_LANGUAGE_CPP, SLANG_SOURCE_LANGUAGE_CUDA})
    {
        ComPtr<ISlangBlob> prelude;
        session->getLanguagePrelude(language, prelude.writeRef());
        std::cout << int(language) << '\t';
        std::cout.write(
            static_cast<const char*>(prelude->getBufferPointer()),
            prelude->getBufferSize());
    }
    SlangResult results[] = {
        SLANG_OK,
        SLANG_E_ABORT,
        SLANG_E_INTERNAL_FAIL,
        SLANG_FAIL,
        SLANG_E_NOT_AVAILABLE,
        SLANG_E_NOT_IMPLEMENTED,
        1};
    for (auto status : results)
        std::cout << int(Tool::getReturnCode(status));
    for (int i = 0; i <= 5; ++i)
        std::cout << Tool::isDone(Tool::getReturnCodeFromInt(i));
    std::cout << '\n' << Api::getAvailableApis() << '\n';
    for (int i = -1; i <= int(RenderApiType::CountOf); ++i)
    {
        auto type = RenderApiType(i);
        auto name = Api::getApiName(type);
        std::cout << i << '\t' << Api::calcHasApi(type) << '\t';
        if (name.getLength())
            std::cout.write(name.begin(), name.getLength());
        if (i >= 0 && i < int(RenderApiType::CountOf))
        {
            auto& info = Api::getInfo(type);
            std::cout << '\t' << info.names << '\t' << info.languageNames;
        }
        std::cout << '\n';
    }
    const char embedded[] = "file.slang\0junk";
    const char embeddedStem[] = "file.slang.6\0junk";
    String prefix(embedded, embedded + sizeof(embedded) - 1);
    String stemWithTail(embeddedStem, embeddedStem + sizeof(embeddedStem) - 1);
    std::cout << Tool::entryMatchesSubtest(prefix, "file.slang", "file.slang", 0)
              << Tool::entryMatchesSubtest("file.slang.6", "file.slang", stemWithTail, 6)
              << Tool::entryMatchesSubtest(String(), String(), String(), 0)
              << Tool::getSubtestIndex("file.slangabcde.6", prefix) << '\n';
    String file("tests/compute/foo.slang");
    for (int i = 3; i < argc; ++i)
    {
        UnownedStringSlice name(argv[i]);
        RenderApiFlags direct = 123, flags = 123;
        auto directStatus = Api::findApiFlagsByName(name, &direct);
        auto status = Api::parseApiFlags(name, 0x10000011, &flags);
        std::cout << int(Api::findApiTypeByName(name)) << '\t' << int(Api::findRenderApiType(name))
                  << '\t' << int(Api::findImplicitLanguageRenderApiType(name)) << '\t'
                  << directStatus << '\t' << direct << '\t' << status << '\t' << flags << '\t';
        const char* options[] = {"tool", argv[i]};
        std::cout << Tool::hasDeferredCoreModule(2, options) << '\t';
        String entry(argv[i]);
        std::cout << Tool::getSubtestIndex(entry, file) << '\t';
        List<String> none, select;
        select.add(entry);
        for (int index : {0, 6, 60})
        {
            StringBuilder stem;
            stem << file;
            if (index)
                stem << "." << index;
            std::cout << Tool::entryMatchesSubtest(entry, file, stem, index)
                      << Tool::isSubtestExcluded(select, none, file, stem, index)
                      << Tool::isSubtestExcluded(none, select, file, stem, index);
        }
        std::cout << '\n';
    }
    return 0;
}

static int exerciseEmitterBase()
{
    struct RecordingEmitter : SourceEmitterBase
    {
        IRInst* value = nullptr;
        int calls = 0;
        void handleRequiredCapabilitiesImpl(IRInst* inst) override
        {
            value = inst;
            ++calls;
        }
    } emitter;
    RefPtr<Session> session = new Session();
    session->init();
    auto module = IRModule::create(session);
    IRBuilder b(module);
    auto root = module->getModuleInst();
    b.setInsertInto(root);
    auto printType = [&](IRType* type) { std::cout << int(emitter.extractBaseType(type)) << ' '; };
    for (int i = 0; i < int(BaseType::CountOfPrimitives); ++i)
        printType(b.getBasicType(BaseType(i)));
    auto f = b.getFloatType();
    auto vec = b.getVectorType(f, 3);
    auto nested = b.getVectorType(b.getAttributedType(vec, 0, nullptr), 2);
    printType(nested);
    printType(b.getAttributedType(nested, 0, nullptr));
    printType(b.getArrayTypeBase(kIROp_ArrayType, vec, b.getIntValue(4)));
    printType(nullptr);
    auto param = b.createGlobalParam(f);
    auto plain = IRTypeLayout::Builder(&b).build();
    auto layout = IRVarLayout::Builder(&b, plain).build();
    std::cout << (emitter.getVarLayout(param) == nullptr);
    b.addLayoutDecoration(param, layout);
    std::cout << (emitter.getVarLayout(param) == layout);

    auto generic = [&](IRInst* result)
    {
        auto g = b.emitGeneric();
        b.setInsertInto(g);
        b.emitBlock();
        if (result)
            b.emitReturn(result);
        else
            b.emitUnreachable();
        b.setInsertInto(root);
        return g;
    };
    auto spec = [&](IRInst* base)
    { return as<IRSpecialize>(b.emitSpecializeInst(b.getTypeKind(), base, 0, nullptr)); };
    auto empty = b.emitGeneric();
    auto noReturn = generic(nullptr);
    auto nullReturn = b.emitGeneric();
    b.setInsertInto(nullReturn);
    b.emitBlock();
    b.emitReturn(nullptr);
    b.setInsertInto(root);
    auto inner = generic(param);
    auto outer = generic(inner);
    auto once = spec(outer);
    auto twice = spec(once);
    auto returnedSpec = spec(generic(twice));
    std::cout << (emitter.getSpecializedValue(spec(empty)) == empty)
              << (emitter.getSpecializedValue(spec(noReturn)) == noReturn)
              << (emitter.getSpecializedValue(spec(nullReturn)) == nullptr)
              << (emitter.getSpecializedValue(spec(param)) == param)
              << (emitter.getSpecializedValue(once) == inner)
              << (emitter.getSpecializedValue(twice) == param)
              << (emitter.getSpecializedValue(returnedSpec) == twice);
    auto recursive = b.emitGeneric();
    auto repeat = spec(generic(recursive));
    auto deep = spec(spec(repeat));
    b.setInsertInto(recursive);
    b.emitBlock();
    b.emitReturn(repeat);
    std::cout << (emitter.getSpecializedValue(deep) == repeat);
    for (IRInst* inst :
         {static_cast<IRInst*>(param),
          static_cast<IRInst*>(once),
          static_cast<IRInst*>(returnedSpec),
          static_cast<IRInst*>(nullptr)})
    {
        emitter.handleRequiredCapabilities(inst);
        std::cout << emitter.calls << (emitter.value == param) << (emitter.value == inner)
                  << (emitter.value == nullptr);
    }
    std::cout << '\n';
    return 0;
}

static int exerciseParameterRewrites()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    // Direct inout forwarding, immutable temps, unmarked temps, two scan
    // barriers, a non-load initializer, and a later block with copy-back.
    for (int mode = 0; mode < 8; ++mode)
    {
        auto module = IRModule::create(session);
        auto root = module->getModuleInst();
        IRBuilder b(module);
        b.setInsertInto(root);
        auto i = b.getIntType();
        auto v = b.getVoidType();
        IRType* args[] = {b.getPtrType(i)};
        auto callee = b.createFunc();
        callee->setFullType(b.getFuncType(1, args, v));
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(1, args, i));
        b.addDecoration(f, kIROp_KeepAliveDecoration);
        b.setInsertInto(f);
        b.emitBlock();
        auto p = b.emitParam(args[0]);
        auto tmp = b.emitVar(i);
        if (mode != 2)
            b.addDecoration(
                tmp,
                mode == 1 ? kIROp_TempCallArgImmutableVarDecoration
                          : kIROp_TempCallArgVarDecoration);
        if (mode == 3)
            b.emitVar(i);
        if (mode == 4)
        {
            IRInst* params[] = {p};
            b.emitCallInst(v, callee, 1, params);
        }
        if (mode == 5)
            b.emitStore(tmp, b.getIntValue(1));
        if (mode == 7)
            b.emitStore(tmp, nullptr);
        b.emitStore(tmp, b.emitLoad(p));
        IRInst* params[] = {tmp};
        b.emitCallInst(v, callee, 1, params);
        if (mode == 6)
        {
            auto next = b.createBlock();
            b.emitBranch(next);
            next->insertAtEnd(f);
            b.setInsertInto(next);
        }
        b.emitStore(p, b.emitLoad(tmp));
        b.emitStore(p, b.getIntValue(2));
        b.emitReturn(b.emitLoad(tmp));
        undoParameterCopy(module);
        showFunction(f, sources);
    }

    for (int mode = 0; mode < 6; ++mode)
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        auto root = module->getModuleInst();
        b.setInsertInto(root);
        auto kind = b.getTypeKind();
        auto i = b.getIntType();
        auto g = b.emitGeneric();
        b.setInsertInto(g);
        b.emitBlock();
        auto a = (IRType*)b.emitParam(kind);
        auto unused = (IRType*)b.emitParam(kind);
        auto c = (IRType*)b.emitParam(kind);
        IRType* result;
        if (mode == 4)
            result = b.getFuncType(0, nullptr, i);
        else if (mode == 1)
            result = b.createClassType();
        else
            result = b.createStructType();
        if (mode == 1 || mode == 5)
        {
            b.createStructField(result, b.createStructKey(), a);
            b.createStructField(result, b.createStructKey(), c);
            if (mode == 5)
                b.createStructField(result, b.createStructKey(), unused);
        }
        if (mode == 3)
            b.addTargetIntrinsicDecoration(result, CapabilitySet(), toSlice("native"));
        b.emitReturn(result);
        b.setInsertInto(root);
        IRInst* args[] = {i, b.getBoolType(), b.getFloatType()};
        auto spec = b.emitSpecializeInst(kind, g, 3, args);
        b.addDecoration(spec, kIROp_KeepAliveDecoration);
        auto user = b.createGlobalParam((IRType*)spec);
        if (mode == 2)
            b.createWitnessTable(b.createInterfaceType(0, nullptr), (IRType*)spec);
        auto later = b.emitGeneric();
        b.setInsertInto(later);
        b.emitBlock();
        if (mode < 3)
            b.emitParam(kind);
        auto marker = b.createStructType();
        b.emitReturn(marker);
        bool changed = removeUnusedGenericParam(module);
        IRInst* live = user->getFullType();
        int params = 0;
        for (auto child : root->getChildren())
            if (child == g)
                for (auto p : g->getParams())
                    ++params;
        std::cout << changed << (result->getParent() == root) << params
                  << (marker->getParent() == root) << (live == result) << (live == spec)
                  << bool(live->findDecoration<IRKeepAliveDecoration>());
        if (auto s = as<IRSpecialize>(live))
        {
            std::cout << s->getArgCount();
            for (UInt n = 0; n < s->getArgCount(); ++n)
                for (int j = 0; j < 3; ++j)
                    if (s->getArg(n) == args[j])
                        std::cout << j;
        }
        std::cout << '\n';
    }
    return 0;
}

static int exerciseEnumAndLogicalCopies()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    // tests/language-feature/interfaces/enum-bool-switch.slang builds case
    // constants before the underlying boolean tag is exposed.
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        auto root = module->getModuleInst();
        b.setInsertInto(root);
        auto i = b.getIntType();
        auto e = b.createEnumType(b.getBoolType());
        auto zero = b.getIntValue(e, 0);
        auto one = b.getIntValue(e, 1);
        auto negative = b.getIntValue(e, -3);
        auto off = b.getBoolValue(false);
        auto on = b.getBoolValue(true);
        auto f = b.createFunc();
        IRType* params[] = {e};
        f->setFullType(b.getFuncType(1, params, i));
        b.setInsertInto(f);
        b.emitBlock();
        auto value = b.emitParam(e);
        auto lhs = b.createBlock();
        auto rhs = b.createBlock();
        auto end = b.createBlock();
        IRInst* cases[] = {zero, lhs, one, rhs};
        auto sw = b.emitSwitch(value, end, end, 4, cases);
        for (auto block : {lhs, rhs, end})
            block->insertAtEnd(f);
        b.setInsertInto(lhs);
        b.emitReturn(b.getIntValue(10));
        b.setInsertInto(rhs);
        b.emitReturn(b.getIntValue(20));
        b.setInsertInto(end);
        IRInst* alternatives[] = {on, negative, zero};
        auto select = b.emitIntrinsicInst(e, kIROp_Select, 3, alternatives);
        IRInst* inputs[] = {select};
        auto converted = b.emitIntrinsicInst(i, kIROp_CastEnumToInt, 1, inputs);
        b.emitReturn(converted);
        lowerEnumType(module, nullptr);
        std::cout << (sw->getOperand(3) == off) << (sw->getOperand(5) == on)
                  << (value->getFullType() == b.getBoolType()) << (select->getOperand(1) == on);
        int remaining = 0;
        for (auto child : root->getChildren())
            if (child->getOp() == kIROp_IntLit && child->getFullType() == b.getBoolType())
                ++remaining;
        std::cout << remaining << '\n';
        showFunction(f, sources);
    }
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto integer = b.getIntType();
        auto src = b.createEnumType(integer);
        auto dst = b.createEnumType(b.getUIntType());
        IRAttr* attrs[] = {b.getAttr(kIROp_NoDiffAttr), nullptr};
        auto wrapped = b.getAttributedType(dst, 2, attrs);
        auto qualified = b.getRateQualifiedType(b.getConstExprRate(), src);
        auto f = b.createFunc();
        IRType* params[] = {integer, qualified};
        f->setFullType(b.getFuncType(2, params, wrapped));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* a = b.emitParam(integer);
        IRInst* p = b.emitParam(qualified);
        auto first = b.emitIntrinsicInst(src, kIROp_CastIntToEnum, 1, &a);
        auto second = b.emitIntrinsicInst(integer, kIROp_CastEnumToInt, 1, &p);
        auto sum = b.emitAdd(integer, first, second);
        auto last = b.emitIntrinsicInst(wrapped, kIROp_EnumCast, 1, &sum);
        b.emitReturn(last);
        lowerEnumType(module, nullptr);
        std::cout << (p->getRate() == b.getConstExprRate()) << (p->getDataType() == integer)
                  << '\n';
        showFunction(f, sources);
    }
    // The last member follows the large array as in tests/spirv/copy-logical-loop.slang.
    for (int length : {0, 2, 16, 17, 18, 64, -1})
    {
        auto module = IRModule::create(session);
        IRBuilder b(module);
        b.setInsertInto(module->getModuleInst());
        auto i = b.getIntType();
        IRInst* count;
        if (length < 0)
            count = b.createGlobalParam(i);
        else
            count = b.getIntValue(length);
        auto record = [&](IRType* type)
        {
            auto result = b.createStructType();
            auto array = b.getArrayTypeBase(kIROp_ArrayType, type, count);
            if (length == 18)
                array = b.getArrayTypeBase(kIROp_ArrayType, array, count);
            b.createStructField(result, b.createStructKey(), array);
            b.createStructField(result, b.createStructKey(), i);
            return result;
        };
        auto srcType = record(i);
        auto dstType = record(b.getFloatType());
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, b.getVoidType()));
        b.setInsertInto(f);
        b.emitBlock();
        auto from = b.emitVar(srcType);
        auto to = b.emitVar(dstType);
        b.emitCopyLogical(to, from, nullptr);
        if (length == 17)
            b.emitCopyLogical(from, to, nullptr);
        b.emitReturn();
        lowerCopyLogical(module);
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseRayLocations()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto module = IRModule::create(session);
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("ray.slang"),
        String("unknown\ndynamic\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    DiagnosticSink sink(&sources, nullptr);
    for (int op = 0; op <= kIROpCount; ++op)
        if (isRayTracingLocationOperand(IROp(op)))
            std::cout << op << ' ';
    std::cout << '\n';
    IRBuilder b(module);
    b.setInsertInto(module->getModuleInst());
    auto i = b.getIntType();
    auto v = b.getVoidType();
    auto zero = b.getIntValue(0);
    auto one = b.getIntValue(1);
    auto missing = b.getIntValue(7);
    missing->sourceLoc = view->getRange().begin;
    auto global = [&](IROp role, IRInst* index)
    {
        auto object = b.createGlobalParam(i);
        b.addDecoration(object, role, index);
        return object;
    };
    // tests/glsl-intrinsic/raytracing/ray-location-multiple-operands.slang
    global(kIROp_VulkanRayPayloadDecoration, zero);
    auto p0 = global(kIROp_VulkanRayPayloadDecoration, zero);
    auto p1 = b.createGlobalVar(i);
    b.addDecoration(p1, kIROp_VulkanRayPayloadInDecoration, one);
    auto attribute = global(kIROp_VulkanHitObjectAttributesDecoration, zero);
    global(kIROp_VulkanHitAttributesDecoration, missing);
    auto wide = b.getIntValue(b.getUInt64Type(), 0x100000001ll);
    auto c0 = global(kIROp_VulkanCallablePayloadDecoration, zero);
    auto c1 = global(kIROp_VulkanCallablePayloadInDecoration, one);
    global(kIROp_VulkanCallablePayloadDecoration, b.getIntValue(-1));
    auto f = b.createFunc();
    IRType* params[] = {i};
    f->setFullType(b.getFuncType(1, params, v));
    b.setInsertInto(f);
    auto block = b.emitBlock();
    auto dynamic = b.emitParam(i);
    dynamic->sourceLoc = SourceLoc::fromRaw(view->getRange().begin.getRaw() + 8);
    auto assembly = b.emitSPIRVAsm(v);
    b.setInsertInto(assembly);
    auto opcode = b.emitSPIRVAsmOperandLiteral(zero);
    List<IRInst*> args;
    args.add(b.emitSPIRVAsmOperandRayPayloadFromLocation(zero));
    args.add(b.emitSPIRVAsmOperandRayPayloadFromLocation(one));
    args.add(b.emitSPIRVAsmOperandRayAttributeFromLocation(zero));
    args.add(b.emitSPIRVAsmOperandRayCallableFromLocation(zero));
    args.add(b.emitSPIRVAsmOperandRayCallableFromLocation(wide));
    args.add(b.emitSPIRVAsmOperandRayAttributeFromLocation(missing));
    args.add(b.emitSPIRVAsmOperandRayCallableFromLocation(dynamic));
    args.add(args[0]);
    auto inst = b.emitSPIRVAsmInst(opcode, args);
    b.setInsertInto(block);
    b.emitReturn();
    replaceLocationIntrinsicsWithRaytracingObject(module, &sink);
    replaceLocationIntrinsicsWithRaytracingObject(module, &sink);
    IRInst* expected[] = {p0, p1, attribute, c0, c1, zero, zero, p0};
    for (auto child : assembly->getChildren())
        if (isRayTracingLocationOperand(child->getOp()))
            return 1;
    for (int n = 0; n < 8; ++n)
    {
        auto value = inst->getOperand(n + 1);
        std::cout << (value->getOp() == kIROp_SPIRVAsmOperandInst)
                  << (value->getOperand(0) == expected[n])
                  << (value->getFullType() == expected[n]->getFullType());
    }
    std::cout << (inst->getOperand(1) == inst->getOperand(8)) << ' ' << sink.getErrorCount()
              << '\n';
    std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    return 0;
}

static int exerciseNativeCalls()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto linkage = session->getBuiltinLinkage();
    RefPtr<Module> program = new Module(linkage);
    TargetRequest request(linkage, CodeGenTarget::CPPSource);
    TargetProgram target(program, &request);
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("native.slang"),
        String("bad import\nbad export\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    DiagnosticSink sink(&sources, nullptr);
    auto module = IRModule::create(session);
    auto root = module->getModuleInst();
    IRBuilder b(module);
    b.setInsertInto(root);
    auto integer = b.getIntType();
    auto floating = b.getFloatType();
    auto string = b.getStringType();
    auto com = b.createInterfaceType(0, nullptr);
    b.addDecoration(com, kIROp_ComInterfaceDecoration);
    auto plain = b.createInterfaceType(0, nullptr);
    auto object = b.createClassType();
    auto array = b.getArrayTypeBase(kIROp_ArrayType, integer, b.getIntValue(4));
    auto unsized = b.getArrayTypeBase(kIROp_UnsizedArrayType, integer, nullptr);
    auto node = [&](IRType* last)
    {
        auto structure = b.createStructType();
        b.createStructField(structure, b.createStructKey(), b.getPtrType(structure));
        b.createStructField(structure, b.createStructKey(), last);
        return structure;
    };
    auto supported = node(array);
    auto managed = node(string);
    auto make = [&](IRType* result, std::initializer_list<IRType*> args)
    {
        auto func = b.createFunc();
        List<IRType*> types;
        for (auto t : args)
            types.add(t);
        func->setFullType(b.getFuncType(types.getCount(), types.getBuffer(), result));
        return func;
    };
    // tests/cpu-program/dll-import-plain-data-signature.slang and
    // tests/diagnostics/dll-signature-managed-types.slang
    NativeCallMarshallingContext marshal;
    marshal.diagnosticSink = &sink;
    auto valid = make(
        supported,
        {string,
         b.getPtrType(supported),
         b.getOutParamType(integer),
         b.getNativeStringType(),
         b.getTupleType(integer, floating),
         array,
         com,
         b.getComPtrType(com),
         b.getNativePtrType(com)});
    auto method = make(integer, {object, integer});
    std::cout << marshal.isFunctionSignatureValidForNativeCall(valid)
              << marshal.isComMethodSignatureValidForNativeCall(method);
    auto nativeArray = marshal.getNativeType(b, array);
    std::cout << ' ' << int(nativeArray->getOp()) << ' ' << nativeArray->getOperandCount() << '\n';
    auto badImport = make(string, {plain, b.getOutParamType(string), unsized});
    auto badExport = make(object, {managed, b.getPtrType(string), b.getTupleType(integer, com)});
    badImport->sourceLoc = view->getRange().begin;
    badExport->sourceLoc = SourceLoc::fromRaw(view->getRange().begin.getRaw() + 11);
    b.addNameHintDecoration(badImport, toSlice("badImport"));
    b.addNameHintDecoration(badExport, toSlice("badExport"));
    b.addDllImportDecoration(badImport, toSlice("lib"), toSlice("bad"));
    b.addDllExportDecoration(badExport, toSlice("bad"));
    auto local = make(integer, {integer, floating});
    auto remote = make(integer, {string, integer});
    auto again = make(integer, {integer});
    b.addDllImportDecoration(local, toSlice(""), toSlice("local"));
    b.addDllImportDecoration(remote, toSlice("lib"), toSlice("remote"));
    b.addDllImportDecoration(again, toSlice("other"), toSlice("again"));
    auto original = make(integer, {string, integer});
    b.addDecoration(original, kIROp_PublicDecoration);
    b.addDecoration(original, kIROp_KeepAliveDecoration);
    b.addDllExportDecoration(original, toSlice("exported"));
    auto transfer = make(com, {com});
    b.addDllExportDecoration(transfer, toSlice("transfer"));
    generateDllImportFuncs(module, &target, &sink);
    generateDllExportFuncs(module, &sink);
    std::cout << sink.getErrorCount() << ' ' << (badImport->getFirstBlock() == nullptr)
              << bool(badExport->findDecoration<IRDllExportDecoration>())
              << !original->findDecoration<IRPublicDecoration>()
              << !original->findDecoration<IRKeepAliveDecoration>() << '\n';
    std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    int loaders = 0;
    for (auto global : root->getChildren())
    {
        if (auto f = as<IRFunc>(global))
        {
            if (f->findDecoration<IRTargetIntrinsicDecoration>())
                ++loaders;
            if (f->getFirstBlock())
                showFunction(f, sources);
        }
        if (global->getOp() == kIROp_GlobalVar)
            showFunction(global, sources);
    }
    std::cout << "loaders " << loaders << '\n';
    b.setInsertInto(root);
    auto result = make(b.getResultType(integer, floating), {integer});
    showFunction(marshal.generateDLLExportWrapperFunc(b, result), sources);
    b.setInsertInto(root);
    auto managedCall = make(com, {com, b.getOutParamType(com), string});
    auto native = marshal.getNativeFuncType(b, managedCall->getDataType());
    auto callee = b.createFunc();
    callee->setFullType(native);
    auto caller = make(b.getComPtrType(com), {com, b.getOutParamType(com), string});
    b.setInsertInto(caller);
    b.emitBlock();
    IRInst* args[] = {b.emitParam(com), b.emitParam(b.getOutParamType(com)), b.emitParam(string)};
    auto value = marshal.marshalNativeCall(b, managedCall->getDataType(), native, callee, 3, args);
    b.emitReturn(value);
    showFunction(caller, sources);
    return 0;
}

static int exerciseComInterfaces()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (auto style : {ArtifactStyle::Host, ArtifactStyle::Kernel})
    {
        auto module = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(module);
        auto root = module->getModuleInst();
        b.setInsertInto(root);
        auto i = b.getIntType();
        auto str = b.getStringType();
        IRType* params[] = {i, str};
        auto signature = b.getFuncType(2, params, i);
        auto single = b.getFuncType(1, params, i);
        auto bad = b.getFuncType(1, params, str);
        auto method = b.createStructKey();
        auto same = b.createStructKey();
        auto rejected = b.createStructKey();
        auto absent = b.createStructKey();
        IRInst* requirements[] = {
            b.createInterfaceRequirementEntry(same, single),
            b.createInterfaceRequirementEntry(rejected, bad),
            b.createInterfaceRequirementEntry(method, signature)};
        auto iface = b.createInterfaceType(3, requirements);
        b.addDecoration(iface, kIROp_ComInterfaceDecoration);
        auto type = b.createClassType();
        auto table = b.createWitnessTable(iface, type);
        auto make = [&](IRType* ty)
        {
            auto f = b.createFunc();
            f->setFullType(ty);
            return f;
        };
        auto impl = make(signature);
        auto keep = make(single);
        auto invalid = make(bad);
        b.addNameHintDecoration(invalid, toSlice("invalid"));
        auto rewrapped = b.createWitnessTableEntry(table, method, impl);
        auto unchanged = b.createWitnessTableEntry(table, same, keep);
        auto skip = b.createWitnessTableEntry(table, absent, invalid);
        auto reject = b.createWitnessTableEntry(table, rejected, invalid);
        auto global = b.createGlobalParam(iface);
        auto pointer = b.createGlobalParam(b.getPtrType(iface));
        auto nativePtr = b.getNativePtrType(iface);
        auto managedPtr = b.getComPtrType(iface);
        auto rtti = b.getType(kIROp_RTTIPointerType, iface);
        auto other = b.createInterfaceType(0, nullptr);
        auto untouched = b.createGlobalParam(other);
        auto ordinaryTable = b.createWitnessTable(other, type);
        auto caller = make(signature);
        b.setInsertInto(caller);
        b.emitBlock();
        IRInst* args[] = {b.emitParam(i), b.emitParam(str)};
        auto direct = b.emitLookupInterfaceMethodInst(signature, table, method);
        auto parent = b.emitLookupInterfaceMethodInst(table->getFullType(), table, absent);
        auto nested = b.emitLookupInterfaceMethodInst(signature, parent, method);
        auto ordinary = b.emitLookupInterfaceMethodInst(signature, ordinaryTable, method);
        auto regularCall = b.emitCallInst(i, ordinary, 2, args);
        IRInst* nullable[] = {nullptr, args[1]};
        auto x = b.emitCallInst(i, direct, 2, nullable);
        auto y = b.emitCallInst(i, nested, 2, args);
        auto sum = b.emitAdd(i, x, y);
        b.emitReturn(sum);
        lowerComInterfaces(module, style, &sink);
        std::cout << sink.getErrorCount() << ' ' << (rewrapped->getOperand(1) != impl)
                  << (unchanged->getOperand(1) == keep) << (skip->getOperand(1) == invalid)
                  << (reject->getOperand(1) == invalid)
                  << (type->findDecoration<IRCOMWitnessDecoration>()->getOperand(0) == table)
                  << (requirements[2]->getOperand(1) == direct->getFullType())
                  << (requirements[0]->getOperand(1) == single)
                  << (sum->getOperand(0)->getOperand(0) == sum->getOperand(1)->getOperand(0))
                  << (sum->getOperand(0)->getOperand(0)->getOperand(0) == table)
                  << (global->getFullType() ==
                      (style == ArtifactStyle::Host ? (IRType*)managedPtr : (IRType*)nativePtr))
                  << (pointer->getFullType()->getOperand(0) == global->getFullType())
                  << (table->getConformanceType() == iface) << (nativePtr->getOperand(0) == iface)
                  << (managedPtr->getOperand(0) == iface) << (rtti->getOperand(0) == iface)
                  << (untouched->getFullType() == other)
                  << (regularCall->getOperand(0) == ordinary)
                  << (ordinary->getFullType() == signature)
                  << (sum->getOperand(0)->getOperand(1) == nullptr) << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(caller, sources);
        showFunction(rewrapped->getOperand(1), sources);
    }
    return 0;
}

static int exerciseBitExpand()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto accessor = [&](IROp base, IROp field, int width, int offset)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto backing = b.getType(base);
        auto ty = b.getType(field);
        auto record = b.createStructType();
        auto key = b.createStructKey();
        b.createStructField(record, key, backing);
        auto make = [&](IRType* result, UInt count, IRType** params)
        {
            auto func = b.createFunc();
            func->setFullType(b.getFuncType(count, params, result));
            auto w = b.getIntValue(b.getIntType(), width);
            auto o = b.getIntValue(b.getIntType(), offset);
            if (base == kIROp_Int16Type)
            {
                w = b.getType(kIROp_AttributedType, w);
                o = b.getType(kIROp_AttributedType, o);
            }
            b.addDecoration(func, kIROp_BitFieldAccessorDecoration, key, w, o);
            return func;
        };
        IRType* getterArgs[] = {record};
        IRType* setterArgs[] = {b.getPtrType(record), ty};
        auto getter = make(ty, 1, getterArgs);
        auto setter = make(b.getVoidType(), 2, setterArgs);
        synthesizeBitFieldAccessors(m);
        showFunction(getter, sources);
        showFunction(setter, sources);
    };
    accessor(kIROp_UIntType, kIROp_IntType, 9, 5);
    accessor(kIROp_Int16Type, kIROp_UInt8Type, 6, 10);
    accessor(kIROp_UInt64Type, kIROp_UInt64Type, 64, 0);
    accessor(kIROp_Int8Type, kIROp_Int8Type, 0, 4);
    accessor(kIROp_UIntType, kIROp_UIntType, 0, 0);
    accessor(kIROp_UIntPtrType, kIROp_IntPtrType, 6, 3);
    for (bool existing : {false, true})
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto kind = b.getTypeKind();
        auto i = b.getIntType();
        auto pack = b.createGlobalParam(kind);
        auto each = b.emitEachInst(kind, pack);
        IRInst* items[] = {each, i, each};
        auto pattern = b.getType(kIROp_TupleType, 3, items);
        b.addNameHintDecoration(pattern, toSlice("pair"));
        IRInst* captures[] = {pack, i};
        IRInst* owner = nullptr;
        if (existing)
        {
            owner = b.emitExpandInst(kind, 2, captures);
            b.setInsertInto(owner);
            b.emitBlock();
            b.emitParam(i);
            auto value = b.emitIntrinsicInst(pattern, kIROp_MakeTuple, 3, items);
            b.emitYield(value);
        }
        else
        {
            auto expand = b.getExpandTypeOrVal(kind, pattern, ArrayView<IRInst*>(captures, 2));
            owner = b.createGlobalParam(expand);
        }
        lowerExpandType(m);
        auto expanded = existing ? owner : (IRInst*)owner->getFullType();
        std::cout << (expanded->getOp() == kIROp_Expand) << (expanded->getOperand(0) == pack)
                  << (expanded->getOperand(1) == i) << '\n';
        showFunction(expanded, sources);
    }
    return 0;
}

static int exerciseConditionalAndErrors()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("conditional.slang"),
        String("type\nmake\nget\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + n); };
    for (int mode = 0; mode < 6; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto flag = b.getBoolValue(true);
        IRInst* test = flag;
        if (mode == 1 || mode == 3)
            test = b.getBoolValue(false);
        if (mode == 2)
            test = b.getIntValue(-1);
        if (mode == 4)
            test = b.createGlobalParam(b.getBoolType());
        if (mode == 5)
            test = b.getIntValue(0);
        IRInst* args[] = {i, test};
        auto inner = b.getType(kIROp_ConditionalType, 2, args);
        inner->sourceLoc = loc(0);
        IRInst* outerArgs[] = {inner, flag};
        auto outer = b.getType(kIROp_ConditionalType, 2, outerArgs);
        auto global = b.createGlobalParam(outer);
        auto f = b.createFunc();
        IRType* types[] = {i, inner};
        f->setFullType(b.getFuncType(2, types, i));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* input = b.emitParam(i);
        IRInst* param = b.emitParam(inner);
        auto make = b.emitIntrinsicInst(inner, kIROp_MakeConditionalValue, 1, &input);
        make->sourceLoc = loc(5);
        auto get = b.emitIntrinsicInst(i, kIROp_GetConditionalValue, 1, &make);
        get->sourceLoc = loc(10);
        auto fromParam =
            b.emitIntrinsicInst(mode == 5 ? nullptr : i, kIROp_GetConditionalValue, 1, &param);
        auto sum = b.emitAdd(i, get, fromParam);
        b.emitReturn(sum);
        if (mode >= 3)
            f->insertBefore(inner);
        lowerConditionalType(m, &sink);
        std::cout << sink.getErrorCount() << ' ' << (global->getFullType() == param->getFullType())
                  << (global->getFullType() == i) << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(f, sources);
    }
    for (int mode = 0; mode < 3; ++mode)
    {
        const bool bound = mode != 0;
        const bool nullable = mode == 2;
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto v = b.getVoidType();
        auto error = b.getUIntType();
        IRInst* errors[] = {error};
        auto attr = b.getAttr(kIROp_FuncThrowTypeAttr, 1, errors);
        IRType* params[] = {i};
        auto sig = b.getFuncType(1, params, i, attr);
        auto callee = b.createFunc();
        callee->setFullType(sig);
        auto caller = b.createFunc();
        caller->setFullType(bound ? sig : b.getFuncType(1, params, i));
        b.setInsertInto(callee);
        b.emitBlock();
        auto param = b.emitParam(i);
        b.emitReturn(nullable ? nullptr : param);
        b.setInsertInto(caller);
        b.emitBlock();
        IRInst* args[] = {b.emitParam(i)};
        auto success = b.createBlock();
        auto failure = b.createBlock();
        auto call = b.emitTryCallInst(v, success, failure, callee, 1, args);
        b.addNameHintDecoration(call, toSlice("attempt"));
        b.insertBlock(success);
        b.emitReturn(b.emitParam(i));
        b.insertBlock(failure);
        if (bound)
        {
            auto err = b.emitParam(error);
            b.emitThrow(nullable ? nullptr : err);
        }
        else
            b.emitReturn(b.getIntValue(-1));
        lowerErrorHandling(m, &sink);
        std::cout << sink.getErrorCount() << ' ' << (callee->getFullType() == caller->getFullType())
                  << '\n';
        showFunction(callee, sources);
        showFunction(caller, sources);
    }
    return 0;
}

static int exerciseResourceHeap()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    using Kind = LayoutResourceKind;
    for (int mode = 0; mode < 3; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        TargetRequest request(linkage, CodeGenTarget::SPIRV);
        TargetProgram target(program, &request);
        if (mode == 2)
        {
            auto layout = target.getOrCreateLayout(&sink);
            if (!layout)
                return 1;
            layout->bindlessSpaceIndex = 13;
        }
        request.setTargetCaps(
            CapabilitySet(mode == 2 ? Slang::CapabilityName::spirv : Slang::CapabilityName::hlsl));
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto u = b.getUIntType();
        auto array = b.getType(kIROp_UnsizedArrayType, u);
        IRInst* heaps[2] = {};
        IRInst* bindings[] = {b.getIntValue(0), b.getIntValue(23)};
        if (mode)
            for (int n = 0; n < 2; ++n)
                heaps[n] =
                    b.emitIntrinsicInst(array, kIROp_GetDynamicResourceHeap, 1, &bindings[n]);
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, u));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* reads[2] = {};
        if (mode)
            for (int n = 0; n < 2; ++n)
            {
                IRInst* args[] = {heaps[n], bindings[0]};
                reads[n] = b.emitIntrinsicInst(u, kIROp_GetElement, 2, args);
            }
        b.emitReturn(mode ? b.emitAdd(u, reads[0], reads[1]) : b.getIntValue(u, 0));
        lowerDynamicResourceHeap(m, &target, &sink);
        std::cout << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        if (mode)
            for (int n = 0; n < 2; ++n)
            {
                auto value = reads[n]->getOperand(0);
                std::cout << (value == heaps[n]) << (value->getFullType() == array);
                if (auto layout = findVarLayout(value))
                {
                    auto size = layout->getTypeLayout()->findSizeAttr(Kind::DescriptorTableSlot);
                    std::cout << (value->getOp() == kIROp_GlobalParam)
                              << (value->findDecoration<IRNameHintDecoration>()->getName() ==
                                  toSlice("__slang_resource_heap"))
                              << size->getSize().isInfinite() << ' '
                              << layout->findOffsetAttr(Kind::RegisterSpace)->getOffset() << ' '
                              << layout->findOffsetAttr(Kind::DescriptorTableSlot)->getOffset();
                }
                std::cout << '\n';
            }
    }
    auto m = IRModule::create(session);
    IRBuilder b(m);
    b.setInsertInto(m->getModuleInst());
    auto u = b.getUIntType();
    auto res = b.getType(kIROp_UntypedResourceHandleType);
    auto sampler = b.getType(kIROp_UntypedSamplerHandleType);
    auto a = b.createGlobalParam(res);
    auto c = b.createGlobalParam(sampler);
    auto f = b.createFunc();
    IRType* types[] = {u};
    f->setFullType(b.getFuncType(1, types, u));
    b.setInsertInto(f);
    b.emitBlock();
    IRInst* param = b.emitParam(u);
    auto r = b.emitIntrinsicInst(res, kIROp_CastUIntToUntypedResourceHandle, 1, &param);
    auto ri = b.emitIntrinsicInst(u, kIROp_CastUntypedResourceHandleToUInt, 1, &r);
    auto s = b.emitIntrinsicInst(sampler, kIROp_CastUIntToUntypedSamplerHandle, 1, &ri);
    auto si = b.emitIntrinsicInst(u, kIROp_CastUntypedSamplerHandleToUInt, 1, &s);
    auto sum = b.emitAdd(u, si, ri);
    b.emitReturn(sum);
    lowerUntypedResourceHandleToUInt(m);
    std::cout << (a->getFullType() == u) << (c->getFullType() == u) << (sum->getOperand(0) == param)
              << (sum->getOperand(1) == param) << '\n';
    showFunction(f, sources);
    return 0;
}

static int exerciseCompositeSelect()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 5; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto boolean = b.getBoolType();
        auto n = b.getIntValue(2);
        auto layout = b.getIntValue(b.getUIntType(), 0);
        IRInst* shape[] = {i, n, n, layout};
        IRType* ty = i;
        if (mode == 1)
            ty = b.getType(kIROp_VectorType, 2, shape);
        if (mode == 2)
            ty = b.getType(kIROp_MatrixType, 4, shape);
        if (mode == 3)
            ty = b.getType(kIROp_ArrayType, 2, shape);
        if (mode == 4)
        {
            auto record = b.createStructType();
            b.createStructField(record, b.createStructKey(), i);
            ty = record;
        }
        IRType* params[] = {boolean, ty, ty};
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(3, params, ty));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        IRInst* args[] = {b.emitParam(boolean), b.emitParam(ty), b.emitParam(ty)};
        auto other = b.createBlock();
        if (mode < 3)
        {
            auto first = b.emitIntrinsicInst(ty, kIROp_Select, 3, args);
            args[2] = first;
            auto second = b.emitIntrinsicInst(ty, kIROp_Select, 3, args);
            b.emitBranch(other);
            b.insertBlock(other);
            args[2] = second;
            b.emitReturn(b.emitIntrinsicInst(ty, kIROp_Select, 3, args));
            legalizeNonVectorCompositeSelect(m);
        }
        else
        {
            // The pinned walker lacks an insertion point, and its helper calls
            // afterBlock->insertAtEnd(i), making the instruction the parent.
            // Build the expected graph directly without changing the checkout.
            b.insertBlock(other);
            auto split = [&](IRBlock* block, IRInst* test, IRBlock*& merge)
            {
                b.setInsertInto(block);
                IRBlock* yes;
                IRBlock* no;
                b.emitIfElseWithBlocks(test, yes, no, merge);
                b.setInsertInto(yes);
                b.emitBranch(merge, 1, &args[1]);
                return no;
            };
            IRBlock* firstMerge;
            IRBlock* lastMerge;
            IRBlock* middleMerge;
            auto firstNo = split(entry, args[0], firstMerge);
            auto lastNo = split(other, mode == 4 ? nullptr : args[0], lastMerge);
            auto middleNo = split(firstMerge, args[0], middleMerge);
            auto finish = [&](IRBlock* no, IRBlock* merge, IRInst* value) -> IRInst*
            {
                b.setInsertInto(no);
                b.emitBranch(merge, 1, &value);
                b.setInsertInto(merge);
                return b.emitParam(ty);
            };
            auto first = finish(firstNo, firstMerge, args[2]);
            auto second = finish(middleNo, middleMerge, first);
            b.emitBranch(other);
            auto third = finish(lastNo, lastMerge, second);
            b.emitReturn(third);
        }
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseShapeLegalization()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 5; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        IRInst* shape[] = {i, b.getIntValue(mode % 3)};
        if (mode == 1)
            shape[1] = b.getType(kIROp_AttributedType, shape[1]);
        bool array = mode >= 3;
        auto ty = b.getType(array ? kIROp_ArrayType : kIROp_VectorType, 2, shape);
        auto ptr = b.getPtrType(ty);
        auto ip = b.getPtrType(i);
        auto wide = b.getVectorType(i, 2);
        IRType* params[] = {ty, ptr, i};
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(3, params, i));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* value = b.emitParam(ty);
        IRInst* dest = b.emitParam(ptr);
        IRInst* scalar = b.emitParam(i);
        auto emit = [&](IRType* result, IROp op, std::initializer_list<IRInst*> operands)
        { return b.emitIntrinsicInst(result, op, operands.size(), operands.begin()); };
        auto read = emit(i, kIROp_GetElement, {value, zero});
        auto addr = emit(ip, kIROp_GetElementPtr, {dest, zero});
        auto load = b.emitLoad(addr);
        b.emitStore(addr, scalar);
        if (array)
        {
            emit(ty, kIROp_MakeArrayFromElement, {scalar});
            if (mode == 3)
            {
                emit(ty, kIROp_MakeArray, {});
                auto typed = cast<IRType>(emit(ty, kIROp_ArrayType, {i, one}));
                emit(typed, kIROp_MakeArray, {scalar});
                emit(typed, kIROp_MakeArrayFromElement, {scalar});
                emit(nullptr, kIROp_Annotation, {b.getPoison(i), one, zero});
                emit(nullptr, kIROp_Annotation, {read, one, zero});
            }
            emit(i, kIROp_AtomicAdd, {addr, scalar});
            emit(nullptr, kIROp_AtomicStore, {addr, scalar});
            auto image = b.getPoison(ip);
            emit(ip, kIROp_ImageSubscript, {image, zero, nullptr});
            emit(i, kIROp_ImageLoad, {image, zero, nullptr, nullptr});
            emit(nullptr, kIROp_ImageStore, {image, zero, scalar});
            auto field = emit(ptr, kIROp_FieldAddress, {dest, b.createStructKey()});
            b.emitLoad(field);
        }
        else
        {
            auto made = emit(ty, kIROp_MakeVectorFromScalar, {scalar});
            emit(i, kIROp_Swizzle, {made, zero});
            emit(wide, kIROp_Swizzle, {made, zero, zero});
            emit(nullptr, kIROp_SwizzledStore, {dest, scalar, zero});
            IRInst* elems[] = {scalar, scalar};
            auto vec = b.emitMakeVector(ty, mode, elems);
            emit(i, kIROp_GetElement, {vec, zero});
            if (mode == 1)
            {
                IRInst* nestedArgs[] = {ty, one};
                auto nested = b.getType(kIROp_VectorType, 2, nestedArgs);
                auto outer = emit(nested, kIROp_MakeVector, {vec});
                emit(ty, kIROp_GetElement, {outer, zero});
            }
        }
        b.emitReturn(b.emitAdd(i, read, load));
        b.setInsertInto(m->getModuleInst());
        auto generic = b.emitGeneric();
        b.setInsertInto(generic);
        b.emitBlock();
        auto arg = b.emitParam(ty);
        auto untouched = emit(i, kIROp_GetElement, {arg, zero});
        auto ret = b.emitReturn(untouched);
        if (array)
            legalizeEmptyArray(m, &sink);
        else
            legalizeVectorTypes(m, &sink);
        std::cout << sink.getErrorCount() << (ret->getOperand(0) == untouched) << '\n';
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseBufferAndCoop()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("storage.slang"),
        String("buffer\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    for (bool pointers : {false, true})
        for (int mode = 0; mode < 6; ++mode)
        {
            auto m = IRModule::create(session);
            DiagnosticSink sink(&sources, nullptr);
            IRBuilder b(m);
            b.setInsertInto(m->getModuleInst());
            auto i = b.getIntType();
            IRInst* element[] = {mode == 5 ? nullptr : i};
            auto array = b.getType(kIROp_UnsizedArrayType, 1, element);
            auto record = b.createStructType();
            auto key = b.createStructKey();
            if (mode == 2)
                b.createStructField(record, b.createStructKey(), i);
            if (mode != 3)
                b.createStructField(record, key, mode == 1 ? i : array);
            auto layout = b.getScalarBufferLayoutType();
            IRInst* operands[] = {record, layout};
            auto ty = b.getType(kIROp_GLSLShaderStorageBufferType, mode == 4 ? 1 : 2, operands);
            ty->sourceLoc = view->getRange().begin;
            auto global = b.createGlobalParam(ty);
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(0, nullptr, i));
            auto identity = b.addDecoration(f, kIROp_DependsOnDecoration, global);
            b.setInsertInto(f);
            b.emitBlock();
            auto emit = [&](IRType* result, IROp op, std::initializer_list<IRInst*> args)
            { return b.emitIntrinsicInst(result, op, args.size(), args.begin()); };
            auto ip = b.getPtrType(i);
            auto zero = b.getIntValue(0);
            IRInst* val = zero;
            if (mode == 1)
            {
                auto ptr = emit(ip, kIROp_FieldAddress, {global, key});
                val = b.emitLoad(ptr);
            }
            else if (mode != 3)
            {
                auto field = emit(b.getPtrType(array), kIROp_FieldAddress, {global, key});
                auto ptr = emit(ip, kIROp_GetElementPtr, {field, b.getIntValue(3)});
                auto other = emit(ip, kIROp_GetElementPtr, {field, nullptr});
                auto x = b.emitLoad(ptr);
                auto y = b.emitLoad(other);
                val = b.emitAdd(i, x, y);
            }
            b.emitReturn(val);
            if (pointers)
                lowerGLSLShaderStorageBufferObjectsToPointers(m, &sink);
            else
                lowerGLSLShaderStorageBufferObjectsToStructuredBuffers(m, &sink);
            if (mode == 5)
            {
                auto address = val->getOperand(0)->getOperand(0);
                std::cout << (address->getFullType()->getOperand(0) == nullptr) << ' ';
            }
            auto newType = global->getFullType();
            std::cout << sink.getErrorCount() << ' ' << int(newType->getOp()) << ' '
                      << newType->getOperandCount() << ' ' << (newType->getOperand(0) == record)
                      << (newType->getOperandCount() > 1 && newType->getOperand(1) == layout)
                      << (identity->getOperand(0) == global) << '\n';
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            showFunction(f, sources);
        }
    for (int lanes : {0, 2})
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto n = b.getIntValue(lanes);
        IRInst* shape[] = {i, n};
        auto cv = b.getType(kIROp_CoopVectorType, 2, shape);
        shape[0] = b.getFloatType();
        auto floats = b.getType(kIROp_CoopVectorType, 2, shape);
        auto f = b.createFunc();
        IRType* params[] = {cv, cv, i};
        f->setFullType(b.getFuncType(3, params, cv));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* a = b.emitParam(cv);
        IRInst* c = b.emitParam(cv);
        IRInst* scale = b.emitParam(i);
        IRInst* values[] = {scale, scale};
        auto made = b.emitIntrinsicInst(cv, kIROp_MakeCoopVector, lanes, values);
        IRInst* args[] = {a, c};
        auto sum = b.emitIntrinsicInst(cv, kIROp_Add, 2, args);
        args[0] = sum;
        args[1] = scale;
        auto mul = b.emitIntrinsicInst(cv, kIROp_Mul, 2, args);
        b.emitIntrinsicInst(floats, kIROp_CastIntToFloat, 1, &mul);
        b.emitIntrinsicInst(cv, kIROp_Neg, 1, &made);
        b.emitReturn(mul);
        lowerCooperativeVectors(m, &sink);
        auto result = f->getResultType();
        std::cout << (result == a->getFullType()) << (result->getOp() == kIROp_ArrayType)
                  << (result->findDecoration<IRNameHintDecoration>()->getName() ==
                      toSlice("CoopVec"))
                  << '\n';
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseStoreLegalization()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto linkage = session->getBuiltinLinkage();
    RefPtr<Module> program = new Module(linkage);
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("image.slang"),
        String("rwTexture\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    for (auto target : {CodeGenTarget::HLSL, CodeGenTarget::CPPSource, CodeGenTarget::GLSL})
    {
        TargetRequest request(linkage, target);
        TargetProgram tp(program, &request);
        for (int mode = 0; mode < 5; ++mode)
        {
            auto m = IRModule::create(session);
            IRBuilder b(m);
            b.setInsertInto(m->getModuleInst());
            auto i = b.getIntType();
            auto u = b.getUIntType();
            IRType* from = i;
            IRType* to = mode == 1 ? b.getFloatType() : static_cast<IRType*>(u);
            if (mode == 2)
            {
                from = b.getVectorType(i, 2);
                to = b.getVectorType(u, 2);
            }
            if (mode == 3)
            {
                IRInst* dims[] = {i, b.getIntValue(2), b.getIntValue(3), b.getIntValue(u, 0)};
                from = b.getType(kIROp_MatrixType, 4, dims);
                dims[0] = u;
                dims[1] = b.getIntValue(4);
                to = b.getType(kIROp_MatrixType, 4, dims);
            }
            auto src = b.getPtrType(from);
            auto dst = b.getPtrType(to);
            IRType* params[] = {src, to};
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(2, params, to));
            b.setInsertInto(f);
            b.emitBlock();
            IRInst* p = b.emitParam(src);
            auto val = b.emitParam(to);
            b.addNameHintDecoration(p, toSlice("destination"));
            auto casted = b.emitIntrinsicInst(
                dst,
                mode == 4 ? kIROp_OutImplicitCast : kIROp_InOutImplicitCast,
                1,
                &p);
            if (mode == 0 && target == CodeGenTarget::HLSL)
            {
                auto flags = b.emitOutImplicitCast(i, b.getIntValue(3));
                b.emitIntrinsicInst(i, kIROp_GetEnumBarrierMemoryTypeFlags, 1, &flags);
            }
            if (mode == 0 && target == CodeGenTarget::GLSL)
            {
                IRInst* empty[] = {nullptr};
                auto ptr = b.getType(kIROp_PtrType, 1, empty);
                b.emitOutImplicitCast(ptr, p);
            }
            b.emitStore(casted, val);
            b.emitReturn(b.emitLoad(casted));
            lowerLValueCast(m, &tp);
            showFunction(f, sources);
        }
    }
    for (int mode = 0; mode < 9; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        bool metal = mode == 5 || mode == 6;
        TargetRequest request(linkage, metal ? CodeGenTarget::Metal : CodeGenTarget::GLSL);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto u = b.getUIntType();
        auto v = b.getVoidType();
        auto scalar = b.getFloatType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto shape = b.getType(kIROp_TextureShape2DType);
        auto texel = b.getVectorType(scalar, mode == 1 ? 4 : mode == 8 ? 0 : 2);
        auto coordTy = b.getVectorType(i, metal ? 3 : 2);
        IRInst* textureArgs[] =
            {texel, shape, metal ? one : zero, mode >= 6 ? one : zero, zero, one, zero, zero, zero};
        auto texture = b.getType(kIROp_TextureType, 9, textureArgs);
        auto image = b.createGlobalParam(texture);
        image->sourceLoc = view->getRange().begin;
        IRType* params[] = {coordTy, texel, scalar, u};
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(4, params, v));
        b.setInsertInto(f);
        b.emitBlock();
        auto coord = b.emitParam(coordTy);
        auto value = b.emitParam(texel);
        auto lane = b.emitParam(scalar);
        auto index = b.emitParam(u);
        IRInst* subArgs[] = {image, coord, mode >= 6 ? one : nullptr};
        auto addr = b.emitIntrinsicInst(b.getPtrType(texel), kIROp_ImageSubscript, 3, subArgs);
        if (mode == 2 || mode == 3 || mode == 5 || mode == 7 || mode == 8)
        {
            IRInst* args[] = {addr, mode == 2 ? one : mode == 8 ? nullptr : static_cast<IRInst*>(index)};
            auto component =
                b.emitIntrinsicInst(b.getPtrType(scalar), kIROp_GetElementPtr, 2, args);
            b.emitStore(component, lane);
        }
        else if (mode == 4)
        {
            IRInst* args[] = {addr, value, one, zero};
            b.emitIntrinsicInst(nullptr, kIROp_SwizzledStore, 4, args);
        }
        else
            b.emitStore(addr, value);
        b.emitReturn();
        legalizeImageSubscript(m, &request, &sink);
        std::cout << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseStageCaps()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("stage.slang"),
        String("main\ncall\nrequire\nother\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + n); };
    auto entry = [](IRBuilder& b, IRFunc* f, Stage stage)
    {
        auto name = b.getStringValue(toSlice("main"));
        b.addDecoration(
            f,
            kIROp_EntryPointDecoration,
            b.getIntValue((IRIntegerValue)stage),
            name,
            name);
    };
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto sig = b.getFuncType(0, nullptr, i);
        auto func = [&]()
        {
            auto f = b.createFunc();
            f->setFullType(sig);
            return f;
        };
        auto leaf = func();
        auto relay = func();
        auto unused = func();
        IRFunc* roots[] = {func(), func(), func(), func()};
        entry(b, roots[0], Stage::Vertex);
        entry(b, roots[1], Stage::Vertex);
        entry(b, roots[2], Stage::Fragment);
        b.addDecoration(roots[2], kIROp_CudaKernelDecoration);
        b.addDecoration(roots[3], kIROp_CudaKernelDecoration);
        for (auto f : {leaf, unused})
        {
            b.setInsertInto(f);
            b.emitBlock();
            if (f == leaf)
                b.emitCallInst(i, relay, 0, nullptr);
            b.emitReturn(b.emitGetCurrentStage());
        }
        b.setInsertInto(relay);
        b.emitBlock();
        b.emitReturn(b.emitCallInst(i, leaf, 0, nullptr));
        for (auto f : roots)
        {
            b.setInsertInto(f);
            b.emitBlock();
            b.emitCallInst(i, relay, 0, nullptr);
            b.emitReturn(b.emitGetCurrentStage());
        }
        specializeStageSwitch(m);
        int count = 0;
        for (auto g : m->getGlobalInsts())
            if (as<IRFunc>(g))
                ++count;
        std::cout << count << ' ' << int(unused->getFirstChild()->getFirstChild()->getOp()) << '\n';
        auto callee = [](IRInst* f) { return f->getFirstChild()->getFirstChild()->getOperand(0); };
        for (auto f : roots)
        {
            auto r = callee(f);
            auto l = callee(r);
            std::cout << (r == callee(roots[0])) << ' ' << (l == callee(callee(roots[0]))) << ' '
                      << (callee(l) == r) << ' '
                      << getIntVal(f->getFirstChild()->getLastChild()->getOperand(0)) << ' '
                      << getIntVal(l->getFirstChild()->getLastChild()->getOperand(0)) << '\n';
        }
    }
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (int mode = 0; mode < 6; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        TargetRequest request(linkage, CodeGenTarget::HLSL);
        auto& options = request.getOptionSet();
        options.setProfile(Profile::lookUp("sm_6_0"));
        options.set(CompilerOptionName::RestrictiveCapabilityCheck, mode == 1);
        options.set(CompilerOptionName::IgnoreCapabilities, mode == 2);
        CapabilitySet required(findCapabilityName(toSlice("_sm_6_6")));
        request.setTargetCaps(mode == 3 ? required : CapabilitySet(Slang::CapabilityName::hlsl));
        TargetProgram target(program, &request);
        CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
        CodeGenContext context(&shared);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto v = b.getVoidType();
        auto sig = b.getFuncType(0, nullptr, v);
        auto helper = b.createFunc();
        helper->setFullType(sig);
        b.addNameHintDecoration(helper, toSlice("helper"));
        auto caps = b.getCapabilityValue(required);
        b.setInsertInto(helper);
        b.emitBlock();
        for (int n = 0; n < 2; ++n)
            b.emitIntrinsicInst(v, kIROp_LateRequireCapability, 1, &caps)->sourceLoc =
                loc(n ? 18 : 10);
        b.emitReturn();
        for (int n = 0; n < (mode == 5 ? 2 : 1); ++n)
        {
            b.setInsertInto(m->getModuleInst());
            auto root = b.createFunc();
            root->setFullType(sig);
            root->sourceLoc = loc(n ? 18 : 0);
            if (mode == 4)
                b.addDecoration(root, kIROp_CudaKernelDecoration);
            else
                entry(b, root, Stage::Compute);
            b.addNameHintDecoration(root, n ? toSlice("other") : toSlice("main"));
            b.setInsertInto(root);
            b.emitBlock();
            b.emitCallInst(v, helper, 0, nullptr)->sourceLoc = loc(5);
            b.emitReturn();
        }
        processLateRequireCapabilityInsts(m, &context, &sink);
        std::cout << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(helper, sources);
    }
    return 0;
}

static int exerciseRegionResources()
{
    RefPtr<Session> session = new Session();
    session->init();
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, b.getVoidType()));
        b.setInsertInto(f);
        IRBlock* blocks[11];
        for (auto& block : blocks)
            block = b.emitBlock();
        auto at = [&](int i) { b.setInsertInto(blocks[i]); };
        auto flag = b.getBoolValue(true);
        at(0);
        b.emitLoop(blocks[1], blocks[8], blocks[6]);
        at(1);
        b.emitIfElse(flag, blocks[2], blocks[7], blocks[8]);
        at(2);
        b.emitLoop(blocks[3], blocks[6], blocks[4]);
        at(3);
        b.emitIfElse(flag, blocks[4], blocks[5], blocks[6]);
        at(4);
        b.emitBranch(flag, blocks[3], blocks[10]);
        at(5);
        b.emitBranch(blocks[6]);
        at(6);
        b.emitBranch(blocks[1]);
        at(7);
        b.emitBranch(blocks[8]);
        at(8);
        b.emitReturn();
        at(9);
        b.emitReturn();
        at(10);
        b.emitBranch(blocks[3]);
        auto graph = buildIndexedRegionMap(f);
        auto index = [&](IRBlock* block)
        {
            for (int i = 0; i < 11; ++i)
                if (blocks[i] == block)
                    return i;
            return -1;
        };
        for (auto block : blocks)
        {
            std::cout << graph->hasMapping(block);
            if (graph->hasMapping(block))
                for (auto region : graph->getAllAncestorRegions(block))
                    std::cout << ' ' << index(region->getInitializerBlock())
                              << index(region->getConditionBlock())
                              << index(region->getUpdateBlock()) << index(region->getBreakBlock());
            std::cout << '\n';
        }
    }
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("init.slang"),
        String("struct Output\nmake()\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    for (int mode = 0; mode < 10; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        DiagnosticSink sink(&sources, nullptr);
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto shape = b.getType(kIROp_TextureShape2DType);
        IRInst* args[] = {i, shape, zero, zero, zero, zero, zero, zero, zero};
        auto texture = b.getType(kIROp_TextureType, 9, args);
        IRInst* elements[] = {texture, b.getIntValue(3)};
        auto array = b.getType(kIROp_ArrayType, 2, elements);
        auto nested = b.createStructType();
        b.createStructField(nested, b.createStructKey(), array);
        auto record = b.createStructType();
        if (mode != 8)
        {
            record->sourceLoc = view->getRange().begin;
            b.addNameHintDecoration(record, toSlice("Output"));
        }
        IRType* argType = texture;
        if (mode == 1 || mode == 2)
            argType = nested;
        if (mode == 3)
            argType = b.getType(kIROp_SamplerStateType);
        if (mode == 4)
            argType = b.getType(kIROp_HLSLStructuredBufferType, i);
        if (mode == 5)
            argType = b.getType(kIROp_GLSLImageType, 9, args);
        b.createStructField(record, b.createStructKey(), argType);
        IRType* result = record;
        if (mode == 6)
            result = texture;
        auto ctor = b.createFunc();
        IRType* params[] = {argType, array};
        int count = mode == 9 ? 2 : 1;
        if (mode == 9)
            b.createStructField(record, b.createStructKey(), array);
        ctor->setFullType(b.getFuncType(count, params, result));
        if (mode != 7)
            b.addDecoration(ctor, kIROp_ConstructorDecoration);
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, result));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* arg = nullptr;
        if (mode == 1 || mode == 2)
        {
            IRInst* field = b.getPoison(array);
            arg = b.emitMakeStruct(nested, mode == 1 ? 0 : 1, &field);
        }
        else if (mode == 5 || mode == 8)
            arg = b.emitLoadFromUninitializedMemory(argType);
        else
            arg = b.getPoison(argType);
        IRInst* values[] = {arg, b.getPoison(array)};
        auto call = b.emitCallInst(result, ctor, count, values);
        call->sourceLoc = SourceLoc::fromRaw(view->getRange().begin.getRaw() + 14);
        b.emitReturn(call);
        detectUninitializedResources(m, &sink);
        std::cout << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    }
    return 0;
}

static int exerciseLifetime()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto v = b.getVoidType();
        auto i = b.getIntType();
        auto fp = b.getFloatType();
        auto sig = b.getFuncType(0, nullptr, v);
        for (int n = 0; n < 2; ++n)
        {
            b.setInsertInto(m->getModuleInst());
            auto f = b.createFunc();
            f->setFullType(sig);
            b.setInsertInto(f);
            b.emitBlock();
            auto x = b.emitVar(i);
            auto y = b.emitVar(fp);
            b.emitLiveRangeStart(x);
            b.emitLiveRangeStart(y);
            b.emitLiveRangeEnd(y);
            b.emitLiveRangeEnd(x);
            b.emitLiveRangeStart(b.getIntValue(7));
            IRInst* element = nullptr;
            auto ptr = b.getType(kIROp_PtrType, 1, &element);
            b.emitLiveRangeStart(b.getPoison(ptr));
            b.emitReturn();
        }
        applyGLSLLiveness(m);
        applyGLSLLiveness(m);
        for (auto g : m->getGlobalInsts())
            if (auto f = as<IRFunc>(g))
                showFunction(f, sources);
    }
    for (int mode = 0; mode < 7; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        DiagnosticSink sink(&sources, nullptr);
        b.setInsertInto(m->getModuleInst());
        auto v = b.getVoidType();
        auto i = b.getIntType();
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto f = b.createFunc();
        auto sig = b.getFuncType(0, nullptr, v);
        auto control = b.createFunc();
        control->setFullType(sig);
        b.setInsertInto(control);
        b.emitBlock();
        b.emitReturn();
        b.setInsertInto(m->getModuleInst());
        if (mode == 2)
        {
            IRInst* error = i;
            auto attr = b.getAttr(kIROp_FuncThrowTypeAttr, 1, &error);
            sig = b.getFuncType(0, nullptr, v, attr);
        }
        f->setFullType(sig);
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto clean = b.emitBlock();
        auto merge = b.emitBlock();
        auto end = b.emitBlock();
        auto extra = mode >= 4 ? b.emitBlock() : nullptr;
        auto innerMerge = mode == 6 ? b.emitBlock() : nullptr;
        b.setInsertInto(start);
        auto x = b.emitVar(i);
        b.emitDefer(clean, merge, end);
        b.setInsertInto(clean);
        auto value = b.emitAdd(i, one, two);
        if (mode == 5)
        {
            b.emitBranch(extra);
            b.setInsertInto(extra);
        }
        b.emitStore(x, value);
        b.emitBranch(merge);
        b.setInsertInto(merge);
        switch (mode)
        {
        case 0:
            b.emitReturn();
            break;
        case 1:
            b.emitDiscard();
            b.emitReturn();
            break;
        case 2:
            b.emitThrow(one);
            break;
        case 3:
            b.emitBranch(end);
            break;
        case 4:
            b.emitBranch(b.getBoolValue(true), end, extra);
            b.setInsertInto(extra);
            b.emitBranch(end);
            break;
        case 5:
            {
                IRInst* message = b.getStringValue(toSlice("defer cleanup"));
                b.emitIntrinsicInst(v, kIROp_Abort, 1, &message);
            }
            b.emitStore(x, two);
            b.emitReturn();
            break;
        case 6:
            b.emitDefer(extra, innerMerge, end);
            b.setInsertInto(extra);
            b.emitStore(x, two);
            b.emitBranch(innerMerge);
            b.setInsertInto(innerMerge);
            b.emitBranch(end);
            break;
        }
        b.setInsertInto(end);
        b.emitReturn();
        if (mode == 2)
            lowerErrorHandling(m, &sink);
        auto tree = m->findOrCreateDominatorTree(control);
        m->findOrCreateDominatorTree(f);
        lowerDefer(m, &sink);
        std::cout << sink.getErrorCount() << ' ' << (m->findDominatorTree(f) == nullptr)
                  << (m->findDominatorTree(control) == tree) << '\n';
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseAutodiffParameters()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("ctx.slang"),
        String("ctx\ncall\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    for (int mode = 0; mode < 8; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto saved = b.createStructType();
        b.createStructField(saved, b.createStructKey(), i);
        auto context = b.createStructType();
        b.addDecoration(context, kIROp_AutodiffParameterContextTypeDecoration);
        if (mode != 5)
        {
            b.createStructField(context, b.createStructKey(), saved);
            b.createStructField(context, b.createStructKey(), i);
        }
        auto full = b.createStructType();
        b.createStructField(full, b.createStructKey(), saved);
        b.createStructField(full, b.createStructKey(), context);
        IRType* arg = full;
        if (mode == 4)
            arg = b.getType(kIROp_PtrType, full);
        if (mode == 5)
            arg = context;
        auto f = b.createFunc();
        auto caller = b.createFunc();
        IRType* types[] = {arg, i};
        auto sig = b.getFuncType(2, types, i);
        f->setFullType(sig);
        caller->setFullType(sig);
        b.addDecoration(caller, kIROp_PublicDecoration);
        if (mode == 1)
            b.addDecoration(f, kIROp_PublicDecoration);
        if (mode == 6)
            b.addDecoration(caller, kIROp_DependsOnDecoration, f);
        auto source = b.emitDebugSource(toSlice("ctx.slang"), toSlice("ctx"), false);
        auto scope = b.emitDebugFunction(b.getStringValue(toSlice("ctx")), one, zero, source, sig);
        b.setInsertInto(f);
        b.emitBlock();
        auto a = b.emitParam(arg);
        a->sourceLoc = view->getRange().begin;
        auto x = b.emitParam(i);
        auto var = b.emitDebugVar(arg, source, one, zero, scope, zero);
        b.addNameHintDecoration(var, toSlice("context"));
        var->sourceLoc = a->sourceLoc;
        b.emitDebugValue(var, a);
        auto scalar = b.emitDebugVar(i, source, one, zero, scope, one);
        b.emitDebugValue(scalar, x);
        if (mode == 7)
        {
            IRInst* actuals[] = {a, x};
            b.emitCallInst(i, f, 2, actuals);
        }
        if (mode == 3)
            b.emitGenericAsm(toSlice("asm"));
        else
            b.emitReturn(x);
        b.setInsertInto(caller);
        b.emitBlock();
        IRInst* args[] = {b.emitParam(arg), b.emitParam(i)};
        if (mode == 5)
            args[0] = nullptr;
        if (mode == 2)
        {
            auto helper = b.createFunc();
            IRType* params[] = {sig};
            helper->setFullType(b.getFuncType(1, params, i));
            IRInst* values[] = {f};
            b.emitCallInst(i, helper, 1, values);
        }
        if (mode == 6)
            b.emitCallInst(i, f, 2, args);
        auto call = b.emitCallInst(i, f, 2, args);
        b.addNameHintDecoration(call, toSlice("invoke"));
        call->sourceLoc = SourceLoc::fromRaw(view->getRange().begin.getRaw() + 4);
        b.emitReturn(call);
        m->findOrCreateDominatorTree(f);
        expandAutodiffParameterContexts(m);
        std::cout << (m->findDominatorTree(f) == nullptr) << '\n';
        showFunction(f, sources);
        showFunction(caller, sources);
    }
    return 0;
}

static int exerciseUpcasts()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 18; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto u = b.getUIntType();
        auto fp = b.getFloatType();
        auto none = b.getNoneTypeElement();
        auto witness = b.getUninitializedWitnessTableElement(i);
        auto other = b.getUninitializedWitnessTableElement(u);
        IRInst* types[] = {i, u, fp, none};
        IRInst* tables[] = {witness, other};
        for (auto item : types)
            b.getUniqueID(item);
        for (auto item : tables)
            b.getUniqueID(item);
        auto a = cast<IRTypeSet>(b.getSingletonSet(kIROp_TypeSet, i));
        auto ab = cast<IRTypeSet>(b.getSetFromSortedElements(kIROp_TypeSet, 2, types));
        auto all = cast<IRTypeSet>(b.getSetFromSortedElements(kIROp_TypeSet, 4, types));
        auto w = cast<IRWitnessTableSet>(b.getSingletonSet(kIROp_WitnessTableSet, witness));
        auto ww =
            cast<IRWitnessTableSet>(b.getSetFromSortedElements(kIROp_WitnessTableSet, 2, tables));
        if (mode == 0)
        {
            auto first = b.createStructType();
            auto second = b.createStructType();
            auto replacement = b.createStructType();
            IRInst* members[] = {first, second};
            for (auto item : members)
                b.getUniqueID(item);
            auto set = b.getSetFromSortedElements(kIROp_TypeSet, 2, members);
            forEachInSet(m, set, [&](IRInst* elem)
            {
                if (elem == first)
                    second->replaceUsesWith(replacement);
                std::cout << (elem == second) << ' ';
            });
        }
        auto small = b.getUntaggedUnionType(ab);
        auto big = b.getUntaggedUnionType(all);
        IRType* src = i;
        IRType* dst = big;
        switch (mode)
        {
        case 1:
            src = small;
            break;
        case 2:
            src = b.getUntaggedUnionType(b.getSingletonSet(kIROp_TypeSet, none));
            break;
        case 3:
            src = b.getSetTagType(ab);
            dst = b.getSetTagType(all);
            break;
        case 4:
        case 5:
            src = b.getTaggedUnionType(w, mode == 4 ? a : ab);
            dst = b.getTaggedUnionType(ww, all);
            break;
        case 6:
            {
                IRInst* args[] = {small, b.getIntValue(2)};
                src = b.getType(kIROp_ArrayType, 2, args);
                args[0] = big;
                dst = b.getType(kIROp_ArrayType, 2, args);
                break;
            }
        case 7:
            src = b.getTupleType(i, small);
            dst = b.getTupleType(big, big);
            break;
        case 8:
            src = b.getOptionalType(small);
            dst = b.getOptionalType(big);
            break;
        case 9:
            src = b.getType(kIROp_OptionalNoneType);
            dst = b.getOptionalType(big);
            break;
        case 10:
            dst = u;
            break;
        case 11:
            src = big;
            break;
        case 12:
            dst = b.getAttributedType(big, 0, nullptr);
            break;
        case 13:
            dst = nullptr;
            break;
        case 14:
            src = b.getOptionalType(i);
            dst = b.getOptionalType(u);
            break;
        case 15:
            src = b.getTaggedUnionType(w, a);
            dst = b.getTaggedUnionType(ww, nullptr);
            break;
        case 16:
            dst = b.getTaggedUnionType(w, a);
            src = b.getAttributedType(dst, 0, nullptr);
            break;
        case 17:
            dst = b.getSetTagType(ab);
            src = b.getAttributedType(dst, 0, nullptr);
            break;
        }
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(1, &src, b.getVoidType()));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* arg = b.emitParam(src);
        if (mode == 10)
            arg = b.emitIntrinsicInst(src, kIROp_DefaultConstruct, 0, nullptr);
        auto result = upcastSet(&b, arg, dst);
        b.emitReturn();
        std::cout << mode << ' ' << (arg == result) << ' ' << int(result->getDataType()->getOp())
                  << '\n';
        for (auto g : m->getGlobalInsts())
            if (auto func = as<IRFunc>(g))
                showFunction(func, sources);
    }
    return 0;
}

static int exerciseMatrixBuffers()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 2; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto scalar = b.getFloatType();
        auto uintType = b.getUIntType();
        auto zero = b.getIntValue(0);
        auto layout = b.getType(kIROp_ScalarBufferLayoutType);
        IRInst* shape[] = {scalar, b.getIntValue(2), b.getIntValue(3), b.getIntValue(mode ? 2 : 1)};
        auto mat = b.getType(kIROp_MatrixType, 4, shape);
        IRInst* args[] = {mat, layout};
        auto readType = b.getType(kIROp_HLSLStructuredBufferType, 2, args);
        auto writeType = b.getType(kIROp_HLSLRWStructuredBufferType, 2, args);
        args[1] = b.getDefaultBufferLayoutType();
        auto alt = b.createGlobalParam(b.getType(kIROp_HLSLStructuredBufferType, 2, args));
        auto read = b.createGlobalParam(readType);
        auto write = b.createGlobalParam(writeType);
        auto control = b.createGlobalParam(b.getType(kIROp_HLSLStructuredBufferType, scalar));
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, mat));
        b.setInsertInto(f);
        b.emitBlock();
        auto status = b.emitVar(uintType);
        IRInst* operands[] = {read, zero, status};
        auto value = b.emitIntrinsicInst(mat, kIROp_StructuredBufferLoad, 2, operands);
        b.emitIntrinsicInst(mat, kIROp_StructuredBufferLoadStatus, 3, operands);
        operands[0] = write;
        b.emitIntrinsicInst(mat, kIROp_RWStructuredBufferLoadStatus, 3, operands);
        b.emitIntrinsicInst(mat, kIROp_RWStructuredBufferLoad, 2, operands);
        auto ptrType = mode ? b.getPtrType(mat, AddressSpace::StorageBuffer) : b.getPtrType(mat);
        auto ptr = b.emitIntrinsicInst(
            ptrType,
            kIROp_RWStructuredBufferGetElementPtr,
            2,
            operands);
        auto load = b.emitLoad(ptr);
        operands[2] = value;
        b.emitIntrinsicInst(b.getVoidType(), kIROp_RWStructuredBufferStore, 3, operands);
        b.emitReturn(value);
        wrapStructuredBuffersOfMatrices(m);
        auto left = read->getFullType()->getOperand(0);
        auto right = write->getFullType()->getOperand(0);
        auto other = alt->getFullType()->getOperand(0);
        std::cout << (left != other)
                  << (left->getFirstChild()->getOperand(0) == other->getFirstChild()->getOperand(0))
                  << ptr->getFullType()->getOperandCount()
                  << (load->getOperand(0)->getFullType() == ptrType) << (left != right)
                  << (left->getFirstChild()->getOperand(0) == right->getFirstChild()->getOperand(0))
                  << (left->getFirstChild()->getOperand(1) == mat)
                  << (control->getFullType()->getOperand(0) == scalar) << ' '
                  << read->getFullType()->getOperandCount() << ' '
                  << write->getFullType()->getOperandCount() << '\n';
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseAddressElimination()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("addr.slang"),
        String("read\nwrite\ncall\nother\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + n); };
    for (int mode = 0; mode < 12; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto v = b.getVoidType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        IRInst* dims[] = {i, b.getIntValue(2)};
        auto array = b.getType(kIROp_ArrayType, 2, dims);
        auto record = b.createStructType();
        auto key = b.createStructKey();
        b.createStructField(record, key, array);
        if (mode == 6)
            b.addDecoration(record, kIROp_NonCopyableTypeDecoration);
        auto callee = b.createFunc();
        IRType* argType = mode == 2 ? b.getType(kIROp_BorrowInOutParamType, i)
                                    : b.getRefParamType(i, AddressSpace::Generic);
        IRType* params[] = {argType, argType};
        callee->setFullType(b.getFuncType(2, params, v));
        auto f = b.createFunc();
        IRType* input = nullptr;
        if (mode == 3)
            input = b.getRefParamType(record, AddressSpace::Generic);
        if (mode == 4)
            input = b.getBorrowInParamType(record, AddressSpace::Generic);
        if (mode == 5)
            input = b.getPtrType(record);
        f->setFullType(b.getFuncType(input ? 1 : 0, &input, v));
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* root = nullptr;
        if (input)
            root = b.emitParam(input);
        else if (mode == 7)
            root = b.emitVar(record, AddressSpace::UserPointer);
        else
            root = b.emitVar(record);
        if (mode == 10)
        {
            auto slot = b.emitVar(b.getPtrType(i));
            auto loaded = b.emitLoad(slot);
            loaded->sourceLoc = loc(0);
            b.emitLoad(loaded);
        }
        else if (mode == 6 || mode == 7)
        {
            b.emitLoad(root);
            b.emitGetAddress(i, root)->sourceLoc = loc(16);
        }
        else
        {
            auto field = b.emitFieldAddress(root, key);
            auto first = b.emitElementAddress(field, zero);
            auto other = mode == 11 ? b.emitFieldAddress(b.emitVar(record), key) : field;
            auto second = b.emitElementAddress(other, one);
            if (mode == 0 || mode == 9)
            {
                auto read = b.emitLoad(first);
                read->sourceLoc = loc(0);
                b.emitStore(second, mode == 9 ? nullptr : read)->sourceLoc = loc(5);
            }
            else if (mode == 8)
            {
                b.addNameHintDecoration(first, toSlice("element"));
                b.emitLoad(first)->sourceLoc = loc(0);
                b.emitAtomicStore(first, one, zero);
                b.emitGetOffsetPtr(first, one);
                b.emitGetAddress(i, first)->sourceLoc = loc(16);
            }
            else
            {
                IRInst* args[] = {first, second};
                b.emitCallInst(v, callee, 2, args)->sourceLoc = loc(11);
                if (mode == 1)
                    b.emitCallInst(v, callee, 2, args)->sourceLoc = loc(16);
            }
        }
        b.emitReturn();
        auto result = eliminateAddressInsts(f, &sink);
        std::cout << (result == SLANG_OK) << ' ' << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseLoopScopes()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (auto target : {CodeGenTarget::HLSL, CodeGenTarget::CPPSource, CodeGenTarget::PTX})
    {
        TargetRequest req(session->getBuiltinLinkage(), target);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto one = b.getIntValue(1);
        auto zero = b.getIntValue(0);
        auto tuple = b.getTupleType(i, i);
        IRInst* dims[] = {i, b.getIntValue(2)};
        auto array = b.getType(kIROp_ArrayType, 2, dims);
        dims[0] = tuple;
        auto pairs = b.getType(kIROp_ArrayType, 2, dims);
        auto f = b.createFunc();
        IRType* params[] = {i};
        f->setFullType(b.getFuncType(1, params, i));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto p = b.emitParam(i);
        auto outer = b.emitBlock();
        auto body = b.emitBlock();
        auto latch = b.emitBlock();
        auto outside = b.emitBlock();
        b.setInsertInto(entry);
        b.emitLoop(outer, outside, latch);
        b.setInsertInto(outer);
        b.emitLoop(body, latch, body);
        b.setInsertInto(body);
        auto local = b.emitVar(array);
        auto address = b.emitElementAddress(local, one);
        auto add = b.emitAdd(i, p, one);
        b.emitStore(address, add);
        IRInst* values[] = {add, p};
        auto aggregate = b.emitMakeTuple(tuple, 2, values);
        auto list = b.emitMakeArray(array, 2, values);
        IRInst* pairValues[] = {aggregate, aggregate};
        auto nested = b.emitMakeArray(pairs, 2, pairValues);
        b.emitBranch(b.getBoolValue(false), body, latch);
        b.setInsertInto(latch);
        auto inner = b.emitAdd(i, add, one);
        b.emitBranch(b.getBoolValue(false), outer, outside);
        b.setInsertInto(outside);
        auto loaded = b.emitLoad(address);
        IRInst* tupleArgs[] = {aggregate, zero};
        auto x = b.emitIntrinsicInst(i, kIROp_GetTupleElement, 2, tupleArgs);
        IRInst* arrayArgs[] = {list, one};
        auto y = b.emitIntrinsicInst(i, kIROp_GetElement, 2, arrayArgs);
        IRInst* nestedArgs[] = {nested, one};
        auto pair = b.emitIntrinsicInst(tuple, kIROp_GetElement, 2, nestedArgs);
        IRInst* pairArgs[] = {pair, one};
        auto z = b.emitIntrinsicInst(i, kIROp_GetTupleElement, 2, pairArgs);
        auto sum = b.emitAdd(i, b.emitAdd(i, x, y), z);
        auto other = b.emitAdd(i, inner, loaded);
        b.emitReturn(b.emitAdd(i, sum, other));
        applyVariableScopeCorrection(m, &req);
        std::cout << (m->findDominatorTree(f) != nullptr) << ' ' << (local->getParent() == entry)
                  << '\n';
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseCombinedSamplers()
{
    using Kind = LayoutResourceKind;
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (int mode = 0; mode < 5; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        TargetRequest req(
            linkage,
            mode == 1 || mode == 3 ? CodeGenTarget::WGSL : CodeGenTarget::HLSL);
        TargetProgram target(program, &req);
        CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
        CodeGenContext context(&shared);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto shape = b.getType(kIROp_TextureShape2DType);
        IRInst* args[] = {
            i,
            shape,
            zero,
            zero,
            zero,
            mode == 2 ? one : zero,
            mode == 1 ? one : zero,
            mode == 4 ? zero : one,
            zero};
        auto combined = b.getType(kIROp_TextureType, 9, args);
        auto texture = getTextureTypeFromCombinedTextureSampler(combined);
        auto sampler = getSamplerTypeFromCombinedTextureSampler(combined);
        auto plain = b.createGlobalParam(combined);
        IRVarLayout* sharedLayout = nullptr;
        IRGlobalParam* other = nullptr;
        if (mode != 3)
        {
            auto inner = b.getArrayTypeBase(kIROp_ArrayType, combined, b.getIntValue(3));
            auto array = b.getArrayTypeBase(kIROp_UnsizedArrayType, inner, nullptr);
            auto param = b.createGlobalParam(array);
            auto original = IRTypeLayout::Builder(&b).build();
            IRVarLayout::Builder var(&b, original);
            auto binding =
                var.findOrAddResourceInfo(mode == 2 ? Kind::UnorderedAccess : Kind::ShaderResource);
            binding->offset = LayoutOffset(5);
            binding->space = 2;
            if (mode == 1)
            {
                auto slot = var.findOrAddResourceInfo(Kind::DescriptorTableSlot);
                slot->offset = LayoutOffset(11);
                slot->space = 7;
            }
            var.setUserSemantic(String("TEXCOORD"), 3);
            var.setStage(Stage::Vertex);
            auto layout = var.build();
            b.addLayoutDecoration(param, layout);
            if (mode == 2)
            {
                sharedLayout = layout;
                other = b.createGlobalParam(texture);
                b.addLayoutDecoration(other, layout);
            }
        }
        IRInst* typeArgs[] = {combined};
        auto handle = b.getType(kIROp_DescriptorHandleType, 1, typeArgs);
        auto uint2 = b.getVectorType(b.getUIntType(), 2);
        IRType* params[] = {handle, uint2};
        auto sig = b.getFuncType(2, params, combined);
        auto f = b.createFunc();
        f->setFullType(sig);
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* h = b.emitParam(handle);
        IRInst* v = b.emitParam(uint2);
        IRInst* cast = b.emitIntrinsicInst(combined, kIROp_CastDescriptorHandleToResource, 1, &h);
        IRInst* heap =
            b.emitIntrinsicInst(combined, kIROp_MakeCombinedTextureSamplerFromHandle, 1, &v);
        IRInst* g = plain;
        b.emitIntrinsicInst(texture, kIROp_CombinedTextureSamplerGetTexture, 1, &cast);
        b.emitIntrinsicInst(sampler, kIROp_CombinedTextureSamplerGetSampler, 1, &heap);
        b.emitIntrinsicInst(sampler, kIROp_CombinedTextureSamplerGetSampler, 1, &g);
        b.emitReturn(heap);
        if (mode == 1)
        {
            b.setInsertInto(m->getModuleInst());
            auto nestedSig = b.getFuncType(0, nullptr, texture);
            auto generic = b.emitGeneric();
            b.setInsertInto(generic);
            auto block = b.emitBlock();
            auto nested = b.createFunc();
            nested->setFullType(nestedSig);
            b.emitReturn(nested);
            b.setInsertInto(nested);
            b.emitBlock();
            b.emitReturn(b.emitIntrinsicInst(texture, kIROp_CombinedTextureSamplerGetTexture, 1, &g));
            std::cout << (nested->getParent() == block) << '\n';
        }
        lowerCombinedTextureSamplers(m, &context, &sink);
        if (other)
            std::cout << (findVarLayout(other) == sharedLayout) << (sharedLayout->getParent() == nullptr)
                      << (sharedLayout->getOperand(0) == nullptr) << '\n';
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseEntryDecorations()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("decorations.slang"),
        String("main\nwave\npost\ntopology\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + n); };
    for (auto target :
         {CodeGenTarget::HLSL,
          CodeGenTarget::GLSL,
          CodeGenTarget::SPIRV,
          CodeGenTarget::SPIRVAssembly,
          CodeGenTarget::Metal,
          CodeGenTarget::MetalLib,
          CodeGenTarget::MetalLibAssembly,
          CodeGenTarget::CUDASource,
          CodeGenTarget::CUDAHeader,
          CodeGenTarget::PTX,
          CodeGenTarget::WGSL,
          CodeGenTarget::WGSLSPIRV,
          CodeGenTarget::WGSLSPIRVAssembly})
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto name = b.getStringValue(toSlice("main"));
        auto entry = [&](Stage stage)
        {
            auto f = b.createFunc();
            f->sourceLoc = loc(0);
            b.addDecoration(
                f,
                kIROp_EntryPointDecoration,
                b.getIntValue((IRIntegerValue)stage),
                name,
                name);
            return f;
        };
        const char embedded[] = "TrIaNgLe\0suffix";
        std::cout << int(convertOutputTopologyStringToEnum(
            String(embedded, embedded + sizeof(embedded) - 1)));
        int index = 0;
        for (auto spelling :
             {"PoInT", "LINE", "Triangle", "TRIANGLE_CW", "triangle_ccw", "quads", "line "})
        {
            auto kind = convertOutputTopologyStringToEnum(String(spelling));
            std::cout << int(kind);
            Stage stage = index % 2 ? Stage::Domain : Stage::Hull;
            auto add = [&](IRFunc* f)
            {
                b.addDecoration(
                     f,
                     kIROp_OutputTopologyDecoration,
                     b.getStringValue(UnownedStringSlice(spelling, std::strlen(spelling))),
                     b.getIntValue((IRIntegerValue)kind))
                    ->sourceLoc = loc(15);
            };
            add(entry(stage));
            if (target == CodeGenTarget::HLSL || target == CodeGenTarget::GLSL ||
                target == CodeGenTarget::SPIRV || target == CodeGenTarget::SPIRVAssembly ||
                target == CodeGenTarget::Metal || target == CodeGenTarget::MetalLib ||
                target == CodeGenTarget::MetalLibAssembly)
                add(entry(Stage::Mesh));
            ++index;
        }
        auto plain = b.createFunc();
        b.addDecoration(plain, kIROp_PostDepthCoverageDecoration)->sourceLoc = loc(0);
        b.addDecoration(entry(Stage::Fragment), kIROp_PostDepthCoverageDecoration)->sourceLoc =
            loc(10);
        auto one = b.getIntValue(1);
        auto expr = b.emitAdd(b.getIntType(), one, one);
        for (int n = 0; n < 6; ++n)
        {
            auto f = entry(Stage::Compute);
            auto wave = n == 3 ? expr : b.getIntValue(n == 1 ? 32 : 64);
            if (n != 2)
                b.addNumThreadsDecoration(
                    f,
                    n == 4 ? expr : b.getIntValue(n == 5 ? 128 : 48),
                    one,
                    one);
            b.addWaveSizeDecoration(f, wave)->sourceLoc = loc(5);
        }
        checkEntryPointDecorations(m, target, &sink);
        std::cout << ' ' << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    }
    return 0;
}

static int exerciseOptionalTypes()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("optional.slang"),
        String("some\nnone\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int n) { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + n); };
    for (int mode = 0; mode < 13; ++mode)
    {
        auto m = IRModule::create(session);
        DiagnosticSink sink(&sources, nullptr);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        IRType* ty = i;
        switch (mode)
        {
        case 1:
            ty = b.getType(kIROp_PtrType, i);
            break;
        case 2:
            ty = b.getType(kIROp_NativePtrType, i);
            break;
        case 3:
            ty = b.getType(kIROp_NativeStringType);
            break;
        case 4:
            ty = b.createClassType();
            break;
        case 5:
        case 6:
        case 7:
            {
                auto iface = b.createInterfaceType(0, nullptr);
                if (mode != 5)
                    b.addDecoration(iface, kIROp_ComInterfaceDecoration);
                ty = iface;
                if (mode == 7)
                    ty = b.getType(kIROp_ComPtrType, iface);
                break;
            }
        case 8:
            ty = b.getOptionalType(i);
            break;
        case 9:
            ty = b.getOptionalType(b.getType(kIROp_PtrType, i));
            break;
        case 10:
            {
                auto resource = b.getType(kIROp_SamplerStateType);
                auto tuple = b.getTupleType(i, resource);
                auto s = b.createStructType();
                b.createStructField(s, b.createStructKey(), tuple);
                ty = s;
                break;
            }
        case 11:
            ty = b.getType(kIROp_SamplerStateType);
            break;
        case 12:
            ty = b.getAttributedType(b.getType(kIROp_PtrType, i), 0, nullptr);
            break;
        }
        auto opt = b.getOptionalType(ty);
        auto f = b.createFunc();
        IRType* params[] = {ty, opt};
        f->setFullType(b.getFuncType(2, params, ty));
        b.setInsertInto(f);
        b.emitBlock();
        auto value = b.emitParam(ty);
        auto input = b.emitParam(opt);
        auto some = b.emitMakeOptionalValue(opt, value);
        some->sourceLoc = loc(0);
        auto none = b.emitMakeOptionalNone(opt);
        none->sourceLoc = loc(5);
        for (IRInst* arg : {(IRInst*)input, some, none})
        {
            b.emitOptionalHasValue(arg);
            auto extracted = b.emitGetOptionalValue(arg);
            if (mode == 8 || mode == 9)
                b.emitOptionalHasValue(extracted);
        }
        b.emitReturn(b.emitGetOptionalValue(some));
        lowerOptionalType(m, &sink);
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseVoidCleanup()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 2; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto v = b.getVoidType();
        auto one = b.getIntValue(1);
        auto zero = b.getIntValue(0);
        auto two = b.getIntValue(2);
        auto s = b.createStructType();
        auto first = b.createStructKey();
        auto skip = b.createStructKey();
        b.createStructField(s, first, i);
        b.createStructField(s, skip, v);
        IRType* params[] = {i, v, i, v};
        auto sig = mode == 0 ? b.getFuncType(4, params, v)
                             : b.getFuncType(4, params, v, b.getAttr(kIROp_NoDiffAttr));
        auto f = b.createFunc();
        f->setFullType(sig);
        auto source = b.emitDebugSource(toSlice("void.slang"), toSlice("void"), false);
        auto scope = b.emitDebugFunction(b.getStringValue(toSlice("test")), one, zero, source, sig);
        b.setInsertInto(f);
        b.emitBlock();
        auto a = b.emitParam(i);
        auto removed = b.emitParam(v);
        auto c = b.emitParam(i);
        auto last = b.emitParam(v);
        auto address = b.emitVar(i);
        auto before = b.emitDebugVar(i, source, one, zero, scope, zero);
        b.emitDebugValue(before, a);
        auto erased = b.emitDebugVar(i, source, one, zero, scope, one);
        b.emitDebugValue(erased, a);
        auto declaration = b.emitDebugDeclare(erased, address);
        if (mode == 1)
        {
            b.emitLoad(erased);
            b.addDecoration(before, kIROp_DependsOnDecoration, declaration);
        }
        auto after = b.emitDebugVar(i, source, one, zero, scope, two);
        b.emitDebugValue(after, c);
        b.emitDebugValue(after, last);
        auto local = b.emitDebugVar(b.getType(kIROp_PtrType, v), source, one, zero, scope, nullptr);
        b.emitDebugDeclare(local, address);
        b.emitDebugVar(i, source, one, zero, scope, b.getIntValue(-1));
        b.emitDebugVar(i, source, one, zero, scope, b.getIntValue(9));
        IRInst* values[] = {a, removed};
        auto made = b.emitMakeStruct(s, 2, values);
        auto extract = b.emitFieldExtract(v, made, skip);
        IRInst* args[] = {a, extract, c, last};
        auto call = b.emitCallInst(v, f, 4, args);
        b.emitReturn(call);
        b.setInsertInto(m->getModuleInst());
        auto generic = b.emitGeneric();
        b.setInsertInto(generic);
        b.emitBlock();
        auto arg = b.emitParam(v);
        auto nested = b.createStructType();
        b.createStructField(nested, b.createStructKey(), i);
        b.createStructField(nested, b.createStructKey(), v);
        IRInst* untouched[] = {one, arg};
        b.emitReturn(b.emitMakeStruct(nested, 2, untouched));
        cleanUpVoidType(m);
        if (mode == 1)
            std::cout << (declaration->getParent() == nullptr)
                      << (declaration->getOperand(0) == nullptr) << '\n';
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseFuncProperties()
{
    RefPtr<Session> session = new Session();
    session->init();
    auto m = IRModule::create(session);
    IRBuilder b(m);
    b.setInsertInto(m->getModuleInst());
    auto i = b.getIntType();
    auto sig = b.getFuncType(0, nullptr, i);
    auto one = b.getIntValue(1);
    auto global = b.createGlobalVar(i);
    auto buffer = b.createGlobalParam(b.getType(kIROp_HLSLStructuredBufferType, i));
    IRFunc* funcs[18];
    for (auto& f : funcs)
    {
        f = b.createFunc();
        f->setFullType(sig);
    }
    b.addDecoration(funcs[8], kIROp_ReadNoneDecoration);
    b.addDecoration(funcs[9], kIROp_NoSideEffectDecoration);
    b.addTargetIntrinsicDecoration(funcs[10], CapabilitySet(), toSlice("target"));
    auto generic = b.emitGeneric();
    b.setInsertInto(generic);
    b.emitBlock();
    auto nested = b.createFunc();
    nested->setFullType(sig);
    b.emitReturn(nested);
    b.setInsertInto(nested);
    b.emitBlock();
    b.emitReturn(one);
    b.setInsertInto(m->getModuleInst());
    auto spec = b.emitSpecializeInst(sig, generic, 0, nullptr);
    auto container = b.emitGeneric();
    b.setInsertInto(container);
    auto block = b.emitBlock();
    auto hidden = [&](IRInst* callee)
    {
        b.setInsertInto(block);
        auto f = b.createFunc();
        f->setFullType(sig);
        b.setInsertInto(f);
        b.emitBlock();
        b.emitReturn(b.emitCallInst(i, callee, 0, nullptr));
        return f;
    };
    auto viaSpec = hidden(spec);
    auto viaCall = hidden(funcs[2]);
    b.setInsertInto(block);
    b.emitReturn(one);
    for (int n = 0; n < 18; ++n)
    {
        if (n == 8 || n == 9 || n == 11)
            continue;
        b.setInsertInto(funcs[n]);
        b.emitBlock();
        IRInst* result = one;
        auto call = [&](IRInst* callee) { return b.emitCallInst(i, callee, 0, nullptr); };
        switch (n)
        {
        case 0:
        case 1:
        case 3:
            result = call(funcs[n + 1]);
            break;
        case 2:
            {
                auto local = b.emitVar(i);
                b.emitStore(local, one);
                result = b.emitLoad(local);
                break;
            }
        case 4:
            result = b.emitLoad(global);
            break;
        case 5:
            b.emitStore(global, one);
            break;
        case 6:
            result = call(funcs[8]);
            break;
        case 7:
            result = call(funcs[9]);
            break;
        case 12:
            result = call(spec);
            break;
        case 13:
            result = call(funcs[13]);
            break;
        case 14:
            result = call(funcs[11]);
            break;
        case 15:
            {
                IRInst* args[] = {buffer, one};
                result = b.emitIntrinsicInst(i, kIROp_StructuredBufferLoad, 2, args);
                break;
            }
        case 16:
            result = call(funcs[10]);
            break;
        case 17:
            result = call(funcs[5]);
            break;
        }
        b.emitReturn(result);
    }
    auto print = [&](bool changed)
    {
        std::cout << changed;
        auto flags = [](IRFunc* f)
        {
            std::cout << ' ' << (f->findDecoration<IRReadNoneDecoration>() != nullptr)
                      << (f->findDecoration<IRNoSideEffectDecoration>() != nullptr);
        };
        for (auto f : funcs)
            flags(f);
        flags(nested);
        flags(viaSpec);
        flags(viaCall);
        std::cout << '\n';
    };
    print(propagateFuncProperties(m));
    print(propagateFuncProperties(m));
    print(propagatePropertiesForSingleFunc(m, funcs[11]));
    print(propagatePropertiesForSingleFunc(m, funcs[11]));
    print(propagateFuncProperties(m));
    return 0;
}

static int exerciseBinaryOps()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("binary.slang"),
        String("matrix\nx / y\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = SourceLoc::fromRaw(view->getRange().begin.getRaw() + 9);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (auto format :
         {CodeGenTarget::Metal, CodeGenTarget::WGSL, CodeGenTarget::WGSLSPIRVAssembly})
    {
        DiagnosticSink sink(&sources, nullptr);
        TargetRequest req(linkage, format);
        TargetProgram target(program, &req);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto u = b.getUIntType();
        auto fp = b.getFloatType();
        auto boolean = b.getBoolType();
        auto wide = b.getType(kIROp_IntPtrType);
        auto narrow = b.getType(kIROp_Int16Type);
        auto two = b.getIntValue(2);
        auto three = b.getIntValue(3);
        auto layout = b.getIntValue(1);
        auto vi = b.getVectorType(i, 3);
        auto vu = b.getVectorType(u, 3);
        auto vb = b.getVectorType(boolean, 3);
        auto attributed = b.getAttributedType(vi, 0, nullptr);
        auto matrix = [&](IRType* element)
        {
            IRInst* args[] = {element, two, three, layout};
            return b.getType(kIROp_MatrixType, 4, args);
        };
        auto mi = matrix(i);
        auto mf = matrix(fp);
        auto mb = matrix(boolean);
        auto arr = b.getArrayTypeBase(kIROp_ArrayType, vb, two);
        auto exercise = [&](IROp op, IRType* result, IRType* left, IRType* right)
        {
            b.setInsertInto(m->getModuleInst());
            IRType* params[] = {left, right};
            auto sig = b.getFuncType(2, params, result);
            auto f = b.createFunc();
            f->setFullType(sig);
            b.setInsertInto(f);
            b.emitBlock();
            IRInst* args[] = {b.emitParam(left), b.emitParam(right)};
            auto inst = b.emitIntrinsicInst(result, op, 2, args);
            inst->sourceLoc = loc;
            if (op == kIROp_Div)
                b.addDecoration(inst, kIROp_PreciseDecoration);
            b.emitReturn(inst);
            if (op != kIROp_And && op != kIROp_Or)
                legalizeBinaryOp(inst, &sink, &target);
            else if (format == CodeGenTarget::Metal)
                legalizeLogicalAndOr(f, &target);
        };
        exercise(kIROp_Lsh, i, i, i);
        exercise(kIROp_Rsh, vi, vi, i);
        exercise(kIROp_Lsh, vi, i, vi);
        exercise(kIROp_Lsh, mi, mi, i);
        exercise(kIROp_Rsh, mi, mi, mi);
        exercise(kIROp_Rsh, vi, vi, vu);
        exercise(kIROp_Add, vi, vi, i);
        exercise(kIROp_Add, vi, attributed, i);
        exercise(kIROp_Rsh, vi, vi, attributed);
        exercise(kIROp_Mul, mf, fp, mf);
        exercise(kIROp_Add, u, i, u);
        exercise(kIROp_Sub, u, u, i);
        exercise(kIROp_Mul, i, i, i);
        exercise(kIROp_Div, mf, mf, fp);
        exercise(kIROp_Div, mf, mf, mf);
        exercise(kIROp_Div, mf, fp, mf);
        exercise(kIROp_Rsh, wide, wide, wide);
        exercise(kIROp_And, vi, vi, vi);
        exercise(kIROp_Or, vb, vi, vb);
        exercise(kIROp_Or, vi, vb, vi);
        exercise(kIROp_And, boolean, boolean, boolean);
        exercise(kIROp_Or, mb, mb, mb);
        exercise(kIROp_And, arr, arr, arr);
        exercise(kIROp_Or, arr, arr, arr);
        exercise(kIROp_Rsh, i, i, u);
        exercise(kIROp_Add, u, narrow, u);
        exercise(kIROp_Lsh, mi, i, mi);
        if (format != CodeGenTarget::Metal)
            legalizeLogicalAndOr(m, &target);
        std::cout << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exercisePhiAllocation()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file =
        sources.createSourceFileWithString(PathInfo::makeFromString("phi.slang"), String("phi\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    for (int mode = 0; mode <= 12; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto vec = b.getVectorType(i, 2);
        auto ptr = b.getType(kIROp_PtrType, i);
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto f = b.createFunc();
        IRType* params[] = {i, i, vec, ptr};
        f->setFullType(b.getFuncType(4, params, i));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto a = b.emitParam(i);
        auto c = b.emitParam(i);
        auto original = b.emitParam(vec);
        auto address = b.emitParam(ptr);
        List<IRInst*> tracked;
        if (mode == 8)
            b.emitReturn(a);
        else if (mode > 8)
        {
            auto left = b.emitBlock();
            auto right = b.emitBlock();
            auto join = b.emitBlock();
            b.setInsertInto(entry);
            b.emitIfElse(b.getBoolValue(true), left, right, join);
            for (auto block : {left, right})
            {
                b.setInsertInto(block);
                auto update = b.emitUpdateElement(original, zero, block == left ? a : c);
                if (mode == 12 && block == left)
                    update->setOperand(0, nullptr);
                tracked.add(update);
                b.emitBranch(join, 1, &update);
            }
            b.setInsertInto(join);
            auto merged = b.emitParam(vec);
            tracked.add(merged);
            b.emitReturn(b.emitElementExtract(merged, zero));
        }
        else
        {
            auto header = b.emitBlock();
            auto latch = b.emitBlock();
            auto exit = b.emitBlock();
            b.setInsertInto(entry);
            IRInst* undef =
                mode & 1 ? (IRInst*)b.getPoison(i) : (IRInst*)b.emitLoadFromUninitializedMemory(i);
            IRInst* start[] = {a, address, c, original, undef, mode < 4 ? nullptr : one};
            b.emitLoop(header, exit, latch, 6, start);
            b.setInsertInto(header);
            auto x = b.emitParam(i);
            auto p = b.emitParam(ptr);
            auto y = b.emitParam(i);
            auto v = b.emitParam(vec);
            auto z = b.emitParam(i);
            auto keep = b.emitParam(i);
            b.addNameHintDecoration(x, toSlice("first"));
            b.addNameHintDecoration(y, toSlice("second"));
            b.addNameHintDecoration(v, toSlice("data"));
            x->sourceLoc = view->getRange().begin;
            p->sourceLoc = view->getRange().begin;
            for (IRInst* item : {x, p, y, v, z, keep})
                tracked.add(item);
            auto sum = b.emitAdd(i, x, y);
            b.emitBranch(b.getBoolValue(false), latch, exit);
            b.setInsertInto(latch);
            auto update = b.emitUpdateElement(v, zero, x);
            auto next = b.emitUpdateElement(update, one, y);
            b.addNameHintDecoration(next, toSlice("data"));
            tracked.add(update);
            tracked.add(next);
            IRInst* back[] = {y, p, x, next, x, keep};
            b.emitBranch(header, 6, back);
            b.setInsertInto(exit);
            auto scalar = b.emitElementExtract(v, one);
            auto fromPtr = b.emitLoad(p);
            auto result = b.emitAdd(i, sum, z);
            result = b.emitAdd(i, result, keep);
            result = b.emitAdd(i, result, scalar);
            b.emitReturn(b.emitAdd(i, result, fromPtr));
        }
        PhiEliminationOptions options;
        options.useRegisterAllocation = (mode & 1) == 0;
        options.preserveScalarAndCompositePhis = (mode & 2) != 0;
        auto live = (mode & 4) ? LivenessMode::Enabled : LivenessMode::Disabled;
        auto oldDom = computeDominatorTree(f);
        auto dom = oldDom;
        auto regs = allocateRegistersForFunc(f, dom, options);
        std::cout << mode << ' ' << (dom == oldDom) << ' ' << regs.mapInstToRegister.getCount();
        for (auto& group : regs.mapTypeToRegisterList)
        {
            std::cout << " |" << int(group.key->getOp());
            for (auto reg : group.value)
            {
                std::cout << " [";
                for (auto inst : reg->insts)
                {
                    RefPtr<RegisterInfo> found;
                    regs.mapInstToRegister.tryGetValue(inst, found);
                    std::cout << tracked.indexOf(inst) << ':' << (found == reg) << ',';
                }
                std::cout << ']';
            }
        }
        std::cout << '\n';
        if (mode & 4)
            eliminatePhisInFunc(live, m, f, options);
        else
            eliminatePhis(m, live, options);
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseValueExtraction()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest req(linkage, CodeGenTarget::WGSL);
    TargetProgram target(program, &req);
    auto m = IRModule::create(session);
    IRBuilder b(m);
    b.setInsertInto(m->getModuleInst());
    auto byte = b.getUInt8Type();
    auto halfWord = b.getUInt16Type();
    auto word = b.getUIntType();
    auto wide = b.getUInt64Type();
    auto fp = b.getFloatType();
    auto two = b.getIntValue(2);
    auto three = b.getIntValue(3);
    auto record = b.createStructType();
    for (IRType* ty : {(IRType*)byte, (IRType*)word, (IRType*)halfWord})
        b.createStructField(record, b.createStructKey(), ty);
    auto records = b.getArrayTypeBase(kIROp_ArrayType, record, two);
    auto bytes = b.getVectorType(byte, 4);
    auto vector = b.getVectorType(fp, 3);
    auto array = b.getArrayTypeBase(kIROp_ArrayType, vector, two);
    IRInst* dims[] = {fp, two, three, b.getIntValue(1)};
    auto matrix = b.getType(kIROp_MatrixType, 4, dims);
    dims[3] = b.getIntValue(SLANG_MATRIX_LAYOUT_COLUMN_MAJOR);
    auto columnMajor = b.getType(kIROp_MatrixType, 4, dims);
    auto stringType = b.getType(kIROp_StringType);
    auto run = [&](IRType* ty, uint32_t offset, uint32_t size)
    {
        b.setInsertInto(m->getModuleInst());
        auto f = b.createFunc();
        b.setInsertInto(f);
        b.emitBlock();
        auto src = b.emitParam(ty);
        auto result = extractValueAtOffset(b, &target, src, offset, size);
        f->setFullType(b.getFuncType(1, &ty, result ? result->getDataType() : b.getVoidType()));
        if (result)
            b.emitReturn(result);
        else
            b.emitReturn();
        showFunction(f, sources);
    };
    run(byte, 0, 1);
    run(halfWord, 0, 2);
    run(word, 0, 1);
    run(word, 1, 1);
    run(word, 1, 3);
    run(word, 4, 1);
    run(wide, 0, 8);
    run(wide, 5, 1);
    run(wide, 2, 4);
    run(wide, 6, 2);
    run(record, 0, 4);
    run(record, 1, 2);
    run(record, 3, 1);
    run(record, 4, 4);
    run(record, 6, 4);
    run(records, 10, 4);
    run(records, 12, 8);
    run(bytes, 0, 4);
    run(vector, 1, 8);
    run(array, 11, 4);
    run(matrix, 12, 4);
    run(matrix, 8, 8);
    run(matrix, 20, 4);
    run(matrix, 21, 4);
    run(columnMajor, 12, 4);
    run(stringType, 0, 4);
    showFunction(m->getModuleInst(), sources);
    return 0;
}

static int exerciseBitCasts()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("bitcast.slang"),
        String("bit_cast\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    int mode = 0;
    for (auto format :
         {CodeGenTarget::HLSL,
          CodeGenTarget::WGSL,
          CodeGenTarget::SPIRV,
          CodeGenTarget::SPIRVAssembly,
          CodeGenTarget::SPIRV})
    {
        DiagnosticSink sink(&sources, nullptr);
        TargetRequest req(linkage, format);
        if (mode == 2)
            req.getOptionSet().setProfile(Profile::SPIRV_LIB_1_4);
        if (mode == 3)
            req.getOptionSet().setProfile(Profile::SPIRV_LIB_1_5);
        if (mode == 4)
            req.getOptionSet().set(CompilerOptionName::EmitSpirvMethod, SLANG_EMIT_SPIRV_VIA_GLSL);
        TargetProgram target(program, &req);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getType(kIROp_IntType);
        auto u = b.getType(kIROp_UIntType);
        auto fp = b.getType(kIROp_FloatType);
        auto h = b.getType(kIROp_HalfType);
        auto byte = b.getType(kIROp_UInt8Type);
        auto wide = b.getType(kIROp_UInt64Type);
        auto small = b.getType(kIROp_UInt16Type);
        auto sampler = b.getType(kIROp_SamplerStateType);
        auto raw = b.getType(kIROp_RawPointerType);
        auto word = b.getType(kIROp_IntPtrType);
        auto flag = b.getType(kIROp_BoolType);
        auto bf = b.getType(kIROp_BFloat16Type);
        auto e4 = b.getType(kIROp_FloatE4M3Type);
        auto e5 = b.getType(kIROp_FloatE5M2Type);
        auto dbl = b.getType(kIROp_DoubleType);
        auto s8 = b.getType(kIROp_Int8Type);
        auto s16 = b.getType(kIROp_Int16Type);
        auto s64 = b.getType(kIROp_Int64Type);
        auto uw = b.getType(kIROp_UIntPtrType);
        auto half2 = b.getVectorType(h, 2);
        auto half4 = b.getVectorType(h, 4);
        auto uint2 = b.getVectorType(u, 2);
        auto float2 = b.getVectorType(fp, 2);
        auto quad = b.getVectorType(byte, 4);
        auto small4 = b.getVectorType(small, 4);
        auto vector = b.getVectorType(fp, 6);
        auto bfpair = b.getVectorType(bf, 2);
        auto record = b.createStructType();
        b.createStructField(record, b.createStructKey(), half2);
        b.createStructField(record, b.createStructKey(), fp);
        auto fp8pair = b.createStructType();
        b.createStructField(fp8pair, b.createStructKey(), e4);
        b.createStructField(fp8pair, b.createStructKey(), e5);
        b.createStructField(fp8pair, b.createStructKey(), small);
        auto ints = b.createStructType();
        b.createStructField(ints, b.createStructKey(), s8);
        b.createStructField(ints, b.createStructKey(), s16);
        auto arr = b.getArrayTypeBase(kIROp_ArrayType, float2, b.getIntValue(3));
        IRInst* dims[] = {fp, b.getIntValue(2), b.getIntValue(3), b.getIntValue(1)};
        auto matrix = b.getType(kIROp_MatrixType, 4, dims);
        auto ptr = b.getType(kIROp_PtrType, i);
        auto floatptr = b.getType(kIROp_PtrType, fp);
        auto untyped = b.getType(kIROp_PtrType, (IRInst*)nullptr);
        auto atomicNull = b.getType(kIROp_AtomicType, (IRInst*)nullptr);
        auto atomicUntyped = b.getType(kIROp_PtrType, atomicNull);
        auto atomicptr = b.getType(kIROp_PtrType, b.getType(kIROp_AtomicType, i));
        auto storage = b.getPtrType(i, AddressSpace::StorageBuffer);
        auto structured = b.getType(kIROp_HLSLStructuredBufferType, i);
        auto constant = b.getType(kIROp_ConstantBufferType, i);
        auto sig = b.getFuncType(0, nullptr, i);
        auto run = [&](IRType* from, IRType* to)
        {
            b.setInsertInto(m->getModuleInst());
            auto funcTy = b.getFuncType(1, &from, to);
            auto f = b.createFunc();
            f->setFullType(funcTy);
            b.setInsertInto(f);
            b.emitBlock();
            auto value = b.emitBitCast(to, b.emitParam(from));
            value->sourceLoc = view->getRange().begin;
            b.emitReturn(value);
        };
        run(u, fp);
        run(u, wide);
        run(u, half2);
        run(half2, i);
        run(fp, half2);
        run(half4, uint2);
        run(float2, half4);
        run(half4, wide);
        run(wide, half4);
        run(uint2, float2);
        run(uint2, uint2);
        run(uint2, record);
        run(record, wide);
        run(record, float2);
        run(arr, matrix);
        run(matrix, arr);
        run(matrix, vector);
        run(vector, matrix);
        run(quad, u);
        run(u, quad);
        run(u, float2);
        run(float2, i);
        run(small4, ptr);
        run(ptr, small4);
        run(ptr, uint2);
        run(uint2, ptr);
        run(ptr, wide);
        run(wide, ptr);
        run(ptr, floatptr);
        run(untyped, floatptr);
        run(atomicUntyped, untyped);
        run(ptr, atomicptr);
        run(atomicptr, floatptr);
        run(ptr, storage);
        run(sampler, u);
        run(u, structured);
        run(constant, wide);
        run(uint2, raw);
        run(uint2, word);
        run(uint2, uw);
        run(quad, flag);
        run(quad, bfpair);
        run(quad, fp8pair);
        run(quad, ints);
        run(uint2, dbl);
        run(uint2, s64);
        run(uint2, sig);
        run(sig, uint2);
        b.setInsertInto(m->getModuleInst());
        auto generic = b.emitGeneric();
        b.setInsertInto(generic);
        b.emitBlock();
        b.emitReturn(b.emitBitCast(half4, b.emitParam(wide)));
        lowerBitCast(m, &target, &sink);
        std::cout << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(m->getModuleInst(), sources);
        ++mode;
    }
    return 0;
}

static int exerciseExistentialSlots()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("slots.slang"),
        String("first\nsecond\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto location = [&](int offset)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + offset); };
    for (int mode = 0; mode < 5; mode++)
    {
        DiagnosticSink sink(&sources, nullptr);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto fp = b.getFloatType();
        auto iface = b.createInterfaceType(0, nullptr);
        auto wi = b.createWitnessTable(iface, i);
        auto wf = b.createWitnessTable(iface, fp);
        auto dynamic = b.getType(kIROp_DynamicType);
        auto pair = b.createStructType();
        b.createStructField(pair, b.createStructKey(), iface);
        b.createStructField(pair, b.createStructKey(), iface);
        auto global = b.createGlobalParam(iface);
        b.addDecoration(global, kIROp_BindExistentialSlotsDecoration, i, wi);
        auto aggregate = b.createGlobalParam(pair);
        b.addDecoration(aggregate, kIROp_BindExistentialSlotsDecoration, i, wi, fp, wf);
        auto other = b.createGlobalParam(iface);
        b.addDecoration(other, kIROp_BindExistentialSlotsDecoration, dynamic, wi);
        auto plain = b.createGlobalParam(iface);
        auto rated = b.createGlobalParam(b.getRateQualifiedType(b.getConstExprRate(), pair));
        b.addDecoration(rated, kIROp_BindExistentialSlotsDecoration, i, wi, fp, wf);
        auto raw = b.createGlobalParam(nullptr);
        if (mode == 4)
            b.addDecoration(raw, kIROp_BindExistentialSlotsDecoration);
        else
            b.addDecoration(raw, kIROp_BindExistentialSlotsDecoration, fp, wf);
        auto name = b.getStringValue(toSlice("main"));
        auto stage = b.getIntValue((IRIntegerValue)Stage::Compute);
        auto f = b.createFunc();
        IRType* types[] = {iface, i, pair, iface, iface, iface, iface};
        f->setFullType(b.getFuncType(7, types, iface));
        b.addDecoration(f, kIROp_DependsOnDecoration, global);
        if (mode != 3)
            b.addDecoration(f, kIROp_EntryPointDecoration, stage, name, name);
        IRInst* args[] = {fp, wf, i, wi, fp, wf, dynamic, wi};
        if (mode != 1)
            b.addDecoration(f, kIROp_BindExistentialSlotsDecoration, args, mode == 2 ? 5 : 8);
        using Kind = LayoutResourceKind;
        auto layout = [&](int count, int offset)
        {
            List<IRInst*> attrs;
            if (count)
                attrs.add(
                    b.getTypeSizeAttr(Kind::ExistentialTypeParam, LayoutSize::fromRaw(count)));
            auto type = b.getTypeLayout(kIROp_TypeLayoutBase, attrs);
            List<IRInst*> values;
            values.add(type);
            if (offset >= 0)
                values.add(b.getVarOffsetAttr(Kind::ExistentialTypeParam, offset));
            return b.getVarLayout(values);
        };
        auto single = layout(1, 9);
        auto multi = layout(2, 45);
        auto noOffset = layout(1, -1);
        auto noSize = layout(0, 19);
        IRInst* fields[] = {global, single};
        b.getAttr(kIROp_StructFieldLayoutAttr, 2, fields);
        List<IRInst*> layoutArgs;
        layoutArgs.add(global);
        b.getTypeLayout(kIROp_PointerTypeLayout, layoutArgs);
        b.setInsertInto(f);
        b.emitBlock();
        auto a = b.emitParam(iface);
        b.addLayoutDecoration(a, single);
        a->sourceLoc = location(0);
        auto unused = b.emitParam(i);
        auto c = b.emitParam(pair);
        b.addLayoutDecoration(c, multi);
        c->sourceLoc = location(6);
        auto d = b.emitParam(iface);
        b.addLayoutDecoration(d, noOffset);
        auto e = b.emitParam(iface);
        b.addLayoutDecoration(e, single->getTypeLayout());
        auto g = b.emitParam(iface);
        b.addLayoutDecoration(g, noSize);
        auto last = b.emitParam(iface);
        b.addLayoutDecoration(last, single);
        IRInst* inputs[] =
            {global, a, global, aggregate, c, a, other, plain, d, e, g, last, unused};
        b.emitMakeTuple(13, inputs);
        auto first = b.emitBitCast(i, raw);
        auto second = b.emitBitCast(fp, raw);
        b.emitBitCast(i, rated);
        b.emitReturn(a);
        if (mode == 4)
            b.addDecoration(plain, kIROp_BindExistentialSlotsDecoration);
        bool aborted = false;
        try
        {
            bindExistentialSlots(m, &sink);
        }
        catch (const AbortCompilationException&)
        {
            aborted = true;
        }
        for (auto use = raw->firstUse; use; use = use->nextUse)
            std::cout << (use->getUser() == first ? 'a' : use->getUser() == second ? 'b' : 'w');
        std::cout << aborted << ' ' << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseDebugStores()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 5; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto v = b.getVoidType();
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto sampler = b.getType(kIROp_SamplerComparisonStateType);
        auto opaque = b.getAttributedType(sampler, 0, nullptr);
        auto samplers = b.getArrayTypeBase(kIROp_ArrayType, sampler, two);
        auto buffer = b.getType(kIROp_HLSLStructuredBufferType, i);
        auto vec = b.getVectorType(i, 2);
        auto record = b.createStructType();
        auto key = b.createStructKey();
        b.createStructField(record, key, vec);
        auto ref = b.getType(kIROp_RefParamType, record);
        auto out = b.getType(kIROp_OutParamType, i);
        auto inout = b.getType(kIROp_BorrowInOutParamType, i);
        auto borrow = b.getType(kIROp_BorrowInParamType, i);
        auto ptr = b.getType(kIROp_PtrType, i);
        IRInst* patchArgs[] = {i, two};
        auto patch = b.getType(kIROp_HLSLInputPatchType, 2, patchArgs);
        auto stream = b.getType(kIROp_HLSLTriangleStreamType, sampler);
        auto unsized = b.getType(kIROp_UnsizedArrayType, i);
        DebugValueStoreContext ctx;
        IRType* cases[] = {
            v,
            i,
            sampler,
            opaque,
            samplers,
            buffer,
            vec,
            record,
            ref,
            out,
            inout,
            borrow,
            ptr,
            patch,
            stream,
            unsized};
        for (auto ty : cases)
            std::cout << ctx.isDebuggableType(ty) << ctx.isDebugVarTypeSupported(ty);
        std::cout << ctx.isTypeKind(nullptr) << ctx.isTypeKind(i) << ctx.isTypeKind(b.getTypeKind())
                  << '\n';
        auto typeGeneric = b.emitGeneric();
        b.setInsertInto(typeGeneric);
        b.emitBlock();
        b.emitParam(i);
        auto typeParam = b.emitParam(b.getTypeKind());
        b.emitParam(b.getTypeKind());
        b.emitReturn(record);
        b.setInsertInto(m->getModuleInst());
        auto tag = b.getType(kIROp_UInt16Type);
        IRInst* substitutions[] = {one, tag, sampler};
        auto spec = b.emitSpecializeInst(b.getTypeKind(), typeGeneric, 3, substitutions);
        std::cout << ctx.isDebuggableType((IRType*)typeParam)
                  << ctx.isDebuggableType((IRType*)spec)
                  << ctx.m_mapTypeToDebugability.containsKey(tag) << '\n';
        auto helper = b.createFunc();
        IRType* helperTypes[] = {ptr, ptr, i};
        helper->setFullType(b.getFuncType(3, helperTypes, v));
        if (mode == 4)
        {
            auto generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
        }
        auto f = b.createFunc();
        if (mode == 4)
        {
            b.emitReturn(f);
            b.setInsertInto(m->getModuleInst());
        }
        IRType* types[] = {i, sampler, ref, out, inout, borrow};
        auto sig = b.getFuncType(6, types, v);
        f->setFullType(sig);
        auto source = b.emitDebugSource(toSlice("variable.slang"), toSlice("value"), false);
        auto scope = b.emitDebugFunction(b.getStringValue(toSlice("f")), one, zero, source, sig);
        if (mode != 3)
        {
            b.addDecoration(f, kIROp_DebugFuncDecoration, scope);
            b.addDecoration(f, kIROp_DebugLocationDecoration, source, one, zero);
        }
        b.setInsertInto(f);
        b.emitBlock();
        auto input = b.emitParam(i);
        auto handle = b.emitParam(sampler);
        auto object = b.emitParam(ref);
        auto write = b.emitParam(out);
        auto both = b.emitParam(inout);
        auto read = b.emitParam(borrow);
        b.addNameHintDecoration(input, toSlice("input"));
        b.addNameHintDecoration(object, toSlice("object"));
        b.addDecoration(object, kIROp_DebugLocationDecoration, source, two, one, scope);
        auto proxy = b.emitVar(i);
        b.addDecoration(proxy, kIROp_InParamProxyVarDecoration, input);
        b.emitStore(proxy, input);
        auto local = b.emitVar(i);
        b.addNameHintDecoration(local, toSlice("local"));
        b.addDecoration(
            local,
            kIROp_DebugLocationDecoration,
            mode == 4 ? nullptr : source,
            two,
            mode == 4 ? nullptr : zero,
            scope);
        b.emitStore(local, input);
        b.emitStore(local, nullptr);
        auto state = b.emitVar(sampler);
        b.addDecoration(state, kIROp_DebugLocationDecoration, source, one, one, scope);
        b.emitStore(state, handle);
        auto skipped = b.emitVar(samplers);
        b.addDecoration(skipped, kIROp_DebugLocationDecoration, source, two, one, scope);
        auto field = b.emitFieldAddress(object, key);
        auto lane = b.emitElementAddress(field, one);
        b.emitStore(lane, input);
        IRInst* indices[] = {zero};
        b.emitSwizzledStore(field, input, 1, indices);
        b.emitStore(write, input);
        b.emitStore(both, b.emitLoad(read));
        IRInst* args[] = {lane, local, input};
        b.emitCallInst(v, helper, 3, args);
        auto ret = b.emitReturn();
        if (mode == 1)
            ctx.insertDebugValueStore(f);
        else
            insertDebugValueStore(ctx, m);
        b.setInsertBefore(ret);
        auto extra = b.emitDebugVar(i, source, one, zero, scope);
        b.emitDebugDeclare(extra, proxy);
        b.emitDebugDeclare(extra, local);
        b.emitDebugValue(extra, input);
        showFunction(f, sources);
        resolveDebugDeclares(
            m,
            [&](IRDebugDeclare* declaration)
            {
                auto address = declaration->getAddress();
                std::cout
                    << (address == proxy    ? 'p'
                        : address == local  ? 'l'
                        : address == object ? 'o'
                        : address == both   ? 'b'
                        : address == write  ? 'w'
                                            : 'r');
                return mode == 0 || (mode == 2 && address != local && address != both);
            });
        std::cout << '\n';
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseSelectionWarnings()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("selection.slang"),
        String("select\nconsume\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = view->getRange().begin;
    auto useLoc = SourceLoc::fromRaw(loc.getRaw() + 7);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    DiagnosticSink sink(&sources, nullptr);
    TargetRequest req(linkage, CodeGenTarget::HLSL);
    req.setTargetCaps(CapabilitySet(Slang::CapabilityName::hlsl));
    TargetProgram target(program, &req);
    CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
    CodeGenContext context(&shared);
    auto m = IRModule::create(session);
    auto check = [&](IRInst* consumer)
    {
        diagnoseResourceSelectionDispatch(&context, consumer);
        std::cout << sink.outputBuffer.getLength() << ' ';
    };
    // The ordinary classifier only reads the opcode. Build the traversed shapes below.
    for (int n = 0; n < kIROpCount; ++n)
    {
        auto op = IROp(n);
        if (op == kIROp_Call || op == kIROp_SPIRVAsm || op == kIROp_AttributedType)
            continue;
        auto inst = m->_allocateInst(op, 0);
        inst->sourceLoc = loc;
        check(inst);
    }
    IRBuilder b(m);
    b.setInsertInto(m->getModuleInst());
    auto i = b.getIntType();
    auto sig = b.getFuncType(0, nullptr, i);
    auto func = [&]()
    {
        b.setInsertInto(m->getModuleInst());
        auto f = b.createFunc();
        f->setFullType(sig);
        return f;
    };
    auto caller = func();
    b.setInsertInto(caller);
    auto entry = b.emitBlock();
    auto dynamic = b.emitParam(sig);
    auto assembly = [&](int op)
    {
        b.setInsertInto(entry);
        auto block = b.emitSPIRVAsm(i);
        block->sourceLoc = loc;
        b.setInsertInto(block);
        auto emit = [&](int value)
        {
            IRInst* opcode;
            if (value < 0)
                opcode = b.emitSPIRVAsmOperandTruncate();
            else if (value % 2)
                opcode = b.emitSPIRVAsmOperandLiteral(b.getIntValue(value));
            else
                opcode = b.emitSPIRVAsmOperandEnum(b.getIntValue(value));
            if (value % 3 == 0)
                opcode = b.emitGlobalValueRef(opcode);
            b.emitSPIRVAsmInst(opcode, {});
        };
        emit(op);
        if (op == 9999)
            emit(SpvOpDPdx);
        check(block);
    };
    for (int op = -1; op <= int(SpvOpImageSparseRead); op++)
        assembly(op);
    assembly(9999);
    auto leaf = func();
    auto recursive = func();
    auto indirect = func();
    auto intrinsic = func();
    auto decl = func();
    auto quiet = func();
    auto call = [&](IRInst* callee) { return b.emitCallInst(i, callee, 0, nullptr); };
    auto body = [&](IRFunc* f)
    {
        b.setInsertInto(f);
        b.emitBlock();
    };
    body(leaf);
    b.emitIntrinsicInst(i, kIROp_RequireComputeDerivative, 0, nullptr);
    b.emitReturn(b.getIntValue(1));
    body(recursive);
    call(decl);
    call(indirect);
    b.emitReturn(call(leaf));
    body(indirect);
    b.emitReturn(call(recursive));
    body(intrinsic);
    b.emitReturn(call(leaf));
    b.addTargetIntrinsicDecoration(intrinsic, CapabilitySet(), toSlice("target"));
    body(quiet);
    b.emitReturn(call(quiet));
    b.setInsertInto(m->getModuleInst());
    auto generic = b.emitGeneric();
    b.setInsertInto(generic);
    b.emitBlock();
    b.emitReturn(leaf);
    b.setInsertInto(entry);
    auto specialized = b.emitSpecializeInst(sig, generic, 0, nullptr);
    IRInst* targets[] = {decl, quiet, intrinsic, indirect, dynamic, leaf, specialized};
    for (auto callee : targets)
    {
        auto value = call(callee);
        auto user = b.emitAdd(i, value, value);
        user->sourceLoc = useLoc;
        if (callee == leaf)
            value->sourceLoc = loc;
        check(value);
    }
    std::cout << '\n' << sink.getErrorCount() << '\n';
    std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    return 0;
}

static int exerciseLoopInversion()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("loop.slang"),
        String("while\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    for (int mode = 0; mode < 14; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto f = b.createFunc();
        IRType* arg = i;
        auto sig = b.getFuncType(1, &arg, i);
        f->setFullType(sig);
        auto source = b.emitDebugSource(toSlice("loop.slang"), toSlice("while"), false);
        auto scope = b.emitDebugFunction(b.getStringValue(toSlice("f")), one, zero, source, sig);
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto limit = b.emitParam(i);
        auto header = b.emitBlock();
        bool indirect = mode == 1 || mode == 2 || mode == 5 || mode == 7;
        auto bridge = indirect ? b.emitBlock() : nullptr;
        auto body = b.emitBlock();
        auto alternative = mode == 10 ? b.emitBlock() : nullptr;
        auto latch = (mode == 3 || mode == 7 || mode == 10 || mode == 11) ? b.emitBlock() : header;
        auto exit = b.emitBlock();
        b.setInsertInto(start);
        auto debug = b.emitDebugVar(i, source, one, zero, scope);
        IRInst* initial[] = {zero};
        auto loop = b.emitLoop(header, exit, latch, mode == 9 ? 0 : 1, initial);
        loop->sourceLoc = view->getRange().begin;
        b.addDecoration(loop, kIROp_LoopMaxItersDecoration, one);
        b.setInsertInto(header);
        IRInst* index = zero;
        if (mode != 9)
        {
            index = b.emitParam(i);
            b.addNameHintDecoration(index, toSlice("index"));
        }
        for (int j = 0; j < 4; ++j)
            b.emitDebugNoScope();
        auto value = b.emitAdd(i, index, one);
        b.addNameHintDecoration(value, toSlice("value"));
        auto condition = b.emitLess(value, limit);
        if (mode == 4 || mode == 11 || mode == 13)
            b.emitAdd(i, limit, one);
        if (mode == 4)
            b.emitAdd(i, limit, one);
        if (mode == 13)
            b.emitDebugValue(debug, value);
        auto leave = indirect ? bridge : exit;
        if (mode == 6)
            b.emitBranch(condition, body, exit);
        else if (mode % 2)
            b.emitIfElse(condition, body, leave, body);
        else
            b.emitIfElse(condition, leave, body, mode == 8 ? exit : body);
        if (bridge)
        {
            b.setInsertInto(bridge);
            b.emitDebugNoScope();
            if (mode == 5)
                b.emitAdd(i, limit, one);
            b.emitBranch(exit);
        }
        b.setInsertInto(body);
        auto next = b.emitAdd(i, value, index);
        if (mode == 12)
            b.addDecoration(next, kIROp_DependsOnDecoration, value);
        if (mode == 3)
            b.emitBranch(condition, exit, latch);
        else if (mode == 7)
            b.emitBranch(condition, bridge, latch);
        else if (mode == 10)
        {
            b.emitBranch(condition, latch, alternative);
            b.setInsertInto(alternative);
            b.emitBranch(latch);
        }
        else if (mode == 11)
            b.emitBranch(latch);
        if (latch != header)
            b.setInsertInto(latch);
        {
            IRInst* args[] = {next};
            b.emitBranch(header, mode == 9 ? 0 : 1, args);
        }
        b.setInsertInto(exit);
        b.emitReturn(b.emitAdd(i, value, index));
        std::cout << mode << ' ' << invertLoops(m) << '\n';
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseTuples()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 5; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto v = b.getVoidType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        if (mode == 4)
        {
            IRInst* slot = nullptr;
            auto raw = b.getType(kIROp_TupleType, 1, &slot);
            auto ptr = b.getPtrType(i);
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(1, &raw, v));
            b.setInsertInto(f);
            b.emitBlock();
            auto p = b.emitParam(raw);
            b.emitGetTupleElement(i, p, zero);
            b.emitElementAddress(ptr, b.emitVar(raw), zero);
            b.emitElementAddress(ptr, b.emitVar(raw, AddressSpace::StorageBuffer), zero);
            b.emitReturn();
        }
        else if (mode == 0)
        {
            auto pair = b.getTupleType(i, i);
            auto name = b.getType(kIROp_TupleNameType, b.getStringValue(toSlice("Context")));
            b.addDecoration(name, kIROp_AutodiffParameterContextTypeDecoration);
            auto nested = b.getTupleType(i, pair, name);
            IRInst* dims[] = {nested, two};
            auto array = b.getType(kIROp_ArrayType, 2, dims);
            auto record = b.createStructType();
            auto key = b.createStructKey();
            b.createStructField(record, key, array);
            auto indexed = b.getIndexedFieldKey(pair, 1);
            auto ptr = b.getPtrType(i);
            auto f = b.createFunc();
            IRType* params[] = {pair, record};
            f->setFullType(b.getFuncType(2, params, pair));
            b.setInsertInto(f);
            b.emitBlock();
            auto p = b.emitParam(pair);
            auto r = b.emitParam(record);
            IRInst* args[] = {one, zero};
            auto made = b.emitMakeTuple(pair, 2, args);
            IRInst* members[] = {zero, made};
            auto context = b.emitMakeTuple(nested, 2, members);
            b.emitGetTupleElement(pair, context, one);
            b.emitFieldExtract(i, p, indexed);
            IRInst* path[] = {key, zero, one, zero};
            b.emitUpdateElement(r, ArrayView<IRInst*>(path, 4), two);
            b.emitUpdateElement(p, one, two);
            auto var = b.emitVar(pair);
            b.emitStore(var, made);
            auto addr = b.emitElementAddress(ptr, var, zero);
            b.emitStore(addr, one);
            auto sw = b.emitSwizzle(pair, p, 2, args);
            auto scalar = b.emitSwizzle(i, sw, 1, args);
            auto updated = b.emitSwizzleSet(pair, p, scalar, 1, args);
            auto both = b.emitSwizzleSet(pair, updated, sw, 2, args);
            b.emitSwizzledStore(var, scalar, 1, args);
            b.emitSwizzledStore(var, both, 2, args);
            b.emitReturn(both);
            b.setInsertInto(m->getModuleInst());
            auto generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
            b.emitReturn(b.emitMakeTuple(pair, 2, args));
        }
        else
        {
            auto kind = b.getTypeKind();
            auto witness = b.getType(kIROp_WitnessTableType, v);
            IRInst* members[] = {i, i, i};
            int n = mode == 3 ? 1 : 3;
            auto pack = b.getType(kIROp_TypePack, n, members);
            auto result = b.getType(kIROp_TupleType, n - 1, members);
            auto op = mode == 1 ? kIROp_TrimFirstOfPack : kIROp_TrimLastOfPack;
            auto trim = [&](IRType* ty, IRInst* base)
            {
                auto w = b.emitIntrinsicInst(witness, kIROp_NonEmptyPackWitness, 1, &base);
                IRInst* args[] = {base, w};
                return b.emitIntrinsicInst(ty, op, 2, args);
            };
            trim(kind, pack);
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(1, &pack, result));
            b.setInsertInto(f);
            b.emitBlock();
            auto p = b.emitParam(pack);
            IRInst* values[] = {zero, one, two};
            auto made = b.emitMakeValuePack(pack, n, values);
            trim(result, made);
            b.emitReturn(trim(result, p));
        }
        lowerTuples(m, nullptr);
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseAnyValue()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("conformance.slang"),
        String("interface\nstruct\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = view->getRange().begin;
    auto site = SourceLoc::fromRaw(loc.getRaw() + 10);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest req(linkage, CodeGenTarget::HLSL);
    TargetProgram target(program, &req);
    for (int mode = 0; mode < 11; mode++)
    {
        DiagnosticSink sink(&sources, nullptr);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto two = b.getIntValue(2);
        auto makeInterface = [&](const char* name)
        {
            auto interfaceType = b.createInterfaceType(0, nullptr);
            b.addNameHintDecoration(interfaceType, UnownedStringSlice(name));
            interfaceType->sourceLoc = loc;
            return interfaceType;
        };
        auto a = makeInterface("IA");
        auto c = makeInterface("IC");
        auto d = makeInterface("ID");
        auto record = [&](const char* name, IRType* fieldType)
        {
            auto type = b.createStructType();
            b.addNameHintDecoration(type, UnownedStringSlice(name));
            type->sourceLoc = site;
            b.createStructField(type, b.createStructKey(), fieldType);
            return type;
        };
        auto plain = record("Plain", i);
        auto aa = record("Self", a);
        IRInst* elements[] = {c, two};
        auto ac = record("Array", b.getType(kIROp_ArrayType, 2, elements));
        auto cd = record("Member", d);
        auto da = record("Back", a);
        switch (mode)
        {
        case 0:
            b.createWitnessTable(a, ac);
            b.createWitnessTable(c, cd);
            b.createWitnessTable(d, plain);
            break;
        case 1:
            b.createWitnessTable(a, aa);
            b.createWitnessTable(a, record("SelfAlt", a));
            break;
        case 2:
            b.createWitnessTable(a, plain);
            b.createWitnessTable(a, ac);
            b.createWitnessTable(c, cd);
            b.createWitnessTable(d, da);
            break;
        case 3:
            b.createWitnessTable(a, aa);
            b.createWitnessTable(a, plain);
            break;
        case 4:
            b.addAnyValueSizeDecoration(a, 2);
            b.createWitnessTable(a, plain);
            b.createWitnessTable(a, aa);
            break;
        case 5:
            b.addDecoration(a, kIROp_BuiltinDecoration);
            b.addDecoration(c, kIROp_ComInterfaceDecoration);
            b.createWitnessTable(a, aa);
            b.createWitnessTable(c, ac);
            break;
        case 6:
            b.createWitnessTable(a, record("Indirect", b.getPtrType(a)));
            break;
        case 7:
            b.addAnyValueSizeDecoration(a, 64);
            b.createWitnessTable(a, plain);
            break;
        case 8:
            b.createWitnessTable(a, aa);
            b.createWitnessTable(c, aa);
            b.createWitnessTable(a, plain);
            break;
        case 9:
            {
                auto kind = b.getTypeKind();
                auto generic = b.emitGeneric();
                b.setInsertInto(generic);
                b.emitBlock();
                b.emitReturn(b.emitParam(kind));
                b.setInsertInto(m->getModuleInst());
                IRInst* arg = a;
                auto specialization = b.emitSpecializeInst(kind, generic, 1, &arg);
                IRInst* dims[] = {specialization, two};
                auto array = b.getType(kIROp_ArrayType, 2, dims);
                b.createWitnessTable(a, record("Nested", array));
                break;
            }
        case 10:
            b.createStructField(cd, b.createStructKey(), c);
            b.createWitnessTable(a, cd);
            b.createWitnessTable(c, plain);
            b.createWitnessTable(d, record("Other", i));
            b.addAnyValueSizeDecoration(c, 1);
            b.addAnyValueSizeDecoration(d, 2);
            break;
        }
        diagnoseCircularConformances(m, &sink);
        if (mode != 1 && mode != 2 && mode != 9)
            inferAnyValueSizeWhereNecessary(m, &target, &sink);
        std::cout << mode << ' ' << sink.getErrorCount() << '\n';
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseCudaStorage()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 10; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto scalar = b.getFloatType();
        auto two = b.getIntValue(2);
        auto three = b.getIntValue(3);
        auto layout = b.getIntValue(
            mode == 1 ? SLANG_MATRIX_LAYOUT_COLUMN_MAJOR : SLANG_MATRIX_LAYOUT_ROW_MAJOR);
        IRInst* shape[] = {scalar, two, three, layout};
        auto matrix = b.getType(kIROp_MatrixType, 4, shape);
        auto vector = b.getVectorType(scalar, 3);
        IRInst* elements[] = {vector, two};
        auto array = b.getType(kIROp_ArrayType, 2, elements);
        auto record = b.createStructType();
        b.addNameHintDecoration(record, toSlice("Record"));
        b.addNameHintDecoration(record, toSlice("Tagged"));
        b.createStructField(record, b.createStructKey(), i);
        if (mode == 4)
        {
            b.createStructField(record, b.createStructKey(), matrix);
            b.createStructField(record, b.createStructKey(), array);
            b.createStructField(record, b.createStructKey(), vector);
            b.createStructField(record, b.createStructKey(), array);
        }
        if (mode == 7)
        {
            b.createStructField(record, b.createStructKey(), nullptr);
            b.createStructField(record, b.createStructKey(), vector);
        }
        IRInst* strided[] = {i, two, b.getIntValue(16)};
        auto scalarArray = b.getType(kIROp_ArrayType, 3, strided);
        IRInst* raw[] = {nullptr, two};
        auto rawArray = b.getType(kIROp_ArrayType, 2, raw);
        IRInst* noCount[] = {i, nullptr};
        auto unknown = b.getType(kIROp_ArrayType, 2, noCount);
        IRType* types[] = {
            matrix, matrix, vector, array, record, record, scalarArray, record, rawArray, unknown};

        auto type = types[mode];
        BuiltinTypeLoweringEnv env;
        auto info = lowerType(&env, &b, type, String("_cuda"));
        auto again = lowerType(&env, &b, type, String("_unused"));
        std::cout << mode << ' ' << env.loweredTypes.getCount() << ' '
                  << (info.originalType == type) << (info.loweredType == type)
                  << (info.loweredInnerArrayType != nullptr)
                  << (info.loweredInnerStructKey != nullptr)
                  << (info.convertOriginalToLowered != nullptr)
                  << (info.convertLoweredToOriginal != nullptr)
                  << (info.loweredType == again.loweredType)
                  << (info.convertOriginalToLowered == again.convertOriginalToLowered)
                  << (info.convertLoweredToOriginal == again.convertLoweredToOriginal) << '\n';
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseGlobalValues()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    struct InlineTarget : GlobalInstInliningContextGeneric
    {
        bool isLegalGlobalInstForTarget(IRInst* inst) override
        {
            return inst->getOp() != kIROp_Add && inst->getOp() != kIROp_SPIRVAsm;
        }
        bool isInlinableGlobalInstForTarget(IRInst* inst) override
        {
            return inst->getOp() == kIROp_SPIRVAsm;
        }
        bool shouldBeInlinedForTarget(IRInst* user) override { return user->getOp() == kIROp_Mul; }
        IRInst* getOutsideASM(IRInst* inst) override
        {
            auto parent = inst->getParent();
            return as<IRSPIRVAsm>(parent) ? parent : inst;
        }
    };
    {
        auto m = IRModule::create(session);
        InlineTarget ctx;
        for (int n = 0; n < kIROpCount; ++n)
            std::cout << ctx.isInlinableGlobalInst(m->_allocateInst(IROp(n), 0));
        std::cout << '\n';
    }
    for (int mode = 0; mode < 15; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        IRType* ty = i;
        IRInst* value = nullptr;
        IRFunc* ctor = nullptr;
        IRInst* retained = nullptr;
        IRInst* args[] = {one, two};
        if (mode < 8 || mode == 14)
        {
            auto record = b.createStructType();
            ty = record;
            auto x = b.createStructKey();
            auto y = b.createStructKey();
            b.createStructField(record, x, i);
            b.createStructField(record, y, i);
            auto ptr = b.getPtrType(i);
            ctor = b.createFunc();
            IRType* params[] = {i, i};
            ctor->setFullType(b.getFuncType(2, params, record));
            b.addDecoration(ctor, kIROp_ConstructorDecoration, b.getBoolValue(mode != 3 && mode != 14));
            b.setInsertInto(ctor);
            b.emitBlock();
            auto first = b.emitParam(i);
            auto second = b.emitParam(i);
            auto var = b.emitVar(record);
            auto fy = b.emitFieldAddress(ptr, var, y);
            b.emitStore(fy, first);
            if (mode == 4)
                b.emitLoad(var);
            if (mode == 5)
                b.emitDebugNoScope();
            auto fx = b.emitFieldAddress(ptr, var, mode == 2 ? y : x);
            b.emitStore(fx, mode == 1 ? first : second);
            b.emitReturn(b.emitLoad(var));
            if (mode == 6)
            {
                b.emitBlock();
                b.emitReturn(b.emitLoad(var));
            }
            b.setInsertInto(m->getModuleInst());
            value = b.emitCallInst(record, ctor, 2, args);
            if (mode == 7 || mode == 14)
            {
                IRInst* dims[] = {record, two};
                ty = b.getType(kIROp_ArrayType, 2, dims);
                IRInst* items[] = {value, value};
                value = b.emitMakeArray(ty, 2, items);
            }
        }
        else if (mode < 10)
        {
            auto half = b.getType(kIROp_HalfType);
            auto record = b.createStructType();
            b.createStructField(record, b.createStructKey(), half);
            IRInst* item = b.getFloatValue(half, 1.5);
            value = b.emitMakeStruct(record, 1, &item);
            ty = record;
        }
        else if (mode < 12)
        {
            ty = b.getVectorType(i, 2);
            auto v = b.emitMakeVector(ty, 2, args);
            auto splat = b.emitMakeVectorFromScalar(ty, two);
            value = b.emitAdd(ty, v, splat);
            b.addNameHintDecoration(value, toSlice("sum"));
        }
        else if (mode == 12)
        {
            auto sampler = b.getType(kIROp_SamplerStateType);
            auto record = b.createStructType();
            b.createStructField(record, b.createStructKey(), sampler);
            IRInst* param = b.createGlobalParam(sampler);
            auto aggregate = b.emitMakeStruct(record, 1, &param);
            value = b.emitMakeStruct(record, 1, &param);
            b.addNameHintDecoration(aggregate, toSlice("unused"));
            ty = record;
        }
        else
        {
            auto shared = b.emitAdd(i, one, two);
            auto legal = b.emitSub(i, two, one);
            retained = legal;
            value = b.emitMul(i, shared, legal);
            auto assembly = b.emitSPIRVAsm(i);
            b.setInsertInto(assembly);
            auto opcode = b.emitSPIRVAsmOperandLiteral(one);
            b.emitSPIRVAsmInst(opcode, {});
            b.setInsertInto(m->getModuleInst());
            value = b.emitSub(i, value, assembly);
        }
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, ty));
        b.setInsertInto(f);
        b.emitBlock();
        if (mode == 0)
            b.emitCallInst(ty, ctor, 2, args);
        if (mode == 13)
        {
            b.emitAdd(i, value, value);
            b.emitSub(i, retained, one);
            auto assembly = b.emitSPIRVAsm(i);
            b.setInsertInto(assembly);
            b.emitSPIRVAsmOperandInst(value);
            b.setInsertInto(assembly->getParent());
        }
        b.emitReturn(value);
        b.setInsertInto(m->getModuleInst());
        auto global = b.createGlobalVar(ty);
        b.setInsertInto(global);
        b.emitBlock();
        b.emitReturn(value);
        if (mode == 13)
        {
            InlineTarget ctx;
            ctx.inlineGlobalValuesAndRemoveIfUnused(m);
        }
        else
        {
            auto target =
                (mode == 9 || mode == 11) ? CodeGenTarget::CUDASource : CodeGenTarget::HLSL;
            inlineGlobalConstantsForLegalization(m, target);
        }
        std::cout << mode << '\n';
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}

static int exerciseMatrixTypes()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    auto makeMatrix =
        [](IRBuilder& b, IRType* element, IRInst* rows, IRInst* columns, IRInst* layout)
    {
        IRInst* args[] = {element, rows, columns, layout};
        return as<IRMatrixType>(b.getType(kIROp_MatrixType, 4, args));
    };
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto two = b.getIntValue(2);
        auto three = b.getIntValue(3);
        auto layout = b.getIntValue(SLANG_MATRIX_LAYOUT_ROW_MAJOR);
        for (int n = 0; n < SLANG_TARGET_COUNT_OF; n++)
        {
            for (int llvm = 0; llvm < 2; llvm++)
            {
                TargetRequest req(linkage, CodeGenTarget(n));
                if (llvm)
                    req.getOptionSet().set(
                        CompilerOptionName::EmitCPUMethod,
                        SLANG_EMIT_CPU_VIA_LLVM);
                TargetProgram target(program, &req);
                for (int k = kIROp_FirstBasicType; k <= kIROp_LastBasicType; k++)
                {
                    auto type = makeMatrix(b, b.getType(IROp(k)), two, three, layout);
                    std::cout << isMatrixTypeLegalizedToVectorArray(&target, type);
                }
                std::cout << '\n';
            }
        }
    }
    for (auto format : {CodeGenTarget::HLSL, CodeGenTarget::SPIRV, CodeGenTarget::HostLLVMIR})
    {
        TargetRequest req(linkage, format);
        TargetProgram target(program, &req);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto fp = b.getFloatType();
        auto boolean = b.getBoolType();
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(b.getUIntType(), 2);
        auto three = b.getIntValue(3);
        auto layout = b.getIntValue(SLANG_MATRIX_LAYOUT_COLUMN_MAJOR);
        makeMatrix(b, i, nullptr, three, layout);
        makeMatrix(b, i, two, nullptr, layout);
        auto ints = makeMatrix(b, i, two, three, layout);
        auto floats = makeMatrix(b, fp, two, three, layout);
        auto bools = makeMatrix(b, boolean, two, three, layout);
        auto vec = b.getVectorType(i, three);
        auto f = b.createFunc();
        IRType* params[] = {ints, floats, vec};
        f->setFullType(b.getFuncType(3, params, ints));
        b.setInsertInto(f);
        b.emitBlock();
        auto x = b.emitParam(ints);
        auto y = b.emitParam(floats);
        auto row = b.emitParam(vec);
        IRInst* cells[] = {one, three, one, three, one, three};
        auto values = b.emitMakeMatrix(ints, 6, cells);
        IRInst* rows[] = {row, row};
        auto pair = b.emitMakeMatrix(ints, 2, rows);
        auto splat = b.emitMakeMatrixFromScalar(ints, one);
        auto binary = [&](IRType* ty, IROp op, IRInst* a, IRInst* c)
        {
            IRInst* args[] = {a, c};
            return b.emitIntrinsicInst(ty, op, 2, args);
        };
        auto unary = [&](IRType* ty, IROp op, IRInst* a)
        { return b.emitIntrinsicInst(ty, op, 1, &a); };
        auto sum = b.emitAdd(ints, x, values);
        binary(ints, kIROp_Sub, one, pair);
        binary(ints, kIROp_BitOr, splat, row);
        binary(ints, kIROp_Mul, row, x);
        auto casted = unary(ints, kIROp_CastFloatToInt, y);
        unary(floats, kIROp_CastIntToFloat, casted);
        unary(ints, kIROp_BitNot, x);
        unary(ints, kIROp_Neg, pair);
        auto cmp = binary(bools, kIROp_Less, one, x);
        binary(bools, kIROp_Eql, y, y);
        binary(bools, kIROp_Geq, values, one);
        unary(bools, kIROp_Not, cmp);
        b.emitReturn(sum);
        b.setInsertInto(m->getModuleInst());
        auto generic = b.emitGeneric();
        b.setInsertInto(generic);
        b.emitBlock();
        b.emitReturn(b.emitMakeMatrixFromScalar(ints, one));
        legalizeMatrixTypes(m, &target, nullptr);
        showFunction(m->getModuleInst(), sources);
    }
    return 0;
}


static int exerciseSimplifyCfg(int mode)
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    std::cerr << "building CFG\n";
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto boolean = b.getBoolType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto yes = b.getBoolValue(true);
        auto no = b.getBoolValue(false);
        IRType* args[] = {i};
        auto sig = b.getFuncType(1, args, i);
        auto callee = b.createFunc();
        callee->setFullType(sig);
        if (mode == 16)
            b.addDecoration(callee, kIROp_ReadNoneDecoration);
        IRGeneric* generic = nullptr;
        if (mode == 19 || mode == 20)
        {
            generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
        }
        auto f = b.createFunc();
        f->setFullType(sig);
        if (generic)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto input = b.emitParam(i);
        auto cond = b.emitLess(input, one);
        auto a = b.emitBlock();
        auto c = b.emitBlock();
        auto end = b.emitBlock();
        auto options = CFGSimplificationOptions::getDefault();
        IRLoop* candidate = nullptr;
        if (mode <= 4 || mode == 23)
        {
            b.setInsertInto(start);
            b.emitIfElse(mode == 23 ? b.getPoison(boolean) : cond, a, c, end);
            for (int arm = 0; arm < 2; arm++)
            {
                b.setInsertInto(arm ? c : a);
                if (mode == 2)
                    b.emitDebugNoScope();
                if ((mode == 3 && arm) || (mode == 4 && !arm))
                    b.emitAdd(i, input, one);
                IRInst* val = arm ? one : zero;
                IRInst* values[] = {arm ? no : yes, arm ? yes : no, val, val, input};
                if (mode == 0 || mode == 23)
                    b.emitBranch(end, 5, values);
                else if (mode == 1 || mode == 2)
                    b.emitBranch(end, 1, &values[4]);
                else
                    b.emitBranch(end);
            }
            b.setInsertInto(end);
            if (mode == 0 || mode == 23)
            {
                auto p = b.emitParam(boolean);
                auto q = b.emitParam(boolean);
                auto x = b.emitParam(i);
                auto y = b.emitParam(i);
                auto z = b.emitParam(i);
                b.emitNot(boolean, p);
                b.emitNot(boolean, q);
                auto sum = b.emitAdd(i, x, y);
                b.emitReturn(b.emitAdd(i, sum, z));
            }
            else if (mode < 3)
                b.emitReturn(b.emitParam(i));
            else
                b.emitReturn(input);
        }
        else if (mode <= 9)
        {
            auto bridge = b.emitBlock();
            b.setInsertInto(start);
            IRInst* cases[] = {zero, bridge, one, c};
            b.emitSwitch(input, end, a, mode == 9 ? 0 : 4, cases);
            b.setInsertInto(bridge);
            b.emitDebugNoScope();
            b.emitBranch(c);
            for (int arm = 0; arm < 2; arm++)
            {
                b.setInsertInto(arm ? c : a);
                if (mode == 7 && arm)
                    b.emitAdd(i, input, one);
                IRInst* arg = mode == 6 && arm ? one : zero;
                b.emitBranch(end, mode == 8 || mode == 9 ? 0 : 1, &arg);
            }
            b.setInsertInto(end);
            if (mode == 8 || mode == 9)
                b.emitReturn(input);
            else
                b.emitReturn(b.emitParam(i));
        }
        else if (mode <= 17)
        {
            b.setInsertInto(start);
            auto var = b.emitVar(i);
            IRInst* init = input;
            auto loop = as<IRLoop>(b.emitLoop(a, end, mode <= 11 ? c : a, 1, &init));
            b.setInsertInto(a);
            auto index = b.emitParam(i);
            if (mode <= 11)
                b.emitBranch(end);
            else
                b.emitIfElse(cond, c, end, c);
            b.setInsertInto(c);
            if (mode <= 11)
                b.emitReturn(input);
            else
            {
                if (mode == 13 || mode == 14)
                    b.emitStore(var, index);
                if (mode == 15 || mode == 16)
                {
                    IRInst* arg = index;
                    b.emitCallInst(i, callee, 1, &arg);
                }
                auto next = b.emitAdd(i, index, one);
                b.emitBranch(a, 1, &next);
            }
            b.setInsertInto(end);
            if (mode == 14)
                b.emitReturn(b.emitLoad(var));
            else if (mode == 17)
                b.emitReturn(index);
            else
                b.emitReturn(input);
            if (mode == 11)
                options = CFGSimplificationOptions::getFast();
            candidate = loop;
        }
        else if (mode >= 21)
        {
            auto resume = b.emitBlock();
            b.setInsertInto(start);
            auto outer = as<IRLoop>(b.emitLoop(a, end, a));
            b.setInsertInto(a);
            auto inner = as<IRLoop>(b.emitLoop(c, resume, c));
            b.setInsertInto(c);
            if (mode == 21)
                b.emitBranch(cond, end, resume);
            else
                b.emitBranch(end);
            b.setInsertInto(resume);
            if (mode == 21)
                b.emitBranch(a);
            else
                b.emitUnreachable();
            b.setInsertInto(end);
            b.emitReturn(input);
            options.removeSideEffectFreeLoops = false;
            candidate = mode == 21 ? inner : outer;
        }
        else
        {
            b.setInsertInto(start);
            IRInst* arg = input;
            b.emitBranch(a, 1, &arg);
            b.setInsertInto(a);
            auto value = b.emitParam(i);
            b.emitBranch(end);
            b.setInsertInto(c);
            b.emitBranch(end);
            b.setInsertInto(end);
            b.emitReturn(value);
        }
        // Retain the tree in the module. With a null argument the pinned helper
        // assigns a temporary RefPtr to a raw pointer before traversing it.
        std::cerr << "analyzing CFG\n";
        auto tree = m->findOrCreateDominatorTree(f);
        int trivial = candidate ? int(isTrivialSingleIterationLoop(tree, f, candidate)) : -1;
        std::cerr << "simplifying CFG\n";
        bool changed = mode == 20 ? simplifyCFG(generic, options)
                       : mode % 2 ? simplifyCFG(m, options)
                                  : simplifyCFG(f, options);
        std::cout << mode << " " << trivial << " " << int(changed) << " "
                  << int(m->findDominatorTree(f) != nullptr) << "\n";
        std::cerr << "dumping CFG\n";
        showFunction(f, sources);
    }
    return 0;
}


static int exerciseSingleReturn()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file =
        sources.createSourceFileWithString(PathInfo::makeFromString("return.slang"), String("f\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    for (int mode = 0; mode < 9; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        IRType* result = i;
        if (mode == 1 || mode == 4)
            result = b.getVoidType();
        IRType* args[] = {i, i};
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(2, args, result));
        f->sourceLoc = view->getRange().begin;
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto x = b.emitParam(i);
        auto y = b.emitParam(i);
        b.addNameHintDecoration(x, toSlice("x"));
        if (mode < 3)
        {
            auto cond = b.emitLess(x, y);
            auto left = b.emitBlock();
            auto right = b.emitBlock();
            b.setInsertInto(start);
            b.emitIfElse(cond, left, right, right);
            b.setInsertInto(left);
            if (mode == 0)
                b.emitReturn(x);
            else if (mode == 1)
                b.emitReturn();
            else
                b.emitMissingReturn();
            b.setInsertInto(right);
            if (mode == 1)
                b.emitReturn();
            else
                b.emitReturn(y);
        }
        else if (mode == 3)
            b.emitUnreachable();
        else if (mode == 4 || mode == 7)
            b.emitIntrinsicInst(nullptr, kIROp_Return, 0, nullptr);
        else if (mode == 8)
        {
            IRInst* nullValue = nullptr;
            b.emitIntrinsicInst(nullptr, kIROp_Return, 1, &nullValue);
        }
        else if (mode == 5)
        {
            auto body = b.emitBlock();
            auto leave = b.emitBlock();
            b.setInsertInto(start);
            b.emitLoop(body, leave, body);
            b.setInsertInto(body);
            auto cond = b.emitLess(x, y);
            auto early = b.emitBlock();
            b.setInsertInto(body);
            b.emitIfElse(cond, early, leave, leave);
            b.setInsertInto(early);
            b.emitReturn(x);
            b.setInsertInto(leave);
            b.emitReturn(y);
        }
        else
        {
            auto body = b.emitBlock();
            b.setInsertInto(start);
            IRInst* arg = x;
            b.emitBranch(body, 1, &arg);
            b.setInsertInto(body);
            b.emitReturn(b.emitParam(i));
        }
        auto report = [&]()
        { std::cout << getReturnCount(f) << " " << int(isSingleReturnFunc(f)) << "\n"; };
        report();
        convertFuncToSingleReturnForm(m, f);
        report();
        showFunction(f, sources);
    }
    return 0;
}


static int exerciseRedundancy()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 26; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto layout = b.getDefaultBufferLayoutType();
        auto ptr = b.getPtrType(
            i,
            mode >= 24 ? AccessQualifier::ReadWrite : AccessQualifier::Immutable,
            AddressSpace::Generic,
            layout);
        auto key = b.createStructKey();
        auto inner = b.createStructType();
        b.createStructField(inner, key, i);
        auto outer = b.createStructType();
        auto field = b.createStructKey();
        b.createStructField(outer, field, inner);
        auto row = b.getArrayType(i, two);
        auto array = b.getArrayType(row, two);
        auto inArray = b.getBorrowInParamType(
            array,
            mode == 15 ? AddressSpace::UserPointer : AddressSpace::Generic);
        auto inRecord = b.getBorrowInParamType(outer, AddressSpace::Generic);
        auto refArg =
            b.getBorrowInParamType(i, mode == 19 ? AddressSpace::Uniform : AddressSpace::Generic);
        auto helper = b.createFunc();
        IRType* helperArg = refArg;
        helper->setFullType(b.getFuncType(mode >= 24 ? 0 : 1, &helperArg, i));
        if (mode == 24)
            b.addDecoration(helper, kIROp_ReadNoneDecoration);
        if (mode != 20 && mode < 24)
        {
            b.setInsertInto(helper);
            b.emitBlock();
            auto ref = b.emitParam(refArg);
            b.emitReturn(b.emitLoad(ref));
            b.setInsertInto(m->getModuleInst());
        }
        auto global =
            b.createGlobalVar(i, mode == 10 ? AddressSpace::ThreadLocal : AddressSpace::Global);
        IRType* args[] = {i, ptr, inArray, inRecord};
        auto sig = b.getFuncType(4, args, i);
        if (mode == 23)
        {
            auto generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
            auto arg = b.emitParam(i);
            b.emitAdd(i, arg, one);
            b.emitAdd(i, arg, one);
        }
        auto f = b.createFunc();
        f->setFullType(sig);
        if (mode == 23)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto x = b.emitParam(i);
        auto src = b.emitParam(ptr);
        auto arr = b.emitParam(inArray);
        auto obj = b.emitParam(inRecord);
        if (mode == 0 || mode == 23)
        {
            auto first = b.emitAdd(i, x, one);
            auto second = b.emitAdd(i, x, one);
            b.emitReturn(b.emitAdd(i, first, second));
        }
        else if (mode == 1)
        {
            b.emitAdd(i, x, one);
            auto test = b.emitLess(x, two);
            auto a = b.emitBlock();
            auto c = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(start);
            b.emitIfElse(test, a, c, end);
            for (auto block : {a, c})
            {
                b.setInsertInto(block);
                auto prev = b.emitAdd(i, x, one);
                IRInst* value = b.emitMul(i, prev, two);
                b.emitBranch(end, 1, &value);
            }
            b.setInsertInto(end);
            b.emitReturn(b.emitParam(i));
        }
        else if (mode == 2 || mode == 3)
        {
            auto body = b.emitBlock();
            auto latch = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(start);
            b.emitLoop(body, end, body);
            b.setInsertInto(body);
            auto a = b.emitAdd(i, x, one);
            auto c = b.emitAdd(i, x, one);
            auto test = b.emitLess(a, c);
            b.emitIfElse(test, latch, end, latch);
            b.setInsertInto(latch);
            b.emitMul(i, a, two);
            b.emitBranch(body);
            b.setInsertInto(end);
            b.emitReturn(x);
        }
        else if (mode <= 9)
        {
            auto v = b.emitVar(i);
            b.emitStore(v, x);
            if (mode == 5)
                b.emitStore(v, one);
            if (mode == 6)
                b.emitStore(v, b.emitLoad(v));
            if (mode == 7)
            {
                auto next = b.emitBlock();
                b.setInsertInto(start);
                b.emitBranch(next);
                b.setInsertInto(next);
                b.emitStore(v, two);
            }
            if (mode == 8)
                b.emitStore(global, b.emitLoad(v));
            if (mode == 9)
                b.emitReturn(x);
            else
                b.emitReturn(b.emitLoad(v));
        }
        else if (mode <= 11)
        {
            b.emitStore(global, x);
            b.emitReturn(x);
        }
        else if (mode <= 13 || (mode >= 18 && mode <= 20))
        {
            auto v = b.emitVar(i);
            if (mode == 13)
                b.addDecoration(v, kIROp_DisableCopyEliminationDecoration);
            b.emitStore(v, b.emitLoad(src));
            if (mode >= 18)
            {
                IRInst* arg = v;
                b.emitReturn(b.emitCallInst(i, helper, 1, &arg));
            }
            else
            {
                auto next = b.emitBlock();
                b.setInsertInto(start);
                b.emitBranch(next);
                b.setInsertInto(next);
                b.emitReturn(b.emitLoad(v));
            }
        }
        else if (mode <= 15)
        {
            auto addr = b.emitElementAddress(arr, one);
            auto loaded = b.emitLoad(addr);
            b.emitReturn(b.emitElementExtract(loaded, zero));
        }
        else if (mode == 16)
        {
            auto addr = b.emitFieldAddress(obj, field);
            auto loaded = b.emitLoad(addr);
            b.emitReturn(b.emitFieldExtract(loaded, key));
        }
        else if (mode == 17)
        {
            auto v = b.emitVar(inner);
            auto addr = b.emitFieldAddress(v, key);
            b.emitStore(addr, x);
            b.emitReturn(x);
        }
        else if (mode >= 24)
        {
            b.emitStore(src, x);
            b.emitCallInst(i, helper, 0, nullptr);
            b.emitReturn(b.emitLoad(src));
        }
        else
        {
            b.emitReturn(x);
            b.addDecoration(
                f,
                kIROp_AvailableInDownstreamIRDecoration,
                b.getIntValue((int)CodeGenTarget::DXIL));
        }
        Dictionary<IRInst*, bool> cache;
        bool changed = false;
        if (mode == 21 || mode == 22)
            removeAvailableInDownstreamModuleDecorations(
                m,
                mode == 21 ? CodeGenTarget::HLSL : CodeGenTarget::SPIRV);
        else if ((mode >= 4 && mode <= 11) || (mode >= 14 && mode <= 17) || mode >= 24)
            changed = eliminateRedundantLoadStore(f, &cache);
        else if (mode == 23 || mode == 1)
            changed = removeRedundancy(m, false, &cache);
        else
            changed = removeRedundancyInFunc(f, mode == 3, &cache);
        std::cout << mode << " " << int(changed) << " " << cache.getCount() << "\n";
        showFunction(m->getModuleInst(), sources);
    }
    for (int s = 0; s < 8; s++)
        for (int l = 0; l < 8; l++)
        {
            auto m = IRModule::create(session);
            IRBuilder b(m);
            b.setInsertInto(m->getModuleInst());
            auto i = b.getIntType();
            auto val = b.getIntValue(42);
            auto align = b.getIntValue(4);
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(0, nullptr, i));
            b.setInsertInto(f);
            b.emitBlock();
            auto var = b.emitVar(i);
            b.emitStore(var, val, align, b.getIntValue(s));
            IRInst* scope = b.getIntValue(l);
            auto attr = b.getAttr(kIROp_MemoryScopeAttr, 1, &scope);
            IRInst* args[] = {var, attr};
            auto load = b.emitIntrinsicInst(i, kIROp_Load, 2, args);
            auto ret = b.emitReturn(load);
            auto changed = eliminateRedundantLoadStore(f);
            std::cout << int(changed) << int(ret->getOperand(0) == val) << "\n";
        }
    return 0;
}


static int exerciseDeferredLoads()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    DiagnosticSink sink(&sources, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::SPIRV);
    TargetProgram target(program, &request);
    CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
    CodeGenContext context(&shared);
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto check = [&](IRType* type)
        { std::cout << int(isTypePreferrableToDeferLoad(&context, type)); };
        check(i);
        check(b.getBorrowInParamType(i, AddressSpace::Generic));
        for (int n : {4, 5, 32, 33})
        {
            auto count = b.getIntValue(n);
            auto array = b.getArrayType(i, count);
            check(array);
            auto flat = b.createStructType();
            for (int j = 0; j < n; j++)
                b.createStructField(flat, b.createStructKey(), i);
            check(flat);
            auto inner = b.createStructType();
            b.createStructField(inner, b.createStructKey(), array);
            auto nested = b.createStructType();
            b.createStructField(nested, b.createStructKey(), inner);
            check(nested);
        }
        auto opaque = b.getType(kIROp_DynamicType);
        check(opaque);
        auto mixed = b.createStructType();
        auto small = b.getArrayType(i, b.getIntValue(1));
        auto inner = b.createStructType();
        b.createStructField(inner, b.createStructKey(), small);
        b.createStructField(mixed, b.createStructKey(), inner);
        b.createStructField(mixed, b.createStructKey(), opaque);
        check(mixed);
        std::cout << "\n";
    }
    for (int mode = 0; mode < 17; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto four = b.getIntValue(4);
        auto n = b.getIntValue(mode == 11 ? 4 : 6);
        auto array = b.getArrayType(i, n);
        auto record = b.createStructType();
        auto key = b.createStructKey();
        b.createStructField(record, key, array);
        bool compound = mode == 6 || mode == 7 || mode == 14;
        IRType* type = array;
        if (compound)
            type = record;
        auto kind = mode == 16 ? kIROp_HLSLRWStructuredBufferType : kIROp_HLSLStructuredBufferType;
        auto buffer = b.createGlobalParam(b.getType(kind, type));
        auto helper = b.createFunc();
        helper->setFullType(b.getFuncType(0, nullptr, i));
        IRType* args[] = {type};
        auto sig = b.getFuncType(1, args, i);
        if (mode == 10)
        {
            auto generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
        }
        auto f = b.createFunc();
        f->setFullType(sig);
        if (mode == 10)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto value = b.emitParam(type);
        auto ptr = b.emitVar(type);
        auto other = b.emitVar(type);
        IRInst* load = nullptr;
        if (mode == 7 || mode == 14)
        {
            IRInst* ops[] = {buffer, one};
            load = b.emitIntrinsicInst(type, kIROp_StructuredBufferLoad, 2, ops);
        }
        else if (mode >= 15)
        {
            auto status = b.emitVar(b.getUIntType());
            IRInst* ops[] = {buffer, one, status};
            auto op = mode == 15 ? kIROp_StructuredBufferLoadStatus : kIROp_RWStructuredBufferLoadStatus;
            load = b.emitIntrinsicInst(type, op, 3, ops);
        }
        else if (mode == 3)
            load = b.emitLoad(type, ptr, four);
        else if (mode == 4)
        {
            IRInst* scope = one;
            IRInst* ops[] = {ptr, b.getAttr(kIROp_MemoryScopeAttr, 1, &scope)};
            load = b.emitIntrinsicInst(type, kIROp_Load, 2, ops);
        }
        else
            load = b.emitLoad(ptr);
        b.addNameHintDecoration(load, toSlice("source"));
        if (mode == 1 || mode == 2)
            b.emitStore(mode == 1 ? ptr : other, value);
        if (mode == 5)
            b.emitStore(other, load);
        if (mode == 13 || mode == 14)
            b.emitCallInst(i, helper, 0, nullptr);
        IRBlock* body = nullptr;
        IRBlock* end = nullptr;
        if (mode == 8 || mode == 9)
        {
            body = b.emitBlock();
            end = b.emitBlock();
            b.setInsertInto(start);
            if (mode == 9)
                b.emitLoop(body, end, body);
            else
                b.emitBranch(body);
            b.setInsertInto(body);
            if (mode == 8)
                b.emitStore(ptr, value);
        }
        IRInst* user = compound ? b.emitFieldExtract(load, key) : b.emitElementExtract(load, zero);
        b.addNameHintDecoration(user, toSlice("selected"));
        IRInst* result = compound ? b.emitElementExtract(user, zero) : user;
        if (mode == 12)
        {
            auto second = b.emitElementExtract(load, one);
            result = b.emitAdd(i, result, second);
        }
        if (body)
        {
            if (mode == 9)
            {
                b.emitStore(ptr, value);
                b.emitIfElse(b.emitLess(result, one), body, end, end);
            }
            else
                b.emitBranch(end);
            b.setInsertInto(end);
        }
        b.emitReturn(result);
        std::cout << mode << " "
                  << int(isMemoryLocationUnmodifiedBetweenLoadAndUser(&request, load, user))
                  << "\n";
        deferBufferLoad(m, &context);
        showFunction(f, sources);
    }
    return 0;
}


static int exerciseSSA()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file =
        sources.createSourceFileWithString(PathInfo::makeFromString("ssa.slang"), String("var\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = view->getRange().begin;
    for (int mode = 0; mode < 28; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto array = b.getArrayType(i, two);
        auto key = b.createStructKey();
        auto record = b.createStructType();
        b.createStructField(record, key, array);
        IRType* arg = i;
        auto sig = b.getFuncType(1, &arg, i);
        auto source = b.emitDebugSource(toSlice("ssa.slang"), toSlice("var"), false);
        auto scope = b.emitDebugFunction(b.getStringValue(toSlice("f")), one, zero, source, sig);
        IRGeneric* generic = nullptr;
        if (mode == 13 || mode == 14)
        {
            generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
            if (mode == 14)
            {
                auto inner = b.emitGeneric();
                b.emitReturn(inner);
                b.setInsertInto(inner);
                b.emitBlock();
            }
        }
        auto f = b.createFunc();
        f->setFullType(sig);
        if (generic)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto input = b.emitParam(i);
        auto cond = b.emitLess(input, two);
        IRType* ty = i;
        if (mode == 3 || mode == 4)
            ty = record;
        if (mode >= 21 && mode < 24)
            ty = array;
        auto v = b.emitVar(ty);
        v->sourceLoc = loc;
        b.addNameHintDecoration(v, toSlice("local"));
        b.addDecoration(v, kIROp_PreciseDecoration);
        auto branch = [&](IRBlock* end)
        {
            IRInst* old = input;
            auto br = b.emitBranch(end, mode == 17 ? 1 : 0, &old);
            br->sourceLoc = loc;
            b.addNameHintDecoration(br, toSlice("edge"));
        };
        if (mode == 24 || mode == 25)
        {
            IRInst* element = mode == 24 ? i : nullptr;
            IRType* pointer = b.getType(kIROp_PtrType, element);
            if (mode == 24)
                pointer = b.getAttributedType(pointer, 0, nullptr);
            v->setFullType(pointer);
            b.emitReturn(b.emitLoad(i, v));
        }
        else if (mode >= 21 && mode <= 23)
        {
            IRInst* element = mode == 22 ? nullptr : i;
            IRType* pointer = b.getType(kIROp_PtrType, element);
            if (mode == 23)
                pointer = b.getAttributedType(pointer, 0, nullptr);
            IRInst* ops[] = {v, mode == 21 ? nullptr : one};
            auto addr = b.emitIntrinsicInst(pointer, kIROp_GetElementPtr, 2, ops);
            b.emitReturn(b.emitLoad(i, addr));
        }
        else if (mode == 3 || mode == 4)
        {
            IRInst* init = b.emitMakeArrayFromElement(array, input);
            b.emitStore(v, b.emitMakeStruct(record, 1, &init));
            auto addr = b.emitFieldAddress(v, key);
            b.addNameHintDecoration(addr, toSlice("field"));
            auto index = b.emitElementAddress(addr, one);
            if (mode == 4)
                b.emitStore(index, two);
            else
                b.emitDebugDeclare(b.emitDebugVar(i, source, one, zero, scope), index);
            b.emitReturn(b.emitLoad(index));
        }
        else if (mode == 5 || mode == 6 || mode == 7 || mode == 16 || mode == 17 || mode == 20)
        {
            if (mode == 16)
                b.emitLiveRangeStart(v);
            auto w = mode == 20 ? b.emitVar(i) : nullptr;
            b.emitStore(v, input);
            if (w)
                b.emitStore(w, one);
            auto yes = b.emitBlock();
            auto no = mode == 7 || mode == 16 ? nullptr : b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(start);
            b.emitIfElse(cond, yes, no ? no : end, end);
            b.setInsertInto(yes);
            if (mode != 6)
                b.emitStore(v, two);
            if (w)
                b.emitStore(w, input);
            branch(end);
            if (no)
            {
                b.setInsertInto(no);
                branch(end);
            }
            b.setInsertInto(end);
            IRInst* extra = mode == 17 ? b.emitParam(i) : nullptr;
            b.emitDebugLine(source, 1, 1, 0, 2);
            auto value = b.emitLoad(v);
            if (w)
                extra = b.emitLoad(w);
            if (extra)
                value = b.emitAdd(i, value, extra);
            b.emitReturn(value);
        }
        else if (mode == 8 || mode == 9)
        {
            b.emitStore(v, input);
            auto header = b.emitBlock();
            auto body = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(start);
            auto loop = b.emitLoop(header, end, header);
            loop->sourceLoc = loc;
            b.addDecoration(loop, kIROp_LoopMaxItersDecoration, two);
            b.setInsertInto(header);
            auto prior = b.emitLoad(v);
            auto test = b.emitLess(prior, two);
            b.emitIfElse(test, body, end, body);
            b.setInsertInto(body);
            if (mode == 8)
                b.emitStore(v, b.emitAdd(i, prior, one));
            branch(header);
            b.setInsertInto(end);
            b.emitReturn(b.emitLoad(v));
        }
        else if (mode == 10 || mode == 11 || mode >= 26)
        {
            b.emitStore(v, input);
            auto a = b.emitBlock();
            auto c = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(start);
            IRInst* cases[] = {zero, a, one, c, two, c};
            b.emitSwitch(input, end, end, mode >= 26 ? 6 : 4, cases);
            b.setInsertInto(a);
            b.emitStore(v, two);
            branch(mode == 10 || mode == 27 ? c : end);
            b.setInsertInto(c);
            b.emitAdd(i, b.emitLoad(v), one);
            branch(end);
            b.setInsertInto(end);
            b.emitReturn(b.emitLoad(v));
        }
        else
        {
            if (mode == 2 || mode == 12)
                b.emitDebugDeclare(b.emitDebugVar(i, source, one, zero, scope), v);
            if (mode != 1 && mode != 12)
                b.emitStore(v, input);
            if (mode == 15)
                b.emitLiveRangeStart(v);
            if (mode == 18)
            {
                auto assembly = b.emitSPIRVAsm(i);
                b.setInsertInto(assembly);
                b.emitSPIRVAsmOperandInst(b.emitLoad(v));
                b.setInsertInto(start);
            }
            b.emitReturn(b.emitLoad(v));
            if (mode == 19)
            {
                b.emitBlock();
                b.emitReturn(b.emitLoad(v));
            }
        }
        bool changed = mode == 13 || mode == 14 ? constructSSA(m.Ptr())
                       : mode % 2               ? constructSSA((IRInst*)f)
                                                : constructSSA(m, f);
        std::cout << mode << " " << int(changed) << "\n";
        showFunction(f, sources);
    }
    return 0;
}


static int exerciseSwitchThreading()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 22; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto boolean = b.getBoolType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto src = b.emitDebugSource(toSlice("switch.slang"), toSlice("if"), false);
        IRType* param = i;
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(1, &param, boolean));
        b.setInsertInto(f);
        auto start = b.emitBlock();
        auto x = b.emitParam(i);
        auto cond = b.emitLess(x, one);
        auto a = b.emitBlock();
        auto c = b.emitBlock();
        int depth = mode == 16   ? 127
                    : mode == 17 ? 128
                                 : (mode == 1 || mode == 2 || mode == 8 || mode == 9 ? 1 : 0);
        std::vector<IRBlock*> via;
        for (int j = 0; j < depth; j++)
            via.push_back(b.emitBlock());
        std::vector<IRInst*> dispatch, labels;
        std::vector<IRBlock*> arms, bodies;
        if (mode == 19 || mode == 20)
        {
            dispatch = {one, c};
            for (int j = 2; j < (mode == 19 ? 64 : 65); j++)
            {
                auto val = b.getIntValue(j);
                auto arm = b.emitBlock();
                auto body = b.emitBlock();
                dispatch.push_back(val);
                dispatch.push_back(arm);
                labels.push_back(val);
                labels.push_back(body);
                arms.push_back(arm);
                bodies.push_back(body);
            }
        }
        auto header = b.emitBlock();
        auto first = b.emitBlock();
        auto second = b.emitBlock();
        auto other = b.emitBlock();
        auto merge = b.emitBlock();
        b.setInsertInto(start);
        auto join = depth ? via.front() : header;
        if (mode == 19 || mode == 20)
            b.emitSwitch(x, merge, a, UInt(dispatch.size()), dispatch.data());
        else
            b.emitIfElse(cond, a, c, mode == 13 ? first : join);
        for (size_t j = 0; j < arms.size(); j++)
        {
            b.setInsertInto(arms[j]);
            b.emitBranch(join, 1, &labels[j * 2]);
            b.setInsertInto(bodies[j]);
            IRInst* value = b.emitLess(x, labels[j * 2]);
            b.emitBranch(merge, 1, &value);
        }
        b.setInsertInto(a);
        IRInst* tag = zero;
        b.emitBranch(join, 1, &tag);
        b.setInsertInto(c);
        tag = one;
        if (mode == 3)
            tag = zero;
        if (mode == 4)
            tag = two;
        if (mode == 5)
            tag = x;
        b.emitBranch(join, 1, &tag);
        for (int j = 0; j < depth; j++)
        {
            b.setInsertInto(via[j]);
            IRInst* arg = b.emitParam(i);
            if (mode == 2)
                b.emitDebugLine(src, 1, 1, 0, 1);
            if (mode == 8)
                b.emitAdd(i, x, one);
            if (mode == 9)
                b.emitAdd(i, arg, one);
            b.emitBranch(j + 1 == depth ? header : via[j + 1], 1, &arg);
        }
        b.setInsertInto(header);
        auto selector = b.emitParam(i);
        if (mode == 6)
            b.emitAdd(i, selector, one);
        if (mode == 7)
            b.emitStore(b.emitVar(i), x);
        auto extra = b.emitAdd(i, x, two);
        IRInst* cases[] = {zero, first, one, second};
        if (mode == 10)
            cases[2] = x;
        if (mode == 11)
            cases[3] = first;
        labels.insert(labels.begin(), cases, cases + 4);
        b.emitSwitch(
            selector,
            merge,
            mode == 12 || mode == 21 ? merge : other,
            mode == 18 ? 0 : UInt(labels.size()),
            labels.data());
        auto finish = [&](IRInst* value)
        {
            IRInst* args[] = {value, x};
            b.emitBranch(merge, mode == 15 ? 2 : 1, args);
        };
        b.setInsertInto(first);
        IRInst* result = b.emitLess(mode == 14 ? extra : x, two);
        finish(result);
        b.setInsertInto(second);
        result = b.emitLess(zero, x);
        finish(result);
        b.setInsertInto(other);
        if (mode == 12 || mode == 21)
            b.emitUnreachable();
        else
        {
            result = b.emitLess(one, extra);
            finish(result);
        }
        b.setInsertInto(merge);
        auto joined = b.emitParam(boolean);
        if (mode == 15)
            b.emitParam(i);
        b.emitReturn(mode == 21 ? b.emitLess(extra, two) : joined);
        auto changed = threadSwitchOnConstantPhi(m);
        std::cout << mode << " " << int(changed) << "\n";
        showFunction(f, sources);
    }
    return 0;
}


static int exerciseSCCP()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("fold.slang"),
        String("return x / 0;\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = SourceLoc::fromRaw(view->getRange().begin.getRaw() + 9);
    for (int op = 0; op < kIROpCount; op++)
        if (isEvaluableOpCode(IROp(op)))
            std::cout << op << " ";
    std::cout << "\n";
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto boolean = b.getBoolType();
        auto i = b.getIntType();
        auto f = b.getFloatType();
        auto yes = b.getBoolValue(true);
        auto no = b.getBoolValue(false);
        auto fn = b.createFunc();
        b.setInsertInto(fn);
        b.emitBlock();
        auto fold = [&](IROp op, IRType* ty, std::initializer_list<IRInst*> operands)
        {
            auto expr = b.emitIntrinsicInst(ty, op, UInt(operands.size()), operands.begin());
            auto folded = tryConstantFoldInst(m, nullptr, expr);
            std::cout << int(op) << " " << int(folded->getOp()) << " "
                      << int(folded->getDataType()->getOp());
            if (auto value = as<IRConstant>(folded))
                std::cout << " " << uint64_t(value->value.uintVal);
            std::cout << "\n";
        };
        for (auto kind :
             {kIROp_Int8Type,
              kIROp_UInt8Type,
              kIROp_Int16Type,
              kIROp_UInt16Type,
              kIROp_IntType,
              kIROp_UIntType,
              kIROp_Int64Type,
              kIROp_UInt64Type,
              kIROp_IntPtrType,
              kIROp_UIntPtrType})
        {
            auto ty = b.getType(kind);
            auto x = b.getIntValue(ty, -85);
            auto y = b.getIntValue(ty, 3);
            auto neg = b.getIntValue(ty, -1);
            auto wide = b.getIntValue(ty, 32);
            for (auto op :
                 {kIROp_Add,
                  kIROp_Sub,
                  kIROp_Mul,
                  kIROp_Div,
                  kIROp_IRem,
                  kIROp_BitAnd,
                  kIROp_BitOr,
                  kIROp_BitXor,
                  kIROp_Lsh,
                  kIROp_Rsh})
                fold(op, ty, {x, y});
            for (auto op : {kIROp_Lsh, kIROp_Rsh})
            {
                fold(op, ty, {x, neg});
                fold(op, ty, {x, wide});
            }
            for (auto op : {kIROp_Eql, kIROp_Neq, kIROp_Geq, kIROp_Leq, kIROp_Less, kIROp_Greater})
                fold(op, boolean, {x, y});
            fold(kIROp_Neg, ty, {x});
            fold(kIROp_BitNot, ty, {x});
            fold(kIROp_IntCast, i, {x});
            fold(kIROp_CastIntToFloat, f, {x});
            fold(kIROp_CastFloatToInt, ty, {b.getFloatValue(f, 42.75)});
            fold(kIROp_CastFloatToInt, ty, {b.getFloatValue(f, 1.0e30)});
            fold(kIROp_Select, ty, {yes, x, y});
            fold(kIROp_DefaultConstruct, ty, {});
            fold(kIROp_BitCast, ty, {b.getFloatValue(f, -0.0)});
            fold(kIROp_Div, ty, {x, b.getIntValue(ty, 0)});
        }
        for (auto kind :
             {kIROp_FloatType,
              kIROp_DoubleType,
              kIROp_HalfType,
              kIROp_BFloat16Type,
              kIROp_FloatE4M3Type,
              kIROp_FloatE5M2Type})
        {
            auto ty = b.getType(kind);
            auto x = b.getFloatValue(ty, -5.5);
            auto y = b.getFloatValue(ty, 2.0);
            for (auto op : {kIROp_Add, kIROp_Sub, kIROp_Mul, kIROp_Div, kIROp_FRem})
                fold(op, ty, {x, y});
            if (kind == kIROp_FloatType || kind == kIROp_DoubleType || kind == kIROp_HalfType)
                for (auto op :
                     {kIROp_Eql, kIROp_Neq, kIROp_Geq, kIROp_Leq, kIROp_Less, kIROp_Greater})
                    fold(op, boolean, {x, y});
            fold(kIROp_Neg, ty, {x});
            fold(kIROp_DefaultConstruct, ty, {});
            fold(kIROp_BitCast, i, {x});
            fold(kIROp_FloatCast, f, {x});
            fold(kIROp_FloatCast, ty, {b.getFloatValue(f, 3.75)});
            fold(kIROp_CastFloatToInt, boolean, {x});
        }
        fold(kIROp_Not, boolean, {no});
        fold(kIROp_And, boolean, {no, yes});
        fold(kIROp_Or, boolean, {no, yes});
        fold(kIROp_BitCast, f, {b.getIntValue(i, 0x7fa12345)});
        auto big = b.getType(kIROp_Int64Type);
        auto high = b.getIntValue(b.getType(kIROp_UInt64Type), -1);
        auto low = b.getIntValue(i, -1);
        fold(kIROp_Less, boolean, {low, high});
        fold(kIROp_Eql, boolean, {high, low});
        auto min = b.getIntValue(big, INT64_MIN);
        fold(kIROp_Div, big, {min, b.getIntValue(big, -1)});
        fold(kIROp_IRem, big, {min, b.getIntValue(big, -1)});
        fold(kIROp_BitCast, b.getType(kIROp_DoubleType), {min});
    }

    for (int mode = 0; mode < 22; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        IRInst* computed = two;
        if (mode == 10 || mode == 11)
        {
            IRInst* ops[] = {two, one};
            computed = b.emitIntrinsicInst(i, kIROp_ConstexprShl, 2, ops);
        }
        if (mode == 12)
        {
            auto generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
        }
        auto f = b.createFunc();
        IRType* param = i;
        f->setFullType(b.getFuncType(1, &param, i));
        if (mode == 12)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto input = b.emitParam(i);
        IRInst* checkpoint = nullptr;
        IRInst* address = nullptr;
        // tests/diagnostics/sccp-div-by-zero.slang after Boolean specialization.
        if (mode >= 20)
        {
            auto flag = b.emitVar(b.getBoolType());
            auto cond = b.emitLess(mode == 20 ? zero : two, one);
            auto a = b.emitBlock();
            auto c = b.emitBlock();
            auto join = b.emitBlock();
            b.setInsertInto(entry);
            b.emitIfElse(cond, a, c, join);
            b.setInsertInto(a);
            b.emitStore(flag, b.getBoolValue(false));
            b.emitBranch(join);
            b.setInsertInto(c);
            b.emitStore(flag, b.getBoolValue(true));
            b.emitBranch(join);
            b.setInsertInto(join);
            IRInst* value = b.emitLoad(flag);
            IRInst* args[] = {one, b.emitIntrinsicInst(i, kIROp_IntCast, 1, &value)};
            auto div = b.emitIntrinsicInst(i, kIROp_Div, 2, args);
            div->sourceLoc = loc;
            b.emitReturn(div);
            if (!constructSSA(m, f))
                return 1;
        }
        else if (mode == 19)
        {
            b.emitBlock();
            address = b.emitVar(i);
            b.emitReturn(two);
            b.setInsertInto(entry);
            checkpoint = b.emitReportCheckpointStore(i, f, address);
            b.emitReturn(input);
        }
        else if (mode == 6 || mode == 7 || mode == 8)
        {
            IRInst* args[] = {input, zero};
            auto bad = b.emitIntrinsicInst(i, mode == 7 ? kIROp_IRem : kIROp_Div, 2, args);
            bad->sourceLoc = loc;
            b.emitReturn(bad);
        }
        else if (mode == 9 || mode == 10 || mode == 11 || mode == 12 || mode == 13)
        {
            auto sum = b.emitAdd(i, computed, one);
            b.emitReturn(b.emitAdd(i, sum, one));
            if (mode == 13)
            {
                b.emitBlock();
                b.emitReturn(two);
            }
        }
        else if (mode == 14 || mode == 15)
        {
            auto header = b.emitBlock();
            auto body = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(entry);
            b.emitLoop(header, end, header, 1, &one);
            b.setInsertInto(header);
            auto p = b.emitParam(i);
            auto cond = b.emitLess(p, two);
            b.emitIfElse(cond, body, end, body);
            b.setInsertInto(body);
            IRInst* next = mode == 14 ? one : b.emitAdd(i, p, one);
            b.emitBranch(header, 1, &next);
            b.setInsertInto(end);
            b.emitReturn(p);
        }
        else
        {
            auto a = b.emitBlock();
            auto c = b.emitBlock();
            auto join = b.emitBlock();
            b.setInsertInto(entry);
            if (mode == 3 || mode == 4 || mode == 5)
            {
                IRInst* cases[] = {one, a, two, c};
                b.emitSwitch(mode == 3 ? one : mode == 4 ? zero : input, join, c, 4, cases);
            }
            else
            {
                auto cond = b.emitLess(
                    mode == 0 || mode == 16 ? zero
                    : mode == 1             ? two
                                            : input,
                    one);
                b.emitIfElse(cond, a, c, join);
            }
            b.setInsertInto(a);
            IRInst* left = mode == 17 ? one : b.emitAdd(i, one, two);
            if (mode == 16)
                b.emitReturn(left);
            else
                b.emitBranch(join, 1, &left);
            b.setInsertInto(c);
            IRInst* right = mode == 17 ? one : mode == 18 ? b.emitAdd(i, two, one) : two;
            if (mode == 16)
                b.emitReturn(right);
            else
                b.emitBranch(join, 1, &right);
            b.setInsertInto(join);
            if (mode == 16)
                b.emitUnreachable();
            else
                b.emitReturn(b.emitAdd(i, b.emitParam(i), one));
        }
        DiagnosticSink sink(&sources, nullptr);
        bool changed;
        if (mode == 10)
            changed = applySparseConditionalConstantPropagationForGlobalScope(m, nullptr, &sink);
        else if (mode == 9)
        {
            auto inst = f->getFirstBlock()->getFirstOrdinaryInst();
            changed = tryConstantFoldInst(m, nullptr, inst) != inst;
        }
        else if (mode == 12 || mode == 11 || mode == 0 || mode == 8)
            changed = applySparseConditionalConstantPropagation(
                m.Ptr(),
                nullptr,
                mode == 8 ? nullptr : &sink);
        else
            changed = applySparseConditionalConstantPropagation((IRInst*)f, nullptr, &sink);
        bool again = applySparseConditionalConstantPropagation(
            (IRInst*)f,
            nullptr,
            mode == 8 ? nullptr : &sink);
        std::cout << mode << " " << changed << " " << again << " " << sink.getErrorCount() << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        if (checkpoint)
            std::cout << (checkpoint->getOperand(2) == address) << (!address->getParent())
                      << (!address->getFullType()) << "\n";
        else
            showFunction(f, sources);
    }
    return 0;
}

static int exercisePeephole()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("simplify.slang"),
        String("return x;\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::HLSL);
    TargetProgram target(program, &request);
    for (int mode = 0; mode < 97; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto type = [&](IROp op, std::initializer_list<IRInst*> args)
        { return b.getType(op, UInt(args.size()), args.begin()); };
        auto emit = [&](IROp op, IRType* ty, std::initializer_list<IRInst*> args)
        { return b.emitIntrinsicInst(ty, op, UInt(args.size()), args.begin()); };
        auto i = b.getIntType();
        auto boolean = b.getBoolType();
        auto fp = b.getFloatType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto three = b.getIntValue(3);
        auto yes = b.getBoolValue(true);
        auto no = b.getBoolValue(false);
        auto fzero = b.getFloatValue(fp, 0.0);
        auto layout = b.getType(kIROp_Std140BufferLayoutType);
        auto arr = type(kIROp_ArrayType, {i, two});
        auto vec = type(kIROp_VectorType, {i, two});
        auto bigvec = type(kIROp_VectorType, {i, three});
        auto fvec = type(kIROp_VectorType, {fp, two});
        auto tuplety = type(kIROp_TupleType, {i, i});
        auto packty = type(kIROp_TypePack, {i, i});
        auto single = type(kIROp_TypePack, {i});
        auto result = type(kIROp_ResultType, {i, i});
        auto opt = type(kIROp_OptionalType, {i});
        auto optopt = type(kIROp_OptionalType, {opt});
        auto ptr = type(kIROp_PtrType, {i});
        auto mat = type(kIROp_MatrixType, {i, two, two, one});
        auto bigger = type(kIROp_MatrixType, {i, three, three, one});
        auto floatmat = type(kIROp_MatrixType, {fp, two, two, one});
        auto coop = type(kIROp_CoopVectorType, {i, two});
        auto record = b.createStructType();
        auto key0 = b.createStructKey();
        auto key1 = b.createStructKey();
        b.createStructField(record, key0, mode >= 94 ? arr : i);
        b.createStructField(record, key1, i);
        auto poisonptr = b.getPoison(ptr);
        auto f = b.createFunc();
        if (mode == 7)
            b.addFloatingModeOverrideDecoration(f, FloatingPointMode::Fast);
        b.setInsertInto(f);
        b.emitBlock();
        auto x = b.emitParam(i);
        auto fx = b.emitParam(fp);
        auto source = b.emitParam(arr);
        auto recordparam = b.emitParam(record);
        auto address = b.emitVar(i);
        auto pack = emit(kIROp_MakeValuePack, packty, {one, two});
        auto order = emit(kIROp_MakeValuePack, packty, {one, zero});
        auto duplicate = emit(kIROp_MakeValuePack, packty, {zero, zero});
        auto witness = emit(kIROp_NonEmptyPackWitness, i, {pack});
        auto cond = emit(kIROp_Less, boolean, {x, one});
        auto vecval = emit(kIROp_MakeVector, vec, {x, one});
        auto constvec = emit(kIROp_MakeVector, vec, {one, two});
        auto nestedvec = emit(kIROp_MakeVector, bigvec, {one, vecval});
        auto success = emit(kIROp_MakeResultValue, result, {x});
        auto failure = emit(kIROp_MakeResultError, result, {one});
        auto tuple = emit(kIROp_MakeTuple, tuplety, {x, one});
        auto array = emit(kIROp_MakeArray, arr, {x, two});
        auto splat = emit(kIROp_MakeArrayFromElement, arr, {one});
        auto recordval = emit(kIROp_MakeStruct, record, {mode >= 94 ? array : one, two});
        auto updated = emit(kIROp_UpdateElement, arr, {source, one, zero});
        auto changedrec = emit(kIROp_UpdateElement, record, {recordparam, mode >= 94 ? source : two, key0});
        auto present = emit(kIROp_MakeOptionalValue, opt, {x});
        auto absent = emit(kIROp_MakeOptionalNone, opt, {});
        auto doublepresent = emit(kIROp_MakeOptionalValue, optopt, {present});
        auto matrixval = emit(kIROp_MakeMatrix, mat, {one, zero, zero, one});
        IRInst* candidate = nullptr;
        switch (mode)
        {
        case 0:
            candidate = emit(kIROp_Add, i, {x, zero});
            break;
        case 1:
            candidate = emit(kIROp_Sub, i, {x, x});
            break;
        case 2:
            candidate = emit(kIROp_Mul, i, {zero, x});
            break;
        case 3:
            candidate = emit(kIROp_Div, i, {x, one});
            break;
        case 4:
            candidate = emit(kIROp_And, boolean, {yes, cond});
            break;
        case 5:
            candidate = emit(kIROp_Or, boolean, {cond, no});
            break;
        case 6:
            candidate = emit(kIROp_Mul, fp, {fx, fzero});
            break;
        case 7:
            candidate = emit(kIROp_Mul, fp, {fx, fzero});
            break;
        case 8:
            candidate = emit(kIROp_Add, vec, {vecval, zero});
            break;
        case 9:
            candidate = emit(kIROp_Mul, vec, {vecval, one});
            break;
        case 10:
            candidate = emit(kIROp_GetResultValue, i, {success});
            break;
        case 11:
            candidate = emit(kIROp_GetResultError, i, {failure});
            break;
        case 12:
            candidate = emit(kIROp_IsResultError, boolean, {success});
            break;
        case 13:
            candidate = emit(kIROp_IsResultError, boolean, {failure});
            break;
        case 14:
            candidate = emit(kIROp_GetTupleElement, i, {tuple, one});
            break;
        case 15:
            candidate = emit(kIROp_GetTupleElement, i, {tuple, two});
            break;
        case 16:
            candidate = emit(kIROp_GetTupleElement, i, {pack, zero});
            break;
        case 17:
            candidate = emit(kIROp_ExtractFirstFromPack, i, {pack, witness});
            break;
        case 18:
            candidate = emit(kIROp_ExtractLastFromPack, i, {pack, witness});
            break;
        case 19:
            candidate = emit(kIROp_TrimFirstOfPack, single, {pack, witness});
            break;
        case 20:
            candidate = emit(kIROp_TrimLastOfPack, single, {pack, witness});
            break;
        case 21:
            candidate = emit(kIROp_ShapeConcat, packty, {pack, pack, one});
            break;
        case 22:
            candidate = emit(kIROp_ShapeConcat, packty, {pack, order, one});
            break;
        case 23:
            candidate = emit(kIROp_ShapePermute, packty, {pack, order});
            break;
        case 24:
            candidate = emit(kIROp_ShapePermute, packty, {pack, duplicate});
            break;
        case 25:
            candidate = emit(kIROp_ShapeSwap, packty, {pack, one, zero});
            break;
        case 26:
            candidate = emit(kIROp_ShapeSwap, packty, {pack, two, two});
            break;
        case 27:
            candidate = emit(kIROp_ShapeReduce, packty, {pack, one});
            break;
        case 28:
            candidate = emit(kIROp_MakeTuple, tuplety, {pack, one});
            break;
        case 29:
            candidate = emit(kIROp_GetArrayLength, i, {array});
            break;
        case 30:
            candidate = emit(kIROp_GetElement, i, {array, zero});
            break;
        case 31:
            candidate = emit(kIROp_GetElement, i, {array, x});
            break;
        case 32:
            candidate = emit(kIROp_GetElement, i, {splat, x});
            break;
        case 33:
            candidate = emit(kIROp_GetElement, i, {vecval, one});
            break;
        case 34:
            candidate = emit(kIROp_GetElement, i, {nestedvec, two});
            break;
        case 35:
            candidate = emit(kIROp_FieldExtract, i, {recordval, key1});
            break;
        case 36:
            candidate = emit(kIROp_UpdateElement, arr, {array, x, zero});
            break;
        case 37:
            candidate = emit(kIROp_UpdateElement, arr, {splat, x, one});
            break;
        case 38:
            candidate = emit(kIROp_UpdateElement, record, {recordval, x, key1});
            break;
        case 39:
            candidate = emit(kIROp_GetElement, i, {updated, zero});
            break;
        case 40:
            candidate = emit(kIROp_GetElement, i, {updated, one});
            break;
        case 41:
            candidate = emit(kIROp_GetElement, i, {updated, x});
            break;
        case 42:
            candidate = emit(kIROp_UpdateElement, arr, {updated, x, one});
            break;
        case 43:
            candidate = emit(kIROp_UpdateElement, arr, {updated, x, zero});
            break;
        case 44:
            candidate = emit(kIROp_UpdateElement, record, {changedrec, x, key1});
            break;
        case 45:
            candidate = emit(kIROp_FieldExtract, i, {changedrec, key0});
            break;
        case 46:
            candidate = emit(kIROp_FieldExtract, i, {changedrec, key1});
            break;
        case 47:
            candidate = emit(kIROp_IntCast, i, {x});
            break;
        case 48:
            candidate = emit(kIROp_CastIntToFloat, fvec, {vecval});
            break;
        case 49:
            candidate = emit(kIROp_CastIntToFloat, fvec, {constvec});
            break;
        case 50:
            candidate = emit(kIROp_BitCast, i, {x});
            break;
        case 51:
            candidate = emit(kIROp_GetOptionalValue, i, {present});
            break;
        case 52:
            candidate = emit(kIROp_OptionalHasValue, boolean, {present});
            break;
        case 53:
            candidate = emit(kIROp_OptionalHasValue, boolean, {absent});
            break;
        case 54:
            candidate = emit(kIROp_OptionalHasValue, boolean, {doublepresent});
            break;
        case 55:
            candidate = emit(kIROp_GetConditionalValue, i, {x});
            break;
        case 56:
            candidate = emit(kIROp_GetConditionalValue, fp, {x});
            break;
        case 57:
            candidate = emit(kIROp_DefaultConstruct, vec, {});
            break;
        case 58:
            candidate = emit(kIROp_BuiltinCast, arr, {vecval});
            break;
        case 59:
            candidate = emit(kIROp_BuiltinCast, vec, {array});
            break;
        case 60:
            candidate = emit(kIROp_VectorReshape, i, {vecval});
            break;
        case 61:
            candidate = emit(kIROp_VectorReshape, bigvec, {vecval});
            break;
        case 62:
            candidate = emit(kIROp_Swizzle, i, {x, zero});
            break;
        case 63:
            candidate = emit(kIROp_Swizzle, vec, {x, zero, zero});
            break;
        case 64:
            candidate = emit(kIROp_Swizzle, vec, {vecval, one, zero});
            break;
        case 65:
            candidate = emit(kIROp_Swizzle, i, {vecval, one});
            break;
        case 66:
            candidate = emit(kIROp_TypeEquals, boolean, {i, fp});
            break;
        case 67:
            candidate = emit(kIROp_TypeEquals, boolean, {x, i});
            break;
        case 68:
            candidate = emit(kIROp_IsInt, boolean, {vecval});
            break;
        case 69:
            candidate = emit(kIROp_IsFloat, boolean, {fx});
            break;
        case 70:
            candidate = emit(kIROp_IsHalf, boolean, {fx});
            break;
        case 71:
            candidate = emit(kIROp_IsUnsignedInt, boolean, {x});
            break;
        case 72:
            candidate = emit(kIROp_IsSignedInt, boolean, {x});
            break;
        case 73:
            candidate = emit(kIROp_IsBool, boolean, {cond});
            break;
        case 74:
            candidate = emit(kIROp_IsVector, boolean, {vecval});
            break;
        case 75:
            candidate = emit(kIROp_IsCoopFloat, boolean, {fx});
            break;
        case 76:
            candidate = emit(kIROp_IsBindlessTextureNVEncodable, boolean, {x});
            break;
        case 77:
            candidate = emit(kIROp_GetNaturalStride, i, {vecval});
            break;
        case 78:
            candidate = emit(kIROp_GetNaturalAlignment, i, {vecval});
            break;
        case 79:
            candidate = emit(kIROp_SizeOf, i, {vec, layout});
            break;
        case 80:
            candidate = emit(kIROp_AlignOf, i, {arr, layout});
            break;
        case 81:
            candidate = emit(kIROp_SizeOf, i, {vec, layout});
            break;
        case 82:
            candidate = emit(kIROp_Load, i, {poisonptr});
            break;
        case 83:
            candidate = emit(kIROp_CastPtrToBool, boolean, {address});
            break;
        case 84:
            candidate = emit(kIROp_GetElement, i, {updated, one});
            break;
        case 85:
            candidate = emit(kIROp_Add, i, {one, two});
            break;
        case 86:
            candidate = emit(kIROp_Add, i, {x, zero});
            break;
        case 87:
            candidate = emit(kIROp_ShapeReduce, packty, {pack, zero});
            break;
        case 88:
            candidate = emit(kIROp_Add, i, {x, zero});
            break;
        case 89:
            candidate = emit(kIROp_GetOptionalValue, i, {present});
            break;
        case 90:
            candidate = emit(kIROp_MatrixReshape, bigger, {matrixval});
            break;
        case 91:
            candidate = emit(kIROp_CastIntToFloat, floatmat, {matrixval});
            break;
        case 92:
            candidate = emit(kIROp_MakeCoopVectorFromValuePack, coop, {pack});
            break;
        case 93:
            candidate = emit(kIROp_MakeCoopVectorFromValuePack, coop, {pack});
            break;
        case 96:
            b.setInsertInto(m->getModuleInst());
            candidate = b.emitAdd(i, zero, one);
            b.setInsertInto(f->getFirstBlock());
            break;
        case 94:
        case 95:
            {
                auto field = emit(kIROp_FieldExtract, arr, {changedrec, key0});
                candidate = emit(kIROp_GetElement, i, {field, mode == 94 ? one : x});
                break;
            }
        }
        candidate->sourceLoc = loc;
        auto ret = b.emitReturn(candidate);
        IRType* params[] = {i, fp, arr, record};
        f->setFullType(b.getFuncType(4, params, candidate->getDataType()));
        bool changed;
        auto t = mode == 81 ? nullptr : &target;
        if (mode == 7 || mode == 6 || mode == 88)
            changed = peepholeOptimize(t, (IRInst*)f);
        else if ((mode >= 84 && mode <= 86) || mode == 93)
            changed = tryReplaceInstUsesWithSimplifiedValue(t, m, candidate);
        else if (mode == 87 || mode == 96)
            changed = peepholeOptimizeGlobalScope(t, m);
        else if (mode == 89)
            changed = peepholeOptimize(t, m.Ptr(), {});
        else
            changed = peepholeOptimizeInst(t, m, candidate);
        std::cout << "case " << mode << " " << changed << " " << (candidate->getParent() != nullptr)
                  << " " << int(ret->getOperand(0)->getOp()) << "\n";
        if (mode == 96 && (!changed || ret->getOperand(0) != one))
            return 1;
        showFunction(f, sources);
    }

    for (int mode = 0; mode < 11; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto iface = b.createInterfaceType(0, nullptr);
        auto table = b.createWitnessTable(iface, i);
        auto key = b.createStructKey();
        auto other = b.createStructKey();
        auto missing = b.createStructKey();
        b.createWitnessTableEntry(table, other, two);
        b.createWitnessTableEntry(table, key, one);
        if (mode == 1 || mode == 2)
            b.addDecoration(table, kIROp_UserExternDecoration);
        auto f = b.createFunc();
        IRType* param = i;
        f->setFullType(b.getFuncType(1, &param, i));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto x = b.emitParam(i);
        if (mode < 4)
        {
            IRInst* args[] = {table, mode == 3 ? missing : key};
            b.emitReturn(b.emitIntrinsicInst(i, kIROp_LookupWitnessMethod, 2, args));
        }
        else if (mode < 7)
        {
            auto v = b.emitVar(i);
            IRInst* value = mode == 4 ? static_cast<IRInst*>(b.getPoison(i))
                                      : b.emitLoadFromUninitializedMemory(i);
            if (mode == 6)
                b.emitDebugValue(v, value);
            else
                b.emitStore(v, value);
            b.emitReturn(x);
        }
        else
        {
            auto sum = b.emitAdd(i, x, one);
            auto cond = b.emitLess(x, two);
            auto a = b.emitBlock();
            auto c = b.emitBlock();
            auto join = b.emitBlock();
            b.setInsertInto(entry);
            b.emitIfElse(cond, a, c, join);
            b.setInsertInto(a);
            IRInst* value = mode == 7 ? one : sum;
            b.emitBranch(join, 1, &value);
            b.setInsertInto(c);
            if (mode == 10)
                value = b.getPoison(i);
            b.emitBranch(join, 1, &value);
            b.setInsertInto(join);
            b.emitReturn(b.emitParam(i));
        }
        bool changed = peepholeOptimize(
            mode == 8 ? nullptr : &target,
            m.Ptr(),
            mode == 1 ? PeepholeOptimizationOptions::getPrelinking()
                      : PeepholeOptimizationOptions{});
        std::cout << "special " << mode << " " << changed << "\n";
        showFunction(f, sources);
    }

    for (int mode = 0; mode < 7; mode++)
    {
        TargetRequest req(linkage, CodeGenTarget::SPIRV);
        if (mode == 1)
            req.getOptionSet().set(CompilerOptionName::EmitSpirvMethod, SLANG_EMIT_SPIRV_VIA_GLSL);
        TargetProgram spv(program, &req);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        auto shape = b.getType(kIROp_TextureShape2DType);
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto flag = b.getIntValue(b.getUIntType(), 1);
        IRInst* args[] = {i, shape, zero, zero, zero, one, zero, flag, zero};
        auto combined = b.getType(kIROp_TextureType, 9, args);
        args[7] = b.getIntValue(b.getUIntType(), 0);
        auto plain = b.getType(kIROp_TextureType, 9, args);
        auto sampler = b.getType(kIROp_SamplerStateType);
        auto f = b.createFunc();
        b.setInsertInto(f);
        b.emitBlock();
        IRInst* value;
        if (mode <= 2)
            value = b.emitLoadFromUninitializedMemory(combined);
        else
        {
            IRInst* pair = nullptr;
            if (mode == 3)
                pair = b.getPoison(combined);
            else
            {
                auto texture = b.emitLoadFromUninitializedMemory(mode == 6 ? combined : plain);
                auto state = b.emitLoadFromUninitializedMemory(sampler);
                pair = b.emitMakeCombinedTextureSampler(combined, texture, state);
            }
            value = b.emitIntrinsicInst(
                mode == 5 ? sampler : plain,
                mode == 5 ? kIROp_CombinedTextureSamplerGetSampler
                          : kIROp_CombinedTextureSamplerGetTexture,
                1,
                &pair);
        }
        IRInst* returned = mode == 2 ? b.getPoison(combined) : value;
        f->setFullType(b.getFuncType(0, nullptr, returned->getDataType()));
        b.emitReturn(returned);
        auto changed = peepholeOptimizeInst(&spv, m, value);
        std::cout << "texture " << mode << " " << changed << "\n";
        showFunction(f, sources);
    }
    return 0;
}

static uint32_t profileCalls(const char* name)
{
    SlangProfiler snapshot(PerformanceProfiler::getProfiler());
    uint32_t count = 0;
    for (uint32_t i = 0; i < snapshot.getEntryCount(); i++)
        if (std::strcmp(snapshot.getEntryName(i), name) == 0)
            count += snapshot.getEntryInvocationTimes(i);
    return count;
}

static int exerciseSimplification()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("pipeline.slang"),
        String("x / 0\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (int driver = 0; driver < 3; driver++)
        for (int mode = 0; mode < 14; mode++)
        {
            TargetRequest request(linkage, CodeGenTarget::HLSL);
            TargetProgram target(program, &request);
            bool minimal = mode == 3 || mode == 4;
            target.getOptionSet().set(CompilerOptionName::MinimumSlangOptimization, minimal);
            target.getOptionSet().set(CompilerOptionName::PreserveParameters, mode == 4);
            auto t = mode == 0 ? nullptr : &target;
            auto opt = (mode == 2 || mode == 4 || mode >= 12) ? IRSimplificationOptions::getFast(t)
                                                : IRSimplificationOptions::getDefault(t);
            opt.removeRedundancy = mode == 1 || mode == 5 || mode >= 12;
            opt.hoistLoopInvariantInsts = mode == 5 || mode == 13;
            opt.peepholeOptions.isPrelinking = mode == 11;
            std::cout << driver << " " << mode << " "
                      << opt.cfgOptions.removeTrivialSingleIterationLoops
                      << opt.cfgOptions.removeSideEffectFreeLoops << opt.minimalOptimization
                      << opt.deadCodeElimOptions.keepGlobalParamsAlive
                      << opt.deadCodeElimOptions.useFastAnalysis << "\n";
            auto m = IRModule::create(session);
            IRBuilder b(m);
            b.setInsertInto(m->getModuleInst());
            auto i = b.getIntType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            auto unused = b.createGlobalParam(i);
            IRInst* lookupArgs[2] = {};
            if (mode == 10 || mode == 11)
            {
                auto table = b.createWitnessTable(b.createInterfaceType(0, nullptr), i);
                auto key = b.createStructKey();
                b.createWitnessTableEntry(table, key, two);
                b.addDecoration(table, kIROp_UserExternDecoration);
                lookupArgs[0] = table;
                lookupArgs[1] = key;
            }
            IRType* param = i;
            auto sig = b.getFuncType(1, &param, i);
            auto helper = b.createFunc();
            helper->setFullType(sig);
            b.setInsertInto(helper);
            b.emitBlock();
            auto p = b.emitParam(i);
            b.emitReturn(b.emitAdd(i, p, zero));
            b.setInsertInto(m->getModuleInst());
            auto f = b.createFunc();
            b.addDecoration(f, kIROp_KeepAliveDecoration);
            f->setFullType(sig);
            b.setInsertInto(f);
            auto start = b.emitBlock();
            IRInst* x = b.emitParam(i);
            b.emitCallInst(i, helper, 1, &x);
            auto v = b.emitVar(i);
            auto cond = b.emitLess(mode == 0 || mode == 1 ? zero : x, one);
            auto a = b.emitBlock();
            auto c = b.emitBlock();
            auto join = b.emitBlock();
            b.setInsertInto(start);
            b.emitIfElse(cond, a, c, join);
            b.setInsertInto(a);
            b.emitStore(v, b.emitAdd(i, one, one));
            b.emitBranch(join);
            b.setInsertInto(c);
            b.emitStore(v, mode == 5 ? two : x);
            b.emitBranch(join);
            b.setInsertInto(join);
            auto y = b.emitLoad(v);
            auto z = b.emitAdd(i, y, zero);
            if (mode == 6 || mode == 7)
            {
                IRInst* args[] = {z, zero};
                z = b.emitIntrinsicInst(i, kIROp_Div, 2, args);
                z->sourceLoc = loc;
            }
            if (mode == 10 || mode == 11)
            {
                auto value = b.emitIntrinsicInst(i, kIROp_LookupWitnessMethod, 2, lookupArgs);
                z = b.emitAdd(i, z, value);
            }
            if (mode >= 12)
            {
                auto header = b.emitBlock();
                auto body = b.emitBlock();
                auto end = b.emitBlock();
                b.setInsertInto(join);
                b.emitLoop(header, end, header, 1, &z);
                b.setInsertInto(header);
                auto p = b.emitParam(i);
                b.emitIfElse(b.emitLess(p, x), body, end, body);
                b.setInsertInto(body);
                auto invariant = b.emitAdd(i, x, two);
                auto next = b.emitAdd(i, p, invariant);
                b.emitBranch(header, 1, &next);
                b.setInsertInto(end);
                z = p;
            }
            b.emitReturn(z);
            DiagnosticSink sink(&sources, nullptr);
            if (mode == 7)
                applySparseConditionalConstantPropagation((IRInst*)f, t, &sink);
            Dictionary<IRInst*, bool> cache;
            cache.add(unused, true);
            if (mode != 9)
                opt.deadCodeElimOptions.calleeSideEffectCache = &cache;
            auto calls = profileCalls("simplifyIR");
            if (driver == 0)
                simplifyIR(m, t, opt, &sink);
            if (driver == 1)
                simplifyNonSSAIR(m, t, opt, &sink);
            if (driver == 2)
                simplifyFunc(t, f, opt, &sink);
            std::cout << (profileCalls("simplifyIR") - calls) << " ";
            std::cout << sink.getErrorCount() << " " << cache.getCount() << " "
                      << cache.containsKey(unused) << " " << (unused->getParent() != nullptr) << " "
                      << (helper->getParent() != nullptr) << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            showFunction(f, sources);
        }
    return 0;
}

static int exerciseLoopUnroll()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("unroll.slang"),
        String("for\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    for (int mode = 0; mode < 23; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        IRInst* zero = b.getIntValue(0);
        IRInst* one = b.getIntValue(1);
        IRInst* two = b.getIntValue(2);
        IRType* param = i;
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(1, &param, i));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        IRInst* input = b.emitParam(i);
        auto header = b.emitBlock();
        auto body = b.emitBlock();
        auto cont = mode >= 11 && mode <= 13 ? b.emitBlock() : header;
        auto end = b.emitBlock();
        b.setInsertInto(entry);
        auto loop = b.emitLoop(header, end, cont, 1, &zero);
        loop->sourceLoc = loc;
        if (mode == 17)
            b.addDecoration(loop, kIROp_ForceUnrollDecoration, input);
        else if (mode != 0 && mode != 14)
            b.addLoopForceUnrollDecoration(
                loop,
                mode == 3    ? 0
                : mode == 4  ? 1
                : mode == 5  ? -1
                : mode == 18 ? 10000
                             : 2);
        if (cont != header)
            b.addLoopMaxItersDecoration(loop, two);
        b.setInsertInto(header);
        IRInst* p = b.emitParam(i);
        if (mode == 8)
            b.addNameHintDecoration(p, toSlice("counter"));
        IRInst* vector = nullptr;
        if (mode >= 21)
        {
            IRInst* typeArgs[] = {i, two};
            auto coop = b.getType(kIROp_CoopVectorType, 2, typeArgs);
            IRInst* elements[] = {one, two};
            auto pack = b.emitMakeValuePack(2, elements);
            vector = b.emitIntrinsicInst(coop, kIROp_MakeCoopVectorFromValuePack, 1, &pack);
            if (vector->getParent() != header)
                return 2;
        }
        IRInst* bound = mode == 2 || mode == 20 ? zero : mode == 6 || mode == 15 ? input : two;
        auto value = mode == 19 ? b.emitAdd(i, p, input) : p;
        if (mode == 9)
        {
            IRInst* cases[] = {zero, body, one, body, two, end};
            b.emitSwitch(p, end, end, 6, cases);
        }
        else
            b.emitIfElse(
                mode == 22 ? b.getBoolValue(false) : b.emitLess(p, bound),
                body,
                end,
                body);
        b.setInsertInto(body);
        IRInst* address = mode == 20 ? b.emitVar(i) : mode == 22 ? vector : nullptr;
        if (mode == 16)
        {
            auto inner = b.emitBlock();
            auto again = b.emitBlock();
            auto done = b.emitBlock();
            b.setInsertInto(body);
            auto nested = b.emitLoop(inner, done, inner, 1, &zero);
            b.addLoopForceUnrollDecoration(nested, 2);
            b.setInsertInto(inner);
            auto j = b.emitParam(i);
            b.emitIfElse(b.emitLess(j, p), again, done, again);
            b.setInsertInto(again);
            auto step = b.emitAdd(i, j, one);
            b.emitBranch(inner, 1, &step);
            b.setInsertInto(done);
        }
        if (mode == 12 || mode == 13)
        {
            b.emitBranch(cont);
            b.setInsertInto(cont);
        }
        auto next = b.emitAdd(i, p, one);
        b.emitBranch(header, 1, &next);
        if (mode == 11)
        {
            b.setInsertInto(cont);
            address = b.emitVar(i);
            b.emitUnreachable();
        }
        b.setInsertInto(end);
        auto checkpoint = address ? b.emitReportCheckpointStore(i, f, address) : nullptr;
        b.emitReturn(mode == 7 ? input : mode == 8 ? b.emitAdd(i, p, p) : value);
        DiagnosticSink sink(&sources, nullptr);
        bool changed = mode == 14;
        bool ok = true;
        auto calls = profileCalls("unrollLoopsInModule");
        if (mode == 10 || mode == 11)
            eliminateContinueBlocks(m, (IRLoop*)loop);
        else if (mode == 12)
            eliminateContinueBlocksInFunc(m, f);
        else if (mode % 2 == 0)
            ok = unrollLoopsInModule(m, nullptr, &sink, mode == 18 ? nullptr : &changed);
        else
            ok = unrollLoopsInFunc(nullptr, m, f, mode == 15 ? nullptr : &sink, &changed);
        std::cout << "case " << mode << " " << ok << " " << changed << " " << sink.getErrorCount()
                  << " " << (profileCalls("unrollLoopsInModule") - calls) << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        if (checkpoint)
        {
            auto observed = checkpoint->getOperand(2);
            std::cout << (observed == address) << (!observed->getParent())
                      << (!observed->getFullType()) << "\n";
        }
        else
            showFunction(f, sources);
    }
    return 0;
}

static int exerciseMultiLevelBreak()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::HLSL);
    TargetProgram target(program, &request);
    for (int mode = 0; mode < 17; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto i = b.getIntType();
        IRInst* zero = b.getIntValue(0);
        IRInst* one = b.getIntValue(1);
        IRType* param = i;
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(1, &param, i));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        IRInst* x = b.emitParam(i);
        auto cond = b.emitLess(x, one);
        if (mode == 0)
            b.emitReturn(x);
        else if (mode == 15)
        {
            auto head = b.emitBlock();
            auto body = b.emitBlock();
            auto latch = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(entry);
            b.emitLoop(head, end, head);
            b.setInsertInto(head);
            b.emitIfElse(cond, end, body, end);
            b.setInsertInto(body);
            b.emitBranch(cond, end, latch);
            b.setInsertInto(latch);
            b.emitBranch(head);
            b.setInsertInto(end);
            b.emitReturn(x);
        }
        else
        {
            bool deep = mode == 8 || mode == 9 || mode == 14;
            bool special = mode == 6 || mode == 7;
            auto outer = b.emitBlock();
            auto mid = deep ? b.emitBlock() : outer;
            auto inner = b.emitBlock();
            auto leave = b.emitBlock();
            auto local = b.emitBlock();
            auto innerExit = b.emitBlock();
            auto midExit = deep && mode != 9 ? b.emitBlock() : innerExit;
            auto cont = special ? b.emitBlock() : outer;
            auto end = b.emitBlock();
            b.setInsertInto(entry);
            if (mode == 4)
            {
                IRInst* cases[] = {zero, outer};
                b.emitSwitch(x, end, end, 2, cases);
            }
            else
                b.emitLoop(outer, end, cont);
            if (deep)
            {
                b.setInsertInto(outer);
                b.emitLoop(mid, midExit, mid);
            }
            b.setInsertInto(mid);
            if (mode == 5 || mode == 11)
            {
                IRInst* cases[] = {zero, inner, one, innerExit};
                b.emitSwitch(x, innerExit, innerExit, mode == 5 ? 2 : 4, cases);
            }
            else
                b.emitLoop(inner, innerExit, inner);
            b.setInsertInto(inner);
            if (mode == 1)
                b.emitIfElse(cond, end, local, end);
            else if (mode == 13)
                b.emitIfElse(cond, leave, innerExit, innerExit);
            else
                b.emitIfElse(cond, leave, local, local);
            b.setInsertInto(leave);
            IRInst* outgoing = mode == 16 ? b.emitAdd(i, x, one) : x;
            if (mode == 1 || mode == 12)
                b.emitBranch(innerExit);
            else if (mode == 10)
                b.emitBranch(end, 1, &one);
            else
                b.emitBranch(special ? cont : end);
            b.setInsertInto(local);
            if (mode == 3 || mode == 9 || mode == 13)
                b.emitUnreachable();
            else if (mode == 7)
                b.emitBranch(end);
            else if (mode == 14)
                b.emitBranch(midExit);
            else
                b.emitBranch(innerExit);
            b.setInsertInto(innerExit);
            if (mode == 3 || mode == 9 || mode == 7)
                b.emitUnreachable();
            else if (mode == 10)
                b.emitBranch(end, 1, &x);
            else
                b.emitBranch(mode == 16 ? outer : deep ? midExit : end);
            if (midExit != innerExit)
            {
                b.setInsertInto(midExit);
                b.emitBranch(end);
            }
            if (special)
            {
                b.setInsertInto(cont);
                b.emitBranch(outer);
            }
            b.setInsertInto(end);
            if (mode == 10)
                b.emitReturn(b.emitParam(i));
            else
                b.emitReturn(outgoing);
        }
        if (mode % 2 == 0)
            eliminateMultiLevelBreak(m, &target);
        else
            eliminateMultiLevelBreakForFunc(&target, m, f);
        std::cout << "case " << mode << "\n";
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseCallSpecialization()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    DiagnosticSink sink(&sources, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::SPIRV);
    TargetProgram target(program, &request);
    CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
    CodeGenContext context(&shared);
    for (int mode = 0; mode < 44; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto emit = [&](IROp op, IRType* ty, std::initializer_list<IRInst*> args)
        { return b.emitIntrinsicInst(ty, op, UInt(args.size()), args.begin()); };
        auto i = b.getIntType();
        IRInst* zero = b.getIntValue(0);
        IRInst* one = b.getIntValue(1);
        IRInst* four = b.getIntValue(4);
        IRInst* n = b.getIntValue(mode == 30 ? 4 : 8);
        if (mode == 38)
            n = b.createGlobalParam(i);
        auto array = b.getArrayType(i, n);
        auto unsized = b.getType(kIROp_UnsizedArrayType, i);
        auto record = b.createStructType();
        auto key = b.createStructKey();
        b.createStructField(record, key, i);
        IRType* single = i;
        auto unary = b.getFuncType(1, &single, i);
        IRType* formal = i;
        IRType* actual = i;
        IRType* globalType = i;
        bool higher = mode == 17 || mode == 18 || mode == 41;
        bool arrays = (mode >= 19 && mode <= 24) || mode == 38 || mode == 39;
        bool buffer = mode >= 25 && mode <= 30;
        if (higher)
        {
            formal = actual = globalType = unary;
        }
        if (arrays)
        {
            formal = mode == 24 ? (IRType*)array : unsized;
            actual = mode == 23 ? unsized : (IRType*)array;
            if ((mode >= 20 && mode <= 22) || mode == 39)
            {
                auto op = mode == 39   ? kIROp_BorrowInOutParamType
                          : mode == 20 ? kIROp_RefParamType
                          : mode == 21 ? kIROp_OutParamType
                                       : kIROp_BorrowInParamType;
                formal = b.getType(op, unsized);
                actual = b.getType(kIROp_PtrType, array);
            }
            globalType = actual;
        }
        if (buffer)
        {
            formal = actual = array;
            globalType = mode == 26 ? b.getType(kIROp_HLSLByteAddressBufferType)
                         : mode == 27 || mode == 28
                             ? b.getType(kIROp_PtrType, array)
                             : b.getType(kIROp_HLSLStructuredBufferType, array);
        }
        if (mode == 8)
            globalType = b.getType(kIROp_PtrType, i);
        if (mode >= 9 && mode <= 11)
            globalType = array;
        if (mode == 12 || mode == 42)
            globalType = record;
        if (mode == 33)
            globalType = b.getType(kIROp_PtrType, array);
        if (mode == 34)
            globalType = b.getType(kIROp_PtrType, record);
        if (mode == 36)
            globalType = b.getType(kIROp_HLSLRWStructuredBufferType, i);
        IRInst* global = b.createGlobalParam(globalType);
        IRInst* other = b.createGlobalParam(globalType);
        IRInst* leaf = nullptr;
        if (mode == 17 || mode == 37)
        {
            auto fn = b.createFunc();
            fn->setFullType(unary);
            b.setInsertInto(fn);
            b.emitBlock();
            b.emitReturn(b.emitAdd(i, b.emitParam(i), one));
            if (mode == 17)
                global = fn;
            else
                leaf = fn;
            b.setInsertInto(m->getModuleInst());
        }
        auto helper = b.createFunc();
        IRType* companion = mode == 43 ? b.getType(kIROp_PtrType, (IRInst*)nullptr) : i;
        IRType* types[] = {formal, companion};
        helper->setFullType(b.getFuncType(2, types, i));
        b.addNameHintDecoration(helper, toSlice("consume"));
        if (mode == 5)
            b.addTargetIntrinsicDecoration(helper, CapabilitySet(), toSlice("native"));
        if (mode == 6)
            b.addDecoration(helper, kIROp_KeepAliveDecoration);
        if (mode == 7)
        {
            b.addDecoration(helper, kIROp_ReadNoneDecoration);
            b.addDecoration(helper, kIROp_NoSideEffectDecoration);
            b.addExportDecoration(helper, toSlice("exported"));
        }
        if (mode != 4)
        {
            b.setInsertInto(helper);
            b.emitBlock();
            IRInst* p = b.emitParam(formal);
            IRInst* y = b.emitParam(companion);
            if (mode == 43)
            {
                b.addDecoration(b.emitLoad(i, y), kIROp_KeepAliveDecoration);
                y = one;
            }
            if (mode == 41)
                y = one;
            IRInst* result = p;
            if (leaf)
                result = b.emitCallInst(i, leaf, 1, &p);
            if (higher)
                result = b.emitCallInst(i, p, 1, &y);
            else if (arrays || buffer)
            {
                if ((mode >= 20 && mode <= 22) || mode == 39)
                    result = b.emitLoad(unsized, p);
                result = emit(kIROp_GetElement, i, {result, zero});
            }
            b.emitReturn(b.emitAdd(i, result, y));
        }
        b.setInsertInto(m->getModuleInst());
        auto caller = b.createFunc();
        caller->setFullType(unary);
        b.setInsertInto(caller);
        b.emitBlock();
        IRInst* x = b.emitParam(i);
        auto invoke = [&](IRInst* root, IRInst* index) -> IRInst*
        {
            IRInst* a = root;
            if (mode == 42)
                a = emit(kIROp_FieldExtract, i, {root, nullptr});
            if (mode == 1)
                a = x;
            if (mode == 8 || mode == 27 || mode == 28)
                a = b.emitLoad(actual, root);
            if (mode >= 9 && mode <= 11)
            {
                if (mode == 10 || (mode == 11 && index == x))
                {
                    auto marked = emit(kIROp_NonUniformResourceIndex, i, {index});
                    index = b.emitAdd(i, emit(kIROp_IntCast, i, {marked}), one);
                }
                a = emit(kIROp_GetElement, i, {root, index});
            }
            if (mode == 12)
                a = b.emitFieldExtract(i, root, key);
            if (mode == 13)
                a = emit(kIROp_CastDescriptorHandleToResource, i, {x});
            if (mode == 14)
                a = b.emitLoadFromUninitializedMemory(i);
            if (mode == 15)
                a = emit(kIROp_MakeCombinedTextureSampler, i, {root, other});
            if (mode == 16)
            {
                auto heap = emit(kIROp_SPIRVResourceHeap, globalType, {});
                a = emit(kIROp_SPIRVLoadDescriptorFromHeap, i, {heap, index});
            }
            if (mode == 25 || mode == 30)
                a = emit(kIROp_StructuredBufferLoad, array, {root, index});
            if (mode == 26)
                a = emit(kIROp_ByteAddressBufferLoad, array, {root, zero, four});
            if (mode == 28)
                b.emitStore(root, b.getPoison(array));
            if (mode == 29)
                a = b.getPoison(array);
            if (mode == 31)
                a = emit(kIROp_CastDynamicResource, i, {root});
            if (mode == 32)
                a = emit(kIROp_SizedBufferToUnsizedBuffer, i, {root});
            if (mode == 33)
                a = b.emitLoad(
                    i,
                    emit(kIROp_GetElementPtr, b.getType(kIROp_PtrType, i), {root, index}));
            if (mode == 34)
                a = b.emitLoad(i, b.emitFieldAddress(b.getType(kIROp_PtrType, i), root, key));
            if (mode == 35)
                a = b.emitLoad(i, b.emitVar(i, AddressSpace::UserPointer));
            if (mode == 36)
                a = b.emitLoad(
                    i,
                    emit(
                        kIROp_RWStructuredBufferGetElementPtr,
                        b.getType(kIROp_PtrType, i),
                        {root, index}));
            IRInst* second = mode == 40 ? emit(kIROp_NonUniformResourceIndex, i, {x}) : x;
            if (mode == 43)
                second = b.createGlobalParam(companion);
            IRInst* args[] = {a, mode == 41 ? nullptr : second};
            return b.emitCallInst(i, helper, 2, args);
        };
        auto value = invoke(global, x);
        if (mode == 2 || mode == 3 || mode == 9 || mode == 10 || mode == 11 || mode == 19 ||
            mode == 25)
            value = b.emitAdd(i, value, invoke(mode == 3 ? other : global, one));
        b.emitReturn(value);
        struct FirstParameter : FunctionCallSpecializeCondition
        {
            bool acceptsExtra = false;
            bool doesParamWantSpecialization(IRParam* p, IRInst*, IRCall*) override
            {
                return p == p->getParent()->getFirstChild();
            }
            bool isParamSuitableForSpecialization(IRParam* p, IRInst* a) override
            {
                return acceptsExtra ||
                       FunctionCallSpecializeCondition::isParamSuitableForSpecialization(p, a);
            }
        } condition;
        condition.acceptsExtra = mode == 14 || mode == 15;
        bool changed = false;
        if (higher)
            changed = specializeHigherOrderParameters(m, &context);
        else if (arrays)
            specializeArrayParameters(m, &context);
        else if (buffer)
            specializeFuncsForBufferLoadArgs(m, &context);
        else
            changed = specializeFunctionCalls(&context, m, &condition);
        std::cout << "case " << mode << " " << changed << " " << (helper->getParent() != nullptr)
                  << "\n";
        for (auto inst : m->getGlobalInsts())
            if (auto f = as<IRFunc>(inst))
                showFunction(f, sources);
    }
    return 0;
}

static int exerciseUndefinedHandles()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("handles.slang"),
        String("image\nsample\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    DiagnosticSink diagnostics(&sources, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::SPIRV);
    TargetProgram target(program, &request);
    CodeGenContext::Shared shared(&target, {}, &diagnostics, nullptr);
    CodeGenContext context(&shared);
    for (int mode = 0; mode < 24; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto emit = [&](IROp op, IRType* ty, std::initializer_list<IRInst*> args)
        { return b.emitIntrinsicInst(ty, op, UInt(args.size()), args.begin()); };
        auto i = b.getIntType();
        auto shape = b.getType(kIROp_TextureShape2DType);
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto flag = b.getIntValue(b.getUIntType(), 1);
        IRInst* args[] = {i, shape, zero, zero, zero, one, zero, flag, zero};
        auto combined = b.getType(kIROp_TextureType, 9, args);
        args[7] = b.getIntValue(b.getUIntType(), 0);
        auto plain = b.getType(kIROp_TextureType, 9, args);
        auto sampler = b.getType(kIROp_SamplerStateType);
        auto global = b.createGlobalParam(plain);
        auto other = b.createGlobalParam(sampler);
        bool pair = mode == 5 || mode == 6 || mode == 7 || mode == 14 || mode == 15;
        bool call = mode >= 13 && mode <= 16;
        IRFunc* helper = nullptr;
        if (call)
        {
            helper = b.createFunc();
            auto param = pair ? combined : plain;
            helper->setFullType(b.getFuncType(1, &param, i));
            if (mode != 16)
            {
                b.setInsertInto(helper);
                b.emitBlock();
                auto p = b.emitParam(param);
                b.emitReturn(emit(kIROp_ImageLoad, i, {p, zero, zero, zero}));
            }
            b.setInsertInto(m->getModuleInst());
        }
        auto f = b.createFunc();
        IRType* formal = plain;
        f->setFullType(b.getFuncType(1, &formal, i));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto local = b.emitParam(plain);
        IRInst* resource = global;
        if (mode == 2 || mode == 3 || mode == 5 || mode == 7 || mode == 9 || mode == 11 ||
            mode == 13 || mode == 16 || mode == 20)
            resource = b.getPoison(plain);
        else if (mode == 4)
        {
            IRInst* subargs[] = {i, zero};
            resource =
                b.emitLoadFromUninitializedMemory(b.getType(kIROp_SubpassInputType, 2, subargs));
        }
        else if (mode == 18)
            resource = b.getPoison(b.getType(kIROp_RaytracingAccelerationStructureType));
        else if (mode == 19)
            resource = b.getPoison(i);
        else if (mode == 17)
            resource = b.emitLoadFromUninitializedMemory(sampler);
        else if (mode != 0 && !pair)
            resource = b.emitLoadFromUninitializedMemory(plain);
        if (pair)
        {
            IRInst* state = other;
            if (mode != 5)
                state = b.emitLoadFromUninitializedMemory(sampler);
            if (mode == 15)
                resource = local;
            resource = emit(kIROp_MakeCombinedTextureSampler, combined, {resource, state});
        }
        IRInst* result = one;
        if (call)
            result = b.emitCallInst(i, helper, 1, &resource);
        else if (mode == 3)
            emit(kIROp_ImageStore, b.getVoidType(), {resource, zero, one});
        else if (mode == 4)
            result = emit(kIROp_SubpassLoad, i, {resource, zero});
        else if (pair)
            result = emit(kIROp_ImageGatherOffset, i, {resource, zero, zero, one});
        else if (mode == 8 || mode == 9 || mode == 23)
        {
            auto address =
                emit(kIROp_ImageSubscript, b.getType(kIROp_PtrType, i), {resource, zero, zero});
            if (mode == 23)
                result = b.emitLoad(i, address);
            else if (mode == 8)
                result = emit(kIROp_AtomicAdd, i, {address, one});
            else
                result = emit(kIROp_AtomicLoad, i, {address});
        }
        else if ((mode >= 10 && mode <= 12) || mode == 18 || mode == 19)
        {
            if (mode == 19)
                b.getPoison(sampler);
            auto block = b.emitSPIRVAsm(i);
            if (mode != 11)
                b.addDecoration(block, kIROp_AssumeValidResourceOperandsDecoration);
            b.setInsertInto(block);
            if (mode == 12)
                b.emitSPIRVAsmOperandLiteral(resource);
            else
                b.emitSPIRVAsmOperandInst(resource);
            if (mode == 10)
                b.emitSPIRVAsmOperandInst(resource);
            b.setInsertInto(entry);
            result = block;
        }
        else if (mode == 17 || mode == 20)
        {
            result = emit(kIROp_BitCast, i, {resource});
            result->sourceLoc = loc;
        }
        else
        {
            auto load = emit(kIROp_ImageLoad, i, {resource, zero, zero, zero});
            if (mode == 22)
                emit(kIROp_ImageStore, b.getVoidType(), {resource, zero, load});
            else if (mode != 21)
                result = load;
        }
        b.emitReturn(result);
        eliminateUndefinedOpaqueHandles(m, &context);
        bool aborted = false;
        DiagnosticSink sink(&sources, nullptr);
        if (mode == 0 || mode == 17 || mode == 18 || mode == 20)
        {
            try
            {
                diagnoseUndefinedOpaqueHandles(m, &sink);
            }
            catch (const AbortCompilationException&)
            {
                aborted = true;
            }
        }
        std::cout << "case " << mode << " " << aborted << " " << sink.getErrorCount() << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        for (auto inst : m->getGlobalInsts())
            if (auto func = as<IRFunc>(inst))
                showFunction(func, sources);
    }
    return 0;
}

static int exerciseAddressSpaces()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("slots.slang"),
        String("var slot\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    struct Assigner : NoOpInitialAddressSpaceAssigner
    {
        int visits = 0;
        bool tryAssignAddressSpace(IRInst* inst, AddressSpace& result) override
        {
            visits++;
            result = inst->getOp() == kIROp_Var ? AddressSpace::GroupShared
                                                : AddressSpace::StorageBuffer;
            return as<IRPtrTypeBase>(inst->getDataType()) != nullptr;
        }
        AddressSpace getLeafInstAddressSpace(IRInst* inst) override
        {
            return as<IRGlobalParam>(inst) ? getAddressSpaceFromVarType(inst->getDataType())
                                           : AddressSpace::Generic;
        }
    } custom;
    NoOpInitialAddressSpaceAssigner plain;
    for (int mode = 0; mode < 30; mode++)
    {
        custom.visits = 0;
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        auto one = b.getIntValue(1);
        auto zero = b.getIntValue(0);
        auto ptr = b.getType(kIROp_PtrType, i);
        IRType* storage = b.getPtrType(i, AddressSpace::StorageBuffer);
        IRType* user = b.getPtrType(i, AddressSpace::UserPointer);
        auto sb = b.createGlobalParam(storage);
        auto up = b.createGlobalParam(user);
        auto name = b.getStringValue(toSlice("main"));
        auto sig = b.getFuncType(0, nullptr, mode == 24 ? ptr : i);
        auto source = b.emitDebugSource(toSlice("slots.slang"), toSlice("var slot"), false);
        auto scope = b.emitDebugFunction(name, one, zero, source, sig);
        IRFunc* helper = nullptr;
        if ((mode >= 14 && mode <= 20) || mode >= 28)
        {
            helper = b.createFunc();
            IRType* second = i;
            if (mode == 28)
                second = b.getRateQualifiedType(b.getGroupSharedRate(), ptr);
            IRType* args[] = {ptr, second};
            helper->setFullType(b.getFuncType(2, args, mode == 19 ? storage : i));
            if (mode != 18)
            {
                b.setInsertInto(helper);
                b.emitBlock();
                auto p = b.emitParam(ptr);
                b.emitParam(second);
                if (mode == 19)
                    b.emitReturn(sb);
                else
                    b.emitReturn(b.emitLoad(i, p));
            }
            b.setInsertInto(m->getModuleInst());
        }
        auto f = b.createFunc();
        f->setFullType(sig);
        if (mode != 8 && mode != 20)
            b.addDecoration(
                f,
                kIROp_EntryPointDecoration,
                b.getIntValue((IRIntegerValue)Stage::Compute),
                name,
                name);
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto offset = [&](IRInst* base, IRType* ty) -> IRInst*
        {
            IRInst* args[] = {base, one};
            return b.emitIntrinsicInst(ty, kIROp_GetOffsetPtr, 2, args);
        };
        List<IRInst*> initial;
        IRInst* result = zero;
        if (mode <= 13)
        {
            auto other = b.emitVar(user);
            IRInst* slot;
            if (mode == 6 || mode == 7)
                slot = b.emitDebugVar(user, source, one, zero, scope);
            else
                slot = b.emitVar(mode == 9 ? storage : user);
            slot->sourceLoc = loc;
            b.addNameHintDecoration(slot, toSlice("slot"));
            if (mode == 6 || mode == 7)
            {
                b.emitDebugValue(slot, sb);
                if (mode == 7)
                    b.emitDebugValue(slot, up);
            }
            else if (mode != 10)
            {
                b.emitStore(slot, mode == 11 ? offset(sb, user) : static_cast<IRInst*>(sb));
                if (mode == 2 || mode == 3 || mode == 13)
                    b.emitStore(slot, up);
                if (mode == 4)
                    b.emitStore(slot, sb);
            }
            IRInst* read = b.emitLoad(slot);
            if (mode == 5 || mode == 9 || mode == 12 || mode == 13)
            {
                if (mode == 12)
                    read = offset(read, user);
                b.emitStore(other, read);
                if (mode == 13)
                    b.emitStore(other, sb);
                read = b.emitLoad(other);
            }
            result = b.emitLoad(i, offset(read, user));
        }
        else if (helper)
        {
            IRInst* first = sb;
            if (mode == 14 || mode == 19)
                first = b.emitVar(i, AddressSpace::StorageBuffer);
            if (mode == 29)
                first = b.getPoison(ptr);
            auto call = [&](IRInst* a, IRInst* second)
            {
                IRInst* args[] = {a, second};
                return b.emitCallInst(mode == 19 ? ptr : i, helper, 2, args);
            };
            result = call(first, mode == 28 ? static_cast<IRInst*>(up) : one);
            if (mode == 28)
                result = call(first, sb);
            if (mode == 29)
                result = call(first, one);
            if (mode == 15 || mode == 16)
                result = call(mode == 16 ? up : sb, one);
            if (mode == 19)
                result = b.emitLoad(i, result);
        }
        else if (mode <= 23 || mode == 27)
        {
            IRInst* base = sb;
            if (mode == 23)
                base = b.emitVar(i, AddressSpace::StorageBuffer);
            auto target = b.emitBlock();
            b.emitParam(i);
            auto p = b.emitParam(ptr);
            result = b.emitLoad(i, offset(p, ptr));
            b.emitReturn(result);
            b.setInsertInto(entry);
            IRInst* args[] = {one, base};
            if (mode == 22)
                b.emitLoop(target, target, target, 2, args);
            else
                b.emitBranch(target, 2, args);
            if (mode == 21 || mode == 22)
                initial.add(base);
            result = nullptr;
        }
        else if (mode == 24)
            result = b.emitVar(i, AddressSpace::UserPointer);
        else if (mode == 25)
        {
            IRInst* base = b.emitVar(i);
            auto cast = b.emitIntrinsicInst(ptr, kIROp_BitCast, 1, &base);
            result = b.emitLoad(i, offset(cast, ptr));
        }
        else
        {
            initial.add(sb);
            result = b.emitLoad(i, offset(offset(offset(sb, ptr), ptr), ptr));
        }
        if (result)
            b.emitReturn(result);
        DiagnosticSink sink(&sources, nullptr);
        if (initial.getCount())
            propagateAddressSpaceFromInsts(_Move(initial));
        else
        {
            bool assign =
                mode == 15 || mode == 16 || mode == 18 || mode == 20 || mode == 25 || mode >= 27;
            specializeAddressSpace(
                m,
                assign ? &custom : &plain,
                mode == 1 || mode == 3 ? nullptr : &sink);
        }
        std::cout << "case " << mode << " " << sink.getErrorCount() << " " << custom.visits << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        for (auto inst : m->getGlobalInsts())
            if (auto func = as<IRFunc>(inst))
                showFunction(func, sources);
    }
    return 0;
}

static int exerciseAnyValueMarshalling()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (int mode = 0; mode < 43; mode++)
    {
        auto format = CodeGenTarget::SPIRV;
        if (mode == 23 || mode == 25 || mode == 26 || mode == 30 || mode == 31 || mode == 38)
            format = CodeGenTarget::CPPSource;
        if (mode == 24 || mode == 27)
            format = CodeGenTarget::CUDASource;
        if (mode == 28)
            format = CodeGenTarget::HostLLVMIR;
        if (mode == 29)
            format = CodeGenTarget::Metal;
        TargetRequest request(linkage, format);
        TargetProgram target(program, &request);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto three = b.getIntValue(3);
        auto sampler = b.getType(kIROp_SamplerStateType);
        auto record = [&](std::initializer_list<IRType*> fields) -> IRType*
        {
            auto s = b.createStructType();
            for (auto ty : fields)
                b.createStructField(s, b.createStructKey(), ty);
            return s;
        };
        IROp scalar[] = {
            kIROp_IntType,
            kIROp_UIntType,
            kIROp_FloatType,
            kIROp_BoolType,
            kIROp_UInt8Type,
            kIROp_Int8Type,
            kIROp_FloatE4M3Type,
            kIROp_FloatE5M2Type,
            kIROp_UInt16Type,
            kIROp_Int16Type,
            kIROp_HalfType,
            kIROp_BFloat16Type,
            kIROp_UInt64Type,
            kIROp_Int64Type,
            kIROp_DoubleType,
            kIROp_UIntPtrType,
            kIROp_IntPtrType};
        IRType* ty = i;
        if (mode < 17)
            ty = b.getType(scalar[mode]);
        else if (mode == 17)
            ty = b.getPtrType(i);
        else if (mode == 18)
            ty = b.getVectorType(b.getType(kIROp_Int8Type), IRIntegerValue(4));
        else if (mode == 19)
            ty = b.getArrayType(b.getType(kIROp_HalfType), three);
        else if (mode == 20 || mode == 21)
        {
            IRInst* args[] = {i, two, three, mode == 20 ? one : two};
            ty = b.getType(kIROp_MatrixType, 4, args);
        }
        else if (mode == 22)
        {
            auto byte = b.getType(kIROp_UInt8Type);
            auto half = b.getType(kIROp_HalfType);
            auto inner = record({half, byte});
            ty = record({byte, inner, byte, i});
        }
        else if (mode == 25)
            ty = record({i, b.getFloatType()});
        else if (mode == 26 || mode == 27)
            ty = b.getVectorType(i, IRIntegerValue(2));
        else if (mode == 29 || mode == 30 || mode == 32 || mode == 33)
            ty = b.getType(kIROp_DescriptorHandleType, sampler);
        else if (mode == 31)
        {
            auto buf = b.getType(kIROp_HLSLStructuredBufferType, i);
            ty = b.getType(kIROp_DescriptorHandleType, buf);
        }
        else if (mode == 34 || mode == 35)
            ty = sampler;
        else if (mode == 36)
            ty = b.getType(kIROp_DoubleType);
        else if (mode == 37 || mode == 38)
            ty = b.createEnumType(i);
        else if (mode == 39)
            ty = b.getAnyValueType(4);
        else if (mode == 42)
            ty = b.getType(kIROp_VoidType);
        auto size = getAnyValueSize(ty, &request);
        std::cout << "case " << mode << " " << size << "\n";
        if (size < 0)
            return 1;
        IRIntegerValue capacity = size;
        if (mode == 33 || mode == 35 || mode == 36)
            capacity = 4;
        if (mode == 39 || mode == 40)
            capacity = 7;
        if (mode == 42)
            capacity = 0;
        IRType* any = mode == 41 ? ty : static_cast<IRType*>(b.getAnyValueType(capacity));
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(1, &ty, ty));
        b.setInsertInto(f);
        b.emitBlock();
        auto p = b.emitParam(ty);
        auto val = b.emitUnpackAnyValue(ty, b.emitPackAnyValue(any, p));
        if (mode == 40)
        {
            val = b.emitUnpackAnyValue(ty, b.emitPackAnyValue(any, val));
            auto small = b.getAnyValueType(4);
            val = b.emitUnpackAnyValue(ty, b.emitPackAnyValue(small, val));
        }
        b.emitReturn(val);
        generateAnyValueMarshallingFunctions(m, &target);
        for (auto inst : m->getGlobalInsts())
            if (as<IRFunc>(inst) || as<IRStructType>(inst) || as<IRStructKey>(inst))
                showFunction(inst, sources);
    }
    {
        TargetRequest request(linkage, CodeGenTarget::SPIRV);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto a = b.createInterfaceType(0, nullptr);
        auto c = b.createInterfaceType(0, nullptr);
        b.addDecoration(a, kIROp_AnyValueSizeDecoration, b.getIntValue(17));
        b.addDecoration(c, kIROp_AnyValueSizeDecoration, b.getIntValue(6));
        IRInst* constraints[] = {a, c};
        auto assoc = b.getType(kIROp_AssociatedType, 2, constraints);
        auto key = b.createStructKey();
        auto wrong = b.createStructKey();
        IRInst* requirements[] = {
            b.createInterfaceRequirementEntry(wrong, b.getIntType()),
            b.createInterfaceRequirementEntry(key, b.getIntType()),
            b.createInterfaceRequirementEntry(key, assoc)};
        auto iface = b.createInterfaceType(3, requirements);
        auto w = b.createGlobalParam(b.getType(kIROp_WitnessTableType, iface));
        IRInst* good[] = {w, key};
        IRInst* bad[] = {w, wrong};
        IRInst* shape[] = {b.getIntType(), b.getIntValue(2)};
        IRType* types[] = {
            assoc,
            b.getType(kIROp_ThisType, a),
            b.getType(kIROp_ExtractExistentialType, b.createGlobalParam(c)),
            b.getType(kIROp_LookupWitnessMethod, 2, good),
            b.getType(kIROp_LookupWitnessMethod, 2, bad),
            b.getType(kIROp_CoopVectorType, 2, shape)};
        for (auto ty : types)
            std::cout << "size " << getAnyValueSize(ty, &request) << "\n";
    }
    return 0;
}

static int exercisePackedLowering()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("casts.slang"),
        String("reinterpret\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::SPIRV);
    TargetProgram target(program, &request);
    for (int mode = 0; mode < 24; ++mode)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        DiagnosticSink sink(&sources, nullptr);
        auto dump = [&]()
        {
            for (auto inst : m->getGlobalInsts())
                if (as<IRFunc>(inst) || as<IRStructType>(inst) || as<IRStructKey>(inst))
                    showFunction(inst, sources);
        };
        std::cout << "case " << mode << "\n";
        IRType* i = b.getIntType();
        IRType* fl = b.getFloatType();
        IRType* wide = b.getType(kIROp_DoubleType);
        if (mode < 10 || mode >= 22)
        {
            IRType* value = i;
            IRType* error = fl;
            if (mode == 2 || mode == 3 || mode == 8)
                value = b.getVoidType();
            if (mode == 4 || mode == 7)
                error = wide;
            if (mode == 5)
                value = wide;
            if (mode == 9)
                value = b.getVectorType(i, IRIntegerValue(3));
            IRInst* args[] = {value, error};
            auto result = b.getType(kIROp_ResultType, 2, args);
            auto f = b.createFunc();
            bool failure = mode == 1 || mode == 2 || mode == 4 || mode == 23;
            bool incoming = mode == 6 || mode == 7 || mode == 8;
            IRType* param = incoming ? result : (failure ? error : value);
            IRType* ret = mode == 3                           ? result
                          : mode == 6                         ? b.getBoolType()
                          : failure || mode == 7 || mode == 8 ? error
                                                              : value;
            f->setFullType(b.getFuncType(1, &param, ret));
            b.setInsertInto(f);
            b.emitBlock();
            IRInst* p = b.emitParam(param);
            auto r = incoming ? p
                     : failure
                         ? b.emitMakeResultError(result, mode == 23 ? nullptr : p)
                         : b.emitMakeResultValue(result, mode == 3 || mode == 22 ? nullptr : p);
            auto test = b.emitIsResultError(r);
            if (mode == 6)
                b.emitReturn(test);
            else if (mode == 3)
                b.emitReturn(r);
            else if (failure || mode == 7 || mode == 8)
                b.emitReturn(b.emitGetResultError(r));
            else
                b.emitReturn(b.emitGetResultValue(r));
            lowerResultType(m, &target, &sink);
        }
        else
        {
            IRType* from = i;
            IRType* to = fl;
            if (mode == 11)
                to = i;
            if (mode == 12)
                to = wide;
            if (mode == 13)
                from = wide;
            if (mode == 14 || mode == 16)
                from = b.getType(kIROp_OptionalType, i);
            if (mode == 15 || mode == 16)
                to = b.getType(kIROp_OptionalType, fl);
            if (mode == 17)
            {
                auto generic = b.emitGlobalGenericParam(b.getTypeKind());
                from = b.getArrayType(i, generic);
            }
            if (mode >= 18)
            {
                from = b.getType(kIROp_OptionalType, i);
                to = mode == 21 ? from : b.getType(kIROp_OptionalType, mode == 20 ? wide : fl);
            }
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(1, &from, to));
            b.setInsertInto(f);
            b.emitBlock();
            IRInst* p = b.emitParam(from);
            if (mode == 19)
                b.emitIntrinsicInst(to, kIROp_ReinterpretOptional, 1, &p);
            auto val = mode >= 18 ? b.emitIntrinsicInst(to, kIROp_ReinterpretOptional, 1, &p)
                                  : b.emitReinterpret(to, p);
            if (mode == 19)
                b.emitIntrinsicInst(from, kIROp_ReinterpretOptional, 1, &val);
            val->sourceLoc = loc;
            b.emitReturn(val);
            if (mode >= 18)
            {
                lowerReinterpretOptional(m, &target, &sink);
                dump();
            }
            lowerReinterpret(m, &target, &sink);
        }
        std::cout << "errors " << sink.getErrorCount() << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        dump();
        if (mode == 2 || mode == 9 || mode == 12 || mode == 20)
        {
            generateAnyValueMarshallingFunctions(m, &target);
            dump();
        }
    }
    return 0;
}

static int exerciseUnsupportedInst()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("unsupported.slang"),
        String("data\nload\ncall\nval\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int offset)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + offset); };
    auto linkage = session->getBuiltinLinkage();
    CodeGenTarget formats[] = {
        CodeGenTarget::DXIL,
        CodeGenTarget::DXBytecodeAssembly,
        CodeGenTarget::HLSL,
        CodeGenTarget::Metal,
        CodeGenTarget::MetalLibAssembly,
        CodeGenTarget::SPIRV,
        CodeGenTarget::WGSL,
        CodeGenTarget::GLSL,
        CodeGenTarget::CPPSource,
        CodeGenTarget::PTX,
        CodeGenTarget::ShaderLLVMIR,
        CodeGenTarget::PyTorchCppBinding};
    for (int mode = 0; mode < 28; mode++)
    {
        auto format = mode < 12    ? formats[mode]
                      : mode == 27 ? CodeGenTarget::SPIRV
                                   : CodeGenTarget::Metal;
        TargetRequest target(linkage, format);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        auto emit = [&](IROp op, IRType* type, std::initializer_list<IRInst*> args)
        { return b.emitIntrinsicInst(type, op, UInt(args.size()), args.begin()); };
        IRType* i = b.getIntType();
        IRType* fl = b.getFloatType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto texture = [&](IRType* element, bool array, bool ms)
        {
            IRInst* args[] = {
                element,
                b.getType(kIROp_TextureShape2DType),
                array ? one : zero,
                ms ? one : zero,
                zero,
                one,
                zero,
                b.getIntValue(b.getUIntType(), 0),
                zero};
            return b.getType(kIROp_TextureType, 9, args);
        };
        auto simple = b.getFuncType(0, nullptr, i);
        if (mode < 12)
        {
            auto sampler = b.getType(kIROp_SamplerStateType);
            auto tex = texture(fl, false, true);
            tex->sourceLoc = loc(0);
            auto array = b.getArrayType(sampler, two);
            auto nested = b.getArrayType(array, two);
            auto record = b.createStructType();
            auto key = b.createStructKey();
            key->sourceLoc = loc(5);
            b.createStructField(record, key, simple);
            b.createStructField(record, b.createStructKey(), nested);
            IRInst* fields[] = {i, record};
            auto tuple = b.getType(kIROp_TupleType, 2, fields);
            auto invalid = b.getVectorType(record, IRIntegerValue(2));
            invalid->sourceLoc = loc(10);
            b.createGlobalVar(simple)->sourceLoc = loc(15);
            IRType* str = b.getType(kIROp_StringType);
            auto callee = b.createFunc();
            callee->setFullType(b.getFuncType(1, &str, i));
            IRType* nativeString = b.getType(kIROp_NativeStringType);
            auto nativeCallee = b.createFunc();
            nativeCallee->setFullType(b.getFuncType(1, &nativeString, i));
            auto extra = b.createStructType();
            b.createStructField(extra, nullptr, i);
            if (mode == 0 || mode == 6)
            {
                auto generic = b.emitGeneric();
                b.setInsertInto(generic);
                b.emitBlock();
            }
            auto f = b.createFunc();
            IRType* fn = simple;
            f->setFullType(b.getFuncType(1, &fn, i));
            if (mode == 0 || mode == 6)
                b.emitReturn(f);
            b.setInsertInto(f);
            b.emitBlock();
            b.emitParam(simple)->sourceLoc = loc(0);
            b.emitVar(simple)->sourceLoc = loc(5);
            b.emitVar(sampler)->sourceLoc = loc(0);
            b.emitVar(tex)->sourceLoc = loc(0);
            b.emitVar(array)->sourceLoc = loc(5);
            b.emitVar(nested)->sourceLoc = loc(10);
            b.emitVar(tuple)->sourceLoc = loc(5);
            auto rate = b.getGroupSharedRate();
            b.emitVar(b.getRateQualifiedType(rate, array))->sourceLoc = loc(15);
            b.emitVar(b.getArrayType(b.getRateQualifiedType(rate, sampler), two));
            b.emitVar(b.getRateQualifiedType(rate, nested));
            auto local = b.emitVar(sampler);
            b.emitLoad(local)->sourceLoc = loc(15);
            b.emitVar(sampler);
            b.emitVar(sampler);
            emit(kIROp_DefaultConstruct, record, {})->sourceLoc = loc(15);
            emit(kIROp_GetArrayLength, i, {local})->sourceLoc = loc(10);
            IRInst* s = emit(kIROp_DefaultConstruct, str, {});
            s->sourceLoc = loc(5);
            b.emitCallInst(i, callee, 1, &s)->sourceLoc = loc(10);
            IRInst* literal = b.getStringValue(toSlice("literal"));
            b.emitCallInst(i, nativeCallee, 1, &literal)->sourceLoc = loc(15);
            b.emitReturn(one);
        }
        else if (mode < 23)
        {
            IRType* elem = mode == 16 ? b.getType(kIROp_HalfType) : fl;
            IRInst* image = nullptr;
            if (mode >= 19)
                image = b.createGlobalParam(texture(
                    mode == 20 ? b.getVectorType(fl, IRIntegerValue(2)) : fl,
                    mode >= 21,
                    false));
            auto f = b.createFunc();
            f->setFullType(simple);
            b.setInsertInto(f);
            b.emitBlock();
            IRInst* ptr;
            if (image)
            {
                IRInst* coord = zero;
                if (mode == 22)
                    coord = b.getPoison(b.getVectorType(i, IRIntegerValue(3)));
                ptr = emit(kIROp_ImageSubscript, b.getPtrType(elem), {image, coord, nullptr});
                ptr->sourceLoc = loc(5);
            }
            else
                ptr = b.emitVar(
                    elem,
                    mode == 12   ? AddressSpace::Global
                    : mode == 13 ? AddressSpace::UserPointer
                                 : AddressSpace::GroupShared);
            auto value = b.getPoison(elem);
            IRInst* op;
            if (mode == 15)
                op = emit(kIROp_AtomicMin, elem, {ptr, value});
            else if (mode == 17)
                op = emit(kIROp_AtomicCompareExchange, elem, {ptr, value, value});
            else if (mode == 18)
                op = emit(kIROp_AtomicAdd, elem, {ptr, value});
            else
                op = emit(kIROp_AtomicLoad, elem, {ptr});
            op->sourceLoc = loc(10);
            b.emitReturn(one);
        }
        else
        {
            auto eight = b.getIntValue(8);
            auto subgroup = b.getIntValue((IRIntegerValue)MemoryScope::Subgroup);
            IRInst* args[] = {
                mode == 25 ? i : fl,
                mode == 24 ? one : subgroup,
                mode == 23 || mode == 27 ? two : eight,
                eight,
                zero};
            auto ty = b.getType(kIROp_CoopMatrixType, 5, args);
            ty->sourceLoc = loc(5);
            auto f = b.createFunc();
            f->setFullType(simple);
            b.setInsertInto(f);
            b.emitBlock();
            auto p = b.getPoison(ty);
            emit(kIROp_CoopMatMulAdd, ty, {p, p, p, b.getBoolValue(mode == 26)})->sourceLoc =
                loc(10);
            b.emitReturn(one);
        }
        for (bool locals : {true, false})
        {
            DiagnosticSink sink(&sources, nullptr);
            bool aborted = false;
            try
            {
                if (locals)
                    checkUnsupportedResourceLocals(m, &target, &sink);
                else
                    checkUnsupportedInst(m, &target, &sink);
            }
            catch (const AbortCompilationException&)
            {
                aborted = true;
            }
            std::cout << "case " << mode << " " << locals << " " << aborted << " "
                      << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        }
    }
    return 0;
}

static int exerciseConstExpr()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("constexpr.slang"),
        String("add\ncall\nloop\n"));
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto loc = [&](int offset)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + offset); };
    for (int mode = 0; mode < 25; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        IRType* rated = b.getRateQualifiedType(b.getConstExprRate(), i);
        IRInst* genericHelper = nullptr;
        if (mode == 22)
        {
            genericHelper = b.emitGeneric();
            b.setInsertInto(genericHelper);
            b.emitBlock();
            b.emitParam(i);
        }
        auto helper = b.createFunc();
        IRType* types[] = {i, rated};
        helper->setFullType(b.getFuncType(2, types, i));
        b.addNameHintDecoration(helper, toSlice("constantSecond"));
        IRInst* callee = helper;
        if (genericHelper)
        {
            b.emitReturn(helper);
            b.setInsertInto(m->getModuleInst());
            IRType* ordinary[] = {i, i};
            auto ordinarySig = b.getFuncType(2, ordinary, i);
            IRInst* substitution = one;
            callee = b.emitSpecializeInst(ordinarySig, genericHelper, 1, &substitution);
        }
        auto pure = b.createFunc();
        pure->setFullType(b.getFuncType(0, nullptr, i));
        if (mode != 7)
            b.addDecoration(pure, kIROp_ReadNoneDecoration);
        if (mode == 9 || mode == 10)
        {
            auto generic = b.emitGeneric();
            b.setInsertInto(generic);
            b.emitBlock();
        }
        auto f = b.createFunc();
        IRType* param = mode == 8 ? rated : i;
        f->setFullType(b.getFuncType(1, &param, i));
        if (mode == 9 || mode == 10)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto input = b.emitParam(param);
        auto call = [&](IRInst* arg)
        {
            IRInst* args[] = {input, arg};
            auto result = b.emitCallInst(i, callee, 2, args);
            result->sourceLoc = loc(4);
            return result;
        };
        if (mode < 12 || mode == 22)
        {
            IRInst* arg = mode == 0 || mode == 9 ? static_cast<IRInst*>(one) : input;
            if (mode == 6 || mode == 7)
                arg = b.emitCallInst(i, pure, 0, nullptr);
            if (mode == 11)
                arg = b.emitLoad(i, b.emitVar(i));
            auto plus = b.emitAdd(mode == 2 || mode == 10 ? rated : i, arg, one);
            plus->sourceLoc = loc(0);
            auto product = b.emitMul(i, plus, two);
            IRInst* result = product;
            if (mode == 3 || mode == 22)
                result = call(input);
            if (mode == 4 || mode == 8 || mode == 11)
                result = call(product);
            if (mode == 5)
                result = call(one);
            if (mode == 6 || mode == 7)
                result = call(arg);
            b.emitReturn(result);
        }
        else
        {
            auto header = b.emitBlock();
            auto index = b.emitParam(mode == 20 ? rated : i);
            auto body = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(entry);
            IRInst* initial = zero;
            if (mode == 15 || mode == 16)
            {
                initial = b.emitAdd(i, input, one);
                initial->sourceLoc = loc(0);
                if (mode == 16)
                    b.emitMul(i, initial, two);
            }
            if (mode == 20 || mode == 21)
                b.emitBranch(header, 1, &initial);
            else
            {
                auto loop = b.emitLoop(header, end, body, 1, &initial);
                if (mode == 14)
                    b.addLoopForceUnrollDecoration(loop, 7);
            }
            b.setInsertInto(header);
            auto condition = b.emitLess(
                mode == 13   ? static_cast<IRInst*>(input)
                : mode == 17 ? static_cast<IRInst*>(zero)
                             : index,
                two);
            b.emitIfElse(condition, body, end, end);
            b.setInsertInto(body);
            if (mode == 18 || mode == 21)
                call(index);
            else
            {
                auto value = b.emitMul(mode == 19 ? i : rated, index, two);
                value->sourceLoc = loc(9);
            }
            if (mode >= 23)
            {
                auto test = b.emitLess(mode == 23 ? input : index, two);
                auto cont = b.emitBlock();
                b.setInsertInto(body);
                b.emitIfElse(test, cont, end, end);
                b.setInsertInto(cont);
            }
            IRInst* next = b.emitAdd(i, index, one);
            b.emitBranch(header, 1, &next);
            b.setInsertInto(end);
            b.emitReturn(zero);
        }
        DiagnosticSink sink(&sources, nullptr);
        propagateConstExpr(m, &sink);
        std::cout << "case " << mode << " " << sink.getErrorCount() << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseExplicitGlobalInit()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("init.slang"),
        String("static data\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (int mode = 0; mode < 41; mode++)
    {
        auto format = mode == 0 || mode == 10 ? CodeGenTarget::HostHostCallable
                      : mode == 1 || mode == 6 || mode == 7 || mode == 11 ? CodeGenTarget::HLSL
                      : mode == 2 || mode == 8                            ? CodeGenTarget::DXIL
                      : mode == 4                                         ? CodeGenTarget::CPPSource
                                                                          : CodeGenTarget::SPIRV;
        TargetRequest request(linkage, format);
        if (mode >= 35)
            request.setTargetCaps(CapabilitySet(Slang::CapabilityName::spirv));
        TargetProgram target(program, &request);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        auto root = m->getModuleInst();
        b.setInsertInto(root);
        IRType* i = b.getIntType();
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto sampler = b.getType(kIROp_SamplerStateType);
        auto handle = b.createGlobalParam(sampler);
        auto old = b.createGlobalVar(i);
        auto ordinary = b.createGlobalVar(i);
        b.setInsertInto(ordinary);
        b.emitBlock();
        b.emitReturn(one);
        b.setInsertInto(root);
        IRType* ty = i;
        if (mode >= 10)
            ty = sampler;
        if (mode == 6 || mode == 8)
            ty = b.getArrayType(i, two);
        if (mode == 7)
        {
            IRInst* shape[] = {i, two};
            ty = b.getType(kIROp_CoopVectorType, 2, shape);
        }
        IRFunc* helper = nullptr;
        if ((mode >= 17 && mode <= 21) || (mode >= 35 && mode <= 37))
        {
            helper = b.createFunc();
            helper->setFullType(b.getFuncType(0, nullptr, sampler));
            if (mode == 35 || mode == 36)
                b.addTargetIntrinsicDecoration(
                    helper,
                    CapabilitySet(
                        mode == 35 ? Slang::CapabilityName::spirv : Slang::CapabilityName::hlsl),
                    toSlice("testIntrinsic"));
            if (mode != 18)
            {
                b.setInsertInto(helper);
                b.emitBlock();
                if (mode == 19)
                    b.emitCallInst(sampler, helper, 0, nullptr);
                if (mode == 20)
                    b.emitStore(old, two);
                if (mode == 21)
                    b.emitUnreachable();
                else
                    b.emitReturn(handle);
                if (mode == 37)
                {
                    b.emitBlock();
                    b.emitGenericAsm(toSlice("target body"));
                }
                b.setInsertInto(root);
            }
        }
        IRInst* group = nullptr;
        if (mode == 27 || mode == 28 || mode == 29)
        {
            auto record = b.createStructType();
            if (mode == 28)
                b.addDecoration(record, kIROp_SynthesizedParameterGroupDecoration);
            group = b.createGlobalParam(b.getType(kIROp_ConstantBufferType, record));
        }
        IRInst* buffer = nullptr;
        if (mode >= 38)
            buffer = b.createGlobalParam(b.getType(kIROp_HLSLStructuredBufferType, i));
        auto global = b.createGlobalVar(ty);
        b.addNameHintDecoration(global, toSlice("data"));
        global->sourceLoc = loc;
        if (mode >= 10 && mode != 12)
            b.addDecoration(global, kIROp_FileOrNamespaceScopeMutableVarDecoration);
        if (mode == 5 || mode == 13)
            global->setFullType(
                b.getRateQualifiedType(b.getActualGlobalRate(), global->getFullType()));
        if (mode == 14)
            global->setFullType(
                b.getRateQualifiedType(b.getGroupSharedRate(), global->getFullType()));
        b.setInsertInto(global);
        auto start = b.emitBlock();
        IRInst* result = mode >= 10 ? static_cast<IRInst*>(handle) : one;
        if (mode == 3 || mode == 4 || mode == 9)
            result = b.emitAdd(i, one, two);
        if (mode == 6 || mode == 8)
            result = b.emitMakeArrayFromElement(ty, one);
        if (mode == 7)
            result = b.getPoison(ty);
        if (mode == 15)
            b.emitLoad(i, old);
        if (mode == 38)
        {
            IRInst* args[] = {buffer, one};
            b.emitIntrinsicInst(i, kIROp_StructuredBufferLoad, 2, args);
        }
        if (mode == 39)
        {
            auto ptr =
                b.emitIntrinsicInst(old->getDataType(), kIROp_GetStructuredBufferPtr, 1, &buffer);
            b.emitLoad(i, ptr);
        }
        if (mode == 40)
            b.emitLoad(i, buffer);
        if (mode == 16 || mode == 32)
            b.emitStore(old, two);
        if (helper)
        {
            result = b.emitCallInst(sampler, helper, 0, nullptr);
            if (mode == 17)
                b.emitCallInst(sampler, helper, 0, nullptr);
        }
        if (mode == 22 || mode == 23 || mode == 24 || mode == 25 || mode == 26)
        {
            auto local = b.emitVar(i);
            IRInst* addr = local;
            IRInst* alt = mode == 24 || mode == 26 ? static_cast<IRInst*>(old) : local;
            if (mode == 23 || mode == 24)
            {
                IRInst* args[] = {b.getBoolValue(true), local, alt};
                addr = b.emitIntrinsicInst(local->getDataType(), kIROp_Select, 3, args);
            }
            if (mode == 25 || mode == 26)
            {
                auto left = b.emitBlock();
                auto right = b.emitBlock();
                auto join = b.emitBlock();
                b.setInsertInto(start);
                b.emitIfElse(b.getBoolValue(true), left, right, join);
                IRInst* first = local;
                b.setInsertInto(left);
                b.emitBranch(join, 1, &first);
                b.setInsertInto(right);
                b.emitBranch(join, 1, &alt);
                b.setInsertInto(join);
                addr = b.emitParam(local->getDataType());
            }
            b.emitStore(addr, one);
            b.emitLoad(i, addr);
        }
        if (group)
            b.emitLoad(mode == 29 ? sampler : i, group);
        if (mode == 30)
            b.emitBranch(start);
        else if (mode == 31)
            b.emitUnreachable();
        else
            b.emitReturn(result);
        if (mode == 33)
        {
            b.emitBlock();
            b.emitStore(old, two);
            b.emitUnreachable();
        }
        b.setInsertInto(root);
        if (mode == 32)
        {
            auto extra = b.createGlobalVar(sampler);
            b.addDecoration(extra, kIROp_FileOrNamespaceScopeMutableVarDecoration);
            b.addNameHintDecoration(extra, toSlice("other"));
            extra->sourceLoc = loc;
            b.setInsertInto(extra);
            b.emitBlock();
            b.emitStore(old, one);
            b.emitReturn(handle);
            b.setInsertInto(root);
        }
        auto name = b.getStringValue(toSlice("main"));
        auto stage = b.getIntValue((IRIntegerValue)Stage::Compute);
        for (int n = 0; n < 4; ++n)
        {
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(1, &i, i));
            if (n == 0 || n == 3)
                b.addDecoration(f, kIROp_EntryPointDecoration, stage, name, name);
            if (n == 1)
                b.addDecoration(f, kIROp_CudaKernelDecoration);
            if (n == 3 || mode == 34)
                continue;
            b.setInsertInto(f);
            b.emitBlock();
            auto p = b.emitParam(i);
            b.emitReturn(b.emitAdd(i, p, one));
            b.setInsertInto(root);
        }
        DiagnosticSink sink(&sources, nullptr);
        moveGlobalVarInitializationToEntryPoints(m, &target, &sink);
        std::cout << "case " << mode << " " << sink.getErrorCount() << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        for (auto inst : m->getGlobalInsts())
            if (as<IRFunc>(inst) || as<IRGlobalVar>(inst))
                showFunction(inst, sources);
    }
    return 0;
}

static int exerciseLiveness()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 34; mode++)
    {
        std::cerr << "liveness " << mode << " build\n";
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        auto ptr = b.getPtrType(i);
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto flag = b.getBoolValue(true);
        auto record = b.createStructType();
        auto key = b.createStructKey();
        b.createStructField(record, key, b.getArrayType(i, b.getIntValue(2)));
        auto helper = b.createFunc();
        IRType* args[] = {ptr, ptr};
        helper->setFullType(b.getFuncType(2, args, i));
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, mode == 29 ? static_cast<IRType*>(ptr) : i));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        bool aggregate = mode == 10 || mode == 11 || mode == 13;
        IRInst* x = nullptr;
        if (mode != 30)
            x = b.emitVar(aggregate ? static_cast<IRType*>(record) : i);
        if ((mode >= 15 && mode <= 19) || mode == 30)
        {
            auto a = b.emitBlock();
            auto c = b.emitBlock();
            auto join = b.emitBlock();
            b.setInsertInto(entry);
            b.emitIfElse(flag, a, c, join);
            b.setInsertInto(a);
            if (mode == 30)
                x = b.emitVar(i);
            if (mode != 18)
                b.emitLoad(i, x);
            b.emitBranch(join);
            b.setInsertInto(c);
            if (mode == 16)
                b.emitLoad(i, x);
            if (mode == 17)
                b.emitStore(x, one);
            if (mode == 19)
                b.emitLiveRangeStart(x);
            b.emitBranch(join);
            b.setInsertInto(join);
            if (mode == 18)
                b.emitLoad(i, x);
            b.emitReturn(one);
        }
        else if ((mode >= 20 && mode <= 25) || mode == 28)
        {
            auto head = b.emitBlock();
            auto body = b.emitBlock();
            auto latch = b.emitBlock();
            auto exit = b.emitBlock();
            b.setInsertInto(entry);
            b.emitLoop(head, exit, latch);
            b.setInsertInto(head);
            b.emitIfElse(flag, body, exit, body);
            b.setInsertInto(body);
            if (mode == 20)
                b.emitLoad(i, x);
            if (mode == 21)
                b.emitStore(x, zero);
            if (mode == 22)
                b.emitLiveRangeStart(x);
            if (mode == 23)
            {
                auto y = b.emitVar(i);
                b.emitLoad(i, y);
            }
            if (mode == 28)
            {
                auto inner = b.emitBlock();
                auto cont = b.emitBlock();
                b.setInsertInto(body);
                b.emitLoop(inner, latch, cont);
                b.setInsertInto(inner);
                b.emitIfElse(flag, cont, latch, cont);
                b.setInsertInto(cont);
                b.emitLoad(i, x);
                b.emitBranch(inner);
            }
            else
                b.emitBranch(latch);
            b.setInsertInto(latch);
            b.emitBranch(head);
            b.setInsertInto(exit);
            if (mode == 24)
                b.emitLoad(i, x);
            if (mode == 25)
                b.emitReturn(b.emitLoad(i, x));
            else
                b.emitReturn(one);
        }
        else
        {
            IRInst* result = one;
            if (mode == 3)
                b.emitStore(x, one);
            if (mode >= 4 && mode <= 7)
            {
                auto val = b.emitLoad(i, x);
                if (mode == 5)
                    b.emitStore(x, zero);
                if (mode == 6)
                    result = val;
                if (mode == 7)
                {
                    IRInst* arg = val;
                    result = b.emitIntrinsicInst(i, kIROp_IntCast, 1, &arg);
                }
            }
            if (mode == 8)
            {
                IRInst* params[] = {x, x};
                b.emitCallInst(i, helper, 2, params);
            }
            if (mode == 9)
                b.emitLoad(i, b.emitGetAddress(ptr, x));
            if (aggregate)
            {
                auto address = b.emitElementAddress(b.emitFieldAddress(x, key), zero);
                auto val = b.emitLoad(i, address);
                if (mode == 11)
                    result = val;
                if (mode == 13)
                {
                    b.emitLiveRangeStart(x);
                    b.emitLoad(i, address);
                }
            }
            if (mode == 12 || mode == 26 || mode == 27)
            {
                IRInst* y = nullptr;
                if (mode == 27)
                    y = b.emitVar(i);
                b.emitLoad(i, x);
                b.emitStore(x, one);
                b.emitLiveRangeStart(x);
                b.emitLoad(i, x);
                if (y)
                {
                    b.emitLiveRangeStart(y);
                    b.emitLoad(i, y);
                }
            }
            if (mode == 14)
            {
                b.emitLoad(i, x);
                b.emitLiveRangeEnd(x);
            }
            if (mode == 29)
                result = x;
            if (mode == 33)
            {
                b.emitLoad(i, x);
                IRInst* empty = nullptr;
                b.emitIntrinsicInst(b.getVoidType(), kIROp_LiveRangeEnd, 1, &empty);
            }
            if (mode == 31 || mode == 32)
            {
                // Construct the cast with a real operand. The native builder inspects
                // its input before liveness can observe a cleared operand slot.
                IRInst* read = b.emitLoad(i, x);
                IRInst* arg = mode == 31 ? nullptr : read;
                result = b.emitIntrinsicInst(i, mode == 31 ? kIROp_Load : kIROp_IntCast, 1, &arg);
                if (mode == 32)
                    result->setOperand(0, nullptr);
            }
            b.emitReturn(result);
        }
        std::cerr << "liveness " << mode << " starts\n";
        LivenessUtil::addVariableRangeStarts(
            m,
            mode == 0 ? LivenessMode::Disabled : LivenessMode::Enabled);
        if (mode == 26)
            LivenessUtil::addVariableRangeStarts(m, LivenessMode::Enabled);
        std::cerr << "liveness " << mode << " ends\n";
        LivenessUtil::addRangeEnds(m, mode <= 1 ? LivenessMode::Disabled : LivenessMode::Enabled);
        std::cout << "case " << mode << "\n";
        std::cerr << "liveness " << mode << " dump\n";
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseNonUniformIndex()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int spirv = 0; spirv < 2; spirv++)
        for (int mode = 0; mode < 47; mode++)
        {
            auto stage = spirv ? NonUniformResourceIndexFloatMode::SPIRV
                               : NonUniformResourceIndexFloatMode::Textual;
            auto m = IRModule::create(session);
            IRBuilder b(m);
            b.setInsertInto(m->getModuleInst());
            IRType* i = b.getIntType();
            auto u = b.getUIntType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            auto shape = b.getType(kIROp_TextureShape2DType);
            IRInst* args[] = {i, shape, zero, zero, zero, one, zero, b.getIntValue(u, 1), zero};
            auto combined = b.getType(kIROp_TextureType, 9, args);
            args[7] = b.getIntValue(u, 0);
            auto tex = b.getType(kIROp_TextureType, 9, args);
            auto sampler = b.getType(kIROp_SamplerStateType);
            auto vec = b.getVectorType(u, 2);
            auto arr = b.getArrayType(sampler, two);
            auto ptr = b.getPtrType(sampler);
            auto resources = b.createGlobalParam(arr);
            auto other = b.createGlobalParam(arr);
            auto storage = b.createGlobalVar(arr);
            auto texture = b.createGlobalParam(tex);
            auto state = b.createGlobalParam(sampler);
            auto address = b.createGlobalVar(sampler);
            auto key = b.createStructKey();
            IRInst* images = nullptr;
            if (mode == 45)
                images = b.createGlobalParam(b.getArrayType(tex, two));
            if (mode == 46)
            {
                auto generic = b.emitGeneric();
                b.setInsertInto(generic);
                b.emitBlock();
            }
            auto f = b.createFunc();
            if (mode == 46)
                b.emitReturn(f);
            b.setInsertInto(f);
            b.emitBlock();
            auto index = b.emitParam(i);
            auto raw = [&](IRType* ty, IROp op, std::initializer_list<IRInst*> operands)
            { return b.emitIntrinsicInst(ty, op, operands.size(), operands.begin()); };
            auto mark = [&](IRInst* v) { return b.emitNonUniformResourceIndexInst(v); };
            auto get = [&](IRInst* v) { return raw(sampler, kIROp_GetElement, {resources, v}); };
            IRInst* result = one;
            IRInst* single = nullptr;
            IRInst* unaffected = nullptr;
            if (mode == 0 || mode == 46)
                result = get(mark(index));
            if (mode == 1)
                result = b.emitLoad(sampler, b.emitElementAddress(ptr, storage, mark(index)));
            if (mode == 2)
                result = mark(state);
            if (mode == 3)
            {
                single = mark(mark(index));
                result = get(single);
            }
            if (mode == 4)
                result = get(raw(u, kIROp_IntCast, {mark(index)}));
            if (mode == 5)
                result = raw(vec, kIROp_CastDescriptorHandleToUInt2, {mark(state)});
            if (mode == 6)
                result = raw(u, kIROp_Swizzle, {mark(b.getPoison(vec)), zero});
            if (mode == 7 || mode == 8)
                result = b.emitMakeCombinedTextureSampler(
                    combined,
                    mode == 7 ? mark(texture) : texture,
                    mode == 8 ? mark(state) : state);
            if (mode == 9 || mode == 10)
            {
                auto pair = b.emitMakeCombinedTextureSampler(combined, texture, state);
                result =
                    raw(mode == 9 ? tex : sampler,
                        mode == 9 ? kIROp_CombinedTextureSamplerGetTexture
                                  : kIROp_CombinedTextureSamplerGetSampler,
                        {mark(pair)});
            }
            if (mode == 11)
                result =
                    raw(b.getPtrType(i), kIROp_ImageTexelPointer, {mark(texture), index, zero});
            if (mode == 12)
                result = b.emitLoad(sampler, mark(address));
            if (mode == 13)
                result = raw(ptr, kIROp_GetLegalizedSPIRVGlobalParamAddr, {mark(state)});
            if (mode == 14)
                result = raw(sampler, kIROp_GetElement, {mark(resources), index});
            if (mode == 15)
                result = raw(ptr, kIROp_GetElementPtr, {mark(storage), index});
            if (mode == 16)
                result = raw(i, kIROp_Select, {b.getBoolValue(true), mark(index), one});
            if (mode == 17)
            {
                auto shared = mark(index);
                result = get(b.emitAdd(i, shared, shared));
            }
            if (mode == 18)
                mark(index);
            if (mode >= 19 && mode <= 30)
            {
                IROp ops[] = {
                    kIROp_Add,
                    kIROp_Sub,
                    kIROp_Mul,
                    kIROp_Div,
                    kIROp_IRem,
                    kIROp_Lsh,
                    kIROp_Rsh,
                    kIROp_BitAnd,
                    kIROp_BitOr,
                    kIROp_BitXor,
                    kIROp_BitNot,
                    kIROp_Neg};
                auto op = ops[mode - 19];
                auto v = mark(index);
                result = get(mode >= 29 ? raw(i, op, {v}) : raw(i, op, {v, one}));
            }
            if (mode == 31)
            {
                b.addSPIRVNonUniformResourceDecoration(resources);
                result = get(zero);
                unaffected = raw(sampler, kIROp_GetElement, {other, zero});
            }
            if (mode >= 32 && mode <= 34)
            {
                auto elem = b.emitElementAddress(ptr, storage, index);
                b.addSPIRVNonUniformResourceDecoration(
                    mode == 32   ? static_cast<IRInst*>(storage)
                    : mode == 33 ? static_cast<IRInst*>(index)
                                 : elem);
                result = b.emitLoad(sampler, elem);
            }
            if (mode == 35 || mode == 36)
            {
                b.addSPIRVNonUniformResourceDecoration(resources);
                result =
                    raw(mode == 35 ? static_cast<IRType*>(ptr) : sampler,
                        mode == 35 ? kIROp_FieldAddress : kIROp_FieldExtract,
                        {resources, key});
            }
            if (mode == 37)
            {
                b.addSPIRVNonUniformResourceDecoration(texture);
                result = raw(i, kIROp_ImageSubscript, {texture, index, zero});
            }
            if (mode == 38)
            {
                b.addSPIRVNonUniformResourceDecoration(index);
                result = raw(ptr, kIROp_RWStructuredBufferGetElementPtr, {storage, index});
            }
            if (mode == 39)
                result = mark(b.emitLoad(sampler, address));
            if (mode == 40)
            {
                auto shared = mark(index);
                get(shared);
                result = get(b.emitAdd(i, shared, one));
            }
            if (mode == 41)
                result = mark(b.emitLoad(sampler, b.emitElementAddress(ptr, storage, index)));
            if (mode == 42)
                result = b.emitMakeCombinedTextureSampler(combined, mark(texture), nullptr);
            if (mode == 43)
                result = b.emitMakeCombinedTextureSampler(combined, nullptr, mark(state));
            if (mode == 44)
                b.emitMakeCombinedTextureSampler(nullptr, mark(texture), state);
            if (mode == 45)
            {
                auto selected = raw(tex, kIROp_GetElement, {images, mark(index)});
                auto legalized =
                    raw(b.getPtrType(tex), kIROp_GetLegalizedSPIRVGlobalParamAddr, {selected});
                result = raw(b.getPtrType(i), kIROp_ImageTexelPointer, {legalized, index, zero});
            }
            f->setFullType(b.getFuncType(1, &i, result->getDataType()));
            b.emitReturn(result);
            if (single)
                processNonUniformResourceIndex(single, stage);
            else
                floatNonUniformResourceIndex(m, stage);
            auto dump = [&](int phase)
            {
                std::cout << "case " << spirv << " " << mode << " " << phase << " ";
                IRInst* observed[] =
                    {zero, index, resources, other, storage, texture, state, address, unaffected};
                for (auto id : observed)
                    std::cout
                        << (id && id->findDecoration<IRSPIRVNonUniformResourceDecoration>() ? 1
                                                                                            : 0);
                std::cout << "\n";
                showFunction(f, sources);
            };
            dump(0);
            if (spirv)
            {
                propagateNonUniformDecorations(m);
                dump(1);
            }
        }
    return 0;
}

static int exerciseSimplifyForEmit()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 53; mode++)
    {
        auto format = mode == 41 || mode == 42 ? CodeGenTarget::SPIRV
                      : mode % 2               ? CodeGenTarget::CUDASource
                                               : CodeGenTarget::CPPSource;
        TargetRequest req(session->getBuiltinLinkage(), format);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        auto u = b.getUIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto arr = b.getArrayType(i, two);
        auto vec = b.getVectorType(i, 2);
        auto small = b.getVectorType(i, 1);
        IRInst* dims[] = {i, two, two, zero};
        auto mat = b.getType(kIROp_MatrixType, 4, dims);
        auto record = b.createStructType();
        auto key = b.createStructKey();
        auto second = b.createStructKey();
        b.createStructField(record, mode == 46 ? nullptr : key, i);
        b.createStructField(record, second, mode == 4 ? static_cast<IRType*>(arr) : i);
        auto helper = b.createFunc();
        IRType* types[] = {small, vec};
        helper->setFullType(b.getFuncType(2, types, i));
        if (mode != 40)
            b.addTargetIntrinsicDecoration(helper, CapabilitySet(), toSlice("intrinsic"));
        IRFunc* observer = nullptr;
        IRInst* external = nullptr;
        if (mode >= 44 && mode <= 48 && mode != 46)
        {
            observer = b.createFunc();
            IRType* pointer = b.getPtrType(i);
            observer->setFullType(b.getFuncType(1, &pointer, i));
            if (mode == 45 || mode == 48)
                b.addDecoration(observer, kIROp_ReadNoneDecoration);
            if (mode >= 47)
                external = b.createGlobalVar(i);
        }
        IRInst* image = nullptr;
        IRType* texArray = nullptr;
        if (mode >= 50)
        {
            auto shape = b.getType(kIROp_TextureShape2DType);
            IRInst* args[] = {i, shape, zero, zero, zero, one, zero, b.getIntValue(u, 0), zero};
            auto tex = b.getType(kIROp_TextureType, 9, args);
            image = b.createGlobalParam(tex);
            texArray = b.getArrayType(tex, two);
        }
        IRInst* global = nullptr;
        if (mode == 43)
        {
            auto input = b.createGlobalParam(vec);
            global = b.emitAdd(vec, input, one);
        }
        if (mode == 17)
        {
            auto g = b.emitGeneric();
            b.setInsertInto(g);
            b.emitBlock();
        }
        auto f = b.createFunc();
        if (mode == 17)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        IRInst* p = b.emitParam(i);
        IRInst* value = one;
        if (mode <= 5 || mode == 17 || mode == 46)
        {
            IRInst* values[] = {p, one};
            bool structure = mode == 0 || mode == 4 || mode == 5 || mode == 46;
            auto ty = structure ? static_cast<IRType*>(record) : arr;
            auto local = b.emitVar(ty);
            b.emitAdd(i, p, one);
            if (mode == 4)
                values[1] = b.emitMakeArrayFromElement(arr, p);
            IRInst* init = structure   ? b.emitMakeStruct(ty, 2, values)
                           : mode == 2 ? b.emitMakeArrayFromElement(ty, p)
                                       : b.emitMakeArray(ty, 2, values);
            b.emitStore(local, init);
            if (mode == 3)
                b.emitStore(b.emitVar(arr), init);
            if (mode == 5)
                value = init;
        }
        else if (mode == 49)
        {
            value = b.emitLoad(i, nullptr);
        }
        else if (mode >= 50)
        {
            IRType* ty = mode == 52 ? i : texArray;
            auto local = b.emitVar(ty);
            value = b.emitLoad(ty, local);
            if (mode == 50)
            {
                IRInst* ops[] = {image, zero, one};
                b.emitIntrinsicInst(b.getVoidType(), kIROp_ImageStore, 3, ops);
            }
            else
                b.emitIntrinsicInst(b.getVoidType(), kIROp_MetalTextureFence, 1, &image);
        }
        else if (observer)
        {
            IRInst* arg = b.emitVar(i);
            auto read = b.emitLoad(i, external ? external : arg);
            b.emitCallInst(i, observer, 1, &arg);
            value = b.emitAdd(i, read, p);
        }
        else if (mode <= 12)
        {
            auto x = b.emitVar(i);
            auto y = b.emitVar(i);
            b.emitAdd(i, p, one);
            b.emitStore(x, p);
            auto read = b.emitLoad(i, x);
            if (mode == 7 || mode == 11)
                b.emitStore(x, one);
            if (mode == 8)
                b.emitStore(y, p);
            if (mode == 9)
            {
                auto end = b.emitBlock();
                b.setInsertInto(entry);
                b.emitBranch(end);
                b.setInsertInto(end);
            }
            if (mode == 11 || mode == 12)
                b.emitAdd(i, read, one);
            if (mode != 10)
                value = b.emitAdd(i, read, read);
        }
        else if (mode <= 16)
        {
            auto obj = b.getPoison(mode == 13 ? static_cast<IRType*>(arr) : record);
            auto v =
                mode == 13 ? b.emitElementExtract(i, obj, one) : b.emitFieldExtract(i, obj, key);
            if (mode == 15)
            {
                auto end = b.emitBlock();
                b.setInsertInto(entry);
                b.emitBranch(end);
                b.setInsertInto(end);
            }
            if (mode != 14)
                b.emitAdd(i, p, one);
            if (mode != 16)
                value = b.emitAdd(i, v, v);
        }
        else if (mode == 39 || mode == 40 || mode == 42)
        {
            IRInst* values[] = {b.getPoison(small), b.getPoison(vec)};
            value = b.emitCallInst(i, helper, 2, values);
        }
        else if (mode == 43)
            value = global;
        else
        {
            IROp ops[] = {
                kIROp_Add,
                kIROp_Sub,
                kIROp_Mul,
                kIROp_Div,
                kIROp_IRem,
                kIROp_FRem,
                kIROp_And,
                kIROp_Or,
                kIROp_BitAnd,
                kIROp_BitOr,
                kIROp_BitXor,
                kIROp_Leq,
                kIROp_Less,
                kIROp_Geq,
                kIROp_Greater,
                kIROp_Eql,
                kIROp_Neq,
                kIROp_Lsh,
                kIROp_Rsh};
            auto op = mode <= 36 ? ops[mode - 18] : kIROp_Add;
            IRType* ty = mode == 37 || mode == 38 ? mat : vec;
            auto left = b.getPoison(ty);
            IRInst* scalar =
                mode == 35 || mode == 36 ? static_cast<IRInst*>(b.getIntValue(u, 2)) : p;
            IRInst* operands[] = {mode % 2 ? left : scalar, mode % 2 ? scalar : left};
            value = b.emitIntrinsicInst(ty, op, 2, operands);
        }
        f->setFullType(b.getFuncType(1, &i, value->getDataType()));
        b.emitReturn(value);
        simplifyForEmit(m, &req);
        std::cout << "case " << mode << "\n";
        if (global)
            showFunction(global, sources);
        showFunction(f, sources);
    }
    return 0;
}

static int exerciseCudaLoads()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::CUDASource);
    TargetProgram target(program, &request);
    for (int mode = 0; mode < 56; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        auto two = b.getIntValue(2);
        auto three = b.getIntValue(3);
        auto four = b.getIntValue(4);
        auto sampler = b.getType(kIROp_SamplerStateType);
        IROp scalar[] = {
            kIROp_FloatType,
            kIROp_HalfType,
            kIROp_DoubleType,
            kIROp_Int8Type,
            kIROp_Int16Type,
            kIROp_IntType,
            kIROp_Int64Type,
            kIROp_IntPtrType,
            kIROp_UInt8Type,
            kIROp_UInt16Type,
            kIROp_UIntType,
            kIROp_UInt64Type,
            kIROp_UIntPtrType,
            kIROp_BoolType,
            kIROp_CharType};
        IRType* ty = mode < 15 ? b.getType(scalar[mode]) : i;
        if (mode == 15)
            ty = b.getVectorType(i, 1);
        if (mode == 16)
            ty = b.getVectorType(b.getType(kIROp_DoubleType), 2);
        if (mode == 17 || mode == 38 || mode == 41 || mode == 48)
            ty = b.getVectorType(i, 3);
        if (mode == 18)
            ty = b.getVectorType(i, 4);
        if (mode == 19)
            ty = b.getVectorType(b.getType(kIROp_HalfType), 4);
        if (mode == 20 || mode == 21)
        {
            IRInst* dims[] = {i, two, three, b.getIntValue(mode == 20 ? 1 : 2)};
            ty = b.getType(kIROp_MatrixType, 4, dims);
        }
        if (mode == 22)
            ty = b.getPtrType(i, AddressSpace::UserPointer);
        if (mode == 23)
            ty = b.getArrayType(i, two);
        if (mode == 24 || mode == 26 || mode == 43 || mode == 44)
        {
            auto record = b.createStructType();
            b.createStructField(record, b.createStructKey(), i);
            IRType* child = mode == 26 ? sampler : static_cast<IRType*>(b.getVectorType(i, 3));
            b.createStructField(record, b.createStructKey(), child);
            ty = record;
        }
        if (mode == 25 || mode == 39 || mode == 42)
            ty = sampler;
        if (mode == 27)
            ty = b.getArrayType(sampler, two);
        if (mode >= 28 && mode <= 36)
            ty = b.getArrayType(i, mode == 33 ? three : four);
        if (mode == 49 || mode == 50)
        {
            auto record = b.createStructType();
            b.createStructField(record, b.createStructKey(), b.getVectorType(i, 3));
            b.createStructField(
                record,
                mode == 49 ? nullptr : b.createStructKey(),
                mode == 50 ? nullptr : i);
            ty = record;
        }
        if (mode == 51)
        {
            IRInst* raw[] = {nullptr, two};
            ty = b.getType(kIROp_ArrayType, 2, raw);
        }
        bool aligned = mode >= 28 && mode <= 36;
        auto access =
            mode == 46 ? AccessQualifier::Read
            : mode == 45 || mode == 47 || mode == 55 || (aligned && mode != 29 && mode != 35)
                ? AccessQualifier::ReadWrite
                : AccessQualifier::Immutable;
        auto space = mode == 34   ? AddressSpace::Generic
                     : mode == 47 ? AddressSpace::Input
                                  : AddressSpace::UserPointer;
        auto ptr = b.getPtrType(ty, access, space, b.getDefaultBufferLayoutType());
        IRInst* source = b.createGlobalParam(ptr);
        if (mode >= 40 && mode <= 42)
            source = b.createGlobalParam(b.getType(kIROp_HLSLStructuredBufferType, ty));
        if (mode == 43 || mode == 44)
            source = b.createGlobalParam(
                b.getType(mode == 43 ? kIROp_ConstantBufferType : kIROp_ParameterBlockType, ty));
        IRStructKey* key = nullptr;
        if (mode == 52 || mode == 53)
        {
            auto record = b.createStructType();
            key = b.createStructKey();
            b.createStructField(record, key, mode == 52 ? i : static_cast<IRType*>(ptr));
            source = b.createGlobalParam(b.getType(kIROp_ConstantBufferType, record));
        }
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(0, nullptr, ty));
        b.setInsertInto(f);
        b.emitBlock();
        if (mode == 52 || mode == 53)
        {
            auto field = b.emitFieldAddress(
                b.getPtrType(mode == 52 ? i : static_cast<IRType*>(ptr)),
                source,
                key);
            source = mode == 52 ? b.emitBitCast(ptr, field) : b.emitLoad(ptr, field);
        }
        IRInst* value = nullptr;
        if (mode == 54)
            value = b.emitLoad(nullptr, source);
        else if (mode == 55)
        {
            b.emitStore(source, b.emitLoad(nullptr, source));
            value = b.emitLoad(ty, source);
        }
        else if (aligned)
        {
            auto align = b.getIntValue(mode == 31 ? 4 : mode == 32 ? 32 : 16);
            if (mode == 30 || mode == 36)
                b.emitStore(source, b.getPoison(ty), align);
            if (mode == 35 || mode == 36)
                b.emitLoad(ty, source, align);
            if (mode == 36)
                b.emitLoad(ty, source, b.getIntValue(8));
            value = b.emitLoad(ty, source, align);
        }
        else if (mode >= 37 && mode <= 39)
            value = b.emitIntrinsicInst(ty, kIROp_CUDALDG, 1, &source);
        else if (mode >= 40 && mode <= 42)
        {
            IRInst* args[] = {source, two};
            value = b.emitIntrinsicInst(ty, kIROp_StructuredBufferLoad, 2, args);
        }
        else
        {
            if (mode == 48)
                b.emitLoad(ty, source);
            value = b.emitLoad(ty, source);
        }
        b.emitReturn(value);
        lowerImmutableOrAlignedBufferLoadForCUDA(m, &target);
        std::cout << "case " << mode << "\n";
        for (auto inst : m->getGlobalInsts())
            if (as<IRFunc>(inst) || as<IRStructType>(inst))
                showFunction(inst, sources);
    }
    return 0;
}

static int exerciseRegionTree()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("region.slang"),
        String("switch\nbreak\n"));
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    for (int mode = 0; mode < 34; mode++)
        for (int preserve = 0; preserve < 2; preserve++)
        {
            auto m = IRModule::create(session);
            IRBuilder b(m);
            b.setInsertInto(m->getModuleInst());
            auto i = b.getIntType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            auto flag = b.getBoolValue(true);
            auto f = b.createFunc();
            f->setFullType(b.getFuncType(0, nullptr, i));
            b.setInsertInto(f);
            std::vector<IRBlock*> blocks;
            if (mode != 0)
            {
                for (int n = 0; n < 8; n++)
                    blocks.push_back(b.emitBlock());
                auto entry = blocks[0];
                auto a = blocks[1];
                auto c = blocks[2];
                auto d = blocks[3];
                auto inner = blocks[4];
                auto tail = blocks[5];
                auto merge = blocks[6];
                auto end = blocks[7];
                end->sourceLoc = loc + 7;
                b.setInsertInto(entry);
                if (mode == 32 || mode == 33)
                {
                    IRInst* args[] = {one, end, end, mode == 32 ? zero : nullptr, a, two};
                    b.emitIntrinsicInst(nullptr, kIROp_Switch, mode == 32 ? 6 : 5, args);
                }
                else if (mode == 27)
                {
                    IRInst* arg = nullptr;
                    b.emitIntrinsicInst(nullptr, kIROp_UnconditionalBranch, 1, &arg);
                }
                else if (mode == 28 || mode == 29)
                {
                    IRInst* args[] = {flag, a, mode == 28 ? c : nullptr, nullptr};
                    b.emitIntrinsicInst(nullptr, kIROp_IfElse, 4, args);
                }
                else if (mode == 30)
                {
                    IRInst* args[] = {a, nullptr, a};
                    b.emitIntrinsicInst(nullptr, kIROp_Loop, 3, args);
                }
                else if (mode == 31)
                {
                    IRInst* args[] = {one, nullptr, nullptr};
                    b.emitIntrinsicInst(nullptr, kIROp_Switch, 3, args);
                }
                else if (mode == 1)
                    b.emitReturn(one);
                else if (mode == 2)
                    b.emitUnreachable();
                else if (mode == 3)
                    b.emitMissingReturn();
                else if (mode == 4)
                    b.emitGenericAsm(toSlice("asm"));
                else if (mode == 5)
                    b.emitBranch(end);
                else if (mode == 6 || mode == 7)
                {
                    b.emitIfElse(flag, a, mode == 6 ? c : end, end);
                    b.setInsertInto(a);
                    b.emitBranch(end);
                    b.setInsertInto(c);
                    b.emitReturn(zero);
                }
                else if (mode == 8)
                    b.emitBranch(entry);
                else if (mode <= 13)
                {
                    b.emitLoop(a, end, tail);
                    b.setInsertInto(a);
                    if (mode == 9)
                        b.emitBranch(a);
                    else if (mode == 10)
                        b.emitIfElse(flag, c, end, c);
                    else
                        b.emitLoop(c, merge, c);
                    b.setInsertInto(c);
                    if (mode == 10)
                        b.emitBranch(tail);
                    else
                        b.emitIfElse(flag, d, merge, d);
                    b.setInsertInto(d);
                    b.emitBranch(mode == 11 ? c : mode == 12 ? end : a);
                    b.setInsertInto(merge);
                    b.emitBranch(tail);
                    b.setInsertInto(tail);
                    b.emitBranch(a);
                }
                else
                {
                    IRInst* cases[] = {two, d, zero, a, one, a};
                    auto defaultBlock = mode == 14 ? end : mode == 15 ? a : c;
                    b.emitSwitch(one, end, defaultBlock, mode == 16 ? 0 : 6, cases)->sourceLoc =
                        loc;
                    b.setInsertInto(a);
                    if (mode == 20 || mode == 25)
                        b.emitIfElse(flag, inner, end, inner);
                    else if (mode == 21)
                        b.emitLoop(inner, c, inner);
                    else if (mode == 22 || mode == 26)
                    {
                        IRInst* nested[] = {zero, inner};
                        b.emitSwitch(one, c, c, 2, nested)->sourceLoc = loc;
                    }
                    else if (mode == 23)
                        b.emitReturn(one);
                    else
                        b.emitBranch(mode == 17 ? end : mode == 18 ? d : c);
                    b.setInsertInto(inner);
                    b.emitBranch(mode == 25 ? tail : c);
                    b.setInsertInto(tail);
                    b.emitBranch(c);
                    b.setInsertInto(c);
                    b.emitBranch(mode == 19 || mode == 24 || mode == 26 ? d : end);
                    b.setInsertInto(d);
                    b.emitBranch(end);
                }
                for (auto block : blocks)
                    if (!block->getTerminator())
                    {
                        b.setInsertInto(block);
                        b.emitReturn(one);
                    }
            }
            DiagnosticSink sink(&sources, nullptr);
            auto tree = generateRegionTreeForFunc(f, mode == 24 ? nullptr : &sink, preserve != 0);
            std::cout << "case " << mode << " " << preserve << " " << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            std::vector<Region*> seen;
            auto number = [&](Region* r) -> int
            {
                if (!r)
                    return -1;
                for (size_t n = 0; n < seen.size(); ++n)
                    if (seen[n] == r)
                        return int(n);
                return -2;
            };
            std::function<void(Region*)> visit = [&](Region* r)
            {
                if (!r)
                {
                    std::cout << "-\n";
                    return;
                }
                seen.push_back(r);
                std::cout << int(r->getFlavor()) << " " << number(r->getParent()) << " ";
                for (auto other : seen)
                    std::cout << int(r->isDescendentOf(other));
                std::cout << " ";
                for (auto block : blocks)
                    std::cout << int(r->isDescendentOf(block));
                std::cout << " ";
                switch (r->getFlavor())
                {
                case Region::Flavor::Simple:
                    {
                        auto s = static_cast<SimpleRegion*>(r);
                        size_t n = 0;
                        while (blocks[n] != s->block)
                            n++;
                        std::cout << n << " " << number(s->nextSimpleRegionForSameBlock) << "\n";
                        break;
                    }
                case Region::Flavor::If:
                    {
                        auto cond = static_cast<IfRegion*>(r);
                        std::cout << int(cond->getCondition() == flag) << "\n";
                        visit(cond->thenRegion);
                        visit(cond->elseRegion);
                        break;
                    }
                case Region::Flavor::Loop:
                    std::cout << "loop\n";
                    visit(static_cast<LoopRegion*>(r)->body);
                    break;
                case Region::Flavor::Continue:
                    std::cout << number(static_cast<ContinueRegion*>(r)->outerRegion) << "\n";
                    return;
                case Region::Flavor::Break:
                    std::cout << number(static_cast<BreakRegion*>(r)->outerRegion) << "\n";
                    return;
                case Region::Flavor::Switch:
                    {
                        auto sw = static_cast<SwitchRegion*>(r);
                        std::cout << int(sw->getCondition() == one) << " " << sw->cases.getCount()
                                  << "\n";
                        for (auto& arm : sw->cases)
                        {
                            std::cout << int(arm.Ptr() == sw->defaultCase);
                            for (auto v : arm->values)
                                std::cout << " " << (v ? getIntVal(v) : -1);
                            std::cout << "\n";
                            visit(arm->body);
                        }
                        break;
                    }
                }
                visit(static_cast<SeqRegion*>(r)->nextRegion);
            };
            visit(tree->rootRegion);
            for (auto block : blocks)
            {
                SimpleRegion* r = nullptr;
                tree->mapBlockToRegion.tryGetValue(block, r);
                std::cout << number(r) << " ";
            }
            std::cout << "\n";
        }
    return 0;
}

static int exerciseRegionScoping()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 26; mode++)
    {
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        IRType* i = b.getIntType();
        auto one = b.getIntValue(1);
        auto two = b.getIntValue(2);
        auto flag = b.getBoolValue(true);
        auto ptr = b.getPtrType(i);
        auto array = b.getArrayType(i, two);
        auto global = b.createGlobalVar(array);
        IROp types[] = {
            kIROp_BoolType,
            kIROp_IntType,
            kIROp_UIntType,
            kIROp_UInt64Type,
            kIROp_HalfType,
            kIROp_FloatType,
            kIROp_DoubleType,
            kIROp_Int64Type};
        IRType* ty = mode < 8    ? b.getType(types[mode])
                     : mode == 8 ? static_cast<IRType*>(array)
                                 : i;
        if (mode == 23)
            ty = b.getAttributedType(i, 0, nullptr);
        if (mode == 24)
            ty = b.getRateQualifiedType(b.getConstExprRate(), i);
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(1, &i, ty));
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        auto p = b.emitParam(i);
        auto a = b.emitBlock();
        auto c = b.emitBlock();
        auto inner = b.emitBlock();
        auto bail = b.emitBlock();
        auto middle = b.emitBlock();
        auto end = b.emitBlock();
        auto dead = b.emitBlock();
        b.setInsertInto(entry);
        if (mode == 18 || mode == 19)
        {
            IRInst* cases[] = {one, a, two, c};
            b.emitSwitch(p, end, c, 4, cases);
        }
        else
            b.emitIfElse(flag, a, c, end);
        b.setInsertInto(c);
        b.emitUnreachable();
        b.setInsertInto(a);
        if (mode == 11)
        {
            b.emitIfElse(flag, inner, bail, middle);
            b.setInsertInto(inner);
        }
        IRInst* value = nullptr;
        if (mode == 9)
        {
            value = b.emitVar(i);
            b.emitStore(value, p);
        }
        else if (mode >= 12 && mode <= 16)
        {
            IRInst* index = mode == 12 ? static_cast<IRInst*>(p) : b.emitAdd(i, p, one);
            value = b.emitElementAddress(ptr, global, index);
            if (mode == 14)
                value = b.emitGetOffsetPtr(value, one);
        }
        else if (mode == 20)
            value = p;
        else if (mode == 21)
            value = b.emitAdd(i, one, two);
        else if (mode == 22)
            value = b.emitAdd(i, p, one);
        else if (mode == 25)
        {
            value = b.emitElementAddress(ptr, global, b.emitAdd(i, p, one));
            value->setOperand(0, nullptr);
        }
        else
            value = b.emitLoadFromUninitializedMemory(ty);
        if (mode == 11)
        {
            b.emitBranch(middle);
            b.setInsertInto(middle);
            b.emitAdd(i, value, p);
            b.emitBranch(end);
        }
        else if (mode == 17)
            b.emitReturn(value);
        else
            b.emitBranch(end);
        b.setInsertInto(end);
        if (mode == 9 || mode == 25 || (mode >= 12 && mode <= 16))
        {
            if (mode == 16)
                b.emitStore(value, p);
            b.emitReturn(b.emitLoad(i, value));
        }
        else if (mode == 10)
            b.emitReturn(b.emitAdd(i, value, value));
        else if (mode == 17)
            b.emitUnreachable();
        else
            b.emitReturn(value);
        b.setInsertInto(dead);
        b.emitReturn(mode == 17 ? value : b.getPoison(ty));
        for (auto block : {inner, bail, middle})
            if (!block->getTerminator())
            {
                b.setInsertInto(block);
                b.emitUnreachable();
            }
        auto tree = generateRegionTreeForFunc(f, nullptr, mode != 19);
        std::cout << "case " << mode << "\n";
        fixValueScoping(
            tree,
            [&](IRInst* inst)
            {
                auto op = inst->getOp();
                bool folded = op == kIROp_GetElementPtr || op == kIROp_GetOffsetPtr ||
                              (op == kIROp_Add && (mode == 21 || mode == 22 ||
                                                   (mode == 15 && !inst->hasMoreThanOneUse())));
                if (op == kIROp_Add || op == kIROp_GetElementPtr || op == kIROp_GetOffsetPtr)
                    std::cout << "fold " << int(op) << " " << int(folded) << "\n";
                return folded;
            });
        for (auto inst : m->getGlobalInsts())
            if (inst == f || inst->getOp() == kIROp_Add)
                showFunction(inst, sources);
    }
    return 0;
}

static int exerciseSourceWriter()
{
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("dir\\a.slang"),
        "0123456789\n1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    auto view = sources.createSourceView(file, nullptr, SourceLoc());
    auto at = [&](int offset)
    { return SourceLoc::fromRaw(view->getRange().begin.getRaw() + offset); };
    view->addLineDirective(at(27), String("remap.slang"), 47);
    auto second =
        sources.createSourceFileWithString(PathInfo::makeFromString("inc.slang"), "012345\n");
    auto other = sources.createSourceView(second, nullptr, SourceLoc())->getRange().begin;
    auto counted = [&](const char* path)
    {
        auto f = sources.createSourceFileWithString(
            PathInfo::makeFromString(String(path, path + 6)),
            "test");
        return sources.createSourceView(f, nullptr, SourceLoc())->getRange().begin;
    };
    auto left = counted("same\0A");
    auto right = counted("same\0B");
    auto imported = sources.createSourceFileWithString(PathInfo::makeFromString("imported"), "x");
    ComPtr<IBoxValue<SourceMap>> origin(new BoxValue<SourceMap>);
    SourceMap::Entry row;
    row.init();
    row.sourceFileIndex = origin->getPtr()->getSourceFileIndex(toSlice("mapped.slang"));
    row.sourceLine = 1234567890123455ll;
    origin->getPtr()->addEntry(row);
    imported->setSourceMap(origin.get(), SourceMapKind::Normal);
    auto mappedLoc = sources.createSourceView(imported, nullptr, SourceLoc())->getRange().begin;
    NamePool pool;
    auto name = pool.getName(toSlice("name"));
    auto print = [](String s)
    {
        std::cout << s.getLength() << " ";
        std::cout.write(s.begin(), s.getLength());
        std::cout << "\n";
    };
    for (int mode = 0; mode < 5; ++mode)
        for (int mapped = 0; mapped <= 1; ++mapped)
        {
            ComPtr<IBoxValue<SourceMap>> boxed;
            if (mapped)
                boxed = new BoxValue<SourceMap>;
            SourceWriter w(&sources, LineDirectiveMode(mode), boxed);
            std::cout << "case " << int(w.getLineDirectiveMode()) << " " << mapped << "\n";
            w.indent();
            w.emit("\n\n");
            w.emitRawText("raw\r\n");
            w.advanceToSourceLocation(at(0));
            w.emit("");
            w.emitName(NameLoc(name, at(1)));
            w.emitChar('\n');
            w.indent();
            w.emitName(StringSliceLoc(toSlice("word"), at(11)));
            w.emit("\n\nx\n");
            w.dedent();
            w.advanceToSourceLocation(at(23));
            w.emit("a");
            w.advanceToSourceLocation(at(23));
            w.emit("b\n");
            w.advanceToSourceLocation(SourceLoc());
            w.emit("c");
            w.advanceToSourceLocation(at(0));
            w.emit("\xc3\xa9");
            w.advanceToSourceLocation(at(2));
            w.emit("d");
            w.advanceToSourceLocation(at(8));
            w.emit("e");
            w.advanceToSourceLocation(at(15));
            w.emit("f");
            w.advanceToSourceLocation(at(25));
            w.emit("g");
            w.advanceToSourceLocation(at(27));
            w.emit("h");
            w.emitName(name, other);
            w.emitName(name);
            w.emit((Name*)nullptr);
            w.supressLineDirective();
            w.advanceToSourceLocation(at(0));
            w.emit("a\xf0\x9f\x98\x80");
            w.advanceToSourceLocation(at(1));
            w.emit("\r\n\n\r\n\x0e");
            w.advanceToSourceLocation(at(2));
            w.emitChar('r');
            w.resumeLineDirective();
            w.advanceToSourceLocation(at(0));
            w.emit("z\n");
            w.emitName(name, left);
            w.emitName(name, right);
            w.emitName(name, mappedLoc);
            w.emitChar('\n');
            w.dedent();
            w.dedent();
            const char raw[] = {'a', 0, 'b', '\n', 'c'};
            w.emit(raw, raw + 5);
            w.emitRawTextSpan(raw, raw + 5);
            w.advanceToSourceLocation(other);
            w.emit("end\n");
            print(w.getContentAndClear());
            w.advanceToSourceLocation(at(0));
            w.emit("resume");
            print(w.getContent());
            w.clearContent();
            print(w.getContent());
            if (auto box = w.getSourceMap())
            {
                auto m = box->getPtr();
                std::cout << "lines " << m->getGeneratedLineCount() << "\n";
                for (Index i = 0; i < m->getGeneratedLineCount(); ++i)
                    for (auto e : m->getEntriesForLine(i))
                    {
                        std::cout << i << " " << e.generatedColumn << " " << e.sourceFileIndex
                                  << " " << e.sourceLine << " " << e.sourceColumn << " "
                                  << e.nameIndex << " ";
                        print(String(m->getSourceFileName(e.sourceFileIndex)));
                    }
            }
        }
    SourceWriter n(nullptr, LineDirectiveMode::None, nullptr);
    n.emit(Int32(INT32_MIN));
    n.emit(",");
    n.emit(UInt32(UINT32_MAX));
    n.emit(",");
    n.emitInt64(INT64_MIN);
    n.emit(",");
    n.emitUInt64(UINT64_MAX);
    n.emit("\n");
    print(n.getContentAndClear());
    uint64_t bits = 0x12349876ull;
    auto number = [&](double v)
    {
        n.emit(v);
        n.emitChar('\n');
    };
    for (double v :
         {0.,
          -0.,
          1.,
          -0.25,
          0.1,
          1.0e-4,
          1.0e-5,
          10000.,
          65535.,
          65536.,
          1. / 65536,
          1. / 131072,
          1. / 262144})
        for (uint64_t delta : {UINT64_MAX, uint64_t(0), uint64_t(1)})
            number(std::bit_cast<double>(std::bit_cast<uint64_t>(v) + delta));
    for (uint64_t v :
         {0x7ff0000000000000ull,
          0xfff0000000000000ull,
          0x7ff8000000000001ull,
          0xfff8000000000001ull,
          0x0010000000000000ull,
          0x7fefffffffffffffull,
          0xffefffffffffffffull})
        number(std::bit_cast<double>(v));
    for (int j = 0; j < 4096; ++j)
    {
        bits = bits * 6364136223846793005ull + 1;
        number(std::bit_cast<double>(bits));
    }
    auto values = n.getContent();
    std::cout.write(values.begin(), values.getLength());
    return 0;
}

static int exerciseObfuscatedLocs()
{
    RefPtr<Session> session = new Session();
    session->init();
    for (int mode = 0; mode < 12; mode++)
    {
        SourceManager core;
        core.initialize(nullptr, nullptr);
        auto make = [](SourceManager& sm, const char* path, const char* data)
        {
            auto file = sm.createSourceFileWithString(PathInfo::makeFromString(path), String(data));
            return sm.createSourceView(file, nullptr, SourceLoc());
        };
        auto stdlib = make(core, "core", "abc\n");
        SourceManager user;
        user.initialize(&core, nullptr);
        auto& sm = mode == 10 ? core : user;
        auto a =
            make(sm, mode == 6 ? "dir/\xc3\xa9.slang" : "a.slang", "\t\xc3\xa9xyz\n1\n2\n3\n4\n");
        auto second = make(sm, "inc.slang", "foo\nbar\n");
        if (mode == 11)
        {
            auto file = a->getSourceFile();
            auto alias = PathInfo::makePath("alias.slang");
            a = sm.createSourceView(file, &alias, SourceLoc());
            ComPtr<IBoxValue<SourceMap>> upstream(new BoxValue<SourceMap>);
            auto index = upstream->getPtr()->getSourceFileIndex(toSlice("original.slang"));
            upstream->getPtr()->addEntry({0, index, 65, 9, 0});
            upstream->getPtr()->advanceToLine(5);
            file->setSourceMap(upstream.get(), SourceMapKind::Normal);
        }
        auto loc = [](SourceView* v, int n)
        { return SourceLoc::fromRaw(v->getRange().begin.getRaw() + n); };
        if (mode == 7 || mode == 8)
        {
            a->addLineDirective(loc(a, 7), String("one.slang"), 12);
            a->addLineDirective(loc(a, 11), String("two.slang"), 101);
            if (mode == 8)
                second->addLineDirective(loc(second, 4), String("three.slang"), 41);
        }
        auto m = IRModule::create(session);
        IRBuilder b(m);
        auto root = m->getModuleInst();
        b.setInsertInto(root);
        auto f = b.createFunc();
        auto marker = b.addDecoration(f, kIROp_KeepAliveDecoration);
        b.setInsertInto(f);
        auto block = b.emitBlock();
        b.setInsertInto(block);
        std::vector<IRInst*> nodes = {root, f, block};
        for (int i = 0; i < (mode == 9 ? 720 : 8); i++)
            nodes.push_back(b.emitVar(b.getIntType()));
        nodes.push_back(b.emitReturn());
        marker->sourceLoc = loc(a, 4);
        if (mode == 1)
            root->sourceLoc = loc(a, 1);
        else if (mode == 2)
            for (auto inst : nodes)
                inst->sourceLoc = loc(a, 3);
        else if (mode >= 3)
        {
            SourceLoc positions[] = {
                loc(a, 15),
                loc(a, 0),
                loc(a, 3),
                loc(a, 7),
                loc(a, 9),
                loc(a, 11),
                loc(a, 13),
                loc(a, 7),
                SourceLoc(),
                loc(second, 4),
                loc(second, 1),
                loc(stdlib, 2)};
            if (mode == 9)
            {
                std::string data(800, 'x');
                auto many = make(sm, "large", data.c_str());
                for (size_t i = 0; i < nodes.size(); i++)
                    nodes[i]->sourceLoc = loc(many, int(i));
            }
            else
                for (size_t i = 0; i < nodes.size(); i++)
                    nodes[i]->sourceLoc =
                        mode == 3 ? loc(stdlib, int(i % 4)) : positions[mode == 4 ? i % 9 : i];
        }
        if (SLANG_FAILED(obfuscateModuleLocs(m, &sm)))
            return 1;
        std::cout << "case " << mode << " " << sm.getNextRangeStart().getRaw() << " "
                  << marker->sourceLoc.getRaw() << "\n";
        for (auto inst : nodes)
            std::cout << inst->sourceLoc.getRaw() << " ";
        std::cout << "\n";
        if (auto box = m->getObfuscatedSourceMap())
        {
            auto map = box->getPtr();
            auto file = sm.findSourceViewRecursively(root->sourceLoc)->getSourceFile();
            std::cout << map->m_file.getBuffer() << " " << map->getGeneratedLineCount() << " "
                      << int(file->getSourceMap() == box) << " "
                      << int(file->getSourceMapKind() == SourceMapKind::Obfuscated) << "\n";
            for (Index i = 0; i < map->getGeneratedLineCount(); i++)
            {
                auto entries = map->getEntriesForLine(i);
                if (entries.getCount() != 1)
                    return 2;
                auto e = entries[0];
                std::cout << e.generatedColumn << " " << e.sourceFileIndex << " " << e.sourceLine
                          << " " << e.sourceColumn << " " << e.nameIndex << " "
                          << String(map->getSourceFileName(e.sourceFileIndex)).getBuffer() << "\n";
            }
        }
    }
    return 0;
}

static int exerciseHlslPrelude()
{
    struct Probe : HLSLSourceEmitter
    {
        using HLSLSourceEmitter::HLSLSourceEmitter;
        using HLSLSourceEmitter::emitNamedMemoryTypeFlagSet;
        using HLSLSourceEmitter::emitNamedSemanticFlagSet;
        using HLSLSourceEmitter::emitWorkGraphRecordType;
        using HLSLSourceEmitter::getCoopMatComponentTypeName;
        using HLSLSourceEmitter::getCoopMatMatrixUseName;
        using HLSLSourceEmitter::getCoopMatMatrixScopeName;
        using HLSLSourceEmitter::getCoopVecComponentType_enum;
        using HLSLSourceEmitter::getInterpolationModifier_keyword;
        using HLSLSourceEmitter::m_BuiltinPrelude64BitCast;
        using HLSLSourceEmitter::m_CoopVecPrelude_sm610;
        using HLSLSourceEmitter::m_CoopVecPrelude_sm609;
        using HLSLSourceEmitter::m_CoopMatPrelude;
    };
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("prelude.slang"),
        "mat\nscope\n");
    auto start = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    DiagnosticSink sink(&sources, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    TargetRequest request(linkage, CodeGenTarget::HLSL);
    TargetProgram target(program, &request);
    CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
    CodeGenContext context(&shared);
    SourceWriter w(&sources, LineDirectiveMode::None, nullptr);
    Probe::Desc desc;
    desc.codeGenContext = &context;
    desc.sourceWriter = &w;
    Probe emitter(desc);
    for (auto text :
         {Probe::m_BuiltinPrelude64BitCast,
          Probe::m_CoopVecPrelude_sm610,
          Probe::m_CoopVecPrelude_sm609,
          Probe::m_CoopMatPrelude})
        std::cout << text << "\n";
    for (auto op :
         {kIROp_Int8Type,
          kIROp_UInt8Type,
          kIROp_Int16Type,
          kIROp_UInt16Type,
          kIROp_IntType,
          kIROp_UIntType,
          kIROp_Int64Type,
          kIROp_UInt64Type,
          kIROp_HalfType,
          kIROp_FloatType,
          kIROp_DoubleType,
          kIROp_FloatE4M3Type,
          kIROp_FloatE5M2Type,
          kIROp_BFloat16Type})
    {
        auto text = Probe::getCoopMatComponentTypeName(op, &sink, start);
        std::cout << (text ? text : "-") << "\n";
    }
    for (int i = 0; i < 3; i++)
        std::cout << Probe::getCoopMatMatrixUseName(i) << "\n";
    for (auto scope : {-1ll, 0ll, 1ll, 2ll, 3ll, 4ll, 5ll, 6ll, 0x100000003ll, 0x100000009ll})
    {
        auto text = Probe::getCoopMatMatrixScopeName(scope, &sink, start + 4);
        std::cout << (text ? text : "-") << "\n";
    }
    for (bool modern : {false, true})
        for (auto scalar :
             {SLANG_SCALAR_TYPE_FLOAT_E4M3,
              SLANG_SCALAR_TYPE_FLOAT_E5M2,
              SLANG_SCALAR_TYPE_FLOAT16,
              SLANG_SCALAR_TYPE_FLOAT32,
              SLANG_SCALAR_TYPE_INT8,
              SLANG_SCALAR_TYPE_INT16,
              SLANG_SCALAR_TYPE_INT32,
              SLANG_SCALAR_TYPE_UINT8,
              SLANG_SCALAR_TYPE_UINT16,
              SLANG_SCALAR_TYPE_UINT32})
            for (int packing : {1, 0, 4, -1})
            {
                if (packing != 1 && scalar != SLANG_SCALAR_TYPE_INT8 &&
                    scalar != SLANG_SCALAR_TYPE_UINT8)
                    continue;
                w.emit(UInt32(scalar));
                w.emit(" ");
                w.emit(Probe::getCoopVecComponentType_enum(scalar, packing, modern));
                w.emit("\n");
            }
    for (int i = -1; i <= 6; i++)
    {
        w.emit(Probe::getInterpolationModifier_keyword(IRInterpolationMode(i)));
        w.emit("\n");
    }
    for (uint32_t flags = 1; flags <= 15; ++flags)
    {
        emitter.emitNamedMemoryTypeFlagSet(flags);
        w.emit("\n");
    }
    for (uint32_t flags = 0; flags < 8; ++flags)
    {
        emitter.emitNamedSemanticFlagSet(flags);
        w.emit("\n");
    }
    auto m = IRModule::create(session);
    IRBuilder b(m);
    b.setInsertInto(m->getModuleInst());
    for (auto op :
         {kIROp_DispatchNodeInputRecordType,
          kIROp_ThreadNodeInputRecordType,
          kIROp_GroupNodeInputRecordsType,
          kIROp_EmptyNodeInputType,
          kIROp_ThreadNodeOutputRecordsType,
          kIROp_GroupNodeOutputRecordsType,
          kIROp_NodeOutputType,
          kIROp_NodeOutputArrayType,
          kIROp_EmptyNodeOutputType,
          kIROp_EmptyNodeOutputArrayType})
    {
        auto empty = op == kIROp_EmptyNodeInputType || op == kIROp_EmptyNodeOutputType ||
                     op == kIROp_EmptyNodeOutputArrayType;
        auto ty = empty ? b.getType(op) : b.getType(op, b.getIntType());
        emitter.emitWorkGraphRecordType(ty);
        w.emit("\n");
    }
    IRInst* elements[] = {nullptr, b.getAttributedType(b.getIntType(), 0, nullptr)};
    for (auto element : elements)
    {
        emitter.emitWorkGraphRecordType(b.getType(kIROp_NodeOutputType, element));
        w.emit("\n");
    }
    std::cout << w.getContent().getBuffer() << sink.getErrorCount() << "\n";
    std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    return 0;
}

static int exerciseResourceSelections()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("resources.slang"),
        "pick\nuse\n");
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (auto format : {CodeGenTarget::SPIRV, CodeGenTarget::GLSL, CodeGenTarget::HLSL})
        for (int mode = 0; mode < 57; mode++)
        {
            DiagnosticSink sink(&sources, nullptr);
            TargetRequest request(linkage, format);
            TargetProgram target(program, &request);
            CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
            CodeGenContext context(&shared);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            b.setInsertInto(m->getModuleInst());
            auto emit = [&](IROp op, IRType* ty, std::initializer_list<IRInst*> args)
            { return b.emitIntrinsicInst(ty, op, UInt(args.size()), args.begin()); };
            auto pick = [&](IRType* ty, IRInst* cond, IRInst* yes, IRInst* no)
            { return emit(kIROp_Select, ty, {cond, yes, no}); };
            IRType* i = b.getIntType();
            auto u = b.getUIntType();
            auto flag = b.getBoolType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            auto s = b.getType(kIROp_SamplerStateType);
            auto array = b.getArrayType(s, b.getIntValue(8));
            auto key = b.createStructKey();
            auto global = [&](IRType* ty, const char* name)
            {
                auto g = b.createGlobalParam(ty);
                b.addNameHintDecoration(g, UnownedStringSlice(name));
                return g;
            };
            IRInst* a = global(s, "a");
            IRInst* d = global(s, "b");
            IRInst* e = global(s, "c");
            auto arr = global(array, "arr");
            auto other = global(array, "other");
            IRInst* spec = mode == 56 ? global(ensureSpecConstRate(&b, flag), "spec") : nullptr;
            auto f = b.createFunc();
            IRType* params[] = {flag, flag, i, s};
            f->setFullType(b.getFuncType(4, params, i));
            b.setInsertInto(f);
            auto entry = b.emitBlock();
            auto x = b.emitParam(flag);
            auto y = b.emitParam(flag);
            auto n = b.emitParam(i);
            auto p = b.emitParam(s);
            auto element = [&](IRInst* base, IRInst* index)
            { return emit(kIROp_GetElement, s, {base, index}); };
            auto value = [&](IRInst* r)
            {
                auto result = emit(kIROp_BitCast, i, {r});
                result->sourceLoc = loc + 5;
                return result;
            };
            if ((mode >= 30 && mode <= 39) || (mode >= 51 && mode <= 52))
            {
                auto left = b.emitBlock();
                auto right = b.emitBlock();
                auto merge = b.emitBlock();
                b.setInsertInto(entry);
                if (mode == 37 || mode == 38)
                {
                    IRInst* args[] = {n, a};
                    b.emitLoop(merge, right, left, 2, args);
                }
                else if (mode == 39)
                    b.emitReturn(n);
                else
                    b.emitIfElse(x, left, right, merge);
                b.setInsertInto(merge);
                auto counter = b.emitParam(i);
                auto r = b.emitParam(s);
                r->sourceLoc = loc;
                b.addNameHintDecoration(r, toSlice("choice"));
                auto extra = mode >= 51 ? b.emitParam(s) : nullptr;
                auto consumed = value(r);
                if (extra)
                {
                    auto second = value(extra);
                    consumed = b.emitAdd(i, consumed, second);
                }
                if (mode == 37 || mode == 38)
                    b.emitIfElse(y, left, right, right);
                else
                    b.emitReturn(b.emitAdd(i, counter, consumed));
                for (auto side : {left, right})
                {
                    b.setInsertInto(side);
                    if (mode == 39)
                    {
                        b.emitUnreachable();
                        continue;
                    }
                    if ((mode == 37 || mode == 38) && side == right)
                    {
                        b.emitReturn(consumed);
                        continue;
                    }
                    IRInst* arg = side == left ? a : d;
                    if (mode == 31)
                        arg = a;
                    if (mode == 32 || mode == 33)
                        arg = element(
                            mode == 33 && side == left ? other : arr,
                            side == left ? one : zero);
                    if (mode == 34)
                        arg = b.emitLoadFromUninitializedMemory(s);
                    if (mode == 35 && side == left)
                        arg = pick(s, y, a, e);
                    if (mode == 36 && side == right)
                        arg = emit(kIROp_BitCast, s, {n});
                    if (mode == 37)
                        arg = pick(s, x, r, d);
                    if (mode == 38)
                        arg = r;
                    IRInst* additional = p;
                    if (mode == 52)
                        additional = element(arr, side == left ? one : n);
                    IRInst* args[] = {one, arg, additional};
                    auto br = b.emitBranch(merge, mode >= 51 ? 3 : 2, args);
                    br->sourceLoc = loc;
                    b.addDecoration(br, kIROp_KeepAliveDecoration);
                }
            }
            else
            {
                b.setInsertInto(entry);
                IRInst* cond = x;
                if (mode == 1)
                    d = a;
                if (mode == 2)
                    d = p;
                if (mode == 3)
                    cond = b.getBoolValue(true);
                if (mode == 4)
                    cond = b.emitNot(flag, x);
                if (mode == 5 || mode == 6 || mode == 7)
                    a = pick(s, mode == 5 ? x : y, a, mode == 7 ? d : e);
                if (mode >= 8 && mode <= 19)
                {
                    IRInst* index = n;
                    if (mode == 10)
                        index = b.getIntValue(u, 2);
                    if (mode == 11)
                        index = b.getIntValue(b.getType(kIROp_UInt64Type), 4);
                    if (mode == 12)
                        index = one;
                    a = element(arr, index);
                    if (mode != 13)
                        d = element(mode == 9 ? other : arr, one);
                    if (mode == 14)
                        d = pick(s, y, d, element(other, zero));
                    if (mode == 15)
                        a = pick(s, x, a, d);
                    if (mode == 16 || mode == 17 || mode == 18 || mode == 19)
                    {
                        auto pair = [&](IRInst* t, IRInst* sampler)
                        { return emit(kIROp_MakeCombinedTextureSampler, s, {t, sampler}); };
                        a = pair(a, p);
                        d = pair(d, mode == 16 ? p : e);
                    }
                }
                if (mode == 20 || mode == 21 || mode == 22)
                {
                    auto heap = emit(
                        mode == 20 ? kIROp_SPIRVResourceHeap : kIROp_SPIRVSamplerHeap,
                        array,
                        {});
                    a = emit(
                        kIROp_SPIRVLoadDescriptorFromHeap,
                        s,
                        {mode == 22 ? static_cast<IRInst*>(arr) : heap, n});
                    d = emit(kIROp_SPIRVLoadDescriptorFromHeap, s, {heap, one});
                }
                if (mode == 23)
                    a = b.getPoison(s);
                if (mode == 24)
                {
                    a = b.emitLoadFromUninitializedMemory(s);
                    d = b.emitLoadFromUninitializedMemory(s);
                }
                if (mode == 25)
                    a = emit(kIROp_BitCast, s, {n});
                if (mode == 26)
                    d = emit(kIROp_CombinedTextureSamplerGetTexture, s, {d});
                if (mode == 27)
                    d = emit(kIROp_CombinedTextureSamplerGetSampler, s, {d});
                if (mode == 56)
                {
                    cond = spec;
                    a = element(arr, zero);
                    d = element(arr, one);
                }
                IRInst* r = mode == 53 ? pick(array, x, arr, other) : pick(s, cond, a, d);
                r->sourceLoc = loc;
                b.addNameHintDecoration(r, toSlice("choice"));
                if (mode == 18 || mode == 19)
                    r = emit(
                        mode == 18 ? kIROp_CombinedTextureSamplerGetTexture
                                   : kIROp_CombinedTextureSamplerGetSampler,
                        s,
                        {r});
                if (mode == 53)
                {
                    auto index = value(r);
                    auto texture = element(r, index);
                    b.emitReturn(value(texture));
                }
                else if (mode == 54)
                {
                    value(r);
                    b.emitGenericAsm(toSlice("opaque"));
                }
                else if (mode == 55)
                {
                    auto assembly = b.emitSPIRVAsm(i);
                    assembly->sourceLoc = loc + 5;
                    b.setInsertInto(assembly);
                    auto opcode = b.emitSPIRVAsmOperandLiteral(b.getIntValue(207));
                    auto arg = b.emitSPIRVAsmOperandInst(r);
                    List<IRInst*> args;
                    args.add(arg);
                    b.emitSPIRVAsmInst(opcode, args);
                    b.setInsertInto(entry);
                    b.emitReturn(assembly);
                }
                else if (mode == 28)
                    b.emitReturn(r);
                else if (mode == 29)
                    b.emitReturn(n);
                else
                {
                    auto ptr = b.getPtrType(i);
                    if (mode == 40)
                        r = emit(kIROp_FieldAddress, ptr, {r, key});
                    if (mode == 41)
                        r = emit(kIROp_GetElementPtr, ptr, {r, n});
                    if (mode == 42)
                        r = emit(kIROp_RWStructuredBufferGetElementPtr, ptr, {r, n});
                    if (mode == 43)
                        r = emit(kIROp_ImageSubscript, ptr, {r, n, one});
                    if (mode == 44)
                        r = emit(kIROp_ImageTexelPointer, ptr, {r, n, one});
                    if (mode == 45)
                        r = emit(kIROp_GetEquivalentStructuredBuffer, s, {r});
                    if (mode == 46)
                        r = emit(kIROp_SizedBufferToUnsizedBuffer, s, {r});
                    if (mode == 47)
                    {
                        auto t = pick(s, y, p, e);
                        auto c = emit(kIROp_Sample, i, {r, t, n});
                        c->sourceLoc = loc + 5;
                        b.emitReturn(c);
                    }
                    else if (mode == 48)
                    {
                        auto v = value(r);
                        auto first = element(arr, v);
                        auto second = element(arr, n);
                        auto t = pick(s, y, first, second);
                        b.emitReturn(value(t));
                    }
                    else if (mode == 49)
                    {
                        auto v = value(r);
                        auto w = value(r);
                        b.emitReturn(b.emitAdd(i, v, w));
                    }
                    else if (mode == 50)
                    {
                        auto v = emit(kIROp_Store, b.getVoidType(), {r, n});
                        v->sourceLoc = loc + 5;
                        b.emitReturn(n);
                    }
                    else
                        b.emitReturn(value(r));
                }
            }
            std::cout << "case " << int(format) << " " << mode << "\n" << std::flush;
            bool changed = specializeResourceSelections(&context, m);
            std::cout << int(changed) << " " << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            showFunction(f, sources);
        }
    return 0;
}

static int exerciseInlining()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("inline.slang"),
        "body\ncall\nnext\n");
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (int mode = 0; mode < 46; mode++)
    {
        std::cout << "case " << mode << "\n" << std::flush;
        DiagnosticSink sink(&sources, nullptr);
        TargetRequest request(
            linkage,
            (mode == 29 || mode == 36 || mode == 37) ? CodeGenTarget::HLSL : CodeGenTarget::SPIRV);
        if (mode == 43)
            request.setTargetCaps(CapabilitySet(Slang::CapabilityName::SPV_KHR_variable_pointers));
        if (mode == 44)
            request.setTargetCaps(CapabilitySet(Slang::CapabilityName::spirv));
        TargetProgram target(program, &request);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        auto root = m->getModuleInst();
        b.setInsertInto(root);
        IRType* i = b.getIntType();
        auto one = b.getIntValue(1);
        auto zero = b.getIntValue(0);
        auto truth = b.getBoolValue(true);
        bool multi = mode == 3 || mode == 4 || mode == 15 || mode == 16 || mode == 17 ||
                     mode == 32 || mode == 42;
        bool isVoid = mode == 2 || mode == 4 || mode == 42;
        bool debug = (mode >= 10 && mode <= 17) || mode == 42;
        IRType* resultType = isVoid ? b.getVoidType() : i;
        IRType* ty = i;
        if (mode == 24 || mode == 25 || mode == 43 || mode == 44)
            ty = b.getType(kIROp_RefParamType, i);
        if (mode == 26 || mode == 27 || mode == 29)
            ty = b.getType(kIROp_BorrowInParamType, i);
        if (mode == 28)
            ty = b.getType(kIROp_NativeStringType);
        if (mode == 33)
            ty = b.getType(kIROp_StringType);
        if (mode == 36 || mode == 37)
        {
            auto two = b.getIntValue(2);
            IRInst* dims[] = {i, two, two, mode == 36 ? two : one};
            auto matrix = b.getType(kIROp_MatrixType, 4, dims);
            ty = b.getType(kIROp_OutParamType, b.getArrayType(matrix, two));
        }
        IRInst* storage = nullptr;
        if (mode == 45)
        {
            ty = b.getType(kIROp_PtrType, i);
            storage = b.createGlobalParam(b.getPtrType(i, AddressSpace::StorageBuffer));
        }
        auto sig = b.getFuncType(1, &ty, resultType);
        auto caller = b.createFunc();
        caller->setFullType(b.getFuncType(1, &ty, i));
        b.addDecoration(caller, kIROp_KeepAliveDecoration);
        IRGeneric* generic = nullptr;
        IRBlock* genericBlock = nullptr;
        IRInst* offset = one;
        if (mode == 34 || mode == 41)
        {
            generic = b.emitGeneric();
            b.setInsertInto(generic);
            genericBlock = b.emitBlock();
            offset = b.emitParam(i);
        }
        auto f = b.createFunc();
        f->setFullType(sig);
        if (mode == 5 || mode == 6)
            b.addDecoration(
                f,
                kIROp_IntrinsicOpDecoration,
                b.getIntValue(mode == 5 ? kIROp_Nop : kIROp_Neg));
        if (mode == 7 || mode == 8)
            b.addDecoration(f, kIROp_UnsafeForceInlineEarlyDecoration);
        if (mode == 9 || mode == 20 || mode == 21 || mode == 22 || mode == 23 || mode == 35 ||
            (mode == 40 || mode == 41))
            b.addDecoration(f, kIROp_ForceInlineDecoration);
        if (mode == 43 || mode == 44)
            b.addDecoration(f, kIROp_NoInlineDecoration);
        if (mode == 25)
            b.addDecoration(f, kIROp_NoRefInlineDecoration);
        IRInst *src = nullptr, *scope = nullptr, *outer = nullptr;
        if (debug)
        {
            src = b.emitDebugSource(toSlice("inline.slang"), toSlice("body"), false);
            scope = b.emitDebugFunction(b.getStringValue(toSlice("callee")), one, zero, src, sig);
            outer = b.emitDebugFunction(b.getStringValue(toSlice("outer")), one, zero, src, sig);
            b.addDecoration(f, kIROp_DebugFuncDecoration, scope);
            b.addDebugLocationDecoration(f, src, 1, 1);
            b.addDecoration(caller, kIROp_DebugFuncDecoration, outer);
        }
        if (mode != 5 && mode != 6 && mode != 18)
        {
            b.setInsertInto(f);
            auto first = b.emitBlock();
            auto p = b.emitParam(
                (mode == 43 || mode == 44) ? b.getRateQualifiedType(b.getGroupSharedRate(), ty)
                                           : ty);
            if (debug)
            {
                if (mode == 14 || mode == 16)
                {
                    auto chain = b.emitDebugInlinedAt(one, zero, src, scope, nullptr);
                    b.emitDebugScope(scope, chain);
                }
                else
                    b.emitDebugScope(scope, nullptr);
                b.emitDebugLine(src, 1, 1, 1, 2);
            }
            if (mode == 19)
                b.emitGenericAsm(toSlice("assembly"));
            else
            {
                IRInst* v = p;
                if (mode == 45)
                {
                    IRInst* args[] = {p, one};
                    v = b.emitLoad(i, b.emitIntrinsicInst(ty, kIROp_GetOffsetPtr, 2, args));
                }
                else if (ty != i)
                    v = zero;
                else if (mode == 21 || mode == 22 || mode == 23)
                    v = b.emitSPIRVAsm(i);
                else if (mode == 30)
                    v = b.emitLoadFromUninitializedMemory(i);
                else if (mode != 1)
                    v = b.emitAdd(i, p, offset);
                if (v != p && v != zero)
                    v->sourceLoc = loc;
                if (multi)
                {
                    b.setInsertInto(f);
                    auto a = b.emitBlock();
                    auto d = b.emitBlock();
                    auto end = b.emitBlock();
                    b.setInsertInto(first);
                    b.emitIfElse(truth, a, d, end);
                    b.setInsertInto(a);
                    if (isVoid)
                        b.emitReturn();
                    else
                        b.emitReturn(v);
                    b.setInsertInto(d);
                    if (mode == 17)
                        b.emitDebugScope(scope, nullptr);
                    b.emitBranch(end);
                    b.setInsertInto(end);
                    if (mode == 42)
                        b.emitDebugScope(scope, nullptr);
                    if (isVoid)
                        b.emitReturn();
                    else
                        b.emitReturn(p);
                }
                else if (isVoid)
                    b.emitReturn();
                else
                    b.emitReturn(v);
            }
        }
        b.setInsertInto(root);
        IRInst* callee = f;
        if (generic)
        {
            b.setInsertInto(genericBlock);
            b.emitReturn(f);
            b.setInsertInto(root);
            callee = b.emitSpecializeInst(sig, generic, 1, &one);
        }
        if (mode == 38 || mode == 39)
        {
            auto iface = b.createInterfaceType(0, nullptr);
            auto table = b.createWitnessTable(iface, i);
            auto key = b.createStructKey();
            auto other = b.createStructKey();
            b.createWitnessTableEntry(table, other, caller);
            if (mode == 38)
                b.createWitnessTableEntry(table, key, f);
            IRInst* args[] = {table, key};
            callee = b.emitIntrinsicInst(sig, kIROp_LookupWitnessMethod, 2, args);
        }
        if (mode == 40 || mode == 41)
        {
            b.addAnnotation(callee, AnnotationKind::ForwardDerivative, caller);
        }
        IRInst* arg = one;
        if (mode < 30 || mode > 32)
        {
            b.setInsertInto(caller);
            b.emitBlock();
            arg = b.emitParam(ty);
            if (mode == 45)
                arg = storage;
            if (mode == 27)
                arg = b.emitVar(i);
            if (debug)
            {
                if (mode != 12)
                    b.emitDebugLine(src, 2, 2, 1, 2);
                if (mode == 11 || mode == 15)
                    b.emitDebugScope(outer, nullptr);
                if (mode == 13)
                    b.emitDebugNoScope();
            }
        }
        auto call = as<IRCall>(b.emitCallInst(resultType, callee, 1, &arg));
        if (mode != 1 && mode != 8 && mode != 16)
            call->sourceLoc = loc + 5;
        if (mode >= 30 && mode <= 32)
        {
            b.setInsertInto(caller);
            b.emitBlock();
            b.emitParam(ty);
        }
        IRInst* returned = isVoid ? one : static_cast<IRInst*>(call);
        if (mode == 8 || mode == 35)
            returned = b.emitCallInst(i, f, 1, &returned);
        b.emitReturn(returned)->sourceLoc = loc + 10;
        int changed = -1;
        HashSet<IRInst*> modified;
        if (mode == 5 || mode == 7 || mode == 8)
            changed = performMandatoryEarlyInlining(m, &modified);
        else if (mode == 9)
            changed = performForceInlining(caller);
        else if (mode == 20 || mode == 21 || (mode == 40 || mode == 41))
            changed = performPreAutoDiffForceInlining(m);
        else if (mode == 22)
            changed = performPreAutoDiffForceInlining(caller);
        else if (mode == 23)
            performIntrinsicFunctionInlining(m);
        else if (
            (mode >= 24 && mode <= 29) || mode == 33 || mode == 36 || mode == 37 || mode == 43 ||
            mode == 44)
            performTypeInlining(m, &target, &sink);
        else if (mode == 35)
            performForceInlining(m);
        else
            changed = inlineCall(call);
        std::cout << changed << " " << modified.getCount() << " " << int(modified.contains(caller))
                  << "\n";
        if (mode == 45)
            for (auto block : caller->getBlocks())
                for (auto inst : block->getChildren())
                    if (inst->getOp() == kIROp_GetOffsetPtr)
                        std::cout << "address "
                                  << UInt64(
                                         as<IRPtrTypeBase>(inst->getDataType())->getAddressSpace())
                                  << "\n";
        showFunction(caller, sources);
    }
    return 0;
}

static int exerciseResourceUsage()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (auto format :
         {CodeGenTarget::SPIRV,
          CodeGenTarget::GLSL,
          CodeGenTarget::HLSL,
          CodeGenTarget::WGSL,
          CodeGenTarget::Metal,
          CodeGenTarget::CUDASource})
        for (int mode = 0; mode < 32; mode++)
        {
            std::cout << "case " << int(format) << " " << mode << "\n" << std::flush;
            DiagnosticSink sink(&sources, nullptr);
            TargetRequest request(linkage, format);
            TargetProgram target(program, &request);
            CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
            CodeGenContext context(&shared);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* i = b.getIntType();
            IRType* flag = b.getBoolType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            IRType* s = b.getType(kIROp_SamplerStateType);
            if (mode == 0)
                s = b.getType(kIROp_ConstantBufferType, i);
            if (mode == 1)
                s = b.getArrayType(s, two);
            if (mode >= 2 && mode <= 5)
            {
                IRInst* args[] = {
                    i,
                    b.getType(kIROp_TextureShape2DType),
                    zero,
                    zero,
                    zero,
                    b.getIntValue(mode - 2),
                    zero,
                    b.getIntValue(b.getUIntType(), 0),
                    zero};
                s = b.getType(kIROp_TextureType, 9, args);
            }
            if (mode == 6)
                s = b.getType(kIROp_HLSLStructuredBufferType, i);
            if (mode == 7)
                s = b.getArrayType(b.getType(kIROp_HLSLByteAddressBufferType), two);
            if (mode == 9)
                s = b.getType(kIROp_RayQueryType, zero);
            if (mode == 10)
                s = b.getArrayType(b.getType(kIROp_HitObjectType), two);
            std::cout << isIllegalGLSLParameterType(s) << isIllegalWGSLParameterType(s)
                      << isIllegalSPIRVParameterType(s, false)
                      << isIllegalSPIRVParameterType(s, true) << "\n";
            bool out = (mode >= 9 && mode <= 11) || (mode >= 20 && mode <= 25) || mode >= 30;
            bool returns = mode >= 12 && mode <= 19;
            IRType* param = returns ? flag : s;
            if (out)
                param = b.getType(
                    mode == 10 || mode == 21 ? kIROp_BorrowInOutParamType : kIROp_OutParamType,
                    s);
            IRType* result = returns ? s : i;
            auto sig = b.getFuncType(1, &param, result);
            IRInst* g = b.createGlobalParam(s);
            b.addNameHintDecoration(g, toSlice("first"));
            IRInst* h = b.createGlobalParam(s);
            b.addNameHintDecoration(h, toSlice("second"));
            auto consume = b.createFunc();
            consume->setFullType(b.getFuncType(1, &s, i));
            b.addNameHintDecoration(consume, toSlice("consume"));
            IRType* argTy = mode == 27 ? s : flag;
            auto caller = b.createFunc();
            caller->setFullType(b.getFuncType(1, &argTy, i));
            b.addDecoration(caller, kIROp_KeepAliveDecoration);
            auto f = b.createFunc();
            f->setFullType(sig);
            b.addNameHintDecoration(f, toSlice("helper"));
            IRInst* child = nullptr;
            if (mode >= 30)
            {
                auto nested = b.createFunc();
                nested->setFullType(sig);
                b.addNameHintDecoration(nested, toSlice("nested"));
                b.setInsertInto(nested);
                b.emitBlock();
                auto dst = b.emitParam(param);
                b.emitStore(dst, g);
                if (mode == 31)
                    b.emitStore(dst, h);
                b.emitReturn(one);
                child = nested;
            }
            b.setInsertInto(f);
            auto entry = b.emitBlock();
            IRInst* p = b.emitParam(param);
            if (returns)
            {
                if (mode == 13 || mode == 14)
                {
                    b.setInsertInto(f);
                    auto a = b.emitBlock();
                    auto d = b.emitBlock();
                    auto end = b.emitBlock();
                    b.setInsertInto(entry);
                    b.emitIfElse(p, a, d, end);
                    b.setInsertInto(a);
                    b.emitReturn(g);
                    b.setInsertInto(d);
                    b.emitBranch(end);
                    b.setInsertInto(end);
                    b.emitReturn(mode == 13 ? g : h);
                }
                else if (mode == 15)
                {
                    auto local = b.emitVar(s);
                    b.emitStore(local, g);
                    b.emitReturn(b.emitLoad(local));
                }
                else if (mode == 16)
                    b.emitReturn(b.emitCallInst(s, f, 1, &p));
                else if (mode == 17)
                {
                    IRInst* values[] = {p, g, h};
                    b.emitReturn(b.emitIntrinsicInst(s, kIROp_Select, 3, values));
                }
                else
                    b.emitReturn(g);
            }
            else if (out)
            {
                if (mode == 21)
                {
                    auto prev = b.emitLoad(p);
                    b.emitCallInst(i, consume, 1, &prev);
                }
                if (child)
                    b.emitCallInst(i, child, 1, &p);
                else if (mode != 22)
                    b.emitStore(p, g);
                if (mode == 23 || mode == 24)
                    b.emitStore(p, mode == 23 ? g : h);
                b.emitReturn(one);
            }
            else if (mode == 28)
                b.emitReturn(b.emitCallInst(i, f, 1, &p));
            else
                b.emitReturn(b.emitCallInst(i, consume, 1, &p));
            b.setInsertInto(caller);
            b.emitBlock();
            IRInst* cond = b.emitParam(argTy);
            IRInst* arg = returns || mode == 27 ? cond : g;
            if (out)
            {
                arg = b.emitVar(s);
                b.emitStore(arg, h);
            }
            if (mode == 26 || mode == 28)
            {
                auto local = b.emitVar(s);
                b.emitStore(local, g);
                arg = b.emitLoad(local);
            }
            IRInst* call = b.emitCallInst(result, f, 1, &arg);
            if (mode == 19)
                call = b.emitCallInst(result, f, 1, &arg);
            if (returns || out)
            {
                IRInst* value = out ? b.emitLoad(arg) : call;
                call = b.emitCallInst(i, consume, 1, &value);
            }
            b.emitReturn(call);
            int changed = -1;
            if (mode < 9)
                changed = specializeResourceParameters(&context, m);
            else if (mode <= 11)
                legalizeModesOfNonCopyableOpaqueTypedParamsForGLSL(m, &context);
            else if (mode == 18 || mode == 25)
                performGLSLResourceReturnFunctionInlining(m, &target);
            else
                changed = specializeResourceUsage(m, &context);
            std::cout << changed << " " << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            for (auto inst : m->getGlobalInsts())
                if (as<IRFunc>(inst))
                    showFunction(inst, sources);
        }
    return 0;
}

static int exerciseOutParameters()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int force = 0; force < 2; force++)
        for (int mode = 0; mode < 20; mode++)
        {
            std::cout << "case " << force << " " << mode << "\n" << std::flush;
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* i = b.getIntType();
            auto one = b.getIntValue(1);
            auto out = b.getType(kIROp_OutParamType, i);
            auto io = b.getType(kIROp_BorrowInOutParamType, i);
            bool isVoid =
                mode == 0 || mode == 2 || mode == 4 || mode == 6 || mode == 8 || mode == 15;
            IRType* result = isVoid ? b.getVoidType() : i;
            List<IRType*> types;
            if (mode != 0)
            {
                if (mode == 1 || mode == 7 || mode == 8 || mode == 13 || mode == 17)
                    types.add(i);
                if (mode >= 2 && mode != 4 && mode != 5)
                    types.add(out);
                if (mode >= 4 && mode <= 7)
                    types.add(io);
                if (mode == 6 || mode == 8 || mode == 13)
                    types.add(out);
                if (mode == 7 || mode == 8)
                    types.add(i);
            }
            auto sig = b.getFuncType(types.getCount(), types.getBuffer(), result);
            auto f = b.createFunc();
            f->setFullType(sig);
            auto keep = b.addDecoration(f, kIROp_KeepAliveDecoration);
            IRInst* ep = nullptr;
            IRInst* entryName = nullptr;
            if (mode == 19 || mode == 17)
            {
                entryName = b.getStringValue(toSlice("main"));
                auto stage = b.getIntValue((IRIntegerValue)Stage::Compute);
                ep = b.addDecoration(f, kIROp_EntryPointDecoration, stage, entryName, entryName);
            }
            if (mode == 18)
                b.addNameHintDecoration(f, UnownedStringSlice("init\0suffix", 11));
            else if (mode >= 5)
                b.addNameHintDecoration(f, toSlice("entry"));
            if (mode == 9 || mode == 10)
                b.addSemanticDecoration(f, toSlice("SV_Target"), 4);
            if (mode == 10 || mode == 11 || mode == 12)
            {
                IRTypeLayout::Builder scalar(&b);
                auto ty = scalar.build();
                IRVarLayout::Builder var(&b, ty);
                if (mode == 12)
                    var.setUserSemantic(String("TEXCOORD"), 1);
                else
                    var.setSystemValueSemantic(String("SV_Position"), 2);
                auto layout = var.build();
                b.addLayoutDecoration(f, b.getEntryPointLayout(layout, layout));
            }
            b.setInsertInto(f);
            auto first = b.emitBlock();
            List<IRInst*> args;
            for (auto ty : types)
            {
                auto p = b.emitParam(ty);
                args.add(p);
                if (mode >= 5 && ty != i)
                {
                    if (mode == 18)
                        b.addNameHintDecoration(p, UnownedStringSlice("out\0suffix", 10));
                    else
                        b.addNameHintDecoration(
                            p,
                            ty == io ? toSlice("value") : toSlice("written"));
                    b.addSemanticDecoration(p, toSlice("COLOR"), args.getCount() - 1);
                    if (mode == 13)
                        b.addSemanticDecoration(p, toSlice("TEXCOORD"));
                }
            }
            IRInst* ret = one;
            for (Index j = 0; j < types.getCount(); j++)
            {
                if (types[j] == i)
                    ret = b.emitAdd(i, ret, args[j]);
                else
                {
                    if (types[j] == io)
                        ret = b.emitAdd(i, ret, b.emitLoad(args[j]));
                    if (mode != 14)
                        b.emitStore(args[j], ret);
                }
            }
            if (mode == 15 || mode == 16)
            {
                b.setInsertInto(f);
                auto yes = b.emitBlock();
                auto no = b.emitBlock();
                auto end = b.emitBlock();
                b.setInsertInto(first);
                b.emitIfElse(b.getBoolValue(true), yes, no, end);
                b.setInsertInto(yes);
                if (isVoid)
                    b.emitReturn();
                else
                    b.emitReturn(one);
                b.setInsertInto(no);
                b.emitBranch(end);
                b.setInsertInto(end);
            }
            if (isVoid)
                b.emitReturn();
            else
                b.emitReturn(ret);
            if (mode == 17)
            {
                b.setInsertInto(root);
                auto g = b.createFunc();
                g->setFullType(b.getFuncType(0, nullptr, i));
                b.setInsertInto(g);
                b.emitBlock();
                IRInst* inputs[] = {one, b.emitVar(i)};
                b.emitReturn(b.emitCallInst(i, f, 2, inputs));
            }
            auto lowered = lowerOutParameters(f, nullptr, force != 0);
            std::cout << (lowered == f) << "\n";
            std::cout << (keep->getParent() == nullptr) << "\n";
            if (ep)
                std::cout << (ep->getParent() == nullptr) << " " << (ep->getOperand(1) == entryName)
                          << "\n";
            for (auto inst : m->getGlobalInsts())
                if (as<IRFunc>(inst) || as<IRStructType>(inst) || as<IRStructKey>(inst))
                {
                    if (mode == 18)
                        if (auto hint = inst->findDecoration<IRNameHintDecoration>())
                            std::cout << "length " << hint->getName().getLength() << "\n";
                    showFunction(inst, sources);
                }
        }
    return 0;
}

static int exerciseCooperation()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 24; mode++)
    {
        std::cout << "case " << mode << "\n" << std::flush;
        auto m = IRModule::create(session);
        IRBuilder b(m);
        auto root = m->getModuleInst();
        b.setInsertInto(root);
        IRType* i = b.getIntType();
        auto kind = b.getTypeKind();
        auto mask = b.getVectorType(b.getUIntType(), 4);
        IRType* pair[] = {i, i};
        auto binary = b.getFuncType(2, pair, i);
        auto unary = b.getFuncType(1, &i, mask);
        auto declare = [&](IRType* sig, const char* name)
        {
            auto f = b.createFunc();
            f->setFullType(sig);
            b.addNameHintDecoration(f, UnownedStringSlice(name));
            return f;
        };
        auto fast = declare(binary, "fast");
        auto slow = declare(binary, "slow");
        auto wave = declare(unary, "wave");
        auto lane = declare(binary, "lane");
        auto wave2 = declare(unary, "wave2");
        auto lane2 = declare(binary, "lane2");
        IRType* signature[] = {binary, binary, unary, binary, i, i};
        auto sig = b.getFuncType(6, signature, i);
        auto makeGeneric = [&](KnownBuiltinDeclName name, IRInst* body) -> IRInst*
        {
            b.setInsertInto(root);
            auto gen = b.emitGeneric();
            b.setInsertInto(gen);
            auto entry = b.emitBlock();
            for (int n = 0; n < (mode >= 20 && mode <= 22 ? 4 : 3); n++)
                b.emitParam(kind);
            auto inner = b.createFunc();
            inner->setFullType(sig);
            b.addKnownBuiltinDecoration(inner, name);
            if (body)
            {
                b.setInsertInto(inner);
                b.emitBlock();
                IRInst* args[6];
                for (int n = 0; n < 6; n++)
                    args[n] = b.emitParam(signature[n]);
                b.emitReturn(b.emitCallInst(i, body, 6, args));
            }
            b.setInsertInto(entry);
            b.emitReturn(inner);
            b.setInsertInto(root);
            IRInst* types[] = {i, i, i, i};
            return b.emitSpecializeInst(kind, gen, mode >= 20 && mode <= 22 ? 4 : 3, types);
        };
        auto base = makeGeneric(
            mode == 16 ? KnownBuiltinDeclName::DispatchMesh
                       : KnownBuiltinDeclName::saturated_cooperation_using,
            nullptr);
        auto op = mode == 17 || mode == 18
                      ? makeGeneric(KnownBuiltinDeclName::saturated_cooperation, base)
                      : base;
        IRInst* other = nullptr;
        IRInst* otherArgs[6] = {};
        IRType* u = b.getUIntType();
        if (mode == 23)
        {
            IRType* us[] = {u, u};
            auto opType = b.getFuncType(2, us, u);
            IRType* ui[] = {u, i};
            otherArgs[0] = declare(opType, "unsignedFast");
            otherArgs[1] = declare(opType, "unsignedSlow");
            otherArgs[2] = declare(b.getFuncType(1, &u, mask), "unsignedWave");
            otherArgs[3] = declare(b.getFuncType(2, ui, u), "unsignedLane");
            otherArgs[4] = b.getIntValue(u, 17);
            otherArgs[5] = b.getIntValue(u, 23);
            IRInst* ts[] = {u, u, u};
            other = b.emitSpecializeInst(kind, base->getOperand(0), 3, ts);
        }
        auto caller = declare(binary, "caller");
        b.setInsertInto(caller);
        b.emitBlock();
        auto a = b.emitParam(i);
        auto d = b.emitParam(i);
        auto apply = [&](IRInst* callee, IRInst* x, IRInst* y, bool alt)
        {
            IRInst* args[] = {
                alt ? slow : fast,
                alt ? fast : slow,
                alt && mode == 4 ? wave2 : wave,
                alt && mode == 5 ? lane2 : lane,
                x,
                y};
            return b.emitCallInst(i, callee, 6, args);
        };
        IRInst* first = apply(op, a, d, false);
        IRInst* x = mode == 1 || mode == 3 ? d : a;
        IRInst* y = mode == 2 || mode == 3 ? a : d;
        IRInst* extra = nullptr;
        if (mode == 6 || mode == 20)
            x = first;
        if (mode == 7)
            y = b.emitAdd(i, first, a);
        if (mode == 8 || mode == 21)
            y = b.emitAdd(i, b.emitAdd(i, first, d), a);
        if (mode == 9 || mode == 10 || mode == 11)
            x = b.emitAdd(i, a, d);
        if (mode == 10 || mode == 11)
            y = b.emitAdd(i, x, d);
        if (mode == 11 || mode == 12)
            extra = b.emitAdd(i, first, d);
        if (mode == 13 || mode == 22)
        {
            auto var = b.emitVar(i);
            b.emitStore(var, d);
        }
        if (mode == 14)
            extra = b.emitCallInst(i, fast, {a, d});
        IRInst* second = nullptr;
        if (other)
        {
            IRInst* value = b.emitCallInst(u, other, 6, otherArgs);
            second = b.emitIntrinsicInst(i, kIROp_IntCast, 1, &value);
        }
        else
            second = mode == 15 ? static_cast<IRInst*>(d) : apply(mode == 18 ? base : op, x, y, true);
        IRInst* third = mode == 19 ? apply(op, d, a, false) : nullptr;
        auto result = b.emitAdd(i, first, second);
        if (extra)
            result = b.emitAdd(i, result, extra);
        if (third)
            result = b.emitAdd(i, result, third);
        b.emitReturn(result);
        fuseCallsToSaturatedCooperation(m);
        for (auto inst : m->getGlobalInsts())
            if (as<IRFunc>(inst))
                showFunction(inst, sources);
    }
    return 0;
}

static int exerciseBindingQueries()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("binding.slang"),
        "param\nindex\nspace\n");
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    using Kind = LayoutResourceKind;
    for (int mode = 0; mode < 33; mode++)
    {
        std::cout << "case " << mode << "\n" << std::flush;
        DiagnosticSink sink(&sources, nullptr);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        auto root = m->getModuleInst();
        b.setInsertInto(root);
        IRType* i = b.getIntType();
        IRType* u = b.getUIntType();
        auto zero = b.getIntValue(0);
        auto one = b.getIntValue(1);
        auto n = b.getIntValue(u, 2);
        IRType* s = b.getType(kIROp_SamplerStateType);
        Kind kinds[] = {
            Kind::ShaderResource,
            Kind::UnorderedAccess,
            Kind::ConstantBuffer,
            Kind::SamplerState,
            Kind::DescriptorTableSlot};
        auto kind = mode < 5 ? kinds[mode] : Kind::SamplerState;
        if (mode == 11)
        {
            s = b.getType(kIROp_ConstantBufferType, i);
            kind = Kind::ConstantBuffer;
        }
        if (mode >= 12 && mode <= 15)
        {
            IRInst* args[] = {
                i,
                b.getType(mode == 15 ? kIROp_TextureShapeBufferType : kIROp_TextureShape2DType),
                mode == 14 ? one : zero,
                zero,
                zero,
                mode == 13 ? one : zero,
                zero,
                b.getIntValue(u, 0),
                zero};
            s = b.getType(kIROp_TextureType, 9, args);
            kind = mode == 13 ? Kind::UnorderedAccess : Kind::ShaderResource;
        }
        if (mode == 16)
            s = i;
        List<IRInst*> attrs;
        if (mode >= 9 && mode <= 15)
        {
            if (mode != 10)
                attrs.add(b.getTypeSizeAttr(kind, LayoutSize(3)));
            attrs.add(b.getTypeSizeAttr(Kind::DescriptorTableSlot, LayoutSize(7)));
        }
        auto type = b.getTypeLayout(kIROp_TypeLayoutBase, attrs);
        if (mode >= 9 && mode <= 17)
            b.addLayoutDecoration(s, type);
        List<IRInst*> values;
        values.add(type);
        values.add(b.getVarOffsetAttr(Kind::Uniform, 1));
        if (mode != 5)
            values.add(b.getVarOffsetAttr(kind, 9, mode == 4 ? 0 : 4));
        auto layout = b.getVarLayout(values);
        bool array = mode >= 8 && mode <= 17;
        IRType* ty = array ? b.getArrayType(s, b.getIntValue(8)) : s;
        IRInst* g = b.createGlobalParam(ty);
        b.addNameHintDecoration(g, toSlice("resource"));
        if (mode == 7)
            b.addLayoutDecoration(g, type);
        else if (mode != 6 && mode != 31)
            b.addLayoutDecoration(g, layout);
        auto query = [&](IRInst* arg) -> IRInst*
        {
            auto a = b.emitIntrinsicInst(u, kIROp_GetRegisterIndex, 1, &arg);
            a->sourceLoc = loc + 6;
            auto c = b.emitIntrinsicInst(u, kIROp_GetRegisterSpace, 1, &arg);
            c->sourceLoc = loc + 12;
            return b.emitAdd(u, a, c);
        };
        auto caller = b.createFunc();
        caller->setFullType(b.getFuncType(0, nullptr, u));
        b.addDecoration(caller, kIROp_KeepAliveDecoration);
        b.setInsertInto(caller);
        auto entry = b.emitBlock();
        IRInst* value = g;
        if (array)
        {
            IRInst* args[] = {g, n};
            value = b.emitIntrinsicInst(s, kIROp_GetElement, 2, args);
        }
        if (mode == 18)
            value = b.emitLoadFromUninitializedMemory(s);
        IRInst* result = nullptr;
        if (mode < 20)
        {
            result = query(value);
            if (mode == 9 || mode == 19)
            {
                auto other = query(value);
                result = b.emitAdd(u, result, other);
            }
        }
        else if (mode == 32)
        {
            b.setInsertInto(caller);
            auto left = b.emitBlock();
            auto right = b.emitBlock();
            auto target = b.emitBlock();
            b.setInsertInto(entry);
            b.emitIfElse(b.getBoolValue(true), left, right, target);
            b.setInsertInto(left);
            b.emitBranch(target, 1, &g);
            b.setInsertInto(right);
            b.emitBranch(target, 1, &g);
            b.setInsertInto(target);
            result = query(b.emitParam(s));
        }
        else if (mode >= 26 && mode <= 28)
        {
            b.setInsertInto(caller);
            auto target = b.emitBlock();
            IRBlock* end = nullptr;
            if (mode == 28)
                end = b.emitBlock();
            b.setInsertInto(entry);
            IRInst* args[] = {n, g, n};
            if (end)
                b.emitLoop(target, end, target, 3, args);
            else
                b.emitBranch(target, 3, args);
            b.setInsertInto(target);
            b.emitParam(u);
            auto p = b.emitParam(s);
            p->sourceLoc = loc;
            b.emitParam(u);
            if (mode != 27)
                b.addNameHintDecoration(p, toSlice("blockResource"));
            result = query(p);
            if (end)
            {
                b.emitBranch(end);
                b.setInsertInto(end);
            }
        }
        else
        {
            auto before = mode == 24 ? query(g) : nullptr;
            b.setInsertInto(root);
            auto f = b.createFunc();
            IRType* params[] = {u, s, s, u};
            f->setFullType(b.getFuncType(4, params, u));
            b.setInsertInto(f);
            b.emitBlock();
            b.emitParam(u);
            auto a = b.emitParam(s);
            auto c = b.emitParam(s);
            b.emitParam(u);
            a->sourceLoc = loc;
            c->sourceLoc = loc + 6;
            if (mode != 21)
                b.addNameHintDecoration(a, toSlice("input"));
            b.addNameHintDecoration(c, toSlice("second"));
            auto r = query(mode == 23 ? c : a);
            if (mode == 22 || mode == 23)
            {
                auto extra = query(mode == 23 ? a : c);
                r = b.emitAdd(u, r, extra);
            }
            b.emitReturn(r);
            b.setInsertInto(entry);
            IRInst* args[] = {n, g, g, n};
            result = b.emitCallInst(u, f, 4, args);
            b.addNameHintDecoration(result, toSlice("read"));
            if (mode == 25)
            {
                auto other = b.emitCallInst(u, f, 4, args);
                result = b.emitAdd(u, result, other);
            }
            if (before)
                result = b.emitAdd(u, before, result);
            if (mode == 29)
            {
                auto more = query(g);
                result = b.emitAdd(u, result, more);
            }
            if (mode == 30)
            {
                auto local = b.emitVar(s);
                b.emitStore(local, g);
                args[1] = b.emitLoad(local);
                auto more = b.emitCallInst(u, f, 4, args);
                result = b.emitAdd(u, result, more);
            }
        }
        b.emitReturn(result);
        lowerBindingQueries(m, &sink);
        std::cout << sink.getErrorCount() << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        for (auto inst : m->getGlobalInsts())
            if (as<IRFunc>(inst))
                showFunction(inst, sources);
    }
    return 0;
}

static int exerciseRayPayloads()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (auto format :
         {CodeGenTarget::HLSL,
          CodeGenTarget::DXIL,
          CodeGenTarget::SPIRV,
          CodeGenTarget::GLSL,
          CodeGenTarget::CUDASource})
        for (int mode = 0; mode < 55; mode++)
        {
            std::cout << "case " << int(format) << " " << mode << "\n" << std::flush;
            TargetRequest request(linkage, format);
            request.getOptionSet().setProfile(
                Profile::lookUp(format == CodeGenTarget::DXIL ? "sm_6_7" : "sm_6_6"));
            TargetProgram target(program, &request);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* i = b.getIntType();
            auto zero = b.getIntValue(0);
            auto empty = b.createStructType();
            b.addNameHintDecoration(empty, toSlice("Empty"));
            auto record = b.createStructType();
            b.addNameHintDecoration(record, toSlice("Data"));
            auto key = b.createStructKey();
            b.addNameHintDecoration(key, toSlice("member"));
            b.createStructField(record, key, i);
            if (mode >= 10 && mode <= 14)
            {
                b.addRayPayloadDecoration(record);
                auto value = b.getStringValue(toSlice("caller"));
                if (mode == 11 || mode == 13)
                    b.addDecoration(key, kIROp_StageReadAccessDecoration, value);
                if (mode == 12 || mode == 13)
                    b.addDecoration(key, kIROp_StageWriteAccessDecoration, value);
            }
            auto simple = b.getFuncType(0, nullptr, i);
            auto caller = b.createFunc();
            caller->setFullType(simple);
            b.addDecoration(caller, kIROp_KeepAliveDecoration);
            b.setInsertInto(caller);
            auto entry = b.emitBlock();
            b.setInsertInto(root);
            if (mode < 17 || (mode >= 48 && mode <= 50))
            {
                auto stage = mode == 1 || mode == 4 || mode == 6      ? Stage::Callable
                             : mode == 7 || mode == 8                 ? Stage::ClosestHit
                             : mode == 9                              ? Stage::Vertex
                             : mode == 16 || mode == 48 || mode == 49 ? Stage::AnyHit
                                                                      : Stage::Miss;
                bool attr = mode == 7 || mode == 8 || mode == 16 || mode == 48 || mode == 49;
                IRType* value = i;
                if (mode == 0 || mode == 1 || mode == 2 || mode == 14)
                    value = empty;
                if (mode == 5 || mode == 6 || mode == 8 || mode == 10 || mode == 11 || mode == 12 ||
                    mode == 13 || mode == 15)
                    value = record;
                IRType* ptr = b.getType(
                    mode == 48   ? kIROp_ByValueBorrowInParamType
                    : mode == 49 ? kIROp_PtrType
                    : attr       ? kIROp_BorrowInParamType
                                 : kIROp_BorrowInOutParamType,
                    value);
                if (mode == 50)
                    ptr = b.getPtrType(
                        kIROp_BorrowInOutParamType,
                        value,
                        AddressSpace::StorageBuffer,
                        b.getType(kIROp_Std430BufferLayoutType));
                bool two = mode == 2 || mode == 14 || mode == 15;
                IRType* extra = mode == 14   ? static_cast<IRType*>(record)
                                : mode == 15 ? static_cast<IRType*>(empty)
                                             : value;
                IRType* args[] = {ptr, b.getType(kIROp_OutParamType, extra)};
                auto f = b.createFunc();
                f->setFullType(b.getFuncType(two ? 2 : 1, args, i));
                auto name = b.getStringValue(toSlice("ray"));
                b.addDecoration(
                    f,
                    kIROp_EntryPointDecoration,
                    b.getIntValue((IRIntegerValue)stage),
                    name,
                    name);
                b.setInsertInto(f);
                b.emitBlock();
                auto p = b.emitParam(ptr);
                if (two)
                    b.emitParam(args[1]);
                if (attr)
                {
                    IRTypeLayout::Builder type(&b);
                    IRVarLayout::Builder var(&b, type.build());
                    var.findOrAddResourceInfo(LayoutResourceKind::HitAttributes)->offset =
                        LayoutOffset(0);
                    b.addLayoutDecoration(p, var.build());
                }
                auto old = b.emitLoad(p);
                if (!attr)
                    b.emitStore(p, old);
                b.emitReturn(zero);
                b.setInsertInto(entry);
                IRInst* callArgs[] = {b.emitVar(value), nullptr};
                if (two)
                    callArgs[1] = b.emitVar(extra);
                b.emitCallInst(i, f, two ? 2 : 1, callArgs);
                if (mode == 3 || mode == 16)
                    b.emitCallInst(i, f, two ? 2 : 1, callArgs);
            }
            else if (mode < 28)
            {
                bool callable = mode <= 19;
                bool report = mode == 20 || mode == 21;
                IRType* value = i;
                if (mode == 17 || mode == 22 || mode == 27)
                    value = empty;
                if (mode == 19 || mode == 21 || mode == 24 || mode == 26)
                    value = record;
                auto ptr = b.getType(kIROp_BorrowInOutParamType, value);
                IRType* params[] = {i, report ? i : ptr, value};
                auto f = b.createFunc();
                f->setFullType(b.getFuncType(report ? 3 : 2, params, i));
                b.addTargetIntrinsicDecoration(f, CapabilitySet(), toSlice("native"));
                if (callable)
                    b.addKnownBuiltinDecoration(f, KnownBuiltinDeclName::CallShader);
                if (report)
                    b.addKnownBuiltinDecoration(f, KnownBuiltinDeclName::ReportHit);
                b.setInsertInto(f);
                b.emitBlock();
                b.emitParam(i);
                b.emitParam(params[1]);
                if (report)
                    b.emitParam(value);
                b.emitReturn(zero);
                b.setInsertInto(entry);
                IRInst* local = b.emitVar(value);
                IRInst* args[] = {zero, local, nullptr};
                if (report)
                {
                    args[1] = zero;
                    args[2] = b.emitLoad(local);
                }
                else if (!callable)
                {
                    auto op = mode == 25 || mode == 26 || mode == 27
                                  ? kIROp_ForceVarIntoStructTemporarily
                                  : kIROp_ForceVarIntoRayPayloadStructTemporarily;
                    args[1] = b.emitIntrinsicInst(local->getFullType(), op, 1, &local);
                }
                b.emitCallInst(i, f, report ? 3 : 2, args);
                if (mode == 23)
                    b.emitCallInst(i, f, 2, args);
            }
            else
            {
                IRType* value = mode == 45 ? record : empty;
                auto global = b.createGlobalVar(value);
                auto decor = mode == 29                 ? kIROp_VulkanRayPayloadInDecoration
                             : mode == 30 || mode == 52 ? kIROp_VulkanCallablePayloadDecoration
                             : mode == 31               ? kIROp_VulkanCallablePayloadInDecoration
                                                        : kIROp_VulkanRayPayloadDecoration;
                if (mode != 46)
                    b.addDecoration(global, decor, zero);
                b.addNameHintDecoration(global, toSlice("logical"));
                b.addDependsOnDecoration(caller, global);
                b.setInsertInto(entry);
                b.emitLoad(global);
                IRInst* logical = global;
                b.emitIntrinsicInst(i, kIROp_GetVulkanRayTracingPayloadLocation, 1, &logical);
                if (mode >= 32)
                {
                    if (mode == 44 || mode == 47)
                        logical = b.emitVar(value);
                    SpvOp ops[] = {
                        SpvOpTraceRayKHR,
                        SpvOpExecuteCallableKHR,
                        SpvOpTraceRayMotionNV,
                        SpvOpHitObjectTraceRayNV,
                        SpvOpHitObjectTraceRayEXT,
                        SpvOpHitObjectTraceReorderExecuteEXT,
                        SpvOpHitObjectTraceRayMotionNV,
                        SpvOpHitObjectTraceRayMotionEXT,
                        SpvOpHitObjectTraceMotionReorderExecuteEXT,
                        SpvOpHitObjectExecuteShaderNV,
                        SpvOpHitObjectExecuteShaderEXT,
                        SpvOpHitObjectReorderExecuteShaderEXT};
                    int n = mode < 44 ? mode - 32 : mode == 47 || mode == 52 ? 1 : 0;
                    auto assembly = b.emitSPIRVAsm(i);
                    b.setInsertInto(assembly);
                    IRInst* code = b.emitSPIRVAsmOperandLiteral(b.getIntValue(ops[n]));
                    if (mode == 51)
                        code =
                            b.emitGlobalValueRef(b.emitSPIRVAsmOperandEnum(b.getIntValue(ops[n])));
                    if (mode == 53)
                        code = b.emitSPIRVAsmOperandTruncate();
                    if (mode == 54)
                        code = b.emitSPIRVAsmOperandLiteral(b.getIntValue(SpvOpNop));
                    IRInst* operand = b.emitSPIRVAsmOperandInst(logical);
                    if (mode == 52)
                        operand = b.emitSPIRVAsmOperandRayCallableFromLocation(zero);
                    List<IRInst*> operands;
                    for (int j = 0; j < 13; j++)
                        operands.add(operand);
                    b.emitSPIRVAsmInst(code, operands);
                    if (mode == 44)
                        b.emitSPIRVAsmInst(code, operands);
                    b.setInsertInto(entry);
                }
            }
            b.emitReturn(zero);
            legalizeRayTracingPayloads(m, &target);
            for (auto inst : m->getGlobalInsts())
                if (as<IRFunc>(inst) || as<IRStructType>(inst) || as<IRStructKey>(inst) ||
                    as<IRGlobalVar>(inst))
                    showFunction(inst, sources);
        }
    return 0;
}

static int exerciseActiveMask()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    for (int mode = 0; mode < 28; mode++)
    {
        std::cout << "case " << mode << "\n" << std::flush;
        auto m = IRModule::create(session);
        IRBuilder b(m);
        auto root = m->getModuleInst();
        b.setInsertInto(root);
        IRType* u = b.getUIntType();
        auto cond = b.getBoolValue(true);
        IRInst* zero = b.getIntValue(u, 0);
        auto one = b.getIntValue(u, 1);
        auto two = b.getIntValue(u, 2);
        auto sig = b.getFuncType(1, &u, u);
        auto make = [&]()
        {
            b.setInsertInto(root);
            auto f = b.createFunc();
            f->setFullType(sig);
            b.setInsertInto(f);
            b.emitBlock();
            b.emitParam(u);
            return f;
        };
        auto query = [&]() { return b.emitIntrinsicInst(u, kIROp_WaveGetActiveMask, 0, nullptr); };
        auto mark = [&](IRFunc* f)
        {
            auto name = b.getStringValue(toSlice("main"));
            b.addDecoration(
                f,
                kIROp_EntryPointDecoration,
                b.getIntValue((IRIntegerValue)Stage::Compute),
                name,
                name);
        };
        auto f = make();
        auto entry = f->getFirstBlock();
        IRInst* p = entry->getFirstParam();
        if (mode == 2 || mode == 9)
            mark(f);
        if (mode == 5)
            b.addDecoration(f, kIROp_CudaKernelDecoration);
        if (mode == 6)
            b.addDecoration(f, kIROp_CudaHostDecoration);
        if (mode < 8)
        {
            IRInst* result = p;
            if (mode != 0)
                result = query();
            if (mode == 1 || mode == 2)
                result = b.emitBitAnd(u, result, query());
            if (mode == 7)
                result = b.emitCallInst(u, f, 1, &result);
            b.emitReturn(result);
            if (mode >= 3 && mode <= 6)
            {
                auto mid = make();
                IRInst* arg = mid->getFirstBlock()->getFirstParam();
                IRInst* call = b.emitCallInst(u, f, 1, &arg);
                if (mode == 4)
                    call = b.emitCallInst(u, f, 1, &call);
                b.emitReturn(call);
                auto top = make();
                mark(top);
                b.emitReturn(b.emitCallInst(u, mid, 1, &zero));
            }
        }
        else if (mode < 17 || mode == 26)
        {
            auto a = b.emitBlock();
            auto other = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(entry);
            b.emitIfElse(cond, a, (mode == 10 || mode == 11) ? end : other, end);
            b.setInsertInto(a);
            auto val = query();
            if (mode == 11 || mode == 12)
                b.emitReturn(val);
            else if (mode == 13)
                b.emitUnreachable();
            else if (mode == 14)
                b.emitMissingReturn();
            else if (mode == 15)
                b.emitBranch(end, 1, &val);
            else
                b.emitBranch(end);
            b.setInsertInto(other);
            if (mode == 10 || mode == 11)
                b.emitUnreachable();
            else if (mode == 15)
                b.emitBranch(end, 1, &p);
            else
            {
                if (mode == 9 || mode == 16)
                    query();
                b.emitBranch(end);
            }
            b.setInsertInto(end);
            if (mode == 15)
                b.emitParam(u);
            if (mode == 16)
                b.emitReturn(p);
            else
                b.emitReturn(query());
        }
        else if (mode < 21 || mode == 27)
        {
            auto a = b.emitBlock();
            auto other = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(entry);
            IRInst* cases[] = {one, a, two, mode == 18 ? a : mode == 19 ? end : other};
            b.emitSwitch(p, end, mode == 20 ? end : other, 4, cases);
            b.setInsertInto(a);
            query();
            b.emitBranch(end);
            b.setInsertInto(other);
            query();
            b.emitBranch(end);
            b.setInsertInto(end);
            b.emitReturn(query());
        }
        else
        {
            auto header = b.emitBlock();
            auto body = b.emitBlock();
            auto latch = b.emitBlock();
            auto end = b.emitBlock();
            b.setInsertInto(entry);
            b.emitLoop(header, end, mode == 23 ? header : latch, 1, &p);
            b.setInsertInto(header);
            IRInst* iter = b.emitParam(u);
            query();
            b.emitIfElse(cond, body, end, end);
            b.setInsertInto(body);
            auto val = query();
            if (mode == 22)
                b.emitReturn(val);
            else if (mode == 24)
                b.emitIfElse(cond, latch, end, latch);
            else
                b.emitBranch(latch);
            b.setInsertInto(latch);
            if (mode == 22)
                b.emitUnreachable();
            else
            {
                query();
                b.emitBranch(header, 1, &iter);
            }
            b.setInsertInto(end);
            if (mode == 25)
                b.emitReturn(p);
            else
                b.emitReturn(query());
        }
        if (mode >= 26)
            entry->getTerminator()->setOperand(0, nullptr);
        synthesizeActiveMask(m, nullptr);
        for (auto inst : m->getGlobalInsts())
            if (as<IRFunc>(inst))
                showFunction(inst, sources);
    }
    return 0;
}

static int exerciseUninitializedUses()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("uninitialized.slang"),
        "func\ntype\nkey\nstore\nload\nread\nreturn\n");
    auto start = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto loc = [&](int offset) { return SourceLoc::fromRaw(start.getRaw() + offset); };
    for (int mode = 0; mode < 78; mode++)
    {
        std::cout << "case " << mode << "\n" << std::flush;
        DiagnosticSink sink(&sources, nullptr);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        auto root = m->getModuleInst();
        b.setInsertInto(root);
        IRType* i = b.getIntType();
        IRType* flag = b.getBoolType();
        IRInst* zero = b.getIntValue(0);
        IRInst* yes = b.getBoolValue(true);
        IRInst* no = b.getBoolValue(false);
        auto record = b.createStructType();
        b.addNameHintDecoration(record, toSlice("Data"));
        auto a = b.createStructKey();
        b.addNameHintDecoration(a, toSlice("a"));
        auto d = b.createStructKey();
        b.addNameHintDecoration(d, toSlice("d"));
        if (mode != 8)
        {
            b.createStructField(
                record,
                a,
                mode == 9 ? static_cast<IRType*>(b.getPtrType(record)) : i);
            if (mode != 9)
            {
                auto field = b.createStructField(
                    record,
                    d,
                    mode == 39 ? static_cast<IRType*>(b.createStructType()) : i);
                if (mode == 77)
                    field->setOperand(0, nullptr);
            }
        }
        bool ctor = (mode >= 30 && mode < 40) || mode == 77;
        IRType* result = ctor ? static_cast<IRType*>(record) : i;
        IRType* param = b.getType(mode == 15 ? kIROp_BorrowInOutParamType : kIROp_OutParamType, i);
        bool hasOut = (mode >= 10 && mode < 20) || (mode >= 73 && mode <= 75);
        if (mode >= 73 && mode <= 75)
        {
            auto op = mode == 73   ? kIROp_VerticesType
                      : mode == 74 ? kIROp_IndicesType
                                   : kIROp_PrimitivesType;
            IRInst* meshArgs[] = {i, b.getIntValue(3)};
            param = b.getType(kIROp_OutParamType, b.getType(op, 2, meshArgs));
        }
        if (mode == 66)
        {
            auto gen = b.emitGeneric();
            b.setInsertInto(gen);
            b.emitBlock();
        }
        auto f = b.createFunc();
        f->setFullType(b.getFuncType(hasOut ? 1 : 0, &param, result));
        f->sourceLoc = loc(0);
        if (mode == 66)
            b.emitReturn(f);
        b.setInsertInto(f);
        auto entry = b.emitBlock();
        IRGlobalVar* global = nullptr;
        IRVar* resource = nullptr;
        List<GeneratedResourceLocalUseEffect> effects;
        auto read = [&](IRInst* ptr, int offset = 20)
        {
            auto v = b.emitLoad(ptr);
            v->sourceLoc = loc(offset);
            return v;
        };
        auto finish = [&](IRInst* value) { b.emitReturn(value)->sourceLoc = loc(30); };
        if (mode < 10)
        {
            if (mode == 6 || mode == 7)
            {
                auto v = b.emitLoadFromUninitializedMemory(i);
                if (mode == 7)
                    b.addNameHintDecoration(v, toSlice("temp"));
                auto add = b.emitAdd(i, v, v);
                add->sourceLoc = loc(25);
                finish(add);
            }
            else
            {
                auto v = b.emitVar(mode >= 8 ? static_cast<IRType*>(record) : i);
                if (mode != 0)
                    b.addNameHintDecoration(v, toSlice("local"));
                if (mode == 2)
                    b.emitStore(v, zero);
                if (mode != 5)
                    read(v);
                if (mode == 3)
                    b.emitStore(v, zero);
                if (mode == 3 || mode == 4)
                    read(v, 25);
                finish(zero);
            }
        }
        else if (hasOut)
        {
            auto p = b.emitParam(param);
            if (mode != 10)
                b.addNameHintDecoration(p, toSlice("outputValue"));
            if (mode == 13)
                b.emitStore(p, zero);

            if (mode == 16)
                b.addDecoration(
                    f,
                    kIROp_IntrinsicOpDecoration,
                    b.getIntValue((IRIntegerValue)kIROp_Unmodified));
            if (mode >= 17 && mode <= 19)
            {
                b.setInsertInto(root);
                auto callee = b.createFunc();
                IRType* formal = b.getType(
                    mode == 17   ? kIROp_OutParamType
                    : mode == 18 ? kIROp_RefParamType
                                 : kIROp_BorrowInParamType,
                    i);
                callee->setFullType(b.getFuncType(1, &formal, i));
                b.setInsertInto(entry);
                IRInst* args[] = {p};
                b.emitCallInst(i, callee, 1, args)->sourceLoc = loc(14);
            }
            if (mode != 11 && mode < 73)
                read(p);
            if (mode == 12)
                b.emitStore(p, zero);
            if (mode == 14)
                b.emitGenericAsm(toSlice("code"));
            else
                finish(zero);
        }
        else if (mode < 30)
        {
            b.setInsertInto(root);
            global = b.createGlobalVar(i);
            b.addNameHintDecoration(global, toSlice("sharedValue"));
            if (mode == 21 || mode == 22)
                b.addDecoration(global, kIROp_FileOrNamespaceScopeMutableVarDecoration);
            if (mode == 23)
                b.addDecoration(global, kIROp_GlobalInputDecoration);
            if (mode == 24)
                b.addDecoration(global, kIROp_VulkanHitAttributesDecoration);
            if (mode == 25)
                b.addDecoration(
                    global,
                    kIROp_SemanticDecoration,
                    b.getStringValue(toSlice("TEXCOORD")),
                    zero);
            if (mode >= 26 && mode <= 28)
                b.addDecoration(
                    global,
                    kIROp_ExternCppDecoration,
                    b.getStringValue(toSlice("external")));
            if (mode == 27)
                b.addDecoration(global, kIROp_PublicDecoration);
            if (mode == 28)
                b.addDecoration(global, kIROp_HLSLExportDecoration);
            if (mode == 29)
            {
                b.setInsertInto(global);
                b.emitBlock();
                b.emitReturn(zero);
            }
            b.setInsertInto(entry);
            read(global);
            if (mode == 22)
                b.emitStore(global, zero);
            finish(zero);
        }
        else if (ctor)
        {
            bool synthesized = mode >= 34 && mode <= 38;
            b.addConstructorDecoration(f, synthesized);
            if (mode == 35 || mode == 37)
                record->sourceLoc = loc(5);
            if (mode == 35 || mode == 38)
                d->sourceLoc = loc(10);
            auto v = b.emitVar(record);
            if (mode != 30)
                b.emitStore(b.emitFieldAddress(v, a), zero);
            if (mode == 32)
                b.emitStore(b.emitFieldAddress(v, d), zero);
            if (mode == 33)
                b.emitStore(v, b.getPoison(record));
            finish(read(v));
            if (synthesized && mode != 34)
            {
                b.setInsertInto(root);
                auto caller = b.createFunc();
                caller->setFullType(b.getFuncType(0, nullptr, record));
                b.setInsertInto(caller);
                b.emitBlock();
                b.emitReturn(b.emitCallInst(record, f, 0, nullptr));
            }
        }
        else if (mode == 76)
        {
            resource = b.emitVar(i);
            auto value = read(resource);
            effects.add(
                GeneratedResourceLocalUseEffect{value->getOperandUse(0), true, false, false});
            resource->setFullType(b.getType(kIROp_PtrType, (IRInst*)nullptr));
            finish(value);
        }
        else if (mode >= 66)
        {
            auto v = b.emitVar(i);
            b.addNameHintDecoration(v, toSlice("object"));
            if (mode == 67 || mode == 68)
            {
                if (mode == 68)
                    read(v, 14);
                auto assembly = b.emitSPIRVAsm(i);
                b.setInsertInto(assembly);
                b.emitSPIRVAsmOperandInst(v);
                b.setInsertInto(entry);
            }
            else if (mode == 69)
            {
                auto undef = b.emitLoadFromUninitializedMemory(i);
                b.emitStore(v, undef)->sourceLoc = loc(14);
            }
            else if (mode == 70)
            {
                auto dst = b.emitVar(v->getFullType());
                b.emitStore(dst, v);
            }
            else if (mode >= 71)
            {
                resource = v;
                b.setInsertInto(root);
                auto f2 = b.createFunc();
                IRType* types[] = {v->getFullType(), v->getFullType()};
                f2->setFullType(b.getFuncType(2, types, i));
                b.setInsertInto(entry);
                IRInst* args[] = {v, v};
                auto call = b.emitCallInst(i, f2, 2, args);
                call->sourceLoc = loc(14);
                effects.add(
                    GeneratedResourceLocalUseEffect{call->getOperandUse(1), true, true, false});
                effects.add(
                    GeneratedResourceLocalUseEffect{
                        call->getOperandUse(2),
                        true,
                        true,
                        mode == 72});
            }
            auto value = read(v);
            if (resource)
                effects.add(
                    GeneratedResourceLocalUseEffect{value->getOperandUse(0), true, false, false});
            finish(value);
        }
        else
        {
            auto v = b.emitVar(i);
            if (mode != 59)
                b.addNameHintDecoration(v, toSlice("value"));
            auto effect = [&](IRInst* inst, bool reads, bool writes, bool stops)
            {
                effects.add(
                    GeneratedResourceLocalUseEffect{inst->getOperandUse(0), reads, writes, stops});
            };
            if (mode >= 50 && mode < 60)
                resource = v;
            if (mode == 49 || mode == 58 || mode == 59)
            {
                auto head = b.emitBlock();
                auto body = b.emitBlock();
                auto end = b.emitBlock();
                b.setInsertInto(entry);
                b.emitLoop(head, end, body);
                b.setInsertInto(head);
                b.emitIfElse(yes, body, end, end);
                b.setInsertInto(body);
                effect(b.emitStore(v, zero), false, mode == 59, mode != 59);
                b.emitBranch(head);
                b.setInsertInto(end);
                auto value = read(v);
                effect(value, true, false, false);
                finish(value);
            }
            else if (mode >= 50 && mode <= 55)
            {
                if (mode == 53)
                    effect(read(v, 14), true, false, false);
                if (mode != 50)
                    effect(
                        b.emitStore(v, zero),
                        mode == 54,
                        mode == 51 || mode == 55,
                        mode != 51 && mode != 55);
                auto value = read(v);
                effect(value, true, false, false);
                if (mode == 55)
                    effect(read(v, 25), true, true, true);
                finish(value);
            }
            else
            {
                IRInst* cond = yes;
                IRFunc* broadcast = nullptr;
                if (mode >= 60)
                {
                    b.setInsertInto(root);
                    auto elect = b.createFunc();
                    elect->setFullType(b.getFuncType(0, nullptr, flag));
                    b.addKnownBuiltinDecoration(elect, KnownBuiltinDeclName::WaveIsFirstLane);
                    broadcast = b.createFunc();
                    broadcast->setFullType(b.getFuncType(1, &i, i));
                    b.addKnownBuiltinDecoration(broadcast, KnownBuiltinDeclName::WaveReadLaneFirst);
                    b.setInsertInto(entry);
                    cond = b.emitCallInst(flag, elect, 0, nullptr);
                }
                auto left = b.emitBlock();
                auto right = b.emitBlock();
                auto join = b.emitBlock();
                b.setInsertInto(entry);
                b.emitIfElse(cond, left, right, join);
                bool phi = mode == 43 || mode == 44;
                bool test = mode >= 45 && mode <= 48;
                b.setInsertInto(left);
                if (mode != 42 && !phi && mode != 63 && mode != 65)
                    effect(b.emitStore(v, zero), false, true, mode != 57);
                IRInst* lhs = phi ? static_cast<IRInst*>(v) : yes;
                b.emitBranch(join, phi || test ? 1 : 0, &lhs);
                b.setInsertInto(right);
                if (mode == 41 || mode == 56 || mode == 65)
                    effect(b.emitStore(v, zero), false, false, true);
                IRInst* rhs = mode == 45 || mode == 47 ? no : yes;
                if (phi)
                {
                    rhs = v;
                    if (mode == 44)
                    {
                        auto other = b.emitVar(i);
                        b.emitStore(other, zero);
                        rhs = other;
                    }
                }
                b.emitBranch(join, phi || test ? 1 : 0, &rhs);
                b.setInsertInto(join);
                IRInst* ptr = v;
                if (phi)
                    ptr = b.emitParam(v->getFullType());
                if (test)
                {
                    auto p = b.emitParam(flag);
                    auto t = b.emitBlock();
                    auto n = b.emitBlock();
                    auto end = b.emitBlock();
                    b.setInsertInto(join);
                    b.emitIfElse(p, t, n, end);
                    b.setInsertInto(t);
                    if (mode <= 46)
                        read(v);
                    b.emitBranch(end);
                    b.setInsertInto(n);
                    if (mode >= 47)
                        read(v);
                    b.emitBranch(end);
                    b.setInsertInto(end);
                    finish(zero);
                }
                else
                {
                    auto value = read(ptr);
                    effect(value, true, false, false);
                    if (mode == 61)
                        b.emitAdd(i, value, zero);
                    if (mode == 64)
                    {
                        IRInst* args[] = {value};
                        b.emitIntrinsicInst(flag, kIROp_IsInt, 1, args);
                    }
                    if (broadcast && mode != 62)
                        value = b.emitCallInst(i, broadcast, 1, &value);
                    finish(value);
                }
            }
        }
        if (resource)
            checkForUsingUninitializedGeneratedResourceLocal(
                f,
                resource,
                effects.getArrayView(),
                &sink);
        else
            checkForUsingUninitializedValues(m, &sink);
        std::cout
            << sink.getErrorCount() << " "
            << (global &&
                global->findDecoration<IRUninitializedGlobalCheckFoundPossibleWriteDecoration>() !=
                    nullptr)
            << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    }
    return 0;
}

static int exerciseResourceGlobals()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("resource.slang"),
        "global\nentry\nhelper\ncall\nread\nwrite\n");
    auto start = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto loc = [&](int offset) { return SourceLoc::fromRaw(start.getRaw() + offset); };
    for (int mode = 0; mode < 73; mode++)
        for (int check = 0; check < 2; check++)
        {
            std::cout << "case " << mode << " " << check << "\n" << std::flush;
            DiagnosticSink sink(&sources, nullptr);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* i = b.getIntType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            auto truth = b.getBoolValue(true);
            IRType* s = mode == 0 ? i : b.getType(kIROp_SamplerStateType);
            bool array = mode >= 44 && mode <= 48;
            IRType* ty = array ? static_cast<IRType*>(b.getArrayType(s, b.getIntValue(2))) : s;
            auto input = b.createGlobalParam(ty);
            b.addNameHintDecoration(input, toSlice("input"));
            auto object = b.createGlobalParam(s);
            b.addNameHintDecoration(object, toSlice("element"));
            auto makeGlobal = [&](UnownedStringSlice name)
            {
                auto g = b.createGlobalVar(ty);
                g->sourceLoc = loc(0);
                b.addNameHintDecoration(g, name);
                if (mode != 1)
                    b.addDecoration(g, kIROp_FileOrNamespaceScopeMutableVarDecoration);
                return g;
            };
            auto g = makeGlobal(toSlice("state"));
            IRGlobalVar* second = nullptr;
            if (mode == 20 || mode == 21 || mode == 59 || mode == 65)
                second = makeGlobal(toSlice("more"));
            if (mode == 6 || mode == 21 || mode == 60)
                b.addDecoration(g, kIROp_UninitializedGlobalCheckFoundPossibleWriteDecoration);
            auto sig = b.getFuncType(0, nullptr, i);
            auto main = b.createFunc();
            main->setFullType(sig);
            main->sourceLoc = loc(7);
            b.addNameHintDecoration(main, toSlice("main"));
            if (mode == 9 || mode == 67)
                b.addDecoration(main, kIROp_CudaKernelDecoration);
            else
            {
                auto name = b.getStringValue(toSlice("main"));
                b.addDecoration(
                    main,
                    kIROp_EntryPointDecoration,
                    b.getIntValue((IRIntegerValue)Stage::Compute),
                    name,
                    name);
            }
            b.setInsertInto(main);
            auto entry = b.emitBlock();
            auto read = [&](IRInst* p)
            {
                auto v = b.emitLoad(p);
                v->sourceLoc = loc(25);
                return v;
            };
            auto write = [&](IRInst* p, IRInst* v)
            {
                auto st = b.emitStore(p, v);
                st->sourceLoc = loc(30);
            };
            auto call = [&](IRFunc* f, IRInst* arg = nullptr)
            {
                auto c = b.emitCallInst(i, f, arg ? 1 : 0, &arg);
                c->sourceLoc = loc(20);
                b.addNameHintDecoration(c, toSlice("invoke"));
                return c;
            };
            IRInst* result = zero;
            if (mode >= 70)
            {
                IRInst* address = b.emitBitCast(b.getPtrType(i), g);
                IRInst* args[] = {address, one};
                if (mode == 70)
                    b.emitAtomicStore(address, one, zero)->sourceLoc = loc(30);
                result = b.emitIntrinsicInst(
                    i,
                    mode == 72 ? kIROp_AtomicAdd : kIROp_AtomicLoad,
                    mode == 72 ? 2 : 1,
                    args);
                result->sourceLoc = loc(25);
            }
            else if (mode == 66 || mode == 67 || mode == 69)
            {
                read(g);
                b.setInsertInto(root);
                auto launcher = b.createFunc();
                launcher->setFullType(sig);
                b.setInsertInto(launcher);
                b.emitBlock();
                if (mode == 67)
                    b.emitCudaKernelLaunch(main, one, one, zero, nullptr);
                else
                {
                    IRInst* extra = main;
                    b.emitDispatchKernelInst(i, main, one, one, mode == 69 ? 1 : 0, &extra);
                }
                b.emitReturn(zero);
                b.setInsertInto(entry);
            }
            else if (mode < 10)
            {
                if (mode == 5)
                    read(g);
                if ((mode >= 3 && mode <= 5) || mode == 9)
                    write(g, input);
                if (mode == 7)
                {
                    IRInst* arg = g;
                    b.emitIntrinsicInst(b.getBoolType(), kIROp_IsInt, 1, &arg);
                }
                else if (mode != 3 && mode != 8)
                    read(g);
            }
            else if (
                (mode >= 10 && mode <= 23) || (mode >= 30 && mode <= 33) || mode == 65 ||
                mode == 68)
            {
                b.setInsertInto(root);
                auto f = b.createFunc();
                f->setFullType(sig);
                f->sourceLoc = loc(13);
                b.addNameHintDecoration(f, toSlice("helper"));
                if (mode == 68)
                {
                    auto src =
                        b.emitDebugSource(toSlice("resource.slang"), toSlice("helper"), false);
                    auto scope = b.emitDebugFunction(
                        b.getStringValue(toSlice("helper")),
                        one,
                        zero,
                        src,
                        sig);
                    b.addDecoration(f, kIROp_DebugFuncDecoration, scope);
                }
                if (mode == 30 || mode == 33)
                    b.addDecoration(f, kIROp_KeepAliveDecoration);
                if (mode == 31 || mode == 33)
                    b.addTargetIntrinsicDecoration(f, CapabilitySet(), toSlice("native"));
                b.setInsertInto(f);
                auto body = b.emitBlock();
                if (mode == 12 || mode == 23)
                    read(g);
                if (mode == 14 || mode == 15 || mode == 16 || mode == 17 || mode == 65)
                {
                    auto a = b.emitBlock();
                    auto other = b.emitBlock();
                    auto end = b.emitBlock();
                    b.setInsertInto(body);
                    b.emitIfElse(truth, a, other, end);
                    b.setInsertInto(a);
                    write(g, input);
                    b.emitBranch(end);
                    b.setInsertInto(other);
                    if (mode == 15)
                        write(g, input);
                    if (mode == 16)
                        b.emitUnreachable();
                    else
                        b.emitBranch(end);
                    b.setInsertInto(end);
                    if (mode == 17)
                        read(g);
                }
                else if (mode == 22)
                {
                    IRInst* arg = g;
                    b.emitIntrinsicInst(b.getBoolType(), kIROp_IsInt, 1, &arg);
                }
                else
                {
                    if (mode == 11 || mode == 12 || mode == 13 || mode == 18 || mode == 20 ||
                        mode == 23)
                        write(g, input);
                    if (mode != 11 && mode != 18 && mode != 20)
                        read(g);
                    if (mode == 23)
                        call(f);
                }
                if (second)
                {
                    read(second);
                    if (mode != 20)
                        write(second, input);
                }
                if (mode == 32)
                    b.emitGenericAsm(toSlice("native"));
                else
                    b.emitReturn(zero);
                if (mode == 18 || mode == 19 || mode == 65)
                {
                    b.setInsertInto(root);
                    auto mid = b.createFunc();
                    mid->setFullType(sig);
                    b.setInsertInto(mid);
                    b.emitBlock();
                    if (mode == 19)
                        write(g, input);
                    b.emitReturn(call(f));
                    f = mid;
                }
                b.setInsertInto(entry);
                result = call(f);
                if (mode == 21)
                    result = b.emitAdd(i, result, call(f));
                if (mode == 11 || mode == 14 || mode == 15 || mode == 16 || mode == 18 ||
                    mode == 20 || mode == 65)
                    read(g);
            }
            else if (mode < 37)
            {
                if (mode == 24 || mode == 29)
                    b.addDecoration(g, kIROp_PublicDecoration);
                if (mode == 25)
                    b.addDecoration(g, kIROp_KeepAliveDecoration);
                if (mode == 26 || mode == 29)
                {
                    b.setInsertInto(root);
                    read(g);
                    b.setInsertInto(entry);
                }
                if (mode == 27 || mode == 29)
                    b.addDependsOnDecoration(main, g);
                if (mode == 28)
                {
                    auto decor = g->findDecoration<IRNameHintDecoration>();
                    b.addDependsOnDecoration(main, decor);
                }
                if (mode == 34)
                    b.addDecoration(main, kIROp_PatchConstantFuncDecoration, main);
                if (mode == 35)
                    b.addTargetIntrinsicDecoration(main, CapabilitySet(), toSlice("native"));
                if (mode == 36)
                    b.addDecoration(main, kIROp_DispatchFuncDecoration, main);
                read(g);
            }
            else if (mode < 44)
            {
                IRInst* address = g;
                if (mode == 37 || mode == 38)
                    address = b.emitGetOffsetPtr(g, mode == 37 ? zero : one);
                if (mode == 39)
                    address = b.emitBitCast(g->getFullType(), g);
                if (mode == 40)
                    address = b.emitBitCast(b.getPtrType(i), g);
                if (mode == 41)
                {
                    IRInst* arg = g;
                    address = b.emitIntrinsicInst(g->getFullType(), kIROp_OutImplicitCast, 1, &arg);
                }
                if (mode == 42)
                {
                    auto dst = b.emitVar(g->getFullType());
                    write(dst, g);
                }
                if (mode == 43)
                {
                    IRInst* arg = g;
                    address =
                        b.emitIntrinsicInst(g->getFullType(), kIROp_InOutImplicitCast, 1, &arg);
                }
                if (address != g)
                    address->sourceLoc = loc(13);
                read(address);
                if (mode == 41 || mode == 43)
                    write(address, input);
            }
            else if (array)
            {
                if (mode == 45)
                    write(g, input);
                auto part = b.emitElementAddress(g, zero);
                if (mode != 47)
                    write(part, object);
                if (mode == 48)
                    write(g, input);
                if (mode != 46)
                    read(part);
            }
            else if (mode <= 60)
            {
                b.setInsertInto(root);
                auto op = mode == 49                 ? kIROp_OutParamType
                          : mode == 50 || mode == 59 ? kIROp_BorrowInOutParamType
                          : mode == 51               ? kIROp_RefParamType
                          : mode == 56               ? kIROp_PtrType
                          : mode == 58               ? kIROp_ByValueBorrowInParamType
                                                     : kIROp_BorrowInParamType;
                IRType* param = b.getType(op, s);
                auto f = b.createFunc();
                f->setFullType(b.getFuncType(1, &param, i));
                f->sourceLoc = loc(13);
                b.addNameHintDecoration(f, toSlice("touch"));
                if (mode == 57)
                    b.addTargetIntrinsicDecoration(f, CapabilitySet(), toSlice("native"));
                if (mode != 55)
                {
                    b.setInsertInto(f);
                    b.emitBlock();
                    auto p = b.emitParam(param);
                    if (mode != 49)
                        read(p);
                    if (mode == 49 || mode == 50 || mode == 51 || mode == 54)
                        write(p, input);
                    if (mode == 53 || mode == 54 || mode == 60)
                        read(g);
                    if (mode == 59)
                        write(second, input);
                    if (mode == 56)
                    {
                        auto dst = b.emitVar(param);
                        write(dst, p);
                    }
                    b.emitReturn(zero);
                }
                b.setInsertInto(entry);
                result = call(f, g);
                read(g);
            }
            else
            {
                if (mode == 61)
                    b.addDependsOnDecoration(g, g);
                if (mode == 62)
                {
                    b.addDecoration(g, kIROp_ExternCDecoration);
                    read(g);
                }
                if (mode == 63)
                {
                    auto left = b.emitBlock();
                    auto right = b.emitBlock();
                    auto end = b.emitBlock();
                    b.setInsertInto(entry);
                    b.emitIfElse(truth, left, right, end);
                    b.setInsertInto(left);
                    write(g, input);
                    b.emitBranch(end);
                    b.setInsertInto(right);
                    b.emitBranch(end);
                    b.setInsertInto(end);
                    read(g);
                }
                if (mode == 64)
                {
                    auto p = b.emitGetOffsetPtr(g, zero);
                    write(p, input);
                    read(g);
                }
            }
            b.emitReturn(result);
            legalizeResourceGlobalVars(m, CapabilitySet(), check != 0, &sink);
            std::cout << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            for (auto inst : m->getGlobalInsts())
                if (as<IRFunc>(inst) || as<IRGlobalVar>(inst) || as<IRLoad>(inst) ||
                    as<IRDebugFunction>(inst))
                    showFunction(inst, sources);
        }
    return 0;
}

static int exerciseByteAddress()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("buffer.slang"),
        "offset\nstore\n");
    auto start = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (int policy = 0; policy < 6; policy++)
        for (int mode = 0; mode < (policy == 3 ? 61 : 30); mode++)
        {
            std::cout << "case " << policy << " " << mode << "\n" << std::flush;
            auto format = mode == 47                  ? CodeGenTarget::CUDASource
                          : policy == 2               ? CodeGenTarget::WGSL
                          : policy == 4 || mode == 48 ? CodeGenTarget::HostLLVMIR
                                                      : CodeGenTarget::SPIRV;
            TargetRequest request(linkage, format);
            request.getOptionSet().set(CompilerOptionName::VulkanUseGLLayout, policy == 5);
            if (mode == 55 || mode == 56)
                request.setTargetCaps(CapabilitySet(Slang::CapabilityName::spvBindlessTextureNV));
            TargetProgram target(program, &request);
            DiagnosticSink sink(&sources, nullptr);
            ByteAddressBufferLegalizationOptions opt;
            opt.scalarizeVectorLoadStore = policy == 1 || policy == 2;
            opt.useBitCastFromUInt = policy == 1 || policy == 2;
            opt.translateToStructuredBufferOps =
                (policy == 3 && mode != 46 && mode != 51 && mode != 52) || policy == 5;
            opt.lowerBasicTypeOps = policy == 1 || policy == 2;
            opt.loadHalfFrom32BitWords = policy == 2;
            opt.minimumStoreScalarSize = policy == 2 ? 4 : 0;
            opt.treatGetEquivalentStructuredBufferAsGetThis = mode == 45;
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* u = b.getUIntType();
            IRType* f = b.getFloatType();
            IRType* h = b.getType(kIROp_HalfType);
            IRType* ty = f;
            auto two = b.getIntValue(2);
            auto three = b.getIntValue(3);
            switch (mode)
            {
            case 0:
                ty = u;
                break;
            case 1:
                ty = b.getIntType();
                break;
            case 2:
                ty = b.getType(kIROp_Int8Type);
                break;
            case 3:
                ty = b.getType(kIROp_UInt16Type);
                break;
            case 4:
                ty = h;
                break;
            case 5:
                ty = b.getType(kIROp_BoolType);
                break;
            case 6:
                ty = b.getType(kIROp_Int64Type);
                break;
            case 7:
            case 8:
                ty = b.getType(kIROp_DoubleType);
                break;
            case 9:
                ty = b.getType(kIROp_RawPointerType);
                break;
            case 10:
            case 11:
            case 12:
            case 13:
                ty = b.getVectorType(f, mode - 8);
                break;
            case 14:
                ty = b.getVectorType(b.getBoolType(), 3);
                break;
            case 15:
                ty = b.getVectorType(h, 3);
                break;
            case 16:
            case 17:
                ty = b.getArrayType(f, three);
                break;
            case 18:
            case 19:
            case 20:
                {
                    IRInst* shape[] = {
                        mode == 20 ? h : f,
                        three,
                        two,
                        b.getIntValue(
                            mode == 18 ? SLANG_MATRIX_LAYOUT_ROW_MAJOR
                                       : SLANG_MATRIX_LAYOUT_COLUMN_MAJOR)};
                    ty = b.getType(kIROp_MatrixType, 4, shape);
                    break;
                }
            case 21:
            case 22:
                {
                    auto s = b.createStructType();
                    b.createStructField(s, b.createStructKey(), u);
                    b.createStructField(s, b.createStructKey(), b.getVectorType(f, 3));
                    b.createStructField(
                        s,
                        b.createStructKey(),
                        b.getArrayType(mode == 21 ? h : f, two));
                    ty = s;
                    break;
                }
            case 23:
            case 24:
                ty = b.getVectorType(f, 4);
                break;
            case 28:
                ty = b.getType(kIROp_UInt64Type);
                break;
            case 29:
                ty = b.getType(kIROp_PtrType, u);
                break;
            case 30:
            case 55:
            case 56:
                ty = b.getType(
                    kIROp_DescriptorHandleType,
                    b.getType(
                        mode == 56 ? kIROp_HLSLByteAddressBufferType : kIROp_SamplerStateType));
                break;
            }
            auto raw = b.getType(
                mode == 31   ? kIROp_HLSLByteAddressBufferType
                : mode == 32 ? kIROp_HLSLRasterizerOrderedByteAddressBufferType
                : mode == 33 ? kIROp_HLSLUnsizedByteAddressBufferType
                : mode == 34 || mode == 47 || mode == 48 ? kIROp_HLSLUnsizedRWByteAddressBufferType
                                                         : kIROp_HLSLRWByteAddressBufferType);
            IRType* container = raw;
            if (mode == 53 || mode == 54)
                container = b.getArrayTypeBase(kIROp_UnsizedArrayType, raw, nullptr);
            if (mode == 35 || mode == 36 || mode == 52 || mode == 41)
                container = b.getArrayType(raw, two);
            if (mode == 36 || mode == 52)
                container = b.getArrayType(container, three);
            IRInst* viewArgs[] = {f, b.getType(kIROp_DefaultBufferLayoutType)};
            auto view = b.getType(
                mode == 47 || mode == 48 ? kIROp_HLSLUnsizedRWStructuredBufferType
                                         : kIROp_HLSLRWStructuredBufferType,
                2,
                viewArgs);
            if (mode == 49)
                container = view;
            auto global = b.createGlobalParam(container);
            b.addNameHintDecoration(global, toSlice("buffer"));
            if (mode == 40 || mode == 41)
            {
                b.addDecoration(global, kIROp_MemoryQualifierSetDecoration, b.getIntValue(1));
                b.addDecoration(global, kIROp_KeepAliveDecoration);
                b.addExportDecoration(global, toSlice("exported"));
            }
            IRInst* retained = nullptr;
            IRInst* edge = nullptr;
            if (mode == 59 || mode == 60)
            {
                if (mode == 59)
                    retained = b.addDecoration(global, kIROp_KeepAliveDecoration);
                else
                    retained = global->findDecoration<IRNameHintDecoration>();
                edge = b.addDecoration(b.createGlobalVar(u), kIROp_DependsOnDecoration, retained);
            }
            auto func = b.createFunc();
            IRType* formal = (mode == 42 || mode == 46) ? raw : u;
            func->setFullType(b.getFuncType(1, &formal, b.getVoidType()));
            b.setInsertInto(func);
            b.emitBlock();
            auto param = b.emitParam(formal);
            IRInst* buf = global;
            if (mode == 35 || mode == 36 || mode == 52)
                buf = b.emitElementExtract(buf, b.getIntValue(1));
            if (mode == 53)
                buf = b.emitElementExtract(raw, buf, b.getIntValue(1));
            if (mode == 36 || mode == 52)
                buf = b.emitElementExtract(buf, b.getIntValue(1));
            if (mode == 37)
            {
                IRInst* arg = param;
                buf = b.emitIntrinsicInst(raw, kIROp_CastDynamicResource, 1, &arg);
            }
            if (mode == 38 || mode == 57 || mode == 58)
                buf = b.emitLoadDescriptorFromHeap(
                    raw,
                    mode == 57 ? nullptr : global,
                    mode == 58 ? nullptr : param);
            if (mode == 39)
            {
                IRInst* arg = param;
                buf = b.emitIntrinsicInst(raw, kIROp_LoadResourceDescriptorFromHeap, 1, &arg);
            }
            if (mode == 42 || mode == 46)
                buf = param;
            if (mode == 43)
                buf = b.emitIntrinsicInst(
                    b.getType(kIROp_HLSLUnsizedRWByteAddressBufferType),
                    kIROp_SizedBufferToUnsizedBuffer,
                    1,
                    &buf);
            if ((mode >= 44 && mode <= 49) || mode == 51 || mode == 52)
                buf = b.emitIntrinsicInst(view, kIROp_GetEquivalentStructuredBuffer, 1, &buf);
            if (mode != 41 && mode != 54)
            {
                IRInst* offset =
                    mode == 8 || mode == 23 || mode == 24
                        ? static_cast<IRInst*>(param)
                        : b.getIntValue(
                              u,
                              mode == 2                                             ? 1
                              : mode == 4                                           ? 2
                              : mode == 7 || mode == 12 || mode == 16 || mode == 28 ? 0
                                                                                    : 4);
                auto alignment = b.getIntValue(
                    u,
                    mode == 24   ? 16
                    : mode == 25 ? 3
                    : mode == 26 ? 2
                    : mode == 27 ? 8
                                 : 0);
                offset->sourceLoc = start;
                IRInst* args[] = {buf, offset, alignment};
                auto val = b.emitIntrinsicInst(ty, kIROp_ByteAddressBufferLoad, 3, args);
                if (mode != 31 && mode != 33)
                {
                    auto store = b.emitByteAddressBufferStore(buf, offset, alignment, val);
                    store->sourceLoc = SourceLoc::fromRaw(start.getRaw() + 7);
                }
                if (mode == 40 || mode == 50)
                    b.emitIntrinsicInst(u, kIROp_ByteAddressBufferLoad, 3, args);
            }
            b.emitReturn();
            legalizeByteAddressBufferOps(m, session, &target, &sink, opt);
            if (edge)
                std::cout << (edge->getOperand(0) == retained) << "\n";
            std::cout << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            for (auto inst : m->getGlobalInsts())
                if (as<IRFunc>(inst) || as<IRGlobalParam>(inst) || as<IRStructType>(inst))
                    showFunction(inst, sources);
        }
    return 0;
}

static int exerciseBufferElements()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    using P = BufferElementTypeLoweringPolicyKind;
    for (auto policy :
         {P::Default,
          P::KhronosTarget,
          P::MetalParameterBlock,
          P::MetalPointerLowering,
          P::WGSL,
          P::LLVM,
          P::Metal})
        for (int mode = 0; mode < 52; mode++)
        {
            std::cout << "case " << int(policy) << " " << mode << "\n" << std::flush;
            auto format = mode == 46 || mode == 47 ? CodeGenTarget::ShaderObjectCode
                          : policy == P::Default   ? CodeGenTarget::HLSL
                          : policy == P::KhronosTarget
                              ? (mode == 38 ? CodeGenTarget::GLSL : CodeGenTarget::SPIRV)
                          : policy == P::WGSL ? CodeGenTarget::WGSL
                          : policy == P::LLVM ? CodeGenTarget::HostLLVMIR
                                              : CodeGenTarget::Metal;
            TargetRequest request(linkage, format);
            if (mode == 46 || mode == 47)
            {
                request.getOptionSet().set(
                    CompilerOptionName::EmitCPUMethod,
                    int(mode == 46 ? SLANG_EMIT_CPU_VIA_LLVM : SLANG_EMIT_CPU_VIA_CPP));
                request.getOptionSet().set(CompilerOptionName::EmitCPUViaLLVM, mode == 47);
            }
            if (mode == 29)
                request.getOptionSet().set(CompilerOptionName::ForceDXLayout, true);
            if (mode == 30)
                request.getOptionSet().set(CompilerOptionName::GLSLForceScalarLayout, true);
            if (mode == 31)
                request.getOptionSet().set(CompilerOptionName::ForceCLayout, true);
            TargetProgram target(program, &request);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* u = b.getUIntType();
            IRType* f = b.getFloatType();
            IRType* flag = b.getBoolType();
            IRType* v = b.getVoidType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            auto three = b.getIntValue(3);
            bool col = mode != 6 && mode != 14 && mode != 16 && mode != 22;
            IRInst* dimensions[] = {
                mode == 8 || mode == 17 || mode == 34 ? flag : f,
                three,
                two,
                b.getIntValue(
                    col ? SLANG_MATRIX_LAYOUT_COLUMN_MAJOR : SLANG_MATRIX_LAYOUT_ROW_MAJOR)};
            auto matrix = b.getType(kIROp_MatrixType, 4, dimensions);
            auto vector = b.getVectorType(f, 3);
            IRType* element = matrix;
            IRStructKey* key = nullptr;
            switch (mode)
            {
            case 50:
            case 39:
                {
                    auto record = b.createStructType();
                    b.createStructField(record, b.createStructKey(), matrix);
                    key = b.createStructKey();
                    b.createStructField(
                        record,
                        key,
                        b.getArrayTypeBase(kIROp_UnsizedArrayType, f, nullptr));
                    element = record;
                    break;
                }
            case 40:
            case 41:
            case 42:
                element = b.getArrayType(b.getVectorType(f, mode == 40 ? 2 : 4), three);
                break;
            case 43:
            case 44:
                element = b.getArrayType(f, b.getIntValue(mode == 43 ? 32 : 33));
                break;
            case 45:
            case 0:
                element = u;
                break;
            case 1:
            case 32:
                element = flag;
                break;
            case 2:
                element = vector;
                break;
            case 3:
            case 12:
                element = b.getArrayType(f, three);
                break;
            case 4:
            case 13:
                element = b.getArrayType(matrix, two);
                break;
            case 5:
                element = b.getArrayType(flag, b.getIntValue(33));
                break;
            case 9:
            case 10:
            case 11:
            case 18:
            case 19:
            case 20:
            case 23:
            case 24:
            case 25:
            case 26:
            case 27:
            case 28:
            case 29:
            case 30:
            case 31:
            case 33:
            case 35:
            case 36:
            case 37:
            case 38:
            case 51:
            case 49:
            case 48:
                {
                    auto record = b.createStructType();
                    b.addNameHintDecoration(record, toSlice("Record"));
                    key = b.createStructKey();
                    b.addNameHintDecoration(key, toSlice("first"));
                    b.createStructField(
                        record,
                        key,
                        mode == 51   ? static_cast<IRType*>(b.getAttributedType(v, 0, nullptr))
                        : mode == 49 ? b.getType(kIROp_PtrType, (IRInst*)nullptr)
                        : mode == 48 ? v
                        : mode == 10 ? static_cast<IRType*>(vector)
                        : mode == 24 ? b.getType(kIROp_SamplerStateType)
                        : mode == 25 || mode == 26 ? b.getType(kIROp_PtrType, u)
                        : mode == 27 ? b.getType(kIROp_PtrType, b.getType(kIROp_PtrType, u))
                                     : flag);
                    b.createStructField(
                        record,
                        b.createStructKey(),
                        mode == 11   ? static_cast<IRType*>(b.getArrayType(f, two))
                        : mode == 33 ? static_cast<IRType*>(b.getVectorType(flag, 3))
                                     : matrix);
                    if (mode == 28)
                        b.addDecoration(record, kIROp_PhysicalTypeDecoration);
                    element = record;
                    break;
                }
            }
            auto layout = b.getType(
                mode == 20   ? kIROp_Std140BufferLayoutType
                : mode == 23 ? kIROp_DefaultPushConstantBufferLayoutType
                : mode == 33 ? kIROp_CBufferLayoutType
                : mode == 37 ? kIROp_ScalarBufferLayoutType
                             : kIROp_DefaultBufferLayoutType);
            bool ptr = mode == 21 || mode == 22 || mode == 26 || mode == 27 || mode == 34 ||
                       mode == 39 || mode == 50;
            bool uniform = mode == 3 || mode == 11 || mode == 23 || mode == 24 || mode == 29 ||
                           mode == 31 || (mode >= 40 && mode <= 44) || mode == 49;
            bool ssbo = mode == 30;
            auto space = mode == 21   ? AddressSpace::Input
                         : mode == 22 ? AddressSpace::Output
                                      : AddressSpace::UserPointer;
            IRInst* operands[] = {element, layout};
            IRType* buffer =
                ptr ? static_cast<IRType*>(
                          b.getPtrType(element, AccessQualifier::ReadWrite, space, layout))
                    : b.getType(
                          ssbo ? kIROp_GLSLShaderStorageBufferType
                          : uniform
                              ? (mode == 24 ? kIROp_ParameterBlockType : kIROp_ConstantBufferType)
                              : kIROp_HLSLRWStructuredBufferType,
                          2,
                          operands);
            std::cout << int(getTypeLayoutRuleNameForBuffer(&target, buffer)) << "\n";
            auto global = b.createGlobalParam(buffer);
            b.addNameHintDecoration(global, toSlice("input"));
            IRFunc* helper = nullptr;
            if (mode == 35 || mode == 36)
            {
                auto paramType = mode == 35 ? buffer : element;
                helper = b.createFunc();
                helper->setFullType(b.getFuncType(1, &paramType, v));
                b.addExportDecoration(helper, toSlice("helper"));
                b.setInsertInto(helper);
                b.emitBlock();
                auto p = b.emitParam(paramType);
                if (mode == 35)
                    b.emitRWStructuredBufferGetElementPtr(p, one);
                else
                    b.emitFieldExtract(p, key);
                b.emitReturn();
                b.setInsertInto(root);
            }
            auto func = b.createFunc();
            func->setFullType(b.getFuncType(0, nullptr, v));
            b.addNameHintDecoration(func, toSlice("main"));
            b.setInsertInto(func);
            b.emitBlock();
            if (mode == 45)
            {
                b.emitRWStructuredBufferGetElementPtr(
                    b.getType(kIROp_PtrType, (IRInst*)nullptr),
                    global,
                    one);
            }
            else if (mode == 35)
            {
                IRInst* arg = global;
                b.emitCallInst(v, helper, 1, &arg);
                b.emitCallInst(v, helper, 1, &arg);
            }
            else if (
                mode == 0 || mode == 1 || mode == 4 || mode == 5 || mode == 9 || mode == 19 ||
                mode == 32 || mode == 36)
            {
                IRInst* align = b.getIntValue(8);
                IRInst* args[] = {global, zero, b.getAttr(kIROp_AlignedAttr, 1, &align)};
                auto val = b.emitIntrinsicInst(
                    element,
                    mode == 19 ? kIROp_StructuredBufferLoad : kIROp_RWStructuredBufferLoad,
                    mode == 32 ? 3 : 2,
                    args);
                if (mode == 36)
                    b.emitCallInst(v, helper, 1, &val);
                else if (mode == 19)
                    b.emitFieldExtract(val, key);
                else
                {
                    IRInst* store[] = {global, one, val, args[2]};
                    b.emitIntrinsicInst(
                        v,
                        kIROp_RWStructuredBufferStore,
                        mode == 32 ? 4 : 3,
                        store);
                }
            }
            else if (!ssbo)
            {
                IRInst* addr = global;
                if (!ptr && !uniform)
                    addr = b.emitRWStructuredBufferGetElementPtr(global, one);
                if (mode == 39 || mode == 50)
                    addr = b.emitFieldAddress(addr, key);
                if (mode == 50)
                    addr = b.emitElementAddress(addr, (IRInst*)nullptr);
                if (mode == 39 || mode == 40 || mode == 42 || mode == 12 || mode == 13 ||
                    mode == 14 || mode == 15 || mode == 16 || mode == 17 || mode == 34)
                    addr = b.emitElementAddress(addr, one);
                if (mode == 16 || mode == 17 || mode == 34)
                    addr = b.emitElementAddress(addr, zero);
                if (mode == 18 || mode == 24 || mode == 25 || mode == 26 || mode == 27)
                    addr = b.emitFieldAddress(addr, key);
                auto value = b.emitLoad(addr);
                if (!uniform && mode != 21)
                    b.emitStore(addr, value);
            }
            b.emitReturn();
            BufferElementTypeLoweringOptions opt;
            opt.loweringPolicyKind = policy;
            lowerBufferElementTypeToStorageType(m, &target, opt);
            for (auto inst : m->getGlobalInsts())
                if (as<IRFunc>(inst) || as<IRGlobalParam>(inst) || as<IRStructType>(inst))
                    showFunction(inst, sources);
        }
    return 0;
}

static int exerciseCPUResources()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (auto format : {CodeGenTarget::CPPSource, CodeGenTarget::HostLLVMIR})
        for (int mode = 0; mode < 32; mode++)
        {
            std::cout << "case " << int(format) << " " << mode << "\n" << std::flush;
            TargetRequest request(linkage, format);
            TargetProgram target(program, &request);
            DiagnosticSink sink(&sources, nullptr);
            CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
            CodeGenContext context(&shared);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* u = b.getUIntType();
            IRType* f = b.getFloatType();
            IRType* v = b.getVoidType();
            auto zero = b.getIntValue(0);
            auto one = b.getIntValue(1);
            IRType* element = mode == 18 || mode == 21 ? static_cast<IRType*>(b.getVectorType(f, 3))
                              : mode == 22             ? b.getType(kIROp_BoolType)
                                                       : f;
            auto layout = b.getType(
                mode == 18 || mode == 21 ? kIROp_Std140BufferLayoutType
                                         : kIROp_DefaultBufferLayoutType);
            IRInst* args[] = {element, layout};
            bool raw = (mode >= 4 && mode < 8) || mode == 16 || mode == 17 ||
                       (mode >= 19 && mode <= 21) || mode == 23 || mode == 24 || mode == 29 ||
                       mode == 30;
            bool unsized = mode == 2 || mode == 3 || mode == 6 || mode == 7 || mode == 20;
            bool rw = mode == 1 || mode == 3 || mode == 5 || mode == 7 || mode == 15 ||
                      mode == 16 || mode == 23 || mode == 24;
            IRType* buffer = nullptr;
            switch (mode)
            {
            case 8:
            case 9:
                buffer = b.getType(
                    mode == 8 ? kIROp_ConstantBufferType : kIROp_ParameterBlockType,
                    2,
                    args);
                break;
            case 10:
                buffer = b.getType(kIROp_SamplerStateType);
                break;
            case 11:
                buffer = b.getType(kIROp_SamplerComparisonStateType);
                break;
            case 12:
                buffer = b.getType(kIROp_RaytracingAccelerationStructureType);
                break;
            case 13:
                buffer = b.getType(kIROp_RayQueryType, zero);
                break;
            case 14:
                {
                    IRInst* texture[] = {
                        f,
                        b.getType(kIROp_TextureShape2DType),
                        zero,
                        zero,
                        zero,
                        zero,
                        zero,
                        zero,
                        zero};
                    buffer = b.getType(kIROp_TextureType, 9, texture);
                    break;
                }
            case 25:
                buffer = b.getType(kIROp_HLSLRasterizerOrderedByteAddressBufferType);
                break;
            case 26:
                buffer = b.getType(kIROp_HLSLAppendStructuredBufferType, 2, args);
                break;
            case 27:
                buffer = b.getType(kIROp_HLSLConsumeStructuredBufferType, 2, args);
                break;
            default:
                if (raw)
                    buffer = b.getType(
                        unsized ? (rw ? kIROp_HLSLUnsizedRWByteAddressBufferType
                                      : kIROp_HLSLUnsizedByteAddressBufferType)
                                : (rw ? kIROp_HLSLRWByteAddressBufferType
                                      : kIROp_HLSLByteAddressBufferType));
                else
                    buffer = b.getType(
                        unsized ? (rw ? kIROp_HLSLUnsizedRWStructuredBufferType
                                      : kIROp_HLSLUnsizedStructuredBufferType)
                                : (rw ? kIROp_HLSLRWStructuredBufferType
                                      : kIROp_HLSLStructuredBufferType),
                        2,
                        args);
            }
            auto global = b.createGlobalParam(buffer);
            auto func = b.createFunc();
            func->setFullType(b.getFuncType(0, nullptr, v));
            b.setInsertInto(func);
            b.emitBlock();
            IRInst* buf = global;
            if (mode == 15 || mode == 16 || mode == 17)
            {
                auto dest = mode == 15 ? b.getType(kIROp_HLSLUnsizedRWStructuredBufferType, 2, args)
                                       : b.getType(
                                             rw ? kIROp_HLSLUnsizedRWByteAddressBufferType
                                                : kIROp_HLSLUnsizedByteAddressBufferType);
                buf = b.emitIntrinsicInst(dest, kIROp_SizedBufferToUnsizedBuffer, 1, &buf);
            }
            if (mode >= 19 && mode <= 21)
            {
                auto dest = b.getType(
                    unsized ? kIROp_HLSLUnsizedStructuredBufferType
                            : kIROp_HLSLStructuredBufferType,
                    2,
                    args);
                buf = b.emitIntrinsicInst(dest, kIROp_GetEquivalentStructuredBuffer, 1, &buf);
                raw = false;
            }
            if (mode < 8 || (mode >= 15 && mode <= 24) || mode >= 28)
            {
                if (raw)
                {
                    IRInst* ops[] = {buf, mode == 29 ? nullptr : one, zero};
                    auto val = b.emitIntrinsicInst(
                        mode == 30 ? nullptr : element,
                        kIROp_ByteAddressBufferLoad,
                        mode == 23 ? 2 : 3,
                        ops);
                    if (rw)
                    {
                        if (mode == 24)
                        {
                            IRInst* store[] = {buf, one, val};
                            b.emitIntrinsicInst(v, kIROp_ByteAddressBufferStore, 3, store);
                        }
                        else
                            b.emitByteAddressBufferStore(buf, one, zero, val);
                    }
                }
                else
                {
                    IRInst* ops[] = {buf, mode == 28 ? nullptr : one};
                    auto val = b.emitIntrinsicInst(
                        element,
                        rw ? kIROp_RWStructuredBufferLoad : kIROp_StructuredBufferLoad,
                        2,
                        ops);
                    if (rw)
                    {
                        IRInst* store[] = {buf, zero, val};
                        b.emitIntrinsicInst(v, kIROp_RWStructuredBufferStore, 3, store);
                        b.emitRWStructuredBufferGetElementPtr(buf, one);
                    }
                    if (!unsized && mode != 15)
                        b.emitIntrinsicInst(
                            mode == 31 ? nullptr : b.getVectorType(u, 2),
                            kIROp_StructuredBufferGetDimensions,
                            1,
                            &buf);
                }
            }
            else if (mode == 8 || mode == 9)
                b.emitLoad(buf);
            b.emitReturn();
            lowerCPUResourceTypes(m, &context);
            showFunction(root, sources);
        }
    return 0;
}

static int exerciseAppendConsume()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (auto format : {CodeGenTarget::SPIRV, CodeGenTarget::Metal, CodeGenTarget::WGSL})
        for (int append = 0; append < 2; append++)
            for (int mode = 0; mode < 13; mode++)
            {
                std::cout << "case " << int(format) << " " << append << " " << mode << "\n"
                          << std::flush;
                TargetRequest request(linkage, format);
                TargetProgram target(program, &request);
                DiagnosticSink sink(&sources, nullptr);
                auto m = IRModule::create(session);
                IRBuilder b(m);
                auto root = m->getModuleInst();
                b.setInsertInto(root);
                IRType* u = b.getUIntType();
                IRType* f = b.getFloatType();
                IRType* v = b.getVoidType();
                IRType* element = f;
                if (mode == 1 || mode == 4)
                    element = b.getVectorType(f, 3);
                if (mode == 2)
                    element = b.getArrayType(u, b.getIntValue(2));
                if (mode == 3)
                {
                    auto record = b.createStructType();
                    b.addNameHintDecoration(record, toSlice("Payload"));
                    b.createStructField(record, b.createStructKey(), f);
                    b.createStructField(record, b.createStructKey(), u);
                    element = record;
                }
                IRInst* args[] = {
                    element,
                    b.getType(
                        mode == 4 ? kIROp_Std140BufferLayoutType : kIROp_DefaultBufferLayoutType)};
                auto type = b.getType(
                    append ? kIROp_HLSLAppendStructuredBufferType
                           : kIROp_HLSLConsumeStructuredBufferType,
                    mode == 5 ? 1 : 2,
                    args);
                auto global = b.createGlobalParam(type);
                b.addNameHintDecoration(global, toSlice("buffer"));
                if (mode >= 6 && mode <= 9)
                {
                    using Kind = LayoutResourceKind;
                    auto plain = IRTypeLayout::Builder(&b).build();
                    IRVarLayout::Builder var(&b, plain);
                    auto binding = var.findOrAddResourceInfo(
                        mode == 9 ? Kind::ShaderResource : Kind::UnorderedAccess);
                    binding->offset = LayoutOffset(5);
                    binding->space = 2;
                    if (mode == 7)
                    {
                        auto slot = var.findOrAddResourceInfo(Kind::DescriptorTableSlot);
                        slot->offset = LayoutOffset(11);
                        slot->space = 7;
                    }
                    if (mode == 8)
                    {
                        var.setUserSemantic(String("TEXCOORD"), 3);
                        var.setStage(Stage::Vertex);
                    }
                    b.addLayoutDecoration(global, var.build());
                }
                if (mode == 10)
                    b.addLayoutDecoration(global, IRTypeLayout::Builder(&b).build());
                IRInst* second = mode == 11 ? b.createGlobalParam(type) : nullptr;
                auto func = b.createFunc();
                func->setFullType(b.getFuncType(1, &element, v));
                b.setInsertInto(func);
                b.emitBlock();
                IRInst* value = b.emitParam(element);
                auto dim = b.getVectorType(u, 2);
                for (IRInst* buffer : {static_cast<IRInst*>(global), second})
                {
                    if (!buffer || mode == 12)
                        continue;
                    IRInst* ops[] = {buffer, value};
                    if (append)
                        b.emitIntrinsicInst(v, kIROp_StructuredBufferAppend, 2, ops);
                    else
                        b.emitIntrinsicInst(element, kIROp_StructuredBufferConsume, 1, ops);
                    b.emitIntrinsicInst(dim, kIROp_StructuredBufferGetDimensions, 1, ops);
                    if (mode == 11)
                        b.emitIntrinsicInst(dim, kIROp_StructuredBufferGetDimensions, 1, ops);
                }
                b.emitReturn();
                lowerAppendConsumeStructuredBuffers(m, &target, &sink);
                showFunction(root, sources);
            }
    return 0;
}

static int exerciseMetadata()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("metadata.slang"),
        "entry\noperation\n");
    auto start = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    using Kind = LayoutResourceKind;
    for (int mode = 0; mode < 95; mode++)
    {
        std::cout << "case " << mode << "\n" << std::flush;
        DiagnosticSink sink(&sources, nullptr);
        auto m = IRModule::create(session);
        IRBuilder b(m);
        b.setInsertInto(m->getModuleInst());
        TargetRequest request(linkage, CodeGenTarget::SPIRV);
        TargetProgram target(program, &request);
        if (mode >= 56 && mode < 80 && mode != 69)
        {
            auto layout = target.getOrCreateLayout(&sink);
            if (!layout)
                return 1;
            layout->bindlessSpaceIndex = mode == 70 ? -1 : 13;
        }
        IRType* f = b.getFloatType();
        IRType* h = b.getType(kIROp_HalfType);
        IRType* u = b.getUIntType();
        IRType* v = b.getVoidType();
        IRInst *zero = b.getIntValue(0), *one = b.getIntValue(1), *two = b.getIntValue(2),
               *three = b.getIntValue(3), *four = b.getIntValue(4), *eight = b.getIntValue(8),
               *sixteen = b.getIntValue(16);
        IRInst *truth = b.getBoolValue(true), *no = b.getBoolValue(false),
               *other = b.createGlobalParam(u), *negative = b.getIntValue(-1);
        IRType* scalar = h;
        if (mode >= 80)
        {
            IROp types[] = {
                kIROp_HalfType,
                kIROp_FloatType,
                kIROp_DoubleType,
                kIROp_Int8Type,
                kIROp_Int16Type,
                kIROp_IntType,
                kIROp_Int64Type,
                kIROp_UInt8Type,
                kIROp_UInt16Type,
                kIROp_UIntType,
                kIROp_UInt64Type,
                kIROp_BFloat16Type,
                kIROp_FloatE4M3Type,
                kIROp_FloatE5M2Type,
                kIROp_BoolType};
            scalar = b.getType(types[mode - 80]);
        }
        auto matrix = [&](IRType* component, IRInst* scope, IRInst* r, IRInst* c, IRInst* use)
        {
            IRInst* args[] = {component, scope, r, c, use};
            return b.getType(kIROp_CoopMatrixType, 5, args);
        };
        IRInst* scope = mode == 34 ? two : mode == 35 ? four : mode == 36 ? one : three;
        auto rows = mode == 37 ? negative : mode == 38 ? zero : eight;
        auto a = matrix(
            scalar,
            mode == 5 ? other : scope,
            mode == 7 ? other : rows,
            sixteen,
            mode == 3   ? other
            : mode == 4 ? one
                        : zero);
        auto d = matrix(h, mode == 6 ? two : scope, mode == 8 ? four : sixteen, four, one);
        auto c = matrix(f, scope, rows, four, two);
        auto result = matrix(mode == 39 ? h : f, scope, rows, four, two);
        IRInst *av = b.createGlobalParam(a), *dv = b.createGlobalParam(d),
               *cv = b.createGlobalParam(c);
        auto vector = [&](IRType* element, IRInst* count)
        {
            IRInst* args[] = {element, count};
            return b.getType(kIROp_CoopVectorType, 2, args);
        };
        auto input = vector(scalar, mode == 20 ? other : mode == 54 ? negative : four);
        auto output = vector(f, eight);
        vector(f, two);
        vector(f, sixteen);
        IRInst *x = b.createGlobalParam(input), *y = b.createGlobalParam(output);
        IRType* rw = b.getType(kIROp_HLSLRWByteAddressBufferType);
        if (mode == 48)
            rw = b.getPtrType(f);
        if (mode == 49)
            rw = b.getArrayType(rw, four);
        if (mode == 50)
            rw = b.getType(kIROp_HLSLRasterizerOrderedStructuredBufferType, f);
        if (mode == 51)
            rw = b.getType(kIROp_HLSLUnsizedRWStructuredBufferType, f);
        IRInst *buffer = b.createGlobalParam(rw),
               *ro = b.createGlobalParam(b.getType(kIROp_HLSLByteAddressBufferType));
        IRInst *i8 = b.getIntValue(SLANG_SCALAR_TYPE_INT8),
               *u8 = b.getIntValue(SLANG_SCALAR_TYPE_UINT8),
               *fp16 = b.getIntValue(SLANG_SCALAR_TYPE_FLOAT16);
        auto layoutFor = [&](Kind kind, UInt count, UInt reg, UInt space)
        {
            List<IRInst*> attrs;
            attrs.add(b.getTypeSizeAttr(kind, LayoutSize::fromRaw(count)));
            auto type = b.getTypeLayout(kIROp_TypeLayoutBase, attrs);
            List<IRInst*> values;
            values.add(type);
            if (mode != 77)
                values.add(b.getVarOffsetAttr(kind, reg, space));
            values.add(b.getVarOffsetAttr(Kind::RegisterSpace, 3));
            return b.getVarLayout(values);
        };
        if (mode >= 71 && mode < 80)
        {
            b.addLayoutDecoration(
                buffer,
                layoutFor(
                    Kind::DescriptorTableSlot,
                    mode == 72 ? 2 : ~UInt(0),
                    4,
                    mode == 73 ? 11 : 10));
            b.addLayoutDecoration(ro, layoutFor(Kind::ShaderResource, 2, 3, 1));
            b.addLayoutDecoration(
                other,
                layoutFor(
                    mode == 78 ? Kind::Uniform : Kind::ShaderResource,
                    2,
                    mode == 74 ? 1 : 7,
                    1));
            if (mode == 75 || mode == 76)
            {
                auto container = layoutFor(Kind::ConstantBuffer, 1, 9, 3);
                List<IRInst*> group;
                group.add(container);
                group.add(container);
                group.add(IRTypeLayout::Builder(&b).build());
                List<IRInst*> values;
                values.add(b.getTypeLayout(kIROp_ParameterGroupTypeLayout, group));
                values.add(b.getVarOffsetAttr(Kind::RegisterSpace, 5));
                if (mode == 75)
                    values.add(b.getVarOffsetAttr(Kind::SubElementRegisterSpace, 8));
                b.addLayoutDecoration(x, b.getVarLayout(values));
            }
            if (mode == 79)
                b.addLayoutDecoration(y, IRTypeLayout::Builder(&b).build());
        }
        auto func = b.createFunc();
        func->setFullType(b.getFuncType(1, &u, v));
        b.addExportDecoration(func, toSlice("symbol"));
        if (mode % 2 == 0)
            b.addDecoration(func, kIROp_DownstreamModuleExportDecoration);
        b.setInsertInto(func);
        b.emitBlock();
        auto param = b.emitParam(u);
        if (mode >= 71 && mode < 80)
            b.addLayoutDecoration(param, layoutFor(Kind::ShaderResource, 2, 5, 1));
        auto emit = [&](IRType* ty, IROp op, int count, IRInst** args)
        {
            auto inst = b.emitIntrinsicInst(ty, op, count, args);
            inst->sourceLoc = SourceLoc::fromRaw(start.getRaw() + 6);
        };
        if (mode < 9 || (mode >= 34 && mode <= 39) || mode >= 80)
        {
            IRInst* args[] = {mode == 1 ? other : av, dv, cv, mode == 2 ? one : truth};
            emit(result, kIROp_CoopMatMulAdd, mode == 0 ? 3 : 4, args);
            if (mode >= 34)
            {
                emit(result, kIROp_CoopMatMulAdd, 4, args);
                args[3] = no;
                emit(result, kIROp_CoopMatMulAdd, 4, args);
            }
        }
        if ((mode >= 9 && mode <= 23) || (mode >= 40 && mode <= 55) || mode >= 80)
        {
            IRInst* args[] = {
                mode == 10 ? other : x,
                mode == 11   ? other
                : mode == 21 ? fp16
                : mode == 42 ? u8
                : mode == 43 ? negative
                             : i8,
                mode == 19                               ? other
                : mode == 21 || mode == 23 || mode == 42 ? four
                                                         : one,
                mode == 13   ? other
                : mode == 40 ? ro
                             : buffer,
                zero,
                mode == 12   ? other
                : mode == 44 ? negative
                             : fp16,
                mode == 18   ? other
                : mode == 22 ? two
                : mode == 23 ? b.getIntValue(17)
                : mode == 42 ? sixteen
                : mode == 54 ? negative
                             : four,
                mode == 16 ? other : zero,
                mode == 17 ? one : truth,
                four,
                mode == 15 ? other : buffer,
                zero,
                mode == 14   ? other
                : mode == 45 ? negative
                             : eight};
            int count = mode == 9 ? 11 : mode == 40 ? 10 : 13;
            emit(output, kIROp_CoopVecMatMulAdd, count, args);
            if (mode == 41)
            {
                emit(output, kIROp_CoopVecMatMulAdd, 13, args);
                args[8] = no;
                emit(output, kIROp_CoopVecMatMulAdd, 13, args);
                emit(output, kIROp_CoopVecMatMulAdd, 10, args);
            }
        }
        if ((mode >= 24 && mode <= 29) || (mode >= 46 && mode <= 53))
        {
            IRInst* args[] = {
                mode == 28 ? ro : buffer,
                zero,
                mode == 25 ? other : x,
                y,
                mode == 26 ? other : zero,
                mode == 27   ? other
                : mode == 46 ? fp16
                : mode == 47 ? negative
                             : i8,
                four};
            emit(mode == 29 ? f : v, kIROp_CoopVecOuterProductAccumulate, mode == 24 ? 6 : 7, args);
        }
        if ((mode >= 30 && mode <= 33) || (mode >= 48 && mode <= 55))
        {
            IRInst* args[] = {
                mode == 32 ? ro : buffer,
                zero,
                mode == 31   ? other
                : mode == 53 ? y
                             : x};
            emit(mode == 33 ? u : v, kIROp_CoopVecReduceSumAccumulate, mode == 30 ? 2 : 3, args);
        }
        if (mode >= 56 && mode <= 70)
        {
            IROp ops[] = {
                kIROp_GetDynamicResourceHeap,
                kIROp_LoadResourceDescriptorFromHeap,
                kIROp_LoadSamplerDescriptorFromHeap,
                kIROp_SPIRVLoadDescriptorFromHeap,
                kIROp_SPIRVLoadTexelPointerFromHeap,
                kIROp_SPIRVResourceHeap,
                kIROp_SPIRVSamplerHeap,
                kIROp_CastDescriptorHandleToResource,
                kIROp_CastResourceToDescriptorHandle,
                kIROp_CastUInt2ToDescriptorHandle,
                kIROp_CastDescriptorHandleToUInt2,
                kIROp_CastUInt64ToDescriptorHandle,
                kIROp_CastDescriptorHandleToUInt64};
            int index = mode >= 69 ? 1 : mode - 56;
            IRInst* args[] = {zero, zero, zero, zero, zero};
            emit(
                u,
                ops[index],
                index == 0 || index == 5 || index == 6 ? 0
                : index == 3                           ? 2
                : index == 4                           ? 5
                                                       : 1,
                args);
        }
        b.emitReturn();
        ArtifactPostEmitMetadata metadata;
        metadata.m_usesBindlessResourceHeap = true;
        collectMetadata(m, &target, metadata);
        bool aborted = false;
        try
        {
            collectCooperativeMetadata(m, &sink, metadata);
        }
        catch (const AbortCompilationException&)
        {
            aborted = true;
        }
        std::cout << aborted << " " << sink.getErrorCount() << " "
                  << metadata.m_usesBindlessResourceHeap << "\n";
        std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
        for (auto& name : metadata.m_exportedFunctionMangledNames)
            std::cout << "export " << name.getBuffer() << "\n";
        for (auto& r : metadata.m_usedBindings)
            std::cout << "binding " << int(r.category) << " " << r.spaceIndex << " "
                      << r.registerIndex << " " << r.registerCount << "\n";
        for (auto& t : metadata.m_cooperativeMatrixTypes)
            std::cout << "matrix " << t.componentType << " " << t.scope << " " << t.rowCount << " "
                      << t.columnCount << " " << t.use << "\n";
        for (auto& t : metadata.m_cooperativeMatrixCombinations)
            std::cout << "mul " << t.m << " " << t.n << " " << t.k << " " << t.componentTypeA << " "
                      << t.componentTypeB << " " << t.componentTypeC << " " << t.componentTypeResult
                      << " " << t.saturate << " " << t.scope << "\n";
        for (auto& t : metadata.m_cooperativeVectorTypes)
            std::cout << "vector " << t.componentType << " " << t.maxSize << " "
                      << t.usedForTrainingOp << "\n";
        for (auto& t : metadata.m_cooperativeVectorCombinations)
            std::cout << "vecmul " << t.inputType << " " << t.inputInterpretation << " "
                      << t.inputPackingFactor << " " << t.matrixInterpretation << " "
                      << t.biasInterpretation << " " << t.resultType << " " << t.transpose << "\n";
    }
    return 0;
}

// Includes the line grouping, generic asm, abort, mutual recursion and
// function-slot cases from tools/slang-static-unit-test/unit-test-coverage-coalescing.cpp.
// Includes the line grouping, generic asm, abort, mutual recursion and
// function-slot cases from tools/slang-static-unit-test/unit-test-coverage-coalescing.cpp.
// Includes the line grouping, generic asm, abort, mutual recursion and
// function-slot cases from tools/slang-static-unit-test/unit-test-coverage-coalescing.cpp.
static int exerciseCoverage()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("coverage.slang"),
        "global\nfunc\n  line\n branch\n  end\n");
    auto start = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto loc = [&](int n) { return SourceLoc::fromRaw(start.getRaw() + n); };
    auto linkage = session->getBuiltinLinkage();
    using Kind = LayoutResourceKind;
    for (auto format :
         {CodeGenTarget::SPIRV,
          CodeGenTarget::HLSL,
          CodeGenTarget::Metal,
          CodeGenTarget::CPPSource,
          CodeGenTarget::CUDASource,
          CodeGenTarget::WGSL,
          CodeGenTarget::HostLLVMIR})
        for (int mode = 0; mode < 52; mode++)
        {
            bool host = format == CodeGenTarget::CPPSource || format == CodeGenTarget::CUDASource;
            if ((format == CodeGenTarget::WGSL || format == CodeGenTarget::HostLLVMIR) && mode > 3)
                continue;
            if (mode >= 4 && mode <= 16 && format != CodeGenTarget::SPIRV)
                continue;
            if (mode >= 35 && mode <= 39 && !host)
                continue;
            if (mode == 51 && !host)
                continue;
            if ((mode == 40 || (mode >= 48 && mode <= 50)) && format != CodeGenTarget::SPIRV)
                continue;
            std::cout << "case " << int(format) << " " << mode << "\n" << std::flush;
            DiagnosticSink diagnostics(&sources, nullptr);
            DiagnosticSink* sink = mode == 44 ? nullptr : &diagnostics;
            TargetRequest request(linkage, format);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType *v = b.getVoidType(), *u = b.getUIntType();
            IRInst *zero = b.getIntValue(0), *one = b.getIntValue(1), *two = b.getIntValue(2),
                   *three = b.getIntValue(3), *bad = b.getIntValue(-1);
            IRInst *display = b.getStringValue(toSlice("main")),
                   *mangled = b.getStringValue(toSlice("_S4main"));
            IRVarLayout *scope = nullptr, *entry = nullptr;
            auto kind = format == CodeGenTarget::HLSL    ? Kind::UnorderedAccess
                        : format == CodeGenTarget::Metal ? Kind::MetalBuffer
                                                         : Kind::DescriptorTableSlot;
            if ((mode >= 17 && mode <= 34) || mode == 45 || mode == 46)
            {
                IRType* type = mode == 21 || mode == 45 ? b.getType(kIROp_UnsizedArrayType, u) : u;
                auto global = b.createGlobalParam(type);
                global->sourceLoc = start;
                if (mode == 17)
                    b.addNameHintDecoration(global, toSlice("__slang_coverage"));
                List<IRInst*> attrs;
                if (mode != 26)
                    attrs.add(
                        b.getTypeSizeAttr(kind, LayoutSize::fromRaw(mode == 20 ? ~UInt(0) : 3)));
                auto layout = b.getTypeLayout(kIROp_TypeLayoutBase, attrs);
                List<IRInst*> offsets;
                offsets.add(layout);
                offsets.add(b.getVarOffsetAttr(
                    kind,
                    mode == 22 ? 2147483647 : 4,
                    mode == 23   ? 2147483647
                    : mode == 24 ? 2
                                 : 0));
                if (mode == 24)
                    offsets.add(b.getVarOffsetAttr(Kind::RegisterSpace, 3));
                auto var = b.getVarLayout(offsets);
                if (mode >= 27 && mode <= 34)
                {
                    auto key = b.createStructKey();
                    key->sourceLoc = loc(7);
                    List<IRInst*> fields;
                    fields.add(b.getFieldLayoutAttr(key, var));
                    IRTypeLayout* record = b.getTypeLayout(kIROp_StructTypeLayout, fields);
                    if (mode == 30)
                    {
                        List<IRInst*> array;
                        array.add(record);
                        record = b.getTypeLayout(kIROp_ArrayTypeLayout, array);
                    }
                    IRVarLayout::Builder outer(&b, record);
                    auto info = outer.findOrAddResourceInfo(kind);
                    info->offset = LayoutOffset(1);
                    info->space = 2;
                    auto base = outer.build();
                    if (mode == 31 || mode == 32)
                    {
                        List<IRInst*> group;
                        group.add(var);
                        group.add(base);
                        group.add(record);
                        IRVarLayout::Builder wrapper(
                            &b,
                            b.getTypeLayout(kIROp_ParameterGroupTypeLayout, group));
                        wrapper.findOrAddResourceInfo(Kind::SubElementRegisterSpace)->offset =
                            LayoutOffset(4);
                        base = wrapper.build();
                    }
                    if (mode == 27 || mode == 30 || mode == 31 || mode == 32)
                        scope = base;
                    else
                        entry = mode == 34 ? var : base;
                }
                else
                    b.addLayoutDecoration(global, var);
            }
            if (mode >= 35 && mode <= 39)
            {
                auto record = IRStructTypeLayout::Builder(&b).build();
                scope = IRVarLayout::Builder(&b, record).build();
                if (mode == 36)
                {
                    List<IRInst*> group;
                    group.add(scope);
                    group.add(scope);
                    group.add(record);
                    IRVarLayout::Builder wrapper(
                        &b,
                        b.getTypeLayout(kIROp_ParameterGroupTypeLayout, group));
                    wrapper.findOrAddResourceInfo(Kind::RegisterSpace)->offset = LayoutOffset(3);
                    scope = wrapper.build();
                }
            }
            if (scope)
                b.addLayoutDecoration(root, scope);
            IRInst* condition =
                mode == 50 ? b.createGlobalParam(b.getType(kIROp_BoolType)) : nullptr;
            auto sig = b.getFuncType(0, nullptr, v);
            IRInst* generic = nullptr;
            if (mode == 48 || mode == 49)
            {
                generic = b.emitGeneric();
                b.setInsertInto(generic);
                b.emitBlock();
                b.emitParam(u);
            }
            auto helper = b.createFunc();
            helper->setFullType(sig);
            IRInst* callee = helper;
            if (generic)
            {
                b.emitReturn(helper);
                b.setInsertInto(root);
                callee = b.emitSpecializeInst(sig, generic, 1, &one);
            }
            auto second = b.createFunc();
            second->setFullType(sig);
            auto func = b.createFunc();
            func->setFullType(entry && mode != 29 ? b.getFuncType(1, &u, v) : sig);
            if (entry)
                b.addLayoutDecoration(
                    func,
                    b.getEntryPointLayout(entry, mode == 33 ? entry : nullptr));
            List<IRInst*> markers;
            auto mark = [&](IROp op, int offset, int count, IRInst** args)
            {
                auto inst = b.emitIntrinsicInst(v, op, count, args);
                if (mode != 43)
                    inst->sourceLoc = loc(offset);
                markers.add(inst);
            };
            auto line = [&](int offset)
            { mark(kIROp_IncrementCoverageCounter, offset, 0, nullptr); };
            auto branch = [&](IRInst* site, IRInst* arm, IRInst* armKind)
            {
                IRInst* args[] = {site, arm, armKind};
                mark(kIROp_IncrementBranchCoverageCounter, 20, 3, args);
            };
            if ((mode >= 4 && mode <= 16) || (mode >= 48 && mode <= 50))
            {
                b.setInsertInto(helper);
                auto block = b.emitBlock();
                if (mode == 5)
                    b.emitGenericAsm(toSlice("ret"));
                else if (mode == 6)
                    b.emitIntrinsicInst(v, kIROp_Abort, 0, nullptr);
                else if (mode == 7)
                    b.emitDiscard();
                else if (mode == 8)
                    b.emitBranch(block);
                else if (mode == 9 || mode == 10)
                {
                    b.emitCallInst(v, second, 0, nullptr);
                    b.emitReturn();
                    b.setInsertInto(second);
                    b.emitBlock();
                    b.emitCallInst(v, helper, 0, nullptr);
                    b.emitReturn();
                }
                else if (generic)
                {
                    line(14);
                    if (mode == 49)
                        b.emitDiscard();
                    else
                        b.emitReturn();
                }
                else if (mode == 11 || mode == 12 || mode == 50)
                {
                    auto left = b.createBlock();
                    auto end = b.createBlock();
                    b.emitIfElse(condition ? condition : b.getBoolValue(true), left, end, end);
                    b.insertBlock(left);
                    if (mode == 11)
                        b.emitBranch(left);
                    else if (mode == 50)
                        b.emitBranch(block);
                    else
                        b.emitDiscard();
                    b.insertBlock(end);
                    b.emitReturn();
                }
                else if (mode == 13)
                {
                    b.emitCallInst(v, helper, 0, nullptr);
                    b.emitReturn();
                }
                else if (mode == 14)
                {
                    b.emitUnreachable();
                }
                else if (mode == 15)
                {
                    branch(three, zero, two);
                    line(14);
                    b.emitReturn();
                }
                else
                    b.emitReturn();
            }
            b.setInsertInto(func);
            b.emitBlock();
            if (entry && mode != 29)
            {
                auto p = b.emitParam(u);
                p->sourceLoc = loc(14);
            }
            if (mode != 1)
            {
                line(14);
                if (mode >= 4 && mode <= 14)
                {
                    b.emitCallInst(v, mode == 10 ? second : helper, 0, nullptr);
                    line(20);
                }
                if (mode == 9 || mode == 10)
                {
                    b.emitCallInst(v, mode == 10 ? helper : second, 0, nullptr);
                    line(20);
                }
                if (mode == 16)
                {
                    auto next = b.createBlock();
                    b.emitBranch(next);
                    b.insertBlock(next);
                }
                if (mode == 41 || (mode >= 48 && mode <= 50))
                    b.emitCallInst(v, callee, 0, nullptr);
                if (mode == 42)
                {
                    auto ptr = b.emitVar(sig);
                    b.emitCallInst(v, ptr, 0, nullptr);
                }
                IRInst* args[] = {mode == 47 ? zero : display, mangled};
                mark(kIROp_IncrementFunctionCoverageCounter, 7, mode == 47 ? 1 : 2, args);
                line(14);
                branch(three, zero, one);
                branch(three, one, two);
                branch(one, mode == 47 ? bad : two, mode == 47 ? bad : three);
                line(29);
            }
            b.emitReturn();
            List<UInt> slots;
            List<bool> probes;
            UInt count = 0;
            assignCoverageCounterSlots(markers, slots, probes, count);
            std::cout << "slots " << count;
            for (Index i = 0; i < slots.getCount(); i++)
                std::cout << " " << slots[i] << "/" << int(bool(probes[i]));
            std::cout << "\n";
            int reserved[] = {-1, 6, 2, 6, 2147483647};
            int n = mode == 25 ? 4 : mode == 46 ? 5 : 0;
            int binding = mode == 18                                             ? 5
                          : mode == 19                                           ? 7
                          : mode == 24                                           ? 6
                          : mode == 26                                           ? 4
                          : mode == 27 || mode == 28 || mode == 29 || mode == 30 ? 5
                          : mode == 31                                           ? 4
                          : mode == 32                                           ? 5
                          : mode == 33                                           ? 5
                          : mode == 34                                           ? 4
                          : mode == 45                                           ? 7
                                                                                 : -1;
            int space = mode == 24                  ? 5
                        : mode >= 27 && mode <= 30  ? 2
                        : mode == 31                ? 4
                        : mode == 32                ? 6
                        : mode == 33                ? 2
                        : binding >= 0 || mode == 2 ? 0
                                                    : -1;
            bool enabled = mode != 0;
            ArtifactPostEmitMetadata md;
            if (mode == 3)
            {
                SyntheticResourceRecord old;
                old.id = 1;
                old.debugName = "prior";
                old.uniformOffset = 9;
                md.m_syntheticResources.add(old);
            }
            instrumentCoverage(
                m,
                sink,
                enabled,
                binding,
                space,
                reserved,
                n,
                mode % 2 ? 4 : 8,
                mode % 3 == 0,
                mode == 40 ? 13 : -1,
                &request,
                scope,
                md);
            if ((mode >= 37 && mode <= 39) || mode == 51)
            {
                b.setInsertInto(root);
                auto key = b.createStructKey();
                b.addNameHintDecoration(key, toSlice("__slang_coverage"));
                auto plain = IRVarLayout::Builder(&b, IRTypeLayout::Builder(&b).build()).build();
                IRStructTypeLayout::Builder record(&b);
                record.addField(key, plain);
                if (mode == 39)
                {
                    auto extra = b.createStructKey();
                    b.addNameHintDecoration(extra, toSlice("__slang_coverage"));
                    record.addField(extra, plain);
                }
                scope = IRVarLayout::Builder(&b, record.build()).build();
                IRInst* recordGeneric = nullptr;
                if (mode == 51)
                {
                    recordGeneric = b.emitGeneric();
                    b.setInsertInto(recordGeneric);
                    b.emitBlock();
                    b.emitParam(u);
                }
                auto packed = b.createStructType();
                b.createStructField(packed, b.createStructKey(), u);
                b.createStructField(packed, key, b.getUInt64Type());
                IRInst* element = packed;
                if (recordGeneric)
                {
                    b.emitReturn(packed);
                    b.setInsertInto(root);
                    element = b.emitSpecializeInst(b.getTypeKind(), recordGeneric, 1, &one);
                }
                b.createGlobalParam(b.getType(kIROp_ConstantBufferType, element));
                if (mode == 38)
                {
                    auto another = b.createStructType();
                    b.createStructField(another, key, u);
                    b.createGlobalParam(another);
                }
            }
            finalizeCoverageInstrumentationMetadata(m, sink, enabled, scope, &request, md);
            std::cout << diagnostics.getErrorCount() << " " << md.m_coverageCounterCount << " "
                      << md.m_coverageCounterByteWidth << "\n";
            std::cout.write(
                diagnostics.outputBuffer.getBuffer(),
                diagnostics.outputBuffer.getLength());
            for (auto& r : md.m_syntheticResources)
                std::cout << "resource " << r.id << " " << int(r.bindingType) << " " << r.arraySize
                          << " " << int(r.scope) << " " << int(r.access) << " " << r.entryPointIndex
                          << " " << r.space << " " << r.binding << " " << r.uniformOffset << " "
                          << r.uniformStride << " " << r.debugName.getBuffer() << " "
                          << r.bindlessIndex << "\n";
            for (auto& e : md.m_coverageEntries)
                std::cout << "marker " << e.file.getBuffer() << " " << e.line << " "
                          << e.counterIndex << " " << int(e.kind) << " " << int(e.counterMode)
                          << " " << e.startColumn << " " << e.endLine << " " << e.endColumn << " "
                          << e.functionName.getBuffer() << " " << e.functionMangledName.getBuffer()
                          << " " << e.branchSiteID << " " << e.branchArmID << " "
                          << int(e.branchArmKind) << "\n";
            showFunction(root, sources);
        }
    return 0;
}

static int exerciseGlobalUniforms()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto linkage = session->getBuiltinLinkage();
    using Kind = LayoutResourceKind;
    for (auto format : {CodeGenTarget::CPPSource, CodeGenTarget::CUDASource, CodeGenTarget::SPIRV})
        for (int mode = 0; mode < 20; mode++)
        {
            std::cout << "case " << int(format) << " " << mode << "\n" << std::flush;
            DiagnosticSink sink(&sources, nullptr);
            TargetRequest request(linkage, format);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType* u = b.getUIntType();
            auto one = b.getIntValue(u, 1);
            IRType* aType =
                mode == 6 || mode == 7 || mode == 15 ? b.getType(kIROp_UnsizedArrayType, u) : u;
            auto a = b.createGlobalParam(aType);
            IRType* dType = mode >= 18 ? b.getRateQualifiedType(b.getConstExprRate(), u) : u;
            auto d = b.createGlobalParam(dType);
            b.addNameHintDecoration(a, toSlice("a"));
            b.addNameHintDecoration(d, toSlice("d"));
            b.addDecoration(d, kIROp_KeepAliveDecoration);
            IRTypeLayout::Builder plain(&b);
            plain.addResourceUsage(Kind::Uniform, LayoutSize(4));
            auto scalar = plain.build();
            auto ordinary = IRVarLayout::Builder(&b, scalar).build();
            IRTypeLayout::Builder other(&b);
            other.addResourceUsage(Kind::DescriptorTableSlot, LayoutSize(1));
            auto resource = IRVarLayout::Builder(&b, other.build()).build();
            auto aLayout = mode == 3 || mode == 4 || mode == 16 ? resource : ordinary;
            b.addLayoutDecoration(a, aLayout);
            b.addLayoutDecoration(d, ordinary);
            IRInst* key = a;
            if (mode == 8 || mode == 9)
            {
                IRInst* args[] = {a, one};
                key = b.emitIntrinsicInst(
                    u,
                    mode == 8 ? kIROp_MakeExistential : kIROp_WrapExistential,
                    2,
                    args);
            }
            if (mode == 16)
                key = b.createStructKey();
            IRStructTypeLayout::Builder layout(&b);
            if (mode != 1 && mode != 4)
                layout.addResourceUsage(Kind::Uniform, LayoutSize(8));
            if (mode != 17)
            {
                layout.addField(key, aLayout);
                layout.addField(d, ordinary);
            }
            auto record = layout.build();
            IRVarLayout* scope = IRVarLayout::Builder(&b, record).build();
            if (mode == 4 || mode == 5 || mode == 7 || mode == 9 || mode == 13 || mode == 15 ||
                mode == 19)
            {
                List<IRInst*> group;
                group.add(resource);
                group.add(scope);
                group.add(record);
                scope =
                    IRVarLayout::Builder(&b, b.getTypeLayout(kIROp_ParameterGroupTypeLayout, group))
                        .build();
            }
            if (mode == 0)
                scope = nullptr;
            if (scope)
                b.addLayoutDecoration(root, scope);
            if (mode == 10)
                b.getFieldLayoutAttr(d, resource);
            auto func = b.createFunc();
            func->setFullType(b.getFuncType(0, nullptr, u));
            IRInst* threads = mode == 11 ? b.addNumThreadsDecoration(func, d, one, one) : nullptr;
            b.setInsertInto(func);
            b.emitBlock();
            if (mode == 12 || mode == 13 || mode == 15)
                b.emitIntrinsicInst(b.getVoidType(), kIROp_IncrementCoverageCounter, 0, nullptr);
            IRInst* val = mode == 14 ? one : static_cast<IRInst*>(d);
            if (mode != 14)
            {
                val = b.emitAdd(u, val, d);
                if (aType == u)
                    val = b.emitAdd(u, a, val);
                else
                    val = b.emitAdd(u, b.emitElementExtract(u, a, one), val);
            }
            b.emitReturn(val);
            ArtifactPostEmitMetadata md;
            bool enabled = mode == 12 || mode == 13 || mode == 15;
            instrumentCoverage(
                m,
                &sink,
                enabled,
                -1,
                -1,
                nullptr,
                0,
                8,
                false,
                -1,
                &request,
                scope,
                md);
            collectGlobalUniformParameters(m, scope, format);
            if (threads)
                std::cout << "threads " << (threads->getOperand(0) == d) << "\n";
            finalizeCoverageInstrumentationMetadata(m, &sink, enabled, scope, &request, md);
            std::cout << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            for (auto& r : md.m_syntheticResources)
                std::cout << "coverage " << r.space << " " << r.binding << " " << r.uniformOffset
                          << " " << r.uniformStride << "\n";
            showFunction(root, sources);
        }
    return 0;
}

static int exerciseVaryings()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file =
        sources.createSourceFileWithString(PathInfo::makeFromString("varying.slang"), "main\n");
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    using Kind = LayoutResourceKind;
    for (auto stage : {Stage::Vertex, Stage::Fragment, Stage::Compute})
        for (int mode = 0; mode < 29; mode++)
        {
            if (mode >= 17 && stage != Stage::Compute)
                continue;
            std::cout << "case " << int(stage) << " " << mode << "\n" << std::flush;
            DiagnosticSink sink(&sources, nullptr);
            TargetRequest request(linkage, CodeGenTarget::SPIRV);
            TargetProgram target(program, &request);
            CodeGenContext::Shared shared(&target, {}, &sink, nullptr);
            CodeGenContext context(&shared);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType *v = b.getVoidType(), *i = b.getIntType();
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            auto three = b.getIntValue(3);
            auto layout = [&](Kind kind, UInt n, UInt offset)
            {
                IRTypeLayout::Builder ty(&b);
                ty.addResourceUsage(kind, LayoutSize(n));
                IRVarLayout::Builder var(&b, ty.build());
                var.findOrAddResourceInfo(kind)->offset = LayoutOffset(offset);
                return var.build();
            };
            auto global = [&](bool input, int index)
            {
                auto var = b.createGlobalVar(i);
                if ((mode == 26 && input) || (mode == 27 && !input))
                    var->setFullType(b.getAttributedType(var->getFullType(), 0, nullptr));
                b.addDecoration(
                    var,
                    input ? kIROp_GlobalInputDecoration : kIROp_GlobalOutputDecoration);
                b.addNameHintDecoration(var, input ? toSlice("inVar") : toSlice("outVar"));
                if ((mode == 4 || mode == 5 || mode == 6 || mode == 13) && index == 0)
                {
                    // Sequence the two interning calls identically on both sides of the probe.
                    auto semantic =
                        b.getStringValue(input ? toSlice("SV_Position") : toSlice("SV_Depth"));
                    auto slot = b.getIntValue(mode == 5 ? 3 : -1);
                    b.addDecoration(var, kIROp_SemanticDecoration, semantic, slot);
                }
                if ((mode >= 6 && mode <= 10) || mode == 13 || mode == 16)
                    b.addLayoutDecoration(
                        var,
                        layout(input ? Kind::VaryingInput : Kind::VaryingOutput, 1, 4 + index));
                return var;
            };
            IRInst* a = global(true, 0);
            IRInst* d = global(false, 0);
            bool multiple = mode == 3 || mode == 4 || mode == 7 || mode == 10 || mode == 13;
            IRInst* a2 = multiple ? global(true, 1) : nullptr;
            IRInst* d2 = multiple ? global(false, 1) : nullptr;
            bool read = (mode < 17 && mode != 0 && mode != 2) || mode == 26;
            bool write = (mode < 17 && mode != 0 && mode != 1) || mode == 27;
            bool existing = mode >= 8 && mode <= 10;
            bool nonvoid = mode == 11 || mode == 12;
            bool helperMode =
                mode == 14 || mode == 15 || mode == 18 || mode == 19 || mode == 22 || mode == 28;
            bool both = mode == 15 || mode == 19 || mode == 20 || mode == 22 || mode == 28;
            IRInst* size = nullptr;
            if ((mode >= 17 && mode < 26) || mode == 28)
                size =
                    b.emitIntrinsicInst(b.getVectorType(i, 3), kIROp_GetWorkGroupSize, 0, nullptr);
            auto access = [&]()
            {
                IRInst* value = read ? b.emitLoad(i, a) : one;
                if (a2)
                    value = b.emitAdd(i, value, b.emitLoad(a2));
                if (write && mode != 12)
                    b.emitStore(d, value);
                if (d2)
                    b.emitStore(d2, value);
                if (size && mode != 24)
                    b.emitAdd(size->getFullType(), size, size);
            };
            IRFunc* helper = nullptr;
            if (helperMode || mode == 23)
            {
                helper = b.createFunc();
                helper->setFullType(b.getFuncType(0, nullptr, v));
                b.setInsertInto(helper);
                b.emitBlock();
                access();
                b.emitReturn();
                b.setInsertInto(root);
            }
            for (int n = 0; n < (both ? 2 : 1); n++)
            {
                b.setInsertInto(root);
                auto func = b.createFunc();
                func->sourceLoc = loc;
                func->setFullType(b.getFuncType(existing ? 1 : 0, &i, nonvoid ? i : v));
                auto name = b.getStringValue(n == 0 ? toSlice("main") : toSlice("second"));
                if (mode != 25)
                    b.addDecoration(
                        func,
                        kIROp_EntryPointDecoration,
                        b.getIntValue((IRIntegerValue)stage),
                        name,
                        name);
                if (size && mode != 21 && (mode != 22 || n == 0))
                    b.addNumThreadsDecoration(func, n == 0 ? one : three, two, one);
                if (existing || mode == 16)
                {
                    IRStructTypeLayout::Builder fields(&b);
                    if (existing)
                    {
                        auto key = b.createStructKey();
                        fields.addField(
                            key,
                            layout(mode == 9 ? Kind::Uniform : Kind::VaryingInput, 3, 7));
                    }
                    auto record = fields.build();
                    auto params = IRVarLayout::Builder(&b, record).build();
                    if (mode == 10)
                    {
                        List<IRInst*> group;
                        group.add(params);
                        group.add(params);
                        group.add(record);
                        params = IRVarLayout::Builder(
                                     &b,
                                     b.getTypeLayout(kIROp_ParameterGroupTypeLayout, group))
                                     .build();
                    }
                    b.addLayoutDecoration(func, b.getEntryPointLayout(params, nullptr));
                }
                b.setInsertInto(func);
                b.emitBlock();
                if (existing)
                    b.emitParam(i);
                if (helperMode)
                    b.emitCallInst(v, helper, 0, nullptr);
                else if (mode != 23)
                    access();
                if (mode == 28 && n == 0)
                    access();
                if (mode == 13)
                {
                    auto left = b.createBlock();
                    auto right = b.createBlock();
                    b.emitIfElse(b.getBoolValue(true), left, right, right);
                    b.insertBlock(left);
                    b.emitReturn();
                    b.insertBlock(right);
                }
                if (nonvoid)
                    b.emitReturn(one);
                else
                    b.emitReturn();
            }
            translateGlobalVaryingVar(m, &context);
            std::cout << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            showFunction(root, sources);
        }
    return 0;
}

static int exerciseTorchBindings()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file = sources.createSourceFileWithString(
        PathInfo::makeFromString("binding.slang"),
        "float kernel(float x);\n");
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    // Based on
    // tests/autodiff/{torch-entrypoint-bodyless,cuda-kernel-export,hlsl-torch-cross-compile}.slang.
    for (int mode = 0; mode < 13; mode++)
        for (int shape = 0; shape < 16; shape++)
        {
            if (mode >= 4 && shape != 0 && shape != 5)
                continue;
            if (mode == 3 && shape > 4)
                continue;
            if (mode == 2 && (shape == 8 || shape == 9))
                continue;
            std::cout << "case " << mode << " " << shape << "\n" << std::flush;
            DiagnosticSink sink(&sources, nullptr);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType *v = b.getVoidType(), *f = b.getFloatType();
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            auto three = b.getIntValue(3);
            auto vec = b.getVectorType(f, 3);
            IRInst* element[] = {f};
            auto view = b.getType(kIROp_TensorViewType, 1, element);
            bool torch = mode == 0 || mode == 8 || mode == 9 || mode == 10;
            IRType* tensor = torch ? static_cast<IRType*>(b.getTorchTensorType(f)) : view;
            IRType* ty = f;
            switch (shape)
            {
            case 1:
                ty = vec;
                break;
            case 2:
                {
                    IRInst* dims[] = {f, two, three, one};
                    ty = b.getType(kIROp_MatrixType, 4, dims);
                    break;
                }
            case 3:
                ty = b.getArrayType(vec, two);
                break;
            case 4:
            case 6:
            case 11:
            case 14:
                {
                    auto record = b.createStructType();
                    b.addNameHintDecoration(record, toSlice("Data"));
                    auto key = b.createStructKey();
                    b.addNameHintDecoration(key, toSlice("values"));
                    b.createStructField(
                        record,
                        key,
                        shape == 4 ? static_cast<IRType*>(vec) : tensor);
                    auto other = b.createStructKey();
                    b.createStructField(record, other, f);
                    ty = record;
                    if (shape == 11 || shape == 14)
                        ty = b.getArrayType(record, two);
                    if (shape == 14)
                        b.addPyExportDecoration(ty, toSlice("Records"));
                    break;
                }
            case 5:
                ty = tensor;
                break;
            case 7:
                ty = b.getArrayType(tensor, two);
                break;
            case 8:
                ty = b.getPtrType(f);
                break;
            case 9:
                {
                    IRInst* fields[] = {f, vec};
                    ty = b.getType(kIROp_TargetTupleType, 2, fields);
                    break;
                }
            case 12:
            case 15:
                ty = vec;
                break;
            case 13:
                {
                    auto n = b.getIntValue(b.getUIntType(), 2);
                    ty = b.getArrayType(tensor, n);
                    break;
                }
            }
            if (mode == 9)
                ty = b.getPtrType(ty);
            IRType* args[] = {ty, f, tensor, vec};
            int count = shape == 10 ? 0 : (shape == 12 ? 2 : shape == 15 ? 4 : 1);
            auto result = torch && mode != 9 && count ? ty : v;
            auto sig = b.getFuncType(count, args, result);
            auto fn = b.createFunc();
            fn->setFullType(sig);
            fn->sourceLoc = loc;
            b.addNameHintDecoration(fn, toSlice("kernel"));
            b.addKeepAliveDecoration(fn);
            b.addDecoration(fn, kIROp_HLSLExportDecoration);
            if (torch)
                b.addTorchEntryPointDecoration(fn, toSlice("run"));
            else
            {
                if (mode != 7)
                    b.addCudaKernelDecoration(fn);
                if (mode != 3)
                {
                    IRFunc* diff = nullptr;
                    if (mode == 4 || mode == 6 || mode == 7)
                    {
                        diff = b.createFunc();
                        diff->setFullType(sig);
                        b.addNameHintDecoration(diff, toSlice("diff"));
                    }
                    b.addAutoPyBindCudaDecoration(
                        fn,
                        toSlice("run"),
                        mode == 7 ? nullptr : diff,
                        mode == 4 ? nullptr : diff);
                    if (mode != 7)
                        b.addExternCppDecoration(fn, toSlice("exported"));
                    if (mode == 2 || mode == 6)
                        b.addDecoration(fn, kIROp_AutoPyBindExportInfoDecoration);
                }
            }
            if (mode != 8)
            {
                b.setInsertInto(fn);
                b.emitBlock();
                IRInst* first = nullptr;
                for (int i = 0; i < count; i++)
                {
                    auto param = b.emitParam(args[i]);
                    param->sourceLoc = loc;
                    if (i == 0)
                    {
                        first = param;
                        if (shape != 1)
                            b.addNameHintDecoration(param, toSlice("input"));
                    }
                }
                if (torch && shape == 5 && mode != 9)
                    b.emitIntrinsicInst(view, kIROp_TorchTensorGetView, 1, &first);
                if (result == v)
                    b.emitReturn();
                else
                    b.emitReturn(first);
                b.setInsertInto(root);
            }
            if (mode == 3 || mode == 10 || mode == 11 || mode == 12)
            {
                auto other = b.createFunc();
                b.addDecoration(other, kIROp_PublicDecoration);
                b.addKeepAliveDecoration(other);
                b.addDecoration(other, kIROp_HLSLExportDecoration);
                b.addDecoration(
                    other,
                    kIROp_DllExportDecoration,
                    b.getStringValue(toSlice("other")));
                IRType* dimensions =
                    mode == 3 ? static_cast<IRType*>(b.getVectorType(b.getUIntType(), 3)) : ty;
                IRType* otherArgs[] = {ty, dimensions, dimensions};
                other->setFullType(b.getFuncType(mode == 3 ? 3 : 1, otherArgs, v));
                b.setInsertInto(other);
                b.emitBlock();
                IRInst* value = b.emitParam(ty);
                if (mode == 3)
                {
                    auto block = b.emitParam(dimensions);
                    auto grid = b.emitParam(dimensions);
                    b.emitCallInst(v, fn, 1, &value);
                    b.emitDispatchKernelInst(v, fn, block, grid, 1, &value);
                }
                b.emitReturn();
            }
            switch (mode)
            {
            case 0:
            case 8:
            case 9:
                generatePyTorchCppBinding(m, &sink);
                break;
            case 1:
                generateHostFunctionsForAutoBindCuda(m, &sink);
                break;
            case 2:
                generateHostFunctionsForAutoBindCuda(m, &sink);
                generatePyTorchCppBinding(m, &sink);
                break;
            case 3:
                lowerBuiltinTypesForKernelEntryPoints(m, &sink);
                break;
            case 4:
            case 7:
                generateDerivativeWrappers(m, &sink);
                break;
            case 5:
                handleAutoBindNames(m);
                break;
            case 6:
                generateDerivativeWrappers(m, &sink);
                generateHostFunctionsForAutoBindCuda(m, &sink);
                handleAutoBindNames(m);
                break;
            case 10:
                removeTorchKernels(m);
                break;
            case 11:
                generateHostFunctionsForAutoBindCuda(m, &sink);
                removeTorchAndCUDAEntryPoints(m);
                break;
            case 12:
                generatePyTorchCppBinding(m, &sink);
                break;
            }
            std::cout << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            showFunction(root, sources);
        }
    return 0;
}

static int exerciseDynamicDispatch()
{
    RefPtr<Session> session = new Session();
    session->init();
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto file =
        sources.createSourceFileWithString(PathInfo::makeFromString("dispatch.slang"), "call();\n");
    auto loc = sources.createSourceView(file, nullptr, SourceLoc())->getRange().begin;
    auto linkage = session->getBuiltinLinkage();
    auto program = CompositeComponentType::create(linkage, {});
    for (auto format : {CodeGenTarget::SPIRV, CodeGenTarget::HostLLVMIR})
        for (int mode = 0; mode < 56; mode++)
        {
            if (format != CodeGenTarget::SPIRV && mode >= 30 && mode != 55)
                continue;
            std::cout << "case " << int(format) << " " << mode << "\n" << std::flush;
            DiagnosticSink sink(&sources, nullptr);
            TargetRequest request(linkage, format);
            TargetProgram target(program, &request);
            auto m = IRModule::create(session);
            IRBuilder b(m);
            auto root = m->getModuleInst();
            b.setInsertInto(root);
            IRType *v = b.getVoidType(), *i = b.getIntType(), *u = b.getUIntType(),
                   *f = b.getFloatType();
            auto one = b.getIntValue(1);
            auto two = b.getIntValue(2);
            auto iface = b.createInterfaceType(0, nullptr);
            b.addExportDecoration(iface, toSlice("IHit"));
            auto a = b.createWitnessTable(iface, i);
            auto c = b.createWitnessTable(iface, f);
            auto none = b.getNoneTypeElement();
            IRInst* types[] = {i, f, none};
            IRInst* tables[] = {a, c};
            for (auto item : types)
                b.getUniqueID(item);
            for (auto item : tables)
                b.getUniqueID(item);
            auto small = cast<IRTypeSet>(b.getSingletonSet(kIROp_TypeSet, i));
            auto both = cast<IRTypeSet>(b.getSetFromSortedElements(kIROp_TypeSet, 2, types));
            auto single = cast<IRWitnessTableSet>(b.getSingletonSet(kIROp_WitnessTableSet, a));
            auto pair = cast<IRWitnessTableSet>(
                b.getSetFromSortedElements(kIROp_WitnessTableSet, 2, tables));
            auto begin = [&](IRType* ty)
            {
                b.setInsertInto(root);
                auto fn = b.createFunc();
                fn->setFullType(b.getFuncType(1, &ty, v));
                b.setInsertInto(fn);
                b.emitBlock();
                return b.emitParam(ty);
            };
            auto emit = [&](IRType* ty, IROp op, std::initializer_list<IRInst*> args)
            { return b.emitIntrinsicInst(ty, op, UInt(args.size()), args.begin()); };
            if (mode < 10 || mode == 55)
            {
                auto any = b.getAnyValueType(16);
                IRType *outer = i, *inner = i, *result = i, *actual = i;
                if (mode == 2)
                    result = actual = v;
                if ((mode >= 3 && mode <= 6) || mode == 55)
                {
                    outer = any;
                    result = any;
                }
                if (mode == 4 || mode == 5 || mode == 55)
                {
                    auto op = mode != 5 ? kIROp_BorrowInOutParamType : kIROp_OutParamType;
                    outer = b.getType(op, any);
                    inner = b.getType(op, i);
                    if (mode == 55)
                        outer = b.getAttributedType(outer, 0, nullptr);
                }
                if (mode == 6)
                    inner = actual = any;
                if (mode == 7)
                    outer = result = b.getUntaggedUnionType(both);
                if (mode == 8 || mode == 9)
                {
                    auto smallType = b.getTaggedUnionType(single, small);
                    auto bothType = b.getTaggedUnionType(pair, both);
                    if (mode == 8)
                    {
                        actual = smallType;
                        result = bothType;
                    }
                    else
                    {
                        inner = b.getType(kIROp_OutParamType, smallType);
                        outer = b.getType(kIROp_OutParamType, bothType);
                    }
                }
                IRType* params[] = {u, outer};
                auto sig = b.getFuncType(2, params, result);
                auto impl = b.getFuncType(1, &inner, actual);
                Dictionary<IRInst*, std::pair<IRInst*, IRFuncType*>> mapping;
                for (int n = 0; n < (mode == 0 ? 0 : mode == 1 ? 3 : 1); n++)
                {
                    auto callee = b.createFunc();
                    callee->setFullType(impl);
                    if (n == 0)
                        b.addExportDecoration(callee, toSlice("implement"));
                    if (n != 2)
                        b.addNameHintDecoration(callee, toSlice("hint"));
                    auto tag = b.getIntValue(u, 7 - n);
                    mapping.add(tag, std::make_pair(static_cast<IRInst*>(callee), impl));
                }
                createDispatchFunc(sig, mapping, &request);
            }
            else if (mode < 20)
            {
                // Duplicate explicit IDs, explicit vs implicit IDs, and linkage reuse across
                // modules.
                if (mode < 15)
                {
                    if (mode == 10 || mode == 11 || mode == 12)
                        b.addSequentialIDDecoration(a, mode == 12 ? 7 : 0);
                    if (mode == 10 || mode == 12 || mode == 13)
                        b.addSequentialIDDecoration(c, mode == 12 ? 2 : 0);
                    if (mode == 14)
                    {
                        b.addExportDecoration(a, toSlice("IntHit"));
                        b.addExportDecoration(c, toSlice("FloatHit"));
                    }
                    auto tag = b.getSetTagType(pair);
                    auto param = begin(u);
                    auto value = emit(tag, kIROp_GetTagFromSequentialID, {iface, param});
                    value->sourceLoc = loc;
                    emit(u, kIROp_GetSequentialIDFromTag, {iface, value});
                    b.emitReturn();
                    lowerSequentialIDTagCasts(m, linkage, &sink);
                }
                else
                {
                    auto tag = b.getSetTagType(pair);
                    auto sub = b.getSetTagType(single);
                    auto key = b.createStructKey();
                    auto other = b.createStructKey();
                    if (mode == 16)
                    {
                        b.createWitnessTableEntry(a, other, a);
                        b.createWitnessTableEntry(a, key, c);
                        b.createWitnessTableEntry(c, key, a);
                        b.createWitnessTableEntry(c, other, c);
                    }
                    auto input = begin(tag);
                    IRInst* value = nullptr;
                    if (mode == 16)
                        value = emit(tag, kIROp_GetTagForMappedSet, {input, key});
                    else
                    {
                        auto narrowed = emit(sub, kIROp_GetTagForSubSet, {input});
                        value = emit(tag, kIROp_GetTagForSuperSet, {narrowed});
                        b.emitGetTagOfElementInSet(tag, c, pair);
                    }
                    value->sourceLoc = loc;
                    b.emitReturn();
                    if (mode == 18 || mode == 19)
                    {
                        List<IRInst*> specArgs;
                        specArgs.add(a);
                        specArgs.add(i);
                        specArgs.add(c);
                        specArgs.add(f);
                        if (mode == 18)
                            reportDispatchLocation(m, &sink, value->getOperands(), pair);
                        else
                            reportSpecializedDispatchLocation(
                                m,
                                &sink,
                                value->getOperands(),
                                pair,
                                specArgs);
                    }
                    else
                    {
                        lowerTagInsts(m, &sink);
                        if (mode == 17)
                            lowerTagTypes(m);
                    }
                }
            }
            else if (mode < 30)
            {
                IRTypeSet* set = both;
                IRType* input = i;
                if (mode == 20)
                    set = small;
                else if (mode == 21 || mode == 22)
                {
                    IRInst* elements[] = {i, none};
                    set = cast<IRTypeSet>(b.getSetFromSortedElements(kIROp_TypeSet, 2, elements));
                    if (mode == 22)
                        input = f;
                }
                else if (mode == 23)
                    set = cast<IRTypeSet>(b.getSingletonSet(kIROp_TypeSet, none));
                else if (mode >= 25)
                {
                    IRType* extra = nullptr;
                    if (mode == 25)
                        extra = b.getType(kIROp_AtomicType, i);
                    if (mode == 26)
                        extra = b.getType(kIROp_UnsizedArrayType, f);
                    if (mode == 27)
                    {
                        extra = b.createStructType();
                        b.addDecoration(extra, kIROp_NonCopyableTypeDecoration);
                    }
                    if (mode == 28)
                        extra = b.getUntaggedUnionType(small);
                    if (mode == 29)
                        extra = b.getUntaggedUnionType(both);
                    b.getUniqueID(extra);
                    IRInst* elements[] = {i, extra};
                    set = cast<IRTypeSet>(b.getSetFromSortedElements(kIROp_TypeSet, 2, elements));
                }
                auto storage = b.getUntaggedUnionType(set);
                auto param = begin(input);
                auto packed = b.emitPackAnyValue(storage, param);
                b.emitUnpackAnyValue(i, packed);
                b.emitReturn();
                lowerUntaggedUnionTypes(m, &target, &sink);
            }
            else if (mode < 40)
            {
                bool singleton = mode == 30 || mode == 32 || mode == 34 || mode == 36 || mode == 38;
                auto tableSet = singleton ? single : pair;
                auto typeSet = singleton ? small : both;
                auto ty = b.getTaggedUnionType(tableSet, typeSet);
                auto typeTag = b.getSetTagType(typeSet);
                auto tableTag = b.getSetTagType(tableSet);
                auto raw = b.getUntaggedUnionType(typeSet);
                if (mode <= 33)
                {
                    IRInst* param = begin(ty);
                    if (mode == 32 || mode == 33)
                    {
                        auto x = b.emitGetTagOfElementInSet(typeTag, i, typeSet);
                        auto y = b.emitGetTagOfElementInSet(tableTag, a, tableSet);
                        auto value = b.emitPackAnyValue(raw, one);
                        param = b.emitMakeTaggedUnion(ty, x, y, value);
                    }
                    emit(tableTag, kIROp_GetTagFromTaggedUnion, {param});
                    emit(typeTag, kIROp_GetTypeTagFromTaggedUnion, {param});
                    emit(raw, kIROp_GetValueFromTaggedUnion, {param});
                    b.emitReturn();
                }
                else if (mode <= 37)
                {
                    auto base = b.getPtrType(iface);
                    auto dest = b.getPtrType(ty);
                    auto param = begin(base);
                    auto ptr =
                        emit(dest, kIROp_CastInterfaceToTaggedUnionPtr, {param, tableSet, typeSet});
                    auto value = b.emitLoad(ty, ptr);
                    if (mode >= 36)
                        b.emitStore(ptr, value);
                    b.emitReturn();
                }
                else
                {
                    begin(ty);
                    b.emitReturn();
                }
                std::cout << lowerTaggedUnionTypes(m, &sink) << "\n";
            }
            else
            {
                b.addSequentialIDDecoration(a, 3);
                b.addSequentialIDDecoration(c, 9);
                if (mode == 41 || mode == 47)
                    b.addDecoration(iface, kIROp_ComInterfaceDecoration);
                if (mode == 42)
                    b.addDecoration(iface, kIROp_BuiltinDecoration);
                if (mode == 43 || mode == 44)
                    b.addDecoration(iface, kIROp_AnyValueSizeDecoration, b.getIntValue(24));
                IRType* input = iface;
                if (mode == 45 || mode == 46)
                {
                    IRType* payload =
                        mode == 45 ? i : static_cast<IRType*>(b.getArrayType(f, b.getIntValue(8)));
                    input = b.getBoundInterfaceType(iface, payload, a);
                }
                if (mode == 48)
                    input = b.getType(kIROp_NativePtrType, iface);
                if (mode == 49)
                    input = b.getType(kIROp_ComPtrType, iface);
                if (mode == 50)
                    input = b.getType(kIROp_RTTIHandleType);
                if (mode == 51)
                    input = b.getType(kIROp_WitnessTableIDType, iface);
                if (mode == 52)
                    input = u;
                auto param = begin(input);
                if (mode == 40 || mode == 41 || mode == 43 || mode == 49)
                {
                    auto ty = b.emitExtractExistentialType(param);
                    b.emitExtractExistentialWitnessTable(param);
                    b.emitExtractExistentialValue(ty, param);
                }
                else if (mode == 44 || mode == 52)
                {
                    auto seq = b.getIntValue(u, 3);
                    emit(
                        iface,
                        kIROp_CreateExistentialObject,
                        {mode == 52 ? static_cast<IRInst*>(param) : seq, two});
                }
                else if (mode == 45 || mode == 46)
                    emit(i, kIROp_GetValueFromBoundInterface, {param});
                else if (mode == 47 || mode == 53)
                    emit(b.getBoolType(), kIROp_IsType, {param, a, f, c});
                else if (mode == 50 || mode == 51)
                    b.emitGetSequentialIDInst(param);
                else if (mode == 54)
                    b.emitGetSequentialIDInst(a);
                b.emitReturn();
                std::cout << lowerExistentials(m, &target, &sink) << "\n";
            }
            std::cout << sink.getErrorCount() << "\n";
            std::cout.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
            showFunction(root, sources);
        }
    return 0;
}

int main(int argc, char** argv)
{
    if (argc >= 3 && std::strcmp(argv[1], "test-tools") == 0)
        return exerciseTestTools(argc, argv);
    if (argc == 2 && std::strcmp(argv[1], "emitter-base") == 0)
        return exerciseEmitterBase();
    if (argc == 2 && std::strcmp(argv[1], "ir-parameter-rewrites") == 0)
        return exerciseParameterRewrites();
    if (argc == 2 && std::strcmp(argv[1], "ir-enum-copy") == 0)
        return exerciseEnumAndLogicalCopies();
    if (argc == 2 && std::strcmp(argv[1], "ir-ray-locations") == 0)
        return exerciseRayLocations();
    if (argc == 2 && std::strcmp(argv[1], "ir-native-calls") == 0)
        return exerciseNativeCalls();
    if (argc == 2 && std::strcmp(argv[1], "ir-com-interfaces") == 0)
        return exerciseComInterfaces();
    if (argc == 2 && std::strcmp(argv[1], "ir-bit-expand") == 0)
        return exerciseBitExpand();
    if (argc == 2 && std::strcmp(argv[1], "ir-conditional-errors") == 0)
        return exerciseConditionalAndErrors();
    if (argc == 2 && std::strcmp(argv[1], "ir-resource-heap") == 0)
        return exerciseResourceHeap();
    if (argc == 2 && std::strcmp(argv[1], "ir-composite-select") == 0)
        return exerciseCompositeSelect();
    if (argc == 2 && std::strcmp(argv[1], "ir-shape-legalization") == 0)
        return exerciseShapeLegalization();
    if (argc == 2 && std::strcmp(argv[1], "ir-buffer-coop") == 0)
        return exerciseBufferAndCoop();
    if (argc == 2 && std::strcmp(argv[1], "ir-store-legalization") == 0)
        return exerciseStoreLegalization();
    if (argc == 2 && std::strcmp(argv[1], "ir-stage-caps") == 0)
        return exerciseStageCaps();
    if (argc == 2 && std::strcmp(argv[1], "ir-regions-resources") == 0)
        return exerciseRegionResources();
    if (argc == 2 && std::strcmp(argv[1], "ir-lifetimes") == 0)
        return exerciseLifetime();
    if (argc == 2 && std::strcmp(argv[1], "ir-autodiff-parameters") == 0)
        return exerciseAutodiffParameters();
    if (argc == 2 && std::strcmp(argv[1], "ir-upcasts") == 0)
        return exerciseUpcasts();
    if (argc == 2 && std::strcmp(argv[1], "ir-matrix-buffers") == 0)
        return exerciseMatrixBuffers();
    if (argc == 2 && std::strcmp(argv[1], "ir-address-elimination") == 0)
        return exerciseAddressElimination();
    if (argc == 2 && std::strcmp(argv[1], "ir-loop-scopes") == 0)
        return exerciseLoopScopes();
    if (argc == 2 && std::strcmp(argv[1], "ir-combined-samplers") == 0)
        return exerciseCombinedSamplers();
    if (argc == 2 && std::strcmp(argv[1], "ir-entry-decorations") == 0)
        return exerciseEntryDecorations();
    if (argc == 2 && std::strcmp(argv[1], "ir-optional-types") == 0)
        return exerciseOptionalTypes();
    if (argc == 2 && std::strcmp(argv[1], "ir-cleanup-void") == 0)
        return exerciseVoidCleanup();
    if (argc == 2 && std::strcmp(argv[1], "ir-function-properties") == 0)
        return exerciseFuncProperties();
    if (argc == 2 && std::strcmp(argv[1], "ir-binary-ops") == 0)
        return exerciseBinaryOps();
    if (argc == 2 && std::strcmp(argv[1], "ir-phi-registers") == 0)
        return exercisePhiAllocation();
    if (argc == 2 && std::strcmp(argv[1], "ir-value-extraction") == 0)
        return exerciseValueExtraction();
    if (argc == 2 && std::strcmp(argv[1], "ir-bit-casts") == 0)
        return exerciseBitCasts();
    if (argc == 2 && std::strcmp(argv[1], "ir-bind-existentials") == 0)
        return exerciseExistentialSlots();
    if (argc == 2 && std::strcmp(argv[1], "ir-debug-stores") == 0)
        return exerciseDebugStores();
    if (argc == 2 && std::strcmp(argv[1], "ir-selection-warnings") == 0)
        return exerciseSelectionWarnings();
    if (argc == 2 && std::strcmp(argv[1], "ir-invert-loops") == 0)
        return exerciseLoopInversion();
    if (argc == 2 && std::strcmp(argv[1], "ir-tuples") == 0)
        return exerciseTuples();
    if (argc == 2 && std::strcmp(argv[1], "ir-any-value") == 0)
        return exerciseAnyValue();
    if (argc == 2 && std::strcmp(argv[1], "ir-cuda-storage") == 0)
        return exerciseCudaStorage();
    if (argc == 2 && std::strcmp(argv[1], "ir-globals") == 0)
        return exerciseGlobalValues();
    if (argc == 2 && std::strcmp(argv[1], "ir-matrices") == 0)
        return exerciseMatrixTypes();
    if (argc == 3 && std::strcmp(argv[1], "ir-cfg-simplify") == 0)
        return exerciseSimplifyCfg(std::atoi(argv[2]));
    if (argc == 2 && std::strcmp(argv[1], "ir-single-return") == 0)
        return exerciseSingleReturn();
    if (argc == 2 && std::strcmp(argv[1], "ir-redundancy") == 0)
        return exerciseRedundancy();
    if (argc == 2 && std::strcmp(argv[1], "ir-deferred-loads") == 0)
        return exerciseDeferredLoads();
    if (argc == 2 && std::strcmp(argv[1], "ir-ssa") == 0)
        return exerciseSSA();
    if (argc == 2 && std::strcmp(argv[1], "ir-switch-threading") == 0)
        return exerciseSwitchThreading();
    if (argc == 2 && std::strcmp(argv[1], "ir-sccp") == 0)
        return exerciseSCCP();
    if (argc == 2 && std::strcmp(argv[1], "ir-peephole") == 0)
        return exercisePeephole();
    if (argc == 2 && std::strcmp(argv[1], "ir-simplification") == 0)
        return exerciseSimplification();
    if (argc == 2 && std::strcmp(argv[1], "ir-loop-unroll") == 0)
        return exerciseLoopUnroll();
    if (argc == 2 && std::strcmp(argv[1], "ir-multilevel-break") == 0)
        return exerciseMultiLevelBreak();
    if (argc == 2 && std::strcmp(argv[1], "ir-call-specialization") == 0)
        return exerciseCallSpecialization();
    if (argc == 2 && std::strcmp(argv[1], "ir-undefined-handles") == 0)
        return exerciseUndefinedHandles();
    if (argc == 2 && std::strcmp(argv[1], "ir-address-spaces") == 0)
        return exerciseAddressSpaces();
    if (argc == 2 && std::strcmp(argv[1], "ir-any-value-marshalling") == 0)
        return exerciseAnyValueMarshalling();
    if (argc == 2 && std::strcmp(argv[1], "ir-packed-lowering") == 0)
        return exercisePackedLowering();
    if (argc == 2 && std::strcmp(argv[1], "ir-unsupported-inst") == 0)
        return exerciseUnsupportedInst();
    if (argc == 2 && std::strcmp(argv[1], "ir-constexpr") == 0)
        return exerciseConstExpr();
    if (argc == 2 && std::strcmp(argv[1], "ir-explicit-global-init") == 0)
        return exerciseExplicitGlobalInit();
    if (argc == 2 && std::strcmp(argv[1], "ir-liveness") == 0)
        return exerciseLiveness();
    if (argc == 2 && std::strcmp(argv[1], "ir-non-uniform-index") == 0)
        return exerciseNonUniformIndex();
    if (argc == 2 && std::strcmp(argv[1], "ir-simplify-for-emit") == 0)
        return exerciseSimplifyForEmit();
    if (argc == 2 && std::strcmp(argv[1], "ir-cuda-loads") == 0)
        return exerciseCudaLoads();
    if (argc == 2 && std::strcmp(argv[1], "ir-region-tree") == 0)
        return exerciseRegionTree();
    if (argc == 2 && std::strcmp(argv[1], "ir-region-scoping") == 0)
        return exerciseRegionScoping();
    if (argc == 2 && std::strcmp(argv[1], "source-writer") == 0)
        return exerciseSourceWriter();
    if (argc == 2 && std::strcmp(argv[1], "ir-obfuscate-loc") == 0)
        return exerciseObfuscatedLocs();
    if (argc == 2 && std::strcmp(argv[1], "hlsl-prelude") == 0)
        return exerciseHlslPrelude();
    if (argc == 2 && std::strcmp(argv[1], "ir-select-resources") == 0)
        return exerciseResourceSelections();
    if (argc == 2 && std::strcmp(argv[1], "ir-inline") == 0)
        return exerciseInlining();
    if (argc == 2 && std::strcmp(argv[1], "ir-resource-usage") == 0)
        return exerciseResourceUsage();
    if (argc == 2 && std::strcmp(argv[1], "ir-lower-out") == 0)
        return exerciseOutParameters();
    if (argc == 2 && std::strcmp(argv[1], "ir-cooperation") == 0)
        return exerciseCooperation();
    if (argc == 2 && std::strcmp(argv[1], "ir-binding-queries") == 0)
        return exerciseBindingQueries();
    if (argc == 2 && std::strcmp(argv[1], "ir-ray-payloads") == 0)
        return exerciseRayPayloads();
    if (argc == 2 && std::strcmp(argv[1], "ir-active-mask") == 0)
        return exerciseActiveMask();
    if (argc == 2 && std::strcmp(argv[1], "ir-uninitialized-uses") == 0)
        return exerciseUninitializedUses();
    if (argc == 2 && std::strcmp(argv[1], "ir-resource-globals") == 0)
        return exerciseResourceGlobals();
    if (argc == 2 && std::strcmp(argv[1], "ir-byte-address") == 0)
        return exerciseByteAddress();
    if (argc == 2 && std::strcmp(argv[1], "ir-buffer-elements") == 0)
        return exerciseBufferElements();
    if (argc == 2 && std::strcmp(argv[1], "ir-cpu-resources") == 0)
        return exerciseCPUResources();
    if (argc == 2 && std::strcmp(argv[1], "ir-append-consume") == 0)
        return exerciseAppendConsume();
    if (argc == 2 && std::strcmp(argv[1], "ir-metadata") == 0)
        return exerciseMetadata();
    if (argc == 2 && std::strcmp(argv[1], "ir-coverage") == 0)
        return exerciseCoverage();
    if (argc == 2 && std::strcmp(argv[1], "ir-global-uniforms") == 0)
        return exerciseGlobalUniforms();
    if (argc == 2 && std::strcmp(argv[1], "ir-varyings") == 0)
        return exerciseVaryings();
    if (argc == 2 && std::strcmp(argv[1], "ir-torch-bindings") == 0)
        return exerciseTorchBindings();
    if (argc == 2 && std::strcmp(argv[1], "ir-dynamic-dispatch") == 0)
        return exerciseDynamicDispatch();
    if (argc == 2 && std::strcmp(argv[1], "ir-resources") == 0)
        return exerciseResources();
    if (argc == 2 && std::strcmp(argv[1], "ir-hlsl") == 0)
        return exerciseHlsl();
    if (argc == 2 && std::strcmp(argv[1], "ir-functions") == 0)
        return exerciseFunctions();
    if (argc == 2 && std::strcmp(argv[1], "ir-switch") == 0)
        return exerciseSwitch();
    if (argc == 2 && std::strcmp(argv[1], "ir-outputs") == 0)
        return exerciseOutputs();
    if (argc == 2 && std::strcmp(argv[1], "ir-params") == 0)
        return exerciseParams();
    if (argc == 2 && std::strcmp(argv[1], "ir-size") == 0)
        return exerciseSize();
    if (argc == 2 && std::strcmp(argv[1], "ir-layout") == 0)
        return exerciseLayout();
    if (argc == 2 && std::strcmp(argv[1], "ir-flow") == 0)
        return exerciseFlow();
    if (argc == 2 && std::strcmp(argv[1], "ir-validate") == 0)
        return exerciseValidate();
    if (argc == 2 && std::strcmp(argv[1], "ir-checks") == 0)
        return exerciseChecks();
    if (argc == 2 && std::strcmp(argv[1], "ir-strip") == 0)
        return exerciseStrip();
    if (argc == 2 && std::strcmp(argv[1], "ir-signatures") == 0)
        return exerciseSignatures();
    if (argc == 2 && std::strcmp(argv[1], "ir-sets") == 0)
        return exerciseSets();
    if (argc == 2 && std::strcmp(argv[1], "legal-types") == 0)
        return exerciseLegalTypes();
    if (argc == 2 && std::strcmp(argv[1], "legal-layout") == 0)
        return exerciseLegalLayout();
    if (argc == 2 && std::strcmp(argv[1], "decorated-types") == 0)
        return exerciseDecoratedTypes();
    if (argc == 2 && std::strcmp(argv[1], "def-use") == 0)
        return exerciseDefUse();
    if (argc == 2 && std::strcmp(argv[1], "thread-groups") == 0)
        return exerciseThreadGroups();
    if (argc == 2 && std::strcmp(argv[1], "write") == 0)
        return writeModule();
    if (argc == 2 && std::strcmp(argv[1], "read") == 0)
        return readModule();
    if (argc == 2 && std::strcmp(argv[1], "builder") == 0)
        return exerciseBuilder();
    if (argc == 2 && std::strcmp(argv[1], "structured-builder") == 0)
        return exerciseStructuredBuilder();
    if (argc == 2 && std::strcmp(argv[1], "casts") == 0)
        return exerciseCasts();
    if (argc == 2 && std::strcmp(argv[1], "declarations") == 0)
        return exerciseDeclarations();
    if (argc == 2 && std::strcmp(argv[1], "control-flow") == 0)
        return exerciseControlFlow();
    if (argc == 2 && std::strcmp(argv[1], "dominators") == 0)
        return exerciseDominators();
    if (argc == 2 && std::strcmp(argv[1], "storage-and-asm") == 0)
        return exerciseStorageAndAsm();
    if (argc == 2 && std::strcmp(argv[1], "layouts") == 0)
        return exerciseLayouts();
    if (argc == 2 && std::strcmp(argv[1], "ir-dump") == 0)
        return exerciseIrDump();
    if (argc == 2 && std::strcmp(argv[1], "side-effects") == 0)
        return exerciseSideEffects();
    if (argc == 2 && std::strcmp(argv[1], "target-intrinsics") == 0)
        return exerciseTargetIntrinsics();
    if (argc == 2 && std::strcmp(argv[1], "ir-diagnostics") == 0)
        return exerciseIrDiagnostics();
    if (argc == 2 && std::strcmp(argv[1], "address-aliasing") == 0)
        return exerciseAddressAliasing();
    if (argc == 2 && std::strcmp(argv[1], "address-effects") == 0)
        return exerciseAddressEffects();
    if (argc == 2 && std::strcmp(argv[1], "ir-utilities") == 0)
        return exerciseIrUtilities();
    if (argc == 2 && std::strcmp(argv[1], "resource-types") == 0)
        return exerciseResourceTypes();
    if (argc == 2 && std::strcmp(argv[1], "ir-cloning") == 0)
        return exerciseIrCloning();
    if (argc == 2 && std::strcmp(argv[1], "generic-migration") == 0)
        return exerciseGenericMigration();
    if (argc == 2 && std::strcmp(argv[1], "dead-code") == 0)
        return exerciseDeadCode();
    return 1;
}
