// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! Editor input dispatch: keyboard shortcuts and camera navigation.
//!
//! Routes each frame's `InputEvent`s to the editor camera, the gizmo, the
//! command palette and the workspace shortcuts.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{EditorRequest, MenuAction};
use khora_sdk::khora_core::math::Ray;
use khora_sdk::khora_data::AssetStore;
use khora_sdk::prelude::ecs::EntityId;
use khora_sdk::prelude::*;
use khora_sdk::KeyCode;
use khora_sdk::{EditorMode, EditorState, GizmoMode, PlayMode};

use crate::camera::EditorCamera;
use crate::gizmo::{pick_handle, GizmoDrag, GizmoTransform};
use crate::{gizmo, ops};

/// State of modifier keys + button drags that has to outlive a single
/// frame. Lives on `EditorApp` and is mutated through this module.
#[derive(Default)]
pub struct InputState {
    pub middle_down: bool,
    pub right_down: bool,
    pub shift_held: bool,
    pub ctrl_held: bool,
    pub prev_cursor: Option<(f32, f32)>,
    /// Last cursor position in physical pixels, to place a `MouseInput`,
    /// which carries none, inside or outside the viewport.
    pub last_cursor_pos: Option<(f32, f32)>,
    /// The gizmo handle currently being dragged, if any.
    pub gizmo_drag: Option<GizmoDrag>,
    /// Transforms the selection had when that drag began.
    ///
    /// A drag resolves against these, not the live values, so a long gesture cannot drift.
    pub gizmo_starts: Vec<(EntityId, GizmoTransform)>,
}

impl InputState {
    /// Drops every held button and modifier.
    ///
    /// Called when the window loses focus: a release made while another
    /// application is in front never arrives. A stuck middle button orbits on
    /// plain motion; a stuck `ctrl_held` silently disables the gizmo shortcuts.
    pub(crate) fn release_all(&mut self) {
        self.middle_down = false;
        self.right_down = false;
        self.shift_held = false;
        self.ctrl_held = false;
        self.prev_cursor = None;
        self.end_gizmo_drag();
    }

    /// Drops any manipulation in progress, leaving the entities where the last
    /// resolved delta put them.
    fn end_gizmo_drag(&mut self) {
        self.gizmo_drag = None;
        self.gizmo_starts.clear();
    }
}

/// Returns the cursor ray for a screen position, or `None` when the viewport
/// has not been laid out yet.
fn cursor_ray(
    camera: &Arc<Mutex<EditorCamera>>,
    cursor: Option<(f32, f32)>,
    viewport: Option<[f32; 4]>,
) -> Option<Ray> {
    let (cx, cy) = cursor?;
    let [rx, ry, rw, rh] = viewport?;
    let camera = camera.lock().ok()?;
    Some(camera.screen_to_ray(cx - rx, cy - ry, rw, rh))
}

/// Drives the editor camera and the global shortcuts from the frame's input events.
///
/// Takes the world for `Delete`, and the engine's asset store for the bounds
/// of the mesh a click picks.
pub(crate) fn process_events(
    state: &mut InputState,
    inputs: &[InputEvent],
    world: &mut khora_sdk::GameWorld,
    assets: &AssetStore,
    editor_state: &Arc<Mutex<EditorState>>,
    camera: &Arc<Mutex<EditorCamera>>,
) {
    let (viewport_rect, play_mode) = editor_state
        .lock()
        .ok()
        .map(|s| (s.viewport_screen_rect, s.play_mode))
        .unwrap_or((None, PlayMode::Editing));
    // Only Editing navigates the editor camera: in Play and Paused the scene's
    // camera renders, and moving the editor's would blur the two modes.
    let editor_cam_navigable = play_mode == PlayMode::Editing;

    for input in inputs {
        match input {
            // Losing focus swallows every release: let go of whatever is held
            // here, or it stays held until pressed and released again.
            InputEvent::FocusLost => state.release_all(),
            InputEvent::MouseButtonPressed { button } => {
                // Arm camera navigation only when the press starts in the
                // viewport: a drag begun over the inspector, or over a card
                // drawn on the viewport, never grabs it.
                if on_the_scene(state, editor_state) {
                    match button {
                        MouseButton::Middle => state.middle_down = true,
                        MouseButton::Right => state.right_down = true,
                        MouseButton::Left => {
                            press_left(state, world, assets, editor_state, camera, viewport_rect)
                        }
                        _ => {}
                    }
                }
            }
            InputEvent::MouseButtonReleased { button } => match button {
                MouseButton::Middle => {
                    state.middle_down = false;
                    state.prev_cursor = None;
                }
                MouseButton::Right => {
                    state.right_down = false;
                    state.prev_cursor = None;
                }
                MouseButton::Left => state.end_gizmo_drag(),
                _ => {}
            },
            InputEvent::KeyPressed { key_code } => {
                press_key(state, *key_code, world, editor_state);
            }
            InputEvent::KeyReleased { key_code } => {
                if matches!(key_code, KeyCode::ShiftLeft | KeyCode::ShiftRight) {
                    state.shift_held = false;
                }
                if matches!(key_code, KeyCode::ControlLeft | KeyCode::ControlRight) {
                    state.ctrl_held = false;
                }
            }
            InputEvent::MouseMoved { x, y } => move_mouse(
                state,
                (*x, *y),
                world,
                camera,
                viewport_rect,
                editor_cam_navigable,
            ),
            InputEvent::MouseWheelScrolled { delta_y, .. } => {
                if editor_cam_navigable && on_the_scene(state, editor_state) {
                    if let Ok(mut cam) = camera.lock() {
                        cam.zoom(*delta_y);
                    }
                }
            }
        }
    }
}

/// Tells whether a screen position falls inside the laid-out viewport, whatever is drawn over it.
fn in_viewport(viewport: Option<[f32; 4]>, x: f32, y: f32) -> bool {
    viewport
        .map(|[rx, ry, rw, rh]| x >= rx && x < rx + rw && y >= ry && y < ry + rh)
        .unwrap_or(false)
}

/// Tells whether the cursor is on the scene the viewport shows, on nothing drawn over it.
fn on_the_scene(state: &InputState, editor_state: &Arc<Mutex<EditorState>>) -> bool {
    let shown = editor_state.lock();
    let mut at = state.last_cursor_pos.into_iter();
    shown.is_ok_and(|shown| at.any(|(x, y)| shown.viewport_takes(x, y)))
}

/// Grabs the gizmo handle under the cursor, or picks the entity there.
fn press_left(
    state: &mut InputState,
    world: &mut khora_sdk::GameWorld,
    assets: &AssetStore,
    editor_state: &Arc<Mutex<EditorState>>,
    camera: &Arc<Mutex<EditorCamera>>,
    viewport_rect: Option<[f32; 4]>,
) {
    let ray = cursor_ray(camera, state.last_cursor_pos, viewport_rect);
    let view = viewport_rect
        .and_then(|[_, _, rw, rh]| camera.lock().ok().map(|cam| cam.view_info(rw, rh)));
    let (Some(ray), Some(view)) = (ray, view) else {
        return;
    };

    // A handle under the cursor wins over whatever is behind it: the
    // manipulator sits on top of its own object, so picking first would make
    // it impossible to grab.
    let grabbed = editor_state.lock().ok().and_then(|s| {
        let frame = gizmo::selection_frame(world, &s, &view)?;
        let axis = pick_handle(s.gizmo_mode, frame.pivot, &frame.basis, frame.size, &ray)?;
        let drag = GizmoDrag::begin(
            s.gizmo_mode,
            axis,
            frame.pivot,
            &frame.basis,
            frame.size,
            &ray,
        )?;
        Some((drag, gizmo::capture_starts(world, &s)))
    });

    if let Some((drag, starts)) = grabbed {
        state.gizmo_drag = Some(drag);
        state.gizmo_starts = starts;
    } else if let Ok(mut s) = editor_state.lock() {
        match crate::picking::pick_entity(world, assets, &ray) {
            // Ctrl extends the selection, the same modifier the hierarchy uses.
            Some(entity) if state.ctrl_held => s.toggle_select(entity),
            Some(entity) => s.select(entity),
            // Clicking empty space deselects — otherwise there is no way to
            // let go of a selection in the viewport.
            None if !state.ctrl_held => {
                s.clear_selection();
                s.inspected = None;
            }
            None => {}
        }
    }
}

/// Applies a key press: the held modifiers, the gizmo tools and the editor shortcuts.
fn press_key(
    state: &mut InputState,
    key_code: KeyCode,
    world: &mut khora_sdk::GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
) {
    if matches!(key_code, KeyCode::ShiftLeft | KeyCode::ShiftRight) {
        state.shift_held = true;
    }
    if matches!(key_code, KeyCode::ControlLeft | KeyCode::ControlRight) {
        state.ctrl_held = true;
    }

    if !state.ctrl_held {
        let tool = match key_code {
            KeyCode::KeyQ => Some(GizmoMode::Select),
            KeyCode::KeyW => Some(GizmoMode::Move),
            KeyCode::KeyE => Some(GizmoMode::Rotate),
            KeyCode::KeyR => Some(GizmoMode::Scale),
            _ => None,
        };
        if let Some(tool) = tool {
            // A drag belongs to the tool it started with — its grabbed
            // parameter means nothing under another one.
            state.end_gizmo_drag();
            if let Ok(mut s) = editor_state.lock() {
                s.gizmo_mode = tool;
            }
        }
    }

    if key_code == KeyCode::Delete {
        if let Ok(mut s) = editor_state.lock() {
            ops::delete_selection(world, &mut s);
        }
    }

    if key_code == KeyCode::KeyK && state.ctrl_held {
        if let Ok(mut s) = editor_state.lock() {
            s.command_palette_open = !s.command_palette_open;
        }
    }

    // Ctrl+S — the shortcut every editor has, and the one whose absence
    // people discover by losing work.
    if key_code == KeyCode::KeyS && state.ctrl_held {
        if let Ok(mut s) = editor_state.lock() {
            s.push_request(EditorRequest::Menu(MenuAction::Save));
        }
    }

    // Ctrl+1 / Ctrl+2 — workspace switching, as the design doc specifies.
    // Plain digits stay free for future tool bindings.
    if state.ctrl_held {
        let mode = match key_code {
            KeyCode::Digit1 => Some(EditorMode::Scene),
            KeyCode::Digit2 => Some(EditorMode::ControlPlane),
            _ => None,
        };
        if let Some(mode) = mode {
            if let Ok(mut s) = editor_state.lock() {
                s.active_mode = mode;
            }
        }
    }

    // Escape retreats one level: closes the palette, else clears the
    // selection.
    if key_code == KeyCode::Escape {
        if let Ok(mut s) = editor_state.lock() {
            if s.command_palette_open {
                s.command_palette_open = false;
            } else if !s.selection.is_empty() {
                s.clear_selection();
                s.inspected = None;
            }
        }
    }

    // Ctrl+Z / Ctrl+Y stay unbound: nothing pushes onto `CommandHistory`,
    // and a shortcut that silently does nothing teaches that edits are
    // reversible when they are not.
}

/// Moves the dragged gizmo, or orbits and pans the editor camera.
fn move_mouse(
    state: &mut InputState,
    (x, y): (f32, f32),
    world: &mut khora_sdk::GameWorld,
    camera: &Arc<Mutex<EditorCamera>>,
    viewport_rect: Option<[f32; 4]>,
    editor_cam_navigable: bool,
) {
    // A manipulation in progress owns the pointer: the camera must not also
    // move, or the object being dragged slides out from under the cursor.
    if state.gizmo_drag.is_some() {
        if let Some(ray) = cursor_ray(camera, Some((x, y)), viewport_rect) {
            let delta = state.gizmo_drag.as_mut().and_then(|d| d.update(&ray));
            if let Some(delta) = delta {
                gizmo::apply_delta(world, delta, &state.gizmo_starts);
            }
        }
        state.prev_cursor = Some((x, y));
        return;
    }

    // A drag begun on the scene goes on over a card.
    if editor_cam_navigable && in_viewport(viewport_rect, x, y) {
        if let Some((px, py)) = state.prev_cursor {
            let dx = x - px;
            let dy = y - py;

            if let Ok(mut cam) = camera.lock() {
                // As in Blender, Unity, Unreal and Godot: middle orbits,
                // shift+middle pans.
                if state.middle_down && state.shift_held {
                    cam.pan(dx, dy);
                } else if state.middle_down || state.right_down {
                    cam.orbit(dx, dy);
                }
            }
        }
    }
    state.prev_cursor = Some((x, y));
}
