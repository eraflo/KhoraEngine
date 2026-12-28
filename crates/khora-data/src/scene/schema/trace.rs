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

//! A schema trace: runs of the [`Tracer`] over a type until one learns nothing.
//!
//! See the book: reference/formats.md, "Snapshot layout".

use std::collections::{BTreeMap, HashMap};

use khora_core::asset::AssetKind;
use serde::de::DeserializeOwned;

use super::progress::Progress;
use super::state::State;
use super::tracer::{TraceError, Tracer};
use super::{Container, Format, Key};
use crate::assets::LocalSourceRegistration;
use crate::scene::record::OWN_RECORD_NAME;

/// How many runs a type may take. Each run learns something no earlier run
/// did, or the trace ends; this only bounds a pathological type.
const MAX_RUNS: usize = 4096;

/// The index of the variant carrying a local source, in a reference's snapshot form.
const LOCAL_FORM: usize = 2;

/// What one trace learned of a type.
pub(super) struct Trace {
    /// The format of the type itself.
    pub(super) root: Format,
    /// Every container the type holds.
    pub(super) containers: BTreeMap<Key, Container>,
    /// Whether every value, and every variant of every enum, was traced.
    pub(super) complete: bool,
    /// The first shape met that only a self-describing input can read.
    pub(super) unsupported: Option<String>,
    /// The first field whose value refused every placeholder, described for a person.
    pub(super) stopped_at: Option<String>,
}

/// Traces `T`: its root format, its containers, and whether it was traced in full.
///
/// The trace also names the first shape `T` holds that only a self-describing
/// input reads, and the first field whose value refused every placeholder.
///
/// Every variant of every enum is traced, an enum inside a variant of another
/// included: a variant whose payload refuses every placeholder is set aside,
/// and the trace goes on with the next. The trace is complete only when every
/// variant was traced and no value is read by its shape (`deserialize_any`).
///
/// A value that writes its own record is traced with the asset kind it names
/// and its local source's schema, which serde cannot show: it holds an enum
/// named for the kind, whose third variant, if any, carries the local source
/// registered for that kind and variant. One that names no kind, or whose
/// local source no registration names, leaves the trace incomplete; one
/// naming a kind still names assets.
pub(super) fn trace<T: DeserializeOwned>() -> Trace {
    let mut state = State::default();
    let mut root = Format::Unknown;
    let mut complete = false;
    for _ in 0..MAX_RUNS {
        let before = state.learned();
        let mut tracer = Tracer::new(&mut state);
        let result = T::deserialize(&mut tracer);
        root = tracer.out;
        let (answered, refused_in) = (tracer.answered, tracer.refused_in);
        let refused_at = tracer.refused_at.take();
        let refused = matches!(&result, Err(TraceError::Message(_)));
        if refused && !tracer.asked_variants {
            // The type refused what was answered last: answer it otherwise,
            // or set aside the variant that refused every answer.
            let advanced = answered.is_some_and(|(slot, choices)| {
                let next = state.placeholders.entry(slot).or_insert(0);
                let more = *next + 1 < choices;
                if more {
                    *next += 1;
                }
                more
            });
            if !advanced && state.stopped_at.is_none() {
                state.stopped_at = refused_at;
            }
            if let (false, Some((key, index))) = (advanced, refused_in) {
                if let Some(progress) = state.enums.get_mut(&key) {
                    progress.refused.insert(index);
                }
            }
        }
        complete = result.is_ok();
        if complete && !state.pending() {
            break;
        }
        if state.learned() == before {
            break;
        }
    }
    complete &=
        state.every_variant_traced() && state.unsupported.is_none() && !state.identifier_read;
    let mut containers = state.containers;
    for (key, container) in &mut containers {
        if key.0 != OWN_RECORD_NAME {
            continue;
        }
        let named = match &*container {
            Container::Tuple(held) if held.len() == 1 => {
                named_asset(&held[0], &state.enums).map(|named| (held[0].clone(), named))
            }
            _ => None,
        };
        match named {
            Some((held, (kind, local))) => {
                complete &= local.is_some_and(|(_, local_complete)| local_complete);
                *container = Container::Own {
                    held,
                    kind,
                    local: local.map_or(0, |(fingerprint, _)| fingerprint),
                };
            }
            None => complete = false,
        }
    }
    for (key, progress) in state.enums {
        let container = Container::Enum {
            names: progress.names(),
            payloads: progress.payloads,
        };
        containers.insert(key, container);
    }
    Trace {
        root,
        containers,
        complete,
        unsupported: state.unsupported,
        stopped_at: state.stopped_at,
    }
}

/// Returns the asset kind and local source a value writing its own record names.
///
/// `held` is an enum named for the kind, whose third variant, if any, carries
/// the local source registered for that kind and variant: its fingerprint, and
/// whether that is complete, `None` when no registration names one. A kind
/// with no local source has no third variant, and names no fingerprint.
fn named_asset(
    held: &Format,
    enums: &HashMap<Key, Progress>,
) -> Option<(AssetKind, Option<(u64, bool)>)> {
    let Format::Named(key) = held else {
        return None;
    };
    let kind = AssetKind::named(key.0)?;
    let local = match enums.get(key)?.variants.get(LOCAL_FORM) {
        Some(variant) => LocalSourceRegistration::named(kind, variant).map(|local| {
            let summary = (local.traced)();
            (summary.fingerprint, summary.complete)
        }),
        None => Some((0, true)),
    };
    Some((kind, local))
}
