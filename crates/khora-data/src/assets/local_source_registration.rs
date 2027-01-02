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

//! [`LocalSourceRegistration`], how a record reader reads a local source by
//! its kind and the variant that carries it.

use std::collections::HashSet;

use khora_core::asset::{Asset, AssetHandle, AssetKind, LocalSource};
use khora_core::ecs::entity::EntityId;
use khora_core::sync::RwLockExt;

use super::Rereadable;

use super::{AssetStore, SavedLocalSource};
use crate::scene::record::{
    variant_of, EntityRef, OwnRecord, Record, RecordError, ReferenceReader, ReferenceWriter,
    ReportEntry, ASSET_VARIANT, MADE_VARIANT,
};
use crate::scene::schema::TraceSummary;

/// Reads a local source's record: returns its bytes and what the read adapted.
pub type ReadLocalFn =
    fn(&Record, &mut dyn ReferenceReader) -> Result<(Vec<u8>, Vec<ReportEntry>), RecordError>;

/// Builds a local source from its bytes into a store, unless the store holds it.
pub type PublishLocalFn = fn(&[u8], &AssetStore) -> Result<(), String>;

/// Names one local source by its kind and the variant of a reference that carries it.
///
/// One per [`SavedLocalSource`] implementor that has values, submitted beside
/// it with [`LocalSourceRegistration::of`]. A record reader meeting a
/// reference's local form reads it through the registration its kind and
/// variant name, and the schema of a reference says through it whether the
/// source's forms trace in full. A kind with no local source (`NoLocalSource`) has no local
/// form, and no registration. The boot refuses two registrations under one
/// kind and variant ([`check_local_sources`]).
pub struct LocalSourceRegistration {
    /// The kind of the assets the source makes.
    pub kind: AssetKind,
    /// The variant of a reference that carries the source: `"Procedural"`, `"Inline"`.
    pub variant: &'static str,
    /// Reads the source's record.
    pub read: ReadLocalFn,
    /// Returns what the trace of the source's saved forms says, traced once.
    ///
    /// The boot refuses a source whose saved forms do not trace in full
    /// ([`check_local_source_shapes`]).
    pub traced: fn() -> &'static TraceSummary,
    /// Builds the source its bytes hold into a store, under
    /// the uuid of its content, unless the store holds that uuid.
    ///
    /// Returns why the source could not be read back.
    pub publish: PublishLocalFn,
}

impl LocalSourceRegistration {
    /// Returns the registration of `S`, the local source of `A`'s references.
    pub const fn of<A: Asset, S: SavedLocalSource<A>>() -> Self {
        Self {
            kind: A::KIND,
            variant: <S as LocalSource<A>>::VARIANT,
            read: read_local::<A, S>,
            traced: <S as SavedLocalSource<A>>::traced,
            publish: publish_local::<A, S>,
        }
    }

    /// Returns the registration of the local source of `kind` that `variant` names, if any.
    pub fn named(kind: AssetKind, variant: &str) -> Option<&'static Self> {
        Self::all()
            .find(|registration| registration.kind == kind && registration.variant == variant)
    }

    /// Returns every registration linked into the program.
    pub fn all() -> impl Iterator<Item = &'static Self> {
        inventory::iter::<Self>.into_iter()
    }
}

inventory::collect!(LocalSourceRegistration);

/// Checks that `registrations` name each local source by a kind and variant of its own.
///
/// # Errors
/// The first kind and variant two registrations share, or a variant that
/// names a form every reference has (`Asset`, `Made`), in a message saying so.
pub fn check_local_sources<'a>(
    registrations: impl IntoIterator<Item = &'a LocalSourceRegistration>,
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for registration in registrations {
        let variant = registration.variant;
        if variant == ASSET_VARIANT || variant == MADE_VARIANT {
            return Err(format!(
                "a local source is carried by `{variant}`, a form every asset reference has"
            ));
        }
        if !seen.insert((registration.kind, variant)) {
            return Err(format!(
                "two local sources of the kind `{}` are carried by `{variant}`",
                registration.kind
            ));
        }
    }
    Ok(())
}

/// Checks that the saved forms of every local source of `registrations` trace in full.
///
/// A saved local source is read back by the shape its type declares, as a
/// component is: see [`check_component_shapes`](crate::scene::check_component_shapes).
///
/// # Errors
/// The first local source whose saved forms do not trace in full, in a
/// message naming its kind, its variant and the shape it saves, or else the
/// field where its trace stopped when the trace knows it.
pub fn check_local_source_shapes<'a>(
    registrations: impl IntoIterator<Item = &'a LocalSourceRegistration>,
) -> Result<(), String> {
    for registration in registrations {
        let refusal = (registration.traced)().refusal(&format!(
            "the `{}` local source of `{}` assets",
            registration.variant, registration.kind
        ));
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
    }
    Ok(())
}

/// Reads the record of an `S`, and returns its bytes.
fn read_local<A, S: SavedLocalSource<A>>(
    payload: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<(Vec<u8>, Vec<ReportEntry>), RecordError> {
    let (source, report) = S::from_payload(payload, references)?;
    Ok((local_source_to_bytes(&source)?, report))
}

/// Builds the `S` that `bytes` hold into `store`'s `Assets<A>`, unless it holds its uuid.
///
/// A copy shed is put back, under the generation it kept: the same source
/// builds the same value.
///
/// # Errors
/// When `bytes` hold no `S`, or one nothing is built from.
fn publish_local<A: Asset, S: SavedLocalSource<A>>(
    bytes: &[u8],
    store: &AssetStore,
) -> Result<(), String> {
    let source = local_source_from_bytes::<A, S>(bytes).map_err(|error| error.0)?;
    let uuid = source.uuid();
    let copies = store.store::<A>();
    if copies.read_recovered().contains(&uuid) {
        return Ok(());
    }
    // Built outside the lock: a build may be long (a generated mesh).
    let built = AssetHandle::new(source.build()?);
    let mut copies = copies.write_recovered();
    let stored = copies.restore(uuid, built.clone())
        || (!copies.contains(&uuid) && {
            copies.insert(uuid, built);
            true
        });
    // The source builds this value again: its bytes can be shed.
    if let Some(generation) = copies.generation(&uuid).filter(|_| stored) {
        store.ledger::<Rereadable>().mark(uuid, generation);
    }
    Ok(())
}

/// Returns `source` as bytes [`local_source_from_bytes`] reads back: its record, written whole.
///
/// # Errors
/// When the source cannot be written as a record.
pub(crate) fn local_source_to_bytes<A, S: SavedLocalSource<A>>(
    source: &S,
) -> Result<Vec<u8>, RecordError> {
    let record = Record::Variant {
        enum_name: String::new().into(),
        variant: S::VARIANT.into(),
        payload: source.to_payload(&mut NoEntities)?,
    };
    rmp_serde::to_vec(&OwnRecord(record)).map_err(|error| RecordError(error.to_string()))
}

/// Returns the source whose bytes [`local_source_to_bytes`] wrote.
///
/// Written by this very build, the record is read with nothing to adapt.
///
/// # Errors
/// When `bytes` hold no source of this kind.
pub(crate) fn local_source_from_bytes<A, S: SavedLocalSource<A>>(
    bytes: &[u8],
) -> Result<S, RecordError> {
    let OwnRecord(record) =
        rmp_serde::from_slice(bytes).map_err(|error| RecordError(error.to_string()))?;
    let (_, payload) = variant_of(&record)?;
    S::from_payload(&payload, &mut NoEntities).map(|(source, _)| source)
}

/// The references of a local source's bytes: it holds no entity.
struct NoEntities;

impl ReferenceWriter for NoEntities {
    fn write_entity(&mut self, _: EntityId) -> EntityRef {
        EntityRef::Outside
    }
}

impl ReferenceReader for NoEntities {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        Err(RecordError(format!(
            "a local source holds no entity: {reference:?}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use khora_core::asset::{kinds, InlineMaterial, Material, ProceduralMesh};
    use khora_core::ecs::entity::EntityId;
    use khora_core::renderer::api::gpu_scene::Mesh;

    use super::*;
    use crate::assets::{Arrival, ArrivalKind, ArrivalsRead};
    use crate::scene::record::VariantPayload;

    /// Reads no entity: a local source holds none.
    struct Refusing;

    impl ReferenceReader for Refusing {
        fn read_entity(&mut self, _: EntityRef) -> Result<EntityId, RecordError> {
            Err(RecordError("a local source holds no entity".to_owned()))
        }
    }

    /// The summary of a saved form traced in full.
    static COMPLETE: TraceSummary = TraceSummary {
        complete: true,
        unsupported: None,
        stopped_at: None,
    };

    /// A registration of `kind` under `variant`, reading nothing.
    fn under(kind: AssetKind, variant: &'static str) -> LocalSourceRegistration {
        LocalSourceRegistration {
            kind,
            variant,
            read: |_, _| Ok((Vec::new(), Vec::new())),
            traced: || &COMPLETE,
            publish: |_, _| Ok(()),
        }
    }

    /// Each local source the engine saves is registered once, by its kind and variant.
    ///
    /// It reads its record into its bytes; a kind with no local
    /// source has no registration.
    #[test]
    fn each_local_source_is_found_by_its_kind_and_variant() {
        assert!(check_local_sources(LocalSourceRegistration::all()).is_ok());
        assert!(LocalSourceRegistration::named(kinds::MESH, "Procedural").is_some());
        assert!(LocalSourceRegistration::named(kinds::MATERIAL, "Inline").is_some());
        assert!(
            LocalSourceRegistration::named(kinds::MESH, "Inline").is_none(),
            "a variant is looked up for its own kind"
        );
        assert!(LocalSourceRegistration::named(kinds::FONT, "Local").is_none());
        assert!(LocalSourceRegistration::named(kinds::MESH, "Asset").is_none());

        let cube = ProceduralMesh::unit_cube();
        let mut writer = NoEntities;
        let payload = Record::Struct {
            name: String::new().into(),
            fields: match SavedLocalSource::<Mesh>::to_payload(&cube, &mut writer) {
                Ok(VariantPayload::Struct(fields)) => fields,
                other => panic!("a procedural mesh is recorded as a struct: {other:?}"),
            },
        };
        let registration = LocalSourceRegistration::of::<Mesh, ProceduralMesh>();
        assert_eq!(
            (registration.kind, registration.variant),
            (kinds::MESH, "Procedural")
        );
        let (bytes, report) = (registration.read)(&payload, &mut Refusing).expect("it reads");
        assert!(report.is_empty(), "{report:?}");
        assert_eq!(
            local_source_from_bytes::<Mesh, ProceduralMesh>(&bytes).expect("its bytes read back"),
            cube
        );
    }

    /// The boot refuses two local sources of one kind carried by one variant.
    ///
    /// It refuses one carried by a form every reference has too; two kinds
    /// may share a variant.
    #[test]
    fn a_variant_carrying_two_local_sources_of_a_kind_is_refused() {
        let (mesh, sound) = (kinds::MESH, kinds::SOUND);
        assert!(check_local_sources([&under(mesh, "Procedural"), &under(mesh, "Inline")]).is_ok());
        assert!(check_local_sources([&under(mesh, "Local"), &under(sound, "Local")]).is_ok());
        let twice = check_local_sources([&under(mesh, "Procedural"), &under(mesh, "Procedural")]);
        assert!(twice.is_err_and(|message| message.contains("`Procedural`")));
        assert!(check_local_sources([&under(mesh, ASSET_VARIANT)]).is_err());
        assert!(check_local_sources([&under(mesh, MADE_VARIANT)]).is_err());
    }

    /// The boot accepts the linked local sources, and refuses the first one
    /// saving a shape read by its shape, naming its variant, its kind and the shape.
    #[test]
    fn check_local_source_shapes_refuses_a_source_saving_a_shape_read_by_its_shape() {
        static FLATTENED: LazyLock<TraceSummary> = LazyLock::new(|| TraceSummary {
            complete: false,
            unsupported: Some("a flattened field".to_owned()),
            stopped_at: None,
        });
        let flattened = LocalSourceRegistration {
            traced: || &*FLATTENED,
            ..under(kinds::MESH, "Sculpted")
        };

        assert!(check_local_source_shapes(LocalSourceRegistration::all()).is_ok());
        let refusal = check_local_source_shapes([&under(kinds::MESH, "Inline"), &flattened]);
        assert!(
            refusal.as_ref().is_err_and(|refusal| {
                refusal.contains("`Sculpted` local source")
                    && refusal.contains(&kinds::MESH.to_string())
                    && refusal.contains("a flattened field")
            }),
            "{refusal:?}"
        );
    }

    /// A local source's trace is made once and kept: every call returns the same summary.
    ///
    /// The registration and the type return the one summary, and asking whether
    /// every material was traced in full traces an inline material nothing more.
    #[test]
    fn a_local_source_is_traced_once() {
        let procedural =
            LocalSourceRegistration::named(kinds::MESH, "Procedural").expect("registered");
        let first = (procedural.traced)();
        assert!(
            std::ptr::eq(first, (procedural.traced)()),
            "a second call traced the procedural source again"
        );
        assert!(std::ptr::eq(
            first,
            <ProceduralMesh as SavedLocalSource<Mesh>>::traced()
        ));
        assert!(first.complete, "{first:?}");

        let inline = LocalSourceRegistration::named(kinds::MATERIAL, "Inline").expect("registered");
        let first = (inline.traced)();
        assert!(
            std::ptr::eq(first, (inline.traced)()),
            "a second call traced the inline source again"
        );
        let _ = crate::scene::materials_traced_in_full();
        assert!(
            std::ptr::eq(
                first,
                <InlineMaterial as SavedLocalSource<Box<dyn Material>>>::traced()
            ),
            "asking of every material traced the inline source again"
        );
        assert!(first.complete, "{first:?}");
    }

    /// A local source's bytes are built into the store once, under the uuid of
    /// its content.
    ///
    /// Published again, the store holds it and nothing lands; bytes that read
    /// back as no source are refused.
    #[test]
    fn a_local_source_is_published_under_its_uuid_unless_held() {
        const READER: &str = "local_source_registration_tests";
        let registration = LocalSourceRegistration::of::<Mesh, ProceduralMesh>();
        let cube = ProceduralMesh::unit_cube();
        let uuid = LocalSource::<Mesh>::uuid(&cube);
        let bytes = local_source_to_bytes::<Mesh, _>(&cube).expect("a procedural mesh is written");
        let store = AssetStore::new();
        let arrived = || match store.store::<Mesh>().read().unwrap().arrivals(READER) {
            ArrivalsRead::Since(arrivals) => arrivals,
            ArrivalsRead::Resync => Vec::new(),
        };
        let _ = arrived();

        assert_eq!((registration.publish)(&bytes, &store), Ok(()));
        assert!(
            store.store::<Mesh>().read().unwrap().contains(&uuid),
            "the cube is built under the uuid of its content"
        );
        assert_eq!(
            arrived(),
            vec![Arrival {
                uuid,
                kind: ArrivalKind::Landed,
            }]
        );

        assert_eq!((registration.publish)(&bytes, &store), Ok(()));
        assert!(
            arrived().is_empty(),
            "a source the store holds is not built again"
        );
        assert!(
            (registration.publish)(&[], &store).is_err(),
            "bytes holding no source are refused"
        );
    }

    /// A source nothing is built from is refused with its reason, and the
    /// store holds nothing for it.
    #[test]
    fn a_local_source_that_does_not_build_is_refused() {
        let registration = LocalSourceRegistration::of::<Mesh, ProceduralMesh>();
        let sphere = ProceduralMesh::new(
            khora_core::asset::ProceduralMeshKind::Sphere,
            [1.0, 65536.0, 65536.0, 0.0],
        );
        let bytes =
            local_source_to_bytes::<Mesh, _>(&sphere).expect("a procedural mesh is written");
        let store = AssetStore::new();

        let refused = (registration.publish)(&bytes, &store).expect_err("an oversized sphere");
        assert!(refused.contains("segments"), "{refused}");
        let uuid = LocalSource::<Mesh>::uuid(&sphere);
        assert!(!store.store::<Mesh>().read().unwrap().contains(&uuid));
    }
}
