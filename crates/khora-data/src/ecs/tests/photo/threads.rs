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

//! A photo is read on any thread, while its world goes on on its own.

use std::sync::{Arc, Barrier};

use super::*;
use crate::ecs::WorldPhoto;

/// Asserts at compile time that a `T` goes to, and is read from, any thread.
fn assert_goes_to_any_thread<T: Send + Sync>() {}

#[test]
fn a_photo_goes_to_any_thread() {
    assert_goes_to_any_thread::<WorldPhoto>();
    let (mut world, _) = crowd();
    let held = Held::of(&world);
    let photo = world.photo();
    drop(world);
    let read = std::thread::scope(|scope| scope.spawn(move || Held::of(&photo)).join());
    assert_eq!(read.expect("read"), held);
}

/// Three readers read one photo over and over while the world writes, moves and removes
/// every row the photo shares, then lets go of its own hold of it.
#[test]
fn a_photo_is_read_on_another_thread_while_the_world_goes_on() {
    let (mut world, cast) = crowd();
    let (mut twin, _) = crowd();
    let held = Held::of(&world);
    assert_eq!(Held::of(&twin), held);
    let photo = Arc::new(world.photo());
    let start = Barrier::new(4);

    std::thread::scope(|scope| {
        for reader in 0..3 {
            let (photo, held, start) = (Arc::clone(&photo), &held, &start);
            scope.spawn(move || {
                start.wait();
                for read in 0..25 {
                    assert_eq!(&Held::of(&photo), held, "reader {reader}, read {read}");
                }
            });
        }
        start.wait();
        go_on(&mut world, &cast);
        // The readers' own holds outlive this one.
        drop(photo);
        go_on(&mut world, &cast);
    });

    go_on(&mut twin, &cast);
    go_on(&mut twin, &cast);
    assert_twins(&world, &twin, "played beside three readers");
}

/// Writes, moves and removes rows of every page of a [`crowd`].
fn go_on(world: &mut World, cast: &Cast) {
    for n in 0..60 {
        for (place, id) in world.query_mut::<(&mut Position, &mut RenderId)>() {
            let (mut place, mut id) = (place, id);
            (place.0, id.0) = (place.0 + n, id.0 - n);
        }
        let entity = cast.entities[n as usize % 4];
        if world.remove_component::<Velocity>(entity).is_err() {
            world.add_component(entity, Velocity(n)).expect("not held");
        }
        let count = ScriptValue::Int(n.into());
        write(world, cast.entities[0], cast.note, "count", count).expect("a count");
        let made = world.spawn((Position(n), RenderId(n), RenderTag));
        if n % 3 == 0 {
            assert!(world.despawn(made));
        }
        world.run_compaction(1);
        world.end_run();
    }
}
