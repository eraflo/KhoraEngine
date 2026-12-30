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

//! Whatever a game goes through, each reference names the entity it was given, or no one.

use super::*;
use crate::scene::SleepSweep;
use crate::tests::rng::Rng;

/// How many journeys are tried, and how many turns each lasts.
const JOURNEYS: u64 = 6;
const TURNS: usize = 90;

/// How many zones there are, and how many entities the level of each holds.
const ZONES: u64 = 3;
const HOUSEHOLD: u64 = 4;

/// Where an entity stands: what tells it from any other.
fn mark_of(of: u64, n: u64) -> f32 {
    (of * 100 + n) as f32
}

/// The level of zone `of`: entities that name no one, but the first, which names the second.
fn level_of(of: u64) -> SceneRecord {
    level(|world| {
        let household = [1, 2, 3, 4].map(|n| {
            let one = put(world, n, "One", mark_of(of, n));
            world.add_component(one, ZoneLock::default()).expect("new");
            one
        });
        assert_eq!(household.len() as u64, HOUSEHOLD);
        let lock = ZoneLock {
            key: Some(household[1]),
        };
        assert!(world.set_component(household[0], lock));
    })
}

/// What is known of one entity the game ever had.
#[derive(Debug, Clone)]
struct Being {
    entity: EntityId,
    known: PersistentId,
    mark: f32,
    /// The zone it is of, 0 for the game.
    of: u64,
    /// Whom it names, by its place among the beings.
    names: Option<usize>,
    is_dead: bool,
    /// Whether its id was given back while it was away: it comes back under another.
    is_given_back: bool,
}

/// All that is known of a game, for a checkpoint to put back.
#[derive(Clone, Default)]
struct Known {
    beings: Vec<Being>,
    open: Vec<u64>,
    closed: BTreeMap<u64, Arc<ZoneSheet>>,
}

impl Known {
    fn is_there(&self, being: usize) -> bool {
        let Being { of, is_dead, .. } = self.beings[being];
        !is_dead && (of == 0 || self.open.contains(&of))
    }

    fn is_away(&self, being: usize) -> bool {
        !self.beings[being].is_dead && !self.is_there(being)
    }

    /// Returns whether a value of the world, or of another zone left, names `being`.
    fn is_named(&self, being: usize) -> bool {
        let of = self.beings[being].of;
        let mut holders = (0..self.beings.len()).filter(|one| !self.beings[*one].is_dead);
        holders.any(|holder| {
            let names_it = self.beings[holder].names == Some(being);
            names_it && (self.is_there(holder) || self.beings[holder].of != of)
        })
    }
}

/// A game played at random, and what is known of it.
struct Game {
    trip: Trip,
    levels: Vec<SceneRecord>,
    rng: Rng,
    known: Known,
    /// What was known as each checkpoint was laid.
    laid: Vec<Known>,
    made: u64,
}

impl Game {
    fn new(seed: u64) -> Self {
        Self {
            trip: Trip::default(),
            levels: (1..=ZONES).map(level_of).collect(),
            rng: Rng::new(seed),
            known: Known::default(),
            laid: Vec::new(),
            made: 0,
        }
    }

    /// Returns one of the beings there, if any.
    fn any_there(&mut self) -> Option<usize> {
        let there = (0..self.known.beings.len()).filter(|one| self.known.is_there(*one));
        let there: Vec<usize> = there.collect();
        (!there.is_empty()).then(|| there[self.rng.below(there.len())])
    }

    #[track_caller]
    fn turn(&mut self) {
        match self.rng.below(16) {
            0..=2 => self.open_one(),
            3..=5 => self.close_one(),
            6 => self.destroy_one(),
            7 | 8 => self.name_one(),
            9 | 10 => self.copy_a_name(),
            11 | 12 => self.make_one(),
            13 => self.sweep(),
            14 => self.lay_or_keep(),
            _ => self.go_back(),
        }
        // Whoever is given an id here takes no one's.
        let made = [(); 3].map(|()| self.trip.world.spawn(()));
        assert!(made.iter().all(|one| self.trip.world.despawn(*one)));
    }

    /// Opens a zone; something else may happen between its reading and its landing.
    #[track_caller]
    fn open_one(&mut self) {
        let of = self.rng.below(ZONES as usize) as u64 + 1;
        if self.known.open.contains(&of) {
            return;
        }
        let sheet = self.known.closed.get(&of).cloned();
        let mut prepared = self.read(of, sheet.as_deref());
        match self.rng.below(3) {
            0 => self.destroy_one(),
            1 => self.close_one(),
            _ => {}
        }
        if !prepared.binds_as_now(&self.trip.world) {
            prepared.abandon(&mut self.trip.world);
            prepared = self.read(of, sheet.as_deref());
        }
        prepared.commit(&mut self.trip.world, Identity::Keep);
        self.known.closed.remove(&of);
        self.known.open.push(of);
        if sheet.is_none() {
            let first = self.known.beings.len();
            for n in 1..=HOUSEHOLD {
                let known = known_in(zone(of), n);
                self.known.beings.push(Being {
                    entity: self.trip.known(known),
                    known,
                    mark: mark_of(of, n),
                    of,
                    names: (n == 1).then_some(first + 1),
                    is_dead: false,
                    is_given_back: false,
                });
            }
        }
        for being in &mut self.known.beings {
            if being.of == of && being.is_given_back {
                being.entity = self.trip.known(being.known);
                being.is_given_back = false;
            }
        }
    }

    #[track_caller]
    fn read(&mut self, of: u64, sheet: Option<&ZoneSheet>) -> Prepared {
        let level = &self.levels[of as usize - 1];
        let read = self.trip.try_prepare(zone(of), level, sheet);
        read.unwrap_or_else(|failed| panic!("zone {of} reads: {failed}"))
            .0
    }

    fn close_one(&mut self) {
        if self.known.open.is_empty() {
            return;
        }
        let place = self.rng.below(self.known.open.len());
        let of = self.known.open.remove(place);
        let sheet = self.trip.leave(zone(of), &self.levels[of as usize - 1]);
        if self.rng.below(2) == 0 {
            sheet.write().expect("it is written");
        }
        self.known.closed.insert(of, Arc::new(sheet));
    }

    fn destroy_one(&mut self) {
        let Some(one) = self.any_there() else { return };
        let being = &mut self.known.beings[one];
        being.is_dead = true;
        assert!(self.trip.world.despawn(being.entity), "it is alive");
    }

    /// Makes someone there name someone there.
    fn name_one(&mut self) {
        let (Some(holder), Some(whom)) = (self.any_there(), self.any_there()) else {
            return;
        };
        let [entity, named] = [holder, whom].map(|one| self.known.beings[one].entity);
        self.trip.point(entity, named);
        self.known.beings[holder].names = Some(whom);
    }

    /// Gives someone there the name another holds, whoever it says: alive, asleep or dead.
    fn copy_a_name(&mut self) {
        let (Some(from), Some(to)) = (self.any_there(), self.any_there()) else {
            return;
        };
        let [from_entity, to_entity] = [from, to].map(|one| self.known.beings[one].entity);
        let lock = self.trip.world.clone_component::<ZoneLock>(from_entity);
        let lock = lock.expect("each has one");
        assert!(self.trip.world.set_component(to_entity, lock));
        self.known.beings[to].names = self.known.beings[from].names;
    }

    /// Makes someone in a zone open, or in the game.
    fn make_one(&mut self) {
        let place = self.rng.below(self.known.open.len() + 1);
        let of = self.known.open.get(place).copied().unwrap_or(0);
        self.made += 1;
        let mark = -(self.made as f32);
        self.trip.world.set_active_zone((of > 0).then(|| zone(of)));
        let entity = self.trip.make("One");
        self.trip.world.set_active_zone(None);
        self.trip.walk(entity, mark);
        let known = self.trip.world.persistent_id(entity).expect("alive");
        self.known.beings.push(Being {
            entity,
            known,
            mark,
            of,
            names: None,
            is_dead: false,
            is_given_back: false,
        });
    }

    /// Gives back the ids no one names: exactly those.
    #[track_caller]
    fn sweep(&mut self) {
        let sheets: Vec<Arc<ZoneSheet>> = self.known.closed.values().cloned().collect();
        for sheet in &sheets {
            sheet.write().expect("it is written");
        }
        let sweep = SleepSweep::of(&mut self.trip.world, sheets);
        sweep.run();
        let given_back = sweep.give_back(&mut self.trip.world);

        let unnamed = (0..self.known.beings.len()).filter(|one| {
            let is_kept = !self.known.beings[*one].is_given_back;
            is_kept && self.known.is_away(*one) && !self.known.is_named(*one)
        });
        let unnamed: Vec<usize> = unnamed.collect();
        assert_eq!(given_back, unnamed.len(), "of {:?}", self.known.beings);
        for one in unnamed {
            self.known.beings[one].is_given_back = true;
        }
    }

    fn lay_or_keep(&mut self) {
        if self.laid.len() < 2 {
            self.trip.world.lay_sheet();
            self.laid.push(self.known.clone());
        } else {
            assert!(self.trip.world.press_sheet().is_some());
            self.laid.pop();
        }
    }

    fn go_back(&mut self) {
        if let Some(then) = self.laid.last() {
            assert!(self.trip.world.wipe_sheet().is_some());
            self.known = then.clone();
        }
    }

    /// Fails unless the world is as it is known to be.
    #[track_caller]
    fn check(&self, context: &str) {
        let world = &self.trip.world;
        let mut there = 0;
        for (place, being) in self.known.beings.iter().enumerate() {
            let context = format!("{context}: {being:?}");
            let entity = being.entity;
            if self.known.is_there(place) {
                there += 1;
                assert!(world.contains(entity), "{context} is there");
                assert!(!world.is_asleep(entity), "{context} is awake");
                assert_eq!(self.trip.x(entity), being.mark, "{context}");
                let of = (being.of > 0).then(|| zone(being.of));
                assert_eq!(world.zone_of(entity), of, "{context}");
                assert_eq!(world.known_as(being.known), Some(entity), "{context}");
                self.check_name(being, &context);
            } else if self.known.is_away(place) && !being.is_given_back {
                assert!(world.is_asleep(entity), "{context} is asleep");
                assert!(!world.contains(entity), "{context} is away");
                assert_eq!(world.known_as(being.known), Some(entity), "{context}");
            } else {
                self.trip.assert_dead(entity, &context);
                assert_eq!(world.known_as(being.known), None, "{context}");
            }
        }
        assert_eq!(world.entity_count(), there, "{context}: and nobody else");
    }

    /// Fails unless `holder`, there, names whom it is known to: alive, asleep, or no one.
    #[track_caller]
    fn check_name(&self, holder: &Being, context: &str) {
        let named = holder.names.map(|whom| &self.known.beings[whom]);
        match named.filter(|whom| !whom.is_dead) {
            Some(whom) => {
                assert!(!whom.is_given_back, "{context} names {whom:?}, let go");
                let named = self.trip.named_by(holder.entity);
                assert_eq!(named, Some(whom.entity), "{context} names {whom:?}");
            }
            None => self.trip.assert_names_no_one(holder.entity, context),
        }
    }
}

/// **Whatever a game goes through, each reference names the entity it was given**, alive or
/// asleep, or no one once it is destroyed: zones opened and left, names copied, checkpoints gone
/// back to, ids given back.
#[test]
fn random_journeys_keep_every_reference() {
    for seed in 1..=JOURNEYS {
        let mut game = Game::new(seed);
        for turn in 0..TURNS {
            game.turn();
            game.check(&format!("journey {seed}, turn {turn}"));
        }
    }
}
