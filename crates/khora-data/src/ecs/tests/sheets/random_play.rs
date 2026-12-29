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
//! A random play over a sheet, wiped: the world is what it was, its observers can tell what
//! moved, and what is played next goes as in a world that never had the sheet.

use super::*;
use crate::ecs::{Changed, Tick};

/// How many plays are tried, and how many turns each lasts before, on and after the sheet.
const PLAYS: u64 = 16;
const BEFORE: i32 = 40;
const ON_IT: i32 = 50;
const AFTER: i32 = 60;
/// How many times the sheet is played over and wiped.
const ROUNDS: i32 = 3;

/// Returns a [`crowd`] played [`BEFORE`] turns of `seed`, each entity having its identity.
fn played(seed: u64) -> (World, Cast) {
    let (mut world, cast) = crowd();
    let mut rng = Rng::new(seed);
    for turn in 0..BEFORE {
        play(&mut world, &cast, &mut rng, turn);
    }
    Held::of(&world);
    (world, cast)
}

/// Gives `world`'s `Note` the fields and the domain it has in `other`.
fn declare_alike(world: &mut World, other: &World, note: ComponentKey) {
    let today = other.components().vtable(note).expect("declared");
    let former = world.components().vtable(note).expect("declared");
    let fields = |layout: Option<&_>| format!("{layout:?}");
    let layout = today.columns.packed();
    if fields(layout) != fields(former.columns.packed()) {
        let layout = layout.expect("a declared component").clone();
        world.relayout(note, layout).expect("relaid");
    }
    let moved = world.move_component_domain(note, today.domain);
    moved.expect("moved, or there already");
}

/// Takes ids from `world` as a load or a script does, some brought to life, the others
/// given back; returns those it was given.
fn reserve(world: &mut World, rng: &mut Rng) -> Vec<EntityId> {
    match rng.below(5) {
        0 => {
            let reserver = world.reserver();
            let ids = vec![reserver.reserve(), reserver.reserve()];
            assert!(world.spawn_at(ids[0], (Position(-1), RenderId(-1))));
            world.release_unspent();
            ids
        }
        1 | 2 => {
            let hold = match rng.below(2) {
                0 => world.hold_freed(),
                _ => world.hold_reservations(),
            };
            let ids = vec![hold.reserve(), hold.reserve(), hold.reserve()];
            assert!(world.commit_held(&hold, &[ids[1]]));
            world.add_component(ids[1], Position(-2)).expect("new");
            ids
        }
        3 => {
            world.ready_reservations(3);
            let id = world.reserve_entity();
            assert!(world.spawn_reserved(id));
            vec![id]
        }
        _ => {
            let id = world.reserve_entity();
            world.release_reserved(id);
            vec![id]
        }
    }
}

/// The rows of each state a page was seen in, by its slot, its order and how many rows.
///
/// Whoever kept them for a page state must find them as they were.
#[derive(Default)]
pub(in crate::ecs::tests) struct PagesSeen(HashMap<(usize, u64, usize), Rows>);

impl PagesSeen {
    #[track_caller]
    pub(in crate::ecs::tests) fn look(&mut self, world: &World, context: &str) {
        for (slot, page) in world.storage.pages.iter().enumerate() {
            let state = (slot, page.order(), page.entities.len());
            let rows = (page.domain, page.keys.clone(), page.entities.clone());
            let seen = self.0.entry(state).or_insert_with(|| rows.clone());
            assert_eq!(*seen, rows, "{context}: page state {state:?} seen before");
        }
    }
}

/// What each entity of a world holds, by component name.
type Values = HashMap<EntityId, BTreeMap<String, String>>;

fn values_of(world: &World) -> Values {
    let entities = world.iter_entities();
    entities
        .map(|entity| (entity, components_of(world, entity)))
        .collect()
}

/// Every `(entity, component)` an observer that last ran at `since` is told of.
pub(in crate::ecs::tests) fn told(world: &World, since: Tick) -> HashSet<(EntityId, String)> {
    fn add<T: Component>(world: &World, since: Tick, told: &mut HashSet<(EntityId, String)>) {
        let changed = world.query::<(EntityId, Changed<T>)>().since(since);
        told.extend(changed.map(|(entity, ())| (entity, std::any::type_name::<T>().to_owned())));
    }
    let mut told = HashSet::new();
    add::<Position>(world, since, &mut told);
    add::<Velocity>(world, since, &mut told);
    add::<NonCopyableComponent>(world, since, &mut told);
    add::<SoaSpeed>(world, since, &mut told);
    add::<RenderId>(world, since, &mut told);
    add::<RenderTag>(world, since, &mut told);
    add::<Parent>(world, since, &mut told);
    add::<Children>(world, since, &mut told);
    for vtable in world.components().iter() {
        if vtable.columns.packed().is_some() {
            let holders = world.holders_changed_since(vtable.key, since);
            told.extend(holders.into_iter().map(|id| (id, vtable.name.to_string())));
        }
    }
    told
}

/// The domain of the component named `name`, a type's name or a declared one.
fn domain_named(world: &World, name: &str) -> SemanticDomain {
    if let Some(key) = world.components().key_named(name) {
        return world.components().domain_of(key).expect("registered");
    }
    let render = [
        std::any::type_name::<RenderId>(),
        std::any::type_name::<RenderTag>(),
    ];
    if render.contains(&name) {
        SemanticDomain::Render
    } else {
        SemanticDomain::Spatial
    }
}

/// Fails unless each value that differs after `change` is told as changed to who ran
/// before it, and its domain's epoch moved.
#[track_caller]
pub(in crate::ecs::tests) fn assert_told(
    world: &mut World,
    context: &str,
    change: impl FnOnce(&mut World),
) {
    let before = values_of(world);
    let since = world.begin_run();
    world.end_run();
    let epochs = SemanticDomain::ALL.map(|domain| world.domain_epoch(domain));

    change(world);

    let moved = |name: &str| {
        let domain = domain_named(world, name);
        world.domain_epoch(domain) > epochs[domain.index()]
    };
    let after = values_of(world);
    let told = told(world, since);
    for (entity, held) in &after {
        let former = before.get(entity);
        for (name, value) in held {
            if former.and_then(|former| former.get(name)) != Some(value) {
                let seen = told.contains(&(*entity, name.clone()));
                assert!(seen, "{context}: `{name}` of {entity:?} changed unseen");
                assert!(moved(name), "{context}: `{name}`'s domain is said unmoved");
            }
        }
    }
    for (entity, former) in &before {
        let held = after.get(entity);
        for name in former.keys() {
            if !held.is_some_and(|held| held.contains_key(name)) {
                assert!(moved(name), "{context}: `{name}` left {entity:?} unseen");
            }
        }
    }
}

/// Fails unless `world` is what `expected`, played alike without a sheet and declared
/// alike since, is.
#[track_caller]
fn assert_as_expected(world: &World, expected: &World, context: &str) {
    let (held, then) = (Held::of(world), Held::of(expected));
    assert_eq!(held.entities, then.entities, "{context}: the entities");
    assert_eq!(held.components, then.components, "{context}: the values");
    assert_eq!(held.queried, then.queried, "{context}: a query");
    assert_eq!(held.tagged, then.tagged, "{context}: a marker's query");
    assert_eq!(held.declared, then.declared, "{context}: what is declared");
    // By signature: a domain gained since has its pages in other slots.
    let by_signature = |held: &Held| {
        let mut rows: Vec<Rows> = filled(held).into_iter().cloned().collect();
        rows.sort_by_key(|(domain, keys, _)| (domain.index(), keys.clone()));
        rows
    };
    assert_eq!(by_signature(&held), by_signature(&then), "{context}: rows");
}

#[test]
fn a_photo_put_back_is_the_world_it_was() {
    for seed in 1..=PLAYS {
        let (mut world, cast) = played(seed);
        let then = Held::of(&world);
        let at_lay: HashMap<u32, EntityId> = (then.entities.iter())
            .map(|(entity, _)| (entity.index, *entity))
            .collect();
        let sheet = world.lay_sheet();
        let (mut rng, mut ids) = (Rng::new(seed + PLAYS), Rng::new(seed + 2 * PLAYS));
        let (mut gone, mut pages) = (HashSet::new(), PagesSeen::default());
        let mut turn = BEFORE;

        for round in 0..ROUNDS {
            let mut made: HashSet<EntityId> = HashSet::new();
            for _ in 0..ON_IT {
                let context = format!("play {seed}, round {round}, turn {turn}");
                play(&mut world, &cast, &mut rng, turn);
                let mut given = Vec::new();
                if ids.below(6) == 0 {
                    given = reserve(&mut world, &mut ids);
                }
                let live: Vec<EntityId> = world.iter_entities().collect();
                for entity in live.iter().chain(&given) {
                    assert!(!gone.contains(entity), "{context}: {entity:?} came back");
                    let photographed = at_lay.get(&entity.index).unwrap_or(entity);
                    assert_eq!(entity, photographed, "{context}: a photo's index is given");
                }
                made.extend(live.iter().filter(|id| !at_lay.contains_key(&id.index)));
                pages.look(&world, &context);
                turn += 1;
            }

            let context = format!("play {seed}, round {round}, wiped");
            assert_told(&mut world, &context, |world| {
                wipe(world, sheet);
            });
            let mut expected = played(seed).0;
            declare_alike(&mut expected, &world, cast.note);
            assert_as_expected(&world, &expected, &context);
            pages.look(&world, &context);
            assert_eq!(Held::of(last_laid(&world).1), then, "{context}: the photo");
            gone.extend(made);
        }

        let mut twin = played(seed).0;
        declare_alike(&mut twin, &world, cast.note);
        let mut alike = Alike::new(world, twin);
        let [mut ours, mut its] = [Rng::new(seed), Rng::new(seed)];
        for _ in 0..AFTER {
            alike.play(&cast, &mut ours, &mut its, turn);
            if turn % 8 == 0 {
                alike.assert_same_values(&format!("play {seed}, turn {turn}, gone on"));
            }
            let mut live = alike.world.iter_entities();
            assert!(live.all(|id| !gone.contains(&id)), "turn {turn}: an id");
            turn += 1;
        }
        alike.assert_same_values(&format!("play {seed}, over"));
    }
}
