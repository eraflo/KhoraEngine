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

//! Committing a prepared load: everything it read added at once, or nothing.
//!
//! See the book: concepts/serialization.md, "Atomic loading".

use std::sync::Arc;

use super::apply::{prepare_shared, readings, Applied, Identity, LoadFailure, Prepared, Source};
use super::lands::Lands;
use super::prepared::ZoneRead;
use super::record::{LoadReport, ReportEntry, ReportKind};
use super::zone::prepare_among;
use crate::ecs::World;

impl Prepared {
    /// Returns whether this load was prepared for `world`, whose reserver holds its ids.
    ///
    /// A load committed into another world adds nothing.
    pub fn is_for(&self, world: &World) -> bool {
        self.hold.is_over(&world.reserver())
    }

    /// Returns whether `world`'s components are those this load was prepared against.
    ///
    /// A load that is not current is prepared again as it commits.
    pub fn is_current(&self, world: &World) -> bool {
        self.generation == world.components().generation()
    }

    /// Returns the hold of this load's ids, ready to reserve them again.
    ///
    /// A load prepared again reuses it, so it takes no new slots.
    pub(crate) fn into_hold(self) -> khora_core::ecs::ReservationHold {
        self.hold.recycle();
        self.hold
    }

    /// Adds everything the load read, giving the entities `identity`'s identities.
    ///
    /// A load whose world's components changed since it was prepared, or whom
    /// it names or wakes, is prepared again from what it was read from, as it
    /// was first prepared (a scene, a game, a zone or a snapshot), and lands as
    /// a load prepared now would.
    ///
    /// Never fails: a load prepared for another world, or one that fails when
    /// prepared again against changed components, adds nothing and reports
    /// `NotLoaded`.
    ///
    /// An opening lands in its zone, and its level's travellers are let off it. A game lands
    /// each part in its zone, with those of its zones left that something names asleep.
    pub fn commit(mut self, world: &mut World, identity: Identity) -> Applied {
        // Ids another world's reserver holds name nothing here — maybe this
        // world's own live entities: the load adds nothing.
        if !self.is_for(world) {
            let reason = "it was prepared for another world".to_owned();
            log::error!(
                "a load was committed into a world it was not prepared for; nothing is added"
            );
            return not_loaded(self.report, reason);
        }
        let lands = std::mem::take(&mut self.lands);
        // First: a load prepared again finds them asleep, under the ids its zones keep.
        if let Lands::Game(game) = &lands {
            for (sleepers, people) in &game.asleep {
                let are_held = world.bring_asleep(sleepers, people, &self.hold);
                debug_assert!(are_held, "their ids are the load's");
            }
        }
        let landed = self.up_to_date(world);
        let landed = landed.and_then(|load| load.land(world, identity, &lands));
        match (&landed, lands) {
            (Ok(_), Lands::Whole) => {}
            (Ok(_), Lands::Opening(opening)) => {
                world.let_travellers_off(opening.zone);
            }
            (Ok(_), Lands::Game(game)) => world.set_active_zone(game.active),
            (Err(_), Lands::Game(game)) => {
                for (sleepers, _) in game.asleep {
                    world.let_sleepers_go(sleepers.number, |_| true);
                }
            }
            (Err(_), _) => {}
        }
        landed.unwrap_or_else(|failure| not_loaded(failure.report, failure.message))
    }

    /// Returns the load as `world` is now: itself, or prepared again when the world's components
    /// or the entities it names changed.
    fn up_to_date(self, world: &mut World) -> Result<Self, LoadFailure> {
        if self.is_current(world) && self.binds_as_now(world) {
            return Ok(self);
        }
        let Some(source) = self.source.clone() else {
            log::error!("a load kept no source and its components changed; nothing is added");
            return Err(LoadFailure {
                message: "its components changed since it was prepared".to_owned(),
                report: self.report,
            });
        };
        drop(self);
        source.prepare_now(world).inspect_err(|failure| {
            log::error!("a load prepared before its components changed fails now: {failure}");
        })
    }

    /// Adds everything the load read where `lands` says, prepared against `world` as it is.
    fn land(
        self,
        world: &mut World,
        identity: Identity,
        lands: &Lands,
    ) -> Result<Applied, LoadFailure> {
        // What the file describes and the world did not have: registered
        // first, so the pages holding it can be built.
        for declaration in self.register {
            let name = declaration.name.clone();
            if let Err(error) = world.register_runtime_component(declaration) {
                log::error!("the file's `{name}` could not be registered: {error}");
            }
        }
        // Decided against the world before this load: only one it did not bring can make a
        // newcomer give its identity up. One asleep keeps its own too, or what names it would
        // find the newcomer; but what a zone opened brings is known by names of that zone's.
        let is_free = |id| match lands {
            Lands::Opening(_) => world.entity_with_id(id).is_none(),
            Lands::Whole | Lands::Game(_) => world.holder_of(id).is_none(),
        };
        let is_kept = |id| identity == Identity::Keep && is_free(id);
        let (kept, fresh): (Vec<_>, Vec<_>) = (self.entities.iter())
            .map(|&(id, entity)| (entity, id))
            .partition(|&(_, id)| is_kept(id));
        let parts = lands.parts(&self.entities, world.active_zone());
        let rows = self.rows.on_pages(&parts, world.components());
        let zones = parts.iter().map(|(zone, _)| *zone);
        let rows = zones.zip(rows).collect();
        world.have_wait(&self.waiting, &self.hold);
        world.wake(self.wakes, &self.woken);
        let given = [self.given, self.woken].concat();
        if !world.land_loaded(rows, &self.hold, &given) {
            log::error!("a load's ids are not held back for it; nothing is added");
            return Err(LoadFailure {
                message: "its ids are not held back for it".to_owned(),
                report: self.report,
            });
        }
        world.identify(&kept);
        // The rest take a fresh identity of their kind; under `Fresh`, every
        // entity is a new authored one.
        for (entity, id) in fresh {
            if identity == Identity::Keep && id.is_created() {
                world.assign_created_id(entity);
            } else {
                world.mark_authored(entity);
            }
        }
        Ok(Applied {
            entities: self.entities,
            report: self.report,
        })
    }

    /// Gives every reserved id back, adding nothing.
    ///
    /// An id the caller gave the load stays the caller's.
    pub fn abandon(self, world: &mut World) {
        let _ = world;
    }
}

impl Source {
    /// Prepares the load again from its source, against `world` as it is now.
    fn prepare_now(&self, world: &mut World) -> Result<Prepared, LoadFailure> {
        match self {
            Self::Record(record, kept) => prepare_shared(world, Arc::clone(record), *kept),
            Self::Zone(read) => {
                let directory = world.directory();
                let (catalog, hold) = readings(world, read.record.entities.len());
                let sleepers = read.sleepers.as_ref();
                let sleepers = sleepers.and_then(|sleepers| world.sleepers(sleepers.number));
                let read = ZoneRead {
                    sleepers,
                    ..read.clone()
                };
                prepare_among(&catalog, hold, read, &directory)
            }
            Self::Snapshot(file) => super::snapshot::prepare_snapshot(world, Arc::clone(file)),
        }
    }
}

/// Returns what a load that could not land gives back: no entity, a `NotLoaded` entry saying why.
fn not_loaded(mut report: LoadReport, reason: String) -> Applied {
    report.entries.push(ReportEntry {
        entity: None,
        component: None,
        path: String::new(),
        kind: ReportKind::NotLoaded { reason },
    });
    Applied {
        entities: Vec::new(),
        report,
    }
}

#[cfg(test)]
mod tests {
    use khora_core::math::Vec3;
    use khora_core::script::ScriptValue;

    use crate::ecs::{
        ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
        SemanticDomain, Transform, World,
    };
    use crate::scene::apply::prepare_in_place;
    use crate::scene::component_registration::Kept;
    use crate::scene::record::ReportKind;
    use crate::scene::{capture_world, prepare, Identity, SceneRecord};

    /// A record of one authored entity holding a `Transform`.
    fn one_entity() -> SceneRecord {
        let mut src = World::new();
        let entity = src.spawn(Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)));
        src.mark_authored(entity).expect("authored");
        capture_world(&src).expect("captures")
    }

    /// Registers `Charge`, a declared component no record holds: the world's
    /// components change.
    fn register_charge(world: &mut World) {
        world
            .register_runtime_component(RuntimeComponentDecl {
                name: "Charge".to_owned(),
                domain: SemanticDomain::Spatial,
                provenance: ComponentProvenance::Authored,
                resumable: false,
                layout: PackedLayout::new(vec![PackedField {
                    name: "amount".to_owned(),
                    kind: FieldKind::Int,
                    default: ScriptValue::Int(0),
                }])
                .expect("a valid layout"),
            })
            .expect("`Charge` registers");
    }

    /// **A load without its source lands as it would with it**, but in a world whose
    /// components changed it has nothing to be prepared again from: it adds nothing.
    #[test]
    fn a_load_without_its_source_lands_only_in_the_world_it_was_prepared_for() {
        let mut world = World::new();
        let prepared = prepare(&mut world, one_entity()).expect("prepares");
        let applied = prepared.without_source().commit(&mut world, Identity::Keep);
        assert_eq!((applied.entities.len(), world.entity_count()), (1, 1));

        let prepared = prepare(&mut world, one_entity()).expect("prepares");
        register_charge(&mut world);
        let applied = prepared
            .without_source()
            .commit(&mut world, Identity::Fresh);
        assert_eq!(world.entity_count(), 1);
        let kinds: Vec<_> = applied.report.entries.iter().map(|one| &one.kind).collect();
        assert!(
            matches!(kinds[..], [ReportKind::NotLoaded { .. }]),
            "{kinds:?}"
        );
    }

    #[test]
    fn a_load_is_for_the_world_it_was_prepared_in_only() {
        let record = one_entity();
        let mut world = World::new();
        let other = World::new();
        let prepared = prepare(&mut world, record.clone()).expect("prepares");

        assert!(prepared.is_for(&world));
        assert!(!prepared.is_for(&other));
        prepared.abandon(&mut world);
    }

    #[test]
    fn a_load_stops_being_current_once_its_world_registers_a_component() {
        let record = one_entity();
        let mut world = World::new();
        let prepared = prepare(&mut world, record).expect("prepares");
        assert!(prepared.is_current(&world));

        register_charge(&mut world);

        assert!(!prepared.is_current(&world));
        prepared.abandon(&mut world);
    }

    #[test]
    fn a_prepared_load_is_prepared_again_when_its_components_changed() {
        let mut world = World::new();
        let prepared = prepare(&mut world, one_entity()).expect("prepares");
        register_charge(&mut world);

        let applied = prepared.commit(&mut world, Identity::Keep);

        assert_eq!(applied.entities.len(), 1);
        assert!(applied.report.entries.is_empty());
        assert_eq!(world.iter_entities().count(), 1);
    }

    #[test]
    fn a_stale_load_with_nothing_to_prepare_again_from_adds_nothing() {
        let record = one_entity();
        let mut world = World::new();
        let prepared = prepare_in_place(&mut world, &record, Kept::Scene).expect("prepares");
        register_charge(&mut world);

        let applied = prepared.commit(&mut world, Identity::Keep);

        assert!(applied.entities.is_empty());
        assert!(matches!(
            applied.report.entries.last().map(|entry| &entry.kind),
            Some(ReportKind::NotLoaded { .. })
        ));
        assert_eq!(world.iter_entities().count(), 0);
    }
}
