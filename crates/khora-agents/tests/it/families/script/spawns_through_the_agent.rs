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

//! What the scripting family's agent hands its lane for a spawn: the world's reserver, and the
//! project's stamps.

use std::sync::Arc;

use khora_core::asset::{kinds, AssetUUID, NamedAsset};
use khora_core::math::Vec3;
use khora_core::script::{ScriptAsset, ScriptValue};
use khora_data::ecs::{Transform, World};

use crate::families::script::fixtures::runtime_with;
use crate::families::{agent_of, run_once};

/// **The script family's agent hands its lane the world's reserver.** A spawn run
/// through the agent itself — not a session that wires the lane by hand —
/// carries an id the world handed out, so the frame's end can commit it.
#[test]
fn a_spawn_through_the_scripting_agent_takes_its_id_from_the_worlds_reserver() {
    use khora_core::lane::{LaneBus, OutputDeck};
    use khora_core::script::{CommandBuffer, WorldCommand};
    use khora_data::flow::{ReservationView, ScriptInstance, ScriptProgram, ScriptView};
    use khora_script::reload::ScriptReload;

    const MODULE: &str = "game/maker.erg";
    let parsed = khora_script::parse(
        khora_script::lex(
            "behavior Maker { void Update(float dt) { Spawn(Vec3(0.0, 0.0, 0.0)); } }",
        )
        .tokens,
    );
    let checked = khora_script::check(&parsed.module);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let reloads = khora_core::lane::Reserve::new();
    crate::families::script::staged_reloads::stage(
        &reloads,
        ScriptReload {
            module: MODULE.to_owned(),
            program: Some(khora_script::compile(&parsed.module).program),
        },
    );
    let mut runtime = runtime_with(&Arc::default());
    runtime.resources.insert(reloads);
    let runtime = Arc::new(runtime);

    let mut world = World::new();
    let maker = world.spawn(Transform::identity());
    let mut agent = agent_of("script");
    crate::protocol::pin_with(
        &mut agent,
        khora_core::agent::gorna::StrategyId::Balanced,
        std::time::Duration::from_millis(1),
    );

    let mut spawned = None;
    for _ in 0..3 {
        let mut bus = LaneBus::new();
        bus.publish(ScriptView {
            left_scope: Vec::new(),
            fixed_steps: 0,
            fixed_delta_seconds: 0.0,
            resumed: false,
            starts_over: false,
            delta_seconds: 0.016,
            input: Default::default(),
            components: Default::default(),
            programs: vec![ScriptProgram {
                module: MODULE.to_owned(),
                behavior: "Maker".to_owned(),
            }],
            instances: vec![ScriptInstance {
                entity: maker,
                program: 0,
                arrival: None,
                translation: Vec3::ZERO,
                rotation: Default::default(),
                scale: Vec3::ONE,
                row: Vec::new(),
            }],
        });
        bus.publish(ReservationView {
            reserver: world.reserver(),
        });
        // No catalog to check a stamp against, as a runtime without one
        // publishes.
        bus.publish(crate::families::script::fixtures::no_stamps());
        let mut deck = OutputDeck::new();
        // What the engine handed over is taken in first, as the boundary does.
        crate::families::script::script_intake::run_intake(&runtime);
        run_once(&mut agent, &runtime, &bus, &mut deck);
        spawned =
            deck.take::<CommandBuffer>()
                .as_slice()
                .iter()
                .find_map(|command| match command {
                    WorldCommand::Spawn { entity, .. } => Some(*entity),
                    _ => None,
                });
        if spawned.is_some() {
            break;
        }
    }

    let spawned = spawned.expect("`Maker` spawned through the agent");
    assert!(
        world.reserver().take_handed(spawned),
        "the spawn's id is not one the world's reserver handed out"
    );
}

/// **The script family's agent hands its lane the stamp catalog.** Run
/// through the agent itself, a spawn of a stamp the published catalog does not hold
/// queues nothing; one it holds is queued.
#[test]
fn the_scripting_agent_hands_its_lane_the_stamp_catalog() {
    use std::collections::BTreeSet;

    use khora_core::lane::{LaneBus, OutputDeck};
    use khora_core::script::{CommandBuffer, WorldCommand};

    use khora_data::flow::{
        ReservationView, ScriptArrival, ScriptInstance, ScriptProgram, ScriptView, StampCatalogView,
    };
    use khora_script::reload::ScriptReload;

    const MODULE: &str = "game/gun.erg";
    let bullet = AssetUUID::new();

    // Whether a frame run through the agent, its catalog holding `listed`,
    // queues a spawn of `bullet`.
    let spawns_with = |listed: BTreeSet<AssetUUID>| -> bool {
        let parsed = khora_script::parse(
            khora_script::lex(
                "behavior Gun {
                     Stamp? bullet;
                     void Update(float dt) { Spawn(bullet, at: Vec3(0.0, 0.0, 0.0)); }
                 }",
            )
            .tokens,
        );
        let checked = khora_script::check(&parsed.module);
        assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
        let reloads = khora_core::lane::Reserve::new();
        crate::families::script::staged_reloads::stage(
            &reloads,
            ScriptReload {
                module: MODULE.to_owned(),
                program: Some(khora_script::compile(&parsed.module).program),
            },
        );
        let mut runtime = runtime_with(&Arc::default());
        runtime.resources.insert(reloads);
        let runtime = Arc::new(runtime);

        let mut world = World::new();
        let gun = world.spawn(Transform::identity());
        let mut agent = agent_of("script");
        crate::protocol::pin_with(
            &mut agent,
            khora_core::agent::gorna::StrategyId::Balanced,
            std::time::Duration::from_millis(1),
        );
        let row = vec![(
            "bullet".to_owned(),
            ScriptValue::Asset(ScriptAsset::new(NamedAsset::asset(bullet, kinds::STAMP))),
        )];
        let listed = Arc::new(listed);

        for frame in 0..3 {
            let mut bus = LaneBus::new();
            bus.publish(ScriptView {
                left_scope: Vec::new(),
                fixed_steps: 0,
                fixed_delta_seconds: 0.0,
                resumed: false,
                starts_over: false,
                delta_seconds: 0.016,
                input: Default::default(),
                components: Default::default(),
                programs: vec![ScriptProgram {
                    module: MODULE.to_owned(),
                    behavior: "Gun".to_owned(),
                }],
                instances: vec![ScriptInstance {
                    entity: gun,
                    program: 0,
                    arrival: (frame == 0).then(|| ScriptArrival {
                        fields: row.clone(),
                        observed: None,
                    }),
                    translation: Vec3::ZERO,
                    rotation: Default::default(),
                    scale: Vec3::ONE,
                    row: row.clone(),
                }],
            });
            bus.publish(ReservationView {
                reserver: world.reserver(),
            });
            bus.publish(StampCatalogView {
                stamps: Some(Arc::clone(&listed)),
            });
            let mut deck = OutputDeck::new();
            // What the engine handed over is taken in first, as the boundary does.
            crate::families::script::script_intake::run_intake(&runtime);
            run_once(&mut agent, &runtime, &bus, &mut deck);
            let spawned = deck.take::<CommandBuffer>().as_slice().iter().any(|command| {
                matches!(command, WorldCommand::SpawnStamp { stamp, .. } if *stamp == bullet)
            });
            if spawned {
                return true;
            }
        }
        false
    };

    assert!(
        spawns_with(BTreeSet::from([bullet])),
        "a listed stamp spawns through the agent"
    );
    assert!(
        !spawns_with(BTreeSet::from([AssetUUID::new()])),
        "the agent did not hand its lane the catalog"
    );
}
