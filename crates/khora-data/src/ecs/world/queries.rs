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

//! Starting queries: the driver domain, page matching, the domain bitset.

use std::{any::TypeId, collections::HashSet};

use super::World;
use crate::ecs::{
    query::{NativeRowPlan, Query, QueryWalk, ReadOnlyWorldQuery, WorldQuery},
    ComponentKey, DomainBitset, QueryMode, QueryMut, SemanticDomain,
};

impl World {
    /// Returns an iterator over the entities matching the read-only query `Q`.
    ///
    /// `Q` is a read-only term or a tuple of them: `&T`, `Option<&T>`,
    /// `EntityId`, `Without<T>`, `Changed<T>`, `Soa<T>`. See the book: concepts/ecs.md,
    /// "Queries and SoA versus AoSoA".
    ///
    /// # Examples
    ///
    /// ```rust,ignore
    /// // Find all entities with a `Transform` and `GlobalTransform`.
    /// for (transform, global) in world.query::<(&Transform, &GlobalTransform)>() {
    ///     // ...
    /// }
    ///
    /// // Find all root entities (those with a `Transform` but without a `Parent`).
    /// for (transform,) in world.query::<(&Transform, Without<Parent>)>() {
    ///     // ...
    /// }
    /// ```
    pub fn query<'a, Q: ReadOnlyWorldQuery>(&'a self) -> Query<'a, Q> {
        let walk = self.start_walk::<Q>();
        Query::new(self, walk)
    }

    /// Returns an iterator over the entities matching query `Q`, whose `&mut T`
    /// terms yield `Mut` guards.
    ///
    /// # Panics
    ///
    /// If `Q` names one component twice, as `(&mut Position, &Position)`: it
    /// would hand out two references to one value.
    pub fn query_mut<'a, Q: WorldQuery>(&'a mut self) -> QueryMut<'a, Q> {
        let accessed = Q::accessed_type_ids();
        let mut seen = HashSet::with_capacity(accessed.len());
        if !accessed.iter().all(|id| seen.insert(*id)) {
            panic!(
                "`query_mut::<{}>` names one component twice: it would hand out two references \
                 to one value",
                std::any::type_name::<Q>()
            );
        }
        let walk = self.start_walk::<Q>();
        QueryMut::new(self, walk)
    }

    /// Returns the walk of query `Q`, noted once in the access statistics layout adaptation reads.
    fn start_walk<Q: WorldQuery>(&self) -> QueryWalk {
        let type_ids = Q::type_ids();
        let walk = self.query_walk(&type_ids, &Q::without_type_ids(), &Q::optional_type_ids());
        debug_assert!(
            walk.pages.iter().all(|&page_id| {
                Some(self.storage.pages[page_id as usize].domain) == walk.driver_domain
            }),
            "a query walks the pages of its driver domain alone"
        );
        let rows_scanned = walk
            .pages
            .iter()
            .map(|&page_id| self.storage.pages[page_id as usize].row_count() as u64)
            .sum();
        self.storage.registry.record_access(&type_ids, rows_scanned);
        walk
    }

    /// Returns the walk of a query requiring `type_ids`, excluding `without_type_ids`
    /// and reading `optional_type_ids`, on the world as it is.
    ///
    /// The domain whose part of the query matches the fewest rows drives; equal
    /// counts go to the first by [`SemanticDomain::index`].
    pub(crate) fn query_walk(
        &self,
        type_ids: &[TypeId],
        without_type_ids: &[TypeId],
        optional_type_ids: &[TypeId],
    ) -> QueryWalk {
        if type_ids.is_empty() {
            // No component term: every page would match, yielding an entity
            // once per row it owns, orphans included.
            return QueryWalk::without_pages(QueryMode::EntityScan);
        }

        // What the query requires of each domain.
        let mut parts: [Vec<ComponentKey>; SemanticDomain::COUNT] = Default::default();
        for type_id in type_ids {
            let Some(domain) = self.storage.registry.get_domain(*type_id) else {
                // No entity can hold a component the world does not know.
                return QueryWalk::without_pages(QueryMode::Native);
            };
            parts[domain.index()].push(ComponentKey::Rust(*type_id));
        }
        let named = || {
            SemanticDomain::ALL
                .into_iter()
                .filter(|domain| !parts[domain.index()].is_empty())
        };

        let mut driver_domain = None;
        let mut pages = Vec::new();
        let mut fewest = None;
        for domain in named() {
            let part = &parts[domain.index()];
            if let Some((rows, matching)) =
                self.matching_pages(domain, part, without_type_ids, fewest)
            {
                (fewest, driver_domain, pages) = (Some(rows), Some(domain), matching);
            }
        }

        if named().nth(1).is_some() {
            QueryWalk {
                mode: QueryMode::Transversal,
                driver_domain,
                pages,
                combined_bitset: Some(self.entities_in_all(named())),
                row_plan: NativeRowPlan::default(),
            }
        } else {
            QueryWalk {
                mode: QueryMode::Native,
                driver_domain,
                pages,
                combined_bitset: None,
                row_plan: self.native_row_plan(driver_domain, without_type_ids, optional_type_ids),
            }
        }
    }

    /// Returns the per-row work a Native iteration needs beyond its driver row.
    ///
    /// Page matching and the page-row fetch see only the driver domain's page,
    /// so only `Without` and `Option` terms of another domain cost per-row
    /// work. Other modes need no plan: they already join every term.
    fn native_row_plan(
        &self,
        driver_domain: Option<SemanticDomain>,
        without_type_ids: &[TypeId],
        optional_type_ids: &[TypeId],
    ) -> NativeRowPlan {
        let Some(driver_domain) = driver_domain else {
            return NativeRowPlan::default();
        };
        // An unregistered type has no domain, so it is never foreign.
        let foreign_domain = |type_id: TypeId| {
            self.storage
                .registry
                .get_domain(type_id)
                .filter(|&domain| domain != driver_domain)
        };
        if optional_type_ids
            .iter()
            .any(|&type_id| foreign_domain(type_id).is_some())
        {
            return NativeRowPlan {
                foreign_without: Vec::new(),
                fetch_from_world: true,
            };
        }
        NativeRowPlan {
            foreign_without: without_type_ids
                .iter()
                .filter_map(|&type_id| Some((foreign_domain(type_id)?, type_id)))
                .collect(),
            fetch_from_world: false,
        }
    }

    /// Returns `domain`'s pages holding every key of `signature` and none of `without_type_ids`,
    /// after the number of rows to match there.
    ///
    /// A marker of `without_type_ids` excludes no page: its rows are asked.
    /// `None` as soon as that number reaches `below`: another domain walks fewer.
    fn matching_pages(
        &self,
        domain: SemanticDomain,
        signature: &[ComponentKey],
        without_type_ids: &[TypeId],
        below: Option<usize>,
    ) -> Option<(usize, Vec<u32>)> {
        let mut rows = 0;
        let mut matching = Vec::new();
        for (page_id, page) in self.storage.pages_naming_all(signature) {
            let excluded = without_type_ids.iter().any(|type_id| {
                page.keys
                    .binary_search(&ComponentKey::Rust(*type_id))
                    .is_ok()
            });
            // A page of the domain a component was moved out of holds dead rows alone.
            if excluded || page.domain != domain {
                continue;
            }
            // The row count, or that of the rarest marker asked for.
            rows += signature
                .iter()
                .filter_map(|key| page.markers.get(key))
                .fold(page.row_count(), |fewest, marker| {
                    fewest.min(marker.count())
                });
            matching.push(page_id);
            if below.is_some_and(|below| rows >= below) {
                break;
            }
        }
        below
            .is_none_or(|below| rows < below)
            .then_some((rows, matching))
    }

    /// Returns the entities that have components in every one of `domains`.
    ///
    /// A join skips the others without a metadata lookup.
    fn entities_in_all(&self, domains: impl Iterator<Item = SemanticDomain>) -> DomainBitset {
        domains
            .map(|domain| &self.storage.domain_bitsets[domain.index()])
            .fold(None, |common: Option<DomainBitset>, bitset| {
                Some(match common {
                    Some(mut common) => {
                        common.intersect(bitset);
                        common
                    }
                    None => bitset.clone(),
                })
            })
            .unwrap_or_default()
    }
}
