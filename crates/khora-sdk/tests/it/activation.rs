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

//! Which families run, from the application to the scheduler and the DCC:
//! the bootstrap publishes the runtime's `Activation` before the app's
//! `setup`, knowing every registered family and every one on; a family the
//! app switches off runs nothing — its scripts included — until it is
//! switched on; and the switch reaches the DCC.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::rig::{
    boot, boot_setting_up, frames, int, resource, switch_scripts, until, App, Scratch,
};
use khora_sdk::khora_core::agent::UnknownFamily;
use khora_sdk::khora_core::ecs::entity::EntityId;
use khora_sdk::prelude::ecs::Transform;
use khora_sdk::{Activation, AgentId, EngineCore, Runtime};

const SCRIPT: AgentId = khora_sdk::khora_core::script::SCRIPT;
const PHYSICS: AgentId = khora_sdk::khora_core::physics::PHYSICS;
const AUDIO: AgentId = khora_sdk::khora_core::audio::AUDIO;

/// Counts its announcements in a field.
const GREETER: &str = "behavior Greeter {
                           int greeted = 0;
                           void OnSpawn() { greeted += 1; }
                       }";

/// **Every family is on after the bootstrap**: a game that switches nothing
/// runs everything.
#[test]
fn every_family_is_on_after_the_bootstrap() {
    let mut engine = boot(App::idle(), Runtime::new());
    engine.tick();

    let activation = resource::<Arc<Activation>>(engine.runtime());
    for family in [SCRIPT, PHYSICS, AUDIO, AgentId::new("renderer")] {
        assert!(activation.is_active(family), "{family}");
    }
    assert!(activation.inactive().is_empty());
}

/// **The engine's activation knows every registered family, and nothing
/// else.** Each family the engine registers — its lane families and the
/// script agent — can be switched; a name no agent negotiates as is refused.
#[test]
fn the_engines_activation_knows_every_registered_family() {
    let engine = boot(App::idle(), Runtime::new());
    let activation = resource::<Arc<Activation>>(engine.runtime());

    for family in [
        SCRIPT,
        PHYSICS,
        AUDIO,
        AgentId::new("renderer"),
        AgentId::new("shadows"),
        AgentId::new("ui"),
    ] {
        assert_eq!(activation.deactivate(family), Ok(()), "{family}");
    }
    let stranger = AgentId::new("no-such-family");
    assert_eq!(
        activation.deactivate(stranger),
        Err(UnknownFamily(stranger))
    );
}

/// **A tool's scripts switched off in setup run none until it switches them
/// on.** Setup attaches the behavior the mounted scripts declare. While the
/// scripting family is off no script runs, so its field keeps its default and
/// the engine wrote no state; once on, the entity arrives fresh and announces
/// itself, in its `Greeter` row.
#[test]
fn scripts_switched_off_in_setup_run_only_once_switched_on() {
    let project = Scratch::with_scripts("activation", &[("greeter.erg", GREETER)]);
    let (mut engine, entity) = boot_setting_up(App::idle(), project.mounted(), |world, runtime| {
        switch_scripts(runtime, false);
        let entity = world.spawn(Transform::identity());
        let attached = world.add_declared_component(entity, "Greeter", &[]);
        attached.expect("setup attaches the behavior its mounted scripts declare");
        entity
    });

    frames(&mut engine, 30);
    assert_eq!(
        int(&mut engine, entity, "Greeter", "greeted"),
        Some(0),
        "scripts off: nothing ran"
    );
    assert!(
        !holds_greeter_state(&mut engine, entity),
        "scripts off: the engine wrote no state"
    );

    switch_scripts(engine.runtime(), true);
    until(
        &mut engine,
        "OnSpawn to run once the scripts are on",
        |engine| int(engine, entity, "Greeter", "greeted") == Some(1),
    );
}

/// **GORNA agrees with the frame.** The families off reach the DCC's context
/// once the boundary settles them, and so does switching them on again.
#[test]
fn a_switch_reaches_the_dcc() {
    let mut engine = boot(App::editing(), Runtime::new());
    let inactive = |engine: &mut EngineCore<App>| {
        engine
            .dcc()
            .map(|dcc| dcc.get_context().inactive)
            .expect("bootstrapped")
    };

    until(
        &mut engine,
        "the DCC to learn the scripts are off",
        |engine| inactive(engine) == BTreeSet::from([SCRIPT]),
    );

    switch_scripts(engine.runtime(), true);
    until(
        &mut engine,
        "the DCC to learn the scripts are on",
        |engine| inactive(engine).is_empty(),
    );
}

/// Whether `entity` holds the state the engine writes once `Greeter` ran.
fn holds_greeter_state(engine: &mut EngineCore<App>, entity: EntityId) -> bool {
    let Some(world) = engine.game_world_mut().map(|world| world.inner_world()) else {
        return false;
    };
    world
        .components()
        .key_named("Greeter#state")
        .is_some_and(|key| world.row(entity, key).is_some())
}

/// **Every linked `DataSystem` and `Flow` serves a family the engine
/// registers** — what the boot checks, and refuses otherwise.
#[test]
fn every_linked_role_serves_a_registered_family() {
    use khora_sdk::khora_data::ecs::{check_roles, registered_roles};

    let engine = boot(App::idle(), Runtime::new());
    let families: BTreeSet<AgentId> = engine
        .dcc()
        .expect("bootstrapped")
        .agent_registry()
        .lock()
        .expect("the registry lock")
        .all_ids()
        .into_iter()
        .collect();

    assert_eq!(check_roles(registered_roles(), &families), Ok(()));
}

/// **Whose work each engine registration is.** The family's work, or what it
/// produces, serves the family; a data invariant is upkeep.
#[test]
fn the_engines_registrations_declare_their_roles() {
    use khora_sdk::khora_data::ecs::{registered_roles, Role};

    let roles = registered_roles();
    let role_of = |name: &str| {
        roles
            .iter()
            .find(|(registered, _)| *registered == name)
            .map(|(_, role)| *role)
            .unwrap_or_else(|| panic!("`{name}` is registered"))
    };

    for (name, role) in [
        ("script_intake", Role::Serves(SCRIPT)),
        ("script", Role::Serves(SCRIPT)),
        ("script_systems", Role::Serves(SCRIPT)),
        ("script_commands", Role::Serves(SCRIPT)),
        ("behavior_writeback", Role::Serves(SCRIPT)),
        ("collision_to_script", Role::Serves(SCRIPT)),
        ("script_hot_reload", Role::Upkeep),
        ("script_components", Role::Upkeep),
        ("physics_debug_extraction", Role::Serves(PHYSICS)),
        ("physics_world_writeback", Role::Serves(PHYSICS)),
        ("physics_provider_sync", Role::Serves(PHYSICS)),
        ("collision_dispatch", Role::Serves(PHYSICS)),
        ("physics", Role::Serves(PHYSICS)),
        ("physics_release", Role::Upkeep),
        ("audio_playback_writeback", Role::Serves(AUDIO)),
        ("audio", Role::Serves(AUDIO)),
        ("transform_propagation", Role::Upkeep),
        ("ecs_maintenance", Role::Upkeep),
        ("render", Role::Upkeep),
    ] {
        assert_eq!(role_of(name), role, "{name}");
    }
}

/// **The scripting family's mailboxes, as the engine declares them.** The
/// engine's events are taken and dropped between sessions; a contact is read
/// by the `collision_to_script` cursor and dropped between sessions. A
/// recompiled module has no mailbox: it waits in the reserve, which holds it
/// across sessions. The `loading` family takes the pump's compile requests
/// and holds them between sessions.
#[test]
fn the_scripting_familys_mailboxes_are_declared() {
    use khora_sdk::khora_core::event::{BetweenSessions, Mailbox, Reader};

    let mailboxes = |message: &str| -> Vec<&Mailbox> {
        khora_sdk::inventory::iter::<Mailbox>
            .into_iter()
            .filter(|mailbox| (mailbox.message)().ends_with(message))
            .collect()
    };
    let declared = |message: &str| {
        let found = mailboxes(message);
        assert_eq!(found.len(), 1, "one mailbox of {message}: {found:?}");
        (found[0].family, found[0].reader, found[0].between_sessions)
    };

    assert_eq!(
        declared("::ScriptEvent"),
        (SCRIPT, Reader::Take, BetweenSessions::Drop)
    );
    assert!(
        mailboxes("::ScriptReload").is_empty(),
        "a recompiled module waits in the reserve, not a mailbox"
    );
    assert_eq!(
        declared("::CompileRequest"),
        (
            khora_sdk::AgentId::new("loading"),
            Reader::Take,
            BetweenSessions::Hold
        )
    );
    assert_eq!(
        declared("::Collision"),
        (
            SCRIPT,
            Reader::Cursor("collision_to_script"),
            BetweenSessions::Drop
        )
    );
}
