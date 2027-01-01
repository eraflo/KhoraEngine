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

//! What a studio says of the games saved before a patch, applied to a save as it is read: seen in
//! the world it loads, and in what the load says.

mod bodies;
mod defaults;
mod defaults_of_scripts;
mod forget;
mod forget_away;
mod forget_places;
mod moved;
mod moved_places;
mod moved_through;
mod moved_twice;
mod moved_unmet;
mod names_of_today;
mod noted_once;
mod notes;

use std::collections::BTreeSet;

use super::settled::{body, level_of, sheet, Files, Game, ALL_ASLEEP, ALL_AWAKE, SHELF};
use super::*;
use crate::ecs::{Children, Parent, RigidBody};
use crate::scene::record::ReportKind;
use crate::scene::{capture_world, expand};

/// The crate of every level.
const CRATE: u64 = 2;

/// The mass a patch gives a crate that weighed 8.
const PATCHED: f32 = 20.0;

/// What the player makes of an entity: its mass, where it stands, and what it is called.
const PLAYED: (f32, f32, &str) = (3.0, 50.0, "Mine");

/// The path of a crate's mass, as a report writes it.
const MASS: Option<&str> = Some("mass");

/// Returns the directive `name`, which forgets `path` in the `component` of `entity`.
fn forget(
    name: &str,
    level: &str,
    entity: PersistentId,
    component: &str,
    path: Option<&str>,
) -> String {
    let path = path.map_or_else(String::new, |path| format!(", path: \"{path}\""));
    let entity = entity.to_bits();
    format!(
        "Forget(name: \"{name}\", level: \"{level}\", entity: {entity:#x}, \
         component: \"{component}\"{path})"
    )
}

/// Returns the directive `name`, which moves `entity` between two levels.
fn moved(name: &str, entity: PersistentId, from: &str, to: &str) -> String {
    let entity = entity.to_bits();
    format!("Moved(name: \"{name}\", entity: {entity:#x}, from: \"{from}\", to: \"{to}\")")
}

/// Returns `files`, whose studio says `directives` of old saves, in that order.
fn saying(files: &Files, directives: &[String]) -> Files {
    let mut files = files.clone();
    files.directives = Some(format!("[{}]", directives.join(", ")));
    files
}

/// Returns the identity in place `n`, a zone or the game itself for 0, of the entity its level
/// calls `known`.
fn within(n: u64, known: PersistentId) -> PersistentId {
    match n {
        0 => known,
        n => PersistentId::within(zone(n).as_id(), known),
    }
}

/// Returns the entity known as `known` in `game`.
#[track_caller]
fn the(game: &Game, known: PersistentId) -> EntityId {
    let one = game.world.entity_with_id(known);
    one.unwrap_or_else(|| panic!("no one is known as {known:?}"))
}

/// Returns the entities of `game` called `name`, in any place.
fn all_called(game: &Game, name: &str) -> Vec<EntityId> {
    let is_called = |one: &EntityId| {
        let known = game.world.get::<Name>(*one);
        known.is_some_and(|known| known.as_str() == name)
    };
    game.world.iter_entities().filter(is_called).collect()
}

/// Returns the one entity of `game` called `name`.
#[track_caller]
fn called(game: &Game, name: &str) -> EntityId {
    let found = all_called(game, name);
    let [one] = found[..] else {
        panic!("{} are called `{name}`, not one", found.len());
    };
    one
}

/// Returns the mass of `one`, where it stands, and what it is called.
#[track_caller]
fn state(game: &Game, one: EntityId) -> (f32, f32, &str) {
    let mass = game
        .world
        .get::<RigidBody>(one)
        .expect("it has a body")
        .mass;
    let x = game.world.get::<Transform>(one).expect("placed");
    let name = game.world.get::<Name>(one).expect("called something");
    (mass, x.translation.x, name.as_str())
}

/// Has the player change the mass, the place and the name of the entity known as `known`.
#[track_caller]
fn play(game: &mut Game, known: PersistentId) {
    let one = the(game, known);
    let (mass, x, name) = PLAYED;
    game.world.get_mut::<RigidBody>(one).expect("a body").mass = mass;
    assert!(game.world.set_component(one, placed(x)));
    assert!(game.world.set_component(one, Name::new(name)));
}

/// Returns `files`, whose level `path` gives its crate the mass of a patch.
fn heavier(files: &Files, path: &str) -> Files {
    files.editing(path, |world| {
        let one = at(world, CRATE);
        world.get_mut::<RigidBody>(one).expect("a body").mass = PATCHED;
    })
}

/// Returns a game whose zones 1 and 2 are open and zone 3 left, the player having changed the
/// crate of each place of `places`.
#[track_caller]
fn played_in(files: &Files, places: &[u64]) -> Game {
    let mut game = Game::start(files);
    game.open(3);
    for n in places {
        play(&mut game, within(*n, id(CRATE)));
    }
    game.leave(3);
    game
}

/// Returns the entries of `game`'s load that a directive called `name` made: whom, in which
/// component, where.
fn directed<'g>(game: &'g Game, name: &str) -> Vec<(Option<PersistentId>, &'g str, &'g str)> {
    let is_its = |entry: &&ReportEntry| match &entry.kind {
        ReportKind::Directed { directive } => directive == name,
        _ => false,
    };
    let entries = game.said.iter().filter(is_its);
    let told = entries.map(|entry| {
        let component = entry.component.as_deref().unwrap_or_default();
        (entry.entity, component, entry.path.as_str())
    });
    told.collect()
}

/// Returns each directive the load of `game` could not apply, with why.
fn unmet(game: &Game) -> Vec<(&str, &str)> {
    let told = game.said.iter().filter_map(|entry| match &entry.kind {
        ReportKind::DirectiveUnmet { directive, reason } => {
            Some((directive.as_str(), reason.as_str()))
        }
        _ => None,
    });
    told.collect()
}

/// Returns the names `save` notes.
#[track_caller]
fn noted(save: &SceneFile) -> Vec<String> {
    let save = SaveFile::read(save).expect("it reads");
    save.directives.into_iter().collect()
}
