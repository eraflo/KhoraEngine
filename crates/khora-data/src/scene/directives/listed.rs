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

//! Whom the index of a save lists for one place.

use khora_core::ecs::{PersistentId, ZoneId};

use super::draft::Draft;

/// Whom the index of a save lists for a place.
pub(super) struct Listed {
    pub(super) names: Vec<(PersistentId, PersistentId)>,
    pub(super) asleep: Vec<PersistentId>,
    pub(super) guests: Vec<PersistentId>,
}

impl Listed {
    /// Takes what `draft` lists for `place`.
    pub(super) fn out_of(draft: &mut Draft, place: Option<ZoneId>) -> Self {
        let saved = draft.save.zones.iter_mut();
        let saved = saved.filter(|saved| Some(saved.zone) == place).last();
        match saved {
            Some(saved) => Self {
                names: std::mem::take(&mut saved.names),
                asleep: std::mem::take(&mut saved.asleep),
                guests: std::mem::take(&mut saved.guests),
            },
            None => Self {
                names: std::mem::take(&mut draft.save.names),
                asleep: Vec::new(),
                guests: Vec::new(),
            },
        }
    }

    /// Has `draft` list these for `place`, each once; no one sleeps in a place that is open.
    pub(super) fn back_into(mut self, draft: &mut Draft, place: Option<ZoneId>) {
        self.names.sort_unstable();
        self.names.dedup();
        for ids in [&mut self.asleep, &mut self.guests] {
            ids.sort_unstable();
            ids.dedup();
        }
        let saved = draft.save.zones.iter_mut();
        let saved = saved.filter(|saved| Some(saved.zone) == place).last();
        let Some(saved) = saved else {
            draft.save.names = self.names;
            return;
        };
        saved.names = self.names;
        saved.guests = self.guests;
        if !saved.is_open {
            saved.asleep = self.asleep;
        }
    }
}
