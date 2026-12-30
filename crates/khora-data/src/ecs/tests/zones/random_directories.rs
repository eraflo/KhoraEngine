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

//! Who everyone is, over random turns of a world: each directory taken says it as it was, and
//! keeps saying it, whatever becomes of the world since.

use super::*;
use crate::ecs::EntityDirectory;
use crate::tests::rng::Rng;

/// Enough of each place for the entities to go past one block of a thousand indices.
const EACH: usize = 500;

/// The entities alive or asleep, each by the identity it has.
type Known = HashMap<EntityId, PersistentId>;

/// What a world should say of its entities.
#[derive(Clone, Default)]
struct Expected {
    known: Known,
    /// Those asleep, by the taking out they left in.
    asleep: HashMap<EntityId, usize>,
}

impl Expected {
    /// Takes away the entities of `gone` still asleep since taking `number`; returns them.
    fn wake(&mut self, gone: &[EntityId], number: usize) -> Vec<EntityId> {
        let mut woken = gone.to_vec();
        woken.retain(|one| self.asleep.get(one) == Some(&number));
        for one in &woken {
            self.asleep.remove(one);
        }
        woken
    }

    fn forget(&mut self, dead: &[EntityId]) {
        for one in dead {
            self.known.remove(one);
        }
    }
}

/// A world, what it should say, and what was taken out of it.
struct Play {
    rng: Rng,
    world: World,
    expected: Expected,
    out: Vec<(DetachedZone, usize)>,
    /// What was expected as each checkpoint was laid.
    laid: Vec<Expected>,
    takings: usize,
}

impl Play {
    fn new(seed: u64) -> Self {
        let mut play = Self {
            rng: Rng::new(seed),
            world: World::new(),
            expected: Expected::default(),
            out: Vec::new(),
            laid: Vec::new(),
            takings: 0,
        };
        for place in 0..3 {
            play.spawn(place, EACH);
        }
        play
    }

    fn spawn(&mut self, place: usize, count: usize) {
        let of = [None, Some(zone(1)), Some(zone(2))][place];
        self.world.set_active_zone(of);
        for _ in 0..count {
            self.world.spawn(());
        }
        self.world.set_active_zone(None);
    }

    fn take_out(&mut self) {
        let gone = self.world.take_zone_out(zone(1 + self.rng.below(2) as u64));
        self.takings += 1;
        for (entity, id) in gone.entities() {
            self.expected.known.insert(entity, id);
            self.expected.asleep.insert(entity, self.takings);
        }
        self.out.push((gone, self.takings));
    }

    /// Puts a zone out back in, forgets it, or lets go of it.
    fn end_one_out(&mut self) {
        if self.out.is_empty() {
            return;
        }
        let one = self.rng.below(self.out.len());
        let (gone, number) = self.out.swap_remove(one);
        let of_it: Vec<EntityId> = gone.entities().map(|(entity, _)| entity).collect();
        match self.rng.below(4) {
            0 => drop(gone),
            1 => {
                self.world.forget_zone(gone);
                let dead = self.expected.wake(&of_it, number);
                self.expected.forget(&dead);
            }
            _ => match self.world.put_zone_in(gone) {
                Ok(()) => assert_eq!(self.expected.wake(&of_it, number), of_it),
                Err(refused) => self.out.push((refused, number)),
            },
        }
    }

    fn turn(&mut self) {
        match self.rng.below(9) {
            0 | 1 => {
                let (place, count) = (self.rng.below(3), self.rng.below(60));
                self.spawn(place, count);
            }
            2 | 3 => {
                let alive: Vec<EntityId> = self.world.iter_entities().collect();
                for _ in 0..30.min(alive.len()) {
                    let one = alive[self.rng.below(alive.len())];
                    self.world.despawn(one);
                    self.expected.forget(&[one]);
                }
            }
            4 => self.take_out(),
            5 | 6 => self.end_one_out(),
            7 if self.laid.len() < 2 => {
                self.world.lay_sheet();
                self.laid.push(self.expected.clone());
            }
            7 => {
                self.world.press_sheet();
                self.laid.pop();
            }
            _ => {
                if let Some(then) = self.laid.last() {
                    self.world.wipe_sheet().expect("one is laid");
                    self.expected = then.clone();
                }
            }
        }
    }

    /// Fails unless the world says what is expected; returns a directory of it.
    #[track_caller]
    fn check(&mut self, context: &str) -> EntityDirectory {
        let directory = self.world.directory();
        for entity in self.world.iter_entities() {
            let id = directory.id_of(entity).expect("the living are known");
            let was = self.expected.known.insert(entity, id);
            assert!(was.is_none_or(|was| was == id), "{context}: {entity:?}");
        }
        let Expected { known, asleep } = &self.expected;
        assert_says(&directory, known, context);
        assert_eq!(self.world.asleep_count(), asleep.len(), "{context}");
        let alive = self.world.entity_count();
        assert_eq!(alive + asleep.len(), known.len(), "{context}");
        assert!(asleep.keys().all(|one| self.world.is_asleep(*one)));
        directory
    }
}

/// Fails unless `directory` says each of `known`, both ways.
#[track_caller]
fn assert_says(directory: &EntityDirectory, known: &Known, context: &str) {
    for (entity, id) in known {
        assert_eq!(directory.id_of(*entity), Some(*id), "{context}: {entity:?}");
        assert_eq!(directory.entity(*id), Some(*entity), "{context}: {id:?}");
    }
}

/// **A directory is a moment's**: spawns, deaths, zones out, back or forgotten, and returns to a
/// checkpoint change none taken before.
#[test]
fn a_directory_says_who_everyone_was_over_random_turns() {
    for seed in 1..=5 {
        let mut play = Play::new(seed);
        let mut taken = Vec::new();
        for turn in 0..120 {
            play.turn();
            let directory = play.check(&format!("seed {seed}, turn {turn}"));
            if turn % 8 == 0 {
                taken.push((turn, directory, play.expected.known.clone()));
            }
        }
        for (turn, directory, known) in &taken {
            assert_says(directory, known, &format!("seed {seed}, kept at {turn}"));
        }
    }
}
