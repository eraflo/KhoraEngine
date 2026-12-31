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

//! A saved game loaded without the mod it was played with: what is missing is named, the rest
//! loads, and all of it is back with the mod.

mod asked;
mod comes_back_as_it_was;
mod dormant;
mod hangings;
mod let_off;
mod loops;
mod meanwhile;
mod names;
mod random_games;
mod sheets;
mod zones_left;

use std::collections::HashMap;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;
use khora_data::ecs::{Children, Dormant, Imprint, Light, Member, Name, Transform, World};
use khora_data::scene::loading::LoadKind;
use khora_data::scene::record::LoadReport;
use khora_data::scene::{
    capture_subtree, collapse, lay_stamp, lay_stamp_at, read_scene_file, SceneRecord,
};
use khora_io::scene_loads::LoadOutcome;
use khora_io::zones::ZoneStage;

use super::authors::{beneath, live, reloaded};
use super::rig::{make_traveller, put, stand, zone_of_level, Journey, Stamps};
use super::saved::{assert_same_game, file_of, loaded, save, standing, trees_and_a_lamp, HOUSE};
use crate::stamped_project::{asset, bytes, stamp_bytes, StampedProject, TOWER, TURRET};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// The level the mod brings.
const DUNGEON: &str = "levels/dungeon.kscene";

/// A stamp of the mod, laid in the wood by its author.
const LANTERN: &str = "mods/lantern.kstamp";

/// A stamp of the mod, given to the player in play.
const SWORD: &str = "mods/sword.kstamp";

/// A stamp of the game itself, which holds a sword.
const RACK: &str = "stamps/rack.kstamp";

/// Returns a stamp of the mod, its root called `name`: under it a stem, which bears a lit gem,
/// and a strap.
fn mod_stamp(name: &str) -> SceneRecord {
    let mut world = World::new();
    let root = put(&mut world, 1, name, 0.0);
    let stem = put(&mut world, 2, "Stem", 2.0);
    let gem = put(&mut world, 3, "Gem", 3.0);
    let strap = put(&mut world, 4, "Strap", 4.0);
    world.add_component(gem, Light::point()).expect("unlit");
    for (one, parent) in [(stem, root), (gem, stem), (strap, root)] {
        assert!(world.set_parent(one, Some(parent)));
    }
    capture_subtree(&world, root).expect("the stamp captures")
}

/// Has the imprint of root `root`, just laid, be known as `id`, and each of its parts within it.
fn identify(world: &mut World, root: EntityId, id: PersistentId) {
    world.set_persistent_id(root, id);
    let mut parts = vec![root];
    while let Some(one) = parts.pop() {
        if let Some(part) = world.get::<Member>(one).copied() {
            let of = world.persistent_id(part.root).expect("its root lives");
            world.set_persistent_id(one, PersistentId::within(of, part.slot));
        }
        let children = world.get::<Children>(one);
        parts.extend(children.into_iter().flat_map(|children| &children.0));
    }
}

/// Returns the stamp of a rack, `sword` on its shelf.
fn rack(sword: &SceneRecord) -> SceneRecord {
    let stamps = Stamps(HashMap::from([(asset(SWORD), sword.clone())]));
    let mut world = World::new();
    let root = put(&mut world, 1, "Rack", 0.0);
    let shelf = put(&mut world, 2, "Shelf", 2.0);
    let held = lay_stamp(&mut world, asset(SWORD), &stamps).expect("the sword is laid");
    identify(&mut world, held, PersistentId::authored(3));
    for (one, parent) in [(shelf, root), (held, shelf)] {
        assert!(world.set_parent(one, Some(parent)));
    }
    let record = capture_subtree(&world, root).expect("the rack captures");
    collapse(&record, &stamps).expect("the rack links to its sword")
}

/// Returns the stamps of `journey` at `paths`, as an author lays them.
fn stamps_of(journey: &Journey, paths: &[&str]) -> Arc<Stamps> {
    let read = |path: &&str| {
        let file = SceneFile::from_bytes(&journey.project.read(path)).expect("a stamp's file");
        (
            asset(path),
            read_scene_file(&file).expect("the stamp reads"),
        )
    };
    Arc::new(Stamps(paths.iter().map(read).collect()))
}

/// Returns a game with the mod that opened nothing yet.
///
/// Every level holds [`trees_and_a_lamp`], the wood a lantern of the mod too.
fn with_the_mod() -> Journey {
    let project = StampedProject::new();
    let sword = mod_stamp("Sword");
    for (path, stamp) in [
        (LANTERN, &mod_stamp("Lantern")),
        (RACK, &rack(&sword)),
        (SWORD, &sword),
    ] {
        project.write(path, &stamp_bytes(stamp));
    }
    let journey = Journey::over(project);
    for path in [HOUSE, TOWN, DUNGEON] {
        journey.levels.author(path, trees_and_a_lamp);
    }
    author_with_a(&journey, WOOD, LANTERN);
    journey
}

/// Writes the level at `path`: [`trees_and_a_lamp`], and an imprint of `stamp`.
fn author_with_a(journey: &Journey, path: &str, stamp: &str) {
    let stamps = stamps_of(journey, &[LANTERN, RACK, SWORD]);
    journey.levels.author_with(path, stamps.clone(), |world| {
        trees_and_a_lamp(world);
        let laid = lay_stamp(world, asset(stamp), &*stamps).expect("the stamp is laid");
        identify(world, laid, PersistentId::authored(20));
    });
}

/// Returns a game with the mod in the level at `own`: a player with a bag, and a crate, all
/// three made in play.
fn playing_in(own: &str) -> Journey {
    start(with_the_mod(), own)
}

/// Starts `journey` in the level at `own`, as [`playing_in`] does.
fn start(mut journey: Journey, own: &str) -> Journey {
    let level = file_of(&journey.levels, own);
    let ticket = journey.engine.file(LoadKind::Replace(bytes(&level)));
    journey.settle();
    journey.engine.assert_landed(ticket);
    let world = journey.world();
    let player = stand(world, "Player", 0.5);
    make_traveller(world, player, "player");
    let bag = stand(world, "Bag", 0.25);
    assert!(world.set_parent(bag, Some(player)));
    stand(world, "Crate", 6.0);
    journey
}

/// Lays the stamp at `path` in play, in the hands of `bearer`, and returns its root.
#[track_caller]
fn give(journey: &mut Journey, path: &str, bearer: EntityId) -> EntityId {
    let library = journey.engine.library();
    let world = journey.world();
    let root = world.reserver().reserve();
    let laid = lay_stamp_at(world, root, asset(path), &*library);
    laid.unwrap_or_else(|error| panic!("`{path}` is laid in play: {error}"));
    assert!(world.set_parent(root, Some(bearer)));
    root
}

/// Returns the one entity called `name` beneath `root`.
#[track_caller]
fn part(journey: &Journey, root: EntityId, name: &str) -> EntityId {
    let mut found = journey.called(name);
    found.retain(|one| journey.engine.world.is_descendant_of(*one, root));
    match found.as_slice() {
        [one] => *one,
        found => panic!("{} `{name}` beneath {root:?}, not one", found.len()),
    }
}

/// Returns the identity of `one`, alive.
#[track_caller]
fn known(journey: &Journey, one: EntityId) -> PersistentId {
    let known = journey.engine.world.persistent_id(one);
    known.expect("it lives")
}

/// Returns the ids of the assets at `paths`, sorted.
fn ids(paths: &[&str]) -> Vec<AssetUUID> {
    let mut ids: Vec<AssetUUID> = paths.iter().map(|path| asset(path)).collect();
    ids.sort_unstable();
    ids
}

/// Returns another run of the game of `modded`, the mod taken off: its stamps and its level are
/// nowhere, the rest is the same.
fn without_the_mod(modded: &Journey) -> Journey {
    let project = StampedProject::new();
    for path in [RACK, TURRET, TOWER] {
        project.write(path, &modded.project.read(path));
    }
    let there = Journey::over(project);
    for path in [HOUSE, WOOD, TOWN] {
        there.levels.write(path, modded.levels.read(path));
    }
    there
}

/// Loads `save` in `journey` without `without`, filed, and returns what came of it.
#[track_caller]
fn try_load_without(
    journey: &mut Journey,
    save: &SceneFile,
    own: &str,
    without: &[AssetUUID],
) -> LoadOutcome {
    let level = bytes(&file_of(&journey.levels, own));
    let kind = LoadKind::Game {
        save: bytes(save),
        level: Some((asset(own), level)),
        levels: journey.levels.clone(),
        without: without.to_vec(),
    };
    let ticket = journey.engine.file(kind);
    journey.settle();
    let outcome = journey.engine.hub().take_outcome(ticket);
    outcome.expect("it landed or was refused")
}

/// Returns what the load of `save` in `journey` lacks beside `without`: it is refused, and all is
/// as it was.
#[track_caller]
fn missing(
    journey: &mut Journey,
    save: &SceneFile,
    own: &str,
    without: &[AssetUUID],
) -> Vec<AssetUUID> {
    let before = standing(journey);
    let outcome = try_load_without(journey, save, own, without);
    let refused = outcome.expect_err("something it needs is missing");
    assert_eq!(standing(journey), before, "refused, it changes nothing");
    assert_ne!(refused.missing(), [], "it is named: {refused}");
    refused.missing().to_vec()
}

/// Returns another run of the game of `modded` without the mod, `save` loaded there without all
/// that it says is missing, and what the load told.
#[track_caller]
fn going_without(modded: &Journey, save: &SceneFile, own: &str) -> (Journey, LoadReport) {
    let mut there = without_the_mod(modded);
    let accepted = missing(&mut there, save, own, &[]);
    let outcome = try_load_without(&mut there, save, own, &accepted);
    let report = outcome.unwrap_or_else(|error| panic!("it loads without {accepted:?}: {error}"));
    (there, report)
}

/// Returns the game of `save` twice, `play`ed in the same way: without the mod, and with it.
#[track_caller]
fn both(
    modded: &Journey,
    save: &SceneFile,
    own: &str,
    play: impl Fn(&mut Journey),
) -> [Journey; 2] {
    let (there, _) = going_without(modded, save, own);
    let mut games = [there, loaded(modded, save, Some(own))];
    for game in &mut games {
        play(game);
        game.settle();
    }
    games
}

/// Fails unless the first of `games`, saved without the mod, loaded and saved again without it, is
/// with it the second, which had it all along: every place back, nothing told.
#[track_caller]
fn assert_whole_once_back(
    modded: &Journey,
    [mut there, mut all_along]: [Journey; 2],
    own: &str,
    context: &str,
) {
    let once = save(&mut there, Some(own));
    let mut there = without_the_mod(modded);
    if try_load_without(&mut there, &once, own, &[]).is_err() {
        there = going_without(modded, &once, own).0;
    }
    for file in [&once, &save(&mut there, Some(own))] {
        let (mut back, report) = reloaded(modded, file, Some(own));
        assert_eq!(report.entries, [], "{context}");
        reopen(&mut back);
        reopen(&mut all_along);
        assert_same(&mut back, &mut all_along, context);
    }
}

/// Opens again every place `journey` left.
#[track_caller]
fn reopen(journey: &mut Journey) {
    for path in [WOOD, TOWN, DUNGEON] {
        let stage = journey.stage(zone_of_level(path));
        if matches!(stage, Some(ZoneStage::Closed { .. })) {
            journey.arrive(path);
        }
    }
}

/// What [`standing`] does not show of an entity.
#[derive(Debug, PartialEq)]
struct Held {
    known: PersistentId,
    place: Option<Transform>,
    light: Option<String>,
    stamp: Option<AssetUUID>,
    /// The identity of the root it is a part of, and which part it is.
    part_of: Option<(Option<PersistentId>, PersistentId)>,
    children: Vec<PersistentId>,
    is_dormant: bool,
}

/// Returns what the entities of `journey` hold, by their identity.
fn held(journey: &Journey) -> Vec<Held> {
    let world = &journey.engine.world;
    let see = |one: EntityId| {
        let children = beneath(journey, one).into_iter();
        let member = world.get::<Member>(one);
        Held {
            known: known(journey, one),
            place: world.get::<Transform>(one).copied(),
            light: world.get::<Light>(one).map(|light| format!("{light:?}")),
            stamp: world.get::<Imprint>(one).map(|imprint| imprint.stamp),
            part_of: member.map(|part| (world.persistent_id(part.root), part.slot)),
            children: children.map(|child| known(journey, child)).collect(),
            is_dormant: world.get::<Dormant>(one).is_some(),
        }
    };
    let mut all: Vec<Held> = world.iter_entities().map(see).collect();
    all.sort_by_key(|held| held.known);
    all
}

/// Fails unless the game of `there` is the one of `here`, as a player sees it: everyone, by
/// identity, where they are and what they hold, and the places.
#[track_caller]
fn assert_same(there: &mut Journey, here: &mut Journey, context: &str) {
    assert_same_game(there, here, context);
    assert_eq!(held(there), held(here), "{context}: what they hold");
}

/// Returns the dormant entities of `zone`, of the game itself for `None`.
fn dormant_in(journey: &Journey, zone: Option<ZoneId>) -> Vec<EntityId> {
    let world = &journey.engine.world;
    let is_it =
        |one: &EntityId| world.get::<Dormant>(*one).is_some() && world.zone_of(*one) == zone;
    world.iter_entities().filter(is_it).collect()
}

/// Fails unless the entity known as `known` is there dormant for lack of `needs`, bare but for its
/// parent and children; returns it.
#[track_caller]
fn assert_dormant(journey: &Journey, known: PersistentId, needs: &str) -> EntityId {
    let one = live(journey, known);
    let world = &journey.engine.world;
    let dormant = world.get::<Dormant>(one);
    let dormant = dormant.unwrap_or_else(|| panic!("{known:?} is not dormant"));
    assert_eq!(dormant.needs, [asset(needs)], "{known:?}");
    let holds = [
        ("a name", world.get::<Name>(one).is_some()),
        ("a place", world.get::<Transform>(one).is_some()),
        ("a light", world.get::<Light>(one).is_some()),
        ("a stamp", world.get::<Imprint>(one).is_some()),
        ("a part", world.get::<Member>(one).is_some()),
    ];
    let held: Vec<_> = holds.iter().filter(|(_, is_held)| *is_held).collect();
    assert!(held.is_empty(), "{known:?} holds {held:?}");
    one
}

/// Reverses the order of those that hang from `parent`.
fn reverse_children(world: &mut World, parent: EntityId) {
    let mut children = world.get_mut::<Children>(parent).expect("it has some");
    children.0.reverse();
}
