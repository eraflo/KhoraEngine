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

//! A value type no asset kind binds, requested by its type, lands in the
//! service's store once decoded off the frame.

use super::*;
use crate::asset::Requested;

/// A value of a type no kind binds, requested by its type, is decoded off
/// the frame, taken in, and served from the store as ready.
#[test]
fn a_value_no_kind_binds_requested_by_type_lands_in_the_store() {
    let svc = Arc::new(Mutex::new(shared_service(shared_files())));
    assert!(
        khora_data::assets::AssetValueRegistration::of_value(TypeId::of::<TestNote>()).is_none(),
        "the premise: no kind binds the test note"
    );

    assert!(matches!(
        svc.lock().unwrap().request::<TestNote>(&note()),
        Requested::Pending
    ));
    let filed = svc.lock().unwrap().decode_requests().drain();
    assert_eq!(filed.len(), 1, "one decode filed: {filed:?}");
    let decoding = AssetService::decoding(&svc);
    let (decoded, _lease) = decoding.decode_leased(&filed[0]);
    svc.lock().unwrap().take_in(decoded);

    let mut svc = svc.lock().unwrap();
    assert!(
        svc.store()
            .store::<TestNote>()
            .read()
            .unwrap()
            .contains(&note()),
        "the note lands in the store"
    );
    assert!(
        matches!(svc.request::<TestNote>(&note()), Requested::Ready(_)),
        "and is served as ready"
    );
    assert_eq!(svc.load_count(), 1);
}
