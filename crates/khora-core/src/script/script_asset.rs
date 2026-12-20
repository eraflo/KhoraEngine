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

//! [`ScriptAsset`], the asset a script value holds: its uuid, its kind and its form.

use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::asset::{AssetKind, AssetUUID, NamedAsset, ReferenceForm};

/// The serde name a script asset is written under: a script value reads it as
/// an asset value, and writes an asset value as it.
pub(crate) const SCRIPT_ASSET_NAME: &str = "khora.ScriptAsset";

/// The serde name the kind of an asset a script holds is written under: its
/// registered name, everywhere, a positional snapshot included.
///
/// A schema trace answers it with a registered kind's name.
pub const ASSET_KIND_NAME: &str = "khora.AssetKind";

/// The serde name of a value only this session holds: a record writer meeting
/// it tells the save under way.
const SESSION_ONLY_NAME: &str = "khora.SessionOnly";

/// An asset a script value holds, named by its uuid, its kind and its form.
///
/// Compact, so a register stays small: the kind is held as its index in the
/// kind registry ([`AssetKind::index`]), which is never saved; a file names the
/// kind by its name. The value says what it names, so an asset held where no
/// type is written (an `any` slot) is still named, and a value made in code
/// stays made wherever a script carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScriptAsset {
    /// The asset's identity.
    uuid: AssetUUID,
    /// The kind's index in the kind registry.
    kind: u16,
    /// The form in which the asset is named.
    form: ReferenceForm,
}

impl ScriptAsset {
    /// Returns the script value naming `named`.
    ///
    /// # Panics
    ///
    /// Panics if `named.kind` is not registered, which only a kind made with
    /// the hidden declaration helper can be.
    pub fn new(named: NamedAsset) -> Self {
        Self {
            uuid: named.uuid,
            kind: named.kind.index(),
            form: named.form,
        }
    }

    /// Returns the asset's identity.
    pub fn uuid(self) -> AssetUUID {
        self.uuid
    }

    /// Returns the kind the asset is of.
    pub fn kind(self) -> AssetKind {
        AssetKind::from_index(self.kind)
            .unwrap_or_else(|| unreachable!("a script asset holds the index of a registered kind"))
    }

    /// Returns the form in which the asset is named.
    pub fn form(self) -> ReferenceForm {
        self.form
    }

    /// Returns the asset as a [`NamedAsset`].
    pub fn named(self) -> NamedAsset {
        NamedAsset {
            uuid: self.uuid,
            kind: self.kind(),
            form: self.form,
        }
    }
}

/// Writes the asset as its uuid, its kind's name and its form.
///
/// A value made in code is marked as one only the session holds, so a save
/// leaves it out and says so.
impl Serialize for ScriptAsset {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let saved = Saved {
            uuid: self.uuid,
            kind: SavedKind(self.kind()),
            form: self.form,
        };
        // Every writer but a record writer passes the mark through untouched.
        if self.form == ReferenceForm::Made {
            return serializer.serialize_newtype_struct(SESSION_ONLY_NAME, &Wrapped(&saved));
        }
        Wrapped(&saved).serialize(serializer)
    }
}

/// Reads the asset back; a kind no registration declares is refused by name.
impl<'de> Deserialize<'de> for ScriptAsset {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_newtype_struct(SCRIPT_ASSET_NAME, SavedVisitor)
    }
}

impl ScriptAsset {
    /// Returns the fields a script asset is written with, each as text.
    ///
    /// Its uuid hyphenated, its kind's name, its form's.
    pub(crate) fn written(self) -> [(&'static str, String); 3] {
        [
            ("uuid", self.uuid.to_string()),
            ("kind", self.kind().name().to_owned()),
            ("form", form_name(self.form).to_owned()),
        ]
    }

    /// Returns the script asset `fields` name, written as [`written`](Self::written) writes them.
    ///
    /// `None` if one is missing, or names no uuid, no registered kind or no form.
    pub(crate) fn from_written<'a>(
        fields: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Option<Self> {
        let (mut uuid, mut kind, mut form) = (None, None, None);
        for (name, text) in fields {
            match name {
                "uuid" => uuid = text.parse::<AssetUUID>().ok(),
                "kind" => kind = AssetKind::named(text),
                "form" => form = form_named(text),
                _ => return None,
            }
        }
        Some(Self::new(NamedAsset {
            uuid: uuid?,
            kind: kind?,
            form: form?,
        }))
    }
}

/// Returns the name `form` is written as.
fn form_name(form: ReferenceForm) -> &'static str {
    match form {
        ReferenceForm::Asset => "Asset",
        ReferenceForm::Local => "Local",
        ReferenceForm::Made => "Made",
    }
}

/// Returns the form written as `name`.
fn form_named(name: &str) -> Option<ReferenceForm> {
    [
        ReferenceForm::Asset,
        ReferenceForm::Local,
        ReferenceForm::Made,
    ]
    .into_iter()
    .find(|form| form_name(*form) == name)
}

/// A script asset's saved form under its serde name.
struct Wrapped<'a>(&'a Saved);

impl Serialize for Wrapped<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct(SCRIPT_ASSET_NAME, self.0)
    }
}

/// Reads a script asset from its saved form under its serde name.
struct SavedVisitor;

impl<'de> Visitor<'de> for SavedVisitor {
    type Value = ScriptAsset;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an asset a script holds")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<ScriptAsset, D::Error> {
        let saved = Saved::deserialize(deserializer)?;
        Ok(ScriptAsset::new(NamedAsset {
            uuid: saved.uuid,
            kind: saved.kind.0,
            form: saved.form,
        }))
    }
}

/// A script asset's saved form.
#[derive(Serialize, Deserialize)]
#[serde(rename = "khora.ScriptAssetFields")]
struct Saved {
    /// The asset's identity.
    uuid: AssetUUID,
    /// The kind, by its name.
    kind: SavedKind,
    /// The form.
    form: ReferenceForm,
}

/// A kind written as its registered name, under [`ASSET_KIND_NAME`].
struct SavedKind(AssetKind);

impl Serialize for SavedKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct(ASSET_KIND_NAME, self.0.name())
    }
}

impl<'de> Deserialize<'de> for SavedKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_newtype_struct(ASSET_KIND_NAME, KindVisitor)
    }
}

/// Reads a [`SavedKind`] from its name, wrapped or not.
struct KindVisitor;

impl<'de> Visitor<'de> for KindVisitor {
    type Value = SavedKind;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a registered asset kind's name")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<SavedKind, D::Error> {
        let name = String::deserialize(deserializer)?;
        self.visit_str(&name)
    }

    fn visit_str<E: de::Error>(self, name: &str) -> Result<SavedKind, E> {
        AssetKind::named(name)
            .map(SavedKind)
            .ok_or_else(|| E::custom(format!("asset kind `{name}` is not registered")))
    }
}
