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

//! Random levels landing in a world at play: each entity holds what it was made with, its
//! observers are told of what landed and of nothing else, and going back takes it all away.

use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::tests::photo::{note_fields, note_of};
use crate::ecs::tests::runtime_components::declare;
use crate::ecs::tests::sheets::random_play::PagesSeen;
use crate::ecs::tests::sheets::wipe;
use crate::ecs::{Changed, Component, ComponentKey, DetachedZone, Soa, Tick, WorldPhoto};
use crate::scene::{prepare, PageRecord};
use crate::tests::rng::Rng;

/// How many plays are tried, and how many turns each lasts.
const PLAYS: u64 = 6;
const TURNS: u32 = 60;

/// The kinds of component an entity may hold: Rust ones, then declared ones, `MARK` and `SEAL`
/// markers and `DRIFT` split by field.
const CARGO: usize = 0;
const LABEL: usize = 1;
const MARK: usize = 2;
const DRIFT: usize = 3;
const NOTE: usize = 4;
const SEAL: usize = 5;
const KINDS: usize = 6;

/// Kept split by field, on the `Spatial` pages of a level.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial, layout = "soa")]
struct LandedDrift {
    x: f32,
    y: f32,
}

/// The values of the components one entity holds, by kind, and what it hangs from.
#[derive(Debug, Clone, PartialEq, Default)]
struct Held {
    kinds: [Option<u32>; KINDS],
    parent: Option<(u32, u32)>,
    zone: Option<ZoneId>,
}

/// What a world should hold, by the number of each entity.
type Model = BTreeMap<(u32, u32), Held>;

fn note() -> ComponentKey {
    ComponentKey::named("Note")
}

fn seal() -> ComponentKey {
    ComponentKey::named("Seal")
}

fn entity_of((index, generation): (u32, u32)) -> EntityId {
    EntityId { index, generation }
}

/// Returns the value a component of `kind` keeps of `n`: nothing for a marker.
fn kept_of(kind: usize, n: u32) -> u32 {
    if kind == MARK || kind == SEAL {
        0
    } else {
        n
    }
}

/// Gives `entity` a component of `kind` made of `n`, one it does not hold.
fn give(world: &mut World, entity: EntityId, kind: usize, n: u32) {
    match kind {
        CARGO => {
            _ = world
                .add_component(entity, LandedCargo(n.into()))
                .expect("new")
        }
        LABEL => {
            _ = world
                .add_component(entity, LandedLabel(n.into()))
                .expect("new")
        }
        MARK => _ = world.add_component(entity, LandedMark).expect("new"),
        DRIFT => {
            let (x, y) = (n as f32, n as f32 + 0.5);
            _ = world
                .add_component(entity, LandedDrift { x, y })
                .expect("new");
        }
        NOTE => {
            let noted = world.add_runtime_component(entity, note(), &note_of(n as i32));
            noted.expect("new");
        }
        _ => {
            let sealed = world.add_runtime_component(entity, seal(), &ScriptValue::Unit);
            sealed.expect("new");
        }
    }
}

/// Takes the component of `kind` off `entity`, which holds it.
fn take(world: &mut World, entity: EntityId, kind: usize) {
    match kind {
        CARGO => _ = world.remove_component::<LandedCargo>(entity).expect("held"),
        LABEL => _ = world.remove_component::<LandedLabel>(entity).expect("held"),
        MARK => _ = world.remove_component::<LandedMark>(entity).expect("held"),
        _ => _ = world.remove_component::<LandedDrift>(entity).expect("held"),
    }
}

/// Reads what `entity` holds, each component on its own.
#[track_caller]
fn read(world: &World, entity: EntityId) -> Held {
    let drift = world.clone_component::<LandedDrift>(entity);
    let noted = world.row(entity, note()).map(|row| {
        let Some(ScriptValue::Int(count)) = row.field(0) else {
            panic!("a count: {:?}", row.field(0));
        };
        let text = ScriptValue::Str(format!("note {count}"));
        assert_eq!(row.field(1), Some(text), "the two fields of one row");
        count as u32
    });
    Held {
        kinds: [
            world.get::<LandedCargo>(entity).map(|held| held.0 .0),
            world.get::<LandedLabel>(entity).map(|held| held.0 .0),
            world.get::<LandedMark>(entity).map(|_| 0),
            drift.map(|held| {
                assert_eq!(held.y, held.x + 0.5, "the two fields of one row");
                held.x as u32
            }),
            noted,
            world.row(entity, seal()).map(|_| 0),
        ],
        parent: world.get::<Parent>(entity).map(|parent| number(parent.0)),
        zone: world.zone_of(entity),
    }
}

/// Reads `world` whole, and fails unless its lists of children and its queries say the same.
#[track_caller]
fn read_all(world: &World) -> Model {
    let model: Model = (world.iter_entities())
        .map(|entity| (number(entity), read(world, entity)))
        .collect();
    assert_eq!(world.entity_count(), model.len(), "the entities counted");
    let mut below: BTreeMap<(u32, u32), BTreeSet<(u32, u32)>> = BTreeMap::new();
    for (one, held) in &model {
        if let Some(parent) = held.parent {
            below.entry(parent).or_default().insert(*one);
        }
    }
    for one in model.keys() {
        let listed = world.get::<Children>(entity_of(*one));
        let listed = listed.map_or(&[][..], |children| &children.0);
        let expected = below.remove(one).unwrap_or_default();
        assert_eq!(listed.len(), expected.len(), "{one:?}: a child listed once");
        assert_eq!(numbers(listed), expected, "{one:?}: its children");
    }
    let queried: BTreeMap<(u32, u32), (Option<u32>, u32)> = world
        .query::<(EntityId, Soa<LandedDrift>, Option<&LandedCargo>)>()
        .map(|(entity, drift, cargo)| (number(entity), (cargo.map(|c| c.0 .0), drift.x as u32)))
        .collect();
    let expected = (model.iter())
        .filter_map(|(one, held)| Some((*one, (held.kinds[CARGO], held.kinds[DRIFT]?))))
        .collect();
    assert_eq!(queried, expected, "a query over a column split by field");
    for (key, kind) in [(note(), NOTE), (seal(), SEAL)] {
        if world.components().vtable(key).is_none() {
            continue;
        }
        let holders = numbers(&world.holders_changed_since(key, Tick(0)));
        let expected = model.iter().filter(|(_, held)| held.kinds[kind].is_some());
        let expected: BTreeSet<_> = expected.map(|(one, _)| *one).collect();
        assert_eq!(holders, expected, "the holders of a declared component");
    }
    model
}

/// Fails unless every column, marker and tick of each page goes as far as its rows, and one
/// with a dead row waits for compaction.
#[track_caller]
fn assert_pages_are_whole(world: &World, context: &str) {
    for (id, page) in world.storage.pages.iter().enumerate() {
        let rows = page.row_count();
        let lives = |row| world.is_live_row(page.entities[row], id as u32, row);
        let has_dead = !(0..rows).all(lives);
        assert!(page.has_orphans || !has_dead, "{context}: page {id}");
        let waits = world.storage.dirty_pages.contains(&(id as u32));
        assert!(waits || !page.has_orphans, "{context}: page {id}");
        for (key, column) in &page.columns {
            assert_eq!(column.len(), rows, "{context}: page {id}, {key:?}");
        }
        for (key, marker) in &page.markers {
            let holding = (0..rows + 64).filter(|row| marker.holds(*row)).count();
            let counted = (marker.count(), marker.values.len());
            assert_eq!(counted, (holding, holding), "{context}: page {id}, {key:?}");
        }
        for (key, ticks) in &page.ticks {
            let kept = ticks.rows.as_ref().map_or(rows, Vec::len);
            assert_eq!(kept, rows, "{context}: page {id}, the ticks of {key:?}");
        }
    }
}

/// Fails unless `world` holds what `model` says, on pages in order.
#[track_caller]
fn assert_holds(world: &World, model: &Model, context: &str) {
    assert_pages_are_whole(world, context);
    assert_pages_keep_their_zones(world, context);
    let there = read_all(world);
    for (one, held) in model {
        assert_eq!(there.get(one), Some(held), "{context}: {one:?}");
    }
    assert_eq!(there.len(), model.len(), "{context}: someone else lives");
}

/// A level as it was made: its world's, and what each entity holds there.
struct Level {
    world: World,
    record: SceneRecord,
    people: BTreeMap<PersistentId, Held>,
}

impl Level {
    /// Makes a level of `seed`, one no other of the test has.
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let mut world = World::with_identity_seed(seed);
        // Kept in one domain or another, in the file and where it lands.
        let domains = [SemanticDomain::Script, SemanticDomain::Physics];
        declare(&mut world, "Note", domains[rng.below(2)], note_fields());
        declare(&mut world, "Seal", domains[rng.below(2)], Vec::new());
        let count = [0, 1, 4, 13, 30][rng.below(5)];
        let mut made: Vec<EntityId> = Vec::new();
        for n in 0..count {
            let entity = world.spawn(());
            for kind in 0..KINDS {
                if rng.below(2) == 0 {
                    give(&mut world, entity, kind, seed as u32 * 100 + n);
                }
            }
            if n > 0 && rng.below(3) == 0 {
                let parent = made[rng.below(made.len())];
                assert!(world.set_parent(entity, Some(parent)));
            }
            if rng.below(2) == 0 {
                world.mark_authored(entity).expect("alive");
            }
            made.push(entity);
        }
        let people = (made.iter())
            .map(|one| {
                (
                    world.persistent_id(*one).expect("alive"),
                    read(&world, *one),
                )
            })
            .collect();
        let record = capture_world(&world).expect("captures");
        Self {
            world,
            record,
            people,
        }
    }

    /// Returns its record with a component of some pages on a page apart, in another order.
    fn scattered(&self, rng: &mut Rng) -> SceneRecord {
        let mut record = self.record.clone();
        let mut apart = Vec::new();
        for page in &mut record.pages {
            if page.components.len() > 1 && rng.below(2) == 0 {
                let mut rows = page.rows.clone();
                let mut column = page.columns.pop().expect("one each");
                rows.reverse();
                column.reverse();
                apart.push(PageRecord {
                    components: vec![page.components.pop().expect("several")],
                    rows,
                    columns: vec![column],
                });
            }
        }
        let at = rng.below(record.pages.len() + 1);
        record.pages.splice(at..at, apart);
        record
    }

    /// Reads it for `world`, one way or another; returns the zone it opens with it.
    fn read_for(&self, world: &mut World, rng: &mut Rng) -> (Prepared, Option<ZoneId>) {
        match rng.below(3) {
            0 => {
                let into = zone(1 + rng.below(3) as u64);
                (prepared(world, &self.record, Some(into)), Some(into))
            }
            1 => {
                let load = prepare(world, &self.scattered(rng)).expect("prepares");
                (load, None)
            }
            _ => (prepared(world, &self.scattered(rng), None), None),
        }
    }
}

/// A level read and not landed yet.
struct Waiting {
    level: Level,
    load: Prepared,
    opens: Option<ZoneId>,
}

/// A world at play, beside what it should hold.
struct Play {
    rng: Rng,
    world: World,
    model: Model,
    /// The zones taken out, each with what its entities were and the components then.
    out: Vec<(DetachedZone, Model, u64)>,
    waiting: Vec<Waiting>,
    /// A photo of the world, sharing its columns, and what it holds.
    photo: Option<(WorldPhoto, Model)>,
    /// What was written since the observers ran, by who holds it and of which kind.
    written: BTreeSet<((u32, u32), usize)>,
    ran: Tick,
    /// Whether nothing but `written` is told of: a world gone back may tell of more.
    exact: bool,
    /// The seed of the next level.
    next: u64,
}

impl Play {
    fn new(seed: u64) -> Self {
        let mut world = World::with_identity_seed(seed);
        world.set_zone_layout([1, 6, usize::MAX][seed as usize % 3]);
        for kind in 0..KINDS {
            world.observe(key_of(kind));
        }
        let mut play = Self {
            rng: Rng::new(seed),
            world,
            model: Model::new(),
            out: Vec::new(),
            waiting: Vec::new(),
            photo: None,
            written: BTreeSet::new(),
            ran: Tick(0),
            exact: true,
            next: seed * 1_000,
        };
        if seed.is_multiple_of(2) {
            declare(
                &mut play.world,
                "Note",
                SemanticDomain::Script,
                note_fields(),
            );
            declare(&mut play.world, "Seal", SemanticDomain::Script, Vec::new());
        }
        play
    }

    fn any_zone(&mut self) -> Option<ZoneId> {
        let n = self.rng.below(4) as u64;
        (n > 0).then(|| zone(n))
    }

    /// Returns one of the living.
    fn anyone(&mut self) -> Option<(u32, u32)> {
        let at = self.rng.below(self.model.len().max(1));
        self.model.keys().nth(at).copied()
    }

    /// Notes all `one` holds as written.
    fn note_all(&mut self, one: (u32, u32)) {
        let kinds = self.model[&one].kinds;
        let held = (0..KINDS).filter(|kind| kinds[*kind].is_some());
        self.written.extend(held.map(|kind| (one, kind)));
    }

    #[track_caller]
    fn turn(&mut self, n: u32) {
        match self.rng.below(22) {
            0..=2 => self.make(n),
            3..=5 => self.change(n),
            6 => self.destroy(),
            7 | 8 => maintain(&mut self.world, 1),
            9 => {
                let active = self.any_zone();
                self.world.set_active_zone(active);
            }
            10 => self.take_out(),
            11 => self.put_back(),
            12 | 13 => {
                let waiting = self.read_level();
                self.waiting.push(waiting);
            }
            14 | 15 if !self.waiting.is_empty() => {
                let at = self.rng.below(self.waiting.len());
                let waiting = self.waiting.remove(at);
                if self.rng.below(4) == 0 {
                    waiting.load.abandon(&mut self.world);
                } else {
                    self.land(waiting);
                }
            }
            16 => self.run_observers(),
            17 => {
                self.assert_photo_kept();
                self.photo = Some((self.world.photo(), self.model.clone()));
            }
            18 => self.move_note(),
            _ => {
                let waiting = self.read_level();
                self.land(waiting);
            }
        }
    }

    #[track_caller]
    fn assert_photo_kept(&self) {
        if let Some((photo, then)) = &self.photo {
            assert_holds(photo, then, "the photo");
        }
    }

    /// Keeps `Note`, if it is declared, in another domain: the loads waiting are out of date.
    fn move_note(&mut self) {
        let Some(from) = self.world.components().domain_of(note()) else {
            return;
        };
        let to = match from {
            SemanticDomain::Physics => SemanticDomain::Script,
            _ => SemanticDomain::Physics,
        };
        let moved = self.world.move_component_domain(note(), to);
        moved.expect("declared");
    }

    fn make(&mut self, n: u32) {
        let entity = self.world.spawn(());
        let one = number(entity);
        let mut held = Held {
            zone: self.world.active_zone(),
            ..Held::default()
        };
        for kind in CARGO..=DRIFT {
            if self.rng.below(2) == 0 {
                give(&mut self.world, entity, kind, n);
                held.kinds[kind] = Some(kept_of(kind, n));
            }
        }
        self.model.insert(one, held);
        self.note_all(one);
    }

    /// Gives someone a component, or takes one off, or hangs it from another.
    fn change(&mut self, n: u32) {
        let (Some(one), Some(other)) = (self.anyone(), self.anyone()) else {
            return;
        };
        let kind = self.rng.below(NOTE + 1);
        if kind == NOTE {
            let alone = self.model[&one].parent.is_none();
            let same = self.model[&one].zone == self.model[&other].zone;
            let (child, parent) = (entity_of(one), entity_of(other));
            if alone && same && self.world.set_parent(child, Some(parent)) {
                self.model.get_mut(&one).expect("alive").parent = Some(other);
            }
            return;
        }
        let held = &mut self.model.get_mut(&one).expect("alive").kinds[kind];
        if held.take().is_some() {
            take(&mut self.world, entity_of(one), kind);
            self.written.remove(&(one, kind));
        } else {
            give(&mut self.world, entity_of(one), kind, n);
            *held = Some(kept_of(kind, n));
            self.written.insert((one, kind));
        }
    }

    fn destroy(&mut self) {
        let Some(one) = self.anyone() else { return };
        self.world.despawn_subtree(entity_of(one));
        let world = &self.world;
        self.model.retain(|one, _| world.contains(entity_of(*one)));
        let model = &self.model;
        self.written.retain(|(one, _)| model.contains_key(one));
    }

    fn take_out(&mut self) {
        let Some(zone) = self.any_zone() else { return };
        let detached = self.world.take_zone_out(zone);
        let of_zone = |_: &(u32, u32), held: &mut Held| held.zone == Some(zone);
        let left: Model = self.model.extract_if(.., of_zone).collect();
        self.written.retain(|(one, _)| !left.contains_key(one));
        let generation = self.world.components().generation();
        self.out.push((detached, left, generation));
    }

    #[track_caller]
    fn put_back(&mut self) {
        if self.out.is_empty() {
            return;
        }
        let at = self.rng.below(self.out.len());
        let (detached, left, generation) = self.out.remove(at);
        let current = generation == self.world.components().generation();
        match self.world.put_zone_in(detached) {
            Ok(()) => {
                assert!(current || left.is_empty(), "its components changed");
                self.model.extend(left.clone());
                left.keys().for_each(|one| self.note_all(*one));
            }
            Err(detached) => {
                assert!(!current, "refused");
                self.world
                    .let_sleepers_go(detached.sleepers().number, |_| true);
            }
        }
    }

    fn read_level(&mut self) -> Waiting {
        self.next += 1;
        let level = Level::new(self.next);
        let (load, opens) = level.read_for(&mut self.world, &mut self.rng);
        Waiting { level, load, opens }
    }

    #[track_caller]
    fn land(&mut self, waiting: Waiting) {
        let Waiting {
            level,
            mut load,
            opens,
        } = waiting;
        if !load.is_current(&self.world) {
            // One landed since declared a component: this one adds nothing, and is read again.
            let refused = load.commit(&mut self.world, Identity::Keep);
            assert_eq!(refused.entities, [], "stale");
            load = prepared(&self.world, &level.record, opens);
        }
        let zone = opens.or(self.world.active_zone());
        let applied = load.commit(&mut self.world, Identity::Keep);
        assert_eq!(applied.report.entries, [], "nothing is adapted");
        assert_eq!(applied.entities.len(), level.people.len(), "all land");
        // In the order of the record: an opening knows each within its zone.
        let mut became: BTreeMap<PersistentId, EntityId> = BTreeMap::new();
        for (id, (known, entity)) in level.record.entities.iter().zip(&applied.entities) {
            assert!(opens.is_some() || id == known, "{id:?} lands as {known:?}");
            let has = self.world.persistent_id(*entity);
            assert_eq!(has, Some(*known), "{entity:?}");
            became.insert(*id, *entity);
        }
        let ids: BTreeMap<(u32, u32), PersistentId> = (level.world.iter_entities())
            .map(|one| (number(one), level.world.persistent_id(one).expect("alive")))
            .collect();
        for (id, held) in &level.people {
            let one = number(became[id]);
            let held = Held {
                kinds: held.kinds,
                parent: held.parent.map(|parent| number(became[&ids[&parent]])),
                zone,
            };
            let before = self.model.insert(one, held);
            assert_eq!(before, None, "{one:?} is given twice");
            self.note_all(one);
        }
    }

    /// Runs the observers, which are told of what was written since they ran.
    #[track_caller]
    fn run_observers(&mut self) {
        self.assert_told("as the observers run");
        self.ran = self.world.begin_run();
        self.world.end_run();
        self.written.clear();
        self.exact = true;
        if self.rng.below(2) == 0 {
            // All is seen: a column may forget when each of its rows was written.
            self.world.free_quiet_row_ticks(0);
        }
    }

    #[track_caller]
    fn assert_told(&self, context: &str) {
        fn changed<T: Component>(world: &World, since: Tick) -> Vec<EntityId> {
            let changed = world.query::<(EntityId, Changed<T>)>().since(since);
            changed.map(|(entity, ())| entity).collect()
        }
        let (world, since) = (&self.world, self.ran);
        for kind in 0..KINDS {
            let told = match kind {
                CARGO => changed::<LandedCargo>(world, since),
                LABEL => changed::<LandedLabel>(world, since),
                MARK => changed::<LandedMark>(world, since),
                DRIFT => changed::<LandedDrift>(world, since),
                _ if world.components().vtable(key_of(kind)).is_none() => Vec::new(),
                _ => world.holders_changed_since(key_of(kind), since),
            };
            let mut told = numbers(&told);
            let written = self.written.iter().filter(|(_, of)| *of == kind);
            let written: BTreeSet<_> = written.map(|(one, _)| *one).collect();
            if !self.exact {
                told.retain(|one| written.contains(one));
            }
            assert_eq!(told, written, "{context}: told of kind {kind}");
        }
    }

    /// Forgets every zone taken out.
    fn forget_out(&mut self) {
        self.out.clear();
        self.world.forget_sleepers();
    }
}

fn key_of(kind: usize) -> ComponentKey {
    match kind {
        CARGO => ComponentKey::of::<LandedCargo>(),
        LABEL => ComponentKey::of::<LandedLabel>(),
        MARK => ComponentKey::of::<LandedMark>(),
        DRIFT => ComponentKey::of::<LandedDrift>(),
        NOTE => note(),
        _ => seal(),
    }
}

/// With zones leaving and coming back, dead rows and loads waiting while others land.
#[test]
fn levels_landing_in_any_play_hold_what_they_were_made_with() {
    for seed in 1..=PLAYS {
        let mut play = Play::new(seed);
        let mut pages = PagesSeen::default();
        for turn in 0..TURNS {
            let context = format!("play {seed}, turn {turn}");
            play.turn(turn);
            assert_holds(&play.world, &play.model, &context);
            play.assert_told(&context);
            pages.look(&play.world, &context);
        }
        play.assert_photo_kept();
        maintain(&mut play.world, 40);
        assert_holds(&play.world, &play.model, "maintained at last");
        play.forget_out();
        play.waiting.clear();
        assert_every_index_serves(&mut play.world, "at last");
        drop(play);
        assert_eq!(values_alive(), 0, "play {seed}: a value is lost or left");
    }
}

/// Loads read before a sheet was laid, on it, or before it was wiped land as any other.
#[test]
fn going_back_over_any_landing_takes_it_away() {
    for seed in 1..=PLAYS {
        let mut play = Play::new(seed + PLAYS);
        for turn in 0..TURNS / 3 {
            play.turn(turn);
        }
        play.forget_out();
        let (then, active) = (play.model.clone(), play.world.active_zone());
        let sheet = play.world.lay_sheet();
        let mut pages = PagesSeen::default();
        for round in 0..3 {
            for turn in 0..TURNS / 3 {
                let context = format!("play {seed}, round {round}, turn {turn}");
                play.turn(turn);
                assert_holds(&play.world, &play.model, &context);
                play.assert_told(&context);
                pages.look(&play.world, &context);
            }
            let context = format!("play {seed}, round {round}: gone back");
            wipe(&mut play.world, sheet);
            play.forget_out();
            play.model.clone_from(&then);
            play.written.clear();
            play.exact = false;
            assert_eq!(play.world.active_zone(), active, "{context}");
            assert_holds(&play.world, &play.model, &context);
            pages.look(&play.world, &context);
        }
        drop(play);
        assert_eq!(values_alive(), 0, "play {seed}: a value is lost or left");
    }
}
