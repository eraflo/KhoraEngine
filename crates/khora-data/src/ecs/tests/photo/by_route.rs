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

//! A photo does not move with its world, whichever way the world changes; and the world
//! changes as it would with no photo of it.

use super::*;
use crate::ecs::Changed;

/// Fails unless `change` moves a [`crowd`] as it moves its twin, and nothing of its photo.
#[track_caller]
fn leaves_the_photo(change: impl Fn(&mut World, &Cast)) {
    let ((mut world, cast), (mut twin, _)) = (crowd(), crowd());
    let before = Held::of(&world);
    assert_twins(&world, &twin, "before");

    let photo = world.photo();
    assert_eq!(Held::of(&photo), before, "the photo as it is taken");
    assert_twins(&world, &twin, "once photographed");
    for world in [&mut world, &mut twin] {
        world.end_run();
        change(world, &cast);
    }

    assert_eq!(Held::of(&photo), before, "the photo");
    assert_ne!(Held::of(&world), before, "the world changed");
    assert_twins(&world, &twin, "changed");
    // A photo of it as it became says so, and the first keeps to its own moment.
    let later = world.photo();
    assert_eq!(Held::of(&later), Held::of(&twin), "a later photo");
    drop(world);
    assert_eq!(Held::of(&photo), before, "the photo, its world gone");
}

#[test]
fn a_photo_is_unmoved_by_a_component_written_in_place() {
    leaves_the_photo(|world, cast| {
        world.get_mut::<Position>(cast.entities[2]).expect("held").0 = 92;
        let name = world.get_mut::<NonCopyableComponent>(cast.entities[4]);
        name.expect("held").0.push_str(", renamed");
    });
}

#[test]
fn a_photo_is_unmoved_by_a_query_that_writes() {
    leaves_the_photo(|world, _| {
        for (place, speed) in world.query_mut::<(&mut Position, &Velocity)>() {
            let mut place = place;
            place.0 += 10 + speed.0;
        }
    });
}

/// A term of another domain than the query's own is written through its entity's row there.
#[test]
fn a_photo_is_unmoved_by_a_query_that_writes_over_two_domains() {
    leaves_the_photo(|world, _| {
        for (place, id) in world.query_mut::<(&mut Position, &mut RenderId)>() {
            let (mut place, mut id) = (place, id);
            (place.0, id.0) = (id.0 + 50, place.0 + 70);
        }
    });
}

#[test]
fn a_photo_is_unmoved_by_several_components_written_at_once() {
    leaves_the_photo(|world, cast| {
        let several = [cast.entities[1], cast.entities[6], cast.entities[7]];
        for (n, id) in world
            .get_many_mut::<RenderId, 3>(several)
            .into_iter()
            .enumerate()
        {
            id.expect("held").0 = 100 + n as i32;
        }
    });
}

#[test]
fn a_photo_is_unmoved_by_a_component_set_by_value() {
    leaves_the_photo(|world, cast| {
        assert!(world.set_component(cast.entities[5], Velocity(-5)));
        assert!(world.set_component(cast.entities[3], SoaSpeed { x: 33.0 }));
    });
}

#[test]
fn a_photo_is_unmoved_by_a_script_field_written() {
    leaves_the_photo(|world, cast| {
        let text = ScriptValue::Str("written".to_owned());
        write(world, cast.entities[0], cast.note, "text", text).expect("a text");
        let slot = slot(world, cast.note, "count").expect("a field");
        let mut row = world.row_mut(cast.entities[4], cast.note).expect("held");
        let count = ScriptValue::Int(44);
        row.write_fields(&[(slot, &count)]).expect("a count");
    });
}

#[test]
fn a_photo_is_unmoved_by_a_column_written_whole() {
    leaves_the_photo(|world, cast| {
        let slot = slot(world, cast.note, "count").expect("a field");
        let values: Vec<[ScriptValue; 1]> = (0..6).map(|n| [ScriptValue::Int(600 + n)]).collect();
        let rows = cast.entities.iter().copied().zip(&values);
        let rows = rows.map(|(entity, value)| (entity, value.as_slice()));
        assert_eq!(world.write_column(cast.note, &[slot], rows).written, 6);
    });
}

#[test]
fn a_photo_is_unmoved_by_a_kernel_over_split_columns() {
    leaves_the_photo(|world, _| {
        world.for_each_soa_column_mut::<SoaSpeed>(|column| {
            for row in 0..column.len() {
                let speed = column.get(row).x;
                column.set(
                    row,
                    SoaSpeed {
                        x: speed * 2.0 + 1.0,
                    },
                );
            }
        });
    });
}

#[test]
fn a_photo_is_unmoved_by_a_declared_component_relaid_out() {
    leaves_the_photo(|world, cast| {
        world.relayout(cast.note, relaid_note()).expect("relaid");
        let extra = ScriptValue::Float(8.0);
        write(world, cast.entities[1], cast.note, "extra", extra).expect("a number");
        let text = read(world, cast.entities[1], cast.note, "text");
        assert_eq!(text, Some(ScriptValue::Str("note 1".to_owned())));
    });
}

/// A component that loses its fields becomes a mark on each row, and a mark a column.
#[test]
fn a_photo_is_unmoved_by_a_component_that_becomes_a_marker_or_stops_being_one() {
    leaves_the_photo(|world, cast| {
        world
            .relayout(cast.note, layout(Vec::new()))
            .expect("relaid");
        world
            .relayout(cast.mark, layout(note_fields()))
            .expect("relaid");
    });
}

#[test]
fn a_photo_is_unmoved_by_a_component_moved_to_another_domain() {
    leaves_the_photo(|world, cast| {
        world
            .move_component_domain(cast.note, SemanticDomain::Physics)
            .expect("moved");
        world
            .move_component_domain(cast.mark, SemanticDomain::Spatial)
            .expect("moved");
    });
}

#[test]
fn a_photo_is_unmoved_by_a_component_declared_since() {
    leaves_the_photo(|world, cast| {
        let fields = vec![field("n", FieldKind::Int, ScriptValue::Int(3))];
        let late = declare(world, "Late", SemanticDomain::Script, fields);
        let added = world.add_runtime_component(cast.entities[2], late, &ScriptValue::Unit);
        added.expect("new");
    });
}

#[test]
fn a_photo_is_unmoved_by_spawns_and_despawns() {
    leaves_the_photo(|world, cast| {
        assert!(world.despawn(cast.entities[4]));
        assert!(world.despawn(cast.entities[7]));
        // Of a page the photo holds, then in the slot of one that died.
        world.spawn((Position(20), Velocity(20), RenderId(20)));
        world.spawn((Position(21), RenderTag));
        world.spawn(());
    });
}

#[test]
fn a_photo_is_unmoved_by_components_added_and_removed() {
    leaves_the_photo(|world, cast| {
        let [first, second, last] = [cast.entities[1], cast.entities[2], cast.entities[7]];
        world.remove_component::<Velocity>(first).expect("held");
        world.remove_component::<Position>(second).expect("held");
        world.add_component(last, SoaSpeed { x: 7.5 }).expect("new");
        assert!(world.remove_component_by_key(first, cast.note));
        world
            .add_runtime_component(last, cast.note, &note_of(7))
            .expect("new");
        assert!(world.remove_component_domain::<RenderId>(last).is_some());
    });
}

#[test]
fn a_photo_is_unmoved_by_markers_given_and_taken() {
    leaves_the_photo(|world, cast| {
        world
            .add_component(cast.entities[0], RenderTag)
            .expect("new");
        world
            .remove_component::<RenderTag>(cast.entities[3])
            .expect("held");
        world
            .add_runtime_component(cast.entities[2], cast.mark, &ScriptValue::Unit)
            .expect("new");
        assert!(world.remove_component_by_key(cast.entities[5], cast.mark));
    });
}

#[test]
fn a_photo_taken_among_dead_rows_is_unmoved_by_their_compaction() {
    leaves_the_photo(|world, _| {
        let waiting = world.storage.dirty_pages.len();
        assert!(waiting > 0, "the crowd leaves dead rows");
        compact(world);
    });
}

#[test]
fn a_photo_is_unmoved_by_a_hierarchy_rearranged() {
    leaves_the_photo(|world, cast| {
        let entity = |n: usize| cast.entities[n];
        assert!(world.set_parent(entity(1), Some(entity(5))));
        assert!(world.set_parent(entity(2), None));
        assert!(world.set_parent(entity(6), Some(entity(3))));
        assert_eq!(world.despawn_subtree(entity(3)), 2);
    });
}

/// Every value a query lends is held at once while the columns part, then written.
#[test]
fn a_photo_is_unmoved_by_values_lent_together_then_written() {
    leaves_the_photo(|world, _| {
        type Lent<'a> = (
            &'a mut Position,
            &'a RenderId,
            Option<&'a mut Velocity>,
            Option<&'a mut NonCopyableComponent>,
        );
        let mut lent: Vec<_> = world.query_mut::<Lent<'_>>().collect();
        assert_eq!(lent.len(), 8);
        for (place, id, speed, name) in &mut lent {
            place.0 += 100 + id.0;
            if let Some(speed) = speed {
                speed.0 += 200 + id.0;
            }
            if let Some(name) = name {
                name.0.push_str(", lent");
            }
        }
        for (place, id, speed, name) in &lent {
            assert_eq!((place.0, id.0), (100 + 2 * id.0, id.0));
            assert_eq!(speed.as_ref().map(|speed| speed.0), Some(200 + 2 * id.0));
            assert!(name.as_ref().is_none_or(|name| name.0.ends_with(", lent")));
        }
    });
}

/// The rows changed since a tick are lent and written where the photo keeps the former.
#[test]
fn a_photo_is_unmoved_by_the_changed_rows_a_query_writes() {
    leaves_the_photo(|world, cast| {
        let since = world.current_tick();
        world.end_run();
        world.get_mut::<Position>(cast.entities[3]).expect("held").0 = 30;
        let changed = world.query_mut::<(&mut Velocity, Changed<Position>)>();
        let mut changed: Vec<_> = changed.since(since).collect();
        assert_eq!(changed.len(), 1, "one place moved");
        changed[0].0 .0 = 300;
    });
}

/// Ids held back before the photo and after it come to life in the world alone.
#[test]
fn a_photo_is_unmoved_by_ids_held_back_that_come_to_life() {
    leaves_the_photo(|world, cast| {
        world.despawn(cast.entities[7]);
        let hold = world.hold_freed();
        let ids = [hold.reserve(), hold.reserve()];
        let photo = world.photo();
        for id in ids {
            assert!(world.commit_held(&hold, &[id]));
            world.add_component(id, Position(70)).expect("new");
            assert!(!photo.contains(id));
        }
        drop(hold);
        world.release_unspent();
        assert_eq!(photo.entity_count(), 7);
        assert_eq!(photo.query::<&Position>().count(), 7);
    });
}

/// What is read of a photo feeds no layout choice of the world's.
#[test]
fn a_photo_counts_its_own_reads() {
    let (mut world, _) = crowd();
    let photo = world.photo();
    let place = std::any::TypeId::of::<Position>();
    let before = world.component_access_stats(place);
    assert_eq!(photo.query::<&Position>().count(), 8);
    assert_eq!(world.component_access_stats(place), before);
}
