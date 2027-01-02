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

//! What a `.erg` script depends on: the modules it imports.

use khora_core::asset::AssetUUID;

/// Collects the UUIDs, by `uuid_of`, of the modules a `.erg` script at `path` imports.
///
/// The script's [dependency reader](crate::asset::DependenciesOf): they are its
/// dependencies in the asset index. Script hot reload reads imports from the
/// files instead, an `.erg` edited in place being never reindexed. Bytes that
/// are not UTF-8 contribute nothing: the decoder reports them.
pub(super) fn script_dependencies(
    path: &str,
    bytes: &[u8],
    uuid_of: &dyn Fn(&str) -> AssetUUID,
) -> Vec<AssetUUID> {
    let Ok(source) = std::str::from_utf8(bytes) else {
        log::warn!("asset index: script '{path}' is not valid UTF-8");
        return Vec::new();
    };

    // An `import` is written from the script folder, not from the importing
    // file — `"combat/damage.erg"` means the same thing wherever it is written,
    // which lets a file move without rewriting its importers. An `.erg` outside
    // that folder is no script: it imports nothing, because nothing compiles it.
    if crate::script::layout::module_of(path).is_none() {
        return Vec::new();
    }
    let root = crate::script::layout::SCRIPT_DIR;
    khora_script::modules::imports_of(source)
        .into_iter()
        // In normal form, as the compiler reads it; one it refuses names no
        // module, and one the engine serves from memory names no file.
        .filter_map(|import| khora_script::modules::normalise(&import).ok())
        .filter(|import| !khora_script::ENGINE_MODULES.contains(&import.as_str()))
        .map(|import| uuid_of(&format!("{root}/{import}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{kinds, AssetKind, AssetUUID};

    use crate::asset::extract_dependencies;
    use crate::asset::id_registry::AssetIdRegistry;

    /// Extracts with every path on its `new_v5` default, as an index with no registry.
    fn extract(kind: AssetKind, path: &str, bytes: &[u8]) -> Vec<AssetUUID> {
        extract_dependencies(kind, path, bytes, &AssetUUID::new_v5)
    }

    /// Extracts with every path resolved through `registry`, as the index does.
    fn extract_through(registry: &AssetIdRegistry, path: &str, bytes: &[u8]) -> Vec<AssetUUID> {
        extract_dependencies(kinds::SCRIPT, path, bytes, &|rel| registry.resolve(rel))
    }

    /// **An import is recorded as a dependency on the module it names.**
    #[test]
    fn an_import_becomes_the_uuid_of_the_file_it_names() {
        let source = br#"import "combat/damage.erg";
                         fn void Main() { }"#;
        let deps = extract(kinds::SCRIPT, "scripts/ai/guard.erg", source);

        assert_eq!(deps, vec![AssetUUID::new_v5("scripts/combat/damage.erg")]);
    }

    /// An import means the same thing wherever it is written, which is what
    /// lets a file be moved without rewriting the files that import it.
    #[test]
    fn an_import_is_relative_to_the_root_not_to_the_importing_file() {
        let source = br#"import "shared.erg"; fn void Main() { }"#;

        let shallow = extract(kinds::SCRIPT, "scripts/a.erg", source);
        let deep = extract(kinds::SCRIPT, "scripts/very/deep/b.erg", source);

        assert_eq!(shallow, deep, "the same import names the same module");
        assert_eq!(shallow, vec![AssetUUID::new_v5("scripts/shared.erg")]);
    }

    /// **An import names its module in normal form**, as the compiler reads
    /// it: `./combat/damage.erg` and `combat\damage.erg` are `combat/damage.erg`.
    #[test]
    fn an_import_spelled_another_way_depends_on_the_module_it_names() {
        let source = br#"import "./combat/damage.erg";
                         import "combat\\damage.erg";
                         fn void Main() { }"#;
        let deps = extract(kinds::SCRIPT, "scripts/ai/guard.erg", source);

        assert_eq!(deps, vec![AssetUUID::new_v5("scripts/combat/damage.erg")]);
    }

    /// **An import the compiler refuses names no module**, so it is no dependency.
    #[test]
    fn an_import_that_names_no_module_is_no_dependency() {
        let source = br#"import "../outside.erg"; fn void Main() { }"#;
        let deps = extract(kinds::SCRIPT, "scripts/main.erg", source);

        assert!(deps.is_empty(), "{deps:?}");
    }

    /// **An import the engine serves from memory names no file**, so it is no
    /// dependency: the compiler never reads `scripts/engine/components.erg`.
    #[test]
    fn an_import_the_engine_serves_is_no_dependency() {
        let source = br#"import "engine/components.erg"; fn void Main() { }"#;
        let deps = extract(kinds::SCRIPT, "scripts/main.erg", source);

        assert!(deps.is_empty(), "{deps:?}");
    }

    /// **An import of a renamed module depends on the module's frozen UUID**,
    /// the one the module is indexed under, not its new path's default.
    #[test]
    fn an_import_of_a_renamed_module_depends_on_its_frozen_uuid() {
        let dir = tempfile::tempdir().expect("a project folder");
        let mut registry = AssetIdRegistry::load_or_unread(&crate::trust::FileGuard::new(
            dir.path(),
            crate::trust::Trust::Project,
            crate::trust::Refusals::detached(),
        ));
        registry.rename("scripts/combat/hurt.erg", "scripts/combat/damage.erg");
        let source = br#"import "combat/damage.erg"; fn void Main() { }"#;

        let deps = extract_through(&registry, "scripts/ai/guard.erg", source);

        assert_eq!(deps, vec![AssetUUID::new_v5("scripts/combat/hurt.erg")]);
        assert_eq!(deps, vec![registry.resolve("scripts/combat/damage.erg")]);
    }

    /// **An import of a module at a path whose default another path holds**
    /// depends on the module's derived UUID, never on the renamed one's.
    #[test]
    fn an_import_of_a_module_at_a_held_default_depends_on_its_derived_uuid() {
        let dir = tempfile::tempdir().expect("a project folder");
        let mut registry = AssetIdRegistry::load_or_unread(&crate::trust::FileGuard::new(
            dir.path(),
            crate::trust::Trust::Project,
            crate::trust::Refusals::detached(),
        ));
        registry.rename("scripts/shared.erg", "scripts/common.erg");
        let source = br#"import "shared.erg"; fn void Main() { }"#;

        let deps = extract_through(&registry, "scripts/main.erg", source);

        let derived = registry.resolve("scripts/shared.erg");
        assert_ne!(derived, AssetUUID::new_v5("scripts/shared.erg"));
        assert_eq!(deps, vec![derived]);
    }

    /// **A file at the top of the assets is no script**: it is never compiled,
    /// so what it imports is no edge for hot-reload to walk.
    #[test]
    fn an_erg_at_the_top_level_has_no_edges() {
        let source = br#"import "helper.erg"; fn void Main() { }"#;
        let deps = extract(kinds::SCRIPT, "guard.erg", source);

        assert!(deps.is_empty(), "{deps:?}");
    }

    /// **An `.erg` outside `scripts/` has no edges**, whatever folder or case it is under.
    #[test]
    fn an_erg_outside_the_script_folder_has_no_edges() {
        let source = br#"import "helper.erg"; fn void Main() { }"#;

        for path in [
            "props/x.erg",
            "Scripts/x.erg",
            "scriptsextra/x.erg",
            "props/scripts/x.erg",
        ] {
            let deps = extract(kinds::SCRIPT, path, source);
            assert!(deps.is_empty(), "{path}: {deps:?}");
        }
    }

    /// A module's extension is `.erg` in lower case: a file in place spelled
    /// `.ERG` is no module — nothing compiles it — and imports nothing.
    #[test]
    fn a_file_in_place_with_a_capital_extension_has_no_edges() {
        let source = br#"import "combat/damage.erg"; fn void Main() { }"#;
        let deps = extract(kinds::SCRIPT, "scripts/ai/Guard.ERG", source);

        assert!(deps.is_empty(), "{deps:?}");
    }

    #[test]
    fn a_script_with_no_imports_has_no_dependencies() {
        let deps = extract(kinds::SCRIPT, "scripts/leaf.erg", b"fn void Main() { }");
        assert!(deps.is_empty());
    }

    /// Deduplicated and sorted, like every other extractor — the index
    /// builder's contract is byte-determinism.
    #[test]
    fn dependencies_come_back_sorted_and_deduplicated() {
        let source = br#"import "b.erg";
                         import "a.erg";
                         import "b.erg";
                         fn void Main() { }"#;
        let deps = extract(kinds::SCRIPT, "scripts/main.erg", source);

        assert_eq!(deps.len(), 2);
        let mut sorted = deps.clone();
        sorted.sort();
        assert_eq!(deps, sorted);
    }

    /// Reported once, by the decoder — putting the same message in the log
    /// twice for one mistake helps nobody.
    #[test]
    fn bytes_that_are_not_text_contribute_nothing() {
        let deps = extract(kinds::SCRIPT, "scripts/broken.erg", &[0xff, 0xfe]);
        assert!(deps.is_empty());
    }
}
