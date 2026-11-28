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

//! The snapshot's form of an [`AssetRef`]: an enum named for its kind, its
//! variant the form, a local source by its positional bytes.
//!
//! A positional writer and reader, the schema trace and the reference
//! collector meet a reference in this form; a record reader hands it one.

use std::marker::PhantomData;

use khora_core::asset::{Asset, LocalSource};
use serde::de::{self, DeserializeSeed, EnumAccess, SeqAccess, VariantAccess, Visitor};
use serde::ser;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::no_entities::NoEntities;
use super::snapshot_form::SnapshotForm;
use super::AssetRef;
use crate::assets::SavedLocalSource;
use crate::scene::record::{Record, ASSET_VARIANT, MADE_VARIANT};

/// The forms of a reference that names a uuid: to an asset, to a value made in code.
const UUID_FORMS: &[&str] = &[ASSET_VARIANT, MADE_VARIANT];

/// An asset reference of kind `A` as a snapshot form reads back.
///
/// Read as an enum named for the kind, its variants the forms of `A`'s
/// references (`Asset`, `Made`, its local source's when it has values): a
/// snapshot's schema reads the kind and the local source from them, and a
/// record reader hands a reference this form, its variant by name.
pub(super) struct Snapshot<A: Asset>(pub(super) SnapshotForm<A::LocalSource>);

impl<A: Asset> Snapshot<A>
where
    A::LocalSource: SavedLocalSource<A>,
{
    /// The forms of `A`'s references, in the order a snapshot indexes them.
    ///
    /// A kind whose local source has no value has no local form.
    pub(super) const VARIANTS: &'static [&'static str] =
        if <A::LocalSource as SavedLocalSource<A>>::HAS_VALUES {
            Self::EVERY_FORM
        } else {
            UUID_FORMS
        };

    /// The forms of a reference whose local source has values.
    const EVERY_FORM: &'static [&'static str] =
        &[ASSET_VARIANT, MADE_VARIANT, local_variant::<A>()];

    /// Returns `reference` as a snapshot form writes it, borrowed.
    pub(super) fn of(reference: &AssetRef<A>) -> impl Serialize + '_
    where
        A::LocalSource: SavedLocalSource<A>,
    {
        SnapshotOf(reference)
    }
}

impl<'de, A> Deserialize<'de> for Snapshot<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_enum(
            A::KIND.name(),
            Self::VARIANTS,
            SnapshotVisitor::<A>(PhantomData),
        )
    }
}

/// Returns the variant name of `A`'s local form.
pub(super) const fn local_variant<A: Asset>() -> &'static str {
    <A::LocalSource as LocalSource<A>>::VARIANT
}

/// An asset reference of kind `A`, borrowed, written in the form a snapshot
/// holds it: an enum named for the kind, its variant the form.
///
/// A local source is written by its own positional form ([`LocalForm`]).
struct SnapshotOf<'a, A: Asset>(&'a AssetRef<A>);

impl<A> Serialize for SnapshotOf<'_, A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = A::KIND.name();
        match self.0 {
            AssetRef::Asset(uuid) => {
                serializer.serialize_newtype_variant(kind, 0, ASSET_VARIANT, uuid)
            }
            AssetRef::Made(uuid) => {
                serializer.serialize_newtype_variant(kind, 1, MADE_VARIANT, uuid)
            }
            AssetRef::Local(source) => serializer.serialize_newtype_variant(
                kind,
                2,
                local_variant::<A>(),
                &LocalForm::<A>(source),
            ),
        }
    }
}

/// A local source as the payload of its snapshot form: its positional bytes,
/// computed only when written.
///
/// A serializer that says it is human-readable at this payload asks for the
/// source's identity, not its bytes, and gets the sixteen bytes of its uuid:
/// the reference collector does (`assets/references/reference_collector/`).
/// No format writes a snapshot form human-readably: a human-readable one
/// writes the JSON form, and a record writer the record.
struct LocalForm<'a, A: Asset>(&'a A::LocalSource);

impl<A> Serialize for LocalForm<'_, A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            let uuid = <A::LocalSource as LocalSource<A>>::uuid(self.0);
            return serializer.serialize_bytes(uuid.as_bytes());
        }
        let mut bytes = Vec::new();
        self.0
            .to_positional(&mut bytes, &mut NoEntities)
            .map_err(<S::Error as ser::Error>::custom)?;
        bytes.serialize(serializer)
    }
}

/// Reads the snapshot's form of a reference of kind `A`.
struct SnapshotVisitor<A>(PhantomData<A>);

impl<'de, A> Visitor<'de> for SnapshotVisitor<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    type Value = Snapshot<A>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a form of a reference to a {}", A::KIND)
    }

    fn visit_enum<E: EnumAccess<'de>>(self, data: E) -> Result<Snapshot<A>, E::Error> {
        let (index, variant) = data.variant_seed(FormIndex::<A>(PhantomData))?;
        let form = match index {
            0 => SnapshotForm::Asset(variant.newtype_variant()?),
            1 => SnapshotForm::Made(variant.newtype_variant()?),
            _ => variant.newtype_variant_seed(LocalSeed::<A>(PhantomData))?,
        };
        Ok(Snapshot(form))
    }
}

/// Reads the payload of a reference's local form: its positional bytes, or
/// the record a record reader hands undecoded.
///
/// A record reader decodes a local source itself when a
/// [`LocalSourceRegistration`](crate::assets::LocalSourceRegistration) names
/// its variant, so what the read adapted is reported at its path. It hands
/// any other source over as a newtype wrapping its record, read here by the
/// source's own [`SavedLocalSource::from_payload`]: nothing carries what that
/// read adapted back to the reader, so a read that adapted something is
/// refused, naming the registration that would report it.
struct LocalSeed<A>(PhantomData<A>);

impl<'de, A> DeserializeSeed<'de> for LocalSeed<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    type Value = SnapshotForm<A::LocalSource>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de, A> Visitor<'de> for LocalSeed<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    type Value = SnapshotForm<A::LocalSource>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the positional bytes or the record of a `{}` local source",
            local_variant::<A>()
        )
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        // A length hint is the input's claim: it only caps the first allocation.
        let mut bytes = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(4096));
        while let Some(byte) = seq.next_element::<u8>()? {
            bytes.push(byte);
        }
        Ok(SnapshotForm::Local(bytes))
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        let record = Record::deserialize(deserializer)?;
        let (source, report) = A::LocalSource::from_payload(&record, &mut NoEntities)
            .map_err(<D::Error as de::Error>::custom)?;
        if !report.is_empty() {
            return Err(<D::Error as de::Error>::custom(format!(
                "the `{}` local source adapted its record ({report:?}), and no \
                 `LocalSourceRegistration` names it so the load can report it",
                local_variant::<A>()
            )));
        }
        Ok(SnapshotForm::Source(source))
    }
}

/// Reads which form of `A`'s references a snapshot holds: by its index, or
/// by its name as a record reader hands it.
struct FormIndex<A>(PhantomData<A>);

impl<'de, A> DeserializeSeed<'de> for FormIndex<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    type Value = usize;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<usize, D::Error> {
        deserializer.deserialize_identifier(self)
    }
}

impl<'de, A> Visitor<'de> for FormIndex<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    type Value = usize;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "one of {:?}", Snapshot::<A>::VARIANTS)
    }

    fn visit_u64<E: de::Error>(self, index: u64) -> Result<usize, E> {
        usize::try_from(index)
            .ok()
            .filter(|index| *index < Snapshot::<A>::VARIANTS.len())
            .ok_or_else(|| E::invalid_value(de::Unexpected::Unsigned(index), &self))
    }

    fn visit_str<E: de::Error>(self, name: &str) -> Result<usize, E> {
        let variants = Snapshot::<A>::VARIANTS;
        variants
            .iter()
            .position(|variant| *variant == name)
            .ok_or_else(|| E::unknown_variant(name, variants))
    }
}
