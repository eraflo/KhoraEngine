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

//! The built-in materials: what an inline material's saved forms and the
//! `.kmat` decoder dispatch through by type name.

use std::sync::OnceLock;

use khora_core::asset::{
    EmissiveMaterial, Material, StandardMaterial, UnlitMaterial, WireframeMaterial,
};

use super::concrete::{
    concrete_from_positional, concrete_stage, concrete_to_positional, concrete_to_record,
    concrete_traced,
};
use super::MaterialRegistration;
use crate::scene::schema::TraceSummary;

inventory::submit! {
    MaterialRegistration {
        type_name: "StandardMaterial",
        to_record: concrete_to_record::<StandardMaterial>,
        stage: concrete_stage::<StandardMaterial>,
        to_positional: concrete_to_positional::<StandardMaterial>,
        from_positional: concrete_from_positional::<StandardMaterial>,
        traced: || {
            static TRACED: OnceLock<TraceSummary> = OnceLock::new();
            concrete_traced::<StandardMaterial>(&TRACED)
        },
        create_default: || Box::new(StandardMaterial::default()) as Box<dyn Material>,
        serialize_json: |mat| {
            mat.as_any()
                .downcast_ref::<StandardMaterial>()
                .and_then(|m| serde_json::to_value(m).ok())
        },
        deserialize_json: |value| {
            let m: StandardMaterial =
                serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            Ok(Box::new(m) as Box<dyn Material>)
        },
    }
}

inventory::submit! {
    MaterialRegistration {
        type_name: "UnlitMaterial",
        to_record: concrete_to_record::<UnlitMaterial>,
        stage: concrete_stage::<UnlitMaterial>,
        to_positional: concrete_to_positional::<UnlitMaterial>,
        from_positional: concrete_from_positional::<UnlitMaterial>,
        traced: || {
            static TRACED: OnceLock<TraceSummary> = OnceLock::new();
            concrete_traced::<UnlitMaterial>(&TRACED)
        },
        create_default: || Box::new(UnlitMaterial::default()) as Box<dyn Material>,
        serialize_json: |mat| {
            mat.as_any()
                .downcast_ref::<UnlitMaterial>()
                .and_then(|m| serde_json::to_value(m).ok())
        },
        deserialize_json: |value| {
            let m: UnlitMaterial =
                serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            Ok(Box::new(m) as Box<dyn Material>)
        },
    }
}

inventory::submit! {
    MaterialRegistration {
        type_name: "EmissiveMaterial",
        to_record: concrete_to_record::<EmissiveMaterial>,
        stage: concrete_stage::<EmissiveMaterial>,
        to_positional: concrete_to_positional::<EmissiveMaterial>,
        from_positional: concrete_from_positional::<EmissiveMaterial>,
        traced: || {
            static TRACED: OnceLock<TraceSummary> = OnceLock::new();
            concrete_traced::<EmissiveMaterial>(&TRACED)
        },
        create_default: || Box::new(EmissiveMaterial::default()) as Box<dyn Material>,
        serialize_json: |mat| {
            mat.as_any()
                .downcast_ref::<EmissiveMaterial>()
                .and_then(|m| serde_json::to_value(m).ok())
        },
        deserialize_json: |value| {
            let m: EmissiveMaterial =
                serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            Ok(Box::new(m) as Box<dyn Material>)
        },
    }
}

inventory::submit! {
    MaterialRegistration {
        type_name: "WireframeMaterial",
        to_record: concrete_to_record::<WireframeMaterial>,
        stage: concrete_stage::<WireframeMaterial>,
        to_positional: concrete_to_positional::<WireframeMaterial>,
        from_positional: concrete_from_positional::<WireframeMaterial>,
        traced: || {
            static TRACED: OnceLock<TraceSummary> = OnceLock::new();
            concrete_traced::<WireframeMaterial>(&TRACED)
        },
        create_default: || Box::new(WireframeMaterial::default()) as Box<dyn Material>,
        serialize_json: |mat| {
            mat.as_any()
                .downcast_ref::<WireframeMaterial>()
                .and_then(|m| serde_json::to_value(m).ok())
        },
        deserialize_json: |value| {
            let m: WireframeMaterial =
                serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            Ok(Box::new(m) as Box<dyn Material>)
        },
    }
}
