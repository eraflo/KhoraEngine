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

//! A list or a script's struct merged by its parts, from three versions of it.
//!
//! See the book: concepts/saves.md, "A list both changed".

use std::collections::{HashMap, HashSet};

use super::child_order::longest_run;
use super::leaf_path::LeafPath;
use super::leaves::{bare, bare_mut, is_whole};
use super::merging::Merging;
use super::rules::Rules;
use crate::scene::record::{same, Digest, Record, RecordName, VariantPayload};

/// The most elements a list is merged by: past it, it is one value.
const LONGEST: usize = 512;

/// What a pair of one name counts for, against 1 for standing at the same place.
const ALIKE: u32 = LONGEST as u32 + 1;

/// What an equal pair counts for: more than every pair of a list, each alike and in its place.
const EQUAL: u32 = ALIKE * ALIKE;

/// The serde name of the values a script holds.
const SCRIPT_VALUE: &str = "ScriptValue";

/// Returns whether `value`, a script's, is a list or a struct that merges by its parts.
pub(super) fn has_parts(value: &Record) -> bool {
    script_list(value).is_some_and(|items| is_short(items)) || script_fields(value).is_some()
}

/// Returns whether `value`, held by a field that merges by its elements, is a list that does.
pub(super) fn is_mergeable_list(value: &Record) -> bool {
    matches!(value, Record::Seq(items) if is_short(items))
}

/// Returns `held`, the sheet's, and `today`, the level's, merged from what `was` held.
///
/// The flag says the two disagree somewhere, and the sheet's was kept there.
pub(super) fn merged(was: &Record, held: &Record, today: &Record) -> (Record, bool) {
    match (was, held, today) {
        (Record::Seq(was), Record::Seq(held), Record::Seq(today))
            if [was, held, today].iter().all(|items| is_short(items)) =>
        {
            let (items, disagree) = merge_lists(was, held, today);
            (Record::Seq(items), disagree)
        }
        _ => merge_part(was, held, today),
    }
}

/// Merges a value inside another: an element, a field of one.
fn merge_part(was: &Record, held: &Record, today: &Record) -> (Record, bool) {
    if same(held, today) || same(was, today) {
        return (held.clone(), false);
    }
    if same(was, held) {
        return (today.clone(), false);
    }
    let lists = [was, held, today].map(|value| script_list(value).filter(|it| is_short(it)));
    if let [Some(was), Some(held), Some(now)] = lists {
        let (items, disagree) = merge_lists(was, held, now);
        return (with_payload(today, Record::Seq(items)), disagree);
    }
    let fields = [was, held, today].map(fields_of);
    if let [Some((a, was)), Some((b, held)), Some((c, now))] = &fields {
        if a == b && b == c {
            let (fields, disagree) = merge_fields(was, held, now);
            return (with_fields(today, fields), disagree);
        }
    }
    let [was, held, now] = [was, held, today].map(bare);
    let (value, disagree) = match [was, held, now].map(wrapped) {
        [Some((a, was)), Some((b, held)), Some((c, inner))] if a == b && b == c => {
            let (inner, disagree) = merge_part(was, held, inner);
            (with_payload(now, inner), disagree)
        }
        _ => match Merging::of(Rules::default(), &LeafPath::default(), held) {
            // Of two shapes: nothing to merge it by.
            Merging::Parts => (held.clone(), true),
            rule => rule.merged(Some(was), held, now),
        },
    };
    let mut whole = today.clone();
    *bare_mut(&mut whole) = value;
    (whole, disagree)
}

/// Merges the fields of one struct, in today's order; those the sheet alone has come last.
fn merge_fields(
    was: &[(&str, &Record)],
    held: &[(&str, &Record)],
    today: &[(&str, &Record)],
) -> (Vec<(RecordName, Record)>, bool) {
    let mut disagree = false;
    let mut fields = Vec::with_capacity(today.len());
    for (name, now) in today {
        let value = match (field(was, name), field(held, name)) {
            (Some(was), Some(held)) => {
                let (value, apart) = merge_part(was, held, now);
                disagree |= apart;
                value
            }
            (None, Some(held)) => {
                disagree |= !same(held, now);
                held.clone()
            }
            (_, None) => (*now).clone(),
        };
        fields.push(((*name).into(), value));
    }
    let is_new = |name: &str| field(was, name).is_none() && field(today, name).is_none();
    let new = held.iter().filter(|(name, _)| is_new(name));
    fields.extend(new.map(|(name, value)| ((*name).into(), (*value).clone())));
    (fields, disagree)
}

fn field<'r>(fields: &[(&str, &'r Record)], name: &str) -> Option<&'r Record> {
    let mut fields = fields.iter();
    fields
        .find(|(known, _)| *known == name)
        .map(|(_, value)| *value)
}

/// Merges two lists that come from `was`: see the module.
fn merge_lists(was: &[Record], held: &[Record], today: &[Record]) -> (Vec<Record>, bool) {
    let former: Vec<Known> = was.iter().map(Known::of).collect();
    let (ours, theirs) = (Side::of(&former, held), Side::of(&former, today));
    let mut disagree = false;
    let mut values: HashMap<Who, Record> = HashMap::new();
    for (index, was) in was.iter().enumerate() {
        let (our, their) = (ours.at.get(&index), theirs.at.get(&index));
        let value = match (our.map(|at| &held[*at]), their.map(|at| &today[*at])) {
            (Some(our), Some(their)) => {
                let (value, apart) = merge_part(was, our, their);
                disagree |= apart;
                Some(value)
            }
            // Gone for one side: it stays when it is the sheet that changed it.
            (Some(our), None) => {
                let is_changed = !same(was, our);
                disagree |= is_changed;
                is_changed.then(|| our.clone())
            }
            (None, Some(their)) => {
                disagree |= !same(was, their);
                None
            }
            (None, None) => None,
        };
        values.extend(value.map(|value| (Who::Former(index), value)));
    }
    let new = |side: &Side, items: &[Record], who: fn(usize) -> Who| -> Vec<(Who, Record)> {
        let new = side.order.iter().enumerate();
        let new = new.filter(|(_, former)| former.is_none());
        new.map(|(at, _)| (who(at), items[at].clone())).collect()
    };
    values.extend(new(&ours, held, Who::Ours));
    values.extend(new(&theirs, today, Who::Theirs));
    let order = ordered(&ours, &theirs, &values);
    let items = order.iter().filter_map(|who| values.remove(who)).collect();
    (items, disagree)
}

/// Returns the elements of `values` in today's order, those the sheet added or moved put in where
/// it has them.
fn ordered(ours: &Side, theirs: &Side, values: &HashMap<Who, Record>) -> Vec<Who> {
    let our_order = ours.order.iter().enumerate();
    let our_order: Vec<Who> = our_order
        .map(|(at, former)| former.map_or(Who::Ours(at), Who::Former))
        .collect();
    let still_there = ours.order.iter();
    let still_there = still_there.map(|one| one.filter(|one| theirs.at.contains_key(one)));
    let in_place = longest_run(&still_there.collect::<Vec<_>>());
    let is_put = |at: usize| !in_place.contains(&at);
    let put: HashSet<Who> = (our_order.iter().enumerate())
        .filter(|(at, _)| is_put(*at))
        .map(|(_, who)| *who)
        .collect();
    let their_order = theirs.order.iter().enumerate();
    let mut order: Vec<Who> = their_order
        .map(|(at, former)| former.map_or(Who::Theirs(at), Who::Former))
        .filter(|who| values.contains_key(who) && !put.contains(who))
        .collect();
    for (index, who) in our_order.iter().enumerate() {
        if !is_put(index) || !values.contains_key(who) {
            continue;
        }
        let mut before = our_order[..index].iter().rev();
        let after = before.find_map(|one| order.iter().position(|there| there == one));
        let mut at = after.map_or(0, |after| after + 1);
        // What today's list adds there comes first, but never inside what the sheet puts in a row.
        let follows_one_put = after.is_some_and(|after| put.contains(&order[after]));
        while !follows_one_put && matches!(order.get(at), Some(Who::Theirs(_))) {
            at += 1;
        }
        order.insert(at, *who);
    }
    order
}

/// An element of the merged list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Who {
    /// One of the former list, by index there.
    Former(usize),
    /// One the sheet adds, by index in its list.
    Ours(usize),
    /// One today's list adds, by index there.
    Theirs(usize),
}

/// One side's list, told against the former one.
struct Side {
    /// The index in the former list of each element, `None` for one it adds.
    order: Vec<Option<usize>>,
    /// The index here of each element of the former list still there.
    at: HashMap<usize, usize>,
}

impl Side {
    fn of(former: &[Known], items: &[Record]) -> Self {
        let items: Vec<Known> = items.iter().map(Known::of).collect();
        let mut side = Self {
            order: vec![None; items.len()],
            at: HashMap::new(),
        };
        side.pair_in_order(former, &items);
        side.pair_by_place(former, &items);
        side.pair_moved(former, &items, |a, b| a.digest == b.digest);
        side.pair_moved(former, &items, Known::is_named_as);
        side
    }

    fn pair(&mut self, former: usize, here: usize) {
        self.order[here] = Some(former);
        self.at.insert(former, here);
    }

    /// Pairs the longest run the two lists have in common, equal elements before alike ones.
    fn pair_in_order(&mut self, former: &[Known], items: &[Known]) {
        // What both begin with, then end with: a list mostly left alone costs its length.
        let is_equal = |(was, item): &(&Known, &Known)| was.digest == item.digest;
        let head = former.iter().zip(items).take_while(is_equal).count();
        let rest = former[head..].iter().rev();
        let rest = rest.zip(items[head..].iter().rev());
        let tail = rest.take_while(is_equal).count();
        (0..head).for_each(|at| self.pair(at, at));
        (1..=tail).for_each(|back| self.pair(former.len() - back, items.len() - back));
        let (rows, columns) = (former.len() - tail, items.len() - tail);

        // One that none of the list is like pairs with nothing: lists rewritten whole have only
        // such, and cost their length.
        let candidates = Candidates::of(&items[head..columns]);
        let rows: Vec<usize> = (head..rows)
            .filter(|at| candidates.has_one_like(&former[*at]))
            .collect();
        let width = columns - head + 1;
        let cell = |row: usize, j: usize| row * width + j - head;
        // What the rest of both lists, from each pair of places, pairs at best.
        let mut best = vec![0u32; (rows.len() + 1) * width];
        for (row, &i) in rows.iter().enumerate().rev() {
            for j in (head..columns).rev() {
                let apart = best[cell(row + 1, j)].max(best[cell(row, j + 1)]);
                let worth = former[i].worth(&items[j], i == j);
                let paired = worth.map(|worth| worth + best[cell(row + 1, j + 1)]);
                best[cell(row, j)] = apart.max(paired.unwrap_or(0));
            }
        }
        let (mut row, mut j) = (0, head);
        while row < rows.len() && j < columns {
            let i = rows[row];
            let here = best[cell(row, j)];
            let worth = former[i].worth(&items[j], i == j);
            if worth.is_some_and(|worth| here == worth + best[cell(row + 1, j + 1)]) {
                self.pair(i, j);
                (row, j) = (row + 1, j + 1);
            } else if here == best[cell(row + 1, j)] {
                row += 1;
            } else {
                j += 1;
            }
        }
    }

    /// Pairs the nameless elements left between two pairs, when both lists have as many there.
    fn pair_by_place(&mut self, former: &[Known], items: &[Known]) {
        let mut ends: Vec<(usize, usize)> = self.at.iter().map(|(was, at)| (*was, *at)).collect();
        ends.sort_unstable();
        ends.push((former.len(), items.len()));
        let (mut i, mut j) = (0, 0);
        for (end, here) in ends {
            let (was, now) = (&former[i..end], &items[j..here]);
            let is_by_place =
                was.len() == now.len() && was.iter().chain(now).all(|one| one.name.is_none());
            if is_by_place {
                (i..end).zip(j..here).for_each(|(i, j)| self.pair(i, j));
            }
            (i, j) = (end + 1, here + 1);
        }
    }

    /// Pairs each element left with the first of the former list left that `is_it`.
    fn pair_moved(&mut self, former: &[Known], items: &[Known], is_it: fn(&Known, &Known) -> bool) {
        for (here, item) in items.iter().enumerate() {
            if self.order[here].is_some() {
                continue;
            }
            let mut left = (0..former.len()).filter(|was| !self.at.contains_key(was));
            if let Some(was) = left.find(|was| is_it(&former[*was], item)) {
                self.pair(was, here);
            }
        }
    }
}

/// What the elements of a list may be known by.
struct Candidates {
    digests: HashSet<Digest>,
    names: HashSet<Digest>,
}

impl Candidates {
    fn of(items: &[Known]) -> Self {
        Self {
            digests: items.iter().map(|item| item.digest).collect(),
            names: items.iter().filter_map(|item| item.name).collect(),
        }
    }

    fn has_one_like(&self, one: &Known) -> bool {
        let is_named = one.name.is_some_and(|name| self.names.contains(&name));
        is_named || self.digests.contains(&one.digest)
    }
}

/// What tells an element from another.
struct Known {
    digest: Digest,
    /// The first text, asset or entity it holds.
    name: Option<Digest>,
}

impl Known {
    fn of(item: &Record) -> Self {
        Self {
            digest: Digest::of(item),
            name: name_in(item).map(Digest::of),
        }
    }

    fn is_named_as(&self, other: &Self) -> bool {
        self.name.is_some() && self.name == other.name
    }

    /// Returns what pairing it with `other` counts for, `None` when they are two elements.
    fn worth(&self, other: &Self, is_in_place: bool) -> Option<u32> {
        let is_equal = self.digest == other.digest;
        let worth = match is_equal {
            true => EQUAL,
            false => self.is_named_as(other).then_some(ALIKE)?,
        };
        Some(worth + u32::from(is_in_place))
    }
}

/// Returns the first text, asset or entity `value` holds, in the order of its fields.
fn name_in(value: &Record) -> Option<&Record> {
    if let Some(fields) = script_fields(value) {
        return fields.into_iter().find_map(|(_, value)| name_in(value));
    }
    match value {
        Record::Str(_) | Record::Asset(_) | Record::Entity(_) => Some(value),
        Record::Some(inner) | Record::Newtype { value: inner, .. } => name_in(inner),
        Record::Seq(items) | Record::TupleStruct { fields: items, .. } => {
            items.iter().find_map(name_in)
        }
        Record::Struct { fields, .. } => name_in_fields(fields),
        Record::Variant { payload, .. } => match payload {
            VariantPayload::Newtype(inner) => name_in(inner),
            VariantPayload::Tuple(items) => items.iter().find_map(name_in),
            VariantPayload::Struct(fields) => name_in_fields(fields),
            VariantPayload::Unit => None,
        },
        _ => None,
    }
}

fn name_in_fields(fields: &[(RecordName, Record)]) -> Option<&Record> {
    fields.iter().find_map(|(_, value)| name_in(value))
}

fn is_short(items: &[Record]) -> bool {
    items.len() <= LONGEST
}

/// Returns the elements of the array `value` is, one a script holds.
fn script_list(value: &Record) -> Option<&Vec<Record>> {
    match script_payload(value, "Array")? {
        Record::Seq(items) => Some(items),
        _ => None,
    }
}

/// Returns the fields of the struct `value` is, one a script holds: pairs of a name and a value.
fn script_fields(value: &Record) -> Option<Vec<(&str, &Record)>> {
    let Record::Seq(pairs) = script_payload(value, "Struct")? else {
        return None;
    };
    let pairs = pairs.iter().map(|pair| match pair {
        Record::Seq(pair) => match pair.as_slice() {
            [Record::Str(name), value] => Some((name.as_str(), value)),
            _ => None,
        },
        _ => None,
    });
    pairs.collect()
}

fn script_payload<'r>(value: &'r Record, kind: &str) -> Option<&'r Record> {
    match value {
        Record::Variant {
            enum_name,
            variant,
            payload: VariantPayload::Newtype(payload),
        } if enum_name == SCRIPT_VALUE && variant == kind => Some(payload),
        _ => None,
    }
}

/// Returns the named fields of `value`, with the variant they are of, empty for a struct's.
fn fields_of(value: &Record) -> Option<(&str, Vec<(&str, &Record)>)> {
    let (variant, fields) = match bare(value) {
        Record::Struct { name, fields } if !is_whole(name, fields) => ("", fields),
        Record::Variant {
            variant,
            payload: VariantPayload::Struct(fields),
            ..
        } => (variant.as_str(), fields),
        other => return script_fields(other).map(|fields| ("", fields)),
    };
    let fields = fields.iter().map(|(name, value)| (name.as_str(), value));
    Some((variant, fields.collect()))
}

/// Returns what the variant `value` is wraps, with the variant's name.
fn wrapped(value: &Record) -> Option<(&str, &Record)> {
    match value {
        Record::Variant {
            variant,
            payload: VariantPayload::Newtype(inner),
            ..
        } => Some((variant, inner)),
        _ => None,
    }
}

/// Returns `shape`, a variant that wraps a value, wrapping `payload`.
fn with_payload(shape: &Record, payload: Record) -> Record {
    let mut value = shape.clone();
    if let Record::Variant { payload: held, .. } = &mut value {
        *held = VariantPayload::Newtype(Box::new(payload));
    }
    value
}

/// Returns `shape`, a struct or a variant with named fields, holding `held` in their stead.
fn with_fields(shape: &Record, held: Vec<(RecordName, Record)>) -> Record {
    let mut whole = shape.clone();
    match bare_mut(&mut whole) {
        Record::Struct { fields, .. }
        | Record::Variant {
            payload: VariantPayload::Struct(fields),
            ..
        } => *fields = held,
        Record::Variant {
            payload: VariantPayload::Newtype(payload),
            ..
        } => {
            let pairs = held.into_iter();
            let pairs =
                pairs.map(|(name, value)| Record::Seq(vec![Record::Str(name.into()), value]));
            **payload = Record::Seq(pairs.collect());
        }
        _ => {}
    }
    whole
}
