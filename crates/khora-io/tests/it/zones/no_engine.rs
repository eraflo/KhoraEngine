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

//! Zones in a world no engine runs: all is done where it is asked.

use std::sync::Arc;

use khora_core::ecs::ZoneId;
use khora_data::ecs::World;
use khora_data::scene::{NoStamps, StampRevisions};
use khora_io::checkpoints::{CheckpointConfig, CheckpointHub};
use khora_io::scene_loads::SceneLoadHub;
use khora_io::zones::ZoneStage;

use super::rig::{called, placed, put, zone_of_level, Files};
use crate::stamped_project::asset;

const WOOD: &str = "levels/wood.kscene";

/// A world, and the hub its zones are opened with.
struct Bench {
    world: World,
    hub: SceneLoadHub,
    levels: Arc<Files>,
}

impl Bench {
    fn new() -> Self {
        let levels = Arc::new(Files::default());
        levels.author(WOOD, |world| {
            put(world, 1, "Tree", 1.0);
        });
        Self {
            world: World::new(),
            hub: SceneLoadHub::new(Arc::new(StampRevisions::new())),
            levels,
        }
    }

    /// Opens the wood, and lands it.
    fn open(&mut self) {
        let (levels, stamps) = (self.levels.clone(), Arc::new(NoStamps));
        let (zone, level) = (zone_of_level(WOOD), asset(WOOD));
        let opened = self
            .hub
            .open_zone(&mut self.world, zone, level, levels, stamps);
        let ticket = opened.expect("it is not open");
        self.hub.land_here(&mut self.world);
        let outcome = self.hub.take_outcome(ticket).expect("it landed");
        outcome.expect("the level reads");
    }

    /// Closes the wood.
    fn close(&mut self) {
        let zone = zone_of_level(WOOD);
        let stamps = Arc::new(NoStamps);
        assert!(self.hub.close_zone(&mut self.world, zone, stamps));
        self.hub.land_here(&mut self.world);
    }

    fn stages(&self) -> Vec<(ZoneId, ZoneStage)> {
        let states = self.hub.zones().states().into_iter();
        states.map(|state| (state.zone, state.stage)).collect()
    }
}

/// **A zone opens, closes and opens again without a frame**, what was done in it kept.
#[test]
fn a_hub_no_engine_runs_lands_at_the_call() {
    let mut bench = Bench::new();
    bench.open();
    let tree = called(&bench.world, "Tree")[0];
    assert_eq!(bench.world.active_zone(), Some(zone_of_level(WOOD)));
    assert!(bench.world.set_component(tree, placed(10.0)));

    bench.close();

    assert_eq!(bench.world.entity_count(), 0);
    let left = ZoneStage::Closed { problem: None };
    assert_eq!(bench.stages(), [(zone_of_level(WOOD), left)]);
    bench.open();
    let tree = called(&bench.world, "Tree")[0];
    assert_eq!(bench.world.get(tree), Some(&placed(10.0)));
    assert_eq!(bench.stages(), [(zone_of_level(WOOD), ZoneStage::Open)]);
}

/// **A checkpoint without an engine keeps the zones it is given**, and puts them back at the
/// call.
#[test]
fn a_checkpoint_without_an_engine_puts_the_zones_back() {
    let mut bench = Bench::new();
    let zones = bench.hub.zones().clone();
    let checkpoints = CheckpointHub::new(CheckpointConfig::default(), None).with_zones(zones);
    bench.open();
    let tree = called(&bench.world, "Tree")[0];
    checkpoints.lay(&mut bench.world).expect("none is laid");
    bench.close();

    assert!(checkpoints.go_back(&mut bench.world));

    assert_eq!(called(&bench.world, "Tree"), [tree]);
    assert_eq!(bench.stages(), [(zone_of_level(WOOD), ZoneStage::Open)]);
    assert_eq!(bench.world.active_zone(), Some(zone_of_level(WOOD)));
}
