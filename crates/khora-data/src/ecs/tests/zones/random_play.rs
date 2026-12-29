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

//! Whatever a world goes through, each page holds the rows it may, each child is of its
//! parent's zone, and a zone that leaves comes back as it was.

use super::*;
use crate::ecs::tests::photo::random_play::play;
use crate::ecs::tests::sheets::random_play::PagesSeen;
use crate::ecs::tests::sheets::wipe;
use crate::tests::rng::Rng;

/// How many plays are tried, and how many turns each lasts.
const PLAYS: u64 = 8;
const TURNS: i32 = 80;

/// A zone taken out along a play, with what its entities were.
pub(super) struct Out {
    detached: DetachedZone,
    left: Seen,
    /// The world's components as it left.
    generation: u64,
}

impl Out {
    /// Returns its entities, in order.
    pub(super) fn entities(&self) -> Vec<EntityId> {
        entities_of(&self.detached)
    }
}

/// One who plays a world and its zones, turn by turn, as its generator says.
pub(super) struct Player {
    rng: Rng,
    /// The zones it took out and has not put back.
    pub(super) out: Vec<Out>,
}

impl Player {
    pub(super) fn new(rng: Rng) -> Self {
        Self {
            rng,
            out: Vec::new(),
        }
    }

    /// Returns one of three zones, or none.
    fn any_zone(&mut self) -> Option<ZoneId> {
        let n = self.rng.below(4) as u64;
        (n > 0).then(|| zone(n))
    }

    /// Plays turn `n` on `world`: a change of its zones, or any other.
    #[track_caller]
    pub(super) fn turn(&mut self, world: &mut World, cast: &Cast, n: i32) {
        match self.rng.below(16) {
            0 | 1 => {
                let active = self.any_zone();
                world.set_active_zone(active);
            }
            2..=4 => self.move_one(world),
            5 | 6 => maintain(world, 1),
            7 => self.take_out(world),
            8 | 9 => self.put_back(world, n),
            _ => {
                let active = world.active_zone();
                let before: HashSet<EntityId> = world.iter_entities().collect();
                play(world, cast, &mut self.rng, n);
                let mut made = world.iter_entities().filter(|one| !before.contains(one));
                let made = made.all(|one| world.zone_of(one) == active);
                assert!(made, "turn {n}: made elsewhere than in {active:?}");
            }
        }
    }

    /// Moves one entity to a zone, refused when it hangs from one of another.
    #[track_caller]
    fn move_one(&mut self, world: &mut World) {
        let to = self.any_zone();
        let live: Vec<EntityId> = world.iter_entities().collect();
        if live.is_empty() {
            return;
        }
        let entity = live[self.rng.below(live.len())];
        let parent = world.get::<Parent>(entity).map(|parent| parent.0);
        let parent = parent.filter(|parent| world.contains(*parent));
        let allowed = parent.is_none_or(|parent| world.zone_of(parent) == to);
        let was = world.zone_of(entity);
        assert_eq!(world.move_to_zone(entity, to), allowed, "{entity:?}");
        let expected = if allowed { to } else { was };
        assert_eq!(world.zone_of(entity), expected, "{entity:?}");
    }

    #[track_caller]
    fn take_out(&mut self, world: &mut World) {
        let Some(zone) = self.any_zone() else { return };
        let before = Seen::of(world);
        let detached = world.take_zone_out(zone);
        let entities = entities_of(&detached);
        let left = before.clone().of_zone(zone);
        assert_eq!(entities.len(), left.beings.len(), "all of {zone:?} leaves");
        assert_eq!(Seen::of(world), before.without(&entities), "the others");
        self.out.push(Out {
            detached,
            left,
            generation: world.components().generation(),
        });
    }

    /// Puts one zone back; it goes on waiting when the world's components changed since.
    #[track_caller]
    fn put_back(&mut self, world: &mut World, n: i32) {
        if self.out.is_empty() {
            return;
        }
        let mut out = self.out.remove(self.rng.below(self.out.len()));
        if out.generation != world.components().generation() {
            out.detached = put_in_refused(world, out.detached);
            self.out.push(out);
            return;
        }
        let (entities, before) = (out.entities(), Seen::of(world));
        put_in(world, out.detached);
        let after = Seen::of(world);
        assert_eq!(
            after.clone().without(&entities),
            before,
            "turn {n}: the others"
        );
        let others: Vec<EntityId> = (before.beings.keys())
            .map(|&(index, generation)| EntityId { index, generation })
            .collect();
        assert_eq!(after.without(&others), out.left, "turn {n}: as it left");
    }
}

#[test]
fn an_own_page_holds_one_zone() {
    for seed in 1..=PLAYS {
        for rows in [2, 8, usize::MAX] {
            let Town {
                mut world, cast, ..
            } = town(rows);
            let mut player = Player::new(Rng::new(seed));
            let mut pages = PagesSeen::default();
            for turn in 0..TURNS {
                let context = format!("play {seed}, {rows} rows, turn {turn}");
                player.turn(&mut world, &cast, turn);
                assert_pages_keep_their_zones(&world, &context);
                assert_zones_agree(&world, &context);
                pages.look(&world, &context);
                if turn % 10 == 9 {
                    maintain(&mut world, 1);
                    assert_grouped_by_size(&world, rows, &context);
                }
            }
        }
    }
}

/// With zones out, moved and made over it, and those out as it was laid.
#[test]
fn going_back_from_any_play_brings_the_zones_back() {
    for seed in 1..=PLAYS {
        for rows in [2, 8] {
            let Town {
                mut world, cast, ..
            } = town(rows);
            let mut player = Player::new(Rng::new(seed + PLAYS));
            for turn in 0..TURNS / 4 {
                player.turn(&mut world, &cast, turn);
            }
            // A component a script declared otherwise since stays as it is declared.
            let state = |world: &World| {
                let mut seen = Seen::of(world);
                for (_, _, held) in seen.beings.values_mut() {
                    held.remove("Note");
                }
                (seen, world.active_zone())
            };
            let then = state(&world);
            let sheet = world.lay_sheet();
            for round in 0..3 {
                let context = format!("play {seed}, {rows} rows, round {round}");
                let mut since = Player::new(Rng::new(seed * 100 + round));
                for turn in 0..TURNS / 2 {
                    since.turn(&mut world, &cast, turn);
                }
                wipe(&mut world, sheet);
                assert_eq!(state(&world), then, "{context}: wiped");
                assert_zones_agree(&world, &context);
                assert_pages_keep_their_zones(&world, &context);
                for out in since.out {
                    let back = |entity: &EntityId| world.contains(*entity);
                    if out.entities().iter().any(back) {
                        let out = put_in_refused(&mut world, out.detached);
                        world.forget_zone(out);
                    } else {
                        world.forget_zone(out.detached);
                    }
                }
                assert_eq!(state(&world), then, "{context}: the stale forgotten");
            }
        }
    }
}
