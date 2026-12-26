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

//! Auto-registration of [`Flow`](super::Flow) implementations via `inventory`.

use khora_core::lane::LaneBus;
use khora_core::Runtime;

use crate::ecs::{ComponentKey, Role, SemanticDomain, World};
use crate::flow::FlowContext;

/// A [`Flow`](super::Flow)'s registration, submitted by
/// [`register_flow!`](crate::register_flow).
///
/// Type-erased, since a Flow has an associated `View`: its `run` function owns
/// the Flow's instance and publishes the View into the [`LaneBus`].
pub struct FlowRegistration {
    /// Stable identifier — matches `Flow::NAME`.
    pub name: &'static str,
    /// Domain this Flow serves — matches `Flow::DOMAIN`.
    pub domain: SemanticDomain,
    /// Whose work it projects for — matches `Flow::ROLE`.
    pub role: Role,
    /// Trampoline that runs select + project and publishes the View.
    pub run: fn(&mut World, &mut LaneBus, &Runtime, FlowContext),
    /// Components this Flow watches for change, by key.
    ///
    /// The `World` records each as observed ([`World::observe`]); the runner
    /// keeps the Flow's last-seen tick.
    pub observes: &'static [fn() -> ComponentKey],
}

inventory::collect!(FlowRegistration);

/// Runs `flow` once, republishing its cached view while its key is unchanged.
///
/// The body of the [`register_flow!`](crate::register_flow) trampoline. `cache` holds the last
/// published `(key, view)`, keyed by [`Flow::cache_key`](super::Flow::cache_key);
/// a `None` key clears it, so a stale view is never served.
pub fn run_flow_cached<F: super::Flow>(
    flow: &mut F,
    cache: &mut Option<(u64, F::View)>,
    world: &mut World,
    bus: &mut LaneBus,
    runtime: &Runtime,
    ctx: FlowContext,
) {
    // A view projected within one scope is not the view of another, nor of
    // the same scope once the marker moved: the scope and the entities it
    // admits are part of every key. The marker may live in any domain, so no
    // epoch the Flow folds is sure to move with it.
    let key = flow.cache_key(world, runtime).map(|key| match ctx.scope {
        None => key,
        Some(scope) => {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            scope.hash(&mut hasher);
            let mut admitted = world.holders(scope);
            admitted.sort_by_key(|entity| (entity.index, entity.generation));
            for entity in admitted {
                (entity.index, entity.generation).hash(&mut hasher);
            }
            super::combine_cache_key([key, hasher.finish()])
        }
    });
    if let (Some(k), Some((cached_key, cached_view))) = (key, cache.as_ref()) {
        if k == *cached_key {
            bus.publish(cached_view.clone());
            return;
        }
    }

    let sel = flow.select(world, runtime, ctx);
    let view = flow.project(world, &sel, runtime);
    *cache = key.map(|k| (k, view.clone()));
    bus.publish(view);
}

/// Registers a Flow with the standard trampoline: one static instance and its
/// view cache.
///
/// # Example
///
/// ```rust,ignore
/// use khora_data::flow::register_flow;
///
/// pub struct MyFlow { /* ... */ }
/// impl khora_data::flow::Flow for MyFlow { /* ... */ }
///
/// register_flow!(MyFlow);
/// // A Flow watching components for change names their types:
/// register_flow!(MyWatchingFlow, observes = [UiText]);
/// ```
#[macro_export]
macro_rules! register_flow {
    ($flow_ty:ty) => {
        $crate::register_flow!($flow_ty, observes = []);
    };
    ($flow_ty:ty, observes = [$($observed:ty),* $(,)?]) => {
        const _: () = {
            fn run_flow(
                world: &mut $crate::ecs::World,
                bus: &mut $crate::__core::lane::LaneBus,
                runtime: &$crate::__core::Runtime,
                ctx: $crate::flow::FlowContext,
            ) {
                use std::sync::{Mutex, OnceLock};
                // The flow instance and its view cache live together behind
                // the same lock: the cached `(key, view)` of the previously
                // published view, reused when `Flow::cache_key` matches.
                type FlowState = (
                    $flow_ty,
                    Option<(u64, <$flow_ty as $crate::flow::Flow>::View)>,
                );
                static INSTANCE: OnceLock<Mutex<FlowState>> = OnceLock::new();
                let mut state = INSTANCE
                    .get_or_init(|| Mutex::new((<$flow_ty as Default>::default(), None)))
                    .lock()
                    .expect("Flow mutex poisoned");
                let (flow, cache) = &mut *state;
                $crate::flow::run_flow_cached(flow, cache, world, bus, runtime, ctx);
            }
            $crate::__inventory::submit! {
                $crate::flow::FlowRegistration {
                    name: <$flow_ty as $crate::flow::Flow>::NAME,
                    domain: <$flow_ty as $crate::flow::Flow>::DOMAIN,
                    role: <$flow_ty as $crate::flow::Flow>::ROLE,
                    run: run_flow,
                    observes: &[$($crate::ecs::ComponentKey::of::<$observed>),*],
                }
            }
        };
    };
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use khora_core::asset::{AssetUUID, Material};
    use khora_core::ecs::entity::EntityId;
    use khora_core::lane::LaneBus;
    use khora_core::math::Vec3;
    use khora_core::renderer::api::gpu_scene::Mesh;
    use khora_core::renderer::light::{DirectionalLight, LightType};
    use khora_core::Runtime;

    use crate::ecs::{
        AssetRef, AudioListener, AudioSource, Camera, Component, GlobalTransform, Light, Name,
        PlaybackState, RigidBody, Role, SemanticDomain, World,
    };
    use crate::flow::{
        combine_cache_key, AudioFlow, AudioView, Flow, FlowContext, RenderFlow, Selection,
        ShadowFlow,
    };

    /// Minimal view carrying the projection count of the flow that built it.
    #[derive(Debug, Clone, PartialEq)]
    struct CountedView {
        projections: usize,
    }

    /// A cached test flow keyed like `AudioFlow`, on the Audio and Spatial
    /// epochs.
    ///
    /// Counts how many times `project` runs.
    #[derive(Default)]
    struct CountedFlow {
        projections: AtomicUsize,
    }

    impl Flow for CountedFlow {
        type View = CountedView;

        const DOMAIN: SemanticDomain = SemanticDomain::Audio;
        const NAME: &'static str = "counted_test";
        const ROLE: Role = Role::Upkeep;

        fn cache_key(&self, world: &World, _runtime: &Runtime) -> Option<u64> {
            Some(combine_cache_key([
                world.instance_id(),
                world.domain_epoch(SemanticDomain::Audio),
                world.domain_epoch(SemanticDomain::Spatial),
            ]))
        }

        fn project(&self, _world: &World, _sel: &Selection, _runtime: &Runtime) -> CountedView {
            CountedView {
                projections: self.projections.fetch_add(1, Ordering::Relaxed) + 1,
            }
        }
    }

    /// Flow that keeps the default `cache_key` (`None`) — never cached.
    #[derive(Default)]
    struct UncachedFlow {
        projections: AtomicUsize,
    }

    impl Flow for UncachedFlow {
        type View = CountedView;

        const DOMAIN: SemanticDomain = SemanticDomain::Audio;
        const NAME: &'static str = "uncached_test";
        const ROLE: Role = Role::Upkeep;

        fn project(&self, _world: &World, _sel: &Selection, _runtime: &Runtime) -> CountedView {
            CountedView {
                projections: self.projections.fetch_add(1, Ordering::Relaxed) + 1,
            }
        }
    }

    /// A small deterministic generator.
    struct Lcg(u64);
    impl Lcg {
        fn below(&mut self, below: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) as usize) % below
        }
    }

    /// Takes `C` off `entity` if it holds one, gives it `value` otherwise.
    fn toggle<C: Component>(world: &mut World, entity: EntityId, value: C) {
        if world.remove_component::<C>(entity).is_err() {
            world.add_component(entity, value).expect("not held");
        }
    }

    /// Changes `world` in one domain, whichever the views read or not; returns what it did.
    fn change_one_domain(world: &mut World, rng: &mut Lcg, step: usize) -> String {
        let live: Vec<EntityId> = world.iter_entities().collect();
        let place = GlobalTransform::at_position(Vec3::new(step as f32, 1.0, 2.0));
        let sun = Light::new(LightType::Directional(DirectionalLight::default()));
        let mesh = AssetRef::<Mesh>::Asset(AssetUUID::new());
        let operation = rng.below(20);
        if operation < 4 || live.is_empty() {
            match rng.below(4) {
                0 => world.spawn((place, mesh)),
                1 => world.spawn((place, sun, AudioSource::default())),
                2 => world.spawn((
                    place,
                    Camera::new_perspective(1.0, 0.1, 50.0),
                    AudioListener,
                )),
                _ => world.spawn((RigidBody::default(), Name::new("body"))),
            };
            return "spawn".to_owned();
        }
        let entity = live[rng.below(live.len())];
        match operation {
            4 => toggle(world, entity, place),
            5 => toggle(world, entity, Name::new("named")),
            6 => toggle(world, entity, mesh),
            7 => toggle(
                world,
                entity,
                AssetRef::<Box<dyn Material>>::Asset(AssetUUID::new()),
            ),
            8 => toggle(world, entity, sun),
            9 => toggle(world, entity, Camera::new_perspective(1.0, 0.1, 50.0)),
            10 => toggle(world, entity, AudioSource::default()),
            11 => toggle(world, entity, AudioListener),
            12 => toggle(world, entity, PlaybackState::at(AssetUUID::new(), 1.0)),
            13 => toggle(world, entity, RigidBody::default()),
            14 => {
                world.set_component(entity, place);
            }
            15 => {
                world.despawn(entity);
            }
            16 => {
                let _ = world.remove_component_domain::<Light>(entity);
            }
            17 => {
                let _ = world.remove_component_domain::<GlobalTransform>(entity);
            }
            _ => {
                world.run_compaction(1);
            }
        }
        format!("{operation} on {entity:?}")
    }

    /// `flow`'s key on `world`, and its view written out by `shown`.
    fn key_and_view<F: Flow>(flow: &F, world: &World, shown: fn(F::View) -> String) -> [String; 2] {
        let runtime = Runtime::new();
        let key = flow.cache_key(world, &runtime);
        let view = flow.project(world, &Selection::new(), &runtime);
        [format!("{key:?}"), shown(view)]
    }

    #[test]
    fn a_cached_view_is_what_a_projection_would_be_whatever_domain_changed() {
        let views = |world: &World| {
            [
                key_and_view(&RenderFlow, world, |view| {
                    let meshes: Vec<_> = view
                        .meshes
                        .iter()
                        .map(|mesh| (mesh.transform, mesh.mesh, mesh.material))
                        .collect();
                    format!("{meshes:?} {:?} {:?}", view.lights, view.views)
                }),
                key_and_view(&ShadowFlow, world, |view| {
                    let mut matrices: Vec<_> = view.matrices.into_iter().collect();
                    matrices.sort_by_key(|(light, _)| *light);
                    format!("{} {matrices:?}", view.light_count)
                }),
                key_and_view(&AudioFlow, world, |view| format!("{view:?}")),
            ]
        };
        let mut kept = [0; 3];
        for seed in 0..32 {
            let mut rng = Lcg(seed);
            let mut world = World::new();
            let mut before = views(&world);
            for step in 0..200 {
                let done = change_one_domain(&mut world, &mut rng, step);
                let after = views(&world);
                for (flow, name) in ["render", "shadow", "audio"].iter().enumerate() {
                    let ([key, view], [key_after, view_after]) = (&before[flow], &after[flow]);
                    if key == key_after {
                        kept[flow] += 1;
                        assert_eq!(view, view_after, "seed {seed}, step {step}, {done}: {name}");
                    }
                }
                before = after;
                world.end_run();
            }
        }
        assert!(
            kept.iter().all(|kept| *kept > 500),
            "too few changes left a view cached: {kept:?}"
        );
    }

    #[test]
    fn cached_flow_republishes_without_reprojecting_when_world_is_unchanged() {
        let mut world = World::new();
        let runtime = Runtime::new();
        let mut flow = CountedFlow::default();
        let mut cache = None;

        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        assert_eq!(flow.projections.load(Ordering::Relaxed), 1);
        assert_eq!(
            bus.get::<CountedView>(),
            Some(&CountedView { projections: 1 })
        );

        // Nothing mutated the world: the second run must republish the
        // cached view instead of projecting again.
        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        assert_eq!(
            flow.projections.load(Ordering::Relaxed),
            1,
            "unchanged world must not re-run project"
        );
        assert_eq!(
            bus.get::<CountedView>(),
            Some(&CountedView { projections: 1 }),
            "the cached view must still be published into the fresh bus"
        );
    }

    #[test]
    fn cached_flow_reprojects_after_a_domain_mutation() {
        let mut world = World::new();
        let runtime = Runtime::new();
        let mut flow = CountedFlow::default();
        let mut cache = None;

        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        assert_eq!(flow.projections.load(Ordering::Relaxed), 1);

        // Mutate the Audio domain — the key changes, the cache must miss.
        world.spawn(AudioListener);

        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        assert_eq!(
            flow.projections.load(Ordering::Relaxed),
            2,
            "a mutated domain must invalidate the cached view"
        );
        assert_eq!(
            bus.get::<CountedView>(),
            Some(&CountedView { projections: 2 })
        );
    }

    /// Handing out `&mut` access is not a write.
    ///
    /// A cached flow keyed on the domain epochs keeps its view while its
    /// components are only read through `get_mut` and `query_mut`, and
    /// re-projects once one is written.
    #[test]
    fn cached_flow_keeps_its_view_when_access_is_handed_out_but_nothing_is_written() {
        let mut world = World::new();
        let runtime = Runtime::new();
        let mut flow = CountedFlow::default();
        let mut cache = None;
        let listener = world.spawn(AudioListener);
        world.spawn(AudioSource::default());

        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        assert_eq!(flow.projections.load(Ordering::Relaxed), 1);
        // The clock moves past the setup, as it does between runs.
        world.end_run();

        assert!(world.get_mut::<AudioListener>(listener).is_some());
        let sources = world.query_mut::<&mut AudioSource>().count();
        assert_eq!(sources, 1);

        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        assert_eq!(
            flow.projections.load(Ordering::Relaxed),
            1,
            "access handed out with no write must not invalidate the cached view"
        );

        *world
            .get_mut::<AudioListener>(listener)
            .expect("the listener is there") = AudioListener;

        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        assert_eq!(
            flow.projections.load(Ordering::Relaxed),
            2,
            "a write of the flow's domain must invalidate the cached view"
        );
    }

    #[test]
    fn uncached_flow_reprojects_every_run() {
        let mut world = World::new();
        let runtime = Runtime::new();
        let mut flow = UncachedFlow::default();
        let mut cache = None;

        for expected in 1..=3 {
            let mut bus = LaneBus::new();
            super::run_flow_cached(
                &mut flow,
                &mut cache,
                &mut world,
                &mut bus,
                &runtime,
                FlowContext::default(),
            );
            assert_eq!(flow.projections.load(Ordering::Relaxed), expected);
            assert!(
                cache.is_none(),
                "a `None` key must never populate the cache"
            );
        }
    }

    #[test]
    fn audio_flow_is_never_stale_after_an_audio_source_insert() {
        let mut world = World::new();
        let runtime = Runtime::new();
        let mut flow = AudioFlow;
        let mut cache = None;

        // Prime the cache with an empty scene.
        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        let view = bus.get::<AudioView>().expect("AudioFlow publishes a view");
        assert_eq!(view.source_count, 0);

        // Insert an AudioSource: the next run must re-project, not serve
        // the cached (now outdated) view.
        world.spawn(AudioSource::default());

        let mut bus = LaneBus::new();
        super::run_flow_cached(
            &mut flow,
            &mut cache,
            &mut world,
            &mut bus,
            &runtime,
            FlowContext::default(),
        );
        let view = bus.get::<AudioView>().expect("AudioFlow publishes a view");
        assert_eq!(
            view.source_count, 1,
            "the published view must reflect the inserted AudioSource"
        );
    }
}
