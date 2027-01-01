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

//! **An edit to the scene after a save reaches what the game did not
//! change**, through the whole road: the flow projects the scene, the agent
//! runs the lane, the writeback writes what it changed into the behavior's
//! component, the game is saved against its scene, the author edits the
//! component's fields in the scene, and the game loaded against the edited
//! scene runs with the edit wherever the game had left the field alone —
//! the save's per-field three-way merge.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::scene::SerializationGoal;
use khora_core::script::{ScriptEvent, ScriptValue};
use khora_data::ecs::{Name, Transform, World};
use khora_io::serialization::SerializationService;

use super::behavior_session::{attach, edit, int, Project};
use super::guard_session::{declare, GuardSession, MODULE};

/// A guard with a field the game never changes and one it does.
const GUARD: Project = &[(
    MODULE,
    r#"
behavior Guard {
    int speed = 1;
    int health = 100;

    on Damaged(int amount) {
        health -= amount;
    }
}
event Damaged(int amount);
"#,
)];

#[test]
fn a_scene_edit_to_guard_speed_after_a_save_reaches_the_untouched_field() {
    let service = SerializationService::new();

    // The scene, as authored: speed 3, health 100.
    let mut world = World::new();
    declare(&mut world, GUARD);
    let guard = world.spawn((
        Transform::from_translation(Vec3::new(2.0, 0.0, 0.0)),
        Name::new("Guard"),
    ));
    attach(
        &mut world,
        guard,
        "Guard",
        &[
            ("speed", ScriptValue::Int(3)),
            ("health", ScriptValue::Int(100)),
        ],
    );
    let guard_id = world.mark_authored(guard).expect("authored");
    let base_file = service
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let base_id = AssetUUID::new_v5("scenes/keep.kscene");

    // Play: the guard is hurt to 40; nothing touches its speed.
    let mut session = GuardSession::over(world, GUARD);
    session
        .events
        .send(ScriptEvent::new(guard, "Damaged").with(ScriptValue::Int(60)));
    session.frame(0.016);
    assert_eq!(
        (
            session.int_of(guard, "speed"),
            session.int_of(guard, "health")
        ),
        (Some(3), Some(40)),
        "the premise: hurt, at the authored speed"
    );
    assert_eq!(
        (
            int(&session.world, guard, "Guard", "speed"),
            int(&session.world, guard, "Guard", "health")
        ),
        (Some(3), Some(40)),
        "the premise: the writeback wrote the hurt into `Guard`, the speed left as authored"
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

    // The author edits the scene: speed 3 → 5, health 100 → 120.
    let mut editing = World::new();
    service
        .replace_world(&base_file, &mut editing)
        .expect("the scene opens");
    let edited_guard = editing
        .entity_with_id(guard_id)
        .expect("the guard is in the scene");
    edit(
        &mut editing,
        edited_guard,
        "Guard",
        "speed",
        ScriptValue::Int(5),
    );
    edit(
        &mut editing,
        edited_guard,
        "Guard",
        "health",
        ScriptValue::Int(120),
    );
    let edited_base = service
        .save_world(&editing, SerializationGoal::EditorInterchange)
        .expect("the edited scene saves");

    // Load the game against the edited scene.
    let mut loaded = World::new();
    service
        .load_game(&mut loaded, &save, base_id, &edited_base)
        .expect("the game loads");
    let guard_back = loaded
        .entity_with_id(guard_id)
        .expect("the guard is back, under its identity");
    assert_eq!(
        (
            int(&loaded, guard_back, "Guard", "speed"),
            int(&loaded, guard_back, "Guard", "health")
        ),
        (Some(5), Some(40)),
        "the premise: the scene's edit reached the loaded `Guard.speed`; `health` is the save's"
    );

    let mut session = GuardSession::over(loaded, GUARD);
    session.frame(0.016);

    assert_eq!(
        (
            session.int_of(guard_back, "speed"),
            session.int_of(guard_back, "health")
        ),
        (Some(5), Some(40)),
        "speed, which the game left alone, takes the scene's edit; health keeps the game's 40"
    );
}
