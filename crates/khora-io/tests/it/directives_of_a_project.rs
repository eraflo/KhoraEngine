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

//! What a studio says of old saves, `saves.ron` at the root of its project: read beside the levels
//! of a loose project and of a packed game, and sealed with the pack.

use std::path::Path;
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetUUID, CompressionKind};
use khora_core::problems::{ProblemSource, Problems};
use khora_io::asset::signing::{PackSigner, SignedManifest};
use khora_io::asset::{
    AssetIdRegistry, AssetIndex, AssetService, PackBuilder, PackLoader, PackOutput,
    PACK_HEADER_SIZE,
};
use khora_io::levels::{AssetLevels, LevelSource};
use khora_io::trust::{FileGuard, ProjectFile, Refusals, Trust};
use khora_telemetry::MetricsRegistry;

/// Where a pack lists the file: beside the assets, as in the project.
const PACKED_AT: &str = "../saves.ron";

/// The one level of the project.
const CAVE: &str = "scenes/cave.kscene";

/// A file of two directives.
const DIRECTIVES: &str = r#"[
    Forget(name: "lighter", level: "scenes/cave.kscene", entity: 1, component: "RigidBody"),
    Default(name: "armoured", component: "Health", path: "armour", value: 50),
]"#;

/// The names of [`DIRECTIVES`], in their order.
const NAMES: [&str; 2] = ["lighter", "armoured"];

/// Returns a project of one level, saying `directives` of old saves when it says anything.
fn project(directives: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let level = dir.path().join("project/assets").join(CAVE);
    std::fs::create_dir_all(level.parent().expect("a folder")).expect("the folders");
    std::fs::write(level, b"a level").expect("the level is written");
    if let Some(text) = directives {
        std::fs::write(dir.path().join("project/saves.ron"), text).expect("the file is written");
    }
    dir
}

/// Returns a service over the loose files of the project in `dir`.
fn loose(dir: &Path) -> AssetService {
    let root = dir.join("project");
    let guard = FileGuard::new(&root, Trust::Project, Refusals::detached());
    let ids = AssetIdRegistry::load_or_unread(&guard);
    AssetService::open_loose_files(&root, &ids, Arc::new(MetricsRegistry::new()))
        .expect("the project opens")
}

/// Returns the pack builder's outcome over the project in `dir`, signed.
fn pack(dir: &Path, compression: CompressionKind) -> anyhow::Result<PackOutput> {
    let signer = PackSigner::load_or_create(&dir.join("signing")).expect("a signing key");
    PackBuilder::new(&dir.join("project/assets"), &dir.join("exe"))
        .with_compression(compression)
        .with_signer(&signer)
        .build()
}

/// Returns a service over the pack `out` of the project in `dir`, refusing to `problems`.
fn packed(dir: &Path, out: &PackOutput, problems: &Arc<Problems>) -> AssetService {
    let index = std::fs::read(&out.index_bin).expect("index.bin reads");
    let key = PackSigner::load_or_create(&dir.join("signing"))
        .expect("the key the pack was signed by")
        .public_key();
    let signed = std::fs::read(out.manifest_bin.as_ref().expect("a manifest"));
    let manifest = SignedManifest::decode(&signed.expect("manifest.bin reads"))
        .expect("a signed manifest")
        .verify(&key, &index)
        .expect("the manifest verifies");
    let pack = std::fs::File::open(&out.data_pack).expect("data.pack opens");
    let loader = PackLoader::new(pack).expect("a valid pack header");
    let metrics = Arc::new(MetricsRegistry::new());
    let mut service = AssetService::new(&index, Box::new(loader), metrics, Some(manifest))
        .expect("a service over the pack");
    service.set_refusals(Arc::new(Refusals::new(Some(Arc::clone(problems)), None)));
    service
}

/// Returns the levels `service` reads.
fn levels(service: AssetService) -> AssetLevels {
    AssetLevels::new(Arc::new(Mutex::new(service)))
}

/// Fails unless `service` reads the file as it was written, and its directives in their order.
#[track_caller]
fn assert_read(service: AssetService) {
    let bytes = service.reader().project_file(ProjectFile::SaveDirectives);
    let bytes = bytes.expect("it reads").expect("it is there");
    assert_eq!(bytes, DIRECTIVES.as_bytes());

    let read = levels(service).directives().expect("they parse");

    assert_eq!(read.names().collect::<Vec<_>>(), NAMES);
}

/// Fails unless `service` finds no file, and no directive.
#[track_caller]
fn assert_none(service: AssetService) {
    let bytes = service.reader().project_file(ProjectFile::SaveDirectives);
    assert_eq!(bytes.expect("none is not a failure"), None);

    let read = levels(service).directives().expect("none is not a failure");

    assert!(read.is_empty());
}

/// **A loose project's directives are read from its root**, and one without them has none.
#[test]
fn a_loose_project_reads_its_directives() {
    assert_read(loose(project(Some(DIRECTIVES)).path()));
    assert_none(loose(project(None).path()));
}

/// **A loose project's directives are read at each ask**: written while the game runs, they are
/// those of the next save loaded.
#[test]
fn directives_written_since_are_read_at_the_next_ask() {
    let dir = project(None);
    let levels = levels(loose(dir.path()));
    assert!(levels.directives().expect("none").is_empty());

    std::fs::write(dir.path().join("project/saves.ron"), DIRECTIVES).expect("written");

    let read = levels.directives().expect("they parse");
    assert_eq!(read.names().collect::<Vec<_>>(), NAMES);
}

/// **A packed game reads the directives of the project it was built from**, compressed or not, and
/// one built without them has none.
#[test]
fn a_packed_game_reads_its_directives() {
    let problems = Arc::new(Problems::default());
    for compression in [CompressionKind::None, CompressionKind::Lz4] {
        let dir = project(Some(DIRECTIVES));
        let out = pack(dir.path(), compression).expect("the project packs");
        let index = std::fs::read(&out.index_bin).expect("index.bin reads");
        let index = AssetIndex::new(&index).expect("the index reads");
        assert!(index.external_file(PACKED_AT).is_some(), "{compression:?}");
        assert_eq!(index.iter_all().count(), 1, "the level alone is an asset");
        assert_read(packed(dir.path(), &out, &problems));

        let dir = project(None);
        let out = pack(dir.path(), compression).expect("the project packs");
        assert_none(packed(dir.path(), &out, &problems));
    }
    assert!(problems.of_source(&ProblemSource::Security).is_empty());
}

/// **Directives that do not read are an error that says why**, never none.
#[test]
fn directives_that_do_not_read_say_why() {
    let twice = DIRECTIVES.replace("armoured", "lighter");
    for (text, why) in [("[Forget(", ""), (twice.as_str(), "lighter")] {
        let read = levels(loose(project(Some(text)).path())).directives();

        let refused = read.expect_err("it is refused");
        assert!(!refused.is_empty() && refused.contains(why), "{refused}");
    }
}

/// **Directives larger than a project file may be are refused**, not read.
#[test]
fn directives_over_the_cap_are_refused() {
    let padded = format!("{DIRECTIVES}{}", " ".repeat(1 << 20));

    let read = levels(loose(project(Some(&padded)).path())).directives();

    assert!(read.is_err(), "{read:?}");
}

/// **A game whose directives are wrong is not built**, and the build names the file.
#[test]
fn a_game_whose_directives_are_wrong_is_not_built() {
    let itself = r#"[Moved(name: "round", entity: 1, from: "a.kscene", to: "a.kscene")]"#;
    for wrong in ["[Forget(", itself] {
        let dir = project(Some(wrong));

        let built = pack(dir.path(), CompressionKind::None);

        let refused = format!("{:#}", built.expect_err("it does not build"));
        assert!(refused.contains("saves.ron"), "{refused}");
    }
}

/// **Directives changed after the build are refused**, and reported as a broken seal.
#[test]
fn directives_changed_after_the_build_are_refused() {
    let dir = project(Some(DIRECTIVES));
    let out = pack(dir.path(), CompressionKind::None).expect("the project packs");
    let index = std::fs::read(&out.index_bin).expect("index.bin reads");
    let index = AssetIndex::new(&index).expect("the index reads");
    let at = index.external_file(PACKED_AT).expect("it is packed").offset;
    let mut bytes = std::fs::read(&out.data_pack).expect("data.pack reads");
    // The first letter of a name: what is read would parse as well.
    let letter = DIRECTIVES.find("lighter").expect("it is named");
    let at = usize::try_from(PACK_HEADER_SIZE + at).expect("a small pack") + letter;
    assert_eq!(bytes[at], b'l');
    bytes[at] = b'f';
    std::fs::write(&out.data_pack, bytes).expect("data.pack is rewritten");
    let problems = Arc::new(Problems::default());

    let read = levels(packed(dir.path(), &out, &problems)).directives();

    assert!(read.is_err(), "{read:?}");
    let refused = problems.of_source(&ProblemSource::Security);
    let of_the_file = refused.iter().filter(|problem| {
        let module = problem.module.as_deref();
        module.is_some_and(|module| module.ends_with("saves.ron"))
    });
    assert_eq!(of_the_file.count(), 1, "{refused:?}");
}

/// **A level is named by its path under the assets or by its uuid**, in a loose project and in a
/// packed one; no asset is named by any other text.
#[test]
fn a_level_is_named_by_its_path_or_by_its_uuid() {
    let dir = project(None);
    let out = pack(dir.path(), CompressionKind::None).expect("the project packs");
    let problems = Arc::new(Problems::default());
    let cave = AssetUUID::new_v5(CAVE);
    for service in [loose(dir.path()), packed(dir.path(), &out, &problems)] {
        let levels = levels(service);

        assert_eq!(levels.level_named(CAVE), Some(cave));
        assert_eq!(levels.level_named(&cave.to_string()), Some(cave));
        assert_eq!(levels.level_named("scenes/moon.kscene"), None);
        assert_eq!(levels.level_named(""), None);
    }
}

/// **A level renamed since the saves is named by its path of today**, and is the one they know.
#[test]
fn a_level_renamed_is_the_one_the_saves_know() {
    let dir = project(None);
    let root = dir.path().join("project");
    let renamed = "scenes/grotto.kscene";
    let assets = root.join("assets");
    std::fs::rename(assets.join(CAVE), assets.join(renamed)).expect("renamed");
    let guard = FileGuard::new(&root, Trust::Project, Refusals::detached());
    let mut ids = AssetIdRegistry::load_or_unread(&guard);
    ids.rename(CAVE, renamed);
    ids.save().expect("the registry is written");

    let named = levels(loose(dir.path())).level_named(renamed);

    assert_eq!(named, Some(AssetUUID::new_v5(CAVE)));
}
