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

//! A field whose reference carries a local source, registered or not.

use std::sync::LazyLock;

use super::*;
use crate::scene::schema::TraceSummary;

/// A chime: a sound made from its pitch, a kind whose local source is linked
/// in with no `LocalSourceRegistration` beside it.
struct Chime;

impl khora_core::asset::Stored for Chime {}

impl khora_core::asset::Asset for Chime {
    const KIND: khora_core::asset::AssetKind = khora_core::asset::kinds::SOUND;
    type LocalSource = Pitch;

    fn dependencies(&self, _: &mut Vec<khora_core::asset::NamedAsset>) {}
}

/// The pitch a chime is made from, in hertz.
#[derive(Debug, Clone, PartialEq)]
struct Pitch(f32);

impl LocalSource<Chime> for Pitch {
    const VARIANT: &'static str = "Pitch";

    fn uuid(&self) -> AssetUUID {
        AssetUUID::new_v5(&format!("pitch/{}", self.0))
    }

    fn build(&self) -> Result<Chime, String> {
        Ok(Chime)
    }
}

impl SavedLocalSource<Chime> for Pitch {
    fn to_payload(
        &self,
        _: &mut dyn ReferenceWriter,
    ) -> Result<crate::scene::record::VariantPayload, RecordError> {
        Ok(crate::scene::record::VariantPayload::Newtype(Box::new(
            crate::scene::record::Record::F32(self.0),
        )))
    }

    fn from_payload(
        payload: &crate::scene::record::Record,
        _: &mut dyn ReferenceReader,
    ) -> Result<(Self, Vec<crate::scene::record::ReportEntry>), RecordError> {
        match payload {
            crate::scene::record::Record::F32(hz) => Ok((Self(*hz), Vec::new())),
            other => Err(RecordError(format!("no pitch: {other:?}"))),
        }
    }

    fn to_positional(
        &self,
        out: &mut Vec<u8>,
        references: &mut dyn ReferenceWriter,
    ) -> Result<(), RecordError> {
        to_positional(&self.0, out, references)
    }

    fn from_positional(
        bytes: &[u8],
        references: &mut dyn ReferenceReader,
    ) -> Result<Self, RecordError> {
        from_positional::<f32>(bytes, references).map(Self)
    }

    fn traced() -> &'static TraceSummary {
        static TRACED: LazyLock<TraceSummary> = LazyLock::new(|| TraceSummary {
            fingerprint: crate::scene::schema::fingerprint_of("Pitch"),
            complete: true,
            unsupported: None,
            stopped_at: None,
        });
        &TRACED
    }

    fn to_json(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!(self.0))
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        value
            .as_f64()
            .map(|hz| Self(hz as f32))
            .ok_or_else(|| "no pitch".to_owned())
    }
}

/// A gong: a sound made from a pitch, whose unregistered local source is
/// carried by the variant a registered one is carried by (`Local`).
struct Gong;

impl khora_core::asset::Stored for Gong {}

impl khora_core::asset::Asset for Gong {
    const KIND: khora_core::asset::AssetKind = khora_core::asset::kinds::SOUND;
    type LocalSource = Pitch;

    fn dependencies(&self, _: &mut Vec<khora_core::asset::NamedAsset>) {}
}

impl LocalSource<Gong> for Pitch {
    const VARIANT: &'static str = "Local";

    fn uuid(&self) -> AssetUUID {
        LocalSource::<Chime>::uuid(self)
    }

    fn build(&self) -> Result<Gong, String> {
        Ok(Gong)
    }
}

/// A gong's pitch is saved as a chime's is.
impl SavedLocalSource<Gong> for Pitch {
    fn to_payload(
        &self,
        references: &mut dyn ReferenceWriter,
    ) -> Result<crate::scene::record::VariantPayload, RecordError> {
        SavedLocalSource::<Chime>::to_payload(self, references)
    }

    fn from_payload(
        payload: &crate::scene::record::Record,
        references: &mut dyn ReferenceReader,
    ) -> Result<(Self, Vec<crate::scene::record::ReportEntry>), RecordError> {
        <Self as SavedLocalSource<Chime>>::from_payload(payload, references)
    }

    fn to_positional(
        &self,
        out: &mut Vec<u8>,
        references: &mut dyn ReferenceWriter,
    ) -> Result<(), RecordError> {
        SavedLocalSource::<Chime>::to_positional(self, out, references)
    }

    fn from_positional(
        bytes: &[u8],
        references: &mut dyn ReferenceReader,
    ) -> Result<Self, RecordError> {
        <Self as SavedLocalSource<Chime>>::from_positional(bytes, references)
    }

    fn traced() -> &'static TraceSummary {
        <Self as SavedLocalSource<Chime>>::traced()
    }

    fn to_json(&self) -> Option<serde_json::Value> {
        SavedLocalSource::<Chime>::to_json(self)
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        <Self as SavedLocalSource<Chime>>::from_json(value)
    }
}

/// A temple: the gong it strikes, a reference field.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Temple {
    strikes: AssetRef<Gong>,
}

/// A drum: a sound made from its beat, whose unregistered local source reads
/// an older record by adapting it.
struct Drum;

impl khora_core::asset::Stored for Drum {}

impl khora_core::asset::Asset for Drum {
    const KIND: khora_core::asset::AssetKind = khora_core::asset::kinds::SOUND;
    type LocalSource = Beat;

    fn dependencies(&self, _: &mut Vec<khora_core::asset::NamedAsset>) {}
}

/// The beats per minute a drum is made from; a record without them reads as
/// a still drum, reported defaulted.
#[derive(Debug, Clone, PartialEq)]
struct Beat(f32);

impl LocalSource<Drum> for Beat {
    const VARIANT: &'static str = "Beat";

    fn uuid(&self) -> AssetUUID {
        AssetUUID::new_v5(&format!("beat/{}", self.0))
    }

    fn build(&self) -> Result<Drum, String> {
        Ok(Drum)
    }
}

impl SavedLocalSource<Drum> for Beat {
    fn to_payload(
        &self,
        _: &mut dyn ReferenceWriter,
    ) -> Result<crate::scene::record::VariantPayload, RecordError> {
        Ok(crate::scene::record::VariantPayload::Newtype(Box::new(
            crate::scene::record::Record::F32(self.0),
        )))
    }

    fn from_payload(
        payload: &crate::scene::record::Record,
        _: &mut dyn ReferenceReader,
    ) -> Result<(Self, Vec<crate::scene::record::ReportEntry>), RecordError> {
        use crate::scene::record::{Record, ReportEntry, ReportKind};
        match payload {
            Record::F32(bpm) => Ok((Self(*bpm), Vec::new())),
            _ => Ok((
                Self(0.0),
                vec![ReportEntry {
                    entity: None,
                    component: None,
                    path: "bpm".to_owned(),
                    kind: ReportKind::Defaulted,
                }],
            )),
        }
    }

    fn to_positional(
        &self,
        out: &mut Vec<u8>,
        references: &mut dyn ReferenceWriter,
    ) -> Result<(), RecordError> {
        to_positional(&self.0, out, references)
    }

    fn from_positional(
        bytes: &[u8],
        references: &mut dyn ReferenceReader,
    ) -> Result<Self, RecordError> {
        from_positional::<f32>(bytes, references).map(Self)
    }

    fn traced() -> &'static TraceSummary {
        static TRACED: LazyLock<TraceSummary> = LazyLock::new(|| TraceSummary {
            fingerprint: crate::scene::schema::fingerprint_of("Beat"),
            complete: true,
            unsupported: None,
            stopped_at: None,
        });
        &TRACED
    }

    fn to_json(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!(self.0))
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        value
            .as_f64()
            .map(|bpm| Self(bpm as f32))
            .ok_or_else(|| "no beat".to_owned())
    }
}

/// A band: the drum it plays, a reference field.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Band {
    plays: AssetRef<Drum>,
}

/// A bell: the chime it rings, a reference field.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Bell {
    rings: AssetRef<Chime>,
}

/// The snapshot fingerprint of a reference field names its kind's local
/// source, as the component's does: a change to that source's positional
/// form must refuse an older snapshot, not read its bytes in the new layout.
#[test]
fn a_reference_field_fingerprint_names_its_local_source() {
    let mesh = schema_of::<AssetRef<Mesh>>();
    let material = schema_of::<AssetRef<Box<dyn Material>>>();
    let font = schema_of::<AssetRef<Font>>();
    assert_ne!(
        mesh.fingerprint(),
        font.fingerprint(),
        "a procedural mesh and no local source trace alike: {mesh} / {font}"
    );
    assert_ne!(
        mesh.fingerprint(),
        material.fingerprint(),
        "a procedural mesh and an inline material trace alike: {mesh} / {material}"
    );
}

/// A field whose reference carries its local source reads back from the
/// record it was saved as, whether or not that source was registered by
/// hand: a save never writes what its own load refuses.
#[test]
fn a_local_source_saved_in_a_field_reads_back_from_its_record() {
    let bell = Bell {
        rings: AssetRef::Local(Pitch(440.0)),
    };
    let record = to_record(&bell, &mut NoEntities).expect("a bell writes its record");

    let back = from_record::<Bell>(&record, &mut NoEntities);
    assert!(
        matches!(&back, Ok(back) if back.rings == bell.rings),
        "a bell does not read back what it wrote: {back:?}"
    );
}

/// A local source no registration names, carried by the variant a registered
/// one is carried by, is read by its own codec, never by that registration:
/// its record reads back, and its snapshot schema is not the other's.
#[test]
fn a_local_source_sharing_a_registered_variant_is_read_by_its_own_codec() {
    let temple = Temple {
        strikes: AssetRef::Local(Pitch(220.0)),
    };
    let record = to_record(&temple, &mut NoEntities).expect("a temple writes its record");
    let back = from_record::<Temple>(&record, &mut NoEntities);
    let schema = schema_of::<AssetRef<Gong>>();

    assert!(
        matches!(&back, Ok(back) if back.strikes == temple.strikes) && !schema.is_complete(),
        "a temple reads back {back:?}; a gong's snapshot is guarded by {schema}"
    );
}

/// A local source no registration names, whose read adapted its record, is
/// refused: nothing carries that report to the load, so it is never swallowed.
#[test]
fn an_unregistered_local_source_that_adapts_its_record_is_refused() {
    use crate::scene::record::{Record, VariantPayload};

    let band = Band {
        plays: AssetRef::Local(Beat(120.0)),
    };
    let record = to_record(&band, &mut NoEntities).expect("a band writes its record");
    assert!(
        from_record::<Band>(&record, &mut NoEntities).is_ok(),
        "a band reads back its own record"
    );

    let mut older = record.clone();
    let Record::Struct { fields, .. } = &mut older else {
        panic!("a band is recorded field by field: {older:?}")
    };
    let Some((_, Record::Variant { payload, .. })) = fields.first_mut() else {
        panic!("a band records its drum as a form: {fields:?}")
    };
    *payload = VariantPayload::Unit;

    let read = from_record::<Band>(&older, &mut NoEntities);
    assert!(
        read.as_ref()
            .is_err_and(|error| error.0.contains("LocalSourceRegistration")),
        "an adapted read of an unregistered source went through unreported: {read:?}"
    );
}
