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

//! What the revisions are told from outside: another project opened, an index built again.

use super::*;

/// A source of the project open before compares the era it was made in with today's.
#[test]
fn forgetting_every_revision_starts_another_era() {
    let running = Running::new();
    let stamp = running.stamp(a_crate());
    let revisions = &running.revisions;
    let era = revisions.era();
    running.stamps().stamp(stamp).expect("reads");
    revisions.note_changed([stamp]);
    assert_eq!(revisions.era(), era, "the same project's");
    assert_eq!(revisions.known(), [stamp]);

    revisions.clear();

    assert_ne!(revisions.era(), era);
    assert_eq!(revisions.known(), []);
}

/// No file is said to have changed: only that what was lacking may be there.
#[test]
fn a_refused_stamp_is_read_again_once_told_to_retry() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let newer = renamed(&a_crate(), 2, "new lid");
    running.shelf.remove(stamp);
    running.revisions.note_changed([stamp]);
    assert_eq!(running.follow().refused.len(), 1);
    running.shelf.write(stamp, newer);
    running.asks_for_nothing();

    running.revisions.retry_refused();

    assert_eq!(running.follow().followed, [stamp]);
    assert_eq!(running.name(running.part(root, 2)), "new lid");
}
