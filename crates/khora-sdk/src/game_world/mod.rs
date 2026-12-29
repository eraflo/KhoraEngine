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

//! [`GameWorld`], the game's typed facade over the ECS world, and its game saves.

use std::any::TypeId;
use std::sync::Arc;

use khora_core::asset::{Asset, AssetHandle, AssetUUID, InlineMaterial, Material};
use khora_core::ecs::entity::EntityId;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::script::ScriptValue;
use khora_core::sync::RwLockExt;
use khora_data::assets::{AssetPins, AssetValueRegistration, SavedLocalSource};
use khora_data::ecs::{
    AssetRef, Camera, Component, ComponentBundle, ComponentKey, GlobalTransform, Mut, Query,
    QueryMut, ReadOnlyWorldQuery, RowError, ScriptRole, Transform, World, WorldQuery,
};
use khora_data::scene::record::ReportEntry;
use khora_data::scene::saving::{GameSave, SaveTicket};
use khora_data::scene::{NoStamps, StampSource};
use khora_data::AssetStore;
use khora_io::checkpoints::{CheckpointConfig, CheckpointHub};
use khora_io::game_saves::{GameSaveHub, GameSaveOutcome};
use khora_io::levels::LevelSource;
use khora_io::scene_loads::SceneLoadHub;
use khora_io::serialization::{SerializationService, SerializationServiceError};

use crate::{UnregisteredAsset, UnregisteredReason};

mod checkpoints;
mod loads;
mod zones;

/// Why [`GameWorld::add_declared_component`] attached nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclaredComponentError {
    /// No component a script declares now has this name.
    ///
    /// It may name a Rust component, a behavior's state companion, a system's
    /// component, or a component no script declares any more.
    NotDeclared(String),
    /// The world refused the row: a dead entity, a field that refused its
    /// value, a field the component does not have, a component already held.
    Refused(RowError),
}

/// The game's world: its entities, components and game saves, behind a stable API.
///
/// It wraps the engine's ECS `World`, which [`inner_world`](Self::inner_world)
/// reaches for low-level work.
///
/// # Examples
///
/// ```rust
/// use khora_sdk::GameWorld;
/// use khora_sdk::prelude::ecs::{Camera, GlobalTransform, Name, Transform};
/// use khora_sdk::prelude::math::Vec3;
///
/// let mut world = GameWorld::new();
///
/// // Spawn a camera.
/// world.spawn_camera(Camera::new_perspective(
///     std::f32::consts::FRAC_PI_4, 0.1, 1000.0,
/// ));
///
/// // Spawn an entity from a component bundle.
/// let entity = world.spawn((
///     Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
///     GlobalTransform::default(),
///     Name::new("hero"),
/// ));
/// assert!(world.get_transform(entity).is_some());
/// ```
pub struct GameWorld {
    world: World,
    /// Where the stamps a scene links to are read from, for game saves.
    stamps: Option<Arc<dyn StampSource + Send + Sync>>,
    /// The engine's scene loads, where a game load is filed to be prepared
    /// off the frame; `None` for a world no engine runs.
    loads: Option<Arc<SceneLoadHub>>,
    /// The loads of a world no engine runs, landed as they are filed.
    loads_here: Arc<SceneLoadHub>,
    /// Where the levels opened as zones are read from.
    levels: Option<Arc<dyn LevelSource>>,
    /// The engine's hub game saves are filed with; `None` when no engine runs this world.
    saves: Option<Arc<GameSaveHub>>,
    /// The game saves of a world no engine runs, written as they are filed.
    saved_here: GameSaveHub,
    /// The engine's checkpoints, `None` when no engine runs this world.
    checkpoints: Option<Arc<CheckpointHub>>,
    /// The checkpoints of a world no engine runs.
    laid_here: CheckpointHub,
    /// Where a mesh made in code is published: the engine's asset store on
    /// the world it runs, a store of the world's own otherwise.
    assets: AssetStore,
}

impl Default for GameWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl GameWorld {
    /// Creates an empty world.
    pub fn new() -> Self {
        Self::from_world(World::new())
    }

    /// Wraps an existing ECS `World`, such as a snapshot restored for play.
    pub fn from_world(world: World) -> Self {
        let loads_here = Arc::new(SceneLoadHub::new(Arc::default()));
        let laid_here = CheckpointHub::new(CheckpointConfig::default(), None);
        Self {
            world,
            stamps: None,
            loads: None,
            levels: None,
            saves: None,
            saved_here: GameSaveHub::new(Arc::default()),
            checkpoints: None,
            laid_here: laid_here.with_zones(Arc::clone(loads_here.zones())),
            loads_here,
            assets: AssetStore::new(),
        }
    }

    /// Publishes this world's values made in code in `assets`, the engine's asset store.
    ///
    /// The engine sets its store on the world it runs, before the app's
    /// setup, so what [`add_asset`](Self::add_asset) publishes is resolved,
    /// made resident and used. The store replaces the world's: a value added
    /// before this call stays in the old store, out of the engine's reach.
    pub fn set_assets(&mut self, assets: AssetStore) {
        self.assets = assets;
    }

    /// Returns the asset store this world's values made in code are published in.
    pub fn assets(&self) -> &AssetStore {
        &self.assets
    }

    /// Sets where the stamps a scene links to are read from, for game saves.
    ///
    /// A game saved over a level holding imprints is compared against
    /// the level expanded. The engine sets the shipped game's stamps on its world.
    pub fn set_stamps(&mut self, source: Arc<dyn StampSource + Send + Sync>) {
        self.stamps = Some(source);
    }

    /// Returns where the stamps a scene links to are read from; a source of none when none was set.
    pub fn stamps(&self) -> Arc<dyn StampSource + Send + Sync> {
        match &self.stamps {
            Some(source) => Arc::clone(source),
            None => Arc::new(NoStamps),
        }
    }

    /// Files this world's game saves with `saves`, the engine's hub, written off the frame.
    ///
    /// The engine sets its hub on the world it runs.
    pub fn set_game_saves(&mut self, saves: Arc<GameSaveHub>) {
        self.saves = Some(saves);
    }

    /// Gives this world the engine's checkpoints, whose returns land at a frame's boundary.
    ///
    /// The engine sets its hub on the world it runs.
    pub fn set_checkpoints(&mut self, checkpoints: Arc<CheckpointHub>) {
        self.checkpoints = Some(checkpoints);
    }

    /// Returns the serialization service, reading this world's stamps.
    fn serialization(&self) -> SerializationService {
        match &self.stamps {
            Some(source) => SerializationService::with_stamps(source.clone()),
            None => SerializationService::new(),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Entity Lifecycle
    // ─────────────────────────────────────────────────────────────────────

    /// Spawns an entity holding the components of `bundle` and returns it.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use khora_sdk::GameWorld;
    /// use khora_sdk::prelude::ecs::{GlobalTransform, Transform};
    ///
    /// let mut world = GameWorld::new();
    /// let entity = world.spawn((Transform::identity(), GlobalTransform::default()));
    /// assert!(world.get_transform(entity).is_some());
    /// ```
    pub fn spawn<B: ComponentBundle>(&mut self, bundle: B) -> EntityId {
        self.world.spawn(bundle)
    }

    /// Removes `entity` and all its components; returns `true` if it existed.
    pub fn despawn(&mut self, entity: EntityId) -> bool {
        self.world.despawn(entity)
    }

    // ─────────────────────────────────────────────────────────────────────
    // Camera Helpers
    // ─────────────────────────────────────────────────────────────────────

    /// Spawns a camera entity: `camera` and an identity [`GlobalTransform`].
    pub fn spawn_camera(&mut self, camera: Camera) -> EntityId {
        self.world.spawn((camera, GlobalTransform::identity()))
    }

    // ─────────────────────────────────────────────────────────────────────
    // Asset Management
    // ─────────────────────────────────────────────────────────────────────

    /// Publishes `value` in this world's asset store and returns the reference naming it.
    ///
    /// Any kind whose values are bound to `A` (`AssetValueRegistration::of::<A>()`)
    /// can be added: a mesh, a texture, a sound, a game's own kind. The returned
    /// reference is [`AssetRef::Made`]: the store ([`assets`](Self::assets))
    /// holds the value's only copy, kept while something names it; a scene or
    /// a game save leaves the reference out, reported not saved.
    ///
    /// # Errors
    ///
    /// [`UnregisteredAsset`] when no stored value of `A`'s kind is registered,
    /// or the kind's values are of another type: such a value would be stored
    /// and never freed, so nothing is stored.
    ///
    /// # Examples
    ///
    /// ```rust,ignore
    /// // `mesh` is CPU-side geometry you have built or loaded.
    /// let mesh_ref = world.add_asset(mesh)?;
    /// let entity = world.spawn((Transform::identity(), mesh_ref));
    /// ```
    ///
    /// For the common case of built-in shapes, prefer the procedural helpers
    /// [`spawn_plane`](crate::spawn_plane), [`spawn_cube_at`](crate::spawn_cube_at),
    /// and [`spawn_sphere`](crate::spawn_sphere), which attach the mesh for you.
    pub fn add_asset<A: Asset>(&mut self, value: A) -> Result<AssetRef<A>, UnregisteredAsset> {
        let refused = |reason| UnregisteredAsset {
            kind: A::KIND,
            value: std::any::type_name::<A>(),
            reason,
        };
        match AssetValueRegistration::of_kind(A::KIND) {
            None => return Err(refused(UnregisteredReason::NotRegistered)),
            Some(registration) if (registration.value)() != TypeId::of::<A>() => {
                return Err(refused(UnregisteredReason::OtherType))
            }
            Some(_) => {}
        }
        let uuid = AssetUUID::new();
        self.assets
            .store::<A>()
            .write_recovered()
            .insert(uuid, AssetHandle::new(value));
        Ok(AssetRef::Made(uuid))
    }

    /// Pins what `asset` names under `scope`, keeping it in memory until that scope is unpinned.
    ///
    /// A pinned asset stays named though no entity names it, so neither its
    /// stored value nor its device copies are freed: pin the next level's
    /// assets before despawning the current one, and those they share are
    /// never read nor made again.
    pub fn pin<A>(&mut self, scope: &str, asset: &AssetRef<A>)
    where
        A: Asset,
        A::LocalSource: SavedLocalSource<A>,
    {
        self.assets
            .ledger::<AssetPins>()
            .pin_reference(scope, asset);
    }

    /// Releases every asset `scope` pins; one another scope pins stays.
    ///
    /// An asset nothing names any more then sleeps and is freed like any other.
    pub fn unpin(&mut self, scope: &str) {
        self.assets.ledger::<AssetPins>().unpin(scope);
    }

    // ─────────────────────────────────────────────────────────────────────
    // Component Access
    // ─────────────────────────────────────────────────────────────────────

    /// Adds `component` to `entity`, replacing the one of that type it holds.
    ///
    /// A refusal, such as a dead entity, is logged as a warning and changes nothing.
    pub fn add_component<C: Component>(&mut self, entity: EntityId, component: C) {
        // A component the entity holds is written in place, its change
        // stamped; the world refuses to add a second one.
        if self.world.set_component(entity, component.clone()) {
            return;
        }
        if let Err(e) = self.world.add_component(entity, component) {
            log::warn!(
                "GameWorld::add_component<{}>({:?}) failed: {:?}",
                std::any::type_name::<C>(),
                entity,
                e
            );
        }
    }

    /// Attaches the component a script declares under `name` to `entity`.
    ///
    /// The fields `fields` names take their values, the others the declared
    /// defaults.
    ///
    /// # Errors
    ///
    /// - [`DeclaredComponentError::NotDeclared`] when no script declares `name`
    ///   now, or it names a behavior's state or a system's component. A Rust
    ///   component is attached with [`add_component`](Self::add_component).
    /// - [`DeclaredComponentError::Refused`] when the world refuses the row;
    ///   nothing is attached.
    pub fn add_declared_component(
        &mut self,
        entity: EntityId,
        name: &str,
        fields: &[(&str, ScriptValue)],
    ) -> Result<(), DeclaredComponentError> {
        // Declared by a script now — not a Rust component, not one only a file
        // or a script that dropped it declares — and neither a behavior's
        // state, which the engine writes as the behavior runs, nor a system's
        // component, which only the system's own entity holds.
        let key = self
            .world
            .components()
            .key_named(name)
            .filter(|key| matches!(key, ComponentKey::Declared(_)))
            .filter(|key| {
                self.world.components().vtable(*key).is_some_and(|vtable| {
                    vtable.declared_by.is_some()
                        && !matches!(
                            vtable.script,
                            Some(ScriptRole::BehaviorState { .. } | ScriptRole::System { .. })
                        )
                })
            })
            .ok_or_else(|| DeclaredComponentError::NotDeclared(name.to_owned()))?;
        let value = ScriptValue::Struct(
            fields
                .iter()
                .map(|(field, value)| ((*field).to_owned(), value.clone()))
                .collect(),
        );
        self.world
            .add_runtime_component(entity, key, &value)
            .map_err(DeclaredComponentError::Refused)
    }

    /// Removes the component `C` from `entity`, keeping its other components.
    ///
    /// Does nothing, logged at trace level, when the entity is dead or does not hold `C`.
    pub fn remove_component<C: Component>(&mut self, entity: EntityId) {
        if let Err(e) = self.world.remove_component::<C>(entity) {
            log::trace!(
                "GameWorld::remove_component<{}>({:?}) skipped: {:?}",
                std::any::type_name::<C>(),
                entity,
                e
            );
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Queries
    // ─────────────────────────────────────────────────────────────────────

    /// Returns a read-only query over the world.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use khora_sdk::GameWorld;
    /// use khora_sdk::prelude::ecs::{GlobalTransform, Name, Transform};
    ///
    /// let mut world = GameWorld::new();
    /// world.spawn((Transform::identity(), GlobalTransform::default(), Name::new("a")));
    ///
    /// // Iterate every entity that has both a Transform and a Name.
    /// for (transform, name) in world.query::<(&Transform, &Name)>() {
    ///     let _ = (transform.translation, &name.0);
    /// }
    /// ```
    pub fn query<'a, Q: ReadOnlyWorldQuery>(&'a self) -> Query<'a, Q> {
        self.world.query::<Q>()
    }

    /// Returns a mutable query over the world.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use khora_sdk::GameWorld;
    /// use khora_sdk::prelude::ecs::{GlobalTransform, Transform};
    /// use khora_sdk::prelude::math::Vec3;
    ///
    /// let mut world = GameWorld::new();
    /// world.spawn((Transform::identity(), GlobalTransform::default()));
    ///
    /// // Nudge every transform up by one unit.
    /// for (mut transform,) in world.query_mut::<(&mut Transform,)>() {
    ///     transform.translation = transform.translation + Vec3::Y;
    /// }
    /// ```
    pub fn query_mut<'a, Q: WorldQuery>(&'a mut self) -> QueryMut<'a, Q> {
        self.world.query_mut::<Q>()
    }

    // ─────────────────────────────────────────────────────────────────────
    // Convenience Methods
    // ─────────────────────────────────────────────────────────────────────

    /// Spawns an entity holding `transform` and a [`GlobalTransform`] at its translation.
    pub fn spawn_entity(&mut self, transform: &Transform) -> EntityId {
        let global = GlobalTransform::at_position(transform.translation);
        self.world.spawn((*transform, global))
    }

    /// Returns an iterator over every entity in the world.
    pub fn iter_entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.world.iter_entities()
    }

    /// Returns a write guard on `entity`'s [`Transform`], or `None` if it has none.
    ///
    /// The [`Mut`] guard records the change the first time it is written through.
    pub fn get_transform_mut(&mut self, entity: EntityId) -> Option<Mut<'_, Transform>> {
        self.world.get_mut::<Transform>(entity)
    }

    /// Returns `entity`'s [`Transform`], or `None` if it is dead or has none.
    pub fn get_transform(&self, entity: EntityId) -> Option<&Transform> {
        self.world.get::<Transform>(entity)
    }

    /// Returns a write guard on `entity`'s component `C`, or `None` if it has none.
    ///
    /// The [`Mut`] guard records the change the first time it is written through.
    pub fn get_component_mut<C: Component>(&mut self, entity: EntityId) -> Option<Mut<'_, C>> {
        self.world.get_mut::<C>(entity)
    }

    /// Returns `entity`'s component `C`, or `None` if it is dead or has none.
    pub fn get_component<C: Component>(&self, entity: EntityId) -> Option<&C> {
        self.world.get::<C>(entity)
    }

    // ─────────────────────────────────────────────────────────────────────
    // Transform Synchronization
    // ─────────────────────────────────────────────────────────────────────

    /// Copies `entity`'s [`Transform`] into its [`GlobalTransform`].
    ///
    /// Call it after changing a transform so the renderer sees the new pose.
    /// The copy ignores any parent: the global pose becomes the local one.
    ///
    /// # Examples
    /// ```rust
    /// use khora_sdk::GameWorld;
    /// use khora_sdk::prelude::ecs::{GlobalTransform, Transform};
    /// use khora_sdk::prelude::math::Vec3;
    ///
    /// let mut world = GameWorld::new();
    /// let entity = world.spawn((Transform::identity(), GlobalTransform::default()));
    ///
    /// // Move the entity, then sync so the renderer sees the new pose.
    /// if let Some(mut transform) = world.get_transform_mut(entity) {
    ///     transform.translation = transform.translation + Vec3::Y;
    /// }
    /// world.sync_global_transform(entity);
    /// ```
    pub fn sync_global_transform(&mut self, entity: EntityId) {
        if let Some(transform) = self.world.get::<Transform>(entity) {
            let matrix = transform.to_mat4();
            if let Some(mut global) = self.world.get_mut::<GlobalTransform>(entity) {
                *global = GlobalTransform::new(matrix);
            }
        }
    }

    /// Applies `f` to `entity`'s [`Transform`], then syncs its [`GlobalTransform`].
    ///
    /// # Examples
    /// ```rust
    /// use khora_sdk::GameWorld;
    /// use khora_sdk::prelude::ecs::{GlobalTransform, Transform};
    /// use khora_sdk::prelude::math::Vec3;
    ///
    /// let mut world = GameWorld::new();
    /// let entity = world.spawn((Transform::identity(), GlobalTransform::default()));
    ///
    /// world.update_transform(entity, |t| {
    ///     t.translation = t.translation + Vec3::Y;
    /// });
    /// ```
    pub fn update_transform<F>(&mut self, entity: EntityId, f: F)
    where
        F: FnOnce(&mut Transform),
    {
        if let Some(mut transform) = self.world.get_mut::<Transform>(entity) {
            f(&mut transform);
        }
        self.sync_global_transform(entity);
    }

    /// Reparents `child` under `new_parent`, or makes it a root when `None`.
    ///
    /// Keeps `Parent` and `Children` in agreement. A refused edge (a missing
    /// entity, a cycle) is logged as a warning and changes nothing.
    pub fn set_parent(&mut self, child: EntityId, new_parent: Option<EntityId>) {
        if !self.world.set_parent(child, new_parent) {
            log::warn!("set_parent: refused (child={child:?}, new_parent={new_parent:?})");
        }
    }

    /// Returns a reference carrying `material` inline, named by its content.
    ///
    /// The material is saved inside the scene. To reference a `.kmat` asset
    /// instead, attach `AssetRef::Asset(uuid)`.
    pub fn add_material<M: Material>(&mut self, material: M) -> AssetRef<Box<dyn Material>> {
        AssetRef::Local(InlineMaterial::new(Box::new(material)))
    }

    // ─────────────────────────────────────────────────────────────────────
    // Game saves
    // ─────────────────────────────────────────────────────────────────────

    /// Saves how this world differs from the level `base` holds, known as `level`.
    ///
    /// `goal` picks the encoding; a `FastestLoad` save is written compactly.
    /// What the save left out (a mesh made in code) is logged as a warning;
    /// [`save_game_reporting`](Self::save_game_reporting) returns it.
    /// See the book: concepts/saves.md, "What a save holds".
    ///
    /// # Errors
    ///
    /// When `base` cannot be read or expanded, the world cannot be written, or the game
    /// opened a level as a zone: a save holds one level.
    pub fn save_game(
        &self,
        level: AssetUUID,
        base: &SceneFile,
        goal: SerializationGoal,
    ) -> Result<SceneFile, SerializationServiceError> {
        let (file, left_out) = self.save_game_reporting(level, base, goal)?;
        // Not swallowed: a caller that does not ask what was left out still
        // sees it in the log.
        for entry in &left_out {
            log::warn!("game save: {entry}");
        }
        Ok(file)
    }

    /// Saves as [`save_game`](Self::save_game), and returns what the save left out.
    ///
    /// Each value only the session holds (a mesh made in code) is reported
    /// `NotSaved` on its entity, and each imprint whose stamp cannot be read
    /// `WrittenWhole` on its root, for the caller to surface.
    ///
    /// # Errors
    ///
    /// As [`save_game`](Self::save_game).
    pub fn save_game_reporting(
        &self,
        level: AssetUUID,
        base: &SceneFile,
        goal: SerializationGoal,
    ) -> Result<(SceneFile, Vec<ReportEntry>), SerializationServiceError> {
        self.check_one_level()?;
        self.serialization()
            .save_game_reporting(&self.world, level, base, goal)
    }

    /// Files `save` of this world as it is now, to be written off the frame.
    ///
    /// The world goes on changing: the file holds this moment. Read how it ended
    /// with [`take_save_outcome`](Self::take_save_outcome). A save of the same file
    /// filed before it is written replaces it. A world no engine runs writes it at once.
    /// See the book: concepts/saves.md, "Saving while the game runs".
    pub fn file_save_game(&mut self, save: GameSave) -> SaveTicket {
        if let Err(error) = self.check_one_level() {
            let engine = self.saves.as_deref();
            return engine.unwrap_or(&self.saved_here).refuse(error);
        }
        let stamps = self.stamps();
        if let Some(saves) = &self.saves {
            return saves.file(&mut self.world, save, stamps);
        }
        // No engine runs this world, so nothing would write it off the frame.
        let ticket = self.saved_here.file(&mut self.world, save, stamps);
        self.saved_here.finish();
        ticket
    }

    /// Takes the outcome of the save filed as `ticket`; `None` while in flight or once taken.
    pub fn take_save_outcome(&mut self, ticket: SaveTicket) -> Option<GameSaveOutcome> {
        let engine = self.saves.as_deref();
        engine.unwrap_or(&self.saved_here).take_outcome(ticket)
    }

    // ─────────────────────────────────────────────────────────────────────
    // Raw world access
    // ─────────────────────────────────────────────────────────────────────

    /// Returns the underlying ECS [`World`], for low-level work such as serialization.
    pub fn inner_world(&self) -> &World {
        &self.world
    }

    /// Returns the underlying ECS [`World`] mutably, for low-level work such as serialization.
    pub fn inner_world_mut(&mut self) -> &mut World {
        &mut self.world
    }
}
