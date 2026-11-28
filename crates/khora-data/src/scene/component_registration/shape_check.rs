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

//! The boot's check that the saved form of every component traces in full.

use super::ComponentRegistration;

/// Checks that the saved form of every component of `registrations` traces in full.
///
/// A saved component is read back by the shape its type declares: a snapshot
/// by position, a record by name. An internally tagged enum, an untagged enum
/// and a flattened field are read by what the input holds (serde's
/// `deserialize_any`), which neither answers; a form not traced in full has
/// no fingerprint to guard a snapshot, so no snapshot keeps it.
///
/// # Errors
/// The first component whose saved form does not trace in full, in a message
/// naming the component and the shape it saves, or else the field where its
/// trace stopped when the trace knows it.
pub fn check_component_shapes<'a>(
    registrations: impl IntoIterator<Item = &'a ComponentRegistration>,
) -> Result<(), String> {
    for registration in registrations {
        let refusal = crate::scene::schema::trace_refusal(
            &format!("the component `{}`", registration.type_name),
            (registration.unsupported_shape)(),
            (registration.schema_complete)(),
            (registration.schema_stopped_at)(),
        );
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::registration_of;

    /// What a beacon signals, tagged by its kind's name: a shape the boot refuses.
    #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
    #[serde(tag = "kind")]
    enum Signal {
        Pulse { period: f32 },
    }

    /// A beacon, holding the signal it sends.
    #[derive(Debug, Clone, khora_macros::Component)]
    struct Beacon {
        signal: Signal,
    }

    impl Default for Beacon {
        fn default() -> Self {
            Self {
                signal: Signal::Pulse { period: 1.0 },
            }
        }
    }

    /// A colour written `#rrggbb`: it refuses every other string, so a trace stops at it.
    #[derive(Debug, Clone, serde::Serialize)]
    struct Hex(String);

    impl<'de> serde::Deserialize<'de> for Hex {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = String::deserialize(deserializer)?;
            let digits = text.strip_prefix('#').unwrap_or("");
            if digits.len() == 6 && digits.chars().all(|digit| digit.is_ascii_hexdigit()) {
                Ok(Self(text))
            } else {
                Err(serde::de::Error::custom("a colour is written #rrggbb"))
            }
        }
    }

    /// A value read by its shape: one the trace never meets, past [`Hex`].
    #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
    #[serde(untagged)]
    enum Loose {
        Number(u32),
        Text(String),
    }

    /// A tinted entity: its trace stops at its tint, before its loose value.
    #[derive(Debug, Clone, khora_macros::Component)]
    struct Tinted {
        tint: Hex,
        loose: Loose,
    }

    impl Default for Tinted {
        fn default() -> Self {
            Self {
                tint: Hex("#000000".to_owned()),
                loose: Loose::Number(0),
            }
        }
    }

    /// The check accepts components saved by their declared shape, and refuses
    /// the first one saving a shape read by its shape, naming it and the shape.
    #[test]
    fn check_component_shapes_refuses_a_component_saving_a_shape_read_by_its_shape() {
        let registered = |name| registration_of(name).expect("registered");
        let (transform, name, beacon) = (
            registered("Transform"),
            registered("Name"),
            registered("Beacon"),
        );

        assert!(check_component_shapes([transform, name]).is_ok());
        let refusal = check_component_shapes([transform, beacon, name]);
        assert!(
            refusal
                .as_ref()
                .is_err_and(|refusal| refusal.contains("`Beacon`")
                    && refusal.contains("internally tagged enum `Signal`")),
            "{refusal:?}"
        );
    }

    /// The boot's refusal of a component's shape reads as one sentence, with
    /// no run of spaces inside it.
    #[test]
    fn a_component_shape_refusal_reads_as_one_sentence() {
        let beacon = registration_of("Beacon").expect("registered");
        let refusal = check_component_shapes([beacon]).expect_err("a beacon is refused");
        assert!(!refusal.contains("  "), "{refusal:?}");
    }

    /// The boot refuses a component whose trace stops at a field refusing every placeholder.
    ///
    /// The refusal names the component and that field; the shape past it is never seen.
    #[test]
    fn check_component_shapes_refuses_a_component_whose_trace_stops_at_a_field() {
        let tinted = registration_of("Tinted").expect("registered");
        assert!(!(tinted.schema_complete)() && (tinted.unsupported_shape)().is_none());

        let refusal = check_component_shapes([tinted]).expect_err("a tinted entity is refused");
        assert!(
            refusal.starts_with(
                "the saved form of the component `Tinted` could not be traced in full, \
                 stopping at the field `tint` of `SerializableTinted`: "
            ),
            "{refusal:?}"
        );
    }
}
