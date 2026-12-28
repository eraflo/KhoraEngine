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

//! Checkpoints and the live imprints of stamps: a stamp edited since the
//! checkpoint was laid is a file, and stays, so the imprints gone back to
//! follow it again.

use khora_core::ecs::PersistentId;
use khora_core::event::Channel;
use khora_core::math::Vec3;
use khora_data::scene::{FollowRequest, SceneRecord};

use super::stamp_scenes::{entity, renamed_sight};
use super::stamped_project::{edited, stamp_bytes, Engine, StampedProject, TURRET};

/// Where the tests move a turret's barrel, which stands at `(0, 1, 0)`.
const PUSHED: Vec3 = Vec3::new(3.0, 1.0, 0.0);

/// An engine over a project's stamps, a turret laid in it, its barrel pushed.
struct Garrison {
    project: StampedProject,
    engine: Engine,
    barrel: PersistentId,
    sight: PersistentId,
}

impl Garrison {
    fn new() -> Self {
        let project = StampedProject::new();
        let mut engine = Engine::over(&project);
        let root = engine.lay(TURRET);
        let barrel = PersistentId::within(root, project.turret.barrel);
        let sight = PersistentId::within(root, project.turret.sight);
        engine.place(barrel, PUSHED);
        engine.settle();
        Self {
            project,
            engine,
            barrel,
            sight,
        }
    }

    /// Saves `record` as the turret's file, and announces it.
    fn save_turret(&self, record: &SceneRecord) {
        self.project.write(TURRET, &stamp_bytes(record));
        self.engine.announce(TURRET);
    }

    fn sight(&self) -> Option<String> {
        self.engine.name(self.sight)
    }
}

/// **An imprint follows its stamp again after a return**: put back as the checkpoint
/// holds it, on the stamp's former file, it takes the edit made since, and keeps what
/// it overrode then, not what it overrode after.
#[test]
fn an_imprint_follows_its_stamp_again_after_a_return() {
    let mut garrison = Garrison::new();
    let checkpoints = garrison.engine.checkpoints();
    let alive = garrison.engine.live(garrison.sight);
    checkpoints.lay(&mut garrison.engine.world).expect("room");

    // The edit moves the barrel too, which the imprint overrides, and takes nothing away.
    let record = edited(&renamed_sight(&garrison.project.turret), |world| {
        let barrel = entity(world, garrison.project.turret.barrel);
        let mut placed = world
            .get_mut::<khora_data::ecs::Transform>(barrel)
            .expect("placed");
        placed.translation = Vec3::new(0.0, 5.0, 0.0);
    });
    garrison.save_turret(&record);
    garrison.engine.settle();
    assert_eq!(garrison.sight().as_deref(), Some("Sight Mk2"));
    garrison
        .engine
        .place(garrison.barrel, Vec3::new(9.0, 9.0, 9.0));

    for _ in 0..2 {
        assert!(checkpoints.go_back(&mut garrison.engine.world));
        garrison.engine.on_the_frame();
        assert_eq!(garrison.sight().as_deref(), Some("Sight"), "as it was laid");

        garrison.engine.settle();
        assert_eq!(garrison.sight().as_deref(), Some("Sight Mk2"));
        assert_eq!(garrison.engine.translation(garrison.barrel), PUSHED);
        assert_eq!(garrison.engine.live(garrison.sight), alive, "made again");
        assert_eq!(garrison.engine.imprint_problems(), []);
    }
}

/// **A follow prepared before a return lands nothing**: it was read against a world that
/// is gone, and the imprints follow anew from the one gone back to.
#[test]
fn a_follow_prepared_before_a_return_lands_nothing() {
    let mut garrison = Garrison::new();
    let checkpoints = garrison.engine.checkpoints();
    checkpoints.lay(&mut garrison.engine.world).expect("room");
    let far = Vec3::new(9.0, 9.0, 9.0);
    garrison.engine.place(garrison.barrel, far);

    garrison.save_turret(&renamed_sight(&garrison.project.turret));
    garrison.engine.on_the_frame();
    garrison.engine.on_the_frame();
    let follow = garrison.engine.prepare_follows();
    assert!(!follow.is_empty(), "the premise: a follow is prepared");
    assert!(checkpoints.go_back(&mut garrison.engine.world));
    garrison.engine.receive(follow);
    garrison.engine.on_the_frame();
    assert_eq!(garrison.sight().as_deref(), Some("Sight"));
    assert_eq!(garrison.engine.translation(garrison.barrel), PUSHED);

    garrison.engine.settle();
    assert_eq!(garrison.sight().as_deref(), Some("Sight Mk2"));
    assert_eq!(garrison.engine.translation(garrison.barrel), PUSHED);
    assert_eq!(garrison.engine.imprint_problems(), []);
}

/// A stamp nobody edited since the checkpoint has nothing to be followed for.
#[test]
fn a_return_over_stamps_nobody_edited_files_no_follow() {
    let mut garrison = Garrison::new();
    let checkpoints = garrison.engine.checkpoints();
    checkpoints.lay(&mut garrison.engine.world).expect("room");
    garrison.engine.settle();

    assert!(checkpoints.go_back(&mut garrison.engine.world));
    garrison.engine.on_the_frame();

    let resources = &garrison.engine.runtime.resources;
    let follows = resources.get::<Channel<FollowRequest>>();
    assert!(follows.expect("installed with the loads").is_empty());
    assert_eq!(garrison.sight().as_deref(), Some("Sight"));
}
