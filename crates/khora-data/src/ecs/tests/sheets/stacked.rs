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
//! Sheets laid one over the other: each goes back to its own moment, and what one keeps
//! goes into the one below.

use super::*;

const PLAYS: u64 = 24;
const TURNS: i32 = 160;

#[test]
fn a_second_sheet_wiped_then_pressed_leaves_the_first_as_it_was() {
    let (mut world, cast) = crowd();
    let first = (world.lay_sheet(), Held::of(&world));
    world.get_mut::<Position>(cast.entities[1]).expect("held").0 = 10;
    world.despawn(cast.entities[6]);
    world.spawn(Position(11));
    let second = (world.lay_sheet(), Held::of(&world));
    stir(&mut world, &cast);

    wipe(&mut world, second.0);
    assert_put_back(&world, &second.1, "the second wiped");
    assert_eq!(world.press_sheet(), Some(second.0));
    assert_put_back(&world, &second.1, "the second pressed");
    assert_eq!(world.laid_sheets().count(), 1);

    wipe(&mut world, first.0);
    assert_put_back(&world, &first.1, "the first wiped");
}

#[test]
fn what_a_pressed_sheet_kept_is_wiped_with_the_one_below() {
    let (mut world, cast) = crowd();
    let first = (world.lay_sheet(), Held::of(&world));
    world.get_mut::<Position>(cast.entities[1]).expect("held").0 = 10;
    let second = world.lay_sheet();
    let made = stir(&mut world, &cast);
    let played = Held::of(&world);

    assert_eq!(world.press_sheet(), Some(second));
    assert_put_back(&world, &played, "pressed, the play stands");
    wipe(&mut world, first.0);
    assert_put_back(&world, &first.1, "wiped below");
    assert!(made.iter().all(|entity| !world.contains(*entity)));
}

#[test]
fn two_sheets_pressed_keep_all_that_was_played() {
    let (mut world, cast) = crowd();
    let first = world.lay_sheet();
    world.get_mut::<Position>(cast.entities[1]).expect("held").0 = 10;
    let second = world.lay_sheet();
    stir(&mut world, &cast);
    let played = Held::of(&world);

    assert_eq!(
        world.press_sheet(),
        Some(second),
        "the last laid goes first"
    );
    assert_eq!(world.press_sheet(), Some(first));
    assert_eq!(world.press_sheet(), None);
    assert_put_back(&world, &played, "both pressed");
    assert_every_index_serves(&mut world, "both pressed");
}

/// An index waits exactly as long as one photo holds its entity.
#[test]
fn an_index_waits_for_the_last_photo_that_holds_its_entity() {
    let (mut world, cast) = crowd();
    let old = cast.entities[4];
    let first = world.lay_sheet();
    let between = world.spawn(Position(40));
    world.lay_sheet();
    assert!(world.despawn(old));
    assert!(world.despawn(between));

    // Neither is given while both photos stand.
    let above: Vec<u32> = (0..6).map(|n| world.spawn(Position(n)).index).collect();
    assert!(!above.contains(&old.index) && !above.contains(&between.index));

    // Pressed, no photo holds the one made between the two; the first holds the other.
    world.press_sheet().expect("laid");
    let next = world.spawn(Position(41));
    assert_eq!(next.index, between.index, "freed by the press");
    assert!(!world.contains(between));
    let more: Vec<u32> = (0..6).map(|n| world.spawn(Position(n)).index).collect();
    assert!(!more.contains(&old.index), "the first photo holds it");

    wipe(&mut world, first);
    assert_eq!(world.get::<Position>(old), Some(&Position(4)));
    assert!(!world.contains(between) && !world.contains(next));
    assert_eq!(world.entity_count(), 8);
}

/// Made over the first sheet, it is the second's to bring back and the first's to undo.
#[test]
fn an_entity_made_between_two_sheets_returns_with_the_second_alone() {
    let (mut world, _) = crowd();
    let first = world.lay_sheet();
    let between = world.spawn(Position(40));
    let second = world.lay_sheet();
    assert!(world.despawn(between));

    wipe(&mut world, second);
    assert_eq!(world.get::<Position>(between), Some(&Position(40)));
    world.press_sheet().expect("laid");
    assert!(world.contains(between));
    wipe(&mut world, first);
    assert!(!world.contains(between));
    for _ in 0..20 {
        assert_ne!(world.spawn(()), between, "gone for good");
    }
}

/// A sheet laid in a random play: its number, what the world held, and who lived then.
struct Laid {
    sheet: SheetId,
    held: Held,
    alive: HashSet<EntityId>,
}

impl Laid {
    fn on(world: &mut World) -> Self {
        let sheet = world.lay_sheet();
        let held = Held::of(world);
        let alive = world.iter_entities().collect();
        Self { sheet, held, alive }
    }
}

/// `held` without `Note`, which a play redeclares: what is declared today stands.
fn without_notes(held: &Held) -> Held {
    let mut held = Held {
        entities: held.entities.clone(),
        components: held.components.clone(),
        pages: held.pages.clone(),
        queried: held.queried.clone(),
        tagged: held.tagged.clone(),
        declared: held.declared.clone(),
        count: held.count,
    };
    for components in &mut held.components {
        components.remove("Note");
    }
    let engine = [SemanticDomain::Spatial, SemanticDomain::Render];
    held.pages.retain(|(domain, ..)| engine.contains(domain));
    held
}

/// Fails unless `world` is what it was as `laid` was laid.
#[track_caller]
fn assert_back_to(world: &World, laid: &Laid, context: &str) {
    let now = Held::of(world);
    if now.declared == laid.held.declared {
        assert_put_back(world, &laid.held, context);
        return;
    }
    let (now, then) = (without_notes(&now), without_notes(&laid.held));
    assert_eq!(now.entities, then.entities, "{context}: the entities");
    assert_eq!(now.components, then.components, "{context}: the values");
    assert_eq!(filled(&now), filled(&then), "{context}: the rows");
    assert_eq!(now.queried, then.queried, "{context}: a query");
}

/// Sheets laid, wiped and pressed at random along a random play: each wipe goes back to the
/// moment of the sheet on top, and no id comes back but its photo's.
#[test]
fn sheets_stacked_at_random_each_go_back_to_their_moment() {
    for seed in 1..=PLAYS {
        let (mut world, cast) = crowd();
        let (mut rng, mut when) = (Rng::new(seed), Rng::new(seed + PLAYS));
        let mut stack: Vec<Laid> = Vec::new();
        let mut alive: HashSet<EntityId> = world.iter_entities().collect();
        let mut ever = alive.clone();

        for turn in 0..TURNS {
            let context = format!("play {seed}, turn {turn}");
            match when.below(14) {
                0 | 1 if stack.len() < 4 => stack.push(Laid::on(&mut world)),
                2 | 3 => {
                    if let Some(top) = stack.last() {
                        wipe(&mut world, top.sheet);
                        assert_back_to(&world, top, &context);
                        alive.clone_from(&top.alive);
                    }
                }
                4 => {
                    let expected = stack.pop().map(|top| top.sheet);
                    assert_eq!(world.press_sheet(), expected, "{context}");
                }
                _ => {}
            }
            let laid = world.laid_sheets().map(|(sheet, _)| sheet);
            assert!(laid.eq(stack.iter().map(|laid| laid.sheet)), "{context}");

            play(&mut world, &cast, &mut rng, turn);
            let now: HashSet<EntityId> = world.iter_entities().collect();
            for entity in now.difference(&alive) {
                assert!(ever.insert(*entity), "{context}: {entity:?} came back");
            }
            alive = now;
        }

        while let Some(top) = stack.pop() {
            wipe(&mut world, top.sheet);
            assert_back_to(&world, &top, &format!("play {seed}, over"));
            world.press_sheet().expect("laid");
        }
        assert_every_index_serves(&mut world, &format!("play {seed}"));
    }
}
