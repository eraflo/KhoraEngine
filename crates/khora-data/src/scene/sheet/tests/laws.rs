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

//! What holds for any level and any two edits of it, checked over random ones.
//!
//! See the book: concepts/saves.md, "Loading a save: a three-way merge".

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use khora_core::math::{LinearRgba, Quaternion, Vec3};
use khora_core::merge::{Best, Counter, Gauge};
use khora_core::renderer::light::LightType;

use super::fixtures::{
    SheetCreature, SheetForm, SheetHealth, SheetMark, SheetPack, SheetPurse, SheetVitals,
};
use super::*;
use crate::ecs::{Camera, Light, Name, Transform};
use crate::tests::rng::Rng;

/// How many random cases each law is checked on.
const CASES: u64 = 200;

/// How many entities a level holds, at most: few, so both sides often change the same one.
const ENTITIES: usize = 8;

/// How many changes an edit makes, at most.
const EDITS: usize = 24;

/// Where the numbers of the entities the player and the author add start.
pub(in crate::scene) const PLAYERS: u64 = 10_000;
pub(in crate::scene) const AUTHORS: u64 = 20_000;

/// The components that carry no rule but `Keep`, field by field.
const KEPT: [&str; 4] = ["Name", "SheetPack", "Transform", "Light"];

/// Runs `law` on each case's own numbers, naming the seed of the one that fails.
pub(in crate::scene) fn for_each_case(law: impl Fn(&mut Rng)) {
    for seed in 1..=CASES {
        let case = AssertUnwindSafe(|| law(&mut Rng::new(seed)));
        if let Err(panic) = catch_unwind(case) {
            let said = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied());
            panic!("seed {seed}: {}", said.unwrap_or("it panicked"));
        }
    }
}

/// A float that sums badly, one of a handful so both sides often pick the same.
fn number(rng: &mut Rng) -> f32 {
    [0.1, 0.3, -2.5, 1.0e8, 7.0, 12.75, -0.0, 0.0][rng.below(8)]
}

/// A pose half a unit or a quarter of a radian from any other: past every tolerance.
fn pose(rng: &mut Rng) -> Transform {
    let axis = [Vec3::X, Vec3::Y, Vec3::Z][rng.below(3)];
    let mut half = || rng.below(9) as f32 * 0.5 + 0.1;
    Transform::new(
        Vec3::new(half(), half(), half()),
        Quaternion::from_axis_angle(axis, half() * 0.5),
        Vec3::new(half(), half(), half()),
    )
}

fn gauge(rng: &mut Rng) -> Gauge {
    let max = [100.0, 250.0, 300.0][rng.below(3)];
    Gauge {
        current: rng.below(101) as f32,
        max,
    }
}

/// Changes one value of `purse`.
fn change_purse(rng: &mut Rng, purse: &mut SheetPurse) {
    match rng.below(8) {
        0 => purse.coins = [0, 100, -7, i64::MAX, i64::MIN][rng.below(5)],
        1 => purse.arrows = [0, 3, 200, 255][rng.below(4)],
        2 => purse.seconds = [0, 60, u64::MAX][rng.below(3)],
        3 => purse.weight = number(rng),
        4 => purse.wave = rng.below(9) as u32,
        5 => purse.height = f64::from(number(rng)),
        6 => purse.title = ["", "knight", "squire"][rng.below(3)].to_owned(),
        _ => purse.level = rng.below(9) as i32,
    }
}

/// Changes one value of `creature`, or its whole form.
fn change_creature(rng: &mut Rng, creature: &mut SheetCreature) {
    match (rng.below(6), &mut creature.form) {
        (0, _) => creature.vitals = SheetVitals { health: gauge(rng) },
        (1, _) => creature.kills = Counter([0, 5, -9, i64::MAX][rng.below(4)]),
        (2, _) => creature.longest = Best(f64::from(number(rng))),
        (3, _) => creature.form = SheetForm::Calm,
        (4, SheetForm::Beast { claws, .. }) => *claws = rng.below(9) as i32,
        (_, form) => {
            *form = SheetForm::Beast {
                rage: gauge(rng),
                claws: 2,
            }
        }
    }
}

/// Changes one value of `light`, or its kind; every value it gives is usable.
fn change_light(rng: &mut Rng, light: &mut Light) {
    let bright = rng.below(9) as f32 + 1.0;
    match (rng.below(5), &mut light.light_type) {
        (0, _) => light.enabled = !light.enabled,
        (1, _) => *light = Light::spot(),
        (2, _) => *light = Light::point(),
        (3, LightType::Point(point)) => point.color = LinearRgba::rgb(bright, 0.0, 0.5),
        (3, LightType::Spot(spot)) => spot.color = LinearRgba::rgb(bright, 0.0, 0.5),
        (_, LightType::Point(point)) => point.range = bright,
        (_, LightType::Spot(spot)) => spot.range = bright,
        (_, LightType::Directional(sun)) => sun.intensity = bright,
    }
}

/// Changes one value of `camera`: 50 and 10 are each usable against the default, never together.
fn change_camera(rng: &mut Rng, camera: &mut Camera) {
    match rng.below(5) {
        0 | 1 => camera.z_near = [0.1, 50.0][rng.below(2)],
        2 | 3 => camera.z_far = [10.0, 1000.0][rng.below(2)],
        _ => camera.is_active = !camera.is_active,
    }
}

/// Changes a component of `T` on `entity` with `change`, giving it a default one if it has none.
fn change<T: Component + Default>(
    world: &mut World,
    entity: EntityId,
    change: impl FnOnce(&mut T),
) {
    let mut value = world.clone_component::<T>(entity).unwrap_or_default();
    change(&mut value);
    if !world.set_component(entity, value.clone()) {
        world.add_component(entity, value).expect("it had none");
    }
}

/// Changes one component of `entity`, or gives it one; `cameras` may be made unusable.
fn change_any(rng: &mut Rng, world: &mut World, entity: EntityId, cameras: bool) {
    match rng.below(if cameras { 9 } else { 8 }) {
        0 => change(world, entity, |held: &mut Transform| {
            let new = pose(rng);
            match rng.below(3) {
                0 => held.translation = new.translation,
                1 => held.rotation = new.rotation,
                _ => held.scale = new.scale,
            }
        }),
        1 => change(world, entity, |held: &mut Name| {
            *held = Name::new(["a", "b", "c", "d"][rng.below(4)]);
        }),
        2 => change(world, entity, |held| change_light(rng, held)),
        3 => change(world, entity, |held| change_purse(rng, held)),
        4 => change(world, entity, |held| change_creature(rng, held)),
        5 => change(world, entity, |held: &mut SheetHealth| held.0 = gauge(rng)),
        6 => change(world, entity, |held: &mut SheetPack| {
            let value = number(rng);
            match rng.below(4) {
                0 => held.open.armour = value,
                1 => held.wrapped.0.speed = value,
                2 => held.kept.armour = value,
                _ => held.kept.speed = value,
            }
        }),
        7 => change(world, entity, |_: &mut SheetMark| {}),
        _ => change(world, entity, |held| change_camera(rng, held)),
    }
}

/// Takes one component off `entity`, if it holds the one drawn.
fn take_any(rng: &mut Rng, world: &mut World, entity: EntityId) {
    // Refused when the entity holds none: nothing to take, nothing changed.
    match rng.below(6) {
        0 => drop(world.remove_component::<Transform>(entity)),
        1 => drop(world.remove_component::<Name>(entity)),
        2 => drop(world.remove_component::<Light>(entity)),
        3 => drop(world.remove_component::<SheetPurse>(entity)),
        4 => drop(world.remove_component::<SheetHealth>(entity)),
        _ => drop(world.remove_component::<SheetMark>(entity)),
    }
}

/// One of `world`'s entities, `None` when it holds none.
fn any_entity(rng: &mut Rng, world: &World) -> Option<EntityId> {
    let all: Vec<EntityId> = world.iter_entities().collect();
    (!all.is_empty()).then(|| all[rng.below(all.len())])
}

/// Spawns entity `n` with a few components, under one of `world`'s entities or none.
fn grow(rng: &mut Rng, world: &mut World, n: u64, cameras: bool) {
    let parent = any_entity(rng, world).filter(|_| rng.below(3) > 0);
    let entity = place(world, n, Name::new("new"));
    for _ in 0..rng.below(4) {
        change_any(rng, world, entity, cameras);
    }
    if parent.is_some() {
        assert!(world.set_parent(entity, parent));
    }
}

/// `record` with the children of a few of its parents in another order.
fn shuffled(rng: &mut Rng, record: &SceneRecord) -> SceneRecord {
    let mut children = children(record);
    for _ in 0..rng.below(4) {
        let under = [None, record.entities.first().copied()][rng.below(2)];
        if let Some(siblings) = children.get_mut(&under) {
            let moved = siblings.remove(rng.below(siblings.len()));
            siblings.insert(rng.below(siblings.len() + 1), moved);
        }
    }
    SceneRecord {
        entities: listed(&children),
        ..record.clone()
    }
}

/// A level of a few trees.
pub(in crate::scene) fn random_level(rng: &mut Rng, cameras: bool) -> SceneRecord {
    let count = 1 + rng.below(ENTITIES);
    let grown = level(|world| {
        for n in 1..=count as u64 {
            grow(rng, world, n, cameras);
        }
        if cameras {
            let first = at(world, 1);
            change(world, first, |_: &mut Camera| {});
        }
    });
    shuffled(rng, &grown)
}

/// `record` with a few changes of any kind, the entities it gains numbered from `first`.
pub(in crate::scene) fn random_edit(
    rng: &mut Rng,
    record: &SceneRecord,
    first: u64,
    cameras: bool,
) -> SceneRecord {
    let changed = edited(record, |world| {
        for step in 0..rng.below(EDITS + 1) as u64 {
            let Some(entity) = any_entity(rng, world) else {
                return;
            };
            match rng.below(14) {
                0 => grow(rng, world, first + step, cameras),
                1 => assert!(world.despawn_subtree(entity) > 0),
                2 => take_any(rng, world, entity),
                3..=7 => {
                    let parent = any_entity(rng, world).filter(|_| rng.below(6) > 0);
                    // Refused when it would close a loop, as in play.
                    world.set_parent(entity, parent);
                }
                _ => change_any(rng, world, entity, cameras),
            }
        }
        // Both sides on one camera, or a refused merge would hardly ever come up.
        if let Some(first) = world.entity_with_id(id(1)).filter(|_| cameras) {
            change(world, first, |held| change_camera(rng, held));
        }
    });
    shuffled(rng, &changed)
}

/// Asserts `record` lists its entities as a capture does.
fn assert_in_capture_order(record: &SceneRecord) {
    assert_eq!(record.entities, listed(&children(record)));
}

/// A sheet laid back over the level it was taken from is the world it was taken of.
#[test]
fn between_then_over_gives_the_world_back() {
    for_each_case(|rng| {
        let below = random_level(rng, true);
        let now = random_edit(rng, &below, PLAYERS, true);
        let (merged, report) = laid(&below, &now, &below);
        assert_same_world(&merged, &now);
        assert_in_capture_order(&merged);
        assert_eq!(report, []);
    });
}

/// Nothing played, nothing to say: whatever the level became since, it stands.
#[test]
fn an_untouched_level_gives_an_empty_sheet() {
    for_each_case(|rng| {
        let below = random_level(rng, true);
        let sheet = Sheet::between(&below, &below);
        assert!(sheet.is_empty(), "{sheet:?}");
        assert_eq!(sheet, Sheet::default());

        let today = random_edit(rng, &below, AUTHORS, true);
        let (merged, report) = sheet.over(&today);
        assert_same_world(&merged, &today);
        assert_eq!(report, []);
    });
}

/// One entity as each side holds it, and as the merge gives it.
struct Sides<'r> {
    entity: PersistentId,
    below: BTreeMap<&'r str, &'r Record>,
    now: BTreeMap<&'r str, &'r Record>,
    today: BTreeMap<&'r str, &'r Record>,
    merged: BTreeMap<&'r str, &'r Record>,
}

impl Sides<'_> {
    /// Checks every component but the hierarchy's, of an entity both sides still have.
    fn check(&self) {
        let sides = [&self.below, &self.now, &self.today, &self.merged];
        let names: HashSet<&str> = sides.iter().flat_map(|side| side.keys().copied()).collect();
        for name in names.into_iter().filter(|name| *name != "Parent") {
            self.check_component(name);
        }
    }

    fn check_component(&self, name: &str) {
        let of = |side: &BTreeMap<&str, &Record>| side.get(name).map(|held| (*held).clone());
        let [below, now, today, merged] =
            [&self.below, &self.now, &self.today, &self.merged].map(of);
        let is = |expected: &Option<Record>, why: &str| {
            let alike = match (&merged, expected) {
                (Some(merged), Some(expected)) => same(merged, expected),
                (None, None) => true,
                _ => false,
            };
            let entity = self.entity;
            assert!(
                alike,
                "{entity:?} `{name}`, {why}: {merged:?} for {expected:?}"
            );
        };
        match (&below, &now) {
            (None, None) => is(&today, "the level's alone"),
            (Some(_), None) => is(&None, "the player took it off"),
            (None, Some(_)) => is(&now, "the player's gift"),
            (Some(was), Some(held)) if same(was, held) => is(&today, "left alone"),
            (Some(_), Some(_)) if today.is_none() => is(&None, "the level took it off"),
            (Some(was), Some(held)) => {
                let (today, merged) = (today.as_ref(), merged.as_ref());
                let (Some(today), Some(merged)) = (today, merged) else {
                    panic!("{:?} lost its `{name}`", self.entity);
                };
                self.check_fields(name, [was, held, today, merged].map(bare));
            }
        }
    }

    /// Checks a component the player changed, field by field.
    fn check_fields(&self, name: &str, [was, held, today, merged]: [&Record; 4]) {
        let fields = |record: &Record| match record {
            // A gauge is one value: its fields are not merged apart.
            Record::Struct { name, fields } if name != "khora.Gauge" => fields.clone(),
            other => vec![(Default::default(), other.clone())],
        };
        let sides = [was, held, today, merged].map(fields);
        for (index, (field, merged)) in sides[3].iter().enumerate() {
            let [was, held, today] = [0, 1, 2].map(|side: usize| &sides[side][index].1);
            let expected = if same(was, held) {
                today
            } else if same(was, today) || (KEPT.contains(&name) && is_one_value(name, field)) {
                held
            } else {
                // Both moved a value whose rule mixes them, or one with values inside.
                continue;
            };
            let entity = self.entity;
            assert!(
                same(merged, expected),
                "{entity:?} `{name}.{field}`: {merged:?} for {expected:?}"
            );
        }
    }
}

/// Whether a sheet compares `field` of `component` as one value.
fn is_one_value(component: &str, field: &str) -> bool {
    !matches!(
        (component, field),
        ("Light", "light_type") | ("SheetPack", "open" | "wrapped")
    )
}

/// Which of `below`'s children were erased, and what each entity hangs from once merged.
struct Hierarchy<'r> {
    below: &'r SceneRecord,
    now: &'r SceneRecord,
    today: &'r SceneRecord,
}

/// Where an entity's chain of parents ends.
#[derive(Debug, PartialEq)]
enum Chain {
    /// At a root both agree on.
    Root,
    /// At an entity the player erased.
    Erased,
    /// At one gone from the level, or in a loop: the merge decides.
    Open,
}

impl Hierarchy<'_> {
    /// Follows the parents of `entity`, the player's where they moved it, else the level's.
    fn chain(&self, entity: PersistentId) -> Chain {
        let mut seen = HashSet::new();
        let mut at = Some(entity);
        while let Some(entity) = at {
            let [below, now, today] =
                [self.below, self.now, self.today].map(|side| side.entities.contains(&entity));
            if below && !now {
                return Chain::Erased;
            }
            if !seen.insert(entity) || (below && !today) {
                return Chain::Open;
            }
            let drawn = !below && now;
            let moved = below && parent(self.below, entity) != parent(self.now, entity);
            at = parent(if drawn || moved { self.now } else { self.today }, entity);
        }
        Chain::Root
    }
}

/// A patch reaches what the player left alone, and never what they moved.
#[test]
fn a_level_that_moved_keeps_every_value_the_player_left_alone() {
    for_each_case(|rng| {
        let below = random_level(rng, false);
        let now = random_edit(rng, &below, PLAYERS, false);
        let today = random_edit(rng, &below, AUTHORS, false);
        let (merged, _) = laid(&below, &now, &today);
        assert_in_capture_order(&merged);

        let hierarchy = Hierarchy {
            below: &below,
            now: &now,
            today: &today,
        };
        for entity in now.entities.iter().chain(&today.entities) {
            let held = merged.entities.contains(entity);
            match hierarchy.chain(*entity) {
                Chain::Root => assert!(held, "{entity:?} is lost"),
                Chain::Erased => assert!(!held, "{entity:?} hangs from an erased one"),
                Chain::Open => {}
            }
            if held {
                let of = |record| components(record, *entity);
                Sides {
                    entity: *entity,
                    below: of(&below),
                    now: of(&now),
                    today: of(&today),
                    merged: of(&merged),
                }
                .check();
            }
        }
    });
}

/// Once merged and played on, the conflict is settled: the merged world,
/// against the same level, says nothing more.
#[test]
fn a_conflict_is_reported_once() {
    let met = RefCell::new(Vec::new());
    for_each_case(|rng| {
        let below = random_level(rng, true);
        let now = random_edit(rng, &below, PLAYERS, true);
        let today = random_edit(rng, &below, AUTHORS, true);
        let (merged, report) = laid(&below, &now, &today);
        for (index, entry) in report.iter().enumerate() {
            assert!(!report[..index].contains(entry), "{entry:?} twice");
        }
        met.borrow_mut().extend(report);

        let (again, report) = laid(&today, &merged, &today);
        assert_same_world(&again, &merged);
        assert_eq!(report, []);
    });

    // The law says nothing of a disagreement no case holds.
    let met = met.into_inner();
    let refused = |parent| {
        met.iter().any(|entry| {
            entry.kind == ReportKind::MergeRefused
                && (entry.component.as_deref() == Some("Parent")) == parent
        })
    };
    assert!(refused(true), "no two moves made a loop");
    assert!(refused(false), "no merge broke a check");
    for kind in [ReportKind::BothChanged, ReportKind::RemovedFromScene] {
        assert!(met.iter().any(|entry| entry.kind == kind), "no {kind:?}");
    }
}
