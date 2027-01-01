// Native packet and JSON-RPC connection comparison at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-json-rpc-connection.h"

#include <iostream>
#include <iterator>
#include <string>
void writeHex(Slang::UnownedStringSlice bytes);

void writeConnectionCases()
{
    using namespace Slang;
    using TestServerProtocol::ExecuteToolTestArgs;
    using Style = JSONRPCConnection::CallStyle;
    const std::string input(std::istreambuf_iterator<char>(std::cin), {});
    RefPtr<Stream> source = new MemoryStreamBase(FileAccess::Read, input.data(), input.size());
    RefPtr<BufferedReadStream> reader = new BufferedReadStream(source);
    RefPtr<OwnedMemoryStream> writer = new OwnedMemoryStream(FileAccess::Write);
    RefPtr<HTTPPacketConnection> packets = new HTTPPacketConnection(reader, writer);
    RefPtr<JSONRPCConnection> rpc = new JSONRPCConnection();
    rpc->init(packets);
    auto log = [](SlangResult result) { std::cout << result << ' '; };
    ExecuteToolTestArgs tool;
    tool.toolName = "probe";
    tool.args.add(String("-O2"));
    const auto id = JSONValue::makeInt(12);
    log(rpc->sendCall(toSlice("notify")));
    log(rpc->sendCall(toSlice("tool"), &tool, id));
    log(rpc->sendCall(Style::Object, toSlice("tool"), &tool, id));
    log(rpc->sendResult(&tool, id));
    log(rpc->sendNullResult(id));
    log(rpc->sendError(JSONRPC::ErrorCode::InvalidParams, toSlice("invalid"), id));
    std::cout << '\n';
    for (int i = 0; i < 4; ++i)
    {
        log(i == 1 ? rpc->tryReadMessage() : rpc->waitForResult(100));
        auto type = rpc->getMessageType();
        std::cout << int(rpc->getReadError()) << ' ' << rpc->hasMessage() << ' ' << int(type) << ' '
                  << rpc->isActive() << ' ';
        if (rpc->hasMessage())
        {
            auto key = rpc->getCurrentMessageId();
            std::cout << int(key.getKind()) << ' ';
            if (type == JSONRPCMessageType::Call)
            {
                JSONRPCCall call;
                log(rpc->getRPCOrSendError(&call));
                if (call.method == toSlice("wrap"))
                {
                    ExecuteToolTestArgs args;
                    log(rpc->checkArrayObjectWrap(
                        call.params,
                        GetRttiInfo<ExecuteToolTestArgs>::get(),
                        &args,
                        key));
                    log(rpc->sendResult(&args, key));
                }
                else if (call.method == toSlice("tool"))
                {
                    ExecuteToolTestArgs args;
                    log(rpc->toNativeArgsOrSendError(call.params, &args, key));
                    log(rpc->sendResult(&args, key));
                }
                else if (call.method == toSlice("validate"))
                {
                    JSONRPCCall nested;
                    log(rpc->toValidNativeOrSendError(call.params, &nested, key));
                }
            }
            else if (type == JSONRPCMessageType::Result)
            {
                int32_t value = -1;
                log(rpc->getMessageOrSendError(&value));
                std::cout << value << ' ';
            }
            else
            {
                JSONRPCErrorResponse error;
                log(rpc->getRPCOrSendError(&error));
            }
        }
        std::cout << rpc->getSink()->getErrorCount() << ' ';
        writeHex(rpc->getSink()->outputBuffer.getUnownedSlice());
        std::cout << '\n';
    }
    auto wire = writer->getContents();
    writeHex(UnownedStringSlice((const char*)wire.begin(), wire.getCount()));
    std::cout << '\n';
}
