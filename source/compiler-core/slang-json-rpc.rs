// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-rpc.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    include_system::FAIL,
    json_lexer::JsonLexer,
    json_native::{
        Conversion, ConversionError, JsonToNative, NativeJson, NativeStringSlice, NativeToJson,
        json_record,
    },
    json_parser::{self, IndentationStyle, JsonWriter},
    json_value::{JsonBuilder, JsonContainer, JsonKind, JsonValue},
    source_loc::{PathInfo, SourceLoc},
    string_slice_pool::Handle,
};

pub const JSON_RPC: &[u8] = b"jsonrpc";
pub const VERSION: &[u8] = b"2.0";
pub const ID: &[u8] = b"id";

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    ParseError = -32700,
    InvalidRequest = -32600,
    MethodNotFound = -32601,
    InvalidParams = -32602,
    InternalError = -32603,
    ServerImplStart = -32000,
    ServerImplEnd = -32099,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageType {
    #[default]
    Invalid,
    Result,
    Call,
    Error,
    CountOf,
}

pub fn is_id_ok(id: &JsonValue) -> bool {
    matches!(
        id.kind(),
        JsonKind::Integer | JsonKind::Invalid | JsonKind::String
    )
}

#[cfg(target_pointer_width = "64")]
pub type RpcInt = i64;
#[cfg(target_pointer_width = "32")]
pub type RpcInt = i32;

#[derive(Clone, Debug, Default)]
pub struct RpcError {
    pub code: RpcInt,
    pub message: NativeStringSlice,
}
impl RpcError {
    pub fn is_valid(&self) -> bool {
        self.code != 0
    }
}
json_record!(RpcError, b"JSONRPCErrorResponse::Error" {
    code => b"code";
    message => b"message";
});

#[derive(Clone, Debug)]
pub struct ErrorResponse {
    pub jsonrpc: NativeStringSlice,
    pub error: RpcError,
    pub data: JsonValue,
    pub id: JsonValue,
}
impl Default for ErrorResponse {
    fn default() -> Self {
        Self {
            jsonrpc: NativeStringSlice(VERSION.to_vec()),
            error: RpcError::default(),
            data: JsonValue::default(),
            id: JsonValue::default(),
        }
    }
}
impl ErrorResponse {
    pub fn is_valid(&self) -> bool {
        self.jsonrpc.0 == VERSION && self.error.is_valid() && is_id_ok(&self.id)
    }
}
json_record!(ErrorResponse, b"JSONRPCErrorResponse" {
    jsonrpc => b"jsonrpc";
    error => b"error";
    data => b"data", Normal;
    id => b"id", Normal;
});

#[derive(Clone, Debug)]
pub struct Call {
    pub jsonrpc: NativeStringSlice,
    pub method: NativeStringSlice,
    pub params: JsonValue,
    pub id: JsonValue,
}
impl Default for Call {
    fn default() -> Self {
        Self {
            jsonrpc: NativeStringSlice(VERSION.to_vec()),
            method: NativeStringSlice::default(),
            params: JsonValue::default(),
            id: JsonValue::default(),
        }
    }
}
impl Call {
    pub fn is_valid(&self) -> bool {
        !self.method.0.is_empty() && self.jsonrpc.0 == VERSION && is_id_ok(&self.id)
    }
}
json_record!(Call, b"JSONRPCCall", ignore_unknown_fields {
    jsonrpc => b"jsonrpc";
    method => b"method";
    params => b"params", Normal;
    id => b"id", Normal;
});

#[derive(Clone, Debug)]
pub struct ResultResponse {
    pub jsonrpc: NativeStringSlice,
    pub result: JsonValue,
    pub id: JsonValue,
}
impl Default for ResultResponse {
    fn default() -> Self {
        Self {
            jsonrpc: NativeStringSlice(VERSION.to_vec()),
            result: JsonValue::default(),
            id: JsonValue::default(),
        }
    }
}
impl ResultResponse {
    pub fn is_valid(&self) -> bool {
        self.jsonrpc.0 == VERSION && is_id_ok(&self.id)
    }
}
json_record!(ResultResponse, b"JSONResultResponse" {
    jsonrpc => b"jsonrpc";
    result => b"result";
    id => b"id", Normal;
});

pub fn get_message_type(container: &JsonContainer, root: &JsonValue) -> MessageType {
    if root.kind() == JsonKind::Object {
        // The first recognized member wins, even for ambiguous messages.
        for pair in container.get_object(root) {
            match container.get_string_from_key(pair.key) {
                b"result" => return MessageType::Result,
                b"error" => return MessageType::Error,
                b"method" => return MessageType::Call,
                _ => {}
            }
        }
    }
    MessageType::Invalid
}

pub fn get_id(container: &JsonContainer, root: &JsonValue) -> JsonValue {
    if root.kind() == JsonKind::Object {
        let key = container.find_key(ID);
        if key != Handle::NULL {
            return container.find_object_value(root, key);
        }
    }
    JsonValue::default()
}

/// The container and sink must share the source manager used to resolve lexemes.
pub fn parse_json(
    bytes: &[u8],
    container: &mut JsonContainer,
    sink: &mut DiagnosticSink,
) -> Conversion<JsonValue> {
    let manager = sink
        .source_manager()
        .expect("JSON-RPC requires a source manager");
    assert!(
        container
            .source_manager()
            .is_some_and(|source| manager.is_same_instance(source)),
        "JSON-RPC container and sink must share a source manager"
    );
    let file = manager.create_source_file_with_string(PathInfo::default(), bytes);
    let view = manager.create_source_view(file, None, SourceLoc::default());
    let mut lexer = JsonLexer::new(&view, sink)?;
    let mut builder = JsonBuilder::new(container, 0);
    if !json_parser::parse_json(&mut lexer, &mut builder, sink)? {
        return Err(ConversionError::Status(FAIL));
    }
    Ok(builder.root().clone())
}

pub fn convert_to_native(
    container: &mut JsonContainer,
    json: &JsonValue,
    sink: &mut DiagnosticSink,
    out: &mut dyn NativeJson,
) -> Conversion {
    out.read_json(json, &mut JsonToNative { container, sink })
}

/// Use the originating container for values that reference its arrays, objects or keys.
pub fn encode_in(
    container: &mut JsonContainer,
    data: &dyn NativeJson,
    sink: &mut DiagnosticSink,
) -> Conversion<Vec<u8>> {
    let value = data.write_json(&mut NativeToJson { container, sink })?;
    let mut writer = JsonWriter::new(IndentationStyle::Allman, -1);
    container.traverse_recursively(&value, &mut writer);
    Ok(writer.builder().to_vec())
}

/// Serialize self-contained native records using a fresh JSON container.
pub fn convert_to_json(data: &dyn NativeJson, sink: &mut DiagnosticSink) -> Conversion<Vec<u8>> {
    let mut container = JsonContainer::new(sink.source_manager().cloned());
    encode_in(&mut container, data, sink)
}
