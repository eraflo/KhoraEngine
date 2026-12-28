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

//! Photos taken along a random play each keep to their own moment, and the world is what
//! the same play makes of one never photographed.

use super::*;
use crate::ecs::WorldPhoto;
use crate::tests::rng::Rng;

/// How many plays are tried, and how many turns each lasts.
const PLAYS: u64 = 40;
const TURNS: usize = 120;

/// Takes `C` off `entity` if it holds one, gives it `value` otherwise.
fn toggle<C: Component>(world: &mut World, entity: EntityId, value: C) {
    if world.remove_component::<C>(entity).is_err() {
        world.add_component(entity, value).expect("not held");
    }
}

/// Changes `Note` as a script's reload does: its layout, or its domain.
fn redeclare(world: &mut World, note: ComponentKey, rng: &mut Rng) {
    if rng.below(2) == 0 {
        let relaid = slot(world, note, "extra").is_some();
        let next = if relaid {
            layout(note_fields())
        } else {
            relaid_note()
        };
        world.relayout(note, next).expect("relaid");
    } else {
        let next = match world.components().domain_of(note) {
            Some(SemanticDomain::Script) => SemanticDomain::Physics,
            _ => SemanticDomain::Script,
        };
        world.move_component_domain(note, next).expect("moved");
    }
}

/// Writes the numbers of the [`Note`](note_fields) of one entity, or of all in one pass.
fn write_notes(world: &mut World, note: ComponentKey, entity: EntityId, n: i32) {
    if world.row(entity, note).is_some() {
        write(world, entity, note, "count", ScriptValue::Int(n.into())).expect("a count");
        return;
    }
    let slot = slot(world, note, "count").expect("a field");
    let values = [ScriptValue::Int(n.into())];
    let holders = world.holders(note).into_iter();
    let rows = holders.map(|holder| (holder, values.as_slice()));
    world.write_column(note, &[slot], rows);
}

/// Plays turn `n` on `world`: one change, picked by `rng` among every way there is.
pub(in crate::ecs::tests) fn play(world: &mut World, cast: &Cast, rng: &mut Rng, n: i32) {
    let live: Vec<EntityId> = world.iter_entities().collect();
    play_among(world, cast, &live, rng, n);
}

/// Plays turn `n` as [`play`] does, picking who it changes in `live`, every entity of `world`.
pub(in crate::ecs::tests) fn play_among(
    world: &mut World,
    cast: &Cast,
    live: &[EntityId],
    rng: &mut Rng,
    n: i32,
) {
    if live.is_empty() {
        world.spawn((Position(n), Velocity(n), RenderId(n)));
        return;
    }
    let entity = live[rng.below(live.len())];
    let other = live[rng.below(live.len())];
    match rng.below(24) {
        0 | 1 => {
            world.spawn((Position(n), Velocity(n), RenderId(n)));
        }
        2 => {
            world.spawn((Position(n), RenderTag, NonCopyableComponent(format!("{n}"))));
        }
        3 => {
            world.despawn(entity);
        }
        4 => {
            world.despawn_subtree(entity);
        }
        5 => {
            if let Some(mut place) = world.get_mut::<Position>(entity) {
                place.0 = n;
            }
        }
        6 => {
            for mut place in world.query_mut::<&mut Position>() {
                place.0 += 1;
            }
        }
        7 => {
            let both = world.get_many_mut::<RenderId, 2>([entity, other]);
            for mut id in both.into_iter().flatten() {
                id.0 = -n;
            }
        }
        8 => {
            world.set_component(entity, SoaSpeed { x: n as f32 });
            world.set_component(other, Velocity(n));
        }
        9 => world.for_each_soa_column_mut::<SoaSpeed>(|column| {
            for row in 0..column.len() {
                let speed = column.get(row).x;
                column.set(row, SoaSpeed { x: speed + 1.0 });
            }
        }),
        10 => toggle(world, entity, Position(n)),
        11 => toggle(world, entity, Velocity(n)),
        12 => toggle(world, entity, SoaSpeed { x: n as f32 }),
        13 => toggle(world, entity, NonCopyableComponent(format!("text {n}"))),
        14 => toggle(world, entity, RenderId(n)),
        15 => toggle(world, entity, RenderTag),
        16 => {
            if !world.remove_component_by_key(entity, cast.mark) {
                let marked = world.add_runtime_component(entity, cast.mark, &ScriptValue::Unit);
                marked.expect("not held");
            }
        }
        17 => {
            if !world.remove_component_by_key(entity, cast.note) {
                let noted = world.add_runtime_component(entity, cast.note, &note_of(n));
                noted.expect("not held");
            }
        }
        18 => write_notes(world, cast.note, entity, n),
        19 => redeclare(world, cast.note, rng),
        20 => {
            world.set_parent(entity, (entity != other).then_some(other));
        }
        21 => {
            let _ = world.remove_component_domain::<RenderId>(entity);
            world.set_persistent_id(other, PersistentId::authored(1000 + n as u64));
        }
        22 => {
            world.run_compaction(1);
        }
        _ => world.end_run(),
    }
}

/// A photo taken along the play, and what the world held then.
struct Taken {
    at: i32,
    photo: WorldPhoto,
    held: Held,
}

#[track_caller]
fn assert_unmoved(taken: &[Taken], context: &str) {
    for one in taken {
        let held = Held::of(&one.photo);
        assert_eq!(held, one.held, "{context}: the photo of turn {}", one.at);
    }
}

#[test]
fn every_photo_of_a_random_play_holds_its_own_moment() {
    for seed in 1..=PLAYS {
        let ((mut world, cast), (mut twin, _)) = (crowd(), crowd());
        let [mut ours, mut its] = [Rng::new(seed), Rng::new(seed)];
        let mut when = Rng::new(seed + PLAYS);
        let mut taken: Vec<Taken> = Vec::new();

        for turn in 0..TURNS as i32 {
            let context = format!("play {seed}, turn {turn}");
            if when.below(10) == 0 {
                // Read in both, so both give their identities in one order.
                let held = Held::of(&world);
                assert_eq!(held, Held::of(&twin), "{context}: against its twin");
                let photo = world.photo();
                taken.push(Taken {
                    at: turn,
                    photo,
                    held,
                });
            }
            if taken.len() > 3 || (!taken.is_empty() && when.below(15) == 0) {
                taken.remove(when.below(taken.len()));
            }
            play(&mut world, &cast, &mut ours, turn);
            play(&mut twin, &cast, &mut its, turn);
            if turn % 8 == 0 {
                assert_twins(&world, &twin, &context);
                assert_unmoved(&taken, &context);
            }
        }

        assert_twins(&world, &twin, &format!("play {seed}, over"));
        drop(world);
        assert_unmoved(&taken, &format!("play {seed}, its world gone"));
    }
}
