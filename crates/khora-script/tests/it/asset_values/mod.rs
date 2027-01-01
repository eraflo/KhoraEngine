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

//! Asset references: `Stamp? bullet;`.
//!
//! Six kinds, each a type of its own — `Stamp`, `Sound`, `Material`, `Mesh`,
//! `Texture`, `Scene` — recognised before a struct of that name could be,
//! wherever a type is written. The value is the asset's identity, its
//! `AssetUUID`; the kind is static, the type's alone.
//!
//! There is no asset literal, so an asset field is always optional and starts
//! at `null`: the inspector chooses the asset. Two assets of one kind compare
//! with `==` and `!=`, and either with `null`; nothing else applies to them.
//! In `$"…"` an asset shows `Asset#` and the first eight hex digits of its
//! UUID.

mod carried;
mod declarations;
mod display;
mod fingerprints;
mod operators;

use khora_core::asset::{kinds, AssetKind, AssetUUID, NamedAsset};
use khora_core::script::{ScriptAsset, ScriptValue};
use khora_script::vm::Value;
use khora_script::Arena;

/// The six spellings, each with the kind its fields declare.
const KINDS: [&str; 7] = [
    "Stamp", "Sound", "Material", "Mesh", "Texture", "Scene", "Font",
];

/// An asset identity whose hyphenated form starts `1a2b3c4d`.
fn bullet_uuid() -> AssetUUID {
    AssetUUID::from_bytes([
        0x1a, 0x2b, 0x3c, 0x4d, 0x5e, 0x6f, 0x40, 0x81, 0x92, 0xa3, 0xb4, 0xc5, 0xd6, 0xe7, 0xf8,
        0x09,
    ])
}

/// Another asset identity.
fn other_uuid() -> AssetUUID {
    AssetUUID::from_bytes([0xee; 16])
}

/// The project asset `uuid` of `kind`, as a script value holds it.
fn script_asset(uuid: AssetUUID, kind: AssetKind) -> ScriptAsset {
    ScriptAsset::new(NamedAsset::asset(uuid, kind))
}

/// The stamp `uuid` as a register holds it, through the engine's bridge — the
/// way a field the inspector set reaches a script.
fn asset(uuid: AssetUUID) -> Value {
    asset_of(uuid, kinds::STAMP)
}

/// The asset `uuid` of `kind` as a register holds it, through the engine's bridge.
fn asset_of(uuid: AssetUUID, kind: AssetKind) -> Value {
    khora_script::bridge::to_register(
        &ScriptValue::Asset(script_asset(uuid, kind)),
        &mut Arena::new(),
    )
    .unwrap_or_else(|e| panic!("an asset reference reaches a register: {e:?}"))
}

/// `value`, a register holding no text, as the engine reads it back.
fn boundary(value: Value) -> ScriptValue {
    khora_script::bridge::from_register(value, &[], &Arena::new())
        .unwrap_or_else(|e| panic!("{value:?} reaches the engine: {e:?}"))
}
