# Persistence — reference

Scene records, identities, encodings, atomic loads, game saves, zones, stamps and the merge of two scenes.
The components they hold: [`ecs-data.md`](./ecs-data.md).

## Key files
- Persistence: `crates/khora-data/src/scene/` — `record/` (`Record`, `LoadReport` in `report.rs`),
  `scene_record.rs` (`SceneRecord`, `PageRecord`, `ImprintRecord`), `capture.rs`, `apply.rs`
  (`prepare`/`Prepared`/`Identity`), `encoding/`, `snapshot/`, `save.rs` (`SaveRecord`), `stamp/`,
  `file.rs` (`SceneFileReadError`), `retired.rs`.
- Identity: `crates/khora-core/src/ecs/persistent_id.rs` (`PersistentId`).
- Service: `crates/khora-io/src/serialization.rs` (`SerializationService`); stamp sources `asset_stamps.rs` (`AssetStamps`), `reader_stamps.rs`.

## Hard rules
- Save and load scenes as **records** through `SerializationService` (`khora-io/src/serialization.rs`): components by registered name, fields by name, entities by `PersistentId`, page-shaped. The `SerializationGoal` picks the encoding; it never changes what is saved. Never save raw page memory; never write a payload migration.
  - `FastestLoad` is the exception that proves it: a positional **snapshot** (`KH_SNAPSHOT_V1`) bound to every Rust component's schema fingerprint, refused whole on any mismatch. It is a same-build cache — **never a project's only copy**. The editor's Play and Stop use none: they lay a checkpoint. A script-declared component is snapshotted with its fields and restored onto the live declaration by name (a hot reload during Play may have relaid it out).
  - Loads are **atomic**: `prepare` reads, checks and reserves every id; `Prepared::commit` adds; `Prepared::abandon` gives the ids back. A failed load leaves the world exactly as it was. What a load adapted is returned as a `LoadReport` (`ReportKind`: `Defaulted`, `Dropped`, `Renamed`, `Widened`, `Retired`, `NotSaved`, `DeadReference`, `RemovedFromScene`, `Unusable`, `NotLoaded`, `BothChanged`, `MergeRefused`, `WrittenWhole`, `Directed`, `DirectiveUnmet`) — surface it, don't swallow it.
  - A save says what it left out the same way: a value only the session holds (`AssetRef::Made`, a mesh or material made in code, at any depth of a component: it tells the record writer, `ReferenceWriter::write_session_only`) is never written to a scene, a game save or a stamp; each has a `_reporting` form returning those entries (`NotSaved`), which the caller surfaces (the editor: `ProblemSource::Save`). A file holding such a value anyway loads without it, reported `Dropped`; only the snapshot keeps it.
  - A running world's stamps are read through its revisions (`LaidStamps`, `khora-data/src/scene/stamp/`): the one each
    imprint was laid from, not the file as it stands. A raw `StampSource` is for setup, tests and scratch worlds.
  - A load can be **prepared off the frame** without the `World`: `prepare_with(&LoadCatalog, ReservationHold, &record)`
    (and `prepare_snapshot_with`, `prepare_game_with`). `World::load_catalog()` is what a prepare reads of the world;
    its generation moves when a component is registered, declared, relaid out, moved or given another provenance.
    `World::hold_reservations()` holds the reserved ids across frames until `commit` or until the hold is dropped.
    A load committed after its world's components changed is prepared again against them; one committed into
    another world adds nothing (`NotLoaded`).
  - A tool or game that loads a scene while frames run **files** it with the `SceneLoadHub` (`khora-io/src/scene_loads/mod.rs`)
    and reads its outcome by `LoadTicket`. The `loading` family prepares it off the frame; `scene_intake` commits it at
    the boundary. Loads land in the order they were filed, and a cancelled one lands nothing. Never load a scene on the
    frame from a running tool. The synchronous `load_world`/`replace_world`/`load_game` are for setup, tests and
    scratch worlds.
  - A game **saves while frames run** the same way: `GameWorld::file_save_game` takes a photo of the world (`World::photo`),
    and the `loading` family's `SaveWork` writes the file from it (`GameSaveHub`, `khora-io/src/game_saves/`). A photo shares
    the world's columns until the world writes one: a column is written only through `PageColumn`'s `DerefMut`, which parts it first,
    and code that moves several columns of a row calls `ComponentPage::make_own` before the first. Never copy a world to read it elsewhere.
  - A world **goes back** to an earlier moment only through a sheet laid on it (`World::lay_sheet`, `wipe_sheet`; a game through
    `GameWorld::lay_checkpoint`), never by loading over itself. What a system or a Flow keeps of the world's entities outside it
    (handles, instances, pairs seen) is forgotten when `World::returned_at()` moved past its last run.
  - A game goes from level to level through **zones** (`GameWorld::open_zone` / `close_zone`), never by spawning and despawning a level's
    entities. What goes along holds a `Traveller`. An `EntityId` of a zone left names its entity again once it is back; keep it in
    a component, never in a list outside the world, which a search for unnamed ids does not see.
  - An unknown component name fails the **whole** load. Rename a type or a field only with `#[component(formerly = "…")]` (on a field it becomes a serde alias). Remove a type only by declaring it retired: `inventory::submit!{ RetiredComponent { name: "…" } }` (`khora-data/src/scene/retired.rs`).
  - A component **declared while the engine runs** (an Ergon `component`, `ComponentKey::Declared`) has no registration, so a record holding one carries its declaration (`SceneRecord.declared`, `khora-data/src/scene/declared.rs`): name, domain, fields. Such a name is *known by the file*; a load reads its fields onto the world's declaration by name, or registers the file's at `commit` (never at `prepare`). A file declaration named like a Rust component fails the load.
  - A scene holds what was authored; a game save holds only how the running world differs from its levels: one file (`SaveFile`, `khora-data/src/scene/save/save_file.rs`) of a `Sheet` (values, not components) per place, the game itself and each zone, open or left, merged three-way on load; what left the level it came from is kept beside them as that level had it (`Away`), so a patch reaches it; an imprint in a scene is a `Sheet` over its stamp. Never put engine-written state in a scene.
  - A patch that must win over saves already made says so in `<project>/saves.ron` (`Forget`, `Moved`, `Default`; `khora-data/src/scene/directives/`), applied
    once per save as it is read. Never write a one-off fix-up of saves in code; a renamed type or field stays `formerly`.
    Saves of former versions kept in `<project>/saves/*.ksave` are tried by the game Build Game just staged (`khora-sdk/src/saves_tried/`).
  - A load that lacks a stamp or a level is refused, naming all of them (`LoadFailure::missing`). Only the player goes without (`load_game_without`, `go_without`): what depended on it is then
    `Dormant` in the world and unchanged in the saves (`khora-data/src/scene/dormant/`). Never drop what cannot be read, never write a `Dormant` to a file.
  - Stamp members are keyed by `PersistentId::within(root, inner)`. Its namespace (`WITHIN`, `khora-core/src/ecs/persistent_id.rs`) is fixed forever — changing it re-keys every imprint in every saved scene.
  - Older scene formats are refused (`SceneFileReadError::OldFormat`); there is no v1 reader to extend.

## How it works

**Records.** A world is captured page by page (`capture_world` / `capture_subtree`) as a `SceneRecord`:
components by registered name, fields by name, entities by `PersistentId`. Memory layout never reaches a
file. Provenance decides what a scene keeps: `Authored` + `ToolAuthored` (`ComponentRegistration::is_saved`).
A game save additionally keeps `resumable` components; `resumable = path` names a `fn(&World, EntityId) -> bool`
(`ComponentRegistration::resumes`), asked by the capture of a running game only (never by a scratch world).

**`PersistentId`** — 64 bits, top bit = namespace:
- *authored* — random 63 bits (`random_authored`), so two branches adding entities do not collide;
- *created* — `seeded(seed, n)` for entities the game or code spawned: each `World::new` draws its own seed, so two
  sessions never give one id twice; `World::with_identity_seed` fixes it (tests, replays);
- *within an imprint* — `within(root, inner)`: UUIDv5 over both, under the fixed `WITHIN` namespace.
  Nested imprints compose. Never change `WITHIN`.

**Goal → encoding** (`SerializationService::encoding_for`, header id in the file):

| `SerializationGoal` | Encoding | Id |
|---|---|---|
| `HumanReadableDebug`, `LongTermStability` | pretty JSON (`TextEncoding`) | `KH_TEXT_V2` |
| `EditorInterchange`, `SmallestFileSize` | compact binary, names once (`CompactEncoding`) | `KH_COMPACT_V2` |
| `PortableBinary` | MessagePack with names (`MsgPackEncoding`) | `KH_MSGPACK_V2` |
| `FastestLoad` | positional snapshot (`snapshot/`) | `KH_SNAPSHOT_V1` |

**Asset references** (`AssetRef<A>`, `khora-data/src/ecs/components/asset_ref/`): one generic codec
(`saved.rs`), registered per kind by `register_asset_ref!` (`registered.rs`) under the short name
(`AssetRef<Mesh>`). Forms: `Asset(uuid)`, `Made(uuid)` (session-only: saves leave it out, loads drop
it), or the local source's variant (`Procedural`, `Inline`; the saved forms are `SavedLocalSource`,
`khora-data/src/assets/`), whose uuid is derived from its content on load, never written. A kind with
`NoLocalSource` (`SavedLocalSource::HAS_VALUES` false) has no local form and no registration: its
snapshot enum has two variants, and a local form is refused. A field of a derived component holding one (`Option<AssetRef<…>>`,
`Vec<…>`) is saved by the same codec through `AssetRef`'s serde impls: JSON for a human-readable format,
else a newtype named `khora.OwnRecord` (`scene/record/own_record.rs`) — the record writer asks the value
for its whole record (an image); the record reader decodes it itself (`scene/record/reference_form.rs`):
`Asset`/`Made` carry a uuid, any other variant is looked up by (kind, variant) in the immutable
`LocalSourceRegistration` inventory (`assets/local_source_registration.rs`, one per `SavedLocalSource`
with values, submitted beside it; the SDK boot refuses two under one kind and variant via
`check_local_sources`); the record reader learns the kind when the reference reads its kind-named enum
(`scene/record/own_form.rs`, `OwnForm`), and the registration's `read` returns the source's
positional bytes and its load reports. The reader notes the reports on its own watcher at the field's
path (`material.Inline.material.specular`) and hands the value the snapshot form. A variant no
registration names is handed over undecoded (`Record::Newtype` named `LOCAL_RECORD_NAME`,
`khora.LocalSourceRecord`, which the reader's `deserialize_seq` presents as a newtype): the reference's
`LocalSeed` reads it with `A::LocalSource::from_payload` and refuses a read that adapted something (no
channel carries reports back to the reader). Every other format (snapshot, schema trace) reads the
positional form: an enum named for the kind (`A::KIND.name()`), variants `Asset`, `Made` and, when the
kind has a local source, its variant; the local payload is `LocalForm`, its bytes computed only when written (a serializer saying it
is human-readable there gets the uuid's sixteen bytes: the reference collector). The trace finds the
local schema through the registration its kind and third variant name and shows
`struct khora.OwnRecord<kind#local-fingerprint>`; with no registration it still names the kind
(`names_assets`) and is incomplete. A human-readable deserializer (the inspector's JSON) reads the JSON
form (`serde_json::Value`, then `reference_from_json`). No thread-local, no global mutable state.

**Shapes a saved value cannot hold.** Internally tagged enums (`#[serde(tag)]`), untagged enums,
`#[serde(flatten)]` and an adjacently tagged enum's struct variants, at any depth of a saved value's
form (a component, a material, a local source), are read by `deserialize_any`: serde
buffers them as `Content`, whose private serializers claim human-readable and drop newtype names, and
a positional snapshot cannot answer them. The schema tracer writes the first one down
(`TraceSummary::unsupported`, `Schema::unsupported_shape`; detected by the visitor's `expecting`: an
internally tagged enum, a struct read as a map, any other `deserialize_any`), and such a trace is
incomplete. The three registrations carry one `TraceSummary` each, traced once (`ComponentRegistration::traced`
through `Traced::summary`, `MaterialRegistration::traced`, `LocalSourceRegistration::traced` from
`SavedLocalSource::traced`; an inline material's covers every registered material). The rule is wider: **every saved value
must trace complete**, or the SDK boot refuses it (`check_component_shapes`, `check_material_shapes`,
`check_local_source_shapes`, in `EngineBootstrap::finish` beside `check_local_sources`). A value whose
trace is incomplete has no fingerprint to guard a snapshot, so a snapshot could never keep it. A trace
also stops at a field whose type refuses every placeholder (a validating `Deserialize`), and never
sees a shape past it; the tracer names that field (`Schema::stopped_at`, `TraceSummary::stopped_at`,
recorded where the placeholders ran out). The refusal names the
value and the shape, or else says its saved form could not be traced in full and names the field
where it stopped when known (`TraceSummary::refusal`, the one home of both sentences); the gates in
sdk `tests/it/saved_shapes.rs` check every linked registration traces complete. A struct reading a
field under older names (`formerly`) lists them beside the current ones, so a field named past one
with older names is named by its position in that list.
Externally and adjacently tagged enums are read by their declared shape. The tracer reads an
adjacently tagged enum (visitor expecting `adjacently tagged enum …`, two fields) as a map: its tag
through `deserialize_enum`, which names the variants, so it is traced as an enum of the same variants,
`Container::Enum`, the content of each variant its payload. Which variant an older name is of is asked by name, a run each
(`Tracer::identify`), and written `Current|Older`. A unit variant's content is read by
`deserialize_any` expecting `unit variant …`; the writer writes none, so the tracer and the positional
reader answer a unit (`schema::reads_unit_variant`). A value read through the tracer's
`deserialize_identifier` leaves the trace incomplete: an identifier does not say its choices.

**Session-only.** A `Made` reference, at any depth, tells the record writer (`ReferenceWriter::
write_session_only`, via the `khora.SessionOnly` newtype for a field) and reader
(`ReferenceReader::read_session_only`; `resolve` writes the value again, which meets it). A capture
(`LeftOut`) drops the component and reports `NotSaved`; a load (`SessionOnlyRead::Refused`) drops it,
`Dropped`; a snapshot keeps it. No registration field: one mechanism.

**Holders of references.** References are listed through serde, the path a save writes by, so listing
and saving agree by construction: `AssetReferences` is a blanket impl for every `T: Serialize` that runs
`ReferenceCollector` (`assets/references/reference_collector/`), a `serde::Serializer` that writes
nothing and is not human-readable. It enters only the `khora.OwnRecord` newtype; inside, the kind-named
snapshot enum gives the kind (`AssetKind::named`) and the variant the form; `Asset`/`Made` hand their
uuid's bytes, a local form is asked for its identity by a payload serializer that says it is
human-readable (`LocalForm`). No allocation, no local source written; every serde shape is walked
(structs, externally and adjacently tagged enums, tuples, maps, `Cow`, foreign types; a component
holding a shape read by `deserialize_any` is refused at boot); `collect_str` never
formats. `#[derive(Component)]` gives every component `Serialize` (a borrowed `SavedView` of the mirror's
fields, renamed to the component) and `Deserialize` (through the mirror), so a component derives no serde
of its own and a skipped field names nothing; it submits an `AssetReferenceRegistration::component::<T>`
for every component it saves, `names_assets` from the mirror's trace (`traced_once`). A holder is a
resource or a component whose `names_assets()` is true (`AssetReferenceRegistration::holders`,
`holds_references`). The trace traces every variant of every enum, one inside a variant of another
included (a traced variant leading to an enum with a variant left is chosen again): it retries a variant
whose payload refused a placeholder, sets aside one that refused every placeholder or recursed without
end, and is complete only when every variant was traced. A field applied alone to a stamp (`StampApply::Field`) is refused
only when what it writes holds a `Made` (read back through the component's registration); a whole
component keeps the component rule. Each `AssetRef<A>` component is a holder (`register_asset_ref!`); a
resource registers `AssetReferenceRegistration::resource::<T>` (`EnvironmentMap`, `Serialize`).
Declared components: `declared_references`. Gate check: `tests/scene_records/reference_holders.rs` —
every component whose `names_assets()` is true is among the holders.

**Photo.** `World::photo()` (`ecs/world/photo.rs`) is a read-only `World` (`WorldPhoto: Deref<Target = World>`, `Send + Sync`)
holding the world as it was: each `PageColumn` (`ecs/page_column.rs`) is the page's own or shared until written, the entity slots and
identities are `Shared<T>` (`ecs/shared.rs`). No tick is compared. A game save reads both sides entity by entity
(`scene/sheet/side.rs`, `scene/saved_rows.rs`): neither the world nor the level is ever whole as records.
`FrozenStamps` holds the stamps' revisions as they were at the photo. Reading an identity keeps the maps shared: write them
only through a `&mut self` method of `PersistentIds` (`ecs/world/persistent_ids.rs`).

**Sheets laid on a world.** `World::lay_sheet` / `wipe_sheet` / `press_sheet` (`ecs/world/laid.rs`): a photo kept, put back in
place, or forgotten. An entity slot dead since but alive in the last photo is parked (`EntityStore::parked`), given to no one.
A page put back takes over the ticks of the columns still shared, the others are stamped now, its order goes past both.
A `DataSystem` holding something of the world outside it compares `World::returned_at()` with `ctx.since`; a Flow keeps the last
one it saw. The game's checkpoints are `khora-io/src/checkpoints/` (`CheckpointHub`): a return is done by `scene_intake`, in turn
with the scene loads; it brings back the stamps' revisions and files again the loads that were in flight at the lay.

**Zones of a game** (`scene/zone/`, hub `khora-io/src/zones/`, gestures `SceneLoadHub::{open_zone, close_zone, land_here}`). An opening is a
`LoadKind::Zone`: `prepare_zone_with` expands the level, tells its `Traveller`s, keys every entity (`within(zone, id)`; a traveller by its name, what
it holds within it), lays the `ZoneSheet` kept, leaves out the travellers met; `Prepared::commit` lands in the zone and calls
`World::let_travellers_off`. A close lets the travellers off, takes the zone out and files its `ZoneSheet` (a photo until written, by whoever needs it
first), compared with **the file it was opened from**, never the level read again. A zone is held whole until its sheet is written: `put_zone_in` when it
fits, else the sheet. An opening is checked as it lands (`ZoneHub::suits`): prepared over another sheet than the one kept
now, or for other travellers met, it is prepared again. A checkpoint keeps the hub's `Zones` with it; `Replace` forgets them, a game
load puts its own in their place (`ZoneHub::go_on_with`). Never despawn a zone by hand, nor take one out around the hub.

**Away** (`scene/away/`). An entity that left the level it came from (a traveller, or one moved between the game and a zone) is drawn whole on the sheet of where it is, so a
level's later edit would never reach it. The game keeps it as its level had it: `GameZones::away`, each `Away { home, level, ids, record }`. `Place { zone, below, sheet, names }.read(…)`
(`away/catching_up.rs`) is the **one** way a sheet is laid over a level as it is today, for `prepare_zone_with` and `prepare_save_with` alike: it merges each guest with its own level
(`LevelsToday` reads each once), and never lets a level bring one that is away. Noted when an opening brings travellers (`Prepared::away`), and when a sheet is written, from
those it erases that still live elsewhere (`WrittenSheet::gone`; an id given back is known by `EntityDirectory::also_knowing(GameZones::drawn())`). A save keeps those a sheet draws alone. A level's value
that names one who died is no change (`difference.rs` `is_lost`): the digest is of the level's own value on both ends. **Who goes with whom** is decided by files, never by who opens first: what
a level hangs today from one away comes with it, unless the sheet of its own place hung or erased it (`Sheet::fates`, told to the `EntityDirectory` by `GameZones::tell`) or it is awake elsewhere. Dropped
by its own place before the other one opens, it is **waiting**: asleep under a number of its own (`World::have_wait`), kept in `SaveFile::waiting`, so what names it still does, and its own sheet does not count it
as erased. `Prepared::binds_as_now` checks it all again as it lands. All the `Away` of one level are caught up at once, so a tie among them stays. One back in its zone is of its level again only if that level holds it (`Away::back_home`, `ZoneSheet::with_back`). Merged guests are put back by `away/rejoined.rs` (loops undone, the author's order).

**Dormant** (`scene/dormant/`, component `ecs/components/dormant.rs`). A stamp or level that cannot be read refuses a load, `LoadFailure::missing` listing all of them (computed on the failure
path alone, `needed.rs`, `stamp/lacking.rs`). Accepted (`GameToOpen::without`, `ZoneOpening::without`, `GameZones::without`, never a filter in a source of your own: `Without`, read by `StampSource::is_left_out`), what depends on one sleeps:
`lull` (`asleep.rs`) turns the `SaveRecord` of a place, before it is unfolded, into one where each such entity holds its `Parent` (and its `Traveller`, so it is let off a zone) and a `Dormant` that keeps, encoded, all the sheet said of it. What only the stamp says and a game without it must know is in `SaveRecord::outlines` (`save/outline.rs`): the parts something else hangs from (it hangs from the root meanwhile), the name the root travels under. Orders of children are settled per parent (`ordering.rs`): what was kept while the children stand so, else today's. `ZoneLevel::read` drops the level's
imprints that lack a stamp (`gaps()`), and what the sheet said of those goes to the place's **keeper** (`keeper_of(place)`). `woken` (`waking.rs`), at the end of every capture, puts it all back: **no file holds a `Dormant`**. A sheet is written against the
level read without what its keeper needs (`gaps_in`), so it is right whether the mod came back or not. The zone of a missing level is left in the file itself before anything is read (`zones_left.rs`). A name no one answers to waits.

**Asleep** (`ecs/world/{sleepers,directory,persistent_ids}.rs`, `scene/{elsewhere,ties}.rs`). An entity of a zone left keeps its `EntityId` and its identity:
`World::contains` false, `World::is_asleep` true, given to no one. An opening lands on those ids (`Prepared.given`, `World::wake`), so a value that names one is
never rewritten. Names outside the zone go through an `EntityDirectory` (`World::directory`, taken on the frame, shared by parts): a sheet writes them by
identity, `prepare_zone_with` binds them, and `Prepared::binds_as_now` checks each as it lands; one that differs is prepared again. `Parent` and `Member` are
ties, never named outside. A load gives no newcomer the identity of a sleeper (`World::holder_of`, not `entity_with_id`), but an opening, whose names are its zone's;
an imprint that follows its stamp leaves a part asleep, and what would hang from it, as they are, and says so (`NotLoaded`);
what empties the world lets every sleeper go (`World::forget_sleepers`). Ids are given back by a `SleepSweep` (`scene/zone/unnamed.rs`, filed by `khora-io/src/zones/tidying.rs`, run by the `sleep sweeps`
work): a component whose type can name an entity is read by it, whatever its provenance; an `EntityId` kept outside the world, in a `#[component(skip)]` field
or in a `no_serializable` component is not seen, and dies with its zone. `entity_with_id` and `persistent_id` answer for the living alone: code that writes a reference down asks `World::identity_even_asleep`, or drops the name of a sleeper.

A load filed with the hub is let go of its source off the frame (`Prepared::without_source`): refused at the boundary, it is prepared again from its request.

**Snapshot.** Positional, no names; every component listed with its schema fingerprint (`traced().summary.fingerprint`, the
traced serde format of its mirror). Any fingerprint mismatch refuses the file whole. A component whose
`traced().summary.complete` is false cannot be snapshotted: `save_world` warns and writes `KH_COMPACT_V2` instead.
A game save asking for `FastestLoad` is written compact. The snapshot is a same-build cache, never a project's
only copy; the editor's Play and Stop lay a checkpoint instead.

**Format version.** `SCENE_FORMAT_VERSION` is 3 (`khora-core/src/scene/format.rs`); the compact layout is 4, the only one read. Older files fail with
`SceneFileReadError::OldFormat` — the v1 readers were removed after a one-time upgrade (commit `2daeeb9`).
`NotAScene` / `NotASave` guard the two magic headers.

**Atomic load.** `prepare` checks every component name, reserves an id per entity and stages every value;
only then does `Prepared::commit(world, Identity::Keep | Fresh)` add. One path: values staged in file order → pages built from
the components alone (`scene/prepared.rs` `Rows::on_pages`, `ecs/loose/`), where the load is prepared when it is prepared without the world → landed whole
(`ecs/world/landing.rs`, which `put_zone_in` shares): a page goes in as it is, or its columns move to the end of the one already there. No value is cloned, no
migration, no orphan rows; 10,000 entities take about 1.5 ms of the frame. A record's cells are `SharedRecord` (one value its copies share until one writes it): clone a record freely, never rebuild its values
to pass them on. `expand` lays and reads each stamp once (`stamp/expanding.rs` `Laid`), then re-keys it per imprint. `Prepared::abandon` returns the reserved ids. Unknown name → whole load fails, unless the
name is `formerly` of a type (reported `Renamed`), declared retired (reported `Retired`), or described by the
record's own `declared` table — then read onto the world's declaration by name (`Defaulted`/`Dropped`/`Widened`),
or registered from the file at `commit`. A file declaration named like a Rust component fails the load. The
`LoadReport` lists every adaptation (`ReportKind`); callers should show it (the editor puts it in its
Problems tab as `ProblemSource::Load`). A value a component's own `check` finds unusable is loaded as written
and reported `Unusable` — judged on the value that lands (a game save's merge or a stamp override may fix it).
`SerializationService::{load_world, replace_world}` — `replace_world` stages before despawning anything.

**Game saves** (`save/`). A scene holds what was authored; a `SaveRecord { level, sheet, imprints, outlines }` holds what
play changed against `level` (`AssetUUID`): a `Sheet`, and the imprints the game made, collapsed, beside it (a
sheet never links). `capture_save_reporting(world, level, below, stamps)`; load = `compose_reporting(below, save,
stamps)` → `prepare_game`, a **three-way merge** with the scene *as it is now*. `load_game` takes the level's id and
refuses another level's save (`OtherLevel`). A value only the session holds over a level's: no trace in the sheet
(`Sheet::leave_in_place`), the level's comes back, `NotSaved`.

A game's **file** (`save/{save_file,written_sheet,writing,opening}.rs`) is a container, `KH_SAVE_V3`: an index, one sheet per place and one part per `Away`, each a `SceneFile`
with its digest, and there is no one-sheet form. `write_game(GameToSave { world, level: Option, zones: &GameZones })` takes each open zone out of a copy
of the photo (`WorldPhoto::to_world`, columns shared) and writes its sheet as a close would (`zone/sheet.rs` `write_zone`), copies the sheets of the zones left, and
writes what remains as the game's own. Each sheet notes what it was written over (`SaveRecord::over`, `save/ground.rs`: a digest of the level's file and of every
stamp it or its imprints link to); a load that finds another, or catches up one that left its level, or goes without a level, has its bodies awake
(`wake_bodies`): all of a save, or those of the zone opened. `prepare_save_with` joins the parts into **one** load: `Lands::Game` says how many entities each zone has and who
sleeps, `Prepared::commit` lands each part in its zone. References across parts are by identity: a sheet's `names` say who bore each name. Io:
`ZoneHub::note_game` holds a read game's zones under its ticket, `SceneLoadHub::replace` lands. `SceneLoadHub::{save_game, load_game}` do both at the call;
`SerializationService::{save_game, load_game}` are for a game with no zone, and refuse one that has.

What a studio says of saves older than a patch is `<project>/saves.ron` (`scene/directives/`: `Directives::parse`; `Forget`, `Moved`, `Default`). `direct`
applies them to the `SaveFile` once, in `prepare_save_with`, before any sheet is laid, zones left included; each works on a clone (`Draft`) and
changes nothing when it fails (`DirectiveUnmet`). `SaveFile::directives` notes the names done; `GameZones::directives` carries them, `None` for a game
started with this build, whose save notes every name of the file. A sheet changed loses its `over`. Read through `LevelSource::{directives, level_named}`
(`AssetLevels`: `AssetReader::project_file`, packed at `../saves.ron` and sealed).

Saves of former versions in `<project>/saves/*.ksave` are tried by the built game itself (`khora-sdk/src/saves_tried/`): `run_winit`, started
with `KHORA_TRY_SAVE=<file>`, boots no window, family nor frame (`EngineBootstrap::begin_to_load`), loads it, opens each zone left, and answers
with a `TriedSave` on its standard output. `TriedSave::about` sorts each `ReportKind` (lost, in conflict, to check, not said): a new kind is sorted there.
Build Game (`khora-editor/src/build_game/old_saves.rs`) starts a game per save, in a copy of the build, before it swaps the build in; one refused stops it.

What a game keeps outside its world is a **section** (`save/sections/`, `register_save_section!(T, "name")`): the runtime's `Arc<RwLock<T>>`, in
the save's index after the sheets, msgpack by field name. `SaveSections` (held by `ZoneHub`) takes the values with the zones (`now`), reads a save's
before anything lands (`read`), puts them as it lands (`put`), and keeps the bytes of those no build registers. Plain values only: `check_save_sections`
refuses at boot one that can name an `EntityId` or an `AssetRef`. A section's lock is the game's: never taken under a hub's.

**Sheets** (`sheet/`). `Sheet::between(below, now)` / `Sheet::over(below)`: records in, records out, no World; both
records as this build reads them, entities in capture order. Game saves and imprints are both sheets. A *leaf*
is compared as one value: anything but a struct or a same-variant enum that holds named values (`leaves.rs`);
math structs, `Gauge` and `whole` fields are leaves, newtypes are looked through. A trait column keeps the
level's `Digest`: unchanged, the sheet's value comes back exactly; changed, the rule decides (`merging.rs`:
`merge = …`, or the type's own: `Gauge`, `Counter`, `Best` of `khora_core::merge`; a script's from its declaration,
`DeclaredFieldRecord::merge`, the sheet's own; both read through `Rules`, `sheet/rules.rs`). A script's array or struct, and a
`Vec` field (`MergeRule::List`, given by the derive), merge by their parts from `was`, the sheet's and today's (`sheet/parts.rs`:
paired by equality, then by *name*, the first text, asset or entity inside; over 512 elements, one value). A merged component whose
`check` finds a problem neither side had is the sheet's, whole (`witnesses`, `MergeRefused`). A digest's tags
(`record/digest.rs`) are in files: never renumber them. A sheet from a file goes through `read_over` (`reading.rs`):
each piece is put into the level's component, read whole by today's type, taken out again (`names_today.rs` follows
`formerly`). `was` is kept for a rule that computes and for a value naming an entity (its digest is taken again when
an imprint is copied, `stamp/rekey.rs`). `steps_to_leaf` cuts an inspector path at its leaf. A new math type that is saved goes in `WHOLE_STRUCTS`.

**Two versions of one scene** (`merge/`). `merge_scenes(base, ours, theirs)`: records in, a record and its `MergeConflict`s
out, no World, no stamp. Not a `Sheet::over`, which gives one side reason: a three-way of its own on the sheet's pieces
(`walk`, `leaf_mut`, `Merging`, `is_broken`, `undo_loops`, `place`). What neither rule settles keeps ours and says so;
what one side erased and the other changed is kept, whole (`fate.rs`). An imprint merges as its link and its sheet, part
by part (`sheets.rs`). The invariant: without a conflict, the merge is the same to the byte whoever is `ours`, so
nothing there may choose by side (a tie is cut by digest or by value). No stamp is read: what only a stamp tells is
settled and reported by the load (a member the scene lists beside its imprint, `stamp/claimed.rs`; two members hung
from each other, `sheet/reading.rs`). A value is compared in one form whatever its file (`schema/typing.rs`).
`khora-editor merge` is its Git driver (`khora-editor/src/merge_driver.rs`).

**Stamp links** (`stamp/`). An imprint root carries `Imprint { stamp: AssetUUID }`
(`ToolAuthored`); members are keyed `within(root, inner)` and carry `Member { root, slot }`, written by the
expansion (`tie_to`), left out of scenes and stamps, kept by a snapshot: `imprint_of(world, entity)` reads no stamp.
`detach_imprint` takes both off an outermost imprint. A record keeps an imprint as an
`ImprintRecord { root, stamp, sheet: Sheet }` — `collapse` on save, `expand` on load (the stamp as
the source gives it, then the sheet on top). Its `orders` are of the whole scene (`stamp/siblings.rs`), restored once for all
imprints. A linked scene needs a `StampSource` (`AssetStamps` reads them
through `AssetService`); without one, `NoStamps` makes the load fail, and saves are written expanded. A
missing stamp or a stamp containing itself refuses the load; an imprint whose stamp is unreadable at save time is
written whole, its link kept, reported `WrittenWhole` (`collapse_reporting`). A `.kstamp` is a compact scene file of the subtree (`serialize_subtree`,
`serialize_stamp` — never a link to itself). Spawn with `lay_stamp` (linked) or
`instantiate_subtree`.

**One revision per stamp** (`stamp/revisions.rs`, `StampRevisions`, an `Arc` runtime resource). A running world reads
its stamps through `LaidStamps { source, revisions }`: `stamp` is the revision its imprints were laid from,
`stamp_now` the file. Never hand a running world's lay, save or inspection a raw source: a file edited since would read
as differences of every imprint. A save collapses against the held one; `apply_to_stamp` refuses a newer file.
**Following** (`stamp/follow/`; `khora-io/src/systems/imprint_follow.rs` at `Boundary`, after `scene_intake`):
`asset_reload` calls `note_changed`, `file_follow` files a `FollowRequest`, the `loading` family prepares it (kind
"follows"), `commit` moves every imprint at once, or nothing. `scene/reconcile/` (`Reconciliation::between`, `commit`)
does `(W ⊖ from) ⊕ to` where the two records differ, and keeps every surviving `EntityId`; an untouched imprint takes
steps computed off the frame. The invariant: a follow gives the world that `collapse` then `expand` beside the new files
would open as. Entities of the world's own under a member that goes become roots; two imprints that close a loop
together take that whole path (`follow/whole.rs`). An imprint whose stamps are not all held (it was written whole) is
left alone until a save links it again; one inside it follows by itself. What could not follow is `ProblemSource::Imprints`,
tried again at the next change or reindex. A stamp is read, never served by the asset service: `take_changed_stamps`
maps a changed file, a lost announcement or a reindex to the stamps held. A scene load leases the revisions'
generation with the catalogue's: one read before a follow is filed again. A snapshot (layout 3) carries the revisions its
imprints stand on (`Prepared::take_stamps`); a replace restores them, stale, and the follow brings them on.

**Inspector overrides** (apply / revert). Data side: `stamp/overrides.rs` (`imprint_of`, `stamp_world`,
`apply_to_stamp`, `StampApply`). Editor side: `khora-editor/src/ops/stamp_overrides/mod.rs`
(`json_overrides`, `overridden` — cut at the leaf a file merges as one —, `reverted`, `revert_imprint`) and `commands/stamp.rs`. The root's `translation` /
`rotation` and the `Imprint` link are never overrides. UX: [`editor-ui-ux.md`](./editor-ui-ux.md).

## Traps
- A component with `provenance = Derived | Runtime` found in a scene is skipped (`NotSaved`), not an error.
- `formerly` on a type is matched only after an exact name miss (`registration_named`).
- `capture_save` and `load_game` need the base scene's bytes: a save is meaningless without its scene.

## Skills
- [`build-and-test`](../skills/build-and-test/SKILL.md) — verify (round-trip tests in `khora-data/tests/scene_records/`).
