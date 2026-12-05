use std::{
    env,
    ffi::CStr,
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
};

use rslang::{
    capability::CapabilityName,
    command_options::{CategoryKind, CommandOptions},
    compiler_options::{
        CompilerOptionEntry, CompilerOptionName as Name, CompilerOptionRawValue, CompilerOptionSet,
        CompilerOptionValue, CompilerOptionValueKind as ValueKind, SerializedOptionsData,
        TARGET_DUMP_IR, TARGET_GENERATE_SPIRV_DIRECTLY, TARGET_GENERATE_WHOLE_PROGRAM,
        TARGET_PARAMETER_BLOCKS_USE_REGISTER_SPACES, apply_settings_to_diagnostic_sink,
    },
    diagnostic_sink::DiagnosticSink,
    hlsl_to_vulkan_layout_options::{Binding, HlslToVulkanLayoutOptions, ShiftKind},
    profile::{Profile, ProfileVersion},
};
use sha1::{Digest, Sha1};

#[derive(Clone, Copy)]
struct InputOption {
    name: Name,
    kind: ValueKind,
    first: i32,
    second: i32,
    name_bytes: &'static [u8],
    value_bytes: &'static [u8],
}

fn int(name: Name, first: i32, second: i32) -> InputOption {
    InputOption {
        name,
        kind: ValueKind::INT,
        first,
        second,
        name_bytes: b"",
        value_bytes: b"",
    }
}

fn text(name: Name, name_bytes: &'static [u8], value_bytes: &'static [u8]) -> InputOption {
    InputOption {
        name,
        kind: ValueKind::STRING,
        first: 0,
        second: 0,
        name_bytes,
        value_bytes,
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for value in bytes {
        write!(text, "{value:02x}").unwrap();
    }
    text
}

fn send_bytes(input: &mut String, bytes: &[u8]) {
    if bytes.is_empty() {
        input.push_str(" -");
    } else {
        write!(input, " {}", hex(bytes)).unwrap();
    }
}

fn send_values(input: &mut String, values: &[InputOption]) {
    write!(input, " {}", values.len()).unwrap();
    for value in values {
        write!(
            input,
            " {} {} {} {}",
            value.name.0, value.kind.0, value.first, value.second
        )
        .unwrap();
        send_bytes(input, value.name_bytes);
        send_bytes(input, value.value_bytes);
    }
}

fn make_options(values: &[InputOption]) -> CompilerOptionSet {
    let mut options = CompilerOptionSet::default();
    for &value in values {
        options.add(
            value.name,
            CompilerOptionValue {
                kind: value.kind,
                int_value: value.first,
                int_value2: value.second,
                string_value: value.name_bytes.to_vec(),
                string_value2: value.value_bytes.to_vec(),
            },
        );
    }
    options
}

fn load_api(values: &[InputOption]) -> CompilerOptionSet {
    let pool: Vec<_> = values
        .iter()
        .map(|value| [value.name_bytes, value.value_bytes].map(|bytes| [bytes, b"\0"].concat()))
        .collect();
    let entries: Vec<_> = values
        .iter()
        .zip(&pool)
        .map(|(value, strings)| CompilerOptionEntry {
            name: value.name,
            value: CompilerOptionRawValue {
                kind: value.kind,
                int_value0: value.first,
                int_value1: value.second,
                string_value0: strings[0].as_ptr().cast(),
                string_value1: strings[1].as_ptr().cast(),
            },
        })
        .collect();
    let mut options = CompilerOptionSet::default();
    // SAFETY: both pointers of every entry point into the live, terminated pool.
    unsafe { options.load(&entries) };
    options
}

fn print_options(out: &mut String, options: &CompilerOptionSet) {
    let mut digest = Sha1::new();
    digest.update(0x1020_3040_u32.to_ne_bytes());
    options.build_hash(&mut digest);
    writeln!(
        out,
        "{} {} {} {} {} {}",
        hex(&digest.finalize()),
        options.optimization_level(),
        options.language_version(),
        options.target_flags(),
        options.matrix_layout_mode(),
        options.profile().raw,
    )
    .unwrap();
    for (key, values) in &options.options {
        write!(out, "{}[", key.0).unwrap();
        for value in values {
            write!(
                out,
                "{}:{}:{}:{}:{},",
                value.kind.0,
                value.int_value,
                value.int_value2,
                hex(&value.string_value),
                hex(&value.string_value2)
            )
            .unwrap();
        }
        out.push(']');
    }
    out.push('\n');
    let mut serialized = SerializedOptionsData::default();
    options.serialize(&mut serialized);
    options.serialize(&mut serialized);
    let owned_copy = serialized.clone();
    drop(serialized);
    let entries = owned_copy.entries();
    write!(out, "{}/{} ", entries.len(), 2 * entries.len()).unwrap();
    for entry in entries {
        let value = entry.value;
        // SAFETY: both non-null pointers are terminated and owned by the live serialized data.
        let (name, text) = unsafe {
            (
                CStr::from_ptr(value.string_value0),
                CStr::from_ptr(value.string_value1),
            )
        };
        write!(
            out,
            "{}:{}:{}:{}:{}:{},",
            entry.name.0,
            value.kind.0,
            value.int_value0,
            value.int_value1,
            hex(name.to_bytes()),
            hex(text.to_bytes())
        )
        .unwrap();
    }
    out.push('\n');
}

fn print_layout(out: &mut String, layout: &HlslToVulkanLayoutOptions) {
    let globals = layout.globals_binding();
    writeln!(
        out,
        "{} {} {} {} {} {} {} {} {} {}",
        u8::from(layout.is_reset()),
        u8::from(layout.has_state()),
        u8::from(layout.can_infer_bindings()),
        u8::from(layout.has_globals_binding()),
        layout.kind_shift_enabled_flags(),
        globals.set,
        globals.index,
        u8::from(layout.should_emit_spirv_reflection_info()),
        u8::from(layout.should_use_gl_layout()),
        u8::from(layout.use_original_entry_point_name()),
    )
    .unwrap();
    for raw in 0..ShiftKind::CountOf.raw() {
        let kind = ShiftKind::from_raw(raw);
        for set in [-1, 0, 1, 2, 3, 0x00ff_ffff] {
            let binding = layout.infer_binding(kind, Binding { set, index: 4 });
            write!(
                out,
                "{}:{}:{}:{}:{},",
                u8::from(layout.can_infer_binding_for_kind(kind)),
                u8::from(layout.can_infer(kind, set)),
                layout.shift(kind, set),
                binding.set,
                binding.index
            )
            .unwrap();
        }
    }
    out.push('\n');
}

fn print_abi(out: &mut String) {
    type Raw = CompilerOptionRawValue;
    type Entry = CompilerOptionEntry;
    let values = [
        size_of::<Name>(),
        align_of::<Name>(),
        size_of::<ValueKind>(),
        size_of::<Raw>(),
        align_of::<Raw>(),
        size_of::<Entry>(),
        align_of::<Entry>(),
        std::mem::offset_of!(Entry, name),
        std::mem::offset_of!(Entry, value),
        std::mem::offset_of!(Raw, kind),
        std::mem::offset_of!(Raw, int_value0),
        std::mem::offset_of!(Raw, int_value1),
        std::mem::offset_of!(Raw, string_value0),
        std::mem::offset_of!(Raw, string_value1),
        Name::CountOf.0 as usize,
    ];
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        write!(out, "{value}").unwrap();
    }
    out.push('\n');
    for kind in HlslToVulkanLayoutOptions::kind_infos() {
        write!(
            out,
            "{}:{}:{},",
            kind.value,
            hex(kind.names),
            hex(kind.description.unwrap())
        )
        .unwrap();
    }
    out.push('\n');
    for category in 0..25 {
        write!(
            out,
            "{},",
            ShiftKind::for_parameter_category(category).raw()
        )
        .unwrap();
    }
    out.push('\n');
}

#[test]
#[ignore = "requires the native compiler option probe built by GitHub Actions"]
fn matches_pinned_compiler_options_and_vulkan_shifts() {
    let executable = env::var_os("RSLANG_CAPABILITY_PROBE").expect("set RSLANG_CAPABILITY_PROBE");
    let mut input = String::from("A\n");
    let mut expected = String::new();
    print_abi(&mut expected);

    let base = &[
        text(Name::DownstreamArgs, b"dxc", b"-D\nA=1\n"),
        text(Name::DownstreamArgs, b"dxc\0old", b"-D\nB=2\n"),
        text(Name::Include, b"path/first", b""),
        text(Name::MacroDefine, b"AB", b"C"),
        text(Name::MacroDefine, b"NUL\0first", b"a"),
        int(Name::VulkanBindGlobals, 7, 2),
        int(Name::MatrixLayoutRow, 1, 0),
        int(Name::Profile, Profile::look_up(b"ps_6_0").raw as i32, 0),
        int(Name::DumpIr, 1, 0),
        text(Name::CoverageManifestOutput, b"before.json", b""),
        int(Name::TraceCoverageReservedSpace, 7, 1),
    ];
    let incoming = &[
        text(Name::DownstreamArgs, b"tint", b"ignored\n"),
        text(Name::DownstreamArgs, b"dxc", b"-D\nA=1\n\n"),
        text(Name::MacroDefine, b"A", b"BC"),
        text(Name::MacroDefine, b"NUL\0second", b"replacement"),
        text(Name::Include, b"path/second", b""),
        int(Name::Optimization, 2, 0),
        int(Name::VulkanBindGlobals, 7, 3),
        int(Name::MatrixLayoutColumn, 1, 0),
        int(Name::TraceCoverageReservedSpace, 7, 2),
        int(Name::UseUpToDateBinaryModule, 1, 0),
        text(Name::SeparateDebugInfoOutput, b"info.slang", b""),
    ];
    for (left, right) in [
        (&[][..], &[][..]),
        (&base[..], &incoming[..]),
        (&incoming[..], &base[..]),
        (&base[..], &base[..]),
        (&base[..], &[]),
        (&[], &incoming[..]),
        (
            &[int(Name(153), i32::MIN, -3)][..],
            &[int(Name(153), 1, 2)][..],
        ),
    ] {
        input.push('O');
        send_bytes(&mut input, b"dxc\0ignored");
        send_values(&mut input, left);
        send_values(&mut input, right);
        input.push('\n');
        let left = make_options(left);
        let right = make_options(right);
        print_options(&mut expected, &left);
        print_options(&mut expected, &right);
        let mut overridden = left.clone();
        overridden.override_with(&right);
        print_options(&mut expected, &overridden);
        let mut inherited = left;
        inherited.inherit_from(&right);
        print_options(&mut expected, &inherited);
        print_options(
            &mut expected,
            &overridden.copy_without_level_local_options(),
        );
        for arg in overridden.downstream_args(b"dxc\0ignored") {
            write!(expected, "{},", hex(&arg)).unwrap();
        }
        expected.push('\n');
    }

    for (values, flags, add, matrix, version) in [
        (&[][..], 0, TARGET_DUMP_IR, 1, ProfileVersion::DX_6_10),
        (
            &[
                int(Name::EmitSpirvDirectly, 1, 0),
                int(Name::EmitSpirvViaGLSL, 1, 0),
            ][..],
            0,
            TARGET_GENERATE_WHOLE_PROGRAM,
            2,
            ProfileVersion::DX_5_1,
        ),
        (
            &[
                int(Name::EmitSpirvViaGLSL, 1, 0),
                int(Name::EmitSpirvDirectly, 0, 0),
            ][..],
            TARGET_GENERATE_SPIRV_DIRECTLY,
            TARGET_PARAMETER_BLOCKS_USE_REGISTER_SPACES,
            0,
            ProfileVersion::Unknown,
        ),
        (
            &[
                text(Name::MacroDefine, b"abc\0ignored", b"v"),
                int(Name::EmitSpirvMethod, 0, 0),
                int(Name::EmitSpirvViaGLSL, 1, 0),
                int(Name::Profile, Profile::look_up(b"vs_6_0").raw as i32, 0),
            ][..],
            TARGET_DUMP_IR,
            TARGET_GENERATE_WHOLE_PROGRAM,
            1,
            ProfileVersion::DX_6_4,
        ),
    ] {
        input.push('M');
        send_values(&mut input, values);
        writeln!(input, " {flags} {add} {matrix} {}", version.raw()).unwrap();
        let mut options = load_api(values);
        print_options(&mut expected, &options);
        options.set_target_flags(flags);
        print_options(&mut expected, &options);
        options.add_target_flags(add);
        options.set_matrix_layout_mode(matrix);
        options.set_profile_version(version);
        print_options(&mut expected, &options);
    }

    let shifts = [
        int(Name::VulkanBindShiftAll, 2, 4),
        int(Name::VulkanBindShiftAll, 0, 2),
        int(Name::VulkanBindShift, (2 << 24) | 3, 5),
        int(Name::VulkanBindShift, (2 << 24) | 3, -2),
        int(Name::VulkanBindShift, (3 << 24) | 0x00ff_ffff, 7),
        int(Name::VulkanBindShift, (5 << 24) | 3, -2),
        int(Name::VulkanEmitReflection, 1, 0),
        int(Name::VulkanUseGLLayout, 1, 0),
        int(Name::VulkanUseEntryPointName, 1, 0),
        int(Name::VulkanBindGlobals, 11, 3),
        int(Name::VulkanBindGlobals, 99, 1),
    ];
    let after_reset = [
        int(Name::VulkanBindShiftAll, 1, 9),
        int(Name::VulkanBindShift, 1 << 24, -3),
        int(Name::VulkanUseEntryPointName, 1, 0),
    ];
    for (first, second, extra_kind, set) in [
        (&[][..], &[][..], -1, 0),
        (&shifts[..], &after_reset[..], 5, 3),
        (&after_reset[..], &[][..], -1, 0),
    ] {
        input.push('V');
        send_values(&mut input, first);
        send_values(&mut input, second);
        writeln!(input, " {extra_kind} {set}").unwrap();
        let mut layout = HlslToVulkanLayoutOptions::default();
        print_layout(&mut expected, &layout);
        layout.load_from_option_set(&make_options(first));
        print_layout(&mut expected, &layout);
        if extra_kind >= ShiftKind::CountOf.raw() {
            let kind = ShiftKind::from_raw(extra_kind);
            let binding = layout.infer_binding(kind, Binding { set, index: 4 });
            writeln!(
                expected,
                "{} {} {}",
                layout.shift(kind, set),
                binding.set,
                binding.index
            )
            .unwrap();
        }
        layout.reset();
        print_layout(&mut expected, &layout);
        layout.load_from_option_set(&make_options(second));
        print_layout(&mut expected, &layout);
    }

    for values in [
        &[][..],
        &[
            text(Name::DisableWarning, b"91313", b""),
            text(Name::WarningsAsErrors, b"all\0tail", b""),
            int(Name::WarningLevel, 1, 0),
            int(Name::WarningLevel, 3, 0),
            int(Name::WarningLevel, -1, 0),
            int(Name::DiagnosticColor, 2, 0),
            int(Name::DiagnosticFormat, 1, 0),
            int(Name::EnableMachineReadableDiagnostics, 1, 0),
        ][..],
        &[
            text(Name::EnableWarning, b"not-a-diagnostic", b""),
            text(Name::DisableWarnings, b"91312,91313", b""),
            text(Name::WarningsAsErrors, b"91314", b""),
            int(Name::EnableRichDiagnostics, 1, 0),
        ][..],
    ] {
        input.push('D');
        send_values(&mut input, values);
        input.push('\n');
        let mut target = DiagnosticSink::default();
        let mut output = DiagnosticSink::default();
        target.set_flags(0);
        output.set_flags(0);
        apply_settings_to_diagnostic_sink(&mut target, Some(&mut output), &make_options(values))
            .unwrap();
        writeln!(
            expected,
            "{} {} {} {} {} {}",
            target.flags(),
            target.diagnostic_format().0,
            target.diagnostic_color().0,
            target.enabled_warning_levels(),
            output.error_count(),
            hex(output.output())
        )
        .unwrap();
        let mut overrides: Vec<_> = target.severity_overrides().iter().collect();
        overrides.sort_unstable_by_key(|entry| *entry.0);
        for (&key, severity) in overrides {
            write!(expected, "{key}:{},", severity.0).unwrap();
        }
        expected.push('\n');
    }

    let mut child = Command::new(executable)
        .arg("compiler-options")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "native probe failed: {}",
        output.status
    );
    writer.join().unwrap().unwrap();
    let native = String::from_utf8(output.stdout).unwrap();
    let mut rows = native.lines();
    for (index, row) in expected.lines().enumerate() {
        assert_eq!(rows.next(), Some(row), "compiler options row {}", index + 1);
    }
    assert_eq!(rows.next(), None);
}

#[test]
fn reconstructs_debug_arguments_in_option_order() {
    let mut options = CompilerOptionSet::default();
    options.add_capability_atom(CapabilityName::lookup(b"spirv"));
    options.add_capability_atom(CapabilityName::lookup(b"vertex"));
    options.add_preprocessor_define(b"FEATURE", b"1");
    options.add_search_path(b"root dir");
    options.add(
        Name::DownstreamArgs,
        CompilerOptionValue {
            kind: ValueKind::STRING,
            string_value: b"dxc".to_vec(),
            string_value2: b"  -D ABC \t\n\t-Od\n".to_vec(),
            ..Default::default()
        },
    );
    options.set(Name::Profile, Profile::look_up(b"ps_6_0").raw as i32);
    options.set(Name::DebugInformation, 2);
    options.set(
        Name::VulkanBindShift,
        CompilerOptionValue::from_int3(2, 3, -4),
    );
    options.set(
        Name::VulkanBindShiftAll,
        CompilerOptionValue::from_int2(3, 5),
    );
    options.set(Name::TraceCoverageCounterByteWidth, 8);
    options.set(Name::EmitSpirvMethod, 2);
    options.set(Name::EmitCPUMethod, 1);
    let mut text = b"slangc".to_vec();
    let mut catalog = CommandOptions::default();
    catalog.add_category(CategoryKind::Option, b"target", b"", 0);
    for (key, names) in [
        (Name::Capability, b"-capability,-cap".as_slice()),
        (Name::Profile, b"-profile"),
        (
            Name::TraceCoverageCounterByteWidth,
            b"-trace-coverage-counter-width",
        ),
    ] {
        catalog.add_option(names, b"", b"", key.0, b"", &[]);
    }
    options.write_command_line_args(&mut text, &catalog);
    assert_eq!(
        text,
        b"slangc -capability spirv+vertex -DFEATURE=1 -I \"root dir\" -Xdxc -D ABC -Xdxc -Od -profile ps_6_0 -g2 -fvk-t-shift -4 3 -fvk-b-shift 5 all -trace-coverage-counter-width 64 -emit-spirv-directly -emit-cpu-via-cpp"
    );
}
