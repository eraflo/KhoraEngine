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
//! Levels and stamps made at random: imprints in imprints, edited, moved and written by hand.

use super::*;
use crate::scene::{apply, detach_imprint, Identity};
use crate::tests::rng::Rng;

/// Declares the script's component in `world`, its `fields` all `int`s, unless a stamp did.
fn declare_ints(world: &mut World, fields: &[&'static str]) {
    if world.components().key_named(GUARD).is_none() {
        let fields = fields
            .iter()
            .map(|name| (*name, FieldKind::Int, ScriptValue::Int(3)));
        declare(world, fields);
    }
}

/// What a random level is made from: a generator, and the stamps made so far.
pub(super) struct Maker {
    rng: Rng,
    pub(super) shelf: Shelf,
    pub(super) stamps: Vec<AssetUUID>,
    /// The number of the next entity a level gets.
    next: u64,
}

impl Maker {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            shelf: Shelf::default(),
            stamps: Vec::new(),
            next: 1,
        }
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Makes `count` stamps, each of which may hold those before it.
    pub(super) fn make_stamps(&mut self, count: usize) {
        for _ in 0..count {
            let seed = self.rng.below(usize::MAX) as u64;
            let stamp = AssetUUID::from_bytes(u128::from(seed).to_be_bytes());
            let record = self.level(true);
            self.shelf.write(stamp, record);
            self.stamps.push(stamp);
        }
    }

    /// A level of entities and imprints, all under its first entity when it is a stamp.
    pub(super) fn level(&mut self, is_stamp: bool) -> SceneRecord {
        let mut record = SceneRecord::default();
        for _ in 0..self.rng.below(4) {
            let Some(stamp) = self.any_stamp() else { break };
            let root = id(self.number());
            link(&mut record, root, stamp);
        }
        self.edited(&record, is_stamp)
    }

    /// `level` opened, some of it changed, and saved again.
    fn edited(&mut self, level: &SceneRecord, is_stamp: bool) -> SceneRecord {
        let laid = expand(level, &self.shelf).expect("the imprints are laid");
        let mut world = World::new();
        // A level and the stamps it links to may be saved under two versions of the script.
        let fields = [&["plate", "wear"][..], &["plate"], &["wear", "plate"]];
        if self.rng.below(2) == 0 {
            declare_ints(&mut world, fields[self.rng.below(3)]);
        }
        apply(&mut world, &laid, Identity::Keep).expect("the imprints load");
        declare_ints(&mut world, fields[self.rng.below(3)]);

        let mut entities: Vec<EntityId> =
            laid.entities.iter().map(|id| known(&world, *id)).collect();
        for _ in 0..=self.rng.below(3) {
            let n = self.number();
            entities.push(place(&mut world, n, Name::new(format!("own {n}"))));
        }
        // The root of a stamp may be an imprint of another.
        let first = entities[self.rng.below(entities.len())];
        let first = if is_stamp {
            top_of(&world, first)
        } else {
            first
        };
        for _ in 0..self.rng.below(10) {
            self.edit(&mut world, &mut entities, first);
        }
        if is_stamp {
            for entity in entities.iter().filter(|it| **it != first) {
                if world.get::<crate::ecs::Parent>(*entity).is_none() {
                    assert!(world.set_parent(*entity, Some(first)));
                }
            }
        }
        let captured = match is_stamp {
            true => capture_subtree(&world, first),
            false => capture_world(&world),
        };
        let record = collapse(&captured.expect("the level captures"), &self.shelf);
        let record = record.expect("the level collapses");
        match self.rng.below(3) {
            0 => self.written_by_an_older_build(&record),
            _ => record,
        }
    }

    fn any_stamp(&mut self) -> Option<AssetUUID> {
        let count = self.stamps.len();
        (count > 0).then(|| self.stamps[self.rng.below(count)])
    }

    /// Changes one thing of `world`, `kept` being never moved nor erased.
    fn edit(&mut self, world: &mut World, entities: &mut Vec<EntityId>, kept: EntityId) {
        let one = entities[self.rng.below(entities.len())];
        let other = entities[self.rng.below(entities.len())];
        let third = entities[self.rng.below(entities.len())];
        let n = self.number();
        match self.rng.below(9) {
            0 => {
                let name = Name::new(format!("renamed {n}"));
                assert!(
                    world.set_component(one, name.clone())
                        || world.add_component(one, name).is_ok()
                );
            }
            1 | 2 => {
                let links = self.links(one, other, third, n);
                assert!(
                    world.set_component(one, links.clone())
                        || world.add_component(one, links).is_ok()
                );
            }
            3 if one != kept => {
                // Refused where it would close a loop.
                let _ = world.set_parent(one, Some(other));
            }
            4 if one != kept => {
                assert!(world.set_parent(one, None));
            }
            5 if one != kept => {
                world.despawn_subtree(one);
                entities.retain(|it| world.contains(*it));
            }
            6 => {
                let _ = world.remove_component::<LaidLinks>(one);
            }
            7 => {
                detach_imprint(world, one);
            }
            _ => {
                // Refused where it holds one.
                let _ = guard(world, one, vec![("plate", ScriptValue::Int(n as i64))]);
            }
        }
    }

    fn links(&mut self, a: EntityId, b: EntityId, c: EntityId, n: u64) -> LaidLinks {
        LaidLinks {
            friend: n.is_multiple_of(2).then_some(a),
            crew: vec![b, a],
            trust: [(
                c,
                LaidTrust {
                    level: n as i32,
                    for_whom: b,
                },
            )]
            .into(),
            posts: [("gate".to_owned(), a), ("tower".to_owned(), c)].into(),
            look: match self.rng.below(4) {
                0 => LaidLook::Calm,
                1 => LaidLook::Watching(c),
                2 => LaidLook::Between(a, c),
                _ => LaidLook::Guarding { post: b, hours: 2 },
            },
            title: format!("links {n}"),
            weight: n as f32,
        }
    }

    /// `record` with its structs written as maps, some values under former names, missing or unknown.
    fn written_by_an_older_build(&mut self, record: &SceneRecord) -> SceneRecord {
        let mut record = with_maps(record);
        for page in &mut record.pages {
            for fields in links_in(page) {
                match self.rng.below(4) {
                    0 => name_mut(fields, "title", "label"),
                    1 => fields.retain(|(name, _)| *name != Record::Str("weight".to_owned())),
                    2 => fields.push((Record::Str("gone".to_owned()), Record::Bool(true))),
                    _ => {}
                }
            }
        }
        record
    }
}

/// The entity `world` knows by `id`.
fn known(world: &World, id: PersistentId) -> EntityId {
    world.entity_with_id(id).expect("it was laid")
}

/// What `entity` hangs from in the end.
fn top_of(world: &World, entity: EntityId) -> EntityId {
    let above = world
        .get::<crate::ecs::Parent>(entity)
        .map(|parent| parent.0);
    above.map_or(entity, |above| top_of(world, above))
}
