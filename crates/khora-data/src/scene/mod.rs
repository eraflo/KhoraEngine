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

//! Scenes as records: a world captured into a [`SceneRecord`], and applied back atomically.
//!
//! An [`encoding`] changes how a record is written, never what it holds.
//! See the book: concepts/serialization.md, "The whole path at a glance".

pub mod component_registration;
pub mod material_registration;
pub mod shape;

pub mod apply;
pub(crate) mod asset_kinds;
mod away;
pub mod capture;
mod commit;
pub mod declared;
mod declared_cells;
pub mod directives;
mod dormant;
mod elsewhere;
pub mod encoding;
mod entity_refs;
pub mod file;
pub mod inspector_json;
mod kept;
mod lands;
pub mod load_catalog;
mod load_failure;
mod loaded;
pub mod loading;
pub mod merge;
mod page_plan;
mod pages;
pub mod positional;
mod prepared;
pub mod reconcile;
pub mod record;
mod resolver;
pub mod retired;
pub mod save;
mod saved_rows;
pub mod saving;
pub mod scene_record;
pub mod schema;
mod session_only_read;
pub mod sheet;
pub mod snapshot;
mod staged_declared;
mod staged_value;
pub mod stamp;
mod ties;
pub mod zone;

pub use component_registration::*;
pub use material_registration::*;
pub use shape::{ComponentShape, FieldSchema};

pub use apply::{apply, prepare, prepare_with, Applied, Identity, LoadFailure, Prepared};
pub use asset_kinds::read_into;
pub use away::Away;
pub use capture::{
    capture_subtree, capture_subtree_reporting, capture_world, capture_world_reporting, SaveError,
};
pub use declared::{DeclaredFieldRecord, DeclaredRecord};
pub use directives::{Directive, Directives};
pub use encoding::{
    encoding_named, CompactEncoding, EncodingError, MsgPackEncoding, SceneEncoding, TextEncoding,
};
pub use file::{encoding_of, read_scene_file, write_scene_file, SceneFileReadError};
pub use load_catalog::{CatalogDeclared, LoadCatalog};
pub use merge::{merge_scenes, MergeConflict, MergeConflictKind, SceneMerge};
pub use reconcile::Reconciliation;
pub use retired::{is_retired, RetiredComponent};
pub use save::{
    about_what_loads, capture_save, capture_save_reporting, check_save_sections, compose,
    compose_reporting, prepare_game, prepare_game_with, prepare_save_with, read_save_file,
    write_game, write_save_file, GameToOpen, GameToSave, GameZones, HeldSections, OpenZone,
    Outline, SaveFile, SaveOpenError, SaveRecord, SaveSection, SaveSectionRegistration,
    SaveSections, SavedZone, SectionUnread, SheetKey, SAVE_ENCODING_ID,
};
pub use scene_record::{ImprintRecord, PageRecord, SceneRecord};
pub use sheet::{
    steps_to_leaf, ChildOrder, Digest, LeafPath, LeafStep, Placed, Redeclared, RemovedComponents,
    Sheet, TraitColumn,
};
pub use stamp::{
    apply_to_stamp, apply_to_stamp_reporting, collapse, collapse_reporting, copy_subtree,
    detach_imprint, expand, expand_reporting, imprint_of, instantiate_subtree, lay_stamp,
    lay_stamp_at, serialize_stamp, serialize_stamp_reporting, serialize_subtree,
    serialize_subtree_reporting, stamp_world, FollowOutcome, FollowRequest, FrozenStamps,
    HeldStamps, ImprintOf, LaidStamps, NoStamps, PreparedFollow, StampApply, StampAsset,
    StampCatalog, StampLibrary, StampRevisions, StampSource,
};
pub use zone::{
    prepare_zone_with, LevelSource, NoLevels, SleepSweep, ZoneOpening, ZoneSheet, ZoneSheetRequest,
};
