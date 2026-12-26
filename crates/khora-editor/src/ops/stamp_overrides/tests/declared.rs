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

//! An imprint's declared components against its stamp's, field by field:
//! an overridden field is marked, an added or removed component too, and
//! each is reverted with the declared-component edits — the stamp's values
//! being what the inspected view carries.

use khora_sdk::khora_core::script::{ErgonType, ScriptValue};
use khora_sdk::khora_data::ecs::{
    ComponentKey, ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain,
};

use super::*;

const MODULE: &str = "props/lantern.erg";

/// Registers `Lantern { float glow = 1.0; string label = "lamp"; }`, as
/// `props/lantern.erg` declares it.
fn declare_lantern(world: &mut World) -> ComponentKey {
    let fields = [
        ("glow", ErgonType::Float, ScriptValue::Float(1.0)),
        ("label", ErgonType::Str, ScriptValue::Str("lamp".to_owned())),
    ];
    let key = world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Lantern".to_owned(),
            domain: SemanticDomain::Render,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::typed(
                fields
                    .iter()
                    .map(|(name, ty, default)| PackedField {
                        name: (*name).to_owned(),
                        kind: FieldKind::of(ty),
                        default: default.clone(),
                    })
                    .collect(),
                fields.iter().map(|(_, ty, _)| ty.clone()).collect(),
            )
            .expect("a valid layout"),
        })
        .expect("Lantern registers");
    world.set_declared_by(key, Some(MODULE.to_owned()));
    key
}

/// The stamp's `Lantern`: `glow` 2, `label` "post".
fn stamp_lantern() -> Vec<(String, ScriptValue)> {
    vec![
        ("glow".to_owned(), ScriptValue::Float(2.0)),
        ("label".to_owned(), ScriptValue::Str("post".to_owned())),
    ]
}

/// A lamp-post imprint placed in an editor world whose scripts declare
/// `Lantern`: a root lit by the stamp's `Lantern`, and a wick with none.
struct Post {
    world: GameWorld,
    library: Library,
    stamp: AssetUUID,
    root: EntityId,
    wick: EntityId,
    key: ComponentKey,
}

fn post() -> Post {
    let mut made = World::new();
    let key = declare_lantern(&mut made);
    let root = made.spawn((Transform::identity(), Name::new("Post")));
    let wick = made.spawn((Transform::identity(), Name::new("Wick")));
    made.set_parent(wick, Some(root));
    made.add_runtime_component(root, key, &ScriptValue::Struct(stamp_lantern()))
        .expect("the post's lantern attaches");
    made.mark_authored(root).expect("authored");
    let wick_id = made.mark_authored(wick).expect("authored");
    let stamp = AssetUUID::new();
    let library = Library(HashMap::from([(
        stamp,
        capture_subtree(&made, root).expect("the post captures"),
    )]));

    let mut world = GameWorld::new();
    let key = declare_lantern(world.inner_world_mut());
    let root = lay_stamp(world.inner_world_mut(), stamp, &library).expect("the post instantiates");
    let imprint = world
        .inner_world()
        .persistent_id(root)
        .expect("the root has an id");
    let wick = world
        .inner_world()
        .entity_with_id(PersistentId::within(imprint, wick_id))
        .expect("the wick is there");
    Post {
        world,
        library,
        stamp,
        root,
        wick,
        key,
    }
}

impl Post {
    fn inspect(&self, entity: EntityId) -> InspectedImprint {
        inspect_stamp(&self.world, entity, &self.library)
            .unwrap_or_else(|| panic!("{entity:?} belongs to no imprint"))
    }

    /// Writes `entity`'s `field` of `Lantern` as a script would.
    fn set(&mut self, entity: EntityId, field: &str, value: ScriptValue) {
        let inner = self.world.inner_world_mut();
        let slot = inner
            .components()
            .vtable(self.key)
            .and_then(|vtable| vtable.columns.packed())
            .and_then(|layout| layout.slot_of(field))
            .unwrap_or_else(|| panic!("Lantern has `{field}`"));
        inner
            .row_mut(entity, self.key)
            .expect("the entity holds Lantern")
            .write_fields(&[(slot, &value)])
            .expect("the field takes the value");
    }

    fn lantern(&self, entity: EntityId) -> Option<Vec<(String, ScriptValue)>> {
        self.world.inner_world().declared_row(entity, self.key)
    }
}

/// The stamp's fields of the declared component `name` in `inspected`.
fn stamp_fields<'a>(
    inspected: &'a InspectedImprint,
    name: &str,
) -> Option<&'a Vec<(String, ScriptValue)>> {
    inspected
        .stamp_declared
        .iter()
        .find(|(component, _)| component == name)
        .map(|(_, fields)| fields)
}

/// **An imprint's declared field set apart from its stamp's is marked**,
/// by its field name — and an untouched imprint marks nothing.
#[test]
fn an_overridden_declared_field_is_marked() {
    let mut post = post();
    assert_eq!(post.inspect(post.root).override_count(), 0, "untouched");
    post.set(post.root, "glow", ScriptValue::Float(5.0));

    let inspected = post.inspect(post.root);

    assert!(
        inspected.components.contains(&ComponentOverride {
            type_name: "Lantern".to_owned(),
            added: false,
            fields: vec![path(&["glow"])],
        }),
        "{:?}",
        inspected.components
    );
    assert_eq!(inspected.fields_of("Lantern"), &[path(&["glow"])][..]);
    assert_eq!(inspected.override_count(), 1);
    assert_eq!(
        stamp_fields(&inspected, "Lantern"),
        Some(&stamp_lantern()),
        "the stamp's values, for a revert"
    );
}

/// **A declared component the imprint added is marked added.**
#[test]
fn a_declared_component_the_imprint_added_is_marked_added() {
    let mut post = post();
    post.world
        .inner_world_mut()
        .add_runtime_component(post.wick, post.key, &ScriptValue::Unit)
        .expect("a lantern attaches to the wick");

    let inspected = post.inspect(post.wick);

    assert!(
        inspected.components.contains(&ComponentOverride {
            type_name: "Lantern".to_owned(),
            added: true,
            fields: Vec::new(),
        }),
        "{:?}",
        inspected.components
    );
    assert_eq!(inspected.override_count(), 1);
}

/// **A declared component the imprint removed is marked removed**, with
/// the stamp's values to bring it back.
#[test]
fn a_declared_component_the_imprint_removed_is_marked_removed() {
    let mut post = post();
    assert!(post
        .world
        .inner_world_mut()
        .remove_component_by_key(post.root, post.key));

    let inspected = post.inspect(post.root);

    assert_eq!(inspected.removed, vec!["Lantern".to_owned()]);
    assert_eq!(stamp_fields(&inspected, "Lantern"), Some(&stamp_lantern()));
}

/// **Reverting a declared field** — the stamp's value set back with a
/// declared-field edit — clears its override and keeps the others.
#[test]
fn reverting_a_declared_field_clears_its_override_and_keeps_the_others() {
    let mut post = post();
    post.set(post.root, "glow", ScriptValue::Float(5.0));
    post.set(post.root, "label", ScriptValue::Str("mine".to_owned()));
    let inspected = post.inspect(post.root);
    let glow = stamp_fields(&inspected, "Lantern")
        .and_then(|fields| fields.iter().find(|(name, _)| name == "glow"))
        .map(|(_, value)| value.clone())
        .expect("the stamp's glow");

    apply(
        &mut post.world,
        vec![PropertyEdit::SetDeclaredField {
            entity: post.root,
            component: "Lantern".to_owned(),
            field: "glow".to_owned(),
            value: glow,
        }],
    );

    assert_eq!(
        post.lantern(post.root),
        Some(vec![
            ("glow".to_owned(), ScriptValue::Float(2.0)),
            ("label".to_owned(), ScriptValue::Str("mine".to_owned())),
        ])
    );
    assert_eq!(
        post.inspect(post.root).fields_of("Lantern"),
        &[path(&["label"])][..]
    );
}

/// **Reverting a removed declared component brings back the stamp's.**
///
/// Added again, each field set to the stamp's value: the root overrides
/// nothing any more.
#[test]
fn reverting_a_removed_declared_component_brings_back_the_stamps() {
    let mut post = post();
    post.world
        .inner_world_mut()
        .remove_component_by_key(post.root, post.key);
    let inspected = post.inspect(post.root);
    let fields = stamp_fields(&inspected, "Lantern")
        .expect("the stamp's lantern")
        .clone();
    let mut edits = vec![PropertyEdit::AddDeclared {
        entity: post.root,
        component: "Lantern".to_owned(),
    }];
    edits.extend(
        fields
            .into_iter()
            .map(|(field, value)| PropertyEdit::SetDeclaredField {
                entity: post.root,
                component: "Lantern".to_owned(),
                field,
                value,
            }),
    );

    apply(&mut post.world, edits);

    assert_eq!(post.lantern(post.root), Some(stamp_lantern()));
    let inspected = post.inspect(post.root);
    assert!(inspected.removed.is_empty(), "{:?}", inspected.removed);
    assert_eq!(inspected.override_count(), 0);
}

/// **Reverting an added declared component removes it.**
#[test]
fn reverting_an_added_declared_component_removes_it() {
    let mut post = post();
    post.world
        .inner_world_mut()
        .add_runtime_component(post.wick, post.key, &ScriptValue::Unit)
        .expect("a lantern attaches to the wick");
    assert_eq!(post.inspect(post.wick).override_count(), 1, "added");

    apply(
        &mut post.world,
        vec![PropertyEdit::RemoveDeclared {
            entity: post.wick,
            component: "Lantern".to_owned(),
        }],
    );

    assert_eq!(post.inspect(post.wick).override_count(), 0);
}

/// **Reverting the imprint takes its declared components back too**: a
/// field set apart, a component added.
#[test]
fn reverting_the_imprint_reverts_its_declared_components() {
    let mut post = post();
    post.set(post.root, "glow", ScriptValue::Float(5.0));
    post.world
        .inner_world_mut()
        .add_runtime_component(post.wick, post.key, &ScriptValue::Unit)
        .expect("a lantern attaches to the wick");
    let imprint = ImprintOf {
        root: post.root,
        stamp: post.stamp,
    };
    let scratch =
        stamp_world(post.world.inner_world(), &imprint, &post.library).expect("the stamp expands");

    let edits = revert_imprint(post.world.inner_world(), &imprint, &scratch);
    apply(&mut post.world, edits);

    assert_eq!(post.lantern(post.root), Some(stamp_lantern()));
    assert_eq!(post.lantern(post.wick), None, "the added lantern is gone");
    for member in [post.root, post.wick] {
        assert_eq!(post.inspect(member).override_count(), 0, "{member:?}");
    }
}

/// Registers the declared component `name` of `fields` in `world`, as
/// `MODULE` declares it.
fn declare_fields(
    world: &mut World,
    name: &str,
    fields: &[(&str, ErgonType, ScriptValue)],
) -> ComponentKey {
    let key = world
        .register_runtime_component(RuntimeComponentDecl {
            name: name.to_owned(),
            domain: SemanticDomain::Script,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::typed(
                fields
                    .iter()
                    .map(|(field, ty, default)| PackedField {
                        name: (*field).to_owned(),
                        kind: FieldKind::of(ty),
                        default: default.clone(),
                    })
                    .collect(),
                fields.iter().map(|(_, ty, _)| ty.clone()).collect(),
            )
            .expect("a valid layout"),
        })
        .unwrap_or_else(|error| panic!("`{name}` registers: {error:?}"));
    world.set_declared_by(key, Some(MODULE.to_owned()));
    key
}

/// A one-entity stamp whose root holds `Lantern` at `values` — saved while
/// the script declared `saved` — placed in an editor world whose script
/// declares `live` now: the world, the stamp library and the root.
fn saved_then_redeclared(
    saved: &[(&str, ErgonType, ScriptValue)],
    values: Vec<(String, ScriptValue)>,
    live: &[(&str, ErgonType, ScriptValue)],
) -> (GameWorld, Library, EntityId) {
    let mut made = World::new();
    let key = declare_fields(&mut made, "Lantern", saved);
    let root = made.spawn((Transform::identity(), Name::new("Post")));
    made.add_runtime_component(root, key, &ScriptValue::Struct(values))
        .expect("the post's lantern attaches");
    made.mark_authored(root).expect("authored");
    let stamp = AssetUUID::new();
    let library = Library(HashMap::from([(
        stamp,
        capture_subtree(&made, root).expect("the post captures"),
    )]));

    let mut world = GameWorld::new();
    declare_fields(world.inner_world_mut(), "Lantern", live);
    let root = lay_stamp(world.inner_world_mut(), stamp, &library).expect("the post instantiates");
    (world, library, root)
}

/// **A field the script declared after the stamp was saved is no override.**
///
/// The stamp gives it no value, so an imprint that never touched it holds the
/// declaration's default — as the stamp itself would.
#[test]
fn a_field_declared_after_the_stamp_was_saved_is_no_override() {
    let (world, library, root) = saved_then_redeclared(
        &[("glow", ErgonType::Float, ScriptValue::Float(1.0))],
        vec![("glow".to_owned(), ScriptValue::Float(2.0))],
        &[
            ("glow", ErgonType::Float, ScriptValue::Float(1.0)),
            ("label", ErgonType::Str, ScriptValue::Str("lamp".to_owned())),
        ],
    );

    let inspected = inspect_stamp(&world, root, &library).expect("the post is an imprint");

    assert_eq!(
        inspected.override_count(),
        0,
        "an untouched imprint overrides nothing: {:?}",
        inspected.components
    );
}

/// **A field widened from `int` to `float` since the stamp was saved is no
/// override.**
///
/// The imprint loaded the stamp's 2 as 2.0 — the stamp's own value, read
/// under the declaration the world has now.
#[test]
fn a_field_widened_since_the_stamp_was_saved_is_no_override() {
    let (world, library, root) = saved_then_redeclared(
        &[("glow", ErgonType::Int, ScriptValue::Int(1))],
        vec![("glow".to_owned(), ScriptValue::Int(2))],
        &[("glow", ErgonType::Float, ScriptValue::Float(1.0))],
    );
    let key = world
        .inner_world()
        .components()
        .key_named("Lantern")
        .expect("Lantern is declared");
    assert_eq!(
        world.inner_world().declared_row(root, key),
        Some(vec![("glow".to_owned(), ScriptValue::Float(2.0))]),
        "the imprint holds the stamp's glow, widened"
    );

    let inspected = inspect_stamp(&world, root, &library).expect("the post is an imprint");

    assert_eq!(
        inspected.override_count(),
        0,
        "an untouched imprint overrides nothing: {:?}",
        inspected.components
    );
}

/// A two-member stamp — a post whose `Beacon` points at its own wick —
/// placed in an editor world: the world, the library, the stamp, the
/// placed root and wick.
fn beacon_post() -> (GameWorld, Library, AssetUUID, EntityId, EntityId) {
    let fields = [(
        "target",
        ErgonType::Optional(Box::new(ErgonType::Entity)),
        ScriptValue::Null,
    )];
    let mut made = World::new();
    let key = declare_fields(&mut made, "Beacon", &fields);
    let root = made.spawn((Transform::identity(), Name::new("Post")));
    let wick = made.spawn((Transform::identity(), Name::new("Wick")));
    made.set_parent(wick, Some(root));
    made.add_runtime_component(
        root,
        key,
        &ScriptValue::Struct(vec![("target".to_owned(), ScriptValue::Entity(wick))]),
    )
    .expect("the post's beacon attaches");
    made.mark_authored(root).expect("authored");
    let wick_id = made.mark_authored(wick).expect("authored");
    let stamp = AssetUUID::new();
    let library = Library(HashMap::from([(
        stamp,
        capture_subtree(&made, root).expect("the post captures"),
    )]));

    let mut world = GameWorld::new();
    declare_fields(world.inner_world_mut(), "Beacon", &fields);
    let root = lay_stamp(world.inner_world_mut(), stamp, &library).expect("the post instantiates");
    let imprint = world
        .inner_world()
        .persistent_id(root)
        .expect("the root has an id");
    let wick = world
        .inner_world()
        .entity_with_id(PersistentId::within(imprint, wick_id))
        .expect("the wick is there");
    (world, library, stamp, root, wick)
}

/// The `target` of `entity`'s `Beacon`.
fn beacon_target(world: &GameWorld, entity: EntityId) -> Option<ScriptValue> {
    let key = world.inner_world().components().key_named("Beacon")?;
    world
        .inner_world()
        .declared_row(entity, key)?
        .into_iter()
        .find(|(name, _)| name == "target")
        .map(|(_, value)| value)
}

/// **An entity field naming a member of the imprint is no override**: the
/// stamp's reference to its wick is the imprint's reference to its own.
#[test]
fn an_entity_field_naming_a_member_is_no_override_on_an_untouched_imprint() {
    let (world, library, _, root, wick) = beacon_post();
    assert_eq!(
        beacon_target(&world, root),
        Some(ScriptValue::Entity(wick)),
        "the placed post points at its own wick"
    );

    let inspected = inspect_stamp(&world, root, &library).expect("the post is an imprint");

    assert_eq!(
        inspected.override_count(),
        0,
        "untouched: {:?}",
        inspected.components
    );
    assert_eq!(
        stamp_fields(&inspected, "Beacon"),
        Some(&vec![("target".to_owned(), ScriptValue::Entity(wick))]),
        "the stamp's value names the imprint's wick, ready for a revert"
    );
}

/// **Reverting an entity field points it at the imprint's own member** —
/// not at the stamp expansion's entity, nor at nothing.
#[test]
fn reverting_an_entity_field_points_it_at_the_imprints_own_member() {
    let (mut world, library, stamp, root, wick) = beacon_post();
    let key = world
        .inner_world()
        .components()
        .key_named("Beacon")
        .expect("Beacon is declared");
    world
        .inner_world_mut()
        .row_mut(root, key)
        .expect("the root holds Beacon")
        .write_fields(&[(0, &ScriptValue::Null)])
        .expect("target takes none");
    assert_eq!(
        inspect_stamp(&world, root, &library)
            .expect("the post is an imprint")
            .fields_of("Beacon"),
        &[path(&["target"])][..]
    );
    let imprint = ImprintOf { root, stamp };
    let scratch = stamp_world(world.inner_world(), &imprint, &library).expect("the stamp expands");

    let edits = revert_imprint(world.inner_world(), &imprint, &scratch);
    apply(&mut world, edits);

    assert_eq!(beacon_target(&world, root), Some(ScriptValue::Entity(wick)));
    assert_eq!(
        inspect_stamp(&world, root, &library)
            .expect("the post is an imprint")
            .override_count(),
        0
    );
}

/// **An `int` too large for a `float` since the stamp was saved is no
/// override.**
///
/// A load does not round it — the imprint holds the field's default — so the
/// stamp's value, read the way a load reads it, is that default too.
#[test]
fn an_int_past_what_a_float_holds_since_the_stamp_was_saved_is_no_override() {
    let (world, library, root) = saved_then_redeclared(
        &[("glow", ErgonType::Int, ScriptValue::Int(1))],
        vec![("glow".to_owned(), ScriptValue::Int(16_777_217))],
        &[("glow", ErgonType::Float, ScriptValue::Float(1.0))],
    );
    let key = world
        .inner_world()
        .components()
        .key_named("Lantern")
        .expect("Lantern is declared");
    assert_eq!(
        world.inner_world().declared_row(root, key),
        Some(vec![("glow".to_owned(), ScriptValue::Float(1.0))]),
        "the load did not round 2^24 + 1: the glow is its default"
    );

    let inspected = inspect_stamp(&world, root, &library).expect("the post is an imprint");

    assert_eq!(
        inspected.override_count(),
        0,
        "an untouched imprint overrides nothing: {:?}",
        inspected.components
    );
}

/// **A field whose type changed beyond widening since the stamp was saved is
/// no override.**
///
/// Neither the imprint nor the stamp, read under the new declaration, keeps
/// the old value — both hold the default.
#[test]
fn a_field_retyped_since_the_stamp_was_saved_is_no_override() {
    let (world, library, root) = saved_then_redeclared(
        &[("label", ErgonType::Str, ScriptValue::Str("lamp".to_owned()))],
        vec![("label".to_owned(), ScriptValue::Str("post".to_owned()))],
        &[("label", ErgonType::Int, ScriptValue::Int(0))],
    );

    let inspected = inspect_stamp(&world, root, &library).expect("the post is an imprint");

    assert_eq!(
        inspected.override_count(),
        0,
        "an untouched imprint overrides nothing: {:?}",
        inspected.components
    );
}

/// **A stamp's declared component no script declares any more is no
/// override** on an untouched imprint: the imprint keeps it, as the file
/// declares it, and so does the stamp.
#[test]
fn a_declared_component_no_script_declares_is_no_override_on_an_untouched_imprint() {
    let mut made = World::new();
    let key = declare_fields(
        &mut made,
        "Lantern",
        &[("glow", ErgonType::Float, ScriptValue::Float(1.0))],
    );
    let root = made.spawn((Transform::identity(), Name::new("Post")));
    made.add_runtime_component(
        root,
        key,
        &ScriptValue::Struct(vec![("glow".to_owned(), ScriptValue::Float(2.0))]),
    )
    .expect("the post's lantern attaches");
    made.mark_authored(root).expect("authored");
    let stamp = AssetUUID::new();
    let library = Library(HashMap::from([(
        stamp,
        capture_subtree(&made, root).expect("the post captures"),
    )]));
    let mut world = GameWorld::new();
    let root = lay_stamp(world.inner_world_mut(), stamp, &library).expect("the post instantiates");

    let inspected = inspect_stamp(&world, root, &library).expect("the post is an imprint");

    assert_eq!(
        inspected.override_count(),
        0,
        "an untouched imprint overrides nothing: {:?}",
        inspected.components
    );
}
