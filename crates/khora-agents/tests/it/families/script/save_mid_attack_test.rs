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

//! **A guard saved mid-attack loads mid-attack**, through the whole road: the
//! flow projects the scene, the agent runs the lane, the writeback records
//! what the lane observed in the guard's state companion, the serialization
//! service saves the game against its scene, and a fresh world loaded from
//! the two finishes the attack.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_core::scene::SerializationGoal;
use khora_core::script::{ScriptEvent, ScriptValue};
use khora_data::ecs::{Name, Transform, World};
use khora_io::serialization::SerializationService;

use super::behavior_session::{attach, field, int, Project};
use super::guard_session::{declare, GuardSession, MODULE};

/// A guard whose attack winds up for a second before it lands.
const GUARD: Project = &[(
    MODULE,
    r#"
behavior Guard {
    int health = 100;
    int fired = 0;

    async void Attack() {
        await 1.0s;
        fired += 1;
    }

    on Spotted(int by) {
        Attack();
    }
}
event Spotted(int by);
"#,
)];

/// The suspended sequence the guard's state companion records.
fn pending(world: &World, guard: EntityId) -> ScriptValue {
    field(world, guard, "Guard#state", "pending")
        .expect("the writeback recorded what the lane observed")
}

#[test]
fn a_guard_saved_mid_attack_loads_mid_attack() {
    let service = SerializationService::new();

    // The scene, as authored.
    let mut world = World::new();
    declare(&mut world, GUARD);
    let guard = world.spawn((
        Transform::from_translation(Vec3::new(2.0, 0.0, 0.0)),
        Name::new("Guard"),
    ));
    attach(&mut world, guard, "Guard", &[]);
    let guard_id = world.mark_authored(guard).expect("authored");
    let base_file = service
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let base_id = AssetUUID::new_v5("scenes/keep.kscene");

    // Play: the guard spots someone and starts its attack.
    let mut session = GuardSession::over(world, GUARD);
    session
        .events
        .send(ScriptEvent::new(guard, "Spotted").with(ScriptValue::Int(1)));
    session.frame(0.016);
    assert_eq!(session.int_of(guard, "fired"), Some(0), "winding up");
    assert_ne!(
        pending(&session.world, guard),
        ScriptValue::Null,
        "the attack is caught part-way"
    );
    assert_eq!(
        (
            int(&session.world, guard, "Guard", "health"),
            int(&session.world, guard, "Guard", "fired")
        ),
        (Some(100), Some(0)),
        "the guard's component holds its fields, unchanged by the wind-up"
    );

    // Save the game, then quit.
    let save = service
        .save_game(
            &session.world,
            base_id,
            &base_file,
            SerializationGoal::EditorInterchange,
        )
        .expect("the game saves");
    drop(session);

    // Load it in a fresh session.
    let mut loaded = World::new();
    service
        .load_game(&mut loaded, &save, base_id, &base_file)
        .expect("the game loads");
    let guard_back = loaded
        .entity_with_id(guard_id)
        .expect("the guard is back, under its identity");
    let mut session = GuardSession::over(loaded, GUARD);

    // Half a second is not the second the wind-up had left.
    session.frame(0.5);
    assert_eq!(
        session.int_of(guard_back, "fired"),
        Some(0),
        "still winding up"
    );

    // The rest of it lands the attack — once.
    session.frame(0.6);
    assert_eq!(
        session.int_of(guard_back, "fired"),
        Some(1),
        "and then it fired"
    );
    assert_eq!(
        int(&session.world, guard_back, "Guard", "fired"),
        Some(1),
        "written back to the guard's component"
    );
    assert_eq!(
        pending(&session.world, guard_back),
        ScriptValue::Null,
        "the sequence finished"
    );

    session.frame(1.5);
    assert_eq!(session.int_of(guard_back, "fired"), Some(1), "exactly once");
}
