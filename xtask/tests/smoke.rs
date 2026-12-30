// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Whole logs of the sandbox and of the editor against a reference, as
//! `cargo xtask smoke` compares them, and the repository's own reference file.

use std::path::Path;

use xtask::smoke::{watched_messages, Comparison, KnownLine, Level, Reference};

/// What a quiet run of the sandbox logs.
const SANDBOX_LOG: &str = "\
[2026-12-30T16:04:25Z INFO  khora_infra::graphics::wgpu::backend] Attempting to initialize Vulkan backend...
[2026-12-30T16:04:25Z INFO  khora_sdk::engine] Engine starting
[2026-12-30T16:04:27Z WARN  khora_control::analysis] Heuristic: Frame time critically high (26.28ms). Forcing negotiation.
[2026-12-30T16:04:28Z WARN  khora_control::analysis] Heuristic: Frame time critically high (31.02ms). Forcing negotiation.
[2026-12-30T16:05:15Z INFO  khora_sdk::engine] Engine shutdown complete.
";

/// What a quiet run of the editor logs.
const EDITOR_LOG: &str = r"[INFO] khora_infra::graphics::wgpu::backend: Attempting to initialize Vulkan backend...
[ERROR] wgpu_hal::vulkan::instance: GENERAL [Loader Message (0x0)]
	loader_get_json: Failed to open JSON file C:\Program Files (x86)\Epic Games\Launcher\Portal\Extras\Overlay\EOSOverlayVkLayer-Win32.json
[ERROR] wgpu_hal::vulkan::instance: 	objects: (type: INSTANCE, hndl: 0x1eb58bbbed0, name: ?)
[WARN] wgpu_hal::vulkan::instance: PERFORMANCE [WARNING-Shader-OutputNotConsumed (0xc81ad50e)]
	Validation Performance Warning: [ WARNING-Shader-OutputNotConsumed ] Object 0: handle = 0x7d8104000000018d, type = VK_OBJECT_TYPE_SHADER_MODULE; | MessageID = 0xc81ad50e | vkCreateGraphicsPipelines(): pCreateInfos[0].pVertexInputState Vertex attribute at location 1 not consumed by vertex shader.
[WARN] wgpu_hal::vulkan::instance: 	objects: (type: SHADER_MODULE, hndl: 0x7d8104000000018d, name: ?)
[INFO] khora_sdk::engine: Engine shutdown complete.
";

/// The lines both quiet runs are known to log.
const REFERENCE: &str = r#"
[[sandbox]]
line = "WARN khora_control::analysis: Heuristic: Frame time critically high (*ms). Forcing negotiation."
why = "a debug build is slow while it starts"
at_most = 3

[[editor]]
line = 'ERROR wgpu_hal::vulkan::instance: GENERAL [Loader Message (0x0)] loader_get_json: Failed to open JSON file *EOSOverlayVkLayer-Win32.json'
why = "an overlay its launcher left registered"

[[editor]]
line = "ERROR wgpu_hal::vulkan::instance: objects: (type: INSTANCE, *"
why = "the objects of the line above"

[[editor]]
line = "WARN wgpu_hal::vulkan::instance: PERFORMANCE [WARNING-Shader-OutputNotConsumed (0xc81ad50e)] *"
why = "a depth pass reads the position alone"

[[editor]]
line = "WARN wgpu_hal::vulkan::instance: objects: (type: SHADER_MODULE, *"
why = "the objects of the line above"
"#;

/// The reference the scenarios compare to.
fn reference() -> Reference {
    Reference::parse(REFERENCE).expect("the reference reads")
}

/// Compares what `log` says to the lines `known`.
fn compare(log: &str, known: &[KnownLine]) -> Comparison {
    Comparison::of(&watched_messages(log), known)
}

/// `SANDBOX_LOG` with `lines` logged before the engine shuts down.
fn sandbox_log_with(lines: &str) -> String {
    let shutdown = SANDBOX_LOG
        .rfind("[2026")
        .expect("the log ends with a header");
    let (run, end) = SANDBOX_LOG.split_at(shutdown);
    format!("{run}{lines}{end}")
}

#[test]
fn a_run_with_its_known_noise_alone_is_clean() {
    let reference = reference();
    let sandbox = compare(SANDBOX_LOG, &reference.sandbox);
    assert_eq!(sandbox, Comparison::default());
    assert!(sandbox.is_clean());
    let editor = compare(EDITOR_LOG, &reference.editor);
    assert_eq!(editor, Comparison::default());
    assert!(editor.is_clean());
}

#[test]
fn one_new_warning_fails_and_is_the_only_unknown() {
    let log = sandbox_log_with(
        "[2026-12-30T16:05:01Z WARN  khora_io::asset] no material: using the default\n",
    );
    let comparison = compare(&log, &reference().sandbox);
    assert!(!comparison.is_clean());
    let unknown: Vec<String> = comparison.unknown.iter().map(ToString::to_string).collect();
    assert_eq!(
        unknown,
        ["WARN khora_io::asset: no material: using the default"]
    );
    assert_eq!(comparison.too_many, []);
    assert_eq!(comparison.missing, []);
}

#[test]
fn a_flood_of_a_known_line_fails() {
    let flood = "[2026-12-30T16:05:01Z WARN  khora_control::analysis] Heuristic: Frame time critically high (40.00ms). Forcing negotiation.\n".repeat(5);
    let reference = reference();
    let comparison = compare(&sandbox_log_with(&flood), &reference.sandbox);
    assert!(!comparison.is_clean());
    assert_eq!(comparison.unknown, []);
    assert_eq!(comparison.too_many, [(reference.sandbox[0].clone(), 7)]);
}

#[test]
fn a_panic_fails_even_beside_a_line_that_takes_anything() {
    let anything = KnownLine {
        line: "*".to_owned(),
        why: "takes anything".to_owned(),
        at_most: None,
        sometimes: true,
    };
    let log = format!(
        "{EDITOR_LOG}\nthread 'main' panicked at crates/khora-sdk/src/engine/mod.rs:250:9:\nthe device is lost\n"
    );
    let comparison = compare(&log, &[anything]);
    assert!(!comparison.is_clean());
    let [panic] = comparison.unknown.as_slice() else {
        panic!("the panic alone is unknown: {:?}", comparison.unknown);
    };
    assert_eq!(panic.level, Level::Panic);
    assert!(panic.text.ends_with("the device is lost"), "{panic}");
}

#[test]
fn a_known_line_gone_from_the_log_is_mentioned_and_does_not_fail() {
    let known = reference().editor;
    let log: String = EDITOR_LOG
        .split_inclusive('\n')
        .filter(|line| !line.contains("INSTANCE"))
        .collect();
    let comparison = compare(&log, &known);
    assert_eq!(comparison.missing, std::slice::from_ref(&known[1]));
    assert!(comparison.is_clean(), "{comparison:?}");
}

#[test]
fn the_repository_reference_says_why_each_line_is_known() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("smoke.toml");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let reference = Reference::parse(&text).expect("the repository's reference reads");
    for known in reference.sandbox.iter().chain(&reference.editor) {
        assert!(!known.line.trim().is_empty(), "an entry has no line");
        assert!(!known.why.trim().is_empty(), "`{}` has no why", known.line);
    }
}
