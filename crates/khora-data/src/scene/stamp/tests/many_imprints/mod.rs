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
//! Several imprints of one stamp, each as if it were alone.

mod random_levels;

use std::collections::{BTreeMap, HashMap, HashSet};

use khora_core::asset::{kinds, NamedAsset};
use khora_core::script::{ErgonType, ScriptAsset, ScriptValue};
use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::super::{expand, expand_reporting, rows_of, stamp_under, Stack, LINK};
use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};
use crate::scene::asset_kinds::read_as;
use crate::scene::record::{EntityRef, Record, ReportEntry, ReportKind};
use crate::scene::sheet::tests::{assert_same_world, opened};
use crate::scene::{
    about_what_loads, ImprintRecord, LoadFailure, MsgPackEncoding, PageRecord, SceneEncoding, Sheet,
};
use random_levels::Maker;

/// Every shape a value can name an entity in.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct LaidLinks {
    friend: Option<EntityId>,
    crew: Vec<EntityId>,
    trust: HashMap<EntityId, LaidTrust>,
    posts: BTreeMap<String, EntityId>,
    look: LaidLook,
    #[component(formerly = "label")]
    title: String,
    weight: f32,
}

/// What an entity thinks of another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LaidTrust {
    #[serde(default)]
    level: i32,
    for_whom: EntityId,
}

/// An enum with an entity in each form a variant carries one.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
enum LaidLook {
    #[default]
    Calm,
    Watching(EntityId),
    Between(EntityId, EntityId),
    Guarding {
        post: EntityId,
        hours: i32,
    },
}

/// The component a script declares here.
const GUARD: &str = "LaidGuard";

/// Declares [`GUARD`] in `world` with `fields`: a name, a kind and a default each.
fn declare(
    world: &mut World,
    fields: impl IntoIterator<Item = (&'static str, FieldKind, ScriptValue)>,
) {
    let fields = fields.into_iter().map(|(name, kind, default)| PackedField {
        name: name.to_owned(),
        kind,
        default,
    });
    let declaration = RuntimeComponentDecl {
        name: GUARD.to_owned(),
        domain: SemanticDomain::Physics,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(fields.collect()).expect("a valid layout"),
    };
    let declared = world.register_runtime_component(declaration);
    declared.expect("the name is free");
}

/// Gives `entity` the script's component; `false` when it holds one already.
fn guard(world: &mut World, entity: EntityId, values: Vec<(&str, ScriptValue)>) -> bool {
    let key = world.components().key_named(GUARD).expect("declared");
    let values = values
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value));
    let value = ScriptValue::Struct(values.collect());
    world.add_runtime_component(entity, key, &value).is_ok()
}

/// `record` as an encoding whose structs are maps keyed by name gives it back.
fn with_maps(record: &SceneRecord) -> SceneRecord {
    let bytes = MsgPackEncoding.encode(record).expect("it is written");
    MsgPackEncoding.decode(&bytes).expect("it is read")
}

/// The [`LaidLinks`] of a page read by [`with_maps`], each its fields.
fn links_in(page: &mut PageRecord) -> impl Iterator<Item = &mut Vec<(Record, Record)>> {
    let held = page.components.iter().zip(&mut page.columns);
    let held = held.filter(|(name, _)| *name == "LaidLinks");
    held.flat_map(|(_, cells)| cells).map(|cell| {
        let cell: &mut Record = cell;
        match cell {
            Record::Map(fields) => fields,
            other => panic!("no map: {other:?}"),
        }
    })
}

/// Renames the field `from` of `fields`.
fn name_mut(fields: &mut [(Record, Record)], from: &str, to: &str) {
    for (name, _) in fields {
        if *name == Record::Str(from.to_owned()) {
            *name = Record::Str(to.to_owned());
        }
    }
}

/// Adds an unchanged imprint of `stamp` to the roots of `record`.
fn link(record: &mut SceneRecord, root: PersistentId, stamp: AssetUUID) {
    record.entities.push(root);
    record.imprints.push(ImprintRecord {
        root,
        stamp,
        sheet: Sheet::default(),
    });
}

/// A level holding nothing but unchanged imprints: `(root, stamp)` each.
fn linking(imprints: &[(u64, AssetUUID)]) -> SceneRecord {
    let mut level = SceneRecord::default();
    for (root, stamp) in imprints {
        link(&mut level, id(*root), *stamp);
    }
    level
}

/// What the stamp calls `inner`, in the imprint rooted at `root`.
fn within(root: u64, inner: u64) -> PersistentId {
    PersistentId::within(id(root), id(inner))
}

/// A post, 1, naming its lamp, 2, in every way a value can, and named by it.
fn a_post() -> SceneRecord {
    level(|world| {
        let post = place(world, 1, Name::new("post"));
        let lamp = place(world, 2, Name::new("lamp"));
        assert!(world.set_parent(lamp, Some(post)));
        for (one, other) in [(post, lamp), (lamp, post)] {
            let links = LaidLinks {
                friend: Some(other),
                crew: vec![other, one],
                trust: [(
                    other,
                    LaidTrust {
                        level: 1,
                        for_whom: one,
                    },
                )]
                .into(),
                posts: [("gate".to_owned(), other)].into(),
                look: LaidLook::Between(one, other),
                title: "links".to_owned(),
                weight: 2.0,
            };
            world.add_component(one, links).expect("it takes them");
        }
    })
}

/// [`a_post`] as an older build wrote it, `edit` changing the fields of each of its links.
fn an_old_post(edit: impl Fn(&mut Vec<(Record, Record)>)) -> SceneRecord {
    let mut record = with_maps(&a_post());
    record.pages.iter_mut().flat_map(links_in).for_each(edit);
    record
}

/// A holder, 1, with an unchanged imprint of `stamp` rooted at 5 under it.
fn a_holder(stamp: AssetUUID, shelf: &Shelf) -> SceneRecord {
    let laid = expand(&linking(&[(5, stamp)]), shelf).expect("it is laid");
    let held = edited(&laid, |world| {
        let holder = place(world, 1, Name::new("holder"));
        let nested = at(world, 5);
        assert!(world.set_parent(nested, Some(holder)));
    });
    collapse(&held, shelf).expect("it collapses")
}

/// A stamp of `shelf`, known by `n`, its file holding `record`.
fn filed(shelf: &Shelf, n: u8, record: SceneRecord) -> AssetUUID {
    let stamp = AssetUUID::from_bytes([n; 16]);
    shelf.write(stamp, record);
    stamp
}

/// The imprint of `level` as if no other were beside it, and what reading it adapts.
fn alone(
    level: &SceneRecord,
    imprint: &ImprintRecord,
    shelf: &Shelf,
) -> (SceneRecord, Vec<ReportEntry>) {
    let under = stamp_under(imprint.stamp, imprint.root, shelf, &mut Stack::new());
    let (base, mut said) = under.expect("the stamp is laid");
    let (base, dropped) = read_as(base, &level.declared);
    let (laid, adapted) = imprint.sheet.read_over(&base, &[]).expect("it reads");
    said.extend(dropped);
    said.extend(adapted);
    let said = about_what_loads(&laid, said);
    (laid, said)
}

/// The components of each entity of `record`, by name, the link of an imprint aside.
fn held(record: &SceneRecord) -> HashMap<PersistentId, BTreeMap<String, Record>> {
    let rows = rows_of(record).into_iter();
    let held = rows.map(|(id, components)| {
        let components = components.into_iter().filter(|(name, _)| name != LINK);
        let own = components.map(|(name, value)| (name, Record::clone(&value)));
        (id, own.collect())
    });
    held.collect()
}

fn in_order(said: &[ReportEntry]) -> Vec<String> {
    let mut said: Vec<String> = said.iter().map(|entry| format!("{entry:?}")).collect();
    said.sort();
    said
}

/// Asserts each imprint of `level` holds, and is told of, what it would be alone.
#[track_caller]
fn assert_each_as_alone(level: &SceneRecord, shelf: &Shelf, context: &str) {
    let (laid, said) = expand_reporting(level, shelf).expect("the level is laid");
    let together = held(&laid);
    let has_orders = level
        .imprints
        .iter()
        .any(|one| !one.sheet.orders.is_empty());
    let mut told = Vec::new();
    for imprint in &level.imprints {
        let (one, said) = alone(level, imprint, shelf);
        told.extend(said);
        let of_one = held(&one);
        for entity in &one.entities {
            let (now, expected) = (together.get(entity), of_one.get(entity));
            // An entity with no component but its link has no row alone.
            assert_eq!(
                now.filter(|held| !held.is_empty()),
                expected.filter(|held| !held.is_empty()),
                "{context}: {entity:?} of {:?}",
                imprint.root
            );
        }
        if !has_orders {
            let own: HashSet<&PersistentId> = one.entities.iter().collect();
            let now = laid.entities.iter().filter(|id| own.contains(id));
            assert!(
                now.eq(&one.entities),
                "{context}: the order in {:?}",
                imprint.root
            );
        }
    }
    assert_eq!(in_order(&said), in_order(&told), "{context}");
}

/// Why `level` is refused.
#[track_caller]
fn refused(level: &SceneRecord, shelf: &Shelf) -> LoadFailure {
    expand(level, shelf).expect_err("the level is refused")
}

/// A reference is told in a list, an option, a variant, a map's value and its key.
#[test]
fn each_imprint_names_its_own_members() {
    let shelf = Shelf::default();
    let post = filed(&shelf, 1, a_post());
    let laid = expand(&linking(&[(10, post), (20, post)]), &shelf).expect("laid");
    let world = opened(&laid);
    for root in [10, 20] {
        let part = |id| world.entity_with_id(id).expect("the part is laid");
        let (post, lamp) = (part(id(root)), part(within(root, 2)));
        for (one, other) in [(post, lamp), (lamp, post)] {
            let links = world.get::<LaidLinks>(one).expect("it has links");
            assert_eq!(links.friend, Some(other));
            assert_eq!(links.crew, [other, one]);
            assert_eq!(links.trust[&other].for_whom, one);
            assert_eq!(links.posts["gate"], other);
            assert_eq!(links.look, LaidLook::Between(one, other));
        }
    }
}

#[test]
fn an_imprint_changed_leaves_the_others_as_their_stamp_has_them() {
    let shelf = Shelf::default();
    let post = filed(&shelf, 1, a_post());
    let level = linking(&[(10, post), (20, post), (30, post)]);
    let laid = expand(&level, &shelf).expect("laid");
    let changed = edited(&laid, |world| {
        let lamp = world.entity_with_id(within(20, 2)).expect("laid");
        world.get_mut::<LaidLinks>(lamp).expect("linked").friend = None;
        world.get_mut::<Name>(lamp).expect("named").0 = "torch".to_owned();
    });
    let level = collapse(&changed, &shelf).expect("collapses");
    let touched = level.imprints.iter().filter(|one| !one.sheet.is_empty());
    let touched: Vec<PersistentId> = touched.map(|one| one.root).collect();
    assert_eq!(touched, [id(20)]);

    let laid = expand(&level, &shelf).expect("laid");
    assert!(
        held(&laid) == held(&changed),
        "the change comes back, alone"
    );
    assert_each_as_alone(&level, &shelf, "one of three changed");
}

/// One stamp laid by the level, by a stamp it links to, and at the root of another.
#[test]
fn a_stamp_laid_at_several_depths_is_the_same_at_each() {
    let shelf = Shelf::default();
    let post = filed(&shelf, 1, a_post());
    let holder = filed(&shelf, 2, a_holder(post, &shelf));
    let outer = filed(&shelf, 3, a_holder(holder, &shelf));
    let variant = filed(&shelf, 4, linking(&[(7, post)]));
    let level = linking(&[
        (10, outer),
        (20, post),
        (30, variant),
        (40, holder),
        (50, outer),
    ]);
    assert_each_as_alone(&level, &shelf, "several depths");

    let laid = expand(&level, &shelf).expect("laid");
    let deep = PersistentId::within(within(10, 5), id(5));
    let lamps = [
        PersistentId::within(deep, id(2)),
        within(20, 2),
        PersistentId::within(id(30), id(2)),
        PersistentId::within(within(40, 5), id(2)),
    ];
    let world = opened(&laid);
    for lamp in lamps {
        let lamp = world.entity_with_id(lamp).expect("the lamp is laid");
        assert_eq!(world.get::<Name>(lamp).expect("named").as_str(), "lamp");
        let post = world.get::<LaidLinks>(lamp).expect("linked").friend;
        let hung = world.get::<crate::ecs::Parent>(lamp).expect("hung");
        assert_eq!(post, Some(hung.0), "it names the post it hangs from");
    }
}

/// What reading a stamp adapts is told of each imprint, on its own member.
#[test]
fn a_report_names_the_members_of_each_imprint() {
    let shelf = Shelf::default();
    let old = an_old_post(|fields| {
        name_mut(fields, "title", "label");
        fields.retain(|(name, _)| *name != Record::Str("weight".to_owned()));
        fields.push((Record::Str("gone".to_owned()), Record::Bool(true)));
    });
    let post = filed(&shelf, 1, old);
    let holder = filed(&shelf, 2, a_holder(post, &shelf));
    let level = linking(&[(10, post), (20, holder), (30, post)]);
    let (_, said) = expand_reporting(&level, &shelf).expect("laid");

    let nested = within(20, 5);
    let expected = [id(10), id(30), nested].into_iter().flat_map(|root| {
        [root, PersistentId::within(root, id(2))].map(|entity| {
            let from = "label".to_owned();
            [
                ("title", ReportKind::Renamed { from }),
                ("weight", ReportKind::Defaulted),
                ("gone", ReportKind::Dropped),
            ]
            .map(|(path, kind)| ReportEntry {
                entity: Some(entity),
                component: Some("LaidLinks".to_owned()),
                path: path.to_owned(),
                kind,
            })
        })
    });
    let expected: Vec<ReportEntry> = expected.flatten().collect();
    assert_eq!(in_order(&said), in_order(&expected));
}

/// A script gave its field another kind of asset since the stamp was saved: each imprint
/// loses that one, and keeps the reference beside it.
#[test]
fn an_asset_of_a_former_kind_is_dropped_from_each_imprint() {
    let model = NamedAsset::asset(AssetUUID::from_bytes([3; 16]), kinds::STAMP);
    let mut guarded = level(|world| {
        let nobody = EntityId {
            index: u32::MAX,
            generation: u32::MAX,
        };
        let model_field = ("model", FieldKind::Value, ScriptValue::Null);
        let ward = ("ward", FieldKind::Entity, ScriptValue::Entity(nobody));
        declare(world, [model_field, ward]);
        let post = place(world, 1, Name::new("post"));
        let lamp = place(world, 2, Name::new("lamp"));
        assert!(world.set_parent(lamp, Some(post)));
        let values = vec![
            ("model", ScriptValue::Asset(ScriptAsset::new(model))),
            ("ward", ScriptValue::Entity(post)),
        ];
        assert!(guard(world, lamp, values));
    });
    let of_kind = |record: &mut SceneRecord, kind| {
        let mut fields = record.declared[0].fields.iter_mut();
        let model = fields
            .find(|field| field.name == "model")
            .expect("declared");
        model.ty = Some(ErgonType::Asset(kind));
    };
    of_kind(&mut guarded, kinds::STAMP);
    let shelf = Shelf::default();
    let post = filed(&shelf, 1, guarded.clone());
    let mut level = linking(&[(10, post), (20, post)]);
    level.declared = guarded.declared;
    of_kind(&mut level, kinds::SOUND);

    let (laid, said) = expand_reporting(&level, &shelf).expect("laid");
    let dropped = [10, 20].map(|root| ReportEntry {
        entity: Some(within(root, 2)),
        component: Some(GUARD.to_owned()),
        path: "model".to_owned(),
        kind: ReportKind::Dropped,
    });
    assert_eq!(in_order(&said), in_order(&dropped));
    let held = held(&laid);
    for root in [10, 20] {
        let cell = format!("{:?}", held[&within(root, 2)][GUARD]);
        let ward = format!("{:?}", Record::Entity(EntityRef::Id(id(root))));
        assert!(cell.contains(&ward), "it guards its own post: {cell}");
        assert!(!cell.contains("Asset("), "the asset is dropped: {cell}");
    }
    assert_each_as_alone(&level, &shelf, "an asset of another kind");
}

/// The entry of a map keyed by an entity is named by the member keying it in the imprint.
#[test]
fn a_report_names_a_map_entry_by_the_member_keying_it() {
    let shelf = Shelf::default();
    let old = an_old_post(|fields| {
        let mut fields = fields.iter_mut();
        let trust = fields.find(|(name, _)| *name == Record::Str("trust".to_owned()));
        let Some((_, Record::Map(entries))) = trust else {
            panic!("no trust")
        };
        for (_, trust) in entries {
            let Record::Map(trust) = trust else {
                panic!("a struct is a map")
            };
            trust.retain(|(name, _)| *name != Record::Str("level".to_owned()));
        }
    });
    let post = filed(&shelf, 1, old);
    let holder = filed(&shelf, 2, a_holder(post, &shelf));
    let level = linking(&[(10, post), (20, holder)]);
    let (_, said) = expand_reporting(&level, &shelf).expect("laid");
    let said: HashMap<_, _> = said.iter().map(|it| (it.entity, it.path.clone())).collect();
    for root in [id(10), within(20, 5)] {
        let lamp = PersistentId::within(root, id(2));
        for (one, other) in [(root, lamp), (lamp, root)] {
            let path = format!("trust[#{:x}].level", other.to_bits());
            assert_eq!(said.get(&Some(one)), Some(&path), "of {root:?}");
        }
    }
}

#[test]
fn a_stamp_no_build_reads_is_told_by_the_member_at_fault() {
    let shelf = Shelf::default();
    let broken = an_old_post(|fields| {
        for (name, value) in fields {
            if *name == Record::Str("weight".to_owned()) {
                *value = Record::Str("heavy".to_owned());
            }
        }
    });
    let post = filed(&shelf, 1, broken);
    let failure = refused(&linking(&[(10, post)]), &shelf);
    let members = [id(10), within(10, 2)].map(|id| format!("entity {:#x},", id.to_bits()));
    assert!(
        members
            .iter()
            .any(|member| failure.message.contains(member)),
        "none of {members:?} in: {}",
        failure.message
    );
}

/// A post holding a component no build knows.
fn unreadable() -> SceneRecord {
    let mut record = a_post();
    for page in &mut record.pages {
        for name in page
            .components
            .iter_mut()
            .filter(|name| *name == "LaidLinks")
        {
            *name = "LaidUnknown".to_owned();
        }
    }
    record
}

/// The player may go without a missing stamp: it is told whatever else is wrong.
#[test]
fn a_missing_stamp_is_told_beside_one_that_does_not_read() {
    let shelf = Shelf::default();
    let unread = filed(&shelf, 1, unreadable());
    let missing = AssetUUID::from_bytes([9; 16]);
    for imprints in [[(10, missing), (20, unread)], [(10, unread), (20, missing)]] {
        let failure = refused(&linking(&imprints), &shelf);
        let told = failure.missing.to_vec();
        assert_eq!(told, [missing], "{imprints:?}: {}", failure.message);
    }
}

/// A merge may leave the link of a nested imprint beside the one that lays it today.
#[test]
fn an_imprint_another_one_lays_is_not_read() {
    let shelf = Shelf::default();
    let post = filed(&shelf, 1, a_post());
    let holder = filed(&shelf, 2, a_holder(post, &shelf));
    let unread = filed(&shelf, 3, unreadable());
    let alone = linking(&[(10, holder)]);
    let mut level = alone.clone();
    link(&mut level, within(10, 5), unread);

    let laid = expand(&level, &shelf).expect("the holder lays its own");
    assert_same_world(&laid, &expand(&alone, &shelf).expect("laid"));
}

/// Stamps in stamps, imprints changed, moved, torn and written by an older build.
#[test]
fn every_imprint_of_a_random_level_is_as_it_would_be_alone() {
    for seed in 0..16 {
        let mut maker = Maker::new(seed);
        maker.make_stamps(4);
        let level = maker.level(false);
        for stamp in &maker.stamps {
            let context = format!("seed {seed}, a stamp");
            assert_each_as_alone(&maker.shelf.file(*stamp), &maker.shelf, &context);
        }
        assert_each_as_alone(&level, &maker.shelf, &format!("seed {seed}, the level"));
    }
}
