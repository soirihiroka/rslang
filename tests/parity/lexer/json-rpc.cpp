// Native JSON-RPC wire checks for 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-json-native.h"
#include "compiler-core/slang-json-rpc.h"
#include "compiler-core/slang-test-server-protocol.h"

#include <iostream>
#include <string>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;
template<typename T>
void record(JSONContainer* container, DiagnosticSink& sink, const JSONValue& root)
{
    T value{};
    auto status = JSONRPCUtil::convertToNative(container, root, &sink, value);
    std::cout << ' ' << status;
    if (SLANG_FAILED(status))
        return;
    if constexpr (requires { value.isValid(); })
    {
        std::cout << ' ' << value.isValid();
        auto map = JSONNativeUtil::getTypeFuncsMap();
        NativeToJSONConverter converter(container, &map, &sink);
        JSONValue json;
        auto result = converter.convert(GetRttiInfo<T>::get(), &value, json);
        std::cout << ' ' << result << ' ';
        if (SLANG_SUCCEEDED(result))
        {
            JSONWriter writer(JSONWriter::IndentationStyle::Allman);
            container->traverseRecursively(json, &writer);
            writeHex(writer.getBuilder().getUnownedSlice());
        }
    }
    else
    {
        StringBuilder out;
        auto result = JSONRPCUtil::convertToJSON(&value, &sink, out);
        std::cout << ' ' << result << ' ';
        writeHex(out.getUnownedSlice());
    }
}
} // namespace

void writeRpcCases()
{
    using namespace Slang;
    using namespace TestServerProtocol;
    for (auto key :
         {JSONRPC::jsonRpc,
          JSONRPC::jsonRpcVersion,
          JSONRPC::id,
          ExecuteUnitTestArgs::g_methodName,
          ExecuteToolTestArgs::g_methodName,
          QuitArgs::g_methodName})
    {
        writeHex(key);
        std::cout << '\n';
    }
    std::string line;
    while (std::getline(std::cin, line))
    {
        SourceManager manager;
        manager.initialize(nullptr, nullptr);
        DiagnosticSink sink(&manager, nullptr);
        sink.setFlags(0);
        RefPtr<JSONContainer> container(new JSONContainer(&manager));
        JSONValue root;
        auto status = JSONRPCUtil::parseJSON(
            UnownedStringSlice(line.data() + 1, line.size() - 1),
            container,
            &sink,
            root);
        std::cout << status;
        if (SLANG_SUCCEEDED(status))
        {
            auto type = JSONRPCUtil::getMessageType(container, root);
            auto id = JSONRPCUtil::getId(container, root);
            std::cout << ' ' << int(type) << ' ' << int(id.getKind()) << ' ' << JSONRPC::isIdOk(id);
            switch (line[0])
            {
            case 'u':
                record<ExecuteUnitTestArgs>(container, sink, root);
                break;
            case 't':
                record<ExecuteToolTestArgs>(container, sink, root);
                break;
            case 'x':
                record<TestServerProtocol::ExecutionResult>(container, sink, root);
                break;
            default:
                switch (type)
                {
                case JSONRPCMessageType::Call:
                    record<JSONRPCCall>(container, sink, root);
                    break;
                case JSONRPCMessageType::Error:
                    record<JSONRPCErrorResponse>(container, sink, root);
                    break;
                case JSONRPCMessageType::Result:
                    record<JSONResultResponse>(container, sink, root);
                    break;
                default:
                    break;
                }
            }
        }
        std::cout << ' ' << sink.getErrorCount() << ' ';
        writeHex(sink.outputBuffer.getUnownedSlice());
        std::cout << '\n';
    }
}
