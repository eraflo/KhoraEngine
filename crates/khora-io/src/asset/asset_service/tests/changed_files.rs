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

//! What a changed file reaches: the containers reading it, whatever their
//! depth, and the decodes filed before the change, whose leases turn them down.

use khora_core::asset::DecodeRequest;
use khora_core::lane::Lease;

use super::*;

/// Where the renamed file of the tests sits; its uuid is its former path's.
const RENAMED_PATH: &str = "notes/renamed.ktestnote";

/// The uuid of the file at [`RENAMED_PATH`], not the one its path gives.
fn renamed() -> AssetUUID {
    AssetUUID::new_v5("notes/former.ktestnote")
}

/// A test container reading, besides its own file, the one its text names.
struct ReadingNamedFile(CountingContainer);

impl AssetContainer for ReadingNamedFile {
    fn open(&self, bytes: &[u8], source_path: &Path) -> Result<Arc<dyn Any + Send + Sync>> {
        self.0.open(bytes, source_path)
    }

    fn extract(
        &self,
        opened: &(dyn Any + Send + Sync),
        container: AssetUUID,
        label: &str,
        type_name: &str,
    ) -> Result<Box<dyn Any + Send>> {
        self.0.extract(opened, container, label, type_name)
    }

    fn external_files(&self, opened: &(dyn Any + Send + Sync)) -> Vec<String> {
        let opened = opened.downcast_ref::<OpenedTestContainer>();
        opened.map(|file| file.text.clone()).into_iter().collect()
    }
}

/// Returns a service over the hero reading `hero_reads`, the villain reading
/// the note, the note and the renamed note.
fn service_reading(hero_reads: &str) -> AssetService {
    let mut renamed_entry = note_entry(RENAMED_PATH);
    renamed_entry.uuid = renamed();
    let index = index_of(vec![
        file_entry(hero(), HERO_PATH),
        sub_entry(hero_body(), hero(), HERO_PATH, "mesh/Body", "mesh"),
        file_entry(villain(), VILLAIN_PATH),
        sub_entry(villain_body(), villain(), VILLAIN_PATH, "mesh/Body", "mesh"),
        note_entry(NOTE_PATH),
        renamed_entry,
    ]);
    let files = HashMap::from([
        (PathBuf::from(HERO_PATH), hero_reads.as_bytes().to_vec()),
        (PathBuf::from(VILLAIN_PATH), NOTE_PATH.as_bytes().to_vec()),
        (PathBuf::from(NOTE_PATH), b"a note".to_vec()),
        (PathBuf::from(RENAMED_PATH), b"a renamed note".to_vec()),
    ]);
    let metrics = Arc::new(MetricsRegistry::new());
    let mut svc = AssetService::new(&index, Box::new(MockIo { files }), metrics, None)
        .expect("a service over the test files");
    let opens = Arc::new(AtomicUsize::new(0));
    svc.register_container(
        CONTAINER_TYPE,
        ReadingNamedFile(CountingContainer { opens }),
    );
    svc.register_decoder::<TestNote>(NOTE_TYPE, NoteDecoder);
    svc
}

/// Asks `service` for `uuid` as an `A` and decodes it off its lock; returns the decode's lease.
fn leased_decode<A: Stored>(service: &Arc<Mutex<AssetService>>, uuid: AssetUUID) -> Lease {
    let filed: Vec<DecodeRequest> = {
        let mut svc = service.lock().expect("the service's lock");
        let _ = svc.request::<A>(&uuid);
        svc.decode_requests().drain()
    };
    let [request] = filed.as_slice() else {
        panic!("one decode is filed: {filed:?}");
    };
    let (decoded, lease) = AssetService::decoding(service).decode_leased(request);
    decoded_as::<A>(decoded, "the asset asked for");
    let lease = lease.expect("a decode of the service is leased");
    assert!(lease.holds(), "the premise: nothing changed yet");
    lease
}

/// The uuid of a renamed file is not the one its path gives: the decode of the
/// file is known by the former.
#[test]
fn a_decode_of_a_renamed_file_is_turned_down_once_the_file_changes() {
    let service = Arc::new(Mutex::new(service_reading(NOTE_PATH)));
    let lease = leased_decode::<TestNote>(&service, renamed());

    service.lock().unwrap().invalidate(&renamed());

    assert!(!lease.holds(), "it read the bytes before the change");
}

/// A container names the files beside it by path: a change to one, whose uuid
/// is not the one that path gives, reaches the decode by the path.
#[test]
fn a_decode_is_turned_down_once_a_renamed_file_its_container_reads_changes() {
    let service = Arc::new(Mutex::new(service_reading(RENAMED_PATH)));
    let lease = leased_decode::<TestMesh>(&service, hero_body());
    let unrelated = leased_decode::<TestMesh>(&service, villain_body());

    service.lock().unwrap().invalidate(&renamed());

    assert!(!lease.holds(), "its container read the file that changed");
    assert!(unrelated.holds(), "the villain does not read that file");
}

#[test]
fn a_decode_filed_before_a_new_index_is_turned_down() {
    let service = Arc::new(Mutex::new(service_reading(NOTE_PATH)));
    let lease = leased_decode::<TestNote>(&service, note());

    let index = index_of(vec![note_entry(NOTE_PATH)]);
    let reindexed = service.lock().unwrap().reindex(&index);

    assert!(reindexed.is_ok(), "the premise: the index is replaced");
    assert!(!lease.holds(), "it read the former index");
}

/// The hero reads the villain's file, and the villain the note.
#[test]
fn a_change_reaches_a_container_through_the_container_it_reads() {
    let mut svc = service_reading(VILLAIN_PATH);
    svc.load::<TestNote>(&note()).expect("the note loads");
    svc.load::<TestMesh>(&hero_body()).expect("the hero loads");
    svc.load::<TestMesh>(&villain_body())
        .expect("the villain loads");

    assert!(svc.invalidate(&note()));

    assert_eq!(svc.cached_count(), 0, "no copy is ready any more");
    let reached = [note(), villain(), villain_body(), hero(), hero_body()];
    assert_eq!(drained_set(&svc), HashSet::from(reached));
}

/// A container decoded whole, none of its parts asked for, reads the files beside it too.
#[test]
fn a_change_reaches_a_container_loaded_whole_that_reads_the_file() {
    let mut svc = service_reading(NOTE_PATH);
    svc.register_decoder::<TestNote>(CONTAINER_TYPE, NoteDecoder);
    svc.load::<TestNote>(&hero()).expect("the hero loads whole");

    assert!(svc.invalidate(&note()), "the hero's copy was held");

    assert_eq!(svc.cached_count(), 0);
    assert_eq!(drained_set(&svc), HashSet::from([note(), hero()]));
}
