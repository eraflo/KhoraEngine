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

//! A level as one zone knows it: its entities keyed within the zone, its travellers told.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};

use crate::ecs::{SerializableTraveller, Traveller};
use crate::scene::declared_cells::AsTheyAre;
use crate::scene::dormant::without_gaps;
use crate::scene::entity_refs::parent_in;
use crate::scene::load::pages::{component, components_of, owned, Pages};
use crate::scene::record::{from_record, Record, ReportEntry, ReportKind};
use crate::scene::sheet::{named_by, PARENT};
use crate::scene::stamp::{members_moved, remap_record};
use crate::scene::{expand_reporting, LoadFailure, SceneRecord, StampSource};

/// The registered name of the component that says an entity travels.
pub(in crate::scene) const TRAVELLER: &str = "Traveller";

/// A level read for a zone: its stamps expanded, every entity under the identity it has there.
///
/// The level of the game itself is one too, of no zone: its entities keep the identities it gives.
pub(in crate::scene) struct ZoneLevel {
    zone: Option<ZoneId>,
    record: SceneRecord,
    /// The nearest traveller at or above each entity that travels.
    travelling: HashMap<PersistentId, PersistentId>,
    /// The nearest traveller above each traveller that hangs from one.
    carriers: HashMap<PersistentId, PersistentId>,
    /// The stamps it is read without.
    gaps: Vec<AssetUUID>,
    /// Who each entity of its file is in the zone; empty for the game's own, where each is itself.
    keys: HashMap<PersistentId, PersistentId>,
}

impl ZoneLevel {
    /// Reads `level` for `zone`, or for the game itself, and returns what expanding it adapted.
    ///
    /// The imprints whose stamp the game goes without, by `stamps`, are not in it, nor what hangs
    /// from them. Of two travellers of one name a zone would bring, the first is kept, and the second reported.
    ///
    /// # Errors
    /// A stamp cannot be read.
    pub(in crate::scene) fn read(
        level: &SceneRecord,
        zone: Option<ZoneId>,
        stamps: &dyn StampSource,
    ) -> Result<(Self, Vec<ReportEntry>), LoadFailure> {
        let (level, gaps) = without_gaps(level, stamps)?;
        let level = &*level;
        let (record, mut report) = expand_reporting(level, stamps)?;
        let family = Family::of(&record);
        let Some(zone) = zone else {
            let level = Self {
                zone: None,
                record,
                travelling: family.nearest,
                carriers: family.outer,
                gaps,
                keys: HashMap::new(),
            };
            return Ok((level, report));
        };
        let mut met = HashSet::new();
        let mut twins = HashSet::new();
        for id in &record.entities {
            let Some(known) = family.travellers.get(id) else {
                continue;
            };
            if !family.carriers(*id).any(|above| twins.contains(&above)) && !met.insert(*known) {
                twins.insert(*id);
                report.push(second_of_its_name(*id));
            }
        }

        // An entity under a traveller is known within it, any other within the zone; the
        // members of an imprint, within its root wherever that one went.
        let keyed = |id: PersistentId| match family.nearest.get(&id) {
            Some(own) if *own == id => family.travellers[own],
            Some(carrier) => PersistentId::within(family.travellers[carrier], id),
            None => PersistentId::within(zone.as_id(), id),
        };
        let own = |id: PersistentId| family.travellers.get(&id).copied();
        let mut map = members_moved(level, keyed, own, stamps)?;
        for id in &record.entities {
            map.entry(*id).or_insert_with(|| keyed(*id));
        }

        let mut travelling = HashMap::new();
        for id in &record.entities {
            if let Some(carrier) = family.nearest.get(id) {
                travelling.insert(map[id], map[carrier]);
            }
        }
        let carriers = family.travellers.keys().filter_map(|traveller| {
            let carrier = family.carriers(*traveller).nth(1)?;
            Some((map[traveller], map[&carrier]))
        });
        let carriers = carriers.collect();
        let is_twin = |id: PersistentId| family.carriers(id).any(|above| twins.contains(&above));
        let record = kept(&record, |id| !is_twin(id));
        for entry in &mut report {
            let known = entry.entity.filter(|id| !is_twin(*id));
            entry.entity = known.and_then(|id| map.get(&id).copied()).or(entry.entity);
        }
        let record = remap_record(&record, &map);
        let level = Self {
            zone: Some(zone),
            record,
            travelling,
            carriers,
            gaps,
            keys: map,
        };
        Ok((level, report))
    }

    /// Returns the zone the level is read for; `None` for that of the game itself.
    pub(in crate::scene) fn zone(&self) -> Option<ZoneId> {
        self.zone
    }

    /// Returns the stamps the level is read without.
    pub(in crate::scene) fn gaps(&self) -> &[AssetUUID] {
        &self.gaps
    }

    /// Returns what the level holds.
    pub(in crate::scene) fn whole(&self) -> &SceneRecord {
        &self.record
    }

    /// Returns who the entity `id` of the level's file, its stamps expanded, is here; `None` when
    /// it has none.
    pub(in crate::scene) fn key(&self, id: PersistentId) -> Option<PersistentId> {
        let known = match self.zone {
            None => id,
            Some(_) => *self.keys.get(&id)?,
        };
        self.holds(known).then_some(known)
    }

    /// Returns each entity of the level's file, and who it is here.
    pub(in crate::scene) fn keys(&self) -> impl Iterator<Item = (PersistentId, PersistentId)> + '_ {
        let own = self.record.entities.iter().filter(|_| self.zone.is_none());
        let keyed = self.keys.iter().map(|(id, known)| (*id, *known));
        own.map(|id| (*id, *id)).chain(keyed)
    }

    /// Returns whether the level has the entity `id`.
    pub(in crate::scene) fn holds(&self, id: PersistentId) -> bool {
        self.record.entities.contains(&id)
    }

    /// Returns whether `id` is of the place the level is read for, not of a traveller's.
    pub(in crate::scene) fn holds_in_place(&self, id: PersistentId) -> bool {
        self.holds(id) && (self.zone.is_none() || !self.travelling.contains_key(&id))
    }

    /// Returns those of the level `ids` names, with what hangs from them, down to the next
    /// traveller and to those `is_followed` refuses.
    pub(in crate::scene) fn beneath<'i>(
        &self,
        ids: impl IntoIterator<Item = &'i PersistentId>,
        is_followed: impl Fn(PersistentId) -> bool,
    ) -> SceneRecord {
        let mut children: HashMap<PersistentId, Vec<PersistentId>> = HashMap::new();
        for (id, components) in components_of(&self.record) {
            let parent = component(&components, PARENT).and_then(|it| named_by(it));
            // A traveller goes its own way, whatever it hangs from.
            if let Some(parent) = parent.filter(|_| self.travelling.get(&id) != Some(&id)) {
                children.entry(parent).or_default().push(id);
            }
        }
        let mut found: HashSet<PersistentId> = ids.into_iter().copied().collect();
        let mut next: Vec<PersistentId> = found.iter().copied().collect();
        while let Some(one) = next.pop() {
            let under = children.get(&one).into_iter().flatten().copied();
            next.extend(under.filter(|id| is_followed(*id) && found.insert(*id)));
        }
        kept(&self.record, |id| found.contains(&id))
    }

    /// Returns every traveller of the level.
    pub(super) fn travellers(&self) -> impl Iterator<Item = PersistentId> + '_ {
        let entities = self.record.entities.iter().copied();
        entities.filter(|id| self.travelling.get(id) == Some(id))
    }

    /// Returns what is of the place the level is read for: for a zone, all but its travellers
    /// and what is beneath them.
    pub(in crate::scene) fn of_the_place(&self) -> Cow<'_, SceneRecord> {
        if self.zone.is_none() || self.travelling.is_empty() {
            return Cow::Borrowed(&self.record);
        }
        Cow::Owned(kept(&self.record, |id| !self.travelling.contains_key(&id)))
    }

    /// Returns the travellers alone, with what is beneath them, but those `had` holds.
    pub(super) fn newcomers(&self, had: impl Fn(PersistentId) -> bool) -> SceneRecord {
        kept(&self.record, |id| {
            self.travelling.contains_key(&id) && !self.is_with(id, &had)
        })
    }

    /// Returns the level without the travellers `had` holds, nor what is beneath them.
    pub(super) fn without(&self, had: impl Fn(PersistentId) -> bool) -> SceneRecord {
        kept(&self.record, |id| !self.is_with(id, &had))
    }

    /// Returns whether `id` is, or is beneath, a traveller `had` holds.
    fn is_with(&self, id: PersistentId, had: &impl Fn(PersistentId) -> bool) -> bool {
        let nearest = self.travelling.get(&id).copied();
        up_from(nearest, &self.carriers).any(had)
    }
}

/// Returns the travellers of `record`: each entity, and what it is called.
///
/// See [`Traveller::id`].
pub(in crate::scene) fn travellers_of(
    record: &SceneRecord,
) -> impl Iterator<Item = (PersistentId, PersistentId)> + '_ {
    record.pages.iter().flat_map(|page| {
        let at = page.components.iter().position(|name| name == TRAVELLER);
        let cells = at.and_then(|at| page.columns.get(at)).into_iter().flatten();
        let named = page.rows.iter().zip(cells);
        named.filter_map(|(id, value)| Some((*id, traveller_in(value)?.id(*id))))
    })
}

/// Who travels in a level, and what each entity travels with.
struct Family {
    /// What each traveller is known by, by its identity in the level.
    travellers: HashMap<PersistentId, PersistentId>,
    /// The nearest traveller at or above each entity that has one.
    nearest: HashMap<PersistentId, PersistentId>,
    /// The nearest traveller above each traveller that has one.
    outer: HashMap<PersistentId, PersistentId>,
}

impl Family {
    fn of(record: &SceneRecord) -> Self {
        let mut parents = HashMap::new();
        for (id, components) in components_of(record) {
            parents.extend(parent_in(&owned(&components)).map(|parent| (id, parent)));
        }
        let travellers: HashMap<_, _> = travellers_of(record).collect();

        // Each entity is walked once: a walk stops at one already placed.
        let mut placed: HashMap<PersistentId, Option<PersistentId>> = HashMap::new();
        for id in &record.entities {
            let mut path = Vec::new();
            let mut at = Some(*id);
            let mut found = None;
            while let Some(one) = at {
                if let Some(known) = placed.get(&one) {
                    found = *known;
                    break;
                }
                path.push(one);
                if travellers.contains_key(&one) {
                    found = Some(one);
                    break;
                }
                // Until the walk ends: a loop of parents comes back here, and stops.
                placed.insert(one, None);
                at = parents.get(&one).copied();
            }
            placed.extend(path.into_iter().map(|one| (one, found)));
        }
        let above = |traveller: &PersistentId| {
            let parent = parents.get(traveller)?;
            Some((*traveller, (*placed.get(parent)?)?))
        };
        Self {
            outer: travellers.keys().filter_map(above).collect(),
            nearest: placed
                .into_iter()
                .filter_map(|(id, nearest)| Some((id, nearest?)))
                .collect(),
            travellers,
        }
    }

    /// Returns the travellers at or above `id`, the nearest first.
    fn carriers(&self, id: PersistentId) -> impl Iterator<Item = PersistentId> + '_ {
        up_from(self.nearest.get(&id).copied(), &self.outer)
    }
}

/// Returns `from`, then what `above` puts over it, up to the last, or once round a loop.
fn up_from(
    from: Option<PersistentId>,
    above: &HashMap<PersistentId, PersistentId>,
) -> impl Iterator<Item = PersistentId> + '_ {
    let mut seen = HashSet::new();
    let chain = std::iter::successors(from, |id| above.get(id).copied());
    chain.take_while(move |id| seen.insert(*id))
}

/// Returns the traveller `value` holds; one that cannot be read is refused where it loads.
pub(in crate::scene) fn traveller_in(value: &Record) -> Option<Traveller> {
    let read = from_record::<SerializableTraveller>(value, &mut AsTheyAre);
    read.ok().map(Traveller::from)
}

fn second_of_its_name(entity: PersistentId) -> ReportEntry {
    let message = "another traveller of the level has this name: it is not brought";
    ReportEntry {
        entity: Some(entity),
        component: Some(TRAVELLER.to_owned()),
        path: "name".to_owned(),
        kind: ReportKind::Unusable {
            message: message.to_owned(),
        },
    }
}

/// Returns the entities of `record` that `is_kept` says, with what they hold.
pub(in crate::scene) fn kept(
    record: &SceneRecord,
    is_kept: impl Fn(PersistentId) -> bool,
) -> SceneRecord {
    let entities = record.entities.iter().copied().filter(|id| is_kept(*id));
    let entities: Vec<PersistentId> = entities.collect();
    if entities.len() == record.entities.len() {
        return record.clone();
    }
    let components = components_of(record);
    let mut pages = Pages::default();
    for id in &entities {
        pages.push(*id, components.get(id).map(owned).unwrap_or_default());
    }
    SceneRecord {
        entities,
        pages: pages.pages,
        declared: record.declared.clone(),
        imprints: Vec::new(),
    }
}
