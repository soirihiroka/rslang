// Compare Slang process flags, pipe bytes, environment and signed statuses.
// Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-process-util.h"

#include <iostream>

void writeHex(Slang::UnownedStringSlice bytes);
void writeProcessCases(const char* path)
{
    using namespace Slang;
    CommandLine cmd;
    cmd.m_executableLocation.setPath(path);
    cmd.addArg("emit");
    ExecuteResult res;
    auto status = ProcessUtil::execute(cmd, res);
    std::cout << status << ' ' << res.resultCode << ' ';
    writeHex(res.standardOutput.getUnownedSlice());
    std::cout << ' ';
    writeHex(res.standardError.getUnownedSlice());
    std::cout << '\n';
    for (const char* mode : {"echo", "unreadable", "locale", "emit"})
    {
        cmd.m_args.clear();
        cmd.addArg(mode);
        cmd.addArg("a b");
        const auto flags =
            String(mode) == "unreadable"
                ? Process::Flag::UnreadableStdin | Process::Flag::DisableStdErrRedirection
                : Process::Flag::AttachDebugger;
        RefPtr<Process> p;
        if (SLANG_FAILED(Process::create(cmd, flags, p)))
            std::abort();
        auto* input = p->getStream(StdStreamType::In);
        std::cout << (input != nullptr) << (p->getStream(StdStreamType::ErrorOut) != nullptr)
                  << ' ';
        if (String(mode) == "echo")
        {
            std::cout << input->write("a\0bc", 4) << ' ';
        }
        List<Byte> out, err;
        status = ProcessUtil::readUntilTermination(p, &out, &err);
        std::cout << status << ' ' << p->getReturnValue() << ' ' << p->getTerminationSignal()
                  << ' ';
        if (out.getCount())
            writeHex(UnownedStringSlice((const char*)out.begin(), out.getCount()));
        std::cout << ' ';
        if (err.getCount())
            writeHex(UnownedStringSlice((const char*)err.begin(), err.getCount()));
        std::cout << '\n';
    }
    cmd.m_args.clear();
    cmd.addArg("wait");
    for (bool force : {false, true})
    {
        RefPtr<Process> p;
        if (SLANG_FAILED(Process::create(cmd, 0, p)))
            std::abort();
        std::cout << p->waitForTermination(0) << ' ';
        if (force)
            p->kill(73);
        else
            p->terminate(73);
        std::cout << p->waitForTermination(5000) << ' ' << p->getReturnValue() << ' '
                  << p->getTerminationSignal() << '\n';
    }
}
