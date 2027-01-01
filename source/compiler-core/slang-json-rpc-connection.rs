// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-rpc-connection.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::{DiagnosticArg, DiagnosticSink},
    http::{self, HttpPacketConnection, ReadState},
    include_system::{FAIL, SlangResult},
    json_diagnostics::ARGS_ARE_INVALID,
    json_lexer::JsonLexer,
    json_native::{
        Conversion, ConversionError, JsonToNative, NativeJson, NativeStringSlice, NativeToJson,
    },
    json_rpc::{
        self, Call, ErrorCode, ErrorResponse, MessageType, ResultResponse, RpcError, RpcInt,
    },
    json_value::{JsonContainer, JsonKind, JsonValue, PersistentJsonValue},
    process_util::Process,
    source_loc::{SourceLoc, SourceManager},
    stream::{BufferedReadStream, StdStreamType},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum ReadError {
    #[default]
    None,
    ConnectionClosed,
    Transport,
    Protocol,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum CallStyle {
    #[default]
    Default,
    Object,
    Array,
}

pub struct JsonRpcConnection<'a> {
    connection: Option<HttpPacketConnection<'a>>,
    process: Option<Process>,
    read_error: ReadError,
    source: SourceManager,
    sink: DiagnosticSink,
    container: JsonContainer,
    root: JsonValue,
    default_call_style: CallStyle,
}

fn status(result: SlangResult) -> Conversion {
    if result < 0 {
        Err(ConversionError::Status(result))
    } else {
        Ok(())
    }
}

impl<'a> JsonRpcConnection<'a> {
    pub fn new(
        connection: HttpPacketConnection<'a>,
        style: CallStyle,
        process: Option<Process>,
    ) -> Self {
        let source = SourceManager::new(None, None);
        let sink = DiagnosticSink::new(
            Some(source.clone()),
            Some(JsonLexer::calculate_lexeme_location),
        );
        let container = JsonContainer::new(Some(source.clone()));
        Self {
            connection: Some(connection),
            process,
            read_error: ReadError::None,
            source,
            sink,
            container,
            root: JsonValue::default(),
            default_call_style: if style == CallStyle::Default {
                CallStyle::Array
            } else {
                style
            },
        }
    }

    pub fn with_std_streams(
        style: CallStyle,
        process: Option<Process>,
    ) -> Result<Self, SlangResult> {
        let reader = BufferedReadStream::new(Some(Process::std_stream(StdStreamType::In)?));
        let writer = Process::std_stream(StdStreamType::Out)?;
        Ok(Self::new(
            HttpPacketConnection::owned(reader, writer),
            style,
            process,
        ))
    }

    pub fn sink(&mut self) -> &mut DiagnosticSink {
        &mut self.sink
    }
    pub fn container(&mut self) -> &mut JsonContainer {
        &mut self.container
    }
    pub fn underlying_connection(&mut self) -> Option<&mut HttpPacketConnection<'a>> {
        self.connection.as_mut()
    }
    pub fn process(&mut self) -> Option<&mut Process> {
        self.process.as_mut()
    }
    pub fn persistent_value(&self, value: &JsonValue) -> PersistentJsonValue {
        PersistentJsonValue::at_location(value, Some(&self.container), SourceLoc::default())
    }
    pub fn clear_buffers(&mut self) {
        self.source.reset();
        self.sink.reset();
        self.container.reset();
        self.root.reset();
    }
    pub fn is_active(&mut self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(HttpPacketConnection::is_active)
            && self.process.as_mut().is_none_or(|p| !p.is_terminated())
    }
    pub fn read_error(&self) -> ReadError {
        self.read_error
    }
    pub fn has_message(&self) -> bool {
        self.root.is_valid()
    }
    pub fn message_type(&self) -> MessageType {
        json_rpc::get_message_type(&self.container, &self.root)
    }
    pub fn current_message_id(&self) -> JsonValue {
        assert!(self.has_message());
        json_rpc::get_id(&self.container, &self.root)
    }

    /// Return the released process so its owner can inspect the final exit status.
    pub fn disconnect(&mut self) -> Option<Process> {
        const TIMEOUT_MS: isize = 1000;
        let mut released = self.process.take();
        if let Some(process) = &mut released {
            if !process.is_terminated() {
                if self.connection.is_some()
                    && self.send_call(b"quit", &JsonValue::default()).is_ok()
                {
                    process.wait_for_termination(TIMEOUT_MS);
                }
                if !process.is_terminated() {
                    process.terminate(0);
                    process.wait_for_termination(TIMEOUT_MS);
                }
                if !process.is_terminated() {
                    process.kill(-1);
                }
            }
        }
        self.connection = None;
        released
    }

    pub fn send_rpc(&mut self, data: &dyn NativeJson) -> Conversion {
        let bytes = json_rpc::encode_in(&mut self.container, data, &mut self.sink)?;
        let connection = self
            .connection
            .as_mut()
            .ok_or(ConversionError::Status(FAIL))?;
        status(connection.write(&bytes))
    }
    pub fn send_error(&mut self, code: ErrorCode, id: &JsonValue) -> Conversion {
        let message = self.sink.output().to_vec();
        self.send_error_message(code, &message, id)
    }
    pub fn send_error_message(
        &mut self,
        code: ErrorCode,
        message: &[u8],
        id: &JsonValue,
    ) -> Conversion {
        self.send_rpc(&ErrorResponse {
            error: RpcError {
                code: code as RpcInt,
                message: NativeStringSlice(message.to_vec()),
            },
            id: id.clone(),
            ..Default::default()
        })
    }

    pub fn check_array_object_wrap(
        &mut self,
        args: &JsonValue,
        dst: &mut dyn NativeJson,
        id: &JsonValue,
    ) -> Conversion {
        if args.kind() == JsonKind::Array && dst.record_name().is_some() {
            let [only] = self.container.get_array(args) else {
                return Ok(());
            };
            let item = only.clone();
            self.to_native_or_send_error(&item, dst, id)
        } else {
            self.to_native_or_send_error(args, dst, id)
        }
    }
    pub fn to_native_args_or_send_error(
        &mut self,
        args: &JsonValue,
        dst: &mut dyn NativeJson,
        id: &JsonValue,
    ) -> Conversion {
        if args.kind() != JsonKind::Array || dst.record_name().is_none() {
            return self.to_native_or_send_error(args, dst, id);
        }
        let result = dst.read_args(
            args,
            &mut JsonToNative {
                container: &mut self.container,
                sink: &mut self.sink,
            },
        );
        self.respond_on_failure(result, ErrorCode::InvalidRequest, id)
    }
    pub fn to_native_or_send_error(
        &mut self,
        value: &JsonValue,
        dst: &mut dyn NativeJson,
        id: &JsonValue,
    ) -> Conversion {
        self.sink.clear_output();
        let result = json_rpc::convert_to_native(&mut self.container, value, &mut self.sink, dst);
        self.respond_on_failure(result, ErrorCode::InvalidRequest, id)
    }
    fn respond_on_failure(
        &mut self,
        result: Conversion,
        code: ErrorCode,
        id: &JsonValue,
    ) -> Conversion {
        match result {
            Err(ConversionError::Status(_)) => self.send_error(code, id),
            other => other,
        }
    }
    pub fn to_valid_native_or_send_error<T: NativeJson>(
        &mut self,
        value: &JsonValue,
        dst: &mut T,
        id: &JsonValue,
        is_valid: fn(&T) -> bool,
    ) -> Conversion {
        self.to_native_or_send_error(value, dst, id)?;
        if is_valid(dst) {
            return Ok(());
        }
        if let Some(name) = dst.record_name() {
            self.sink.diagnose(
                &SourceLoc::default(),
                &ARGS_ARE_INVALID,
                &[DiagnosticArg::Bytes(name)],
            )?;
        }
        self.send_error(ErrorCode::InvalidRequest, id)
    }

    pub fn send_call(&mut self, method: &[u8], id: &JsonValue) -> Conversion {
        self.send_rpc(&Call {
            method: NativeStringSlice(method.to_vec()),
            id: id.clone(),
            ..Default::default()
        })
    }
    pub fn send_result(&mut self, data: &dyn NativeJson, id: &JsonValue) -> Conversion {
        let result = data.write_json(&mut NativeToJson {
            container: &mut self.container,
            sink: &mut self.sink,
        })?;
        self.send_rpc(&ResultResponse {
            result,
            id: id.clone(),
            ..Default::default()
        })
    }
    pub fn send_null_result(&mut self, id: &JsonValue) -> Conversion {
        self.send_rpc(&ResultResponse {
            result: JsonValue::null(SourceLoc::default()),
            id: id.clone(),
            ..Default::default()
        })
    }
    pub fn send_call_with_args(
        &mut self,
        style: CallStyle,
        method: &[u8],
        args: &dyn NativeJson,
        id: &JsonValue,
    ) -> Conversion {
        let style = if style == CallStyle::Default {
            self.default_call_style
        } else {
            style
        };
        let mut converter = NativeToJson {
            container: &mut self.container,
            sink: &mut self.sink,
        };
        let params = if style == CallStyle::Array {
            args.write_args(&mut converter)?
        } else {
            args.write_json(&mut converter)?
        };
        self.send_rpc(&Call {
            method: NativeStringSlice(method.to_vec()),
            params,
            id: id.clone(),
            ..Default::default()
        })
    }

    pub fn wait_for_result(&mut self, timeout_ms: isize) -> Conversion {
        self.read(Some(timeout_ms))
    }
    pub fn try_read_message(&mut self) -> Conversion {
        self.read(None)
    }

    fn read(&mut self, timeout_ms: Option<isize>) -> Conversion {
        self.root.reset();
        self.read_error = ReadError::None;
        let Some(connection) = self.connection.as_mut() else {
            self.read_error = ReadError::ConnectionClosed;
            return Err(ConversionError::Status(FAIL));
        };
        let mut result = if let Some(ms) = timeout_ms {
            connection.wait_for_result(ms)
        } else {
            0
        };
        if result >= 0 {
            result = connection.update();
        }
        if result < 0 || !connection.has_content() {
            self.read_error = match connection.read_state() {
                ReadState::Closed => ReadError::ConnectionClosed,
                ReadState::Error => match connection.read_error() {
                    http::ReadError::InvalidHeader => ReadError::Protocol,
                    http::ReadError::UnexpectedEnd => ReadError::ConnectionClosed,
                    http::ReadError::Stream | http::ReadError::None => ReadError::Transport,
                },
                _ => ReadError::None,
            };
            return status(result);
        }

        self.clear_buffers();
        let connection = self.connection.as_mut().unwrap();
        let parsed =
            json_rpc::parse_json(connection.content(), &mut self.container, &mut self.sink);
        match parsed {
            Ok(root) => {
                connection.consume_content();
                self.root = root;
                Ok(())
            }
            Err(ConversionError::Status(_)) => {
                connection.consume_content();
                self.read_error = ReadError::Protocol;
                self.send_error(
                    ErrorCode::ParseError,
                    &JsonValue::null(SourceLoc::default()),
                )
            }
            Err(err) => Err(err),
        }
    }

    pub fn get_rpc(&mut self, out: &mut dyn NativeJson) -> Conversion {
        if !self.has_message() {
            return Err(ConversionError::Status(FAIL));
        }
        self.sink.clear_output();
        json_rpc::convert_to_native(&mut self.container, &self.root, &mut self.sink, out)
    }
    pub fn get_message(&mut self, out: &mut dyn NativeJson) -> Conversion {
        let mut response = ResultResponse::default();
        self.get_rpc(&mut response)?;
        json_rpc::convert_to_native(&mut self.container, &response.result, &mut self.sink, out)
    }
    pub fn get_message_or_send_error(&mut self, out: &mut dyn NativeJson) -> Conversion {
        self.get_or_send_error(out, Self::get_message)
    }
    pub fn get_rpc_or_send_error(&mut self, out: &mut dyn NativeJson) -> Conversion {
        self.get_or_send_error(out, Self::get_rpc)
    }
    fn get_or_send_error(
        &mut self,
        out: &mut dyn NativeJson,
        read: fn(&mut Self, &mut dyn NativeJson) -> Conversion,
    ) -> Conversion {
        if !self.has_message() {
            return Err(ConversionError::Status(FAIL));
        }
        match read(self, out) {
            Err(ConversionError::Status(_)) => {
                self.send_error(ErrorCode::ParseError, &self.current_message_id())
            }
            other => other,
        }
    }
}
impl Drop for JsonRpcConnection<'_> {
    fn drop(&mut self) {
        let _ = self.disconnect();
    }
}
