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

//! A zone taken out, read as a world of its own on another thread.

use super::*;
use crate::scene::{capture_world, SceneRecord};

/// Each entity of `record` in its order, with its components by name.
pub(super) fn recorded(record: &SceneRecord) -> Vec<(PersistentId, BTreeMap<String, String>)> {
    let mut held: HashMap<PersistentId, BTreeMap<String, String>> = HashMap::new();
    for page in &record.pages {
        for (row, entity) in page.rows.iter().enumerate() {
            for (name, column) in page.components.iter().zip(&page.columns) {
                let value = format!("{:?}", column[row]);
                let twice = held.entry(*entity).or_default().insert(name.clone(), value);
                assert_eq!(twice, None, "{entity:?} holds two `{name}`");
            }
        }
    }
    let entities = record.entities.iter();
    entities
        .map(|entity| (*entity, held.remove(entity).unwrap_or_default()))
        .collect()
}

/// Makes a street of `zone`: four houses, each with a door that has a handle, and a sign
/// that holds a declared component alone.
fn street(world: &mut World, cast: &Cast, zone: Option<ZoneId>) {
    world.set_active_zone(zone);
    for n in 0..4 {
        let part = |world: &mut World, name: &str| {
            let place = Transform::identity();
            let part = world.spawn((place, Name::new(format!("{name} {n}"))));
            world.mark_authored(part).expect("alive");
            part
        };
        let [house, door, handle] = ["house", "door", "handle"].map(|name| part(world, name));
        assert!(world.set_parent(handle, Some(door)));
        assert!(world.set_parent(door, Some(house)));
        let noted = world.add_runtime_component(door, cast.note, &note_of(n));
        noted.expect("new");
        let sign = world.spawn(());
        let marked = world.add_runtime_component(sign, cast.mark, &ScriptValue::Unit);
        marked.expect("new");
    }
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "a detached zone is read on another thread"
)]
fn a_detached_zone_reads_as_a_world() {
    for rows in LAYOUTS {
        let (mut world, cast) = empty_world();
        world.set_zone_layout(rows);
        street(&mut world, &cast, Some(zone(1)));
        // Taken while the world holds no one else.
        let expected = capture_world(&world).expect("captured");
        let expected = recorded(&expected);
        assert_eq!(expected.len(), 16);
        street(&mut world, &cast, None);
        street(&mut world, &cast, Some(zone(2)));
        maintain(&mut world, 2);
        let seen = Seen::of(&world).of_zone(zone(1));

        let out = world.take_zone_out(zone(1));
        let alone = out.to_world();
        let reader = std::thread::spawn(move || {
            let captured = capture_world(&alone).expect("captured");
            (recorded(&captured), Seen::of(&alone))
        });
        // The world goes on meanwhile.
        for mut place in world.query_mut::<&mut Transform>() {
            place.translation.x += 1.0;
        }
        street(&mut world, &cast, Some(zone(1)));

        let (captured, alone) = reader.join().expect("read");
        assert_eq!(captured, expected, "{rows} rows");
        assert_eq!(alone, seen, "{rows} rows: under the same ids");
    }
}

/// The photo shares the zone's columns: neither the return nor a write after it shows there.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "a detached zone is read on another thread"
)]
fn a_zone_read_as_a_world_is_put_in_as_it_was() {
    for rows in LAYOUTS {
        let Town {
            mut world, first, ..
        } = town(rows);
        let before = Seen::of(&world);
        let out = world.take_zone_out(zone(1));
        let alone = out.to_world();
        let reader = std::thread::spawn(move || {
            let seen = Seen::of(&alone);
            (alone, seen)
        });
        let (alone, read) = reader.join().expect("read");
        assert_eq!(read, before.clone().of_zone(zone(1)), "{rows} rows");

        put_in(&mut world, out);
        assert_eq!(Seen::of(&world), before, "{rows} rows: put back");
        assert_eq!(Seen::of(&alone), read, "{rows} rows: once put back");

        for entity in &first[..10] {
            world.get_mut::<Position>(*entity).expect("held").0 += 100;
        }
        for mut render in world.query_mut::<&mut RenderId>() {
            render.0 += 100;
        }
        world.remove_component::<Velocity>(first[5]).expect("held");
        assert!(world.despawn(first[6]));
        assert!(world.move_to_zone(first[0], Some(zone(2))));
        maintain(&mut world, 2);
        let written = world.get::<Position>(first[0]);
        assert_eq!(written, Some(&Position(100)), "{rows} rows");
        assert_eq!(Seen::of(&alone), read, "{rows} rows: written since");
    }
}
