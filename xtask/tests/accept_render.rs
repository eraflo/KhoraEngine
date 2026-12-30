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

//! What `cargo xtask accept-render` does to the images of a repository.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use xtask::accept_render::accept;

/// What every PNG file starts with.
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// The number of the next repository made by this process.
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A throwaway repository root, removed when dropped.
struct Repository(PathBuf);

impl Repository {
    /// Makes a repository without images.
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "khora-xtask-accept-render-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let repository = Self(root);
        let references = repository.reference("any");
        std::fs::create_dir_all(references.parent().expect("a folder"))
            .expect("a temporary folder");
        repository
    }

    /// Returns where the last image drawn of `scene` is.
    fn drawn(&self, scene: &str) -> PathBuf {
        self.0.join("target/render").join(scene).join("got.png")
    }

    /// Returns where the reference of `scene` is.
    fn reference(&self, scene: &str) -> PathBuf {
        let folder = self.0.join("crates/khora-sdk/tests/it/reference_images");
        folder.join(format!("{scene}.png"))
    }

    /// Returns every file of the repository with what it holds.
    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut folders = vec![self.0.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("the folder reads") {
                let path = entry.expect("the folder reads").path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let bytes = std::fs::read(&path).expect("the file reads");
                    files.insert(path, bytes);
                }
            }
        }
        files
    }

    /// Accepts `scene`, checks that it fails and touches no file, and returns the error's text.
    fn refusal(&self, scene: &str) -> String {
        let before = self.files();
        let Err(error) = accept(&self.0, scene) else {
            panic!("{scene:?} was accepted");
        };
        assert!(self.files() == before, "{scene:?} touched a file");
        format!("{error:#}")
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes the file `path`, and its folder when needed.
fn write(path: &Path, bytes: &[u8]) {
    let folder = path.parent().expect("a file is in a folder");
    std::fs::create_dir_all(folder).expect("the folder is made");
    std::fs::write(path, bytes).expect("the file is written");
}

/// Returns a PNG file's signature followed by `rest`.
fn png(rest: &[u8]) -> Vec<u8> {
    [PNG_SIGNATURE, rest].concat()
}

#[test]
fn the_last_image_drawn_becomes_the_reference_byte_for_byte() {
    let repository = Repository::new();
    let image = png(b"\0\r\n\n\xff\x1a lit");
    write(&repository.drawn("lit_shapes"), &image);
    let mut files = repository.files();

    let path = accept(&repository.0, "lit_shapes").expect("the image is accepted");

    assert_eq!(path, repository.reference("lit_shapes"));
    files.insert(path, image);
    assert_eq!(repository.files(), files);
}

#[test]
fn an_accepted_image_replaces_the_former_reference_of_its_scene_alone() {
    let repository = Repository::new();
    let image = png(b"short");
    write(&repository.drawn("lit_shapes"), &image);
    write(&repository.drawn("shadows"), &png(b"shadows drawn"));
    write(&repository.reference("lit_shapes"), &png(&[7; 5000]));
    write(&repository.reference("shadows"), &png(b"shadows"));
    let mut files = repository.files();

    let path = accept(&repository.0, "lit_shapes").expect("the image is accepted");

    files.insert(path, image);
    assert_eq!(repository.files(), files);
}

#[test]
fn a_name_of_lower_case_letters_digits_and_underscores_is_accepted() {
    let repository = Repository::new();
    for scene in ["a", "az", "lit_shapes_2", "09", "_"] {
        write(&repository.drawn(scene), &png(scene.as_bytes()));
        let path = accept(&repository.0, scene).expect("the image is accepted");
        assert_eq!(path, repository.reference(scene));
        let reference = std::fs::read(path).expect("the reference reads");
        assert_eq!(reference, png(scene.as_bytes()));
    }
}

#[test]
fn a_scene_never_drawn_is_refused_by_name_and_its_reference_is_kept() {
    let repository = Repository::new();
    let message = repository.refusal("lit_shapes");
    assert!(message.contains("lit_shapes"), "{message}");

    write(&repository.reference("lit_shapes"), &png(b"former"));
    write(&repository.drawn("shadows"), &png(b"another scene"));
    write(
        &repository.drawn("lit_shapes").with_file_name("compare.png"),
        &png(b"no got.png beside"),
    );
    let message = repository.refusal("lit_shapes");
    assert!(message.contains("lit_shapes"), "{message}");
}

/// Each name leads to an image that could be copied, so that only the name is to blame.
#[test]
fn any_other_name_is_refused_even_where_it_leads_to_an_image() {
    for scene in [
        "",
        ".",
        "..",
        "../x",
        "a/b",
        "a\\b",
        "/",
        "A",
        "lit_Shapes",
        "lit-shapes",
        "lit shapes",
        "lit_shapes.png",
        "é",
        "٣",
    ] {
        let repository = Repository::new();
        if scene != "/" {
            write(&repository.drawn(scene), &png(b"reachable"));
        }
        repository.refusal(scene);
    }
}

#[test]
fn a_name_no_folder_can_have_everywhere_is_refused() {
    let repository = Repository::new();
    write(&repository.drawn("lit_shapes"), &png(b"lit"));
    for scene in [
        "lit_shapes\n",
        "lit_shapes ",
        "lit_shapes\0",
        "C:lit_shapes",
        "*",
    ] {
        repository.refusal(scene);
    }
}

#[test]
fn a_file_that_does_not_start_as_a_png_is_refused_and_the_reference_is_kept() {
    let whole = png(b"lit");
    let not_png: [&[u8]; 6] = [
        b"",
        b"not an image, and longer than a signature",
        &whole[..4],
        &whole[..7],
        &whole[1..],
        b"\x89PNG\n\x1a\nits line ends were rewritten",
    ];
    for bytes in not_png {
        let repository = Repository::new();
        write(&repository.drawn("lit_shapes"), bytes);
        repository.refusal("lit_shapes");
        write(&repository.reference("lit_shapes"), &png(b"former"));
        repository.refusal("lit_shapes");
    }
}
