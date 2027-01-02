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

//! A stamp whose parts were moved, over a world where an imprint's part hangs
//! under something hung on another: together they would close a loop.

use khora_core::asset::AssetUUID;
use khora_data::ecs::{Name, Transform};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{
    capture_save, capture_subtree, compose, compose_reporting, expand, expand_reporting, lay_stamp,
    lay_stamp_at, prepare_game, LoadFailure,
};

use super::stamp_sample::{entity, id, parent, save, Library};
use super::*;

/// A world holding an imprint of a gate, and the gate as its author moved it since.
///
/// The gate has two parts, `Post` and `Sign`. In the world a hook hangs on the
/// post and the sign on the hook. In the later gate the post hangs on the sign.
struct Rehung {
    world: World,
    before: Library,
    after: Library,
}

/// The entity of `world` named `name`.
fn named(world: &World, name: &str) -> EntityId {
    world
        .iter_entities()
        .find(|entity| {
            world
                .get::<Name>(*entity)
                .is_some_and(|n| n.as_str() == name)
        })
        .unwrap_or_else(|| panic!("no `{name}`"))
}

fn rehung() -> Rehung {
    let mut gate = World::new();
    let root = gate.spawn((Transform::identity(), Name::new("Gate")));
    gate.mark_authored(root).expect("authored");
    for part in ["Post", "Sign"] {
        let part = gate.spawn((Transform::identity(), Name::new(part)));
        gate.set_parent(part, Some(root));
        gate.mark_authored(part).expect("authored");
    }
    let stamp = AssetUUID::new();
    let before = Library::default().with(stamp, capture_subtree(&gate, root).expect("captures"));

    let mut world = World::new();
    let imprint = world.reserver().reserve();
    lay_stamp_at(&mut world, imprint, stamp, &before).expect("the stamp is laid");
    let hook = world.spawn((Transform::identity(), Name::new("Hook")));
    let (post, sign) = (named(&world, "Post"), named(&world, "Sign"));
    world.set_parent(hook, Some(post));
    world.set_parent(sign, Some(hook));

    let (post, sign) = (named(&gate, "Post"), named(&gate, "Sign"));
    gate.set_parent(post, Some(sign));
    let after = before
        .clone()
        .with(stamp, capture_subtree(&gate, root).expect("captures"));
    Rehung {
        world,
        before,
        after,
    }
}

/// Asserts `loaded` holds every entity of `world`, each reached from a root.
fn assert_all_there(loaded: Result<World, LoadFailure>, world: &World) {
    let loaded = loaded.unwrap_or_else(|error| panic!("refused whole: {error}"));
    for each in world.iter_entities() {
        let mut at = Some(entity(&loaded, id(world, each)));
        let mut steps = 0;
        while let Some(here) = at {
            at = parent(&loaded, here);
            steps += 1;
            assert!(steps <= 4, "a loop above {each:?}");
        }
    }
}

/// The merge gives one of the moves back, as between a save and its level: the scene opens.
#[test]
fn a_scene_opens_when_its_stamp_moves_a_part_under_another() {
    let Rehung {
        world,
        before,
        after,
    } = rehung();
    let scene = save(&world, &before);
    let opened = expand(&scene, &after).and_then(|record| {
        let mut opened = World::new();
        apply(&mut opened, &record, Identity::Keep).map(|_| opened)
    });
    assert_all_there(opened, &world);
}

/// The same of an imprint made in play: correcting a stamp costs no player a save.
#[test]
fn a_save_loads_when_the_stamp_of_a_copy_made_in_play_moves_a_part_under_another() {
    let Rehung {
        world,
        before,
        after,
    } = rehung();
    let level = SceneRecord::default();
    let save = capture_save(&world, AssetUUID::new(), &level, &before).expect("the game saves");
    let loaded = compose(&level, &save, &after).and_then(|record| {
        let mut loaded = World::new();
        prepare_game(&mut loaded, &record)?.commit(&mut loaded, Identity::Keep);
        Ok(loaded)
    });
    assert_all_there(loaded, &world);
}

/// A gate's file: its root, named `Gate`, and its parts, each with what it hangs from.
///
/// A part hung from nothing stands beside the root. Every edit of it keeps the ids.
fn gate_with(parts: &[(&str, Option<&str>)]) -> SceneRecord {
    let known = |name: &str| PersistentId::authored(0x100 + u64::from(name.as_bytes()[0]));
    let mut gate = World::new();
    for name in std::iter::once(&"Gate").chain(parts.iter().map(|(part, _)| part)) {
        let entity = gate.spawn((Transform::identity(), Name::new(*name)));
        gate.set_persistent_id(entity, known(name));
    }
    for (part, under) in parts {
        let under = under.map(|under| named(&gate, under));
        assert!(under.is_none() || gate.set_parent(named(&gate, part), under));
    }
    capture_world(&gate).expect("captures")
}

/// The gate as first laid: a post and a sign on it.
fn first_gate() -> SceneRecord {
    gate_with(&[("Post", Some("Gate")), ("Sign", Some("Gate"))])
}

/// The part of the imprint `root` whose name starts as `part` does.
fn part_of(root: PersistentId, part: &str) -> PersistentId {
    let inner = PersistentId::authored(0x100 + u64::from(part.as_bytes()[0]));
    PersistentId::within(root, inner)
}

/// The entry saying `member` went back to where its stamp hangs it.
fn went_back(member: PersistentId) -> ReportEntry {
    ReportEntry {
        entity: Some(member),
        component: Some("Parent".to_owned()),
        path: String::new(),
        kind: ReportKind::MergeRefused,
    }
}

/// What the parent of `child` in `world` is known by.
fn parent_id(world: &World, child: PersistentId) -> Option<PersistentId> {
    parent(world, entity(world, child)).map(|parent| id(world, parent))
}

/// `record` opened, every identity kept.
fn opened(record: &SceneRecord) -> World {
    let mut world = World::new();
    apply(&mut world, record, Identity::Keep)
        .unwrap_or_else(|e| panic!("the record does not load: {e}"));
    world
}

/// Two gates of one stamp, the sign of each on the post of the other: once the
/// stamp hangs its post on its sign, the loop goes through both. One sign goes
/// back to its gate, always the same, and the other stays where it was put.
#[test]
fn a_loop_through_two_imprints_gives_one_move_back() {
    let stamp = AssetUUID::new();
    let before = Library::default().with(stamp, first_gate());
    let mut world = World::new();
    let gates = [(); 2].map(|()| {
        let root = lay_stamp(&mut world, stamp, &before).expect("the stamp is laid");
        id(&world, root)
    });
    let [first, second] = gates;
    for (gate, other) in [(first, second), (second, first)] {
        let sign = entity(&world, part_of(gate, "Sign"));
        let post = entity(&world, part_of(other, "Post"));
        assert!(world.set_parent(sign, Some(post)));
    }
    let scene = save(&world, &before);
    let after = before.with(
        stamp,
        gate_with(&[("Post", Some("Sign")), ("Sign", Some("Gate"))]),
    );

    let (record, report) = expand_reporting(&scene, &after).expect("the scene expands");
    let again = expand_reporting(&scene, &after).expect("the scene expands");
    assert_eq!(
        again,
        (record.clone(), report.clone()),
        "one scene, one world"
    );

    let loaded = opened(&record);
    let kept: Vec<PersistentId> = gates
        .into_iter()
        .filter(|gate| parent_id(&loaded, part_of(*gate, "Sign")) != Some(*gate))
        .collect();
    let [kept] = kept.as_slice() else {
        panic!("one sign goes back, not both nor none: {kept:?}");
    };
    let gave = if *kept == first { second } else { first };
    assert_eq!(
        parent_id(&loaded, part_of(*kept, "Sign")),
        Some(part_of(gave, "Post"))
    );
    assert_eq!(report, [went_back(part_of(gave, "Sign"))]);
    for gate in gates {
        let post = parent_id(&loaded, part_of(gate, "Post"));
        assert_eq!(post, Some(part_of(gate, "Sign")), "as the stamp has it");
    }
    assert_eq!(loaded.iter_entities().count(), 6);
}

/// The scene hung the sign on a hook on the post, and the stamp moved the sign too: both
/// changed its parent. Once the scene's move is undone, there is one thing to say of it.
#[test]
fn a_move_undone_is_reported_once_and_not_as_a_disagreement() {
    let stamp = AssetUUID::new();
    let before = Library::default().with(stamp, first_gate());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &before).expect("the stamp is laid");
    let root = id(&world, root);
    let (post, sign) = (part_of(root, "Post"), part_of(root, "Sign"));
    let hook = world.spawn((Transform::identity(), Name::new("Hook")));
    let hook_id = world.mark_authored(hook).expect("authored");
    let hang = |world: &mut World, child: EntityId, under: PersistentId| {
        let under = entity(world, under);
        assert!(world.set_parent(child, Some(under)));
    };
    hang(&mut world, hook, post);
    let member = entity(&world, sign);
    hang(&mut world, member, hook_id);
    let scene = save(&world, &before);

    let arm = ("Arm", Some("Gate"));
    let disagreeing = [arm, ("Post", Some("Gate")), ("Sign", Some("Arm"))];
    let both_moved = before.clone().with(stamp, gate_with(&disagreeing));
    let (_, report) = expand_reporting(&scene, &both_moved).expect("expands");
    let disagreement = ReportEntry {
        kind: ReportKind::BothChanged,
        ..went_back(sign)
    };
    assert_eq!(
        report,
        [disagreement],
        "premise: without a loop, they disagree"
    );

    let looping = [arm, ("Post", Some("Sign")), ("Sign", Some("Arm"))];
    let after = before.with(stamp, gate_with(&looping));
    let (record, report) = expand_reporting(&scene, &after).expect("expands");
    assert_eq!(report, [went_back(sign)]);
    let loaded = opened(&record);
    assert_eq!(parent_id(&loaded, sign), Some(part_of(root, "Arm")));
    assert_eq!(parent_id(&loaded, post), Some(sign));
    assert_eq!(parent_id(&loaded, hook_id), Some(post));
}

/// The stamp has put the sign beside the gate, hung from nothing: undone, the scene's move
/// leaves the sign a root, which is still said, for a scene and for a copy made in play.
#[test]
fn a_member_its_stamp_hangs_from_nothing_goes_back_to_the_roots() {
    let stamp = AssetUUID::new();
    let before = Library::default().with(stamp, first_gate());
    let after = before
        .clone()
        .with(stamp, gate_with(&[("Post", Some("Sign")), ("Sign", None)]));
    let mut world = World::new();
    let root = world.reserver().reserve();
    lay_stamp_at(&mut world, root, stamp, &before).expect("the stamp is laid");
    let root = id(&world, root);
    let (post, sign) = (part_of(root, "Post"), part_of(root, "Sign"));
    let hook = world.spawn((Transform::identity(), Name::new("Hook")));
    let (on_post, member) = (entity(&world, post), entity(&world, sign));
    assert!(world.set_parent(hook, Some(on_post)));
    assert!(world.set_parent(member, Some(hook)));
    let hook = id(&world, hook);

    let scene = expand_reporting(&save(&world, &before), &after).expect("the scene expands");
    let level = SceneRecord::default();
    let played = capture_save(&world, AssetUUID::new(), &level, &before).expect("the game saves");
    let game = compose_reporting(&level, &played, &after).expect("the game composes");
    for (what, (record, report)) in [("a scene", scene), ("a game", game)] {
        assert_eq!(report, [went_back(sign)], "{what}");
        let loaded = opened(&record);
        assert_eq!(parent_id(&loaded, sign), None, "{what}");
        assert_eq!(parent_id(&loaded, post), Some(sign), "{what}");
        assert_eq!(parent_id(&loaded, hook), Some(post), "{what}");
    }
}
