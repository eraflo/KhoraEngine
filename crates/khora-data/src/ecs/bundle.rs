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

use std::any::TypeId;

use crate::ecs::component::Component;
use crate::ecs::component_types::component_registry::ComponentRegistry;
use crate::ecs::{ComponentKey, NewRows};

/// A set of components spawned together as one entity: a single component or a tuple.
pub trait ComponentBundle {
    /// Returns the bundle's signature: its component `TypeId`s, sorted and deduplicated.
    ///
    /// Sorted, so `(A, B)` and `(B, A)` find the same pages.
    fn type_ids() -> Vec<TypeId>;

    /// Returns the name of the first component type `registry` does not know.
    fn unregistered(registry: &ComponentRegistry) -> Option<&'static str>;

    /// Returns the name of a component type this bundle names more than once.
    ///
    /// The signature holds the type once, so a second value would push one row
    /// too many into its column and shift every entity after it.
    fn repeated() -> Option<&'static str> {
        None
    }

    /// Pushes each of the bundle's components into its column of the new entity's `rows`.
    ///
    /// # Panics
    ///
    /// If `rows` lacks a column for one of the bundle's components.
    fn push_into(self, rows: &mut NewRows<'_>);
}

/// The empty bundle: spawns an entity with no component.
impl ComponentBundle for () {
    fn type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    fn unregistered(_registry: &ComponentRegistry) -> Option<&'static str> {
        None
    }

    fn push_into(self, _rows: &mut NewRows<'_>) {}
}

// Implementation for a single component.
impl<C1: Component> ComponentBundle for C1 {
    fn type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<C1>()]
    }

    fn unregistered(registry: &ComponentRegistry) -> Option<&'static str> {
        registry
            .get_domain(TypeId::of::<C1>())
            .is_none()
            .then(std::any::type_name::<C1>)
    }

    fn push_into(self, rows: &mut NewRows<'_>) {
        let column = rows
            .column_mut(ComponentKey::of::<C1>())
            .expect("the new rows hold this bundle's columns");
        self.push_into_column(column);
    }
}

// Tuples of 2 to 12 components.
macro_rules! impl_bundle_tuple {
    ($(($C:ident, $idx:tt)),*) => {
        impl<$($C: Component),*> ComponentBundle for ($($C,)*) {
            fn type_ids() -> Vec<TypeId> {
                let mut ids = vec![$(TypeId::of::<$C>()),*];
                ids.sort();
                ids.dedup();
                ids
            }

            fn unregistered(registry: &ComponentRegistry) -> Option<&'static str> {
                $(
                    if registry.get_domain(TypeId::of::<$C>()).is_none() {
                        return Some(std::any::type_name::<$C>());
                    }
                )*
                None
            }

            fn repeated() -> Option<&'static str> {
                let named = [$((TypeId::of::<$C>(), std::any::type_name::<$C>())),*];
                named
                    .iter()
                    .enumerate()
                    .find(|(at, (id, _))| named[..*at].iter().any(|(earlier, _)| earlier == id))
                    .map(|(_, (_, name))| *name)
            }

            fn push_into(self, rows: &mut NewRows<'_>) {
                $(self.$idx.push_into(rows);)*
            }
        }
    };
}

impl_bundle_tuple!((C1, 0), (C2, 1));
impl_bundle_tuple!((C1, 0), (C2, 1), (C3, 2));
impl_bundle_tuple!((C1, 0), (C2, 1), (C3, 2), (C4, 3));
impl_bundle_tuple!((C1, 0), (C2, 1), (C3, 2), (C4, 3), (C5, 4));
impl_bundle_tuple!((C1, 0), (C2, 1), (C3, 2), (C4, 3), (C5, 4), (C6, 5));
impl_bundle_tuple!(
    (C1, 0),
    (C2, 1),
    (C3, 2),
    (C4, 3),
    (C5, 4),
    (C6, 5),
    (C7, 6)
);
impl_bundle_tuple!(
    (C1, 0),
    (C2, 1),
    (C3, 2),
    (C4, 3),
    (C5, 4),
    (C6, 5),
    (C7, 6),
    (C8, 7)
);
impl_bundle_tuple!(
    (C1, 0),
    (C2, 1),
    (C3, 2),
    (C4, 3),
    (C5, 4),
    (C6, 5),
    (C7, 6),
    (C8, 7),
    (C9, 8)
);
impl_bundle_tuple!(
    (C1, 0),
    (C2, 1),
    (C3, 2),
    (C4, 3),
    (C5, 4),
    (C6, 5),
    (C7, 6),
    (C8, 7),
    (C9, 8),
    (C10, 9)
);
impl_bundle_tuple!(
    (C1, 0),
    (C2, 1),
    (C3, 2),
    (C4, 3),
    (C5, 4),
    (C6, 5),
    (C7, 6),
    (C8, 7),
    (C9, 8),
    (C10, 9),
    (C11, 10)
);
impl_bundle_tuple!(
    (C1, 0),
    (C2, 1),
    (C3, 2),
    (C4, 3),
    (C5, 4),
    (C6, 5),
    (C7, 6),
    (C8, 7),
    (C9, 8),
    (C10, 9),
    (C11, 10),
    (C12, 11)
);
