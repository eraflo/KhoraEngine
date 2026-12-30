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

//! Game saves as files: read back checked, the one each replaced kept beside it.

use std::path::{Path, PathBuf};

use khora_core::scene::{SceneFile, SerializationGoal};
use khora_data::ecs::World;
use khora_data::scene::{SaveFile, SceneFileReadError};
use khora_io::fs::former_of;
use khora_io::game_saves::{read_save, write_save, SaveUnreadable};
use khora_io::serialization::{SerializationService, SerializationServiceError};
use khora_io::trust::{size_cap, FileKind, Limits, ReadError, SecurityReason, Trust};

use super::game_saves_off_the_frame::{written, Game, Host};

/// The most bytes a save's file may hold.
const CAP: u64 = 256 << 20;

/// Returns the save of a game whose hero stands at `x`.
fn save_at(x: f32) -> SceneFile {
    let mut game = Game::new();
    game.at(x);
    let host = Host::new();
    let path = host.path("taken.ksave");
    let save = game.save_to(path.clone());
    let ticket = host.file(&mut game.world, save);
    host.run();
    assert!(written(host.hub.take_outcome(ticket)).is_empty());
    SceneFile::from_bytes(&std::fs::read(path).expect("written")).expect("it parses")
}

/// A folder holding a save, and the one it replaced.
struct Slot {
    folder: tempfile::TempDir,
    saves: [SceneFile; 2],
}

impl Slot {
    /// Returns a slot the hero was saved in at 1, then at 2.
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let saves = [1.0, 2.0].map(save_at);
        let slot = Self { folder, saves };
        for save in &slot.saves {
            write_save(&slot.path(), save).expect("it is written");
        }
        slot
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join("slot.ksave")
    }
}

/// Returns why the save at `path` does not read, and the former one offered.
#[track_caller]
fn unread(path: &Path) -> (SaveUnreadable, Option<PathBuf>) {
    match read_save(path) {
        Err(SerializationServiceError::NotRead {
            path: named,
            why,
            former,
        }) => {
            assert_eq!(named, path);
            (why, former)
        }
        Err(other) => panic!("refused otherwise: {other:?}"),
        Ok(_) => panic!("{} reads", path.display()),
    }
}

/// Returns `save` with a bit of its last byte changed.
fn spoiled(save: &SceneFile) -> Vec<u8> {
    let mut bytes = save.to_bytes();
    *bytes.last_mut().expect("it holds something") ^= 1;
    bytes
}

/// Returns the bytes of a scene.
fn a_scene() -> Vec<u8> {
    let scene = SerializationService::new();
    let scene = scene.save_world(&World::new(), SerializationGoal::EditorInterchange);
    scene.expect("an empty world saves").to_bytes()
}

/// **A save written is read back**, and so is the one it replaced.
#[test]
fn a_save_written_is_read_back() {
    let slot = Slot::new();
    let [first, second] = &slot.saves;

    let read = read_save(&slot.path()).expect("it reads");

    assert!(read.to_bytes() == second.to_bytes());
    let former = read_save(&former_of(&slot.path())).expect("it was kept");
    assert!(former.to_bytes() == first.to_bytes());
}

/// **A save written off the frame keeps the one it replaces**; one that cannot be made leaves
/// both as they are.
#[test]
fn a_save_filed_keeps_the_one_it_replaces() {
    let host = Host::new();
    let mut game = Game::new();
    let path = host.path("slot.ksave");
    for x in [1.0, 2.0] {
        let save = game.save_to(path.clone());
        let ticket = host.file(game.at(x), save);
        host.run();
        assert!(written(host.hub.take_outcome(ticket)).is_empty());
    }
    assert_eq!(game.hero_in(&path), 2.0);
    assert_eq!(game.hero_in(&former_of(&path)), 1.0);

    let mut broken = game.save_to(path.clone());
    let level = broken.level.as_mut().expect("a level of its own");
    level.file = std::sync::Arc::new(save_at(0.0));
    let ticket = host.file(game.at(3.0), broken);
    host.run();

    let outcome = host.hub.take_outcome(ticket);
    assert!(matches!(outcome, Some(Err(_))), "no scene is its level");
    assert_eq!(game.hero_in(&path), 2.0);
    assert_eq!(game.hero_in(&former_of(&path)), 1.0);
}

/// **A save that does not read says why, and offers the former one** when that one reads.
#[test]
fn the_previous_save_is_offered() {
    let slot = Slot::new();
    let path = slot.path();
    let [first, second] = &slot.saves;
    let offered = |why: &SaveUnreadable, former: Option<PathBuf>| {
        let former = former.unwrap_or_else(|| panic!("none is offered: {why}"));
        let read = read_save(&former).expect("the one offered reads");
        assert!(read.to_bytes() == first.to_bytes(), "{why}");
    };

    std::fs::write(&path, spoiled(second)).unwrap();
    let (why, former) = unread(&path);
    let said = matches!(
        why,
        SaveUnreadable::Content(
            SceneFileReadError::Damaged(_) | SceneFileReadError::DamagedSection(_)
        )
    );
    assert!(said, "{why:?}");
    offered(&why, former);

    let bytes = second.to_bytes();
    for len in [1, 8, 60, bytes.len() / 2, bytes.len() - 1] {
        std::fs::write(&path, &bytes[..len]).unwrap();
        let (why, former) = unread(&path);
        assert!(!matches!(why, SaveUnreadable::File(_)), "{len}: {why:?}");
        offered(&why, former);
    }

    std::fs::write(&path, []).unwrap();
    let (why, former) = unread(&path);
    assert!(matches!(why, SaveUnreadable::NoSave(_)), "{why:?}");
    offered(&why, former);

    std::fs::write(&path, a_scene()).unwrap();
    let (why, former) = unread(&path);
    let is_a_scene = matches!(why, SaveUnreadable::Content(SceneFileReadError::NotASave));
    assert!(is_a_scene, "{why:?}");
    offered(&why, former);

    std::fs::remove_file(&path).unwrap();
    let (why, former) = unread(&path);
    let is_missing = matches!(&why, SaveUnreadable::File(error) if error.is_missing());
    assert!(is_missing, "{why:?}");
    offered(&why, former);
}

/// **A former save that does not read is not offered**, nor one that was never there; reading
/// changes neither file.
#[test]
fn a_former_save_that_does_not_read_is_not_offered() {
    let slot = Slot::new();
    let path = slot.path();
    let [first, second] = &slot.saves;
    std::fs::write(&path, spoiled(second)).unwrap();

    for former in [spoiled(first), a_scene(), Vec::new()] {
        std::fs::write(former_of(&path), &former).unwrap();
        assert_eq!(unread(&path).1, None);
        assert!(std::fs::read(former_of(&path)).unwrap() == former);
    }
    std::fs::remove_file(former_of(&path)).unwrap();
    assert_eq!(unread(&path).1, None);

    assert!(std::fs::read(&path).unwrap() == spoiled(second));
    let nowhere = slot.folder.path().join("nowhere").join("slot.ksave");
    let (why, former) = unread(&nowhere);
    assert!(matches!(why, SaveUnreadable::File(_)), "{why:?}");
    assert_eq!(former, None);
}

/// **A save read again once mended is read**: a refusal is held against no file.
#[test]
fn a_save_mended_is_read() {
    let slot = Slot::new();
    let path = slot.path();
    for _ in 0..2 {
        std::fs::write(&path, spoiled(&slot.saves[1])).unwrap();
        let (why, _) = unread(&path);
        assert!(matches!(why, SaveUnreadable::Content(_)), "{why:?}");
    }

    std::fs::write(&path, slot.saves[1].to_bytes()).unwrap();

    assert!(read_save(&path).is_ok());
}

/// **Every part is checked as a save is read**: one damaged sheet is named by the read, not by
/// the load.
#[test]
fn a_damaged_part_is_told_as_the_save_is_read() {
    let slot = Slot::new();
    let save = &slot.saves[1];
    let sheet = SaveFile::read(save).expect("it is sound");
    let sheet = sheet.sheet(khora_data::scene::SheetKey::Game);
    let sheet = sheet.expect("the game's own").to_bytes();
    let mut damaged = save.clone();
    let mut windows = save.payload.windows(sheet.len());
    let at = windows.position(|window| window == sheet).expect("there");
    damaged.payload[at + sheet.len() / 2] ^= 1;
    std::fs::write(slot.path(), damaged.to_bytes()).unwrap();

    let (why, _) = unread(&slot.path());

    let game = Some(khora_data::scene::SheetKey::Game);
    let named = matches!(
        &why,
        SaveUnreadable::Content(SceneFileReadError::Damaged(key)) if *key == game
    );
    assert!(named, "{why:?}");
}

/// **A save past the cap is refused for its size**, the former one offered: 256 MiB at every
/// trust.
#[test]
fn a_save_past_the_cap_is_refused() {
    for trust in [
        Trust::Engine,
        Trust::Project,
        Trust::Restricted,
        Trust::Imported,
        Trust::Save,
    ] {
        assert_eq!(size_cap(FileKind::Save, trust), CAP, "{trust:?}");
        assert_eq!(Limits::of(FileKind::Save, trust).max_bytes, CAP);
    }
    let slot = Slot::new();
    // Sparse: nothing is written.
    let file = std::fs::File::create(slot.path()).unwrap();
    file.set_len(CAP + 1).unwrap();
    drop(file);

    let (why, former) = unread(&slot.path());

    let SaveUnreadable::File(ReadError::Refused(refusal)) = &why else {
        panic!("{why:?}");
    };
    let too_large = SecurityReason::TooLarge {
        size: CAP + 1,
        cap: CAP,
    };
    assert_eq!(refusal.reason, too_large);
    assert!(former.is_some(), "the former one reads");
}

/// Makes `link` a link to the file `target`; `false` when the system refuses to.
fn link_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
}

/// Makes `link` a link to the folder `target`, on Windows a junction when a symbolic link needs
/// a privilege the test lacks.
///
/// `false` when the system makes neither.
fn link_folder(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target, link).is_ok() {
            return true;
        }
        let mut junction = std::process::Command::new("cmd");
        junction.args(["/C", "mklink", "/J"]).arg(link).arg(target);
        let made = junction.output();
        made.is_ok_and(|made| made.status.success()) && link.exists()
    }
}

/// Fails unless a save is written, read and offered again through `path`, which leads to
/// `real`.
#[track_caller]
fn assert_saved_through(path: &Path, real: &Path) {
    let [first, second] = [1.0, 2.0].map(save_at);
    for save in [&first, &second] {
        write_save(path, save).expect("it is written");
        let read = read_save(path).expect("no link is an escape");
        assert!(read.to_bytes() == save.to_bytes());
        let there = std::fs::read(real).expect("the file it leads to");
        assert!(there == save.to_bytes(), "written behind the link");
    }

    std::fs::write(real, spoiled(&second)).expect("the file is spoiled");
    let (_, former) = unread(path);
    let former = read_save(&former.expect("the former one reads")).expect("it reads");
    assert!(former.to_bytes() == first.to_bytes());
}

/// **A save reached by a link is read and written behind it**, the link kept: of the file, or of
/// a folder a player keeps elsewhere.
#[test]
fn a_save_reached_by_a_link() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let [synced, saves] = ["synced", "saves"].map(|name| folder.path().join(name));
    std::fs::create_dir(&synced).unwrap();
    std::fs::create_dir(&saves).unwrap();

    let through = saves.join("cloud");
    if link_folder(&synced, &through) {
        let real = synced.join("slot.ksave");
        assert_saved_through(&through.join("slot.ksave"), &real);
        assert!(std::fs::read_link(&through).is_ok(), "the link is kept");
    }

    let real = synced.join("other.ksave");
    std::fs::write(&real, save_at(0.0).to_bytes()).unwrap();
    let link = saves.join("other.ksave");
    if link_file(&real, &link) {
        assert_saved_through(&link, &real);
        assert!(std::fs::read_link(&link).is_ok(), "the link is kept");
    }
}

/// **A save that cannot be written says where**, and leaves what is there.
#[test]
fn a_save_that_cannot_be_written_says_where() {
    let slot = Slot::new();
    let inside = slot.path().join("slot.ksave");

    match write_save(&inside, &slot.saves[0]) {
        Err(SerializationServiceError::NotWritten { path, .. }) => assert_eq!(path, inside),
        other => panic!("a file is no folder: {other:?}"),
    }

    let read = read_save(&slot.path()).expect("it is as it was");
    assert!(read.to_bytes() == slot.saves[1].to_bytes());
}

/// **A save said to be written reads**: one past the most bytes a read takes is refused as it is
/// written, and the one there stands.
#[test]
fn a_save_too_large_to_be_read_is_not_written() {
    let slot = Slot::new();
    let mut save = SaveFile::read(&slot.saves[0]).expect("it is sound");
    let photos = vec![0; usize::try_from(CAP).expect("it fits")];
    save.sections.insert("photos".to_owned(), photos);

    let written = write_save(&slot.path(), &save.to_file());

    let read = read_save(&slot.path()).map(|read| read.payload.len());
    let read = read.unwrap_or_else(|error| panic!("written: {written:?}, yet {error}"));
    if written.is_err() {
        assert_eq!(read, slot.saves[1].payload.len(), "the one there stands");
    }
}

/// **The former save is offered under the name the system gave the file**: Windows drops the dots
/// that end one.
#[cfg(windows)]
#[test]
fn the_previous_save_is_offered_for_a_name_ending_in_a_dot() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder.path().join("Chapter 1.");
    let [first, second] = [1.0, 2.0].map(save_at);
    for save in [&first, &second] {
        write_save(&path, save).expect("it is written");
    }
    assert!(
        read_save(&path).is_ok(),
        "it is found by the name asked for"
    );
    std::fs::write(&path, spoiled(&second)).unwrap();

    let (why, former) = unread(&path);

    let former = former.unwrap_or_else(|| panic!("none is offered: {why}"));
    let former = read_save(&former).expect("the one offered reads");
    assert!(former.to_bytes() == first.to_bytes());
}

/// **The former save is offered when the file a link leads to is gone**: it is beside that file,
/// not beside the link.
#[test]
fn the_previous_save_is_offered_for_a_link_to_a_missing_file() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let [synced, saves] = ["synced", "saves"].map(|name| folder.path().join(name));
    std::fs::create_dir(&synced).unwrap();
    std::fs::create_dir(&saves).unwrap();
    let [first, second] = [1.0, 2.0].map(save_at);
    let (real, link) = (synced.join("slot.ksave"), saves.join("slot.ksave"));
    write_save(&real, &first).expect("it is written");
    if !link_file(&real, &link) {
        return;
    }
    write_save(&link, &second).expect("it is written behind the link");
    std::fs::remove_file(&real).unwrap();

    let (why, former) = unread(&link);

    let former = former.unwrap_or_else(|| panic!("none is offered: {why}"));
    let former = read_save(&former).expect("the one offered reads");
    assert!(former.to_bytes() == first.to_bytes());
}
