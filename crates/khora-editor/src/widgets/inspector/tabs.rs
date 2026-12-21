// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! The inspector's tabs: `Properties`, the component cards, and `Debug`.
//! A tab implements [`InspectorTab`].

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use crate::commands::CommandHistory;
use khora_sdk::editor_ui::{
    ComponentJson, EditorRequest, EditorState, FontFamilyHint, Icon, InspectedEntity,
    InspectedPrefab, PrefabApplyScope, PropertyEdit, UiBuilder, UiTheme,
};
use khora_sdk::prelude::ecs::EntityId;
use khora_tool_ui::widgets::paint::{icon, text, tint};
use khora_tool_ui::widgets::{self};

use crate::ops::prefab_overrides::reverted;
use crate::widgets::{Column, Painter};

use super::add_component::{is_author_facing, render_add_component};
use super::asset_slots::AssetSlots;
use super::card::{category_for, render_card, CardAction, CardHead, CardPrefab};
use super::declared::{render_declared_cards, restored, scene_names, SlotContext, SlotMemory};
use super::display::icon_for_domain_tag;
use super::instance_band::render_instance_band;
use super::tag_chips::render_tag_chips;
use super::walker::{render_value_marked, FieldAction, Marks};

pub use super::debug_tab::DebugTab;

/// What [`InspectorTab::render`] is handed.
pub struct InspectorTabContext<'a> {
    /// The editor's shared state.
    pub state: &'a Arc<Mutex<EditorState>>,
    /// The undo and redo history.
    pub history: &'a Arc<Mutex<CommandHistory>>,
    /// The editor's theme.
    pub theme: &'a UiTheme,
    /// The inspected entity.
    pub entity: EntityId,
    /// What the inspector read of that entity.
    pub inspected: &'a InspectedEntity,
}

/// One inspector tab: a label and a body.
pub trait InspectorTab: Send + Sync {
    /// Returns the tab's label.
    fn label(&self) -> &str;
    /// Renders the tab's body into `body_rect`.
    fn render(
        &mut self,
        ui: &mut dyn UiBuilder,
        body_rect: [f32; 4],
        ctx: &mut InspectorTabContext<'_>,
    );
}

/// The default tab: the component cards and the "+ Add Component" menu.
pub struct PropertiesTab;

impl InspectorTab for PropertiesTab {
    fn label(&self) -> &str {
        "Properties"
    }

    fn render(
        &mut self,
        ui: &mut dyn UiBuilder,
        body_rect: [f32; 4],
        ctx: &mut InspectorTabContext<'_>,
    ) {
        let theme = ctx.theme.clone();
        let entity = ctx.entity;
        let inspected = ctx.inspected.clone();
        let state_arc = ctx.state.clone();

        // Component cards flow with the egui cursor rather than being placed at
        // absolute rects, so the stock scroll area is the right tool here —
        // unlike the Console and the Hierarchy, which paint into computed rects
        // and use the cursor-offset helper instead.
        ui.region_at("inspector-properties", body_rect, &mut |ui_region| {
            ui_region.scroll_area("inspector-cards", &mut |ui_inner| {
                let mut state_guard = match state_arc.lock() {
                    Ok(s) => s,
                    Err(_) => return,
                };
                let panel_rect_inner = ui_inner.panel_rect();
                let card_x = panel_rect_inner[0];
                let card_w = panel_rect_inner[2];
                let column = Column::new(card_x, card_w);

                let mut edits: Vec<PropertyEdit> = Vec::new();
                let prefab = inspected.prefab.as_ref();
                let names = scene_names(&state_guard.scene_roots);
                if let Some(prefab) = prefab {
                    render_instance_band(
                        ui_inner,
                        entity,
                        prefab,
                        card_x,
                        card_w,
                        &theme,
                        &mut state_guard,
                    );
                }

                for cj in inspected.components_json.iter() {
                    if !is_author_facing(&cj.type_name) {
                        continue;
                    }
                    render_component_card(
                        &mut Painter {
                            ui: &mut *ui_inner,
                            theme: &theme,
                        },
                        column,
                        entity,
                        prefab,
                        cj,
                        &mut state_guard,
                        &mut edits,
                    );
                }

                render_declared_cards(
                    &mut Painter {
                        ui: &mut *ui_inner,
                        theme: &theme,
                    },
                    &inspected,
                    &names,
                    column,
                    &mut state_guard,
                    &mut edits,
                );

                // What the prefab gives the entity and the instance took off:
                // a dim line each, with the way back.
                if let Some(prefab) = prefab {
                    let shown = |name: &&String| {
                        is_author_facing(name)
                            || prefab
                                .prefab_declared
                                .iter()
                                .any(|(known, _)| known == *name)
                    };
                    for type_name in prefab.removed.iter().filter(shown) {
                        edits.extend(render_removed_component(
                            &mut Painter {
                                ui: &mut *ui_inner,
                                theme: &theme,
                            },
                            column,
                            entity,
                            prefab,
                            type_name,
                        ));
                    }
                }

                ui_inner.spacing(8.0);
                render_add_component(ui_inner, entity, &inspected, &mut state_guard);

                for e in edits.drain(..) {
                    state_guard.push_edit(e);
                }
            });
        });
    }
}

/// Renders the card of the Rust component `cj` of `entity` in `column`, gathering its edits.
///
/// `prefab` is how the entity's instance stands against its prefab, if it is one's.
fn render_component_card(
    p: &mut Painter<'_>,
    column: Column,
    entity: EntityId,
    prefab: Option<&InspectedPrefab>,
    cj: &ComponentJson,
    state: &mut EditorState,
    edits: &mut Vec<PropertyEdit>,
) {
    let theme = p.theme;
    let title = cj.type_name.clone();
    let mut value = cj.value.clone();
    let icon = icon_for_domain_tag(cj.domain);
    let mut changed = false;
    let overridden: Vec<Vec<String>> = prefab
        .map(|prefab| prefab.fields_of(&cj.type_name).to_vec())
        .unwrap_or_default();
    let prefab_value = prefab.and_then(|prefab| prefab_value_of(prefab, &title));
    let added = prefab.is_some_and(|prefab| {
        prefab
            .components
            .iter()
            .any(|component| component.type_name == title && component.added)
    });
    let card_prefab = prefab.map(|prefab| CardPrefab {
        overrides: overridden.len(),
        added,
        can_apply: !prefab.read_only,
    });
    // The component's own problems on this entity: each
    // shown under its field.
    let field_problems: Vec<_> = state
        .data_problems
        .iter()
        .filter(|problem| {
            problem.module.is_none()
                && problem.entity == Some(entity)
                && problem.component.as_deref() == Some(cj.type_name.as_str())
        })
        .cloned()
        .collect();
    // Where the component holds asset references, each drawn as a slot
    // naming and offering the browser's assets as they stand this frame.
    let asset_paths = inventory::iter::<khora_sdk::ComponentRegistration>
        .into_iter()
        .find(|registration| registration.type_name == cj.type_name)
        .map_or(&[][..], |registration| {
            (registration.traced)().asset_paths.as_slice()
        });
    let assets = if asset_paths.is_empty() {
        Vec::new()
    } else {
        state.asset_entries.clone()
    };
    let memory = RefCell::new(SlotMemory {
        query: std::mem::take(&mut state.asset_picker_query),
        reveal: None,
    });
    let slots = AssetSlots {
        paths: asset_paths,
        cx: SlotContext {
            theme,
            id: format!("component.{}.{}", entity.index, cj.type_name),
            tooltip: None,
            assets: &assets,
            asset_epoch: state.asset_epoch,
            memory: Some(&memory),
        },
    };
    let mut marks = Marks::new(&overridden)
        .read_only(prefab.is_some_and(|prefab| prefab.read_only))
        .with_problems(&field_problems)
        .with_asset_slots(&slots);
    let action = render_card(
        p,
        column,
        CardHead {
            entity,
            title: &title,
            icon,
            category: category_for(cj.domain),
            // `is_author_facing` already filtered.
            removable: true,
            prefab: card_prefab,
        },
        state,
        &mut |ui_b| {
            // Tag has a custom chip renderer — the generic JSON
            // walker would render it as `[0] = "alpha", …` rows.
            if cj.type_name == "Tag" {
                changed = render_tag_chips(ui_b, entity, &mut value);
            } else {
                changed = render_value_marked(ui_b, &mut value, theme, &mut marks);
            }
        },
    );
    let memory = std::mem::take(&mut *memory.borrow_mut());
    state.asset_picker_query = memory.query;
    if let Some(path) = memory.reveal {
        state.push_request(EditorRequest::RevealAsset { path });
    }
    if changed {
        edits.push(PropertyEdit::SetComponentJson {
            entity,
            type_name: cj.type_name.clone(),
            value,
        });
    }
    match action {
        Some(CardAction::Remove) => edits.push(PropertyEdit::RemoveComponent {
            entity,
            type_name: title.clone(),
        }),
        // Added by the instance: reverting takes it off.
        // Otherwise the prefab's value comes back whole.
        Some(CardAction::Revert) => match prefab_value {
            Some(value) if !added => edits.push(PropertyEdit::SetComponentJson {
                entity,
                type_name: title.clone(),
                value: value.clone(),
            }),
            _ => edits.push(PropertyEdit::RemoveComponent {
                entity,
                type_name: title.clone(),
            }),
        },
        Some(CardAction::Apply) => {
            state.push_request(EditorRequest::ApplyToPrefab {
                entity,
                scope: PrefabApplyScope::Component {
                    type_name: title.clone(),
                },
            });
        }
        None => {}
    }
    for action in marks.actions.drain(..) {
        match action {
            FieldAction::Revert(path) => {
                if let Some(prefab_value) = prefab_value {
                    edits.push(PropertyEdit::SetComponentJson {
                        entity,
                        type_name: title.clone(),
                        value: reverted(&cj.value, prefab_value, &path),
                    });
                }
            }
            FieldAction::Apply(path) => {
                state.push_request(EditorRequest::ApplyToPrefab {
                    entity,
                    scope: PrefabApplyScope::Field {
                        type_name: title.clone(),
                        path,
                    },
                });
            }
        }
    }
}

/// Returns the prefab's value of the component `type_name`.
fn prefab_value_of<'a>(
    prefab: &'a InspectedPrefab,
    type_name: &str,
) -> Option<&'a serde_json::Value> {
    prefab
        .prefab_json
        .iter()
        .find(|(name, _)| name == type_name)
        .map(|(_, value)| value)
}

/// Renders a component the prefab gives and the instance removed, as a dim
/// line with Restore; returns the edits a Restore asks for.
///
/// One edit for a Rust component; the addition and each field for a declared
/// one.
fn render_removed_component(
    p: &mut Painter<'_>,
    column: Column,
    entity: EntityId,
    prefab: &InspectedPrefab,
    type_name: &str,
) -> Vec<PropertyEdit> {
    const ROW_H: f32 = 28.0;

    let (ui, theme) = (&mut *p.ui, p.theme);
    let Column { x, w: width } = column;
    let y = ui.cursor_pos()[1];
    let size = theme.font_size_body;
    let text_y = y + (ROW_H - size) * 0.5 - 1.0;
    icon(
        ui,
        [x + 12.0, y + (ROW_H - 12.0) * 0.5],
        Icon::Prefab,
        12.0,
        theme.text_disabled,
    );
    text(ui, [x + 32.0, text_y], type_name, size, theme.text_disabled);
    let name_w = ui.measure_text(type_name, size, FontFamilyHint::Proportional)[0];
    let note_size = theme.font_size_caption - 1.5;
    ui.paint_text_styled(
        [x + 40.0 + name_w, y + (ROW_H - note_size) * 0.5 - 1.0],
        "removed",
        note_size,
        theme.primary,
        FontFamilyHint::Monospace,
        khora_sdk::editor_ui::TextAlign::Left,
    );

    let label = "Restore";
    let w = ui.measure_text(label, theme.font_size_caption, FontFamilyHint::Proportional)[0] + 14.0;
    let rect = [x + width - 10.0 - w, y + 4.0, w, ROW_H - 8.0];
    let hit = ui.interact_rect(&format!("restore-{}-{type_name}", entity.index), rect);
    if hit.hovered {
        widgets::fill(ui, rect, tint(theme.primary, 0.14), theme.radius_sm);
    }
    text(
        ui,
        [
            rect[0] + 7.0,
            y + (ROW_H - theme.font_size_caption) * 0.5 - 1.0,
        ],
        label,
        theme.font_size_caption,
        if hit.hovered {
            theme.text
        } else {
            theme.text_dim
        },
    );
    ui.spacing(ROW_H);
    let end_y = ui.cursor_pos()[1];
    ui.paint_line([x, end_y], [x + width, end_y], theme.separator, 1.0);
    ui.spacing(6.0);

    if !hit.clicked {
        return Vec::new();
    }
    match prefab_value_of(prefab, type_name) {
        Some(value) => vec![PropertyEdit::InsertComponentJson {
            entity,
            type_name: type_name.to_owned(),
            value: value.clone(),
        }],
        None => restored(entity, type_name, prefab),
    }
}
