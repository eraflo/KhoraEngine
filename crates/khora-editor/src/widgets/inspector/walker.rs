// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! The JSON walker that draws a component's fields, a widget per shape of
//! value, marking the rows that override the prefab.

use khora_sdk::editor_ui::{Icon, UiBuilder, UiTheme};
use khora_sdk::khora_core::problems::{Problem, ProblemSeverity};
use khora_tool_ui::widgets::paint::{icon_centered, tint};
use khora_tool_ui::widgets::{self};
use serde_json::Value;

use crate::widgets::enum_variants::editable_variants;
use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_data::scene::record::ASSET_VARIANT;
use khora_sdk::khora_data::scene::schema::AssetStep;

use super::asset_slots::{held_of, AssetSlots};
use super::declared::{render_slot, Held, SlotContext, SlotEdit};

use super::renderers::{
    humanise, is_color, is_float_marker, is_quat, is_vec3, render_color, render_number_row,
    render_numeric_quad, render_numeric_triple, render_quat, render_vec3,
};

/// What a field row asks of its component, beyond its own value.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldAction {
    /// Put the prefab's value back at this path.
    Revert(Vec<String>),
    /// Write this path's value into the prefab.
    Apply(Vec<String>),
}

/// The fields of a component that override its prefab, and what the rows
/// that show them were asked to do.
///
/// A row is marked when the field it shows is overridden, or holds one that
/// is: a vector row whose `x` differs, a struct one of whose fields does.
#[derive(Default)]
pub struct Marks<'a> {
    overridden: &'a [Vec<String>],
    /// Whether a marked row offers to apply its field to the prefab: an
    /// imported prefab takes no changes.
    no_apply: bool,
    path: Vec<String>,
    /// The component's own problems on this entity, each painted under the
    /// row of its field.
    problems: &'a [Problem],
    /// What the marked rows were asked this frame.
    pub actions: Vec<FieldAction>,
    /// Where the component holds asset references, each drawn as a slot.
    slots: Option<&'a AssetSlots<'a>>,
}

impl<'a> Marks<'a> {
    /// Creates marks for a component whose overridden fields are `overridden`.
    pub fn new(overridden: &'a [Vec<String>]) -> Self {
        Self {
            overridden,
            no_apply: false,
            path: Vec::new(),
            problems: &[],
            actions: Vec::new(),
            slots: None,
        }
    }

    /// Returns the same marks, drawing the asset references `slots` lists as slots.
    pub(crate) fn with_asset_slots(mut self, slots: &'a AssetSlots<'a>) -> Self {
        self.slots = Some(slots);
        self
    }

    /// Returns the marks of a list's items, at the list's path.
    ///
    /// A list differs whole, so its items carry no mark of their own, but
    /// their references are still slots.
    fn items(&self) -> Marks<'a> {
        Marks {
            overridden: &[],
            no_apply: self.no_apply,
            path: self.path.clone(),
            problems: &[],
            actions: Vec::new(),
            slots: self.slots,
        }
    }

    /// Returns the same marks, offering no Apply when `read_only`: the prefab
    /// of an imported file.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.no_apply = read_only;
        self
    }

    /// Returns the same marks, painting each of `problems` under the row of
    /// its `field`.
    ///
    /// `problems` are the component's own, as its check found them on this
    /// entity.
    pub fn with_problems(mut self, problems: &'a [Problem]) -> Self {
        self.problems = problems;
        self
    }

    /// Paints, under the row just drawn, the message of each problem in the
    /// field at the current path. The value itself is never touched.
    fn show_problems(&self, ui: &mut dyn UiBuilder, theme: &UiTheme) {
        if self.problems.is_empty() || self.path.is_empty() {
            return;
        }
        let field = self.path.join(".");
        for problem in self.problems {
            if problem.field.as_deref() == Some(field.as_str()) {
                let colour = match problem.severity {
                    ProblemSeverity::Error => theme.error,
                    ProblemSeverity::Warning => theme.warning,
                };
                ui.colored_label(colour, &problem.message);
            }
        }
    }

    /// Marks the row of the top-level `field`, drawn at `top`, when it
    /// overrides the prefab's.
    ///
    /// For a card whose rows another walker draws.
    pub(crate) fn mark_field(
        &mut self,
        ui: &mut dyn UiBuilder,
        field: &str,
        top: [f32; 2],
        theme: &UiTheme,
    ) {
        self.path.push(field.to_owned());
        if self.covers() {
            self.mark_row(ui, top, theme);
        }
        self.path.pop();
    }

    /// Marks the slot of a component that is itself a reference, drawn at
    /// `top`, when its `form` overrides the prefab's.
    ///
    /// A local value's fields are marked on their own rows: its slot is
    /// marked only when the form itself differs.
    fn mark_root_slot(
        &mut self,
        ui: &mut dyn UiBuilder,
        form: String,
        local: bool,
        top: [f32; 2],
        theme: &UiTheme,
    ) {
        self.path.push(form);
        let whole = self.overridden.contains(&self.path);
        if whole || (!local && self.covers()) {
            self.mark_row(ui, top, theme);
        }
        self.path.pop();
    }

    fn covers(&self) -> bool {
        !self.path.is_empty() && self.overridden.iter().any(|p| p.starts_with(&self.path))
    }

    /// Paints a row's override marks: a dot in its gutter, a revert at its end.
    ///
    /// Two signs, so colour is never the only one; right-click offers both
    /// actions in words.
    fn mark_row(&mut self, ui: &mut dyn UiBuilder, top: [f32; 2], theme: &UiTheme) {
        let path = self.path.clone();
        ui.paint_circle_filled([top[0] - 7.0, top[1] + 9.0], 2.5, theme.primary);
        let panel = ui.panel_rect();
        let size = 18.0;
        let rect = [panel[0] + panel[2] - size - 2.0, top[1], size, size];
        let hit = ui.interact_rect(&format!("revert::{}", path.join(".")), rect);
        if hit.hovered {
            widgets::fill(ui, rect, tint(theme.primary, 0.14), theme.radius_sm);
        }
        icon_centered(
            ui,
            rect,
            Icon::Revert,
            11.0,
            if hit.hovered {
                theme.text
            } else {
                theme.text_muted
            },
        );
        if hit.clicked {
            self.actions.push(FieldAction::Revert(path.clone()));
        }
        let actions = &mut self.actions;
        let no_apply = self.no_apply;
        ui.context_menu_last(&mut |menu| {
            if menu.button("Revert to prefab") {
                actions.push(FieldAction::Revert(path.clone()));
                menu.close_menu();
            }
            if !no_apply && menu.button("Apply to prefab") {
                actions.push(FieldAction::Apply(path.clone()));
                menu.close_menu();
            }
        });
    }
}

/// Renders a component's value, marking the rows that override its prefab;
/// returns whether a leaf changed.
///
/// What the marked rows were asked is gathered in `marks`. On `true` the
/// caller queues a `SetComponentJson` edit.
pub fn render_value_marked(
    ui: &mut dyn UiBuilder,
    value: &mut Value,
    theme: &UiTheme,
    marks: &mut Marks<'_>,
) -> bool {
    if let Some(changed) = render_asset_slot(ui, None, value, theme, marks) {
        return changed;
    }
    match value {
        Value::Object(map) => render_object(ui, map, theme, marks),
        Value::Array(arr) => render_array(ui, "", arr, theme, marks),
        // A bare scalar component (unit struct, newtype) — wrap in a
        // single unnamed row so the generic code path handles it
        // identically.
        _ => render_field(ui, "(value)", value, theme, marks),
    }
}

/// Walks a JSON object, picking the right widget for each shape.
fn render_object(
    ui: &mut dyn UiBuilder,
    map: &mut serde_json::Map<String, Value>,
    theme: &UiTheme,
    marks: &mut Marks<'_>,
) -> bool {
    // Single-key objects are serde-tagged enum variants, but for a struct of
    // one field leading to an asset reference.
    let leads_to_asset = |key: &String| {
        marks
            .slots
            .is_some_and(|slots| slots.leads_through(&marks.path, key))
    };
    if map.len() == 1 && !map.keys().next().is_some_and(leads_to_asset) {
        let key = map.keys().next().cloned().expect("a one-key map has a key");

        // A switchable enum: picking a variant replaces the payload with that
        // variant's defaults.
        if let Some(variants) = editable_variants(&key) {
            let names: Vec<&str> = variants.iter().map(|(n, _)| *n).collect();
            let mut current = variants
                .iter()
                .position(|(n, _)| *n == key.as_str())
                .unwrap_or(0);
            // Salted by the variant set, which identifies the enum *type* and
            // stays put when the selection changes — unlike the current
            // variant name, and unlike the shared "Variant" label.
            let combo_salt = format!("variant::{}", names.join("|"));
            let combo_changed = ui.combo_box(&combo_salt, "Variant", &mut current, &names);
            if combo_changed {
                if let Some((_, Value::Object(new_map))) = variants.get(current) {
                    map.clear();
                    for (k, v) in new_map.iter() {
                        map.insert(k.clone(), v.clone());
                    }
                    return true;
                }
            }
            // Fall through to recurse into the (possibly newly-typed)
            // inner.
            let inner_key = map
                .keys()
                .next()
                .cloned()
                .expect("an unchanged one-key map still has its key");
            let inner = map
                .get_mut(&inner_key)
                .expect("the key was just read from the map");
            marks.path.push(inner_key);
            let changed = match inner {
                Value::Object(m) if !is_float_marker(m) => render_object(ui, m, theme, marks),
                Value::Null => false,
                _ => render_field(ui, "value", inner, theme, marks),
            };
            marks.path.pop();
            return changed;
        }

        // Unknown enum — read-only label fallback.
        let inner = map.get_mut(&key).expect("the key was read from the map");
        ui.colored_label(theme.text_dim, &format!("Variant: {}", key));
        marks.path.push(key);
        let changed = match inner {
            Value::Object(m) if !is_float_marker(m) => render_object(ui, m, theme, marks),
            Value::Null => false,
            _ => render_field(ui, "value", inner, theme, marks),
        };
        marks.path.pop();
        return changed;
    }

    // Specialised shapes detected by field-name signature.
    if is_color(map) {
        return render_color(ui, map, theme);
    }
    if is_vec3(map) {
        return render_vec3(ui, map, theme);
    }
    if is_quat(map) {
        return render_quat(ui, map);
    }

    // Generic object — one row per field.
    let mut changed = false;
    let keys: Vec<String> = map.keys().cloned().collect();
    for key in keys {
        let label = humanise(&key);
        let val = map.get_mut(&key).expect("the key was read from the map");
        marks.path.push(key);
        if render_field(ui, &label, val, theme, marks) {
            changed = true;
        }
        marks.path.pop();
    }
    changed
}

/// Renders one labelled field, with its override marks and its problems.
fn render_field(
    ui: &mut dyn UiBuilder,
    label: &str,
    value: &mut Value,
    theme: &UiTheme,
    marks: &mut Marks<'_>,
) -> bool {
    let marked = marks.covers();
    let top = ui.cursor_pos();
    let changed = render_field_value(ui, label, value, theme, marks);
    if marked {
        marks.mark_row(ui, top, theme);
    }
    marks.show_problems(ui, theme);
    changed
}

fn render_field_value(
    ui: &mut dyn UiBuilder,
    label: &str,
    value: &mut Value,
    theme: &UiTheme,
    marks: &mut Marks<'_>,
) -> bool {
    if let Some(changed) = render_asset_slot(ui, Some(label), value, theme, marks) {
        return changed;
    }
    match value {
        Value::Bool(b) => {
            let mut local = *b;
            let changed = ui.checkbox(&mut local, label);
            if changed {
                *value = Value::Bool(local);
            }
            changed
        }
        Value::Number(_) => render_number_row(ui, label, value),
        // An infinity or a NaN, which JSON has no number for: still a number
        // row, so it can be seen and fixed.
        Value::Object(map) if is_float_marker(map) => render_number_row(ui, label, value),
        Value::String(s) => {
            let mut local = s.clone();
            let mut changed = false;
            ui.horizontal(&mut |row| {
                row.label(label);
                if row.text_edit_singleline(&mut local) {
                    changed = true;
                }
            });
            if changed {
                *value = Value::String(local);
            }
            changed
        }
        Value::Null => {
            ui.colored_label(theme.text_muted, &format!("{}: null", label));
            false
        }
        Value::Array(arr) => render_array(ui, label, arr, theme, marks),
        Value::Object(_) => {
            // Nested struct / enum — collapsing block keeps the layout
            // readable for deeply nested components.
            let mut changed = false;
            ui.collapsing(label, true, &mut |inner| {
                if let Value::Object(m) = value {
                    if render_object(inner, m, theme, marks) {
                        changed = true;
                    }
                }
            });
            changed
        }
    }
}

/// Renders an array: three or four numbers as one row, anything else as a row
/// per element.
fn render_array(
    ui: &mut dyn UiBuilder,
    label: &str,
    arr: &mut [Value],
    theme: &UiTheme,
    marks: &mut Marks<'_>,
) -> bool {
    if arr.iter().all(|v| v.is_number()) {
        match arr.len() {
            3 => return render_numeric_triple(ui, label, arr),
            4 => return render_numeric_quad(ui, label, arr, theme),
            _ => {}
        }
    }

    let mut changed = false;
    ui.collapsing(label, true, &mut |inner| {
        let mut items = marks.items();
        for (i, v) in arr.iter_mut().enumerate() {
            items.path.push(i.to_string());
            if render_field(inner, &format!("[{}]", i), v, theme, &mut items) {
                changed = true;
            }
            items.path.pop();
        }
    });
    changed
}

/// Draws the asset reference at the current path as a slot; returns whether
/// the author changed it, or `None` when no reference sits there.
///
/// `label` names the slot; a component that is itself a reference names it by
/// its kind. A local value's own fields are walked below its slot.
fn render_asset_slot(
    ui: &mut dyn UiBuilder,
    label: Option<&str>,
    value: &mut Value,
    theme: &UiTheme,
    marks: &mut Marks<'_>,
) -> Option<bool> {
    let slots = marks.slots?;
    let at = slots.at(&marks.path)?;
    let held = held_of(value)?;
    let label = label.map_or_else(|| humanise(at.kind.name()), str::to_owned);
    let optional = at.steps.last() == Some(&AssetStep::Some);
    let cx = SlotContext {
        id: format!("{}.{}", slots.cx.id, marks.path.join(".")),
        ..slots.cx.clone()
    };
    let local = match held {
        Held::Local(variant) => Some(variant.to_owned()),
        _ => None,
    };
    // The form the reference is in: what a prefab override of a component
    // that is itself a reference is listed under.
    let form = value
        .as_object()
        .and_then(|form| form.keys().next().cloned());
    let top = ui.cursor_pos();
    let edit = render_slot(ui, &label, at.kind, &held, optional, &cx);
    if marks.path.is_empty() {
        if let Some(form) = form {
            marks.mark_root_slot(ui, form, local.is_some(), top, theme);
        }
    }
    match edit {
        Some(SlotEdit::Pick(uuid)) => {
            let Some(picked) = asset_value(uuid) else {
                return Some(false);
            };
            if *value == picked {
                return Some(false);
            }
            *value = picked;
            return Some(true);
        }
        Some(SlotEdit::Clear) => {
            *value = Value::Null;
            return Some(true);
        }
        None => {}
    }
    // A local value's own fields, below the slot naming its form.
    let Some(variant) = local else {
        return Some(false);
    };
    let Some(inner) = value
        .as_object_mut()
        .and_then(|form| form.get_mut(&variant))
    else {
        return Some(false);
    };
    marks.path.push(variant);
    let changed = match inner {
        Value::Object(m) if !is_float_marker(m) => render_object(ui, m, theme, marks),
        Value::Null => false,
        _ => render_field(ui, "value", inner, theme, marks),
    };
    marks.path.pop();
    Some(changed)
}

/// Returns the JSON form of a reference to the project's asset `uuid`.
fn asset_value(uuid: AssetUUID) -> Option<Value> {
    let mut form = serde_json::Map::new();
    form.insert(ASSET_VARIANT.to_owned(), serde_json::to_value(uuid).ok()?);
    Some(Value::Object(form))
}
