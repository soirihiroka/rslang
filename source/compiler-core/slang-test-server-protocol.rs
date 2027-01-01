// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-test-server-protocol.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::json_native::{NativeString, json_record};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecuteUnitTestArgs {
    pub module_name: NativeString,
    pub test_name: NativeString,
    pub enabled_apis: u32,
    pub enable_debug_layers: bool,
}
impl ExecuteUnitTestArgs {
    pub const METHOD_NAME: &[u8] = b"unitTest";
}
json_record!(ExecuteUnitTestArgs, b"TestServerProtocol::ExecuteUnitTestArgs" {
    module_name => b"moduleName";
    test_name => b"testName";
    enabled_apis => b"enabledApis";
    enable_debug_layers => b"enableDebugLayers";
});

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecuteToolTestArgs {
    pub tool_name: NativeString,
    pub args: Vec<NativeString>,
}
impl ExecuteToolTestArgs {
    pub const METHOD_NAME: &[u8] = b"tool";
}
json_record!(ExecuteToolTestArgs, b"TestServerProtocol::ExecuteToolTestArgs" {
    tool_name => b"toolName";
    args => b"args";
});

pub struct QuitArgs;
impl QuitArgs {
    pub const METHOD_NAME: &[u8] = b"quit";
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionResult {
    pub std_out: NativeString,
    pub std_error: NativeString,
    pub debug_layer: NativeString,
    pub result: i32,
    pub return_code: i32,
}
json_record!(ExecutionResult, b"TestServerProtocol::ExecutionResult" {
    std_out => b"stdOut";
    std_error => b"stdError";
    debug_layer => b"debugLayer";
    result => b"result";
    return_code => b"returnCode";
});
