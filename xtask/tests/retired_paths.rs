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

//! Nothing still names a home the code has left: the module paths, source
//! paths and directories retired when concrete and editor code left
//! `khora-core`, GORNA moved under `agent`, and the hub joined `crates/`.

use std::fs;
use std::path::{Path, PathBuf};

/// Spellings of homes that do not exist.
const RETIRED: &[&str] = &[
    // GORNA types and the PID left `khora_core::control`.
    "khora_core::control",
    "khora-core::control",
    "khora-core/src/control",
    "khora-core/control/",
    // Concrete code left khora-core.
    "khora_core::memory::SaaTrackingAllocator",
    "khora_core::audio::DefaultMixBus",
    "khora_core::audio::mix_bus::DefaultMixBus",
    "khora-core/src/memory/tracking_allocator",
    "khora_core::renderer::api::util::uniform_ring_buffer",
    "khora_core::renderer::api::util::dynamic_uniform_buffer",
    "khora-core/src/renderer/api/util/uniform_ring_buffer",
    "khora-core/src/renderer/api/util/dynamic_uniform_buffer",
    // Editor code left khora-core.
    "khora_core::ui::editor_overlay",
    "khora-core/src/ui/editor_overlay",
    "khora_core::ui::editor::dock",
    "khora_core::ui::editor::camera",
    "khora_core::ui::editor::command",
    "khora_core::ui::editor::gizmo_interact",
    "khora_core::ui::editor::log_capture",
    "khora-core/src/ui/editor/dock",
    "khora-core/src/ui/editor/camera",
    "khora-core/src/ui/editor/command",
    "khora-core/src/ui/editor/gizmo_interact",
    "khora-core/src/ui/editor/log_capture",
    "mod_gizmo",
    // Time left telemetry: the frame report and the agents' reports carry it.
    "khora_infra::telemetry::gpu_monitor",
    "khora-infra/src/telemetry/gpu_monitor",
    "khora_infra::GpuMonitor",
    "khora_sdk::GpuMonitor",
    "TelemetryEvent::GpuReport",
    "monitoring::GpuReport",
    "get_gpu_report",
    // The frame governor replaced the PID.
    "khora_control::pid",
    "khora-control/src/pid.rs",
    // The hub directory.
    "`hub/",
    "(hub/",
    "\"hub/",
];

/// A moved type and the crate that is its home now.
const MOVED_TYPES: &[(&str, &str)] = &[
    ("SaaTrackingAllocator", "khora-infra"),
    ("DefaultMixBus", "khora-infra"),
    ("EditorCamera", "khora-editor"),
    ("CommandHistory", "khora-editor"),
    ("EditorLogCapture", "khora-editor"),
    ("GizmoDrag", "khora-editor"),
    ("DockTree", "khora-tool-ui"),
    ("PidController", "khora-control"),
    ("UniformRingBuffer", "khora-lanes"),
];

#[test]
fn nothing_names_a_retired_path() {
    let root = repo_root();
    let mut hits = Vec::new();
    for file in scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED {
                if line.contains(retired) {
                    hits.push(format!("{}:{}: `{retired}`", rel(&root, &file), number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "retired paths still named:\n  {}",
        hits.join("\n  ")
    );
}

/// A doc line that places a moved type in `khora-core` without naming the
/// crate it lives in now.
#[test]
fn docs_do_not_place_a_moved_type_in_khora_core() {
    let root = repo_root();
    let mut hits = Vec::new();
    for file in scanned_files(&root) {
        if file.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            let names_core = line.contains("khora-core") || line.contains("khora_core");
            if !names_core {
                continue;
            }
            for (ty, home) in MOVED_TYPES {
                let home_snake = home.replace('-', "_");
                if line.contains(ty) && !line.contains(home) && !line.contains(&home_snake) {
                    hits.push(format!(
                        "{}:{}: `{ty}` beside khora-core, home is {home}",
                        rel(&root, &file),
                        number + 1
                    ));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "moved types still placed in khora-core:\n  {}",
        hits.join("\n  ")
    );
}

/// Module paths, file names and type names the naming sweep retired.
const RENAMED: &[&str] = &[
    // khora-core
    "khora_core::utils",
    "khora-core/src/utils",
    "khora_core::context::",
    "khora_core::ui::app::context",
    "khora_core::lane::registry",
    "khora_core::runtime::registry",
    "khora_core::asset::uuid",
    "khora_core::renderer::api::command::encoder",
    "khora_core::renderer::api::command::compute",
    "khora_core::renderer::api::core",
    "khora-core/src/renderer/api/core",
    "khora_core::renderer::api::scene",
    "khora-core/src/renderer/api/scene",
    "khora_core::renderer::api::shader_defs",
    "khora_core::renderer::api::resource::shader_source",
    "khora_core::renderer::api::util::enums",
    "khora_core::renderer::forward_plus",
    "khora_sdk::renderer::scene",
    // khora-data
    "khora_data::ecs::registry",
    "khora_data::scene::registry",
    "khora_data::ecs::components::material_registry",
    "khora-data::ecs::components::material_registry",
    "khora_data::gpu::store",
    // khora-control
    "khora_control::registry",
    "khora_control::context",
    "khora_control::service",
    "khora-control/src/service/",
    // khora-telemetry
    "khora_telemetry::utils",
    "khora_telemetry::service",
    "khora_telemetry::metrics::registry",
    "khora_telemetry::monitoring::registry",
    // khora-io
    "khora_io::vfs",
    "khora-io::vfs",
    "khora-io/src/vfs",
    "VirtualFileSystem",
    "khora_io::asset::service",
    "khora_io::asset::registry",
    "khora_io::serialization::service",
    "khora_io::script_compile",
    "khora_io::script_mirror",
    "khora_io::script_hot_reload",
    "khora_io::asset_resolver",
    "khora_io::shader_hot_reload",
    "script_mirror.rs",
    "script_compile.rs",
    "script_hot_reload.rs",
    // khora-script, khora-infra, khora-lanes
    "khora_script::native::context",
    "khora_script::native::registry",
    "taffy_layout",
    "khora_lanes::render_lane::util::dynamic_uniform_buffer",
    // docs, xtask
    "open_questions",
    "xtask/src/helpers",
];

/// Nothing names a path, file or type the naming sweep retired — in the
/// Rust and Markdown files `scanned_files` covers, and also in the WGSL
/// comments that name their Rust mirror, the repository READMEs and the
/// tracked `.github` files.
#[test]
fn nothing_names_a_path_the_naming_sweep_retired() {
    let root = repo_root();
    let mut files = scanned_files(&root);
    let mut extra = Vec::new();
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            walk(&entry.path().join("src"), &mut extra);
        }
    }
    extra.retain(|p| p.extension().and_then(|e| e.to_str()) == Some("wgsl"));
    for dir in [".github/workflows", ".github/ISSUE_TEMPLATE"] {
        walk(&root.join(dir), &mut extra);
    }
    for file in [
        "README.md",
        "docs/README.md",
        ".agent/README.md",
        ".github/PULL_REQUEST_TEMPLATE.md",
    ] {
        extra.push(root.join(file));
    }
    files.extend(extra);
    let mut hits = Vec::new();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for retired in RENAMED {
                if line.contains(retired) {
                    hits.push(format!("{}:{}: `{retired}`", rel(&root, &file), number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "names the naming sweep retired are still used:\n  {}",
        hits.join("\n  ")
    );
}

/// What scene records replaced: the four serialization strategies, the recipe
/// commands, the payload migrations and the raw memory dump of the world.
const RETIRED_SCENE_CODECS: &[&str] = &[
    "SerializationStrategy",
    "SceneRecipe",
    "SceneCommand",
    "SceneMigration",
    "migrate_payload",
    "serialize_recipe",
    "deserialize_recipe",
    "serialize_archetype",
    "deserialize_archetype",
    "DeserializeArchetypeError",
    "SceneMemoryLayout",
    "archetype_io",
    "khora_data::scene::strategy",
    "khora-data/src/scene/strategy",
    "KH_DEFINITION_RON_V1",
    "KH_ARCHETYPE_V1",
    "KH_MESSAGEPACK_V1",
];

/// The files that held them.
const RETIRED_SCENE_FILES: &[&str] = &[
    "crates/khora-data/src/scene/strategy",
    "crates/khora-data/src/scene/recipe.rs",
    "crates/khora-data/src/scene/migrations.rs",
    "crates/khora-data/src/ecs/world/archetype_io.rs",
    "crates/khora-data/src/ecs/serialization.rs",
];

/// Scenes are written as records now. The strategies, the recipe commands,
/// the payload migrations and the memory dump are gone — their files and
/// every mention of them, with no exception: the projects that held old files
/// were upgraded, and the command that read them is gone too.
#[test]
fn nothing_names_a_retired_scene_codec() {
    let root = repo_root();
    let mut hits = Vec::new();
    for retired in RETIRED_SCENE_FILES {
        if root.join(retired).exists() {
            hits.push(format!("{retired} still exists"));
        }
    }
    for file in scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED_SCENE_CODECS {
                if line.contains(retired) {
                    hits.push(format!("{}:{}: `{retired}`", rel(&root, &file), number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "retired scene codecs still named:\n  {}",
        hits.join("\n  ")
    );
}

/// What reading the first scene format needed, once every project was
/// upgraded: the upgrade command and its name, the recipe strategy it read,
/// the byte-list form of a suspended machine and the binary codec that told
/// the two forms of a machine apart.
const RETIRED_V1_READERS: &[&str] = &[
    // The machine's two forms and their binary codec.
    "SuspendedMachine",
    "SUSPENDED_MACHINE_NAME",
    "FROZEN_MARKER",
    "MACHINE_CODEC",
    "MACHINE_LIMIT",
    "fits_a_save",
    // The upgrade command, by every name it went by.
    "UPGRADE_SCENES_COMMAND",
    "upgrade-scenes",
    "upgrade_scenes",
    "legacy_scene",
    // The one v1 strategy the editor wrote.
    "KH_RECIPE_V1",
];

/// The files and directories that held them.
const RETIRED_V1_FILES: &[&str] = &[
    "xtask/src/commands/legacy_scene",
    "xtask/tests/upgrade_scenes.rs",
    "xtask/tests/upgrade_scenes_breaker.rs",
    "xtask/tests/fixtures/legacy_scenes",
];

/// Where a retired name may still be spelled, and only as written: a file, the
/// retired name, and the exact text the line must spell it as. Each entry is
/// a test that the retired form is *refused*, so it has to build that input;
/// it does not read the form.
const V1_REFUSAL_INPUTS: &[(&str, &str, &str)] = &[
    // `a_scene_holding_the_retired_tagged_machine_form_is_refused_whole`
    // writes a record in the retired tagged form — the serde enum name
    // `khora.SuspendedMachine`, as data — and checks that a scene holding it
    // is refused whole. The Rust type `SuspendedMachine` stays forbidden there.
    (
        "crates/khora-data/tests/scene_records/snapshot_schema.rs",
        "SuspendedMachine",
        "khora.SuspendedMachine",
    ),
];

/// Whether `line` of `file` names `retired` only as a refusal test's input.
fn is_a_refusal_input(file: &str, retired: &str, line: &str) -> bool {
    V1_REFUSAL_INPUTS
        .iter()
        .any(|(allowed_file, allowed_name, spelled)| {
            file == *allowed_file
                && retired == *allowed_name
                && line.contains(spelled)
                // Every mention on the line is the allowed spelling.
                && line.matches(retired).count() == line.matches(spelled).count()
        })
}

/// The owner's projects hold v2 scenes only, so nothing reads the first
/// format any more: the upgrade command, its fixtures, the legacy machine and
/// its binary codec are gone — their files and every mention of them in code
/// and docs. A v1 file is refused as older than the engine reads, naming no
/// command.
#[test]
fn nothing_names_a_v1_scene_reader() {
    let root = repo_root();
    let mut hits = Vec::new();
    for retired in RETIRED_V1_FILES {
        if root.join(retired).exists() {
            hits.push(format!("{retired} still exists"));
        }
    }
    for file in scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let path = rel(&root, &file);
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED_V1_READERS {
                if line.contains(retired) && !is_a_refusal_input(&path, retired, line) {
                    hits.push(format!("{path}:{}: `{retired}`", number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "what read v1 scenes is still named:\n  {}",
        hits.join("\n  ")
    );
}

/// What attached a script before behaviors were components: the two legacy
/// components and their serializable mirrors, their constructor, the
/// writeback that kept them, and the one-time upgrade that converted a
/// project's files away from them, by every name it went by.
const RETIRED_LEGACY_SCRIPTS: &[&str] = &[
    // The state component, its mirror, and every name built on it — the
    // writeback and its update are named after the behavior now.
    "ScriptState",
    // The script component's mirror (and the state's).
    "SerializableScript",
    // The script component's constructor.
    "Script::new(",
    // The writeback's legacy half and its data system.
    "drop_orphaned_states",
    "script_state_writeback",
    // The upgrade command.
    "upgrade-behaviors",
    "upgrade_behaviors",
];

/// The files and directories that held them.
const RETIRED_LEGACY_SCRIPT_FILES: &[&str] = &[
    "crates/khora-data/src/ecs/components/script.rs",
    "crates/khora-data/src/ecs/components/script_state.rs",
    "xtask/src/commands/upgrade_behaviors",
    "xtask/tests/upgrade_behaviors.rs",
];

/// Where a legacy script name may still be spelled, and only as written: a
/// file, the retired name, and the exact text the line must spell it as. The
/// names are data there — the name a save holds a retired component under,
/// declared retired, or the input of a test that such a file loads, or that
/// a script may not take the name — never the Rust type.
const LEGACY_SCRIPT_DATA: &[(&str, &str, &str)] = &[
    // The retirement itself.
    (
        "crates/khora-data/src/scene/retired.rs",
        "ScriptState",
        "RetiredComponent { name: \"ScriptState\" }",
    ),
    // `a_scene_holding_a_script_and_its_state_loads_without_them_and_reports_both`
    // and `a_game_save_holding_a_script_state_loads_without_it_and_reports_it`
    // build files holding the retired name.
    (
        "crates/khora-data/tests/scene_records/retired_script_components.rs",
        "ScriptState",
        "\"ScriptState\"",
    ),
    // `a_script_may_not_declare_the_components_a_behavior_replaced` declares
    // the retired name in a script.
    (
        "crates/khora-io/src/script/mirror.rs",
        "ScriptState",
        "\"ScriptState\"",
    ),
];

/// Whether `line` of `file` names `retired` only as data.
fn is_legacy_script_data(file: &str, retired: &str, line: &str) -> bool {
    LEGACY_SCRIPT_DATA
        .iter()
        .any(|(allowed_file, allowed_name, spelled)| {
            file == *allowed_file
                && retired == *allowed_name
                && line.contains(spelled)
                // Every mention on the line is the allowed spelling.
                && line.matches(retired).count() == line.matches(spelled).count()
        })
}

/// The code the legacy script names are looked for in: every crate whole,
/// the examples, the build tool and its tests — but this file, which names
/// them to forbid them.
fn legacy_script_scanned_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in ["crates", "examples", "xtask/src", "xtask/tests"] {
        walk(&root.join(dir), &mut out);
    }
    out.retain(|path| {
        rel(root, path) != "xtask/tests/retired_paths.rs"
            && matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("rs" | "toml")
            )
    });
    out.sort();
    out
}

/// Behaviors are components, and every project was upgraded to them: the
/// legacy script component, its runtime state, the writeback's legacy half
/// and the upgrade tool are gone — their files and every mention of them in
/// code. A file still holding either component loads without it, reported as
/// retired; that retirement, and the tests that build such a file, are the
/// only places the names are spelled, as data.
#[test]
fn nothing_names_the_legacy_script_components() {
    let root = repo_root();
    let mut hits = Vec::new();
    for retired in RETIRED_LEGACY_SCRIPT_FILES {
        if root.join(retired).exists() {
            hits.push(format!("{retired} still exists"));
        }
    }
    for file in legacy_script_scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let path = rel(&root, &file);
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED_LEGACY_SCRIPTS {
                if line.contains(retired) && !is_legacy_script_data(&path, retired, line) {
                    hits.push(format!("{path}:{}: `{retired}`", number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "the legacy script components are still named:\n  {}",
        hits.join("\n  ")
    );
}

/// The crates whose only use of bincode was the v1 scene codec: the derives
/// on the engine's value types and the binary form of a suspended machine.
const BINCODE_FREE_CRATES: &[&str] = &["crates/khora-core", "crates/khora-lanes"];

/// bincode left `khora-core` and `khora-lanes` with the v1 codec: neither
/// manifest declares it, and nothing in their sources or tests names it.
/// (`khora-io`, `khora-agents` and `xtask` keep it, for the asset index.)
#[test]
fn khora_core_and_khora_lanes_do_not_use_bincode() {
    let root = repo_root();
    let mut hits = Vec::new();
    for krate in BINCODE_FREE_CRATES {
        let manifest = root.join(krate).join("Cargo.toml");
        let text = fs::read_to_string(&manifest)
            .unwrap_or_else(|e| panic!("{}: {e}", rel(&root, &manifest)));
        for (number, line) in text.lines().enumerate() {
            let declared = line.split('#').next().unwrap_or_default();
            if declared.contains("bincode") {
                hits.push(format!(
                    "{}:{}: declares bincode",
                    rel(&root, &manifest),
                    number + 1
                ));
            }
        }
        let mut sources = Vec::new();
        walk(&root.join(krate).join("src"), &mut sources);
        walk(&root.join(krate).join("tests"), &mut sources);
        walk(&root.join(krate).join("benches"), &mut sources);
        sources.retain(|p| p.extension().and_then(|e| e.to_str()) == Some("rs"));
        sources.sort();
        for file in sources {
            let Ok(text) = fs::read_to_string(&file) else {
                continue;
            };
            for (number, line) in text.lines().enumerate() {
                if line.contains("bincode") {
                    hits.push(format!(
                        "{}:{}: names bincode",
                        rel(&root, &file),
                        number + 1
                    ));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "bincode is still used where only the v1 codec needed it:\n  {}",
        hits.join("\n  ")
    );
}

/// What the agents/lanes contract left with no caller, deleted in its
/// cleanup: the per-phase plugin hook, the dependency condition no agent set,
/// the scheduler's constructor that took an id list and a DCC context it never
/// read (`ExecutionScheduler::from_registry` takes the registry alone), and
/// the lit pipeline no lane resolved (the lit lanes use `lit_forward` and
/// `forward_plus`).
const RETIRED_CONTRACT_SHIMS: &[&str] = &[
    "EnginePlugin",
    "register_plugin",
    "DependencyCondition",
    "ExecutionScheduler::new",
    "khora::pipelines::standard_pbr",
    "standard_pbr.wgsl",
];

/// The files that held them.
const RETIRED_CONTRACT_SHIM_FILES: &[&str] = &[
    "crates/khora-control/src/plugin.rs",
    "crates/khora-infra/src/graphics/shader/shaders/pipelines/standard_pbr.wgsl",
];

/// The shims the agents/lanes contract replaced are gone — their files and
/// every mention of them in code and docs.
#[test]
fn nothing_names_a_shim_the_contract_replaced() {
    let root = repo_root();
    let mut hits = Vec::new();
    for retired in RETIRED_CONTRACT_SHIM_FILES {
        if root.join(retired).exists() {
            hits.push(format!("{retired} still exists"));
        }
    }
    for file in scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED_CONTRACT_SHIMS {
                if line.contains(retired) {
                    hits.push(format!("{}:{}: `{retired}`", rel(&root, &file), number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "shims the contract replaced are still named:\n  {}",
        hits.join("\n  ")
    );
}

/// The homes a family left when it moved into its own folder,
/// `crates/khora-lanes/src/<family>/`: its `<domain>_lane` module in
/// khora-lanes and its `<domain>_agent` module in khora-agents, as module
/// paths and as source paths. A family adds its four spellings when it moves.
const RETIRED_FAMILY_HOMES: &[&str] = &[
    "khora_lanes::audio_lane",
    "khora_agents::audio_agent",
    "khora-lanes/src/audio_lane",
    "khora-agents/src/audio_agent",
    "khora_lanes::loading_lane",
    "khora_agents::loading_agent",
    "khora-lanes/src/loading_lane",
    "khora-agents/src/loading_agent",
    "khora_lanes::physics_lane",
    "khora_agents::physics_agent",
    "khora-lanes/src/physics_lane",
    "khora-agents/src/physics_agent",
    "khora_lanes::skybox_lane",
    "khora_agents::skybox_agent",
    "khora-lanes/src/skybox_lane",
    "khora-agents/src/skybox_agent",
    "khora_lanes::shadow_lane",
    "khora_agents::shadow_agent",
    "khora-lanes/src/shadow_lane",
    "khora-agents/src/shadow_agent",
    "khora_lanes::ui_lane",
    "khora_agents::ui_agent",
    "khora-lanes/src/ui_lane",
    "khora-agents/src/ui_agent",
    "khora_lanes::overlay_lane",
    "khora_agents::overlay_agent",
    "khora-lanes/src/overlay_lane",
    "khora-agents/src/overlay_agent",
    "khora_lanes::render_lane",
    "khora_agents::render_agent",
    "khora-lanes/src/render_lane",
    "khora-agents/src/render_agent",
    "khora_lanes::script_lane",
    "khora_agents::script_agent",
    "khora-lanes/src/script_lane",
    "khora-agents/src/script_agent",
];

/// The files `nothing_names_the_old_home_of_a_moved_family` reads: those
/// `scanned_files` covers, the repository READMEs, and the installer scripts
/// under `.agent/` (they map each reference doc to the source folders it
/// covers).
fn family_home_scanned_files(root: &Path) -> Vec<PathBuf> {
    let mut files = scanned_files(root);
    for file in ["README.md", "docs/README.md", ".agent/README.md"] {
        let path = root.join(file);
        if path.is_file() {
            files.push(path);
        }
    }
    let mut scripts = Vec::new();
    walk(&root.join(".agent"), &mut scripts);
    scripts.retain(|path| {
        path.extension().and_then(|e| e.to_str()) == Some("mjs")
            && !rel(root, path).contains("/node_modules/")
    });
    files.extend(scripts);
    files.sort();
    files.dedup();
    files
}

/// A family that moved into its own folder is named there only: nothing in
/// code, docs or the installer still names its `<domain>_lane` or
/// `<domain>_agent` module, by module path or by source path.
#[test]
fn nothing_names_the_old_home_of_a_moved_family() {
    let root = repo_root();
    let mut hits = Vec::new();
    for file in family_home_scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED_FAMILY_HOMES {
                if line.contains(retired) {
                    hits.push(format!("{}:{}: `{retired}`", rel(&root, &file), number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "the old homes of moved families are still named:\n  {}",
        hits.join("\n  ")
    );
}

/// The old home of the `LaneAgent`, before its folder was named for it: the
/// `agent` module of khora-agents, as a module path and as a source path.
/// Each is matched as a whole name (`names_whole`), so the new home,
/// `khora_agents::lane_agent` and `khora-agents/src/lane_agent/`, never
/// matches.
const RETIRED_LANE_AGENT_HOMES: &[&str] = &["khora_agents::agent", "khora-agents/src/agent"];

/// The folder that held it.
const RETIRED_LANE_AGENT_FOLDER: &str = "crates/khora-agents/src/agent";

/// Whether `line` names `name` as a whole: an occurrence not followed by a
/// letter, a digit or `_`. `khora_agents::agent::LaneAgent`,
/// `use khora_agents::agent;` and `khora-agents/src/agent/mod.rs` name
/// `khora_agents::agent` or `khora-agents/src/agent`;
/// `khora_agents::agents` and `khora-agents/src/agent_x` do not.
fn names_whole(line: &str, name: &str) -> bool {
    line.match_indices(name).any(|(at, _)| {
        !line[at + name.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

/// The `LaneAgent`'s folder is named for it: `crates/khora-agents/src/agent/`
/// is gone, and nothing in code, docs or the installer scripts names it, by
/// module path (`khora_agents::agent::…`) or by source path
/// (`crates/khora-agents/src/agent/…`). Read: the files
/// `family_home_scanned_files` reads, and the build tool's tests but this
/// file, which names the old home to forbid it.
#[test]
fn nothing_names_the_old_home_of_the_lane_agent() {
    let root = repo_root();
    let mut hits = Vec::new();
    if root.join(RETIRED_LANE_AGENT_FOLDER).exists() {
        hits.push(format!("{RETIRED_LANE_AGENT_FOLDER}/ still exists"));
    }
    let mut files = family_home_scanned_files(&root);
    let mut xtask_tests = Vec::new();
    walk(&root.join("xtask/tests"), &mut xtask_tests);
    xtask_tests.retain(|path| {
        rel(&root, path) != "xtask/tests/retired_paths.rs"
            && path.extension().and_then(|e| e.to_str()) == Some("rs")
    });
    files.extend(xtask_tests);
    files.sort();
    files.dedup();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED_LANE_AGENT_HOMES {
                if names_whole(line, retired) {
                    hits.push(format!("{}:{}: `{retired}`", rel(&root, &file), number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "the LaneAgent's old home is still named (it is `khora_agents::lane_agent`, \
         `crates/khora-agents/src/lane_agent/`):\n  {}",
        hits.join("\n  ")
    );
}

/// The old home is matched as a whole name: every spelling of the old module
/// and source path is caught, and the new home, which contains `agent` too,
/// never is.
#[test]
fn the_old_lane_agent_home_is_told_from_the_new_one() {
    let old = [
        "use khora_agents::agent::LaneAgent;",
        "use khora_agents::agent::{lane_agent, LaneAgent};",
        "use khora_agents::agent;",
        "`khora_agents::agent::run_frame`",
        "see `crates/khora-agents/src/agent/mod.rs`",
        "`khora-agents/src/agent/{layer,wake}.rs`",
        "`khora-agents/src/agent/`",
        "\"crates/khora-agents/src/agent\"",
    ];
    for line in old {
        assert!(
            RETIRED_LANE_AGENT_HOMES
                .iter()
                .any(|retired| names_whole(line, retired)),
            "not caught: {line}"
        );
    }
    let new = [
        "use khora_agents::lane_agent::LaneAgent;",
        "use khora_agents::lane_agent::{lane_agent, LaneAgent};",
        "use khora_agents::lane_agent;",
        "see `crates/khora-agents/src/lane_agent/mod.rs`",
        "`khora-agents/src/lane_agent/`",
        "use khora_core::agent::Agent;",
        "`crates/khora-core/src/agent/registration.rs`",
        "use khora_agents::registered_agent::lane_agents;",
        "crates/khora-agents/src/lane_agent/agent.rs",
    ];
    for line in new {
        assert!(
            !RETIRED_LANE_AGENT_HOMES
                .iter()
                .any(|retired| names_whole(line, retired)),
            "caught by mistake: {line}"
        );
    }
}

/// The `LaneAgent`'s old folder is not named by a crate-relative path either:
/// a line about khora-agents (it names `khora-agents` or `khora_agents`, and
/// not khora-core, whose own `agent/` folder is current) never names a bare
/// `agent/…` path, such as `agent/mod.rs` in the crate map.
#[test]
fn nothing_names_the_old_lane_agent_folder_relative_to_its_crate() {
    let root = repo_root();
    let mut hits = Vec::new();
    for file in family_home_scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            let about_agents = line.contains("khora-agents") || line.contains("khora_agents");
            let about_core = line.contains("khora-core") || line.contains("khora_core");
            if !about_agents || about_core {
                continue;
            }
            let bare = line.match_indices("agent/").any(|(at, _)| {
                !line[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || "_-/".contains(c))
            });
            if bare {
                hits.push(format!("{}:{}", rel(&root, &file), number + 1));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "a line about khora-agents names its old `agent/` folder (it is `lane_agent/`):\n  {}",
        hits.join("\n  ")
    );
}

/// The integration-test trees whose tests were regrouped by family.
const FAMILY_TEST_ROOTS: &[&str] = &["khora-agents/tests/it/", "khora-lanes/tests/it/"];

/// A family test cited by path is cited where it lives: every
/// `khora-agents/tests/it/…` or `khora-lanes/tests/it/…` path the files
/// `family_home_scanned_files` reads names a file or folder that exists, so
/// none still points at the home a test had before the tests were grouped by
/// family (`tests/it/overlays/`, `tests/it/audio_family.rs`, …).
#[test]
fn cited_family_test_paths_name_where_the_tests_live() {
    let root = repo_root();
    let mut hits = Vec::new();
    for file in family_home_scanned_files(&root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for tree in FAMILY_TEST_ROOTS {
                for (at, _) in line.match_indices(tree) {
                    let cited: String = line[at..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || "_-./".contains(*c))
                        .collect();
                    let cited = cited.trim_end_matches(['.', '/']);
                    if !root.join("crates").join(cited).exists() {
                        hits.push(format!("{}:{}: `{cited}`", rel(&root, &file), number + 1));
                    }
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "family tests cited at a path that no longer exists:\n  {}",
        hits.join("\n  ")
    );
}

/// The files the mesh and material residencies left when they moved under
/// `crates/khora-data/src/residency/`: their `DataSystem`s in `ecs/systems/`.
/// Each run fn and registration now sits in its residency's file
/// (`mesh_on_gpu.rs`, `material_on_gpu.rs`); the `DataSystem`s keep their
/// names, `gpu_mesh_sync` and `gpu_material_sync`.
const RETIRED_RESIDENCY_FILES: &[&str] = &[
    "crates/khora-data/src/ecs/systems/gpu_mesh_sync.rs",
    "crates/khora-data/src/ecs/systems/gpu_material_sync.rs",
];

/// Those homes as module paths and as source paths. Each is matched as a whole
/// name (`names_whole`), so the `DataSystem` names alone (`"gpu_mesh_sync"`),
/// and a longer name that starts like one (`gpu_mesh_sync_system`), never
/// match.
const RETIRED_RESIDENCY_HOMES: &[&str] = &[
    "systems::gpu_mesh_sync",
    "systems::gpu_material_sync",
    "systems/gpu_mesh_sync",
    "systems/gpu_material_sync",
    "gpu_mesh_sync.rs",
    "gpu_material_sync.rs",
];

/// A residency is named where it lives: the mesh and material `DataSystem`s'
/// files under `crates/khora-data/src/ecs/systems/` are gone, and nothing in
/// code, docs or the installer scripts names them, by module path
/// (`khora_data::ecs::systems::gpu_mesh_sync`) or by source path. Read: the
/// files `family_home_scanned_files` reads, and the build tool's tests but
/// this file, which names the old homes to forbid them. The `DataSystem` names
/// `gpu_mesh_sync` and `gpu_material_sync` stay.
#[test]
fn nothing_names_the_old_home_of_a_residency() {
    let root = repo_root();
    let mut hits = Vec::new();
    for retired in RETIRED_RESIDENCY_FILES {
        if root.join(retired).exists() {
            hits.push(format!("{retired} still exists"));
        }
    }
    let mut files = family_home_scanned_files(&root);
    let mut xtask_tests = Vec::new();
    walk(&root.join("xtask/tests"), &mut xtask_tests);
    xtask_tests.retain(|path| {
        rel(&root, path) != "xtask/tests/retired_paths.rs"
            && path.extension().and_then(|e| e.to_str()) == Some("rs")
    });
    files.extend(xtask_tests);
    files.sort();
    files.dedup();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for retired in RETIRED_RESIDENCY_HOMES {
                if names_whole(line, retired) {
                    hits.push(format!("{}:{}: `{retired}`", rel(&root, &file), number + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "the old homes of the residencies are still named (they live in \
         `crates/khora-data/src/residency/`):\n  {}",
        hits.join("\n  ")
    );
}

/// The old residency homes are told from the `DataSystem` names they kept:
/// every spelling of the old module and source paths is caught, and the
/// names `gpu_mesh_sync` and `gpu_material_sync`, the run fns and the new
/// homes never are.
#[test]
fn the_old_residency_homes_are_told_from_the_datasystem_names() {
    let old = [
        "use khora_data::ecs::systems::gpu_mesh_sync as _;",
        "use khora_data::ecs::systems::gpu_material_sync as _;",
        "use crate::ecs::systems::gpu_mesh_sync;",
        "see `crates/khora-data/src/ecs/systems/gpu_material_sync.rs`",
        "`khora-data/src/ecs/systems/gpu_mesh_sync.rs`",
        "`ecs/systems/gpu_material_sync`",
        "the run fn in `gpu_mesh_sync.rs`",
    ];
    for line in old {
        assert!(
            RETIRED_RESIDENCY_HOMES
                .iter()
                .any(|retired| names_whole(line, retired)),
            "not caught: {line}"
        );
    }
    let new = [
        "crate::register_residency!(name = \"gpu_material_sync\", run = run, after = [\"gpu_mesh_sync\"]);",
        "    for name in [\"image_on_gpu\", \"gpu_mesh_sync\", \"gpu_material_sync\"] {",
        "//! system runs before both `gpu_material_sync` and `gpu_mesh_sync`, so a",
        "    const NAME: &'static str = \"gpu_mesh_sync\";",
        "fn gpu_mesh_sync_system(",
        "use crate::ecs::systems::gpu_mesh_sync_system;",
        "use crate::residency::MeshOnGpu;",
        "see `crates/khora-data/src/residency/mesh_on_gpu.rs`",
        "`crates/khora-data/src/residency/material_on_gpu.rs`",
    ];
    for line in new {
        assert!(
            !RETIRED_RESIDENCY_HOMES
                .iter()
                .any(|retired| names_whole(line, retired)),
            "caught by mistake: {line}"
        );
    }
}

/// Files that name what other engines call a stamp, for a reader who comes from one.
const NAMES_OTHER_ENGINES_WORD: &[&str] = &["docs/src/tutorials/coming-from-another-engine.md"];

/// A linked piece of a scene is a **stamp**, its copy an **imprint**: no
/// tracked file nor its name holds the former word, `prefab`.
#[test]
fn nothing_is_called_a_prefab() {
    let root = repo_root();
    let mut hits = Vec::new();
    for file in scanned_files(&root) {
        let name = rel(&root, &file);
        if name.to_lowercase().contains("prefab") {
            hits.push(format!("{name}: its name"));
        }
        if NAMES_OTHER_ENGINES_WORD.contains(&name.as_str()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            if line.to_lowercase().contains("prefab") {
                hits.push(format!("{name}:{}", number + 1));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "still called a prefab:\n  {}",
        hits.join("\n  ")
    );
}

/// Dead items whose names are too common to forbid everywhere: the file or
/// directory they lived in, the text that declared them, and what they were.
/// The `allow(dead_code)` that hid them goes with them.
const DELETED_DEAD_ITEMS: &[(&str, &str, &str)] = &[
    (
        "crates/khora-core/src/agent",
        "pub condition",
        "`AgentDependency.condition`, always `None`",
    ),
    (
        "crates/khora-control/src",
        "fn get_agent",
        "`DccService::get_agent`, never called",
    ),
    (
        "crates/khora-control/src",
        "fn insert_after",
        "`ExecutionScheduler::insert_after`: an app orders its phases through `EngineApp`",
    ),
    (
        "crates/khora-control/src",
        "fn insert_before",
        "`ExecutionScheduler::insert_before`: an app orders its phases through `EngineApp`",
    ),
    (
        "crates/khora-control/src",
        "fn remove_phase",
        "`ExecutionScheduler::remove_phase`: an app removes its phases through `EngineApp`",
    ),
    (
        "crates/khora-infra/src/graphics/wgpu",
        "fn backend_name",
        "`backend_name`, never called",
    ),
    (
        "crates/khora-infra/src/graphics/wgpu/backend.rs",
        "allow(dead_code)",
        "the allow that hid `backend_name`",
    ),
    (
        "crates/khora-editor/src",
        "fn focus_on",
        "`EditorCamera::focus_on`, bound to no input",
    ),
    (
        "crates/khora-editor/src/camera.rs",
        "allow(dead_code)",
        "the allow that hid `EditorCamera::focus_on`",
    ),
    (
        "crates/khora-editor/src/widgets/tile.rs",
        "pub hovered",
        "`AssetTileInteraction::hovered`, never read",
    ),
    (
        "crates/khora-editor/src/widgets/tile.rs",
        "allow(dead_code)",
        "the allow that hid `AssetTileInteraction::hovered`",
    ),
    (
        "crates/khora-editor/src/panels/asset_browser",
        "SpawnStamp { abs_path",
        "`ActivationKind::SpawnStamp`'s `abs_path`, never read",
    ),
    (
        "crates/khora-editor/src/panels/asset_browser",
        "fn icon(&self)",
        "`AssetTypeHandler::icon`, never called",
    ),
    (
        "crates/khora-editor/src",
        "fn category_label(&self)",
        "`AssetTypeHandler::category_label`, never called",
    ),
    (
        "crates/khora-editor/src/panels/asset_browser/handlers.rs",
        "allow(dead_code)",
        "the allows that hid the asset handlers' unused items",
    ),
];

/// The dead items the contract's cleanup deleted stay deleted, and so do the
/// `allow(dead_code)` attributes that hid them.
#[test]
fn the_dead_items_the_contract_cleanup_deleted_stay_deleted() {
    let root = repo_root();
    let mut hits = Vec::new();
    for (place, declared, what) in DELETED_DEAD_ITEMS {
        let place = root.join(place);
        let mut files = Vec::new();
        if place.is_dir() {
            walk(&place, &mut files);
        } else {
            files.push(place);
        }
        files.retain(|p| p.extension().and_then(|e| e.to_str()) == Some("rs"));
        files.sort();
        for file in files {
            let Ok(text) = fs::read_to_string(&file) else {
                continue;
            };
            for (number, line) in text.lines().enumerate() {
                if line.contains(declared) {
                    hits.push(format!(
                        "{}:{}: `{declared}` — {what}",
                        rel(&root, &file),
                        number + 1
                    ));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "dead items the contract's cleanup deleted are back:\n  {}",
        hits.join("\n  ")
    );
}

fn scanned_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in [
        "docs/src",
        ".agent/engine",
        ".agent/gamedev",
        "examples",
        "xtask/src",
    ] {
        walk(&root.join(dir), &mut out);
    }
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            walk(&entry.path().join("src"), &mut out);
            walk(&entry.path().join("tests"), &mut out);
        }
    }
    out.retain(|path| {
        let r = rel(root, path);
        // Dated logs record history in the words of their day.
        !r.contains("/knowledge/")
            && r != "docs/src/roadmap.md"
            && matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("rs" | "md" | "toml")
            )
    });
    out.sort();
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) != Some("target") {
                walk(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| panic!("{} has no parent", env!("CARGO_MANIFEST_DIR")))
}
