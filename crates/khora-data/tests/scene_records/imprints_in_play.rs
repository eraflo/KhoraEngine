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

//! Imprints made in play: rooted at an id a script reserved in its
//! turn, with a created identity — the game made it, no author did — and
//! linked like any imprint. And the catalog of the stamps a project holds,
//! which a script checks its spawns against.

use std::collections::{BTreeSet, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::EntityReserver;
use khora_core::math::{Quat, Vec3};
use khora_core::renderer::light::{LightType, PointLight};
use khora_core::script::ScriptValue;
use khora_core::Runtime;
use khora_data::ecs::{
    AssetRef, AudioSource, Imprint, Light, Name, PlaybackState, SimulatedTransform, Transform,
};
use khora_data::flow::{Flow, FlowContext, StampCatalogFlow, StampCatalogView};
use khora_data::scene::{
    capture_save, compose, lay_stamp_at, prepare_game, read_save_file, write_save_file, NoStamps,
    SaveRecord, StampCatalog,
};

use super::declared_components::field_of;
use super::sheet_edits::names_in;
use super::stamp_sample::*;
use super::*;

/// The world's live entities, and how many.
fn census(world: &World) -> (usize, HashSet<EntityId>) {
    (world.entity_count(), world.iter_entities().collect())
}

/// **The imprint root lands at the reserved id.** It carries the link, a
/// created identity — not an authored one — and every other entity of the
/// stamp is there under the id derived from that root, wired as in the
/// stamp.
#[test]
fn an_imprint_made_in_play_lands_at_its_reserved_id() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = world.reserver().reserve();

    lay_stamp_at(&mut world, root, stamp, &library)
        .unwrap_or_else(|e| panic!("the turret instantiates: {e}"));

    assert!(world.contains(root), "the root is alive at {root:?}");
    assert_eq!(world.get::<Imprint>(root), Some(&Imprint { stamp }));
    assert_eq!(name(&world, root), "Turret", "the stamp's root is the root");
    let imprint = id(&world, root);
    assert!(imprint.is_created(), "{imprint:?} is a created identity");
    assert_eq!(
        world.iter_entities().count(),
        3,
        "the stamp's three entities"
    );

    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    let sight = entity(&world, PersistentId::within(imprint, turret.sight));
    assert_eq!(name(&world, barrel), "Barrel");
    assert_eq!(parent(&world, barrel), Some(root));
    assert_eq!(parent(&world, sight), Some(root));
    assert_eq!(
        field_of(&world, root, TURRET, "aim"),
        Some(ScriptValue::Entity(sight)),
        "a reference inside the stamp points inside the imprint"
    );
    for member in [barrel, sight] {
        assert!(
            world.get::<Imprint>(member).is_none(),
            "only the root carries the link"
        );
    }
}

/// **Two imprints made in play are two**: each root at its own id, each
/// with its own created identity, their members apart.
#[test]
fn two_imprints_made_in_play_have_their_own_identities() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let reserver = world.reserver();
    let (first, second) = (reserver.reserve(), reserver.reserve());

    lay_stamp_at(&mut world, first, stamp, &library).expect("the first instantiates");
    lay_stamp_at(&mut world, second, stamp, &library).expect("the second instantiates");

    let (a, b) = (id(&world, first), id(&world, second));
    assert_ne!(a, b);
    assert!(a.is_created() && b.is_created());
    assert_eq!(world.iter_entities().count(), 6);
    assert_ne!(
        entity(&world, PersistentId::within(a, turret.barrel)),
        entity(&world, PersistentId::within(b, turret.barrel))
    );
}

/// **An imprint made in play is linked**: saved, it is a link to its
/// stamp, and a later edit of the stamp reaches it on load.
#[test]
fn an_imprint_made_in_play_stays_linked() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = world.reserver().reserve();
    lay_stamp_at(&mut world, root, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);

    let scene = save(&world, &library);
    assert_eq!(scene.imprints.len(), 1, "{:?}", scene.imprints);
    assert_eq!(scene.imprints[0].root, imprint);
    assert_eq!(scene.imprints[0].stamp, stamp);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let sight = entity(stamp_world, turret.sight);
        stamp_world.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));
    let sight = entity(&loaded, PersistentId::within(imprint, turret.sight));
    assert_eq!(name(&loaded, sight), "Sight Mk2");
}

/// **An id the world's reserver never handed out is refused**, and the world
/// is left as it was: a live entity's id, one another world reserved, one a
/// reserver no world owns gave.
#[test]
fn an_id_the_reserver_did_not_hand_out_is_refused() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let live = world.spawn((Transform::identity(), Name::new("Level")));
    let other = World::new();
    let before = census(&world);

    for refused in [
        live,
        other.reserver().reserve(),
        EntityReserver::new().reserve(),
    ] {
        assert!(
            lay_stamp_at(&mut world, refused, stamp, &library).is_err(),
            "{refused:?} was taken"
        );
        assert_eq!(census(&world), before, "the world changed for {refused:?}");
        assert_eq!(name(&world, live), "Level");
        assert!(world.get::<Imprint>(live).is_none());
    }
}

/// **An id committed once is refused the second time**: the first imprint
/// stays as it was, and nothing else is made.
#[test]
fn an_id_already_committed_is_refused() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = world.reserver().reserve();
    lay_stamp_at(&mut world, root, stamp, &library).expect("the turret instantiates");
    let before = census(&world);
    let imprint = id(&world, root);

    assert!(lay_stamp_at(&mut world, root, stamp, &library).is_err());

    assert_eq!(census(&world), before);
    assert_eq!(id(&world, root), imprint);
}

/// **A missing stamp leaves the world as it was**: nothing is made, the
/// reserved id holds no entity, and the error names the stamp.
#[test]
fn a_missing_stamp_leaves_the_world_as_it_was() {
    let turret = turret();
    let known = AssetUUID::new();
    let missing = AssetUUID::new();
    let library = Library::default().with(known, turret.record.clone());
    let mut world = World::new();
    world.spawn((Transform::identity(), Name::new("Level")));
    let before = census(&world);

    for (stamps, what) in [
        (&library as &dyn khora_data::scene::StampSource, "a library"),
        (&NoStamps, "no source"),
    ] {
        let root = world.reserver().reserve();
        let failure = lay_stamp_at(&mut world, root, missing, stamps).expect_err("no such stamp");
        assert!(
            failure.message.contains(&missing.to_string()),
            "{what}: {}",
            failure.message
        );
        assert!(!world.contains(root), "{what}: the root is alive");
        assert_eq!(census(&world), before, "{what}: the world changed");
    }
}

/// The reserved id a refused imprint did not use is the world's still: a
/// later imprint at it lands.
#[test]
fn a_refused_imprint_leaves_its_id_usable() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = world.reserver().reserve();

    assert!(lay_stamp_at(&mut world, root, AssetUUID::new(), &library).is_err());
    lay_stamp_at(&mut world, root, stamp, &library).expect("the turret instantiates");

    assert!(world.contains(root));
    assert_eq!(world.iter_entities().count(), 3);
}

// ─── The catalog ────────────────────────────────────────────────────────────

/// **A new catalog holds no stamp.**
#[test]
fn a_new_catalog_holds_nothing() {
    let catalog = StampCatalog::new();
    assert!(!catalog.holds(AssetUUID::new()));
    assert!(catalog.snapshot().is_empty());
}

/// **Replacing the catalog makes it exactly what it was given**: what it
/// held before and was not given again is gone.
#[test]
fn replacing_the_catalog_makes_it_what_it_was_given() {
    let (a, b, c) = (AssetUUID::new(), AssetUUID::new(), AssetUUID::new());
    let catalog = StampCatalog::new();

    catalog.replace([a, b]);
    assert!(catalog.holds(a) && catalog.holds(b));
    assert!(!catalog.holds(c));
    assert_eq!(*catalog.snapshot(), BTreeSet::from([a, b]));

    catalog.replace([c]);
    assert!(!catalog.holds(a) && !catalog.holds(b));
    assert!(catalog.holds(c));
    assert_eq!(*catalog.snapshot(), BTreeSet::from([c]));
}

/// **A snapshot is what the catalog held when it was taken**: a later
/// replacement does not reach into it.
#[test]
fn a_catalog_snapshot_keeps_what_it_was() {
    let (a, b) = (AssetUUID::new(), AssetUUID::new());
    let catalog = StampCatalog::new();
    catalog.replace([a]);

    let taken = catalog.snapshot();
    catalog.replace([b]);

    assert_eq!(*taken, BTreeSet::from([a]));
    assert_eq!(*catalog.snapshot(), BTreeSet::from([b]));
}

/// **The flow publishes the runtime's catalog**, and `None` — nothing to
/// check against — when the runtime holds none.
#[test]
fn the_catalog_flow_publishes_the_runtimes_catalog() {
    let world = World::new();
    let stamp = AssetUUID::new();
    let catalog = StampCatalog::new();
    catalog.replace([stamp]);
    let mut runtime = Runtime::default();
    runtime.resources.insert(catalog);
    let mut flow = StampCatalogFlow;

    let selection = flow.select(&world, &runtime, FlowContext::default());
    let view: StampCatalogView = flow.project(&world, &selection, &runtime);
    assert_eq!(view.stamps.as_deref(), Some(&BTreeSet::from([stamp])));

    let none = Runtime::default();
    let selection = flow.select(&world, &none, FlowContext::default());
    assert!(flow.project(&world, &selection, &none).stamps.is_none());
}

// ─── Imprints made in play, nested, damaged and saved ──────────────────────

/// **A stamp holding another, made in play, brings every member of both**:
/// the tower's root at the reserved id, the turret nested in it with its own
/// members, raised as the tower placed it.
#[test]
fn a_nested_stamp_made_in_play_brings_every_member() {
    let turret = turret();
    let turret_stamp = AssetUUID::new();
    let mut library = Library::default().with(turret_stamp, turret.record.clone());
    let tower = tower(turret_stamp, &library);
    let tower_stamp = AssetUUID::new();
    library = library.with(tower_stamp, tower.record.clone());
    let mut world = World::new();
    let root = world.reserver().reserve();

    lay_stamp_at(&mut world, root, tower_stamp, &library)
        .unwrap_or_else(|e| panic!("the tower instantiates: {e}"));

    assert_eq!(name(&world, root), "Tower");
    assert_eq!(world.iter_entities().count(), 4, "the tower and its turret");
    let imprint = id(&world, root);
    let nested = entity(&world, PersistentId::within(imprint, tower.turret_root));
    assert_eq!(name(&world, nested), "Turret");
    assert_eq!(parent(&world, nested), Some(root));
    assert_eq!(
        world.get::<Transform>(nested).map(|t| t.translation.y),
        Some(5.0),
        "the tower's override of its turret"
    );
    let names: HashSet<String> = world
        .iter_entities()
        .map(|entity| name(&world, entity).to_owned())
        .collect();
    assert!(
        names.contains("Barrel") && names.contains("Sight"),
        "{names:?}"
    );
}

/// **A stamp that fails while its rows are read leaves the reserved id the
/// world's**: nothing is made, and a later imprint at the same id lands
/// whole — no more entities than the stamp holds.
#[test]
fn a_damaged_stamp_leaves_its_reserved_id_usable() {
    let turret = turret();
    let mut damaged = turret.record.clone();
    *value_mut(&mut damaged, turret.barrel, "Transform") = Record::Str("not a transform".into());
    let (good, bad) = (AssetUUID::new(), AssetUUID::new());
    let library = Library::default()
        .with(good, turret.record.clone())
        .with(bad, damaged);
    let mut world = World::new();
    world.spawn((Transform::identity(), Name::new("Level")));
    let before = census(&world);
    let root = world.reserver().reserve();

    assert!(lay_stamp_at(&mut world, root, bad, &library).is_err());
    assert_eq!(census(&world), before, "a damaged stamp changed the world");
    assert!(!world.contains(root));

    lay_stamp_at(&mut world, root, good, &library).expect("the turret instantiates");
    assert!(world.contains(root));
    assert_eq!(world.iter_entities().count(), 4, "the level and the turret");
}

/// A turret made in play over a level of one entity.
struct InPlay {
    world: World,
    turret: Turret,
    stamp: AssetUUID,
    library: Library,
    base: SceneRecord,
    level: EntityId,
    imprint: PersistentId,
}

impl InPlay {
    fn new() -> Self {
        let turret = turret();
        let stamp = AssetUUID::new();
        let library = Library::default().with(stamp, turret.record.clone());
        let mut world = World::new();
        let level = world.spawn((Transform::identity(), Name::new("Level")));
        world.mark_authored(level).expect("authored");
        let base = save(&world, &library);
        let root = world.reserver().reserve();
        lay_stamp_at(&mut world, root, stamp, &library).expect("the turret instantiates");
        let imprint = id(&world, root);
        Self {
            world,
            turret,
            stamp,
            library,
            base,
            level,
            imprint,
        }
    }

    /// The member the stamp knows as `inner`.
    fn member(&self, inner: PersistentId) -> EntityId {
        entity(&self.world, PersistentId::within(self.imprint, inner))
    }

    fn saved(&self) -> SaveRecord {
        capture_save(&self.world, AssetUUID::new(), &self.base, &self.library)
            .unwrap_or_else(|e| panic!("the game does not save: {e}"))
    }

    /// The game of `save` loaded again, its stamps read from `library`.
    fn reopened(&self, save: &SaveRecord, library: &Library) -> World {
        let mut loaded = World::new();
        compose(&self.base, save, library)
            .and_then(|record| prepare_game(&mut loaded, &record))
            .unwrap_or_else(|e| panic!("the game does not load: {e}"))
            .commit(&mut loaded, Identity::Keep);
        loaded
    }

    /// The library once the stamp's author renamed the sight, switched the
    /// light off and hung a scope under the root; and the scope's id.
    fn corrected(&self) -> (Library, PersistentId) {
        let (record, scope) = edited(&self.turret.record, |stamp| {
            let sight = entity(stamp, self.turret.sight);
            stamp.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
            let root = entity(stamp, self.turret.root);
            stamp.get_mut::<Light>(root).expect("lit").enabled = false;
            let scope = stamp.spawn((Transform::identity(), Name::new("Scope")));
            stamp.set_parent(scope, Some(root));
            stamp.mark_authored(scope).expect("authored")
        });
        (Library::default().with(self.stamp, record), scope)
    }
}

/// **An imprint made in play survives a game save**: saved against the
/// scene it was made in and loaded again, its root keeps its created
/// identity and its link, its members their ids within it — and an imprint
/// made after the load takes another identity.
#[test]
fn an_imprint_made_in_play_survives_a_game_save() {
    let game = InPlay::new();
    let mut loaded = game.reopened(&game.saved(), &game.library);

    let back = entity(&loaded, game.imprint);
    assert_eq!(name(&loaded, back), "Turret");
    let stamp = game.stamp;
    assert_eq!(loaded.get::<Imprint>(back), Some(&Imprint { stamp }));
    let barrel = PersistentId::within(game.imprint, game.turret.barrel);
    assert_eq!(parent(&loaded, entity(&loaded, barrel)), Some(back));
    assert_same_world(&game.world, &loaded, "the game loaded");

    let again = loaded.reserver().reserve();
    lay_stamp_at(&mut loaded, again, stamp, &game.library).expect("another instantiates");
    assert_ne!(
        id(&loaded, again),
        game.imprint,
        "two imprints share an identity"
    );
    assert_eq!(loaded.iter_entities().count(), 7);
}

/// **A game save keeps an imprint made in play as a link**, not a copy: beside its
/// sheet, which lists the root and no value of any member.
#[test]
fn a_game_save_links_an_imprint_made_in_play_to_its_stamp() {
    let game = InPlay::new();
    let save = game.saved();

    let [link] = save.imprints.as_slice() else {
        panic!("one imprint was made: {:?}", save.imprints);
    };
    assert_eq!((link.root, link.stamp), (game.imprint, game.stamp));
    assert!(link.sheet.is_empty(), "left as laid: {:?}", link.sheet);
    assert_eq!(save.sheet.drawn.entities, [game.imprint]);
    assert_eq!(save.sheet.drawn.pages, [], "no value is copied");
}

/// A stamp corrected after the save reaches the imprint the game made of it,
/// which keeps what the game did to it.
#[test]
fn an_imprint_made_in_play_follows_its_corrected_stamp() {
    let mut game = InPlay::new();
    let barrel = game.member(game.turret.barrel);
    game.world.get_mut::<Name>(barrel).expect("named").0 = "Barrel, bent".into();
    let root = entity(&game.world, game.imprint);
    assert!(game.world.set_parent(root, Some(game.level)));
    let flag = game.world.spawn((Transform::identity(), Name::new("Flag")));
    assert!(game.world.set_parent(flag, Some(barrel)));
    let flag = id(&game.world, flag);
    let save = game.saved();
    let (corrected, scope) = game.corrected();

    for (encoding, codec) in every_encoding() {
        let file = write_save_file(&save, codec).expect("writes");
        let read = read_save_file(&file).unwrap_or_else(|e| panic!("{encoding}: {e}"));
        let loaded = game.reopened(&read, &corrected);

        let within = |inner| entity(&loaded, PersistentId::within(game.imprint, inner));
        let root = entity(&loaded, game.imprint);
        assert_eq!(name(&loaded, within(game.turret.sight)), "Sight Mk2");
        assert!(!loaded.get::<Light>(root).expect("lit").enabled);
        assert_eq!(parent(&loaded, within(scope)), Some(root), "{encoding}");

        let barrel = within(game.turret.barrel);
        assert_eq!(name(&loaded, barrel), "Barrel, bent", "{encoding}");
        assert_eq!(parent(&loaded, entity(&loaded, flag)), Some(barrel));
        let level = entity(&loaded, id(&game.world, game.level));
        assert_eq!(parent(&loaded, root), Some(level), "{encoding}");
        assert_eq!(loaded.iter_entities().count(), 1 + 3 + 2, "{encoding}");
    }
}

/// A member of an imprint the game made goes on where it was: its sound where
/// it had come to, its body where the simulation put it.
#[test]
fn an_imprint_made_in_play_keeps_its_running_state() {
    let mut game = InPlay::new();
    let bell = AssetUUID::new_v5("sounds/bell.wav");
    let playing = PlaybackState::at(bell, 1234.5);
    let pushed = SimulatedTransform::from_parts(Vec3::new(9.0, 0.5, 1.0), Quat::IDENTITY);
    let barrel = game.member(game.turret.barrel);
    let sight = game.member(game.turret.sight);
    let world = &mut game.world;
    world
        .add_component(barrel, AudioSource::new(AssetRef::Asset(bell)))
        .expect("attaches");
    world.add_component(barrel, playing.clone()).expect("plays");
    world.add_component(sight, pushed).expect("simulated");

    let save = game.saved();
    assert_eq!(save.imprints.len(), 1, "it is still a link");
    let scene = khora_data::scene::collapse(
        &capture_world(&game.world).expect("captures"),
        &game.library,
    )
    .expect("collapses");
    let kept = names_in(&scene.imprints[0].sheet);
    assert!(
        !kept.contains("PlaybackState") && !kept.contains("SimulatedTransform"),
        "a scene never holds a running state: {kept:?}"
    );

    let (corrected, _) = game.corrected();
    for library in [&game.library, &corrected] {
        let loaded = game.reopened(&save, library);
        let within = |inner| entity(&loaded, PersistentId::within(game.imprint, inner));
        let (barrel, sight) = (within(game.turret.barrel), within(game.turret.sight));
        assert_eq!(loaded.get::<PlaybackState>(barrel), Some(&playing));
        assert!(loaded.get::<AudioSource>(barrel).is_some());
        assert_eq!(loaded.get::<SimulatedTransform>(sight), Some(&pushed));
    }
}

/// A tower the game made is one link, its nested turret part of its
/// differences; a correction of the turret's stamp reaches it through the tower's.
#[test]
fn a_nested_imprint_made_in_play_follows_the_inner_stamp() {
    let mut game = InPlay::new();
    let tower = tower(game.stamp, &game.library);
    let tower_stamp = AssetUUID::new();
    let library = game.library.clone().with(tower_stamp, tower.record.clone());
    game.library = library;
    let root = game.world.reserver().reserve();
    lay_stamp_at(&mut game.world, root, tower_stamp, &game.library).expect("instantiates");
    let root = id(&game.world, root);
    let nested = PersistentId::within(root, tower.turret_root);
    let turret_root = entity(&game.world, nested);
    let ranged = |light: &Light| match &light.light_type {
        LightType::Point(point) => point.range,
        other => panic!("a turret holds a point light, not {other:?}"),
    };
    let point = PointLight {
        range: 77.0,
        ..PointLight::default()
    };
    let lit = Light::new(LightType::Point(point));
    assert!(game.world.set_component(turret_root, lit));

    let save = game.saved();
    let roots: HashSet<PersistentId> = save.imprints.iter().map(|link| link.root).collect();
    let made = HashSet::from([game.imprint, root]);
    assert_eq!(roots, made, "the nested one is no link");
    let (corrected, _) = game.corrected();
    let loaded = game.reopened(&save, &corrected.with(tower_stamp, tower.record));

    let sight = PersistentId::within(nested, game.turret.sight);
    assert_eq!(name(&loaded, entity(&loaded, sight)), "Sight Mk2");
    let light = loaded.get::<Light>(entity(&loaded, nested)).expect("lit");
    assert!(!light.enabled, "the stamp's correction");
    assert_eq!(ranged(light), 77.0, "what the game changed");
}

/// The time `spawns` script stamp spawns of a one-entity stamp take in a
/// world declaring `declared` components of twenty fields each.
fn stamp_spawn_time(declared: usize, spawns: usize) -> std::time::Duration {
    use khora_data::ecs::{FieldKind, SemanticDomain};
    let mut src = World::new();
    let bullet = src.spawn((Transform::identity(), Name::new("Bullet")));
    src.mark_authored(bullet).expect("authored");
    let id = AssetUUID::new();
    let library = Library::default().with(
        id,
        khora_data::scene::capture_subtree(&src, bullet).expect("captures"),
    );
    let mut world = World::new();
    for i in 0..declared {
        let fields = (0..20)
            .map(|f| {
                super::declared_components::field(
                    &format!("f{f}"),
                    FieldKind::Int,
                    ScriptValue::Int(0),
                )
            })
            .collect();
        super::declared_components::declare(
            &mut world,
            &format!("Declared{i}"),
            SemanticDomain::Script,
            fields,
        );
    }
    let started = std::time::Instant::now();
    for _ in 0..spawns {
        let entity = world.reserver().reserve();
        lay_stamp_at(&mut world, entity, id, &library).expect("the bullet spawns");
    }
    started.elapsed()
}

/// **A script's stamp spawn costs the same however many components the
/// game declares.** Spawning a one-entity stamp reads a handful of
/// components; a world declaring four hundred others must not make each
/// spawn pay for all of them.
#[test]
fn a_stamp_spawn_does_not_pay_for_every_declared_component() {
    let few = stamp_spawn_time(0, 300);
    let many = stamp_spawn_time(400, 300);
    let ratio = many.as_secs_f64() / few.as_secs_f64().max(1e-6);
    assert!(
        ratio < 1.5,
        "300 stamp spawns took {few:?} with no declared component and {many:?} with 400 \
         ({ratio:.1}x)"
    );
}
