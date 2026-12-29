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

//! **A save asked while playing writes the scene Play found**: what the game changed, and
//! what was typed over it, is of the play, and never reaches the file.

use khora_sdk::editor_ui::{EditorRequest, MenuAction, Transport};
use khora_sdk::prelude::ecs::*;

use super::app_frames::{Editor, ProjectOnDisk};
use crate::tests::editor_frames::names;
use crate::tests::scene_loads::SETTLE_FRAMES;

const LEVEL: &str = "scenes/level.kscene";

fn settle(editor: &mut Editor) {
    for _ in 0..SETTLE_FRAMES {
        editor.frame();
    }
}

fn save(editor: &mut Editor) {
    editor.ask(EditorRequest::Menu(MenuAction::Save));
    editor.frame();
}

/// Returns an editor of `project`, its level open and edited since: "Level", called "Edited".
fn editing_the_level(project: &ProjectOnDisk) -> Editor {
    project.write_scene(LEVEL, "Level");
    let mut editor = Editor::new();
    editor.app.project_vfs = Some(project.open());
    let path = project.path(LEVEL).to_string_lossy().into_owned();
    editor.ask(EditorRequest::OpenScene { path });
    settle(&mut editor);
    assert_eq!(names(&editor.world), ["Level"], "premise");
    editor.root = editor.world.iter_entities().next().expect("the level");
    editor.type_name("Edited");
    editor.frame();
    editor
}

/// Plays as a game does: one entity made, the level's own renamed or destroyed.
fn play_on(editor: &mut Editor, destroys: bool) {
    let root = editor.root;
    editor
        .world
        .spawn((Transform::identity(), Name::new("Made in play")));
    if destroys {
        assert!(editor.world.despawn(root));
    } else {
        editor.type_name("Played");
    }
    editor.frame();
}

/// Playing or paused, under a checkpoint of the game's own or not: the file holds the scene
/// as it was edited, and the play goes on.
#[test]
fn a_save_while_playing_writes_the_scene_play_found() {
    for (destroys, paused, laid) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, false, true),
    ] {
        let case = format!("destroys: {destroys}, paused: {paused}, laid over: {laid}");
        let project = ProjectOnDisk::new("save-while-playing");
        let mut editor = editing_the_level(&project);
        editor.press(Transport::Play);
        play_on(&mut editor, destroys);
        if laid {
            editor.world.lay_checkpoint().expect("room");
        }
        if paused {
            editor.press(Transport::Pause);
        }
        let played = names(&editor.world);

        save(&mut editor);

        assert_eq!(project.names_in(LEVEL), ["Edited"], "{case}");
        assert_eq!(names(&editor.world), played, "{case}: the play goes on");
    }
}

/// **Saved while playing or once stopped, it is the same file**, byte for byte.
#[test]
fn a_save_while_playing_is_the_save_made_once_stopped() {
    let project = ProjectOnDisk::new("save-while-playing-bytes");
    let mut editor = editing_the_level(&project);
    let saved = |editor: &mut Editor| {
        save(editor);
        std::fs::read(project.path(LEVEL)).expect("the level reads")
    };
    editor.press(Transport::Play);
    play_on(&mut editor, false);
    let while_playing = saved(&mut editor);

    editor.press(Transport::Stop);
    settle(&mut editor);
    assert_eq!(names(&editor.world), ["Edited"], "premise");

    assert_eq!(saved(&mut editor), while_playing);
}
