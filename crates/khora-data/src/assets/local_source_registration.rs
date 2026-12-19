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
    EntityRef, Record, RecordError, ReferenceReader, ReferenceWriter, ReportEntry, ASSET_VARIANT,
    MADE_VARIANT,
};
use crate::scene::schema::trace_refusal;

/// Reads a local source's record: returns its positional form and what the read adapted.
pub type ReadLocalFn =
    fn(&Record, &mut dyn ReferenceReader) -> Result<(Vec<u8>, Vec<ReportEntry>), RecordError>;

/// Builds a local source from its positional form into a store, unless the store holds it.
pub type PublishLocalFn = fn(&[u8], &AssetStore) -> Result<(), String>;

/// Names one local source by its kind and the variant of a reference that carries it.
///
/// One per [`SavedLocalSource`] implementor that has values, submitted beside
/// it with [`LocalSourceRegistration::of`]. A record reader meeting a
/// reference's local form reads it through the registration its kind and
/// variant name, and a snapshot's schema names the local source's form
/// through it. A kind with no local source (`NoLocalSource`) has no local
/// form, and no registration. The boot refuses two registrations under one
/// kind and variant ([`check_local_sources`]).
pub struct LocalSourceRegistration {
    /// The kind of the assets the source makes.
    pub kind: AssetKind,
    /// The variant of a reference that carries the source: `"Procedural"`, `"Inline"`.
    pub variant: &'static str,
    /// Reads the source's record.
    pub read: ReadLocalFn,
    /// Returns the fingerprint of the source's positional form, and whether it is complete.
    pub schema: fn() -> (u64, bool),
    /// Returns the first shape the source saves that only a self-describing input reads.
    ///
    /// The boot refuses such a source ([`check_local_source_shapes`]).
    pub unsupported_shape: fn() -> Option<String>,
    /// Returns the first field of the source's saved forms where their trace stopped.
    pub schema_stopped_at: fn() -> Option<String>,
    /// Builds the source written by position in `bytes` into a store, under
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
            schema: <S as SavedLocalSource<A>>::schema,
            unsupported_shape: <S as SavedLocalSource<A>>::unsupported_shape,
            schema_stopped_at: <S as SavedLocalSource<A>>::schema_stopped_at,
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
/// A saved local source is read back by the shape its type declares, and kept
/// by a snapshot only when traced in full, as a component is: see
/// [`check_component_shapes`](crate::scene::check_component_shapes).
///
/// # Errors
/// The first local source whose saved forms do not trace in full, in a
/// message naming its kind, its variant and the shape it saves, or else the
/// field where its trace stopped when the trace knows it.
pub fn check_local_source_shapes<'a>(
    registrations: impl IntoIterator<Item = &'a LocalSourceRegistration>,
) -> Result<(), String> {
    for registration in registrations {
        let refusal = trace_refusal(
            &format!(
                "the `{}` local source of `{}` assets",
                registration.variant, registration.kind
            ),
            (registration.unsupported_shape)().as_deref(),
            (registration.schema)().1,
            (registration.schema_stopped_at)().as_deref(),
        );
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
    }
    Ok(())
}

/// Reads the record of an `S`, and returns its positional form.
fn read_local<A, S: SavedLocalSource<A>>(
    payload: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<(Vec<u8>, Vec<ReportEntry>), RecordError> {
    let (source, report) = S::from_payload(payload, references)?;
    let mut bytes = Vec::new();
    source.to_positional(&mut bytes, &mut NoEntities)?;
    Ok((bytes, report))
}

/// Builds the `S` written by position in `bytes` into `store`'s `Assets<A>`, unless it holds its uuid.
///
/// A copy shed is put back, under the generation it kept: the same source
/// builds the same value.
///
/// # Errors
/// When `bytes` hold no `S`.
fn publish_local<A: Asset, S: SavedLocalSource<A>>(
    bytes: &[u8],
    store: &AssetStore,
) -> Result<(), String> {
    let source = S::from_positional(bytes, &mut NoEntities).map_err(|error| error.0)?;
    let uuid = source.uuid();
    let copies = store.store::<A>();
    if copies.read_recovered().contains(&uuid) {
        return Ok(());
    }
    // Built outside the lock: a build may be long (a generated mesh).
    let built = AssetHandle::new(source.build());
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

/// The references of a local source written by position: it holds no entity.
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
    use khora_core::asset::{kinds, ProceduralMesh};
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

    /// A registration of `kind` under `variant`, reading nothing.
    fn under(kind: AssetKind, variant: &'static str) -> LocalSourceRegistration {
        LocalSourceRegistration {
            kind,
            variant,
            read: |_, _| Ok((Vec::new(), Vec::new())),
            schema: || (0, true),
            unsupported_shape: || None,
            schema_stopped_at: || None,
            publish: |_, _| Ok(()),
        }
    }

    /// Each local source the engine saves is registered once, by its kind and variant.
    ///
    /// It reads its record into its positional form; a kind with no local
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
            name: String::new(),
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
            <ProceduralMesh as SavedLocalSource<Mesh>>::from_positional(&bytes, &mut Refusing)
                .expect("its positional form reads back"),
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
        let flattened = LocalSourceRegistration {
            unsupported_shape: || Some("a flattened field".to_owned()),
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

    /// A local source written by position is built into the store once, under
    /// the uuid of its content.
    ///
    /// Published again, the store holds it and nothing lands; bytes that read
    /// back as no source are refused.
    #[test]
    fn a_local_source_is_published_under_its_uuid_unless_held() {
        const READER: &str = "local_source_registration_tests";
        let registration = LocalSourceRegistration::of::<Mesh, ProceduralMesh>();
        let cube = ProceduralMesh::unit_cube();
        let uuid = LocalSource::<Mesh>::uuid(&cube);
        let mut bytes = Vec::new();
        SavedLocalSource::<Mesh>::to_positional(&cube, &mut bytes, &mut NoEntities)
            .expect("a procedural mesh is written by position");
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
}
