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

//! A group of rows moved to a page of its own as it grows, and back as it shrinks, by the
//! world's maintenance.

use super::*;
use crate::ecs::{Changed, Tick};

/// How many rows give a zone a page of its own here.
const ROWS: usize = 64;

/// The most rows one run of maintenance moves.
const SLICE: usize = 1024;

/// A world whose active zone, 1, holds entities of one signature.
struct Group {
    world: World,
    entities: Vec<EntityId>,
}

impl Group {
    fn of(count: usize) -> Self {
        let (mut world, _) = empty_world();
        world.set_zone_layout(ROWS);
        world.set_active_zone(Some(zone(1)));
        let entities = Vec::new();
        let mut group = Self { world, entities };
        group.resize(count);
        group
    }

    /// Spawns or despawns until `count` are left, the oldest going first.
    fn resize(&mut self, count: usize) {
        while self.entities.len() > count {
            assert!(self.world.despawn(self.entities.remove(0)));
        }
        while self.entities.len() < count {
            let n = self.entities.len() as i32;
            self.entities.push(self.world.spawn(Position(n)));
        }
    }

    /// The one page all its rows are on, and whose it is.
    #[track_caller]
    fn page(&self) -> (PageGroup, u32) {
        let pages = self.entities.iter();
        let pages = pages.map(|one| page_of(&self.world, *one, SemanticDomain::Spatial));
        let pages: HashSet<(PageGroup, u32)> = pages.collect();
        assert_eq!(pages.len(), 1, "its rows are apart: {pages:?}");
        pages.into_iter().next().expect("one")
    }

    /// Whose its page is once it holds `count` rows and maintenance ran once.
    #[track_caller]
    fn once_resized(&mut self, count: usize) -> PageGroup {
        self.resize(count);
        maintain(&mut self.world, 1);
        self.page().0
    }

    /// Fails if it leaves its page while its size goes round `sizes`.
    #[track_caller]
    fn assert_stays(&mut self, sizes: [usize; 4]) {
        let page = self.page();
        for run in 0..40 {
            let size = sizes[run % sizes.len()];
            self.resize(size);
            maintain(&mut self.world, 1);
            assert_eq!(self.page(), page, "run {run}, {size} rows");
        }
    }
}

#[test]
fn a_group_near_the_threshold_does_not_go_back_and_forth() {
    let own = PageGroup::Own(zone(1));
    let mut group = Group::of(ROWS - 1);
    maintain(&mut group.world, 1);
    assert_eq!(group.page().0, PageGroup::Shared, "one row too few");
    group.assert_stays([60, 63, 57, 63]);

    assert_eq!(group.once_resized(ROWS), own, "the row it lacked");
    group.assert_stays([60, 63, 57, 66]);
    group.assert_stays([16, 20, 17, 63]);

    assert_eq!(group.once_resized(ROWS / 4), own, "a quarter is enough");
    let back = group.once_resized(ROWS / 4 - 1);
    assert_eq!(back, PageGroup::Shared, "under a quarter");
    group.assert_stays([15, 40, 63, 9]);
    assert_eq!(group.once_resized(ROWS), own, "grown again");
}

/// Two groups at once: the slice is the run's, not the group's.
#[test]
fn a_large_group_moves_a_slice_a_run() {
    let mut group = Group::of(2500);
    let second = zone(2);
    group.world.set_active_zone(Some(second));
    let others: Vec<EntityId> = (0..900).map(|n| group.world.spawn(Position(-n))).collect();
    let values = |world: &World| {
        let query = world.query::<(EntityId, &Position)>();
        let mut values: Vec<_> = query.map(|(one, at)| (number(one), at.0)).collect();
        values.sort_unstable();
        values
    };
    let expected = values(&group.world);
    assert_eq!(expected.len(), 3400);
    let moved = |world: &World| -> usize {
        let own = live_rows(world).into_iter();
        let own = own.filter(|(id, _)| matches!(world.page_group(*id), PageGroup::Own(_)));
        own.map(|(_, rows)| rows.len()).sum()
    };

    let mut runs = 0;
    let mut there = moved(&group.world);
    assert_eq!(there, 0, "maintenance alone gives a page");
    while there < expected.len() {
        maintain(&mut group.world, 1);
        runs += 1;
        let now = moved(&group.world);
        assert!(now > there, "run {runs} moves nothing, {there} moved");
        assert!(now - there <= SLICE, "run {runs} moves {}", now - there);
        there = now;
        assert_eq!(values(&group.world), expected, "run {runs}: a query");
        assert_pages_keep_their_zones(&group.world, &format!("run {runs}"));
    }
    assert_eq!(group.page().0, PageGroup::Own(zone(1)));
    let of_the_second = page_of(&group.world, others[0], SemanticDomain::Spatial);
    assert_eq!(of_the_second.0, PageGroup::Own(second));
}

/// Rows written at several moments, moved to a page of their own and back.
#[test]
fn a_row_moved_with_its_group_reads_as_written_when_it_was() {
    let mut group = Group::of(ROWS);
    let mut since = vec![Tick(0)];
    for n in 0..4 {
        since.push(group.world.begin_run());
        group.world.end_run();
        let written = group.entities[n * 5];
        group.world.get_mut::<Position>(written).expect("held").0 = -1;
    }
    let world = &mut group.world;
    since.push(world.begin_run());
    world.end_run();
    let told = |world: &World| -> Vec<Vec<(u32, u32)>> {
        let told = since.iter().map(|since| {
            let changed = world.query::<(EntityId, Changed<Position>)>().since(*since);
            let mut changed: Vec<_> = changed.map(|(entity, ())| number(entity)).collect();
            changed.sort_unstable();
            changed
        });
        told.collect()
    };
    let before = told(world);
    let sizes: Vec<usize> = before.iter().map(Vec::len).collect();
    assert_eq!(sizes, [64, 4, 3, 2, 1, 0], "one written a run");

    maintain(world, 1);
    assert_eq!(group.page().0, PageGroup::Own(zone(1)));
    assert_eq!(told(&group.world), before, "moved to a page of its own");

    // Those written stay, so there is something to tell of on the way back.
    let world = &mut group.world;
    let written = [0, 5, 10, 15];
    for (n, entity) in group.entities.iter().enumerate() {
        if !written.contains(&n) {
            assert!(world.despawn(*entity));
        }
    }
    let left: Vec<usize> = told(world).iter().map(Vec::len).collect();
    assert_eq!(left, [4, 4, 3, 2, 1, 0]);
    maintain(world, 1);
    let page = page_of(world, group.entities[0], SemanticDomain::Spatial);
    assert_eq!(page.0, PageGroup::Shared, "back with the small ones");
    let still: Vec<usize> = told(world).iter().map(Vec::len).collect();
    assert_eq!(still, left, "moved back");
}
