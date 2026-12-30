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

//! A game going from level to level as zones: what it finds again, who travels, and what
//! a level that changed, a checkpoint or another scene does to the zones.

mod active;
mod asleep_ids;
mod at_the_call;
mod checkpoints;
mod edited_since;
mod found_again;
mod games_filed_in_a_row;
mod imprints;
mod levels;
mod loads_among_the_zones;
mod moved_between_places;
mod names_after_a_load;
mod no_engine;
mod one_frame;
mod patched_since_a_save;
mod random_games;
mod random_references;
mod references;
mod refusals;
mod replaced;
mod replaced_over_a_checkpoint;
mod rig;
mod saved;
mod saved_at_the_call;
mod saving_the_zones;
mod sheets;
mod stands;
mod travellers;
mod unwritable;
