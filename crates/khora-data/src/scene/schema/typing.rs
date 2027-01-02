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

//! [`Typing`], a type's schema used to give a value back the types a file left out.

use khora_core::asset::AssetKind;

use super::{Container, Fields, Format, Key, Payload, Schema};
use crate::scene::component_registration::ComponentRegistration;
use crate::scene::record::{
    variant_of, Number, Record, RecordName, VariantPayload, ASSET_VARIANT, MADE_VARIANT,
};
use crate::scene::sheet::{carries_a_rule, LeafPath, LeafStep};

/// What a value of a type looks like at any place inside it.
///
/// A text file writes no name and no number's width, a compact one does: read
/// through this, one value is the same record whichever held it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Typing {
    schema: Schema,
    /// The current names of the type's own fields, in order.
    root_fields: Vec<&'static str>,
}

impl Typing {
    pub(super) fn new(schema: Schema, root_fields: &[&'static str]) -> Self {
        Self {
            schema,
            root_fields: root_fields.to_vec(),
        }
    }

    pub(super) fn schema(&self) -> &Schema {
        &self.schema
    }

    /// Returns `value`, held at `path`, as a record writer writes it.
    ///
    /// What the schema does not tell stays as it is: a place it does not have, a
    /// value of another type, a nested struct read under older names too, and
    /// an asset's local source.
    pub(crate) fn typed(&self, path: &LeafPath, value: &Record) -> Record {
        match self.format_at(path) {
            Some(format) => self.written(self.bare(format), value),
            None => value.clone(),
        }
    }

    fn format_at(&self, path: &LeafPath) -> Option<&Format> {
        let mut place = Place::Value(&self.schema.root);
        for (depth, step) in path.0.iter().enumerate() {
            let current = if depth == 0 {
                self.root_fields.as_slice()
            } else {
                &[]
            };
            place = match (step, place) {
                (LeafStep::Field(name), Place::Fields(fields)) => {
                    Place::Value(field_of(fields, current, name)?)
                }
                (LeafStep::Field(name), Place::Value(format)) => match self.container(format)? {
                    (_, Container::Struct(fields)) => {
                        Place::Value(field_of(fields, current, name)?)
                    }
                    _ => return None,
                },
                (LeafStep::Variant(name), Place::Value(format)) => match self.container(format)? {
                    (_, Container::Enum { names, payloads }) => {
                        match payload_of(names, payloads, name)? {
                            Payload::Struct(fields) => Place::Fields(fields),
                            Payload::Tuple(held) if held.len() == 1 => Place::Value(&held[0]),
                            _ => return None,
                        }
                    }
                    _ => return None,
                },
                (LeafStep::Variant(_), Place::Fields(_)) => return None,
            };
        }
        match place {
            Place::Value(format) => Some(format),
            Place::Fields(_) => None,
        }
    }

    /// Returns the struct or enum `format` names, newtypes looked through.
    fn container<'s>(&'s self, format: &'s Format) -> Option<(&'s Key, &'s Container)> {
        match self.bare(format) {
            Format::Named(key) => Some((key, self.schema.containers.get(key)?)),
            _ => None,
        }
    }

    /// Returns `format` without the newtypes around it, but one that carries its own rule.
    fn bare<'s>(&'s self, format: &'s Format) -> &'s Format {
        let Format::Named(key) = format else {
            return format;
        };
        match self.schema.containers.get(key) {
            Some(Container::Tuple(held)) if held.len() == 1 && !carries_a_rule(key.0) => {
                self.bare(&held[0])
            }
            _ => format,
        }
    }

    fn written(&self, format: &Format, value: &Record) -> Record {
        match (format, value) {
            (Format::Primitive(name), _) => primitive(name, value),
            (Format::Option(_), Record::None | Record::Unit) => Record::None,
            (Format::Option(held), Record::Some(value)) => {
                Record::Some(Box::new(self.written(held, value)))
            }
            (Format::Option(held), _) => Record::Some(Box::new(self.written(held, value))),
            (Format::Seq(item), Record::Seq(items)) => {
                Record::Seq(items.iter().map(|each| self.written(item, each)).collect())
            }
            (Format::Tuple(formats), Record::Seq(items)) => {
                Record::Seq(self.each_written(formats, items))
            }
            (Format::Map(key, held), Record::Map(entries)) => {
                let entries = entries.iter();
                let entries = entries
                    .map(|(name, value)| (self.written(key, name), self.written(held, value)));
                Record::Map(entries.collect())
            }
            // An identity is one whatever holds it.
            (Format::Named(_), Record::Entity(_) | Record::Asset(_)) => value.clone(),
            (Format::Named(key), _) => match self.schema.containers.get(key) {
                Some(container) => self.contained(key.0, container, value),
                None => value.clone(),
            },
            _ => value.clone(),
        }
    }

    fn contained(&self, name: &str, container: &Container, value: &Record) -> Record {
        let name = || name.to_owned();
        match (container, value) {
            (Container::Unit, Record::Unit | Record::None) => Record::UnitStruct {
                name: name().into(),
            },
            (Container::Unit, Record::Map(entries)) if entries.is_empty() => Record::UnitStruct {
                name: name().into(),
            },
            (Container::Tuple(held), Record::Newtype { value, .. }) if held.len() == 1 => {
                Record::Newtype {
                    name: name().into(),
                    value: Box::new(self.written(&held[0], value)),
                }
            }
            (Container::Tuple(held), _) if held.len() == 1 => Record::Newtype {
                name: name().into(),
                value: Box::new(self.written(&held[0], value)),
            },
            (
                Container::Tuple(formats),
                Record::Seq(items) | Record::TupleStruct { fields: items, .. },
            ) => Record::TupleStruct {
                name: name().into(),
                fields: self.each_written(formats, items),
            },
            (Container::Struct(fields), _) => match self.fields_written(fields, value) {
                Some(fields) => Record::Struct {
                    name: name().into(),
                    fields,
                },
                None => value.clone(),
            },
            (Container::Enum { names, payloads }, _) => {
                self.variant_written(names, payloads, value).map_or_else(
                    || value.clone(),
                    |(variant, payload)| Record::Variant {
                        enum_name: name().into(),
                        variant: variant.into(),
                        payload,
                    },
                )
            }
            (Container::Own { kind, .. }, Record::Map(_)) => {
                reference_written(*kind, value).unwrap_or_else(|| value.clone())
            }
            _ => value.clone(),
        }
    }

    fn each_written(&self, formats: &[Format], items: &[Record]) -> Vec<Record> {
        if formats.len() != items.len() {
            return items.to_vec();
        }
        let each = formats.iter().zip(items);
        each.map(|(format, item)| self.written(format, item))
            .collect()
    }

    /// Returns the named fields `value` holds, a struct's or a map's by name.
    fn fields_written(&self, fields: &Fields, value: &Record) -> Option<Vec<(RecordName, Record)>> {
        let written = |name: &str, held: &Record| {
            let format = field_of(fields, &[], name);
            let held = format.map_or_else(|| held.clone(), |format| self.written(format, held));
            (RecordName::from(name), held)
        };
        match value {
            Record::Struct { fields, .. } => Some(
                fields
                    .iter()
                    .map(|(name, held)| written(name, held))
                    .collect(),
            ),
            Record::Map(entries) => entries
                .iter()
                .map(|(key, held)| match key {
                    Record::Str(name) => Some(written(name, held)),
                    _ => None,
                })
                .collect(),
            _ => None,
        }
    }

    fn variant_written(
        &self,
        names: &[Vec<&'static str>],
        payloads: &[Option<Payload>],
        value: &Record,
    ) -> Option<(String, VariantPayload)> {
        let (variant, carried) = match value {
            Record::Str(variant) => (variant.as_str(), Record::Unit),
            Record::Variant {
                variant,
                payload: VariantPayload::Newtype(held),
                ..
            } => (variant.as_str(), (**held).clone()),
            _ => variant_of(value).ok()?,
        };
        let payload = match (payload_of(names, payloads, variant)?, &carried) {
            (Payload::Unit, _) => VariantPayload::Unit,
            (Payload::Tuple(held), _) if held.len() == 1 => {
                VariantPayload::Newtype(Box::new(self.written(&held[0], &carried)))
            }
            (Payload::Tuple(formats), Record::Seq(items)) => {
                VariantPayload::Tuple(self.each_written(formats, items))
            }
            (Payload::Tuple(_), _) => return None,
            (Payload::Struct(fields), _) => {
                VariantPayload::Struct(self.fields_written(fields, &carried)?)
            }
        };
        Some((variant.to_owned(), payload))
    }
}

/// The part of a type a path's next step applies to.
enum Place<'s> {
    Value(&'s Format),
    Fields(&'s Fields),
}

/// Returns the format of the field `name`, `current` naming the fields in order when it can.
///
/// `None` too when the struct is read under older names and nothing tells which is which.
fn field_of<'s>(fields: &'s Fields, current: &[&'static str], name: &str) -> Option<&'s Format> {
    let names = if current.len() == fields.formats.len() {
        current
    } else if fields.names.len() == fields.formats.len() {
        fields.names
    } else {
        return None;
    };
    let at = names.iter().position(|known| *known == name)?;
    fields.formats.get(at)
}

fn payload_of<'s>(
    names: &[Vec<&'static str>],
    payloads: &'s [Option<Payload>],
    variant: &str,
) -> Option<&'s Payload> {
    let at = names.iter().position(|names| names.contains(&variant))?;
    payloads.get(at)?.as_ref()
}

/// Returns `value` as the primitive `name`, or as it is when it is none.
fn primitive(name: &str, value: &Record) -> Record {
    let number = Number::of(value);
    let written = match (name, value) {
        ("f32", _) => number.and_then(Number::single).map(Record::F32),
        ("f64", _) => number.and_then(Number::double).map(Record::F64),
        ("i8" | "i16" | "i32" | "i64", _) => number
            .and_then(Number::integer)
            .and_then(|value| i64::try_from(value).ok())
            .map(Record::I64),
        ("u8" | "u16" | "u32" | "u64", _) => number
            .and_then(Number::integer)
            .and_then(|value| u64::try_from(value).ok())
            .map(Record::U64),
        ("char", Record::Str(text)) => {
            let mut chars = text.chars();
            chars
                .next()
                .filter(|_| chars.next().is_none())
                .map(Record::Char)
        }
        ("string", Record::Char(one)) => Some(Record::Str(one.to_string())),
        ("bytes", Record::Seq(items)) => items
            .iter()
            .map(|item| u8::try_from(Number::of(item)?.integer()?).ok())
            .collect::<Option<Vec<u8>>>()
            .map(Record::Bytes),
        ("unit", Record::None) => Some(Record::Unit),
        _ => None,
    };
    written.unwrap_or_else(|| value.clone())
}

/// Returns the reference to an asset of `kind` that `value` holds by its identity.
fn reference_written(kind: AssetKind, value: &Record) -> Option<Record> {
    let (variant, held) = variant_of(value).ok()?;
    if variant != ASSET_VARIANT && variant != MADE_VARIANT {
        return None;
    }
    let is_of_kind = |registration: &&ComponentRegistration| {
        let paths = &(registration.traced)().asset_paths;
        matches!(paths.as_slice(), [path] if path.steps.is_empty() && path.kind == kind)
    };
    let mut registrations = inventory::iter::<ComponentRegistration>.into_iter();
    let registration = registrations.find(is_of_kind)?;
    Some(Record::Variant {
        enum_name: registration.type_name.into(),
        variant: variant.into(),
        payload: VariantPayload::Newtype(Box::new(held)),
    })
}
