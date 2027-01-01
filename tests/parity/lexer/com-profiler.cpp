// Pinned ISlangProfiler ABI and summary from Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-performance-profiler.h"
#include "slang-com-ptr.h"

#include <cstring>
#include <string>

using namespace Slang;

extern "C" void inspectProfiler(ISlangProfiler* profiler, uint64_t* result)
{
    *result++ = profiler->addRef();
    *result++ = profiler->release();
    const SlangUUID ids[] = {ISlangProfiler::getTypeGuid(), ISlangUnknown::getTypeGuid(), {}};
    for (const auto& id : ids)
    {
        void* sentinel = result;
        void* found = sentinel;
        const auto status = profiler->queryInterface(id, &found);
        *result++ = uint32_t(status);
        *result++ = SLANG_SUCCEEDED(status) ? found == profiler : found == sentinel;
        if (SLANG_SUCCEEDED(status))
            static_cast<ISlangUnknown*>(found)->release();
    }
    *result++ = profiler->getEntryCount();
    for (uint32_t i : {0u, 1u, 2u, 3u, 4u, 5u, UINT32_MAX})
    {
        auto name = profiler->getEntryName(i);
        *result++ = name != nullptr;
        *result++ = name ? strlen(name) : 0;
        *result++ = name ? uint8_t(name[0]) : 0;
        *result++ = profiler->getEntryInvocationTimes(i);
        // Only entry 3 has exited. A fixed offset keeps this independent of scheduling.
        *result++ = i == 3 ? profiler->getEntryTimeMS(i) >= 2500 : profiler->getEntryTimeMS(i) == 0;
    }
}

extern "C" size_t inspectNativeProfiler(uint64_t* result, char* output, size_t size)
{
    auto* p = PerformanceProfiler::getProfiler();
    p->dispose();
    char a[] = "repeat", b[] = "repeat";
    std::string longName(600, 'z');
    for (int i = 0; i < 50; i++)
        p->enterFunction(a);
    for (int i = 0; i < 51; i++)
        p->enterFunction(b);
    p->enterFunction(longName.c_str());
    auto ctx = p->enterFunction("timed");
    p->enterFunction("");
    StringBuilder out;
    out << "prefix\n";
    p->getResult(out);
    ctx.startTime -= std::chrono::milliseconds(2500);
    p->exitFunction(ctx);
    ComPtr<ISlangProfiler> snapshot(new SlangProfiler(p));
    p->clear();
    p->getResult(out);
    p->dispose();
    inspectProfiler(snapshot, result);
    {
        SLANG_PROFILE;
    }
    {
        SLANG_PROFILE;
    }
    SlangProfiler scopes(p);
    result[44] = scopes.getEntryCount();
    result[45] = scopes.getEntryInvocationTimes(0);
    result[46] = strcmp(scopes.getEntryName(0), __func__) == 0;
    p->dispose();
    if (out.getLength() <= size)
        memcpy(output, out.getBuffer(), out.getLength());
    return out.getLength();
}
