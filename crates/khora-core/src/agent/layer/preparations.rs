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

//! The preparations a place left to its runner: the one waiting, the one
//! under way, and the row its agent wants.

use super::Preparation;
use crate::agent::gorna::StrategyId;

/// What a place knows of the layers being prepared off the frame for it.
#[derive(Debug, Default)]
pub(super) struct Preparations {
    /// The preparation left for a runner and not taken yet.
    waiting: Option<Preparation>,
    /// The row of the preparation a runner took and has not handed back.
    under_way: Option<StrategyId>,
    /// The row the agent last asked a preparation for, while it still wants it.
    ///
    /// A stage or a reinstate since clears it.
    wanted: Option<StrategyId>,
}

impl Preparations {
    /// Leaves `preparation` for a runner, in place of one still waiting; its row
    /// becomes the one wanted.
    pub(super) fn request(&mut self, preparation: Preparation) {
        self.wanted = Some(preparation.row());
        self.waiting = Some(preparation);
    }

    /// Takes the preparation waiting, if one is: it is under way from then on.
    pub(super) fn take(&mut self) -> Option<Preparation> {
        let preparation = self.waiting.take()?;
        self.under_way = Some(preparation.row());
        Some(preparation)
    }

    /// Returns the row wanted while a preparation is waiting or under way.
    pub(super) fn pending_row(&self) -> Option<StrategyId> {
        self.wanted
            .filter(|_| self.waiting.is_some() || self.under_way.is_some())
    }

    /// Drops the preparation waiting and wants no row: the layer of one under
    /// way will not be wanted once it ends.
    pub(super) fn forget(&mut self) {
        self.waiting = None;
        self.wanted = None;
    }

    /// Records that the preparation of `row` ended; returns whether the row was
    /// still wanted, which it is no more.
    ///
    /// `made` tells whether it gave a layer: a newer preparation of the same row
    /// waiting then has nothing left to make, and is dropped.
    pub(super) fn ended(&mut self, row: StrategyId, made: bool) -> bool {
        if self.under_way == Some(row) {
            self.under_way = None;
        }
        if self.wanted != Some(row) {
            return false;
        }
        self.wanted = None;
        if made && self.waiting.as_ref().map(Preparation::row) == Some(row) {
            self.waiting = None;
        }
        true
    }
}
