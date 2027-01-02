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

use super::apply::{Applied, Identity, LoadFailure, Prepared};
use super::lands::Lands;
use crate::ecs::World;
use crate::scene::record::{LoadReport, ReportEntry, ReportKind};

impl Prepared {
    /// Returns whether this load was prepared for `world`, whose reserver holds its ids.
    ///
    /// A load committed into another world adds nothing.
    pub fn is_for(&self, world: &World) -> bool {
        self.hold.is_over(&world.reserver())
    }

    /// Returns whether `world`'s components are those this load was prepared against.
    ///
    /// A load that is not current adds nothing as it commits.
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
    /// Never fails: a load prepared for another world, or for this one before its components
    /// or those it names or wakes changed, adds nothing and reports `NotLoaded`.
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
        // First: what it brings may name them.
        if let Lands::Game(game) = &lands {
            for (sleepers, people) in &game.asleep {
                let are_held = world.bring_asleep(sleepers, people, &self.hold);
                debug_assert!(are_held, "their ids are the load's");
            }
        }
        let landed = match self.is_current(world) && self.binds_as_now(world) {
            true => self.land(world, identity, &lands),
            false => Err(LoadFailure {
                report: self.report,
                ..LoadFailure::new("the world changed since it was prepared")
            }),
        };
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
        world.have_wait(&self.bound.waiting, &self.hold);
        world.wake(self.wakes, &self.bound.woken);
        let given = [self.given, self.bound.woken].concat();
        if !world.land_loaded(rows, &self.hold, &given) {
            log::error!("a load's ids are not held back for it; nothing is added");
            return Err(LoadFailure {
                report: self.report,
                ..LoadFailure::new("its ids are not held back for it")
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

    #[test]
    fn a_load_is_for_the_world_it_was_prepared_in_only() {
        let record = one_entity();
        let mut world = World::new();
        let other = World::new();
        let prepared = prepare(&mut world, &record).expect("prepares");

        assert!(prepared.is_for(&world));
        assert!(!prepared.is_for(&other));
        prepared.abandon(&mut world);
    }

    #[test]
    fn a_load_stops_being_current_once_its_world_registers_a_component() {
        let record = one_entity();
        let mut world = World::new();
        let prepared = prepare(&mut world, &record).expect("prepares");
        assert!(prepared.is_current(&world));

        register_charge(&mut world);

        assert!(!prepared.is_current(&world));
        prepared.abandon(&mut world);
    }

    #[test]
    fn a_load_whose_world_registered_a_component_since_adds_nothing() {
        let record = one_entity();
        let mut world = World::new();
        let prepared = prepare(&mut world, &record).expect("prepares");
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
