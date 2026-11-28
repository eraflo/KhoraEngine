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

//! What the traces of the registered materials say, and the boot's check of them.

use super::MaterialRegistration;
use crate::scene::schema::trace_refusal;

/// Checks that the saved form of every material of `registrations` traces in full.
///
/// A saved material is read back by the shape its type declares, and kept by
/// a snapshot only when traced in full, as a component is: see
/// [`check_component_shapes`](crate::scene::check_component_shapes).
///
/// # Errors
/// The first material whose saved form does not trace in full, in a message
/// naming the material and the shape it saves, or else the field where its
/// trace stopped when the trace knows it.
pub fn check_material_shapes<'a>(
    registrations: impl IntoIterator<Item = &'a MaterialRegistration>,
) -> Result<(), String> {
    for registration in registrations {
        let refusal = trace_refusal(
            &format!("the material `{}`", registration.type_name),
            (registration.unsupported_shape)().as_deref(),
            (registration.schema_complete)(),
            (registration.schema_stopped_at)().as_deref(),
        );
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
    }
    Ok(())
}

/// Returns every registered material's schema, sorted by name, and whether
/// each was traced in full: what a snapshot holding a material is read by.
pub(crate) fn materials_schema() -> (String, bool) {
    let mut materials: Vec<(&str, u64, bool)> = inventory::iter::<MaterialRegistration>
        .into_iter()
        .map(|reg| (reg.type_name, (reg.schema)(), (reg.schema_complete)()))
        .collect();
    materials.sort_unstable();
    let complete = materials.iter().all(|(_, _, complete)| *complete);
    let text = materials
        .iter()
        .map(|(name, fingerprint, _)| format!("{name}={fingerprint:016x}"))
        .collect::<Vec<_>>()
        .join(",");
    (text, complete)
}

/// Returns the first shape a registered material saves that only a
/// self-describing input reads, naming the material.
pub(crate) fn materials_unsupported_shape() -> Option<String> {
    inventory::iter::<MaterialRegistration>
        .into_iter()
        .find_map(|registration| {
            (registration.unsupported_shape)()
                .map(|shape| format!("{shape}, in the material `{}`", registration.type_name))
        })
}

/// Returns the first field of a registered material where its trace
/// stopped, naming the material.
pub(crate) fn materials_stopped_at() -> Option<String> {
    inventory::iter::<MaterialRegistration>
        .into_iter()
        .find_map(|registration| {
            (registration.schema_stopped_at)()
                .map(|field| format!("{field}, in the material `{}`", registration.type_name))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The registered material named `type_name`.
    fn registered(type_name: &str) -> &'static MaterialRegistration {
        inventory::iter::<MaterialRegistration>
            .into_iter()
            .find(|registration| registration.type_name == type_name)
            .expect("registered")
    }

    /// The check accepts the built-in materials, and refuses the first one
    /// saving a shape read by its shape, naming it and the shape.
    #[test]
    fn check_material_shapes_refuses_a_material_saving_a_shape_read_by_its_shape() {
        let standard = registered("StandardMaterial");
        let glass = MaterialRegistration {
            type_name: "Glass",
            unsupported_shape: || Some("an untagged enum".to_owned()),
            ..*standard
        };

        assert!(check_material_shapes(inventory::iter::<MaterialRegistration>).is_ok());
        let refusal = check_material_shapes([standard, &glass]);
        assert!(
            refusal.as_ref().is_err_and(|refusal| refusal
                .contains("the material `Glass` saves an untagged enum")
                && !refusal.contains("  ")),
            "{refusal:?}"
        );
    }

    /// No built-in material saves a shape read by its shape.
    #[test]
    fn materials_unsupported_shape_is_none_for_the_built_in_materials() {
        assert_eq!(materials_unsupported_shape(), None);
    }
}
