#pragma once

#include "unit-test/slang-unit-test.h"

#include <atomic>
#include <iostream>

extern "C" IUnitTestModule* slangUnitTestGetModule();

class ProbeTestReporter : public ITestReporter
{
public:
    std::atomic<bool> passed{true};

    SLANG_NO_THROW void SLANG_MCALL startTest(const char* name) override { std::cout << name << '\n'; }
    SLANG_NO_THROW void SLANG_MCALL endTest() override {}
    SLANG_NO_THROW void SLANG_MCALL addExecutionTime(double) override {}
    SLANG_NO_THROW void SLANG_MCALL message(TestMessageType type, const char* message) override
    {
        std::cerr << message << '\n';
        if (type != TestMessageType::Info)
            passed.store(false, std::memory_order_relaxed);
    }
    SLANG_NO_THROW void SLANG_MCALL addResult(TestResult result) override
    {
        if (result == TestResult::Ignored)
        {
            std::cout << "  skipped" << '\n';
            return;
        }
        if (result != TestResult::Pass)
            passed.store(false, std::memory_order_relaxed);
    }
    SLANG_NO_THROW void SLANG_MCALL
    addResultWithLocation(TestResult result, const char* text, const char* file, int line) override
    {
        if (result != TestResult::Pass)
            std::cerr << file << ':' << line << ": " << text << '\n';
        addResult(result);
    }
    SLANG_NO_THROW void SLANG_MCALL
    addResultWithLocation(bool result, const char* text, const char* file, int line) override
    {
        addResultWithLocation(result ? TestResult::Pass : TestResult::Fail, text, file, line);
    }
};

inline int runUpstreamUnitTests(const char* executableDirectory = nullptr)
{
    auto* module = slangUnitTestGetModule();
    if (!module->getTestCount())
        return 1;

    ProbeTestReporter reporter;
    UnitTestContext context{};
    context.executableDirectory = executableDirectory;
    module->setTestReporter(&reporter);
    for (SlangInt i = 0; i < module->getTestCount(); ++i)
    {
        reporter.startTest(module->getTestName(i));
        module->getTestFunc(i)(&context);
        reporter.endTest();
    }
    module->setTestReporter(nullptr);
    return reporter.passed.load(std::memory_order_relaxed) ? 0 : 1;
}
