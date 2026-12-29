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
//! **A save goes to the file of the scene the world holds**, on every frame around the one a
//! scene lands on: no scene is written over another's file.

use std::sync::Arc;

use khora_sdk::editor_ui::{EditorRequest, MenuAction, Transport};
use khora_sdk::trust::{ProjectTrust, ProjectTrustState};
use khora_sdk::DEFAULT_SCENE_REL_PATH;

use super::app_frames::{Editor, ProjectOnDisk};
use crate::tests::editor_frames::{is_restoring, names, EditorFrames};
use crate::tests::project_index::IndexingEngine;
use crate::tests::scene_loads::SETTLE_FRAMES;

const FORMER: &str = "scenes/former.kscene";
const NEXT: &str = "scenes/next.kscene";
const LAST: &str = "scenes/last.kscene";

/// The frames in which a save is tried, past the one the scene lands on.
const AROUND_THE_LANDING: usize = 5;

/// Returns an editor of `project`, "Former" open in it.
fn editing_the_former(project: &ProjectOnDisk) -> Editor {
    for (rel, name) in [(FORMER, "Former"), (NEXT, "Next"), (LAST, "Last")] {
        project.write_scene(rel, name);
    }
    let mut editor = Editor::new();
    editor.app.project_vfs = Some(project.open());
    open(&editor, project, FORMER);
    settle(&mut editor);
    assert_eq!(names(&editor.world), ["Former"], "premise");
    editor
}

/// Asks to open the scene of `project` at `rel`, as the asset browser does.
fn open(editor: &Editor, project: &ProjectOnDisk, rel: &str) {
    let path = project.path(rel).to_string_lossy().into_owned();
    editor.ask(EditorRequest::OpenScene { path });
}

fn save(editor: &Editor) {
    editor.ask(EditorRequest::Menu(MenuAction::Save));
}

fn settle(editor: &mut Editor) {
    for _ in 0..SETTLE_FRAMES {
        editor.frame();
    }
}

/// Asserts each scene file of `project` holds its own scene.
fn assert_each_file_holds_its_own(project: &ProjectOnDisk, case: &str) {
    for (rel, name) in [(FORMER, "Former"), (NEXT, "Next"), (LAST, "Last")] {
        assert_eq!(project.names_in(rel), [name], "{rel}, {case}");
    }
}

/// **A save on the frame a scene lands goes to that scene's file**, opened while editing or
/// while playing, as on the frames before and after.
#[test]
fn a_save_on_the_frame_a_scene_lands_goes_to_its_file() {
    for playing in [false, true] {
        for frames in 0..AROUND_THE_LANDING {
            let case = format!("playing: {playing}, saved {frames} frame(s) after the open");
            let project = ProjectOnDisk::new("save-on-landing");
            let mut editor = editing_the_former(&project);
            if playing {
                editor.press(Transport::Play);
            }
            open(&editor, &project, NEXT);
            for _ in 0..frames {
                editor.frame();
            }

            save(&editor);
            settle(&mut editor);

            assert_eq!(names(&editor.world), ["Next"], "{case}");
            assert_each_file_holds_its_own(&project, &case);
        }
    }
}

/// **Of two scenes landing at once, the last opened is the one saved**, to its own file.
#[test]
fn a_save_as_two_scenes_land_goes_to_the_file_of_the_last() {
    for frames in 0..AROUND_THE_LANDING {
        let case = format!("saved {frames} frame(s) after the opens");
        let project = ProjectOnDisk::new("save-on-two-landings");
        let mut editor = editing_the_former(&project);
        open(&editor, &project, NEXT);
        open(&editor, &project, LAST);
        for _ in 0..frames {
            editor.frame();
        }

        save(&editor);
        settle(&mut editor);

        assert_eq!(names(&editor.world), ["Last"], "{case}");
        let saved_to = editor.state().current_scene_path.clone();
        assert_eq!(saved_to.expect("a file").key(), LAST, "{case}");
        assert_each_file_holds_its_own(&project, &case);
    }
}

/// Returns an editor whose engine opens projects too, and what indexes them.
fn over_an_index() -> (Editor, IndexingEngine) {
    let mut index = IndexingEngine::new();
    let runtime = std::mem::take(&mut index.runtime);
    let mut editor = Editor::over(EditorFrames::over(runtime));
    let trust = Arc::new(ProjectTrustState::new(ProjectTrust::Trusted));
    editor.engine.runtime.resources.insert(trust);
    editor.app.shared_assets = Arc::clone(&index.shared);
    (editor, index)
}

/// One frame of `editor`, what it filed with the index built and landed behind it.
fn frame_with_index(editor: &mut Editor, index: &mut IndexingEngine) {
    editor.frame();
    std::mem::swap(&mut index.runtime, &mut editor.engine.runtime);
    index.frame();
    std::mem::swap(&mut index.runtime, &mut editor.engine.runtime);
}

/// **A save never crosses from one project to the next**: asked on any frame of an open,
/// played scene or not, it writes no scene of one into the other's file.
#[test]
fn a_save_as_a_project_opens_writes_no_scene_over_another() {
    for playing in [false, true] {
        for frames in 0..2 * AROUND_THE_LANDING {
            let case = format!("playing: {playing}, saved {frames} frame(s) after the open");
            let [former, next] = ["Former", "Next"].map(|name| {
                let project = ProjectOnDisk::new(&format!("save-as-a-project-opens-{name}"));
                project.write_scene(DEFAULT_SCENE_REL_PATH, name);
                project
            });
            let (mut editor, mut index) = over_an_index();
            let store = editor.app.trust_store.clone().expect("the test's store");
            for project in [&former, &next] {
                store.decide(&project.root, ProjectTrust::Trusted);
            }
            editor.app.picked_project = Some(former.root.clone());
            for _ in 0..SETTLE_FRAMES {
                frame_with_index(&mut editor, &mut index);
            }
            assert_eq!(names(&editor.world), ["Former"], "premise, {case}");
            if playing {
                editor.ask(EditorRequest::Transport(Transport::Play));
                frame_with_index(&mut editor, &mut index);
            }

            editor.app.picked_project = Some(next.root.clone());
            for _ in 0..frames {
                frame_with_index(&mut editor, &mut index);
            }
            // With no scene of its own, a save would ask where.
            let has_a_file = editor.state().current_scene_path.is_some();
            if has_a_file && editor.app.opening.is_none() {
                save(&editor);
            }
            for _ in 0..SETTLE_FRAMES {
                frame_with_index(&mut editor, &mut index);
            }

            assert_eq!(names(&editor.world), ["Next"], "{case}");
            assert!(!is_restoring(&editor.app.editor_state), "{case}");
            assert_eq!(
                former.names_in(DEFAULT_SCENE_REL_PATH),
                ["Former"],
                "{case}"
            );
            assert_eq!(next.names_in(DEFAULT_SCENE_REL_PATH), ["Next"], "{case}");
        }
    }
}
