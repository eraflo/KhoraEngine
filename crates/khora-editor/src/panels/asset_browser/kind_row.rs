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

//! The rows the browser filters by: every asset, then each kind the project holds.

use khora_sdk::editor_ui::Icon;
use khora_sdk::khora_core::asset::AssetKind;

use super::AssetBrowserPanel;

/// One row of the sidebar and of the header's filter menu.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct KindRow {
    /// The kind the row keeps; `None` keeps every asset.
    pub(super) kind: Option<AssetKind>,
    /// What the row says: `"All Assets"`, or the kind's plural.
    pub(super) label: String,
    /// The icon the row shows.
    pub(super) icon: Icon,
}

impl AssetBrowserPanel {
    /// Returns the filter rows: every asset first, then each kind the project holds, in kind order.
    ///
    /// The kind filtered on keeps its row, at a count of 0, when the project
    /// holds none of it any more: the sidebar shows what empties the grid.
    pub(super) fn kind_rows(&self) -> Vec<KindRow> {
        let mut rows = vec![KindRow {
            kind: None,
            label: "All Assets".to_owned(),
            icon: Icon::Database,
        }];
        rows.extend(
            AssetKind::all()
                .into_iter()
                .filter(|kind| {
                    self.selected_filter == Some(*kind)
                        || self.flat.iter().any(|asset| asset.kind == *kind)
                })
                .map(|kind| KindRow {
                    kind: Some(kind),
                    label: plural_of(kind),
                    icon: kind.icon(),
                }),
        );
        rows
    }

    /// Returns how many assets `row` keeps.
    pub(super) fn count_of(&self, row: &KindRow) -> usize {
        match row.kind {
            None => self.flat.len(),
            Some(kind) => self.flat.iter().filter(|asset| asset.kind == kind).count(),
        }
    }
}

/// Returns the word several assets of `kind` are listed under: its declared
/// plural, else its name capitalised with an `s`.
fn plural_of(kind: AssetKind) -> String {
    if let Some(plural) = kind.plural() {
        return plural.to_owned();
    }
    let mut chars = kind.name().chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
    format!("{}{}s", first.unwrap_or_default(), chars.as_str())
}
