// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-render-api-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    char_util::{is_alpha, is_alpha_or_digit},
    include_system::{FAIL, SlangResult},
    platform::{PlatformFamily, SharedLibrary, platform_kind},
    string_util::{get_at_in_split, index_of_in_split},
};
use std::{ffi::CStr, sync::OnceLock};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum RenderApiType {
    Unknown = -1,
    Vulkan = 0,
    D3D12,
    D3D11,
    Metal,
    CPU,
    CUDA,
    WebGPU,
    LLVM,
    CountOf,
}

pub type RenderApiFlags = u32;
pub const NO_RENDER_API: RenderApiFlags = 0;
pub const ALL_OF: RenderApiFlags = (1 << RenderApiType::CountOf as u32) - 1;

#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub ty: RenderApiType,
    pub names: &'static [u8],
    pub language_names: &'static [u8],
}

pub const INFOS: [Info; RenderApiType::CountOf as usize] = {
    use RenderApiType::*;
    [
        Info {
            ty: Vulkan,
            names: b"vk,vulkan",
            language_names: b"",
        },
        Info {
            ty: D3D12,
            names: b"dx12,d3d12",
            language_names: b"",
        },
        Info {
            ty: D3D11,
            names: b"dx11,d3d11",
            language_names: b"hlsl,hlsl-rewrite,glsl-rewrite,glsl-cross,slang",
        },
        Info {
            ty: Metal,
            names: b"mtl,metal",
            language_names: b"",
        },
        Info {
            ty: CPU,
            names: b"cpu",
            language_names: b"",
        },
        Info {
            ty: CUDA,
            names: b"cuda",
            language_names: b"cuda,ptx",
        },
        Info {
            ty: WebGPU,
            names: b"wgpu,webgpu",
            language_names: b"wgsl",
        },
        Info {
            ty: LLVM,
            names: b"llvm",
            language_names: b"llvm",
        },
    ]
};

impl RenderApiType {
    pub const fn flag(self) -> RenderApiFlags {
        assert!((self as i32) >= 0 && (self as i32) < Self::CountOf as i32);
        1 << self as u32
    }

    pub fn info(self) -> Option<&'static Info> {
        INFOS.get(self as usize)
    }

    pub fn api_name(self) -> &'static [u8] {
        self.info()
            .and_then(|info| get_at_in_split(info.names, b',', 0))
            .unwrap_or_default()
    }
}

fn find(text: &[u8], names: impl Fn(&Info) -> &'static [u8]) -> RenderApiType {
    INFOS
        .iter()
        .find(|info| index_of_in_split(names(info), b',', text).is_some())
        .map_or(RenderApiType::Unknown, |info| info.ty)
}

pub fn find_api_type_by_name(name: &[u8]) -> RenderApiType {
    find(name, |info| info.names)
}

pub use find_api_type_by_name as find_render_api_type;

pub fn find_implicit_language_render_api_type(text: &[u8]) -> RenderApiType {
    find(text, |info| info.language_names)
}

pub fn find_api_flags_by_name(name: &[u8]) -> Result<RenderApiFlags, SlangResult> {
    match name {
        b"all" => Ok(ALL_OF),
        b"none" => Ok(NO_RENDER_API),
        _ => match find_api_type_by_name(name) {
            RenderApiType::Unknown => Err(FAIL),
            api => Ok(api.flag()),
        },
    }
}

fn read_name(input: &mut &[u8]) -> Result<RenderApiFlags, SlangResult> {
    let first = *input.first().ok_or(FAIL)?;
    if !is_alpha(first) && first != b'_' {
        return Err(FAIL);
    }
    let count = input
        .iter()
        .take_while(|&&c| is_alpha_or_digit(c) || c == b'_')
        .count();
    let (name, rest) = input.split_at(count);
    *input = rest;
    find_api_flags_by_name(name)
}

pub fn parse_api_flags(
    mut text: &[u8],
    initial: RenderApiFlags,
) -> Result<RenderApiFlags, SlangResult> {
    let mut flags = if matches!(text.first(), Some(b'+' | b'-')) {
        initial
    } else {
        read_name(&mut text)?
    };
    while let Some((&op, tail)) = text.split_first() {
        text = tail;
        match op {
            b'+' => flags |= read_name(&mut text)?,
            b'-' => flags &= !read_name(&mut text)?,
            _ => return Err(FAIL),
        }
    }
    Ok(flags)
}

/// Slang's build-time SLANG_CONFIG_DX_ON_VK and SLANG_ENABLE_WEBGPU switches.
#[derive(Clone, Copy, Debug)]
pub struct RenderApiConfig {
    pub dx_on_vk: bool,
    pub webgpu: bool,
}

impl Default for RenderApiConfig {
    fn default() -> Self {
        Self {
            dx_on_vk: false,
            webgpu: cfg!(windows),
        }
    }
}

impl RenderApiConfig {
    /// # Safety
    /// The caller must trust native libraries on the platform loader's search path.
    pub unsafe fn calc_has_api(self, api: RenderApiType) -> bool {
        use RenderApiType::*;
        let kind = platform_kind();
        let windows = PlatformFamily::Windows.contains(kind);
        let linux = PlatformFamily::Linux.contains(kind);
        let apple = PlatformFamily::Apple.contains(kind);
        let directx = windows || (linux && self.dx_on_vk);
        let load = |name: &CStr| unsafe { SharedLibrary::load(name) }.is_ok();
        match api {
            Vulkan if windows => load(c"vulkan-1") || load(c"vk_swiftshader"),
            Vulkan => linux || apple,
            Metal => apple,
            WebGPU if self.webgpu && windows => {
                (load(c"dawn") || load(c"webgpu_dawn")) && load(c"dxcompiler") && load(c"dxil")
            }
            WebGPU if self.webgpu && (linux || apple) => load(c"dawn"),
            D3D11 if directx => load(if self.dx_on_vk {
                c"dxvk_d3d11"
            } else {
                c"d3d11"
            }),
            D3D12 if directx => load(if self.dx_on_vk {
                c"vkd3d-proton-d3d12"
            } else {
                c"d3d12"
            }),
            CPU | CUDA => true,
            LLVM => load(c"slang-llvm"),
            _ => false,
        }
    }
}

/// # Safety
/// The caller must trust the platform's native library search path.
pub unsafe fn get_available_apis() -> RenderApiFlags {
    static AVAILABLE: OnceLock<RenderApiFlags> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let config = RenderApiConfig::default();
        INFOS
            .iter()
            .filter(|info| unsafe { config.calc_has_api(info.ty) })
            .fold(0, |bits, info| bits | info.ty.flag())
    })
}
