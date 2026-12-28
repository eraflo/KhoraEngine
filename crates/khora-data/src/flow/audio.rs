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

//! `AudioFlow`: the listener and every playing source, projected into the
//! [`AudioView`] `SpatialMixingLane` mixes.

use khora_core::ecs::entity::EntityId;
use khora_core::math::affine_transform::AffineTransform;
use khora_core::math::Vec3;
use khora_core::sync::RwLockExt;
use khora_core::Runtime;

use crate::assets::SoundData;
use crate::ecs::{
    AudioListener, AudioSource, GlobalTransform, PlaybackState, SemanticDomain, World,
};
use crate::flow::{Flow, Selection};
use crate::register_flow;
use crate::AssetStore;
use khora_core::asset::{AssetHandle, AssetUUID};

pub use super::audio_playback_writeback::{AudioPlaybackUpdate, AudioPlaybackWriteback};

/// Per-source snapshot fed to `SpatialMixingLane::mix`.
#[derive(Debug, Clone)]
pub struct AudioSourceSnapshot {
    /// Origin entity (used to key the writeback).
    pub entity: EntityId,
    /// Sound data the source plays: the store's copy of its sound, or an
    /// empty sound while it names none or its sound has not landed.
    pub handle: AssetHandle<SoundData>,
    /// The uuid the source's sound reference names; `None` when it names none.
    pub sound: Option<AssetUUID>,
    /// World-space position of the source.
    pub position: Vec3,
    /// Linear gain.
    pub volume: f32,
    /// Whether the source loops on end.
    pub looping: bool,
    /// Whether the source starts playing on first encounter.
    pub autoplay: bool,
    /// How much the source matters when it competes for a voice.
    pub priority: u8,
    /// Playback state, copied from the entity's `PlaybackState` each frame.
    ///
    /// The lane's changes go back through [`AudioPlaybackWriteback`].
    pub state: Option<PlaybackState>,
}

/// The listener's pose and a snapshot of every admitted source, published
/// by [`AudioFlow`].
#[derive(Debug, Default, Clone)]
pub struct AudioView {
    /// Number of `AudioSource` components in the world, admitted or not.
    pub source_count: usize,
    /// World-space translation of the first `AudioListener`, if any.
    pub listener_position: Option<Vec3>,
    /// Full affine transform of the first listener (used for spatial
    /// pan / volume math by the mixing lane).
    pub listener_transform: Option<AffineTransform>,
    /// Per-source snapshots consumed by the mixing lane.
    pub sources: Vec<AudioSourceSnapshot>,
}

/// Publishes [`AudioView`], from the audio sources, the first listener and
/// their `GlobalTransform`s.
#[derive(Default)]
pub struct AudioFlow;

impl Flow for AudioFlow {
    type View = AudioView;

    const DOMAIN: SemanticDomain = SemanticDomain::Audio;
    const NAME: &'static str = "audio";
    const ROLE: crate::ecs::Role = crate::ecs::Role::Serves(khora_core::audio::AUDIO);

    /// Keyed by the Audio and Spatial epochs and by the writes to the
    /// store's sounds: a sound that lands is projected the frame it lands.
    fn cache_key(&self, world: &World, runtime: &Runtime) -> Option<u64> {
        let sounds = runtime.resources.get::<AssetStore>().map_or(0, |store| {
            store.store::<SoundData>().read_recovered().writes()
        });
        Some(crate::flow::combine_cache_key([
            world.instance_id(),
            world.domain_epoch(SemanticDomain::Audio),
            world.domain_epoch(SemanticDomain::Spatial),
            sounds,
        ]))
    }

    fn project(&self, world: &World, sel: &Selection, runtime: &Runtime) -> Self::View {
        let sounds = runtime
            .resources
            .get::<AssetStore>()
            .map(AssetStore::store::<SoundData>);
        let sounds = sounds.as_ref().map(|sounds| sounds.read_recovered());
        let source_count = world.query::<&AudioSource>().count();
        let listener = world
            .query::<(&AudioListener, &GlobalTransform)>()
            .next()
            .map(|(_, t)| t.0);
        let listener_position = listener.map(|t| t.translation());

        // The listener is the scene's, scoped or not: a sound previewed is
        // heard from where the scene is heard. The sources are those the
        // family's scope admits.
        let mut sources = Vec::with_capacity(source_count);
        // The entity keys the writeback: the playback update lands on the
        // source it was made for, whichever sources the View leaves out.
        for (entity, source, transform, playing) in world.query::<(
            EntityId,
            &AudioSource,
            &GlobalTransform,
            Option<&PlaybackState>,
        )>() {
            if !sel.admits(entity) {
                continue;
            }
            sources.push(AudioSourceSnapshot {
                entity,
                handle: source
                    .sound
                    .as_ref()
                    .and_then(|sound| sounds.as_ref()?.get(&sound.uuid()).cloned())
                    .unwrap_or_else(AssetHandle::dangling),
                sound: source.sound.as_ref().map(|sound| sound.uuid()),
                position: transform.0.translation(),
                volume: source.volume,
                looping: source.looping,
                autoplay: source.autoplay,
                priority: source.priority,
                state: playing.cloned(),
            });
        }

        AudioView {
            source_count,
            listener_position,
            listener_transform: listener,
            sources,
        }
    }
}

register_flow!(AudioFlow);

// The mixing reads the samples of every sound a source names.
inventory::submit! {
    crate::assets::CpuReaderRegistration::of::<SoundData>(
        "audio_flow",
        crate::residency::Wanted::Named,
    )
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{AssetHandle, AssetUUID};
    use khora_core::ecs::entity::EntityId;
    use khora_core::renderer::light::{DirectionalLight, LightType};
    use khora_core::sync::RwLockExt;
    use khora_core::Runtime;

    use super::AudioFlow;
    use crate::assets::SoundData;
    use crate::ecs::{
        AssetRef, AudioSource, Camera, GlobalTransform, Light, Name, PlaybackState, World,
    };
    use crate::flow::{Flow, Selection};
    use crate::AssetStore;

    /// A runtime holding `store`, as the engine's holds its asset store.
    fn runtime_with(store: &AssetStore) -> Runtime {
        let mut runtime = Runtime::new();
        runtime.resources.insert(store.clone());
        runtime
    }

    /// A one-channel sound of `frames` samples.
    fn sound(frames: usize) -> AssetHandle<SoundData> {
        AssetHandle::new(SoundData {
            samples: vec![0.25; frames],
            channels: 1,
            sample_rate: 48_000,
        })
    }

    /// The sound of the one source a projection of `world` over `runtime` carries.
    fn projected_sound(world: &World, runtime: &Runtime) -> AssetHandle<SoundData> {
        let view = AudioFlow.project(world, &Selection::new(), runtime);
        assert_eq!(view.sources.len(), 1, "one source");
        view.sources[0].handle.clone()
    }

    /// The sources of a fresh projection, in the view's order.
    fn sources(world: &World) -> Vec<EntityId> {
        AudioFlow
            .project(world, &Selection::new(), &Runtime::new())
            .sources
            .iter()
            .map(|source| source.entity)
            .collect()
    }

    /// The cache key of an audio view of `world`, and the sources of a fresh one.
    fn key_and_sources(world: &World) -> (Option<u64>, Vec<EntityId>) {
        (AudioFlow.cache_key(world, &Runtime::new()), sources(world))
    }

    /// **An unchanged key means an unchanged view.**
    ///
    /// A source given a Spatial component moves page there; its sources come out in
    /// another order, so the cached view, in the old one, must not be served.
    #[test]
    fn a_source_moved_by_a_migration_invalidates_the_audio_cache() {
        let mut world = World::new();
        let moved = world.spawn((GlobalTransform::identity(), AudioSource::default()));
        world.spawn((GlobalTransform::identity(), AudioSource::default()));
        world.end_run();
        let (key, before) = key_and_sources(&world);

        world.add_component(moved, Name::new("moved")).expect("add");
        while world.run_compaction(1) > 0 {}

        let (key_after, after) = key_and_sources(&world);
        assert_ne!(after, before, "the sources changed order");
        assert_ne!(
            key_after, key,
            "the projection changed ({before:?} -> {after:?}), the cached view must not be served"
        );
    }

    /// **A component of a domain the view does not read leaves it in the cache**: the
    /// source stays where it is in the domains the view reads.
    #[test]
    fn a_render_component_given_to_a_source_keeps_the_audio_cache() {
        let mut world = World::new();
        let light = Light::new(LightType::Directional(DirectionalLight::default()));
        let lit = world.spawn((GlobalTransform::identity(), AudioSource::default(), light));
        world.spawn((GlobalTransform::identity(), AudioSource::default()));
        world.end_run();
        let before = key_and_sources(&world);

        world
            .add_component(
                lit,
                Camera::new_perspective(std::f32::consts::FRAC_PI_3, 0.1, 100.0),
            )
            .expect("add");
        while world.run_compaction(1) > 0 {}

        assert_eq!(key_and_sources(&world), before);
    }

    /// **The audio view follows a landing sound.**
    ///
    /// The sound a source names lands in the store with no component
    /// written: the flow's cache key changes, so the view that carried no
    /// sound is not served again.
    #[test]
    fn the_audio_view_follows_a_landing_sound() {
        let store = AssetStore::new();
        let runtime = runtime_with(&store);
        let bell = AssetUUID::new_v5("sounds/bell.wav");
        let mut world = World::new();
        world.spawn((
            GlobalTransform::identity(),
            AudioSource::new(AssetRef::Asset(bell)),
        ));
        world.begin_run();
        world.end_run();
        let before = AudioFlow.cache_key(&world, &runtime);

        store
            .store::<SoundData>()
            .write_recovered()
            .insert(bell, sound(64));

        assert_ne!(
            AudioFlow.cache_key(&world, &runtime),
            before,
            "the sound landed: the cached view, without it, must not be served"
        );
    }

    /// **A source is projected with the store's copy of its sound.**
    #[test]
    fn a_source_is_projected_with_its_stored_sound() {
        let store = AssetStore::new();
        let runtime = runtime_with(&store);
        let bell = AssetUUID::new_v5("sounds/bell.wav");
        let copy = sound(64);
        store
            .store::<SoundData>()
            .write_recovered()
            .insert(bell, copy.clone());
        let mut world = World::new();
        world.spawn((
            GlobalTransform::identity(),
            AudioSource::new(AssetRef::Asset(bell)),
        ));

        assert_eq!(
            projected_sound(&world, &runtime),
            copy,
            "the snapshot carries the stored copy"
        );
    }

    /// **The audio view carries the sound a source names.**
    ///
    /// The snapshot's `sound` is the uuid of the source's reference, landed in
    /// the store or not, and `None` for a source that names none.
    #[test]
    fn the_audio_view_carries_the_sound_a_source_names() {
        let store = AssetStore::new();
        let runtime = runtime_with(&store);
        let bell = AssetUUID::new_v5("sounds/bell.wav");
        let missing = AssetUUID::new_v5("sounds/missing.wav");
        store
            .store::<SoundData>()
            .write_recovered()
            .insert(bell, sound(64));
        for (source, named) in [
            (AudioSource::new(AssetRef::Asset(bell)), Some(bell)),
            (AudioSource::new(AssetRef::Asset(missing)), Some(missing)),
            (AudioSource::default(), None),
        ] {
            let mut world = World::new();
            world.spawn((GlobalTransform::identity(), source.clone()));

            let view = AudioFlow.project(&world, &Selection::new(), &runtime);

            assert_eq!(view.sources.len(), 1, "one source");
            assert_eq!(
                view.sources[0].sound, named,
                "{source:?}: the snapshot names the sound its reference names"
            );
        }
    }

    /// **A source whose sound has not landed, or that names none, plays
    /// nothing**: it is projected with an empty sound.
    #[test]
    fn a_source_without_a_stored_sound_is_projected_silent() {
        let store = AssetStore::new();
        let runtime = runtime_with(&store);
        for source in [
            AudioSource::new(AssetRef::Asset(AssetUUID::new_v5("sounds/missing.wav"))),
            AudioSource::default(),
        ] {
            let mut world = World::new();
            world.spawn((GlobalTransform::identity(), source.clone()));

            assert!(
                projected_sound(&world, &runtime).samples.is_empty(),
                "{source:?} plays nothing"
            );
        }
    }

    /// **A sound goes on from where the photo was.**
    ///
    /// Over a sheet one source plays on, another starts and a third ends; wiped, the view
    /// hands each its place as the sheet was laid, and is not served from the cache.
    #[test]
    fn a_sound_goes_on_from_where_the_photo_was() {
        let bell = AssetUUID::new_v5("sounds/bell.wav");
        let places = |world: &World| -> Vec<(EntityId, Option<PlaybackState>)> {
            let view = AudioFlow.project(world, &Selection::new(), &Runtime::new());
            let sources = view.sources.into_iter();
            sources
                .map(|source| (source.entity, source.state))
                .collect()
        };
        let mut world = World::new();
        let sources = [Some(100.0), None, Some(300.0)].map(|cursor| {
            let source = AudioSource::new(AssetRef::Asset(bell));
            let entity = world.spawn((GlobalTransform::identity(), source));
            if let Some(cursor) = cursor {
                let state = PlaybackState::at(bell, cursor);
                world.add_component(entity, state).expect("new");
            }
            entity
        });
        let then = places(&world);
        world.lay_sheet();

        world.end_run();
        assert!(world.set_component(sources[0], PlaybackState::at(bell, 900.0)));
        let started = PlaybackState::at(bell, 20.0);
        world.add_component(sources[1], started).expect("new");
        assert!(world.set_component(sources[2], PlaybackState::ended(bell, 400.0)));
        world.end_run();
        assert_ne!(places(&world), then, "the premise: they played on");
        let (played, _) = key_and_sources(&world);
        world.wipe_sheet().expect("a sheet is laid");

        assert_eq!(places(&world), then);
        assert_ne!(key_and_sources(&world).0, played, "the view is made again");
    }
}
