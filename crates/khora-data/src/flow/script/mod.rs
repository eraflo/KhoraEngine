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

//! [`ScriptFlow`]: everything a behavior may read this frame, the read half of
//! the script bridge ([`script_commands`] is the write half). What is not
//! projected here is not reachable from a script.
//!
//! [`script_commands`]: crate::ecs::systems::script_commands

use khora_core::ecs::entity::EntityId;
use khora_core::math::{Quaternion, Vec3};
use khora_core::projection::Interest;
use khora_core::script::{ScriptReads, ScriptSnapshot, ScriptValue};
use khora_core::Runtime;

use super::behaviors::{Companions, Pairs};
use crate::ecs::{ComponentKey, SemanticDomain, World};
use crate::flow::{Flow, FlowContext, Selection};
use crate::register_flow;

/// A distinct behavior appearing in the scene.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScriptProgram {
    /// The module, relative to the script root.
    pub module: String,
    /// The behavior's name within it.
    pub behavior: String,
}

/// One entity running one behavior.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptInstance {
    /// The entity the behavior is attached to.
    pub entity: EntityId,

    /// Index into [`ScriptView::programs`].
    pub program: u32,

    /// What the world holds for this instance, only the first frame it appears.
    ///
    /// The authored fields and, apart, what was observed of it before; the
    /// lane composes them.
    pub arrival: Option<ScriptArrival>,

    /// The behavior's component row this frame, its fields by name.
    ///
    /// Handed over every frame, so the lane takes a field written outside it
    /// since: an edit during play, another script's write.
    pub row: Vec<(String, ScriptValue)>,

    /// Where the entity is, this frame.
    ///
    /// Carried because the lane has no `World` to look it up in, and reading
    /// its own position is what a behavior does most.
    pub translation: Vec3,
    /// How the entity is oriented, this frame.
    pub rotation: Quaternion,
    /// The entity's scale, this frame.
    pub scale: Vec3,
}

/// What an instance brings the first frame it appears.
///
/// The authored starting values and the observed state are handed over apart;
/// the lane decides how they combine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScriptArrival {
    /// The fields its component holds as it arrives.
    pub fields: Vec<(String, ScriptValue)>,
    /// What was observed of this behavior before — its state companion — if
    /// the entity holds one.
    pub observed: Option<ScriptSnapshot>,
}

/// Everything the script lane may read this frame.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ScriptView {
    /// The seconds since the previous frame.
    ///
    /// Carried because the lane has no `Runtime` to read it from. It is what
    /// `every` and `after` count down.
    pub delta_seconds: f32,

    /// The fixed simulation steps this frame took, as the frame's `Time`
    /// publishes them: how many times a `FixedUpdate` is called.
    pub fixed_steps: u32,
    /// The fixed simulation step, in seconds: what a `FixedUpdate` is given.
    pub fixed_delta_seconds: f32,

    /// Whether the scripts run this frame after frames they did not, as on an
    /// editor's Play.
    ///
    /// What left meanwhile is forgotten, not bid farewell.
    pub resumed: bool,
    /// Whether the world went back to an earlier moment since the last frame scripts ran.
    ///
    /// Every instance is forgotten without a farewell, then arrives as after a load.
    pub starts_over: bool,
    /// The instances that left the scripting family's scope this frame, or the
    /// world with their zone, by entity and behavior.
    ///
    /// Not despawned: forgotten, not bid farewell.
    pub left_scope: Vec<(EntityId, String)>,
    /// The distinct behaviors in the scene, referenced by index.
    ///
    /// Listed once, so a thousand instances of one behavior copy no string
    /// per frame.
    pub programs: Vec<ScriptProgram>,
    /// Every entity running one, in a stable order.
    pub instances: Vec<ScriptInstance>,
    /// What the player is holding, this frame.
    ///
    /// Projected because the lane declares no `InputMap` to ask.
    pub input: khora_core::platform::InputSnapshot,
    /// The components some loaded program reads, projected for this frame —
    /// empty when nothing reads.
    pub components: std::sync::Arc<khora_core::script::ComponentProjection>,
}

impl ScriptView {
    /// Returns the program an instance runs.
    pub fn program_of(&self, instance: &ScriptInstance) -> Option<&ScriptProgram> {
        self.programs.get(instance.program as usize)
    }

    /// Returns how many behaviors will run this frame.
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    /// Returns whether nothing will run.
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }
}

/// Publishes [`ScriptView`]: the behavior instances, the frame's clock and
/// input, and the components loaded programs read.
#[derive(Default)]
pub struct ScriptFlow {
    /// Whether this run starts the scripts over, as the substrate said.
    ///
    /// Nothing is remembered while the flow is skipped: an entity seen before
    /// carries on when the scripts resume, one that appeared meanwhile arrives.
    resumed: bool,
    /// When the world last went back to a photo, as last seen.
    returned_at: crate::ecs::Tick,
    /// Whether it did since the last run: every pair then arrives as after a load.
    starts_over: bool,
    /// The `(entity, behavior)` pairs a behavior's component attaches, as
    /// last seen.
    ///
    /// Kept here because only the flow sees every frame's entity set. Replaced,
    /// not extended, so a despawned entity is forgotten and a recycled index is
    /// a newcomer again.
    attached: Pairs,
    /// The attached pairs whose entity held the behavior's state companion
    /// last frame.
    ///
    /// One that holds it no more was detached and attached again between two
    /// frames, and arrives afresh.
    with_state: Pairs,
    /// The pairs attached for the first time this frame, computed in
    /// `select` for `project` — which is `&self` and cannot work it out.
    attached_newcomers: Pairs,
    /// The pairs that left the family's scope, or the world with their zone, this frame.
    ///
    /// Forgotten, not bid farewell: they were not despawned.
    left_scope: Vec<(EntityId, String)>,
    /// The pairs outside the scope since they left it, still attached.
    ///
    /// One that comes back arrives afresh: the companion its last run in the
    /// scope left is not a save it is loaded from.
    out_of_scope: Pairs,
    /// The newcomers this frame that are such a return, computed in `select`.
    returning: Pairs,
    /// Each behavior's state companion, resolved in `select` for `project`.
    companions: Companions,
    /// Every pair a component attaches this frame, in the scope or not.
    everywhere: Pairs,
    /// Last frame's `attached`, emptied and filled again, so a frame
    /// allocates no set.
    spare_attached: Pairs,
    /// Last frame's `with_state`, emptied and filled again, so a frame
    /// allocates no set.
    spare_with_state: Pairs,
}

impl Flow for ScriptFlow {
    type View = ScriptView;
    const DOMAIN: SemanticDomain = SemanticDomain::Script;
    const NAME: &'static str = "script";
    const ROLE: crate::ecs::Role = crate::ecs::Role::Serves(khora_core::script::SCRIPT);

    fn select(&mut self, world: &World, _runtime: &Runtime, ctx: FlowContext) -> Selection {
        self.resumed = ctx.resumed;
        self.starts_over = world.returned_at() != self.returned_at;
        if self.starts_over {
            self.returned_at = world.returned_at();
            self.attached.clear();
            self.with_state.clear();
            self.out_of_scope.clear();
        }
        let selection = Selection::new().within(world, ctx.scope);
        let mut with_state = std::mem::take(&mut self.spare_with_state);
        super::behaviors::attached(
            world,
            &mut self.everywhere,
            &mut with_state,
            &mut self.companions,
        );
        let everywhere = &self.everywhere;
        // Only what the scope admits is attached for the family; what it
        // stops admitting while still attached left the scope, as what is
        // gone with its zone did, and what it starts admitting arrives.
        let mut attached = std::mem::take(&mut self.spare_attached);
        attached.clear();
        attached.extend(
            everywhere
                .iter()
                .filter(|(entity, _)| selection.admits(*entity)),
        );
        let left: Vec<_> = self
            .attached
            .iter()
            .filter(|pair| {
                !attached.contains(*pair)
                    && (everywhere.contains(*pair) || world.left_with_its_zone(pair.0))
            })
            .copied()
            .collect();
        self.returning.clear();
        self.returning.extend(
            attached
                .iter()
                .filter(|pair| !self.attached.contains(*pair) && self.out_of_scope.contains(*pair)),
        );
        self.out_of_scope.extend(left.iter().copied());
        self.out_of_scope
            .retain(|pair| everywhere.contains(pair) && !attached.contains(pair));
        self.left_scope = named(world, left);
        self.attached_newcomers.clear();
        self.attached_newcomers
            .extend(attached.iter().filter(|pair| {
                !self.attached.contains(*pair)
                    || (self.with_state.contains(*pair) && !with_state.contains(*pair))
            }));
        self.spare_attached = std::mem::replace(&mut self.attached, attached);
        self.spare_with_state = std::mem::replace(&mut self.with_state, with_state);
        selection
    }

    fn project(&self, world: &World, sel: &Selection, runtime: &Runtime) -> Self::View {
        // The frame's clock: its delta, and the fixed steps it took for a
        // script's `FixedUpdate` — none without a clock.
        let (delta_seconds, fixed_steps, fixed_delta_seconds) = runtime
            .resources
            .get::<khora_core::time::SharedTime>()
            .and_then(|time| {
                time.read().ok().map(|time| {
                    (
                        time.delta_seconds,
                        time.fixed_steps,
                        time.fixed_delta_seconds,
                    )
                })
            })
            .unwrap_or((0.0, 0, 0.0));
        let mut view = ScriptView {
            delta_seconds,
            fixed_steps,
            fixed_delta_seconds,
            // Snapshotted under the lock and released: the lane may run on a
            // pool thread, and handing it anything that borrows the map would
            // hold the lock for the length of a frame's scripting.
            input: runtime
                .resources
                .get::<std::sync::Arc<std::sync::Mutex<khora_core::platform::InputMap>>>()
                .and_then(|map| map.lock().ok().map(|map| map.snapshot()))
                .unwrap_or_default(),
            ..Default::default()
        };
        view.resumed = self.resumed;
        view.starts_over = self.starts_over;

        // Only what the demand wants — the installed programs' reads and an
        // incoming module's — and nothing at all when nothing is wanted: a
        // projection is a copy of every column it names.
        let reads = runtime
            .resources
            .get::<std::sync::Arc<Interest<ScriptReads>>>()
            .map(|demand| demand.wanted())
            .unwrap_or_default();
        if !reads.is_empty() {
            view.components = std::sync::Arc::new(world.project_components(&reads));
        }

        view.left_scope = self.left_scope.clone();
        super::behaviors::project_behaviors(
            world,
            sel,
            &self.attached_newcomers,
            &self.returning,
            &self.companions,
            &mut view,
        );
        view
    }

    // Uncached: the projection reads every entity's `Transform`, which moves
    // every frame the game is not paused, so a key would miss while still
    // costing the hash.
}

register_flow!(ScriptFlow);

/// Returns the instances `left` by entity and behavior name, in entity order.
fn named(world: &World, left: Vec<(EntityId, ComponentKey)>) -> Vec<(EntityId, String)> {
    let components = world.components();
    let mut named: Vec<(EntityId, String)> = left
        .into_iter()
        .filter_map(|(entity, key)| Some((entity, components.vtable(key)?.name.to_string())))
        .collect();
    named.sort_by(|(a, x), (b, y)| (a.index, a.generation, x).cmp(&(b.index, b.generation, y)));
    named
}

#[cfg(test)]
mod tests;
