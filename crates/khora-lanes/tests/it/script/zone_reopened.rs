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

//! **A script finds again whom it named**, once the zone that was away is back: in a field, and
//! in a local of a body stopped at an `await`.

use std::collections::BTreeSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_core::lane::OutputDeck;
use khora_core::scene::SceneFile;
use khora_core::script::{EventQueue, ScriptEvent, ScriptValue};
use khora_core::Runtime;
use khora_data::ecs::{Name, Transform, World};
use khora_data::flow::{Flow, FlowContext, ScriptFlow};
use khora_data::scene::{
    capture_world, prepare_zone_with, write_scene_file, CompactEncoding, Identity, NoLevels,
    NoStamps, ZoneOpening, ZoneSheet,
};
use khora_lanes::script::ScriptRuntime;

use super::declared_behaviors::{attach, declared, key, write_back};
use super::script_lane_run::{run_lane, LaneFrame};

const MODULE: &str = "zone_reopened.erg";

/// A guard that remembers, a second later, whom it aimed at when told to.
const SOURCE: &str = "behavior Guard {
    Entity? target;
    Entity? remembered;
    async void Remember() { Entity? at = target; await 1.0s; remembered = at; }
    on Go() { Remember(); }
}
event Go;";

/// How long a frame lasts, in seconds; and frames enough for a second to pass.
const FRAME: f32 = 0.25;
const A_SECOND: usize = 8;

/// A world run frame by frame, with one zone to leave and come back to.
struct Game {
    world: World,
    flow: ScriptFlow,
    scripts: ScriptRuntime,
    /// The zone's level: nothing, all that is there is made in play.
    level: Arc<SceneFile>,
}

impl Game {
    fn new() -> Self {
        let level = capture_world(&World::new()).expect("an empty world captures");
        let level = write_scene_file(&level, &CompactEncoding).expect("an empty level writes");
        let (world, scripts) = declared(MODULE, SOURCE);
        Self {
            world,
            flow: ScriptFlow::default(),
            scripts,
            level: Arc::new(level),
        }
    }

    fn wood() -> ZoneId {
        ZoneId::named("wood")
    }

    /// Makes an entity called `name`, in the wood or in the game itself.
    fn make(&mut self, name: &str, is_in_the_wood: bool) -> EntityId {
        self.world.set_active_zone(is_in_the_wood.then(Self::wood));
        let made = self.world.spawn((Transform::identity(), Name::new(name)));
        self.world.set_active_zone(None);
        made
    }

    /// Makes `entity` a guard aiming at `target`.
    fn guard(&mut self, entity: EntityId, target: EntityId) {
        let aimed = ("target".to_owned(), ScriptValue::Entity(target));
        attach(&mut self.world, entity, "Guard", &[aimed]);
    }

    fn frame(&mut self) {
        let runtime = Runtime::default();
        let ctx = FlowContext {
            resumed: false,
            scope: None,
        };
        let selection = self.flow.select(&self.world, &runtime, ctx);
        let mut view = self.flow.project(&self.world, &selection, &runtime);
        view.delta_seconds = FRAME;
        let mut deck = OutputDeck::new();
        run_lane(LaneFrame::of(&view), &mut self.scripts, u64::MAX, &mut deck);
        write_back(&mut self.world, self.scripts.last_report());
    }

    fn frames(&mut self, many: usize) {
        for _ in 0..many {
            self.frame();
        }
    }

    /// Tells `guard` to remember whom it aims at, and plays until its body waits.
    fn tell(&mut self, guard: EntityId) {
        self.frame();
        let mut mail: EventQueue = self.scripts.take_pending();
        mail.push(ScriptEvent::new(guard, "Go"));
        self.scripts.set_pending(mail);
        self.frame();
        assert_eq!(self.held(guard, "remembered"), None, "it waits");
    }

    /// Returns whom the field `name` of `guard` names.
    #[track_caller]
    fn held(&self, guard: EntityId, name: &str) -> Option<EntityId> {
        let row = self.world.declared_row(guard, key(&self.world, "Guard"));
        let row = row.expect("it is a guard");
        let held = row.into_iter().find(|(field, _)| field == name);
        match held.expect("a field of it").1 {
            ScriptValue::Entity(whom) => Some(whom),
            ScriptValue::Null => None,
            held => panic!("`{name}` holds {held:?}"),
        }
    }

    /// Leaves the wood; returns what it kept, written.
    fn leave(&mut self) -> ZoneSheet {
        let gone = self.world.take_zone_out(Self::wood());
        let directory = self.world.directory();
        let sheet = ZoneSheet::of(
            &gone,
            AssetUUID::new_v5("levels/wood.kscene"),
            Arc::clone(&self.level),
            Arc::new(NoStamps),
            directory,
        );
        drop(gone);
        sheet.write().expect("it is written");
        sheet
    }

    /// Opens the wood over what it kept.
    #[track_caller]
    fn reopen(&mut self, sheet: &ZoneSheet) {
        let (catalog, hold) = (self.world.load_catalog(), self.world.hold_reservations());
        let directory = self.world.directory();
        let opening = ZoneOpening {
            zone: Self::wood(),
            level: AssetUUID::new_v5("levels/wood.kscene"),
            file: &self.level,
            sheet: Some(sheet),
            had: &BTreeSet::new(),
            directory: &directory,
            away: &[],
            levels: &NoLevels,
            without: &[],
        };
        let read = prepare_zone_with(&catalog, hold, opening, &NoStamps);
        let (prepared, said) = read.unwrap_or_else(|failed| panic!("the wood reads: {failed}"));
        assert_eq!(said, []);
        prepared.commit(&mut self.world, Identity::Keep);
    }
}

/// **A guard come back with its zone aims at whom it did**, and its body, stopped as the zone
/// was left, remembers them once it goes on.
#[test]
fn a_script_field_and_a_suspended_body_wake() {
    let mut game = Game::new();
    let player = game.make("Player", false);
    let guard = game.make("Guard", true);
    let mate = game.make("Mate", true);
    game.guard(guard, player);
    game.guard(mate, guard);
    game.tell(guard);
    game.tell(mate);

    let sheet = game.leave();
    game.frames(A_SECOND);
    game.reopen(&sheet);

    assert!(game.world.contains(guard) && game.world.contains(mate));
    let aimed = [guard, mate].map(|one| game.held(one, "target"));
    assert_eq!(aimed, [Some(player), Some(guard)]);
    game.frames(A_SECOND);
    let remembered = [guard, mate].map(|one| game.held(one, "remembered"));
    assert_eq!(remembered, [Some(player), Some(guard)]);
}

/// **A guard of the game finds again the door it named**, whether its body went on while the
/// door was away or after.
#[test]
fn a_script_of_the_game_names_a_door_that_sleeps() {
    for goes_on_meanwhile in [false, true] {
        let mut game = Game::new();
        let guard = game.make("Guard", false);
        let door = game.make("Door", true);
        game.guard(guard, door);
        game.tell(guard);

        let sheet = game.leave();
        if goes_on_meanwhile {
            game.frames(A_SECOND);
            assert_eq!(game.held(guard, "remembered"), Some(door));
        }
        assert_eq!(game.held(guard, "target"), Some(door));
        game.reopen(&sheet);
        game.frames(A_SECOND);

        assert!(game.world.contains(door), "it is back under its id");
        let held = ["target", "remembered"].map(|name| game.held(guard, name));
        assert_eq!(held, [Some(door); 2], "meanwhile: {goes_on_meanwhile}");
    }
}
