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

//! [`PageNames`], what one page's reference holders named when it was last read.

use khora_core::asset::NamedAsset;

use crate::ecs::{ComponentPage, Tick};

/// What one page's holders named when it was read, with what the page was then.
///
/// The page is read again once its order ω, its row count or a holder
/// column's summary tick moved: a row added, removed, moved or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PageNames {
    /// The page's order version ω.
    pub(crate) order: u64,
    /// The page's row count.
    pub(crate) rows: usize,
    /// The summary tick of each holder column, in the page's key order.
    pub(crate) summaries: Vec<Tick>,
    /// What each row of a holder column names, with the holder's registered
    /// name; `None` for a declared component, which names as no holder.
    pub(crate) names: Vec<(Option<&'static str>, NamedAsset)>,
}

impl PageNames {
    /// Returns whether these are the names of `page` as it is now, whose holder columns were
    /// last written at `summaries`.
    pub(super) fn are_of(&self, page: &ComponentPage, summaries: Option<&Vec<Tick>>) -> bool {
        self.order == page.order()
            && self.rows == page.row_count()
            && summaries == Some(&self.summaries)
    }
}
