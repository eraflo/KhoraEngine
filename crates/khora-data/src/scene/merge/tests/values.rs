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

//! Values and components both sides of a merge changed, or one of them.

use khora_core::math::Vec3;
use khora_core::renderer::light::LightType;

use super::*;
use fixtures::MergeFriend;
use MergeConflictKind::{BothChanged, Refused, TakenOffByOurs, TakenOffByTheirs};

/// A guard that holds one component of each kind, a ward, a tree and an entity with no name.
fn base() -> SceneRecord {
    let purse = || MergePurse {
        coins: 10,
        arrows: 200,
        weight: 0.1,
        wave: 3,
        title: "knight".to_owned(),
        level: 1,
    };
    level(|world| {
        let life = MergeLife {
            health: Gauge::full(100.0),
            kills: Counter(4),
            longest: Best(2.0),
        };
        let creature = MergeCreature {
            form: MergeForm::Beast { claws: 2, fur: 3 },
            age: 1,
        };
        place(
            world,
            1,
            (
                Name::new("guard"),
                Transform::identity(),
                purse(),
                life,
                creature,
            ),
        );
        place(
            world,
            2,
            (Name::new("ward"), Transform::identity(), purse()),
        );
        place(world, 3, (Name::new("tree"), Transform::identity()));
        place(world, 4, purse());
        place(world, 5, (Name::new("lamp"), Light::point()));
    })
}

/// An edit of the title in entity `n`'s purse.
fn entitle(n: u64, title: &'static str) -> Edit {
    change(n, move |held: &mut MergePurse| {
        held.title = title.to_owned()
    })
}

/// An edit of the coins in entity `n`'s purse.
fn coins(n: u64, coins: i64) -> Edit {
    change(n, move |held: &mut MergePurse| held.coins = coins)
}

/// An edit of the guard's shape.
fn shape(form: MergeForm) -> Edit {
    change(1, move |held: &mut MergeCreature| held.form = form)
}

/// An edit of the guard's life.
fn live(edit: impl Fn(&mut MergeLife) + 'static) -> Edit {
    change(1, edit)
}

/// Asserts a merge both ways keeps the side merged into, once `rest`, the edit of the other
/// side that meets none of it, is made; and tells `conflict` alone, mirrored for the other way.
#[track_caller]
fn assert_ours_kept(
    base: &SceneRecord,
    [one, one_rest]: [&Edit; 2],
    [other, other_rest]: [&Edit; 2],
    conflict: &MergeConflict,
) {
    let first = after(base, &[one, one_rest]);
    let second = after(base, &[other, other_rest]);

    let merge = merged(base, &first, &second);
    assert_same_world(&merge.record, &after(&first, &[other_rest]));
    assert_eq!(merge.conflicts, std::slice::from_ref(conflict));

    let merge = merged(base, &second, &first);
    assert_same_world(&merge.record, &after(&second, &[one_rest]));
    let kind = mirrored(conflict.kind);
    let conflict = MergeConflict {
        kind,
        ..conflict.clone()
    };
    assert_eq!(merge.conflicts, [conflict]);
}

/// An edit that changes nothing.
fn nothing() -> Edit {
    all(Vec::new())
}

#[test]
fn two_edits_apart_are_both_kept() {
    let base = base();
    let far = || change(1, |held: &mut Transform| held.translation.x = 4.0);
    let grown = || {
        change(1, |held: &mut Transform| {
            held.scale = Vec3::new(2.0, 2.0, 2.0)
        })
    };
    let claws = change(1, |held: &mut MergeCreature| {
        if let MergeForm::Beast { claws, .. } = &mut held.form {
            *claws = 9;
        }
    });
    let fur = change(1, |held: &mut MergeCreature| {
        if let MergeForm::Beast { fur, .. } = &mut held.form {
            *fur = 9;
        }
    });
    let bright = change(5, |held: &mut Light| {
        if let LightType::Point(point) = &mut held.light_type {
            point.intensity = 9.0;
        }
    });
    let wide = change(5, |held: &mut Light| {
        if let LightType::Point(point) = &mut held.light_type {
            point.range = 42.0;
        }
    });
    // Two entities, two components of one, two fields of one, two values of one variant.
    assert_both_kept(&base, &rename(1, "captain"), &rename(2, "prisoner"));
    assert_both_kept(&base, &far(), &entitle(1, "lord"));
    assert_both_kept(&base, &far(), &grown());
    assert_both_kept(&base, &claws, &fur);
    assert_both_kept(&base, &bright, &wide);
    // A component one side gives, or takes off, beside another the other changes.
    assert_both_kept(&base, &give(2, MergeSpan::new(1.0, 2.0, "")), &far());
    assert_both_kept(&base, &take_off::<Name>(1), &far());
    assert_both_kept(&base, &take_off::<Name>(1), &take_off::<Transform>(1));
}

#[test]
fn the_same_leaf_is_a_conflict() {
    let level = change(1, |held: &mut MergePurse| held.level = 9);
    assert_ours_kept(
        &base(),
        [&entitle(1, "lord"), &rename(2, "prisoner")],
        [&entitle(1, "lady"), &level],
        &conflict(1, "guard", "MergePurse", "title", BothChanged),
    );
}

/// An entity with no name is told by its identity; one renamed is told by its name in the merge.
#[test]
fn a_conflict_names_the_entity_as_the_merged_scene_does() {
    let none = nothing();
    assert_ours_kept(
        &base(),
        [&entitle(4, "lord"), &none],
        [&entitle(4, "lady"), &none],
        &conflict(4, "", "MergePurse", "title", BothChanged),
    );
    assert_ours_kept(
        &base(),
        [&entitle(1, "lord"), &none],
        [&entitle(1, "lady"), &rename(1, "captain")],
        &conflict(1, "captain", "MergePurse", "title", BothChanged),
    );

    let base = base();
    let [ours, theirs] = ["captain", "chief"].map(|name| after(&base, &[&rename(1, name)]));
    let merge = merged(&base, &ours, &theirs);
    assert_same_world(&merge.record, &ours);
    assert_eq!(
        merge.conflicts,
        [conflict(1, "captain", "Name", "", BothChanged)]
    );
}

#[test]
fn conflicts_come_in_the_order_of_the_scene() {
    let base = base();
    let on_each = |title| {
        all(vec![
            entitle(4, title),
            entitle(1, title),
            entitle(2, title),
        ])
    };
    let [ours, theirs] = ["lord", "lady"].map(|title| after(&base, &[&on_each(title)]));
    let told: Vec<_> = merged(&base, &ours, &theirs).conflicts;
    let told: Vec<PersistentId> = told.into_iter().map(|conflict| conflict.entity).collect();
    assert_eq!(told, [id(1), id(2), id(4)]);
}

/// A rule that adds two moves never counts one change twice.
#[test]
fn the_same_change_twice_is_none() {
    let same = [
        entitle(1, "lord"),
        coins(1, 15),
        live(|life| life.health.lower(30.0)),
        give(3, MergeSpan::new(1.0, 2.0, "")),
        take_off::<MergePurse>(2),
        hang(2, Some(1)),
        erase(3),
        make(9, "new", Some(1)),
    ];
    let base = base();
    // Beside another edit on each side: neither is the other, nor the base.
    let [here, there] = [rename(5, "torch"), entitle(4, "squire")];
    for (index, same) in same.iter().enumerate() {
        let [ours, theirs] = [&here, &there].map(|edit| after(&base, &[same, edit]));
        let merge = merged(&base, &ours, &theirs);
        assert_eq!(merge.conflicts, [], "change {index}");
        assert_same_world(&merge.record, &after(&base, &[same, &here, &there]));
    }
}

/// Under the tolerance a save writes a pose at, and still an author's edit.
#[test]
fn a_move_however_small_is_kept() {
    let nudge = |by: f32| change(1, move |held: &mut Transform| held.translation.x += by);
    let grown = change(1, |held: &mut Transform| held.scale.y = 3.0);
    assert_both_kept(&base(), &nudge(0.00001), &grown);
    assert_both_kept(&base(), &nudge(0.00001), &rename(2, "prisoner"));

    let none = nothing();
    let both = conflict(1, "guard", "Transform", "translation", BothChanged);
    for other in [0.00002, 5.0] {
        let edits = [nudge(0.00001), nudge(other)];
        assert_ours_kept(&base(), [&edits[0], &none], [&edits[1], &none], &both);
    }
}

#[test]
fn two_changes_of_a_counter_add_up() {
    let base = base();
    let [ours, theirs] = [
        all(vec![
            coins(1, 15),
            change(1, |held: &mut MergePurse| {
                (held.weight, held.wave, held.arrows) = (0.4, 7, 250);
            }),
            live(|life| (life.kills, life.longest) = (Counter(6), Best(1.0))),
        ]),
        all(vec![
            coins(1, 7),
            change(1, |held: &mut MergePurse| {
                (held.weight, held.wave, held.arrows) = (1.0e8, 5, 240);
            }),
            live(|life| (life.kills, life.longest) = (Counter(5), Best(9.5))),
        ]),
    ]
    .map(|edit| after(&base, &[&edit]));

    let [here, there] = [merged(&base, &ours, &theirs), merged(&base, &theirs, &ours)];
    for merge in [&here, &there] {
        assert_eq!(merge.conflicts, []);
        let purse = held::<MergePurse>(&merge.record, 1).expect("a purse");
        assert_eq!(purse.coins, 12, "10, and 5 more, and 3 less");
        assert_eq!(purse.wave, 7);
        assert_eq!(purse.arrows, 255, "held to what the field can be");
        assert!((purse.weight - 1.0e8).abs() <= 8.0, "{}", purse.weight);
        let life = held::<MergeLife>(&merge.record, 1).expect("a life");
        assert_eq!((life.kills, life.longest), (Counter(7), Best(9.5)));
    }
    assert!(
        bytes(&here.record) == bytes(&there.record),
        "floats added in the order of who merges"
    );
}

/// No sum to write down: ours is kept, and said.
#[test]
fn a_sum_that_is_no_number_is_a_conflict() {
    let heavy = |weight| change(1, move |held: &mut MergePurse| held.weight = weight);
    let none = nothing();
    assert_ours_kept(
        &base(),
        [&heavy(f32::MAX), &none],
        [&heavy(3.0e38), &none],
        &conflict(1, "guard", "MergePurse", "weight", BothChanged),
    );
}

#[test]
fn two_hits_on_a_gauge_are_a_conflict() {
    let none = nothing();
    let health = conflict(1, "guard", "MergeLife", "health", BothChanged);
    let hit = |by| live(move |life| life.health.lower(by));
    assert_ours_kept(&base(), [&hit(30.0), &none], [&hit(10.0), &none], &health);

    // A greater maximum and a hit: what is left depends on which comes first.
    let grown = live(|life| life.health = Gauge::full(150.0));
    assert_ours_kept(&base(), [&grown, &none], [&hit(40.0), &none], &health);
}

/// Healed on one side, healed and grown on the other: full, whichever comes first.
#[test]
fn a_gauge_that_ends_the_same_in_either_order_is_no_conflict() {
    let base = after(&base(), &[&live(|life| life.health.lower(50.0))]);
    let healed = after(&base, &[&live(|life| life.health.raise(50.0))]);
    let grown = after(&base, &[&live(|life| life.health = Gauge::full(150.0))]);
    for (ours, theirs) in [(&healed, &grown), (&grown, &healed)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_same_world(&merge.record, &grown);
    }
}

#[test]
fn a_value_inside_a_variant_the_other_changed() {
    let aged = change(1, |held: &mut MergeCreature| held.age = 7);
    let sharp = shape(MergeForm::Beast { claws: 9, fur: 3 });
    let form = conflict(1, "guard", "MergeCreature", "form", BothChanged);
    for other in [MergeForm::Calm, MergeForm::Machine { volts: 5 }] {
        let none = nothing();
        assert_ours_kept(&base(), [&shape(other), &none], [&sharp, &aged], &form);
    }

    let wide = change(5, |held: &mut Light| {
        if let LightType::Point(point) = &mut held.light_type {
            point.range = 42.0;
        }
    });
    let sun = change(5, |held: &mut Light| held.light_type = LightType::default());
    let off = change(5, |held: &mut Light| held.enabled = false);
    assert_ours_kept(
        &base(),
        [&sun, &nothing()],
        [&wide, &off],
        &conflict(5, "lamp", "Light", "light_type", BothChanged),
    );
}

/// The base holds none of the values the two new variants carry: each is one whole.
#[test]
fn two_new_variants_are_never_mixed() {
    let base = after(&base(), &[&shape(MergeForm::Calm)]);
    let none = nothing();
    assert_ours_kept(
        &base,
        [&shape(MergeForm::Beast { claws: 1, fur: 0 }), &none],
        [&shape(MergeForm::Beast { claws: 0, fur: 1 }), &none],
        &conflict(1, "guard", "MergeCreature", "form", BothChanged),
    );
}

#[test]
fn a_component_taken_off_here_and_changed_there_is_kept() {
    let off = take_off::<MergePurse>(1);
    let changes = [
        entitle(1, "lord"),
        coins(1, 11),
        // Given back whole, with other values.
        change(1, |held: &mut MergePurse| *held = MergePurse::default()),
    ];
    let base = base();
    let without = after(&base, &[&off, &rename(2, "prisoner")]);
    for edit in &changes {
        let changed = after(&base, &[edit]);
        let both = after(&changed, &[&rename(2, "prisoner")]);

        let merge = merged(&base, &without, &changed);
        assert_same_world(&merge.record, &both);
        let kept = |kind| [conflict(1, "guard", "MergePurse", "", kind)];
        assert_eq!(merge.conflicts, kept(TakenOffByOurs));

        let merge = merged(&base, &changed, &without);
        assert_same_world(&merge.record, &both);
        assert_eq!(merge.conflicts, kept(TakenOffByTheirs));
    }

    // Left alone by the other, it is gone.
    assert_both_kept(&base, &off, &rename(1, "captain"));
    assert_both_kept(&base, &off, &entitle(2, "lord"));
}

/// Neither had one to compute from: two gifts are two values, whatever their rules.
#[test]
fn a_component_both_give_is_kept_whole_as_ours() {
    let purse = |coins, wave| {
        let purse = MergePurse {
            coins,
            wave,
            ..MergePurse::default()
        };
        give(3, purse)
    };
    let none = nothing();
    assert_ours_kept(
        &base(),
        [&purse(5, 1), &none],
        [&purse(3, 8), &rename(3, "oak")],
        &conflict(3, "oak", "MergePurse", "", BothChanged),
    );
}

/// Both spans are in order, and one end of each is not: ours, with nothing of theirs in it.
#[test]
fn a_merge_the_check_refuses_keeps_ours() {
    let base = after(&base(), &[&give(2, MergeSpan::new(1.0, 2.0, ""))]);
    let span = |least, greatest, label| {
        change(2, move |held: &mut MergeSpan| {
            *held = MergeSpan::new(least, greatest, label);
        })
    };
    // The labels are a conflict of their own, which the refusal stands for.
    assert_ours_kept(
        &base,
        [&span(1.0, 1.1, "short"), &rename(3, "oak")],
        [&span(1.5, 2.0, "late"), &rename(2, "prisoner")],
        &conflict(2, "prisoner", "MergeSpan", "", Refused),
    );
}

/// What an author wrote themselves is theirs to mend: the merge did not break it.
#[test]
fn a_value_one_side_had_already_broken_is_not_refused() {
    let span = |least, greatest| {
        change(2, move |held: &mut MergeSpan| {
            (held.least, held.greatest) = (least, greatest);
        })
    };
    let label = change(2, |held: &mut MergeSpan| held.label = "late".to_owned());
    let sound = after(&base(), &[&give(2, MergeSpan::new(1.0, 2.0, ""))]);
    assert_both_kept(&sound, &span(5.0, 2.0), &label);

    let broken = after(&sound, &[&span(5.0, 2.0)]);
    assert_both_kept(&broken, &span(6.0, 2.0), &label);
}

/// The merge follows what a value names, not where it was.
#[test]
fn a_reference_to_an_entity_only_one_side_made_is_kept() {
    let base = after(&base(), &[&give(1, MergeFriend::default())]);
    let befriend = all(vec![
        make(9, "friend", None),
        Box::new(|world| {
            let friend = Some(at(world, 9));
            let guard = at(world, 1);
            assert!(world.set_component(guard, MergeFriend { friend }));
        }),
    ]);
    assert_both_kept(&base, &befriend, &entitle(1, "lord"));
}

#[test]
fn a_conflict_reads_as_a_sentence_naming_its_place() {
    let kinds = [
        BothChanged,
        MergeConflictKind::ErasedByOurs,
        MergeConflictKind::ErasedByTheirs,
        TakenOffByOurs,
        TakenOffByTheirs,
        Refused,
        MergeConflictKind::Loop,
    ];
    let said = kinds.map(|kind| conflict(0x2a, "guard", "MergePurse", "title", kind).to_string());
    for (index, line) in said.iter().enumerate() {
        assert!(line.contains("guard"), "{line}");
        assert!(line.contains("MergePurse"), "{line}");
        assert!(!line.contains('\n'), "{line}");
        assert!(!said[..index].contains(line), "said of two kinds: {line}");
    }
    assert!(said[0].contains("title"), "{}", said[0]);

    // With no name, the identity is what an author can look for.
    let unnamed = conflict(0x2a, "", "", "", MergeConflictKind::ErasedByOurs).to_string();
    let entity = format!("{:#x}", id(0x2a).to_bits());
    assert!(unnamed.contains(&entity), "{unnamed}");
}
