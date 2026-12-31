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

//! The registrations by name, by former name and by type, indexed once.

use std::any::TypeId;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::ComponentRegistration;
use crate::ecs::ComponentProvenance;

/// The registrations, indexed once: the inventory is fixed at link time.
struct Index {
    by_name: HashMap<&'static str, &'static ComponentRegistration>,
    by_former_name: HashMap<&'static str, &'static ComponentRegistration>,
    by_type: HashMap<TypeId, &'static ComponentRegistration>,
}

/// Returns the registration a save names `type_name` by: its current or a `formerly` name.
pub fn registration_named(type_name: &str) -> Option<&'static ComponentRegistration> {
    let index = index();
    index
        .by_name
        .get(type_name)
        .or_else(|| index.by_former_name.get(type_name))
        .copied()
}

/// Returns the registration of a component by its current `type_name`.
pub fn registration_of(type_name: &str) -> Option<&'static ComponentRegistration> {
    index().by_name.get(type_name).copied()
}

/// Returns the registration of the Rust component `type_id`, if it has one.
pub fn registration_for(type_id: TypeId) -> Option<&'static ComponentRegistration> {
    index().by_type.get(&type_id).copied()
}

/// Returns the registered provenance of a component by its `type_name`.
///
/// `None` for a type that never registered: one written by hand, or one
/// tagged `#[component(no_serializable)]`.
pub fn provenance_of(type_name: &str) -> Option<ComponentProvenance> {
    registration_of(type_name).map(|reg| reg.provenance)
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index = Index {
            by_name: HashMap::new(),
            by_former_name: HashMap::new(),
            by_type: HashMap::new(),
        };
        for reg in inventory::iter::<ComponentRegistration> {
            index.by_name.entry(reg.type_name).or_insert(reg);
            index.by_type.entry(reg.type_id).or_insert(reg);
            for former in reg.formerly {
                index.by_former_name.entry(former).or_insert(reg);
            }
        }
        index
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Locks the classification of the components whose provenance is not the default.
    ///
    /// One reverted to `Authored` would appear in "Add Component" and be copied
    /// on duplicate.
    #[test]
    fn engine_written_components_are_classified() {
        // Recomputed by `transform_propagation` from Transform + Parent.
        assert_eq!(
            provenance_of("GlobalTransform"),
            Some(ComponentProvenance::Derived)
        );
        // Inverse index of `Parent`, maintained by `World::set_parent`.
        // Copying it would make a duplicate claim the original's children.
        assert_eq!(
            provenance_of("Children"),
            Some(ComponentProvenance::Derived)
        );
        // Set by dragging in the scene tree; persists and must survive a
        // duplicate, but adding an empty one by hand is meaningless.
        assert_eq!(
            provenance_of("Parent"),
            Some(ComponentProvenance::ToolAuthored)
        );
        // Debug output of the physics writeback.
        assert_eq!(
            provenance_of("PhysicsDebugData"),
            Some(ComponentProvenance::Runtime)
        );
    }

    /// The Rust components a game save resumes are exactly the listed ones.
    ///
    /// A body's motion, an audio source's place in its sound and where the
    /// simulation put an entity. A behavior resumes from its state companion,
    /// registered at run time. Marking one decides how its domain reads it
    /// back on load, so a new one is added here deliberately.
    #[test]
    fn the_resumed_rust_components_are_the_listed_ones() {
        let mut resumed: Vec<&str> = inventory::iter::<ComponentRegistration>
            .into_iter()
            .filter(|reg| reg.is_resumed())
            .map(|reg| reg.type_name)
            .collect();
        resumed.sort_unstable();
        assert_eq!(
            resumed,
            [
                "BodyMotion",
                "Dormant",
                "PlaybackState",
                "SimulatedTransform"
            ]
        );
    }

    /// Resumable is about what the engine wrote: no component an author or a
    /// tool writes is also resumed, so a save never holds a value twice.
    #[test]
    fn a_resumed_component_is_never_also_saved() {
        for reg in inventory::iter::<ComponentRegistration> {
            assert!(
                !(reg.is_saved() && reg.is_resumed()),
                "{} is both saved and resumed",
                reg.type_name
            );
        }
    }

    /// **A marker is a component, and a scene has to record it.**
    ///
    /// `#[component(no_serializable)]` drops the registration, so a scene
    /// saved and loaded back would lose `ActiveEvents` and `AudioListener`.
    #[test]
    fn a_marker_component_is_registered_and_authored() {
        for marker in ["ActiveEvents", "AudioListener"] {
            assert_eq!(
                provenance_of(marker),
                Some(ComponentProvenance::Authored),
                "{marker} must be recorded in a scene — somebody put it there on purpose"
            );
        }
    }

    /// The components a user actually authors keep the default, including the
    /// two whose registration is hand-written rather than derive-generated.
    #[test]
    fn authored_components_keep_the_default() {
        for name in [
            "Transform",
            "Camera",
            "Light",
            "Tag",
            "AssetRef<Mesh>",
            "AssetRef<Box<dyn Material>>",
        ] {
            assert_eq!(
                provenance_of(name),
                Some(ComponentProvenance::Authored),
                "{name} should be author-written"
            );
        }
    }

    /// The two halves of the hierarchy edge are classified differently, and
    /// the asymmetry is the point.
    ///
    /// `Parent` is written by the reparent action, so it persists and a
    /// duplicate keeps it — but nobody adds one from a menu, hence
    /// `ToolAuthored`. `Children` is merely the inverse index rebuilt from it,
    /// so it is `Derived` and must never be copied verbatim.
    #[test]
    fn parent_and_children_are_classified_asymmetrically() {
        let parent = provenance_of("Parent").expect("Parent is registered");
        let children = provenance_of("Children").expect("Children is registered");

        assert!(!parent.is_hand_authorable());
        assert!(parent.is_copied_on_duplicate());

        assert!(!children.is_hand_authorable());
        assert!(!children.is_copied_on_duplicate());
    }
}
