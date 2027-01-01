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

//! [`TriedSave`], what loading one old save said.

use std::collections::HashMap;
use std::io;

use khora_data::scene::record::{ReportEntry, ReportKind};
use serde::{Deserialize, Serialize};

/// What the line a trial answers with starts with, among all a game may print.
const PREFIX: &str = "khora-trial: ";

/// What a built game says of one old save it loaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriedSave {
    /// The name of its file.
    pub name: String,
    /// Why the save, or a zone it left, does not load; `None` when all of it does.
    pub refused: Option<String>,
    /// What the player loses.
    pub lost: Vec<String>,
    /// What the player and the patch both changed.
    pub conflicts: Vec<String>,
    /// What the studio is to look at: a directive not applied, a value the engine cannot use.
    pub to_check: Vec<String>,
}

impl TriedSave {
    /// Returns whether it loads, and the studio has nothing to look at.
    pub fn is_clean(&self) -> bool {
        let said = [&self.lost, &self.conflicts, &self.to_check];
        self.refused.is_none() && said.iter().all(|said| said.is_empty())
    }

    /// Writes it to `out`, on a line of its own, whatever was left unended there.
    ///
    /// # Errors
    ///
    /// When `out` cannot be written.
    pub fn write_to(&self, out: &mut dyn io::Write) -> io::Result<()> {
        // JSON writes a line break inside a text as `\n`: one line, whatever it says.
        let line = format!("\n{PREFIX}{}\n", serde_json::to_string(self)?);
        // In one write: another thread of the game may print between two.
        out.write_all(line.as_bytes())?;
        out.flush()
    }

    /// Returns what `line` says of a save; `None` for anything else a game prints.
    pub fn read(line: &str) -> Option<Self> {
        serde_json::from_str(line.strip_prefix(PREFIX)?).ok()
    }

    /// Notes what matters to the studio of `entries`, those alike but for their entity as one line.
    pub(super) fn note(&mut self, entries: &[ReportEntry]) {
        let mut alike: HashMap<ReportEntry, usize> = HashMap::new();
        let mut firsts = Vec::new();
        for entry in entries {
            let of_anyone = ReportEntry {
                entity: None,
                ..entry.clone()
            };
            let met = alike.entry(of_anyone.clone()).or_default();
            if *met == 0 {
                firsts.push((entry, of_anyone));
            }
            *met += 1;
        }
        for (first, of_anyone) in firsts {
            let Some(said) = self.about(&first.kind) else {
                continue;
            };
            said.push(match alike[&of_anyone] - 1 {
                0 => first.to_string(),
                1 => format!("{first}, and 1 other"),
                others => format!("{first}, and {others} others"),
            });
        }
    }

    /// Returns the list an entry of `kind` goes to.
    ///
    /// `None` for one that costs the player nothing, or that the studio asked for.
    fn about(&mut self, kind: &ReportKind) -> Option<&mut Vec<String>> {
        match kind {
            ReportKind::Dropped
            | ReportKind::DeadReference
            | ReportKind::RemovedFromScene
            | ReportKind::NotLoaded { .. } => Some(&mut self.lost),
            ReportKind::BothChanged | ReportKind::MergeRefused => Some(&mut self.conflicts),
            ReportKind::DirectiveUnmet { .. } | ReportKind::Unusable { .. } => {
                Some(&mut self.to_check)
            }
            ReportKind::Defaulted
            | ReportKind::Renamed { .. }
            | ReportKind::Widened
            | ReportKind::Retired
            | ReportKind::NotSaved
            | ReportKind::WrittenWhole { .. }
            | ReportKind::Directed { .. } => None,
        }
    }
}
