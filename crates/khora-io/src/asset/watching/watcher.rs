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

//! The file system watcher behind hot reload: one root's changes as [`AssetChangeEvent`]s.
//!
//! `notify` delivers the OS events on its own thread, into a bounded [`Channel`]
//! each subscriber reads without blocking.

use anyhow::{Context, Result};
use khora_core::asset::asset_key;
use khora_core::event::{CaughtUp, Channel, WhenFull};
use khora_core::sync::LockExt;
use notify::{recommended_watcher, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::asset::indexing::index_builder::should_skip_file;
use crate::asset::{AssetChangeEvent, AssetChangeKind, EventBudget};

/// How many changes are kept for readers that have not caught up.
///
/// A backstop against a subscriber that stops reading, not a tuning knob: a
/// project-wide reformat is hundreds.
const RETAINED: usize = 4096;

/// How many change events a watched root lets through a second.
pub(super) const EVENTS_PER_SECOND: u32 = 512;

/// A watch of the file changes under one assets root; dropping it stops the watch.
pub struct AssetWatcher {
    /// Watches while it lives. Its lock is never taken with the budget's held:
    /// watching waits for the thread the listener runs on, which takes that one.
    watcher: Mutex<RecommendedWatcher>,
    assets_root: PathBuf,
    /// What `notify` has reported, waiting to be read. Bounded, with no queue
    /// in front of it that could grow unread.
    changes: Channel<AssetChangeEvent>,
    /// The root as events name it.
    root: Arc<Path>,
    /// How many events the root lets through, and whether a change was lost:
    /// the rescan it calls for is delivered by a poll once the root is quiet.
    budget: Arc<Mutex<EventBudget>>,
}

impl AssetWatcher {
    /// Starts watching `assets_root` recursively, its changes read by [`Self::poll_for`].
    ///
    /// # Errors
    /// When `notify` cannot build a watcher or watch the path: it does not
    /// exist, or the OS denies the watch.
    pub fn new(assets_root: impl Into<PathBuf>) -> Result<Self> {
        Self::with_events_per_second(assets_root, EVENTS_PER_SECOND)
    }

    /// Starts watching as [`Self::new`] does, letting `events_per_second` changes through a second.
    ///
    /// Past it changes are dropped, and a rescan follows; at 0, a rescan is
    /// all a reader ever hears.
    ///
    /// # Errors
    /// As [`Self::new`].
    pub fn with_events_per_second(
        assets_root: impl Into<PathBuf>,
        events_per_second: u32,
    ) -> Result<Self> {
        let assets_root = assets_root.into();
        let changes = Channel::bounded(RETAINED, WhenFull::DropOldest);
        let budget = Arc::new(Mutex::new(EventBudget::new(events_per_second)));
        let mut listener = Listener::new(&assets_root, changes.clone(), Arc::clone(&budget));
        let root = Arc::clone(&listener.root);

        let mut watcher = recommended_watcher(move |reported| listener.hear(reported))
            .context("Failed to create filesystem watcher")?;
        watcher
            .watch(&assets_root, RecursiveMode::Recursive)
            .with_context(|| format!("Failed to watch {}", assets_root.display()))?;

        Ok(Self {
            watcher: Mutex::new(watcher),
            assets_root,
            changes,
            root,
            budget,
        })
    }

    /// Returns the watched assets root.
    pub fn assets_root(&self) -> &Path {
        &self.assets_root
    }

    /// Returns every change `subscriber` has not yet seen.
    ///
    /// Each subscriber reads the whole stream from its own position, so one
    /// reader never takes another's changes. A new name starts at the oldest
    /// retained change, so a system registered a frame late still hears it.
    ///
    /// A lost change becomes an [`AssetChangeKind::Rescan`] of the root: for
    /// every subscriber when the system or the budget lost it, for this one
    /// alone, ahead of its unread changes, when it polled too late to read it.
    pub fn poll_for(&self, subscriber: &'static str) -> Vec<AssetChangeEvent> {
        let rescan = self.budget.lock_recovered().take_rescan(Instant::now());
        if rescan {
            log::warn!(
                "Changes were lost under {}: everything under it is read again",
                self.assets_root.display()
            );
            self.watch_again();
            self.changes.send(self.rescan());
        }
        let CaughtUp { missed, mut unread } = self.changes.catch_up(subscriber);
        if missed > 0 {
            log::warn!(
                "{subscriber} read too late and missed {missed} changes under {}: it reads everything under it again",
                self.assets_root.display()
            );
            unread.insert(0, self.rescan());
        }
        unread
    }

    /// Watches the root again, before its rescan is sent: what follows is heard.
    ///
    /// Linux watches folder by folder, so a folder whose creation was lost has
    /// no watch yet. A root already watched whole stays watched throughout.
    fn watch_again(&self) {
        let watched =
            (self.watcher.lock_recovered()).watch(&self.assets_root, RecursiveMode::Recursive);
        if let Err(error) = watched {
            log::warn!(
                "{} cannot be watched again: {error}",
                self.assets_root.display()
            );
        }
    }

    /// Returns the event telling a reader to read the whole root again.
    fn rescan(&self) -> AssetChangeEvent {
        AssetChangeEvent {
            kind: AssetChangeKind::Rescan,
            root: Arc::clone(&self.root),
            rel_path: String::new(),
        }
    }

    /// Returns how many changes were dropped because a subscriber did not read them in time.
    pub fn dropped(&self) -> u64 {
        self.changes.dropped()
    }
}

/// What hears `notify` on its thread: sends the changes of one root, notes those lost.
struct Listener {
    /// The root as events name it.
    root: Arc<Path>,
    /// The root's real path, when it differs from its name.
    ///
    /// Some systems report a change under it (macOS gives `/private/var/…` for
    /// a watch on `/var/…`), and such a change is still under this root.
    resolved_root: Option<PathBuf>,
    sink: Channel<AssetChangeEvent>,
    budget: Arc<Mutex<EventBudget>>,
    /// The previous event and its file's stamp.
    ///
    /// One save fires several `Modified` in a row, the file unchanged between
    /// them: they collapse into one. Another save, however soon, leaves
    /// another stamp.
    last: Option<(AssetChangeEvent, Option<crate::fs::FileStamp>)>,
}

impl Listener {
    /// Returns a listener sending the changes under `root` that `budget` admits to `sink`.
    fn new(root: &Path, sink: Channel<AssetChangeEvent>, budget: Arc<Mutex<EventBudget>>) -> Self {
        Self {
            root: Arc::from(root),
            resolved_root: (root.canonicalize().ok()).filter(|resolved| resolved != root),
            sink,
            budget,
            last: None,
        }
    }

    /// Reads what `notify` reported; an error, or a call for a rescan, is a change lost.
    fn hear(&mut self, reported: notify::Result<notify::Event>) {
        let event = match reported {
            Ok(event) => event,
            Err(error) => {
                log::warn!("notify error: {error}");
                self.budget.lock_recovered().lose(Instant::now());
                return;
            }
        };
        if event.need_rescan() {
            self.budget.lock_recovered().lose(Instant::now());
        }
        for path in &event.paths {
            let Some(change) =
                translate_event(&event.kind, path, &self.root, self.resolved_root.as_deref())
            else {
                continue;
            };
            let stamp = crate::fs::FileStamp::of(path);
            let echo = (self.last.as_ref())
                .filter(|(_, before)| stamp.is_some() && *before == stamp)
                .map(|(previous, _)| previous);
            if is_immediate_repeat(echo, &change) {
                continue;
            }
            self.last = Some((change.clone(), stamp));
            let admitted = self.budget.lock_recovered().admit(Instant::now());
            if admitted {
                self.sink.send(change);
            }
        }
    }
}

/// Returns whether `next` says nothing the event just before it did not.
///
/// Only `Modified` collapses: one save fires several in a row. Two `Created`
/// or `Removed` in a row are two facts a consumer reindexes on.
fn is_immediate_repeat(previous: Option<&AssetChangeEvent>, next: &AssetChangeEvent) -> bool {
    previous.is_some_and(|previous| {
        previous.kind == AssetChangeKind::Modified
            && next.kind == AssetChangeKind::Modified
            && previous.rel_path == next.rel_path
    })
}

/// Returns the change a `notify` event says of the absolute path `abs`, if any.
///
/// `None` for an access or other uninteresting kind, a skipped scratch file, or
/// a path under neither the root's name nor its resolved path.
fn translate_event(
    kind: &notify::EventKind,
    abs: &Path,
    assets_root: &Arc<Path>,
    resolved_root: Option<&Path>,
) -> Option<AssetChangeEvent> {
    use notify::event::{ModifyKind, RenameMode};
    let our_kind = match kind {
        notify::EventKind::Create(_) => AssetChangeKind::Created,
        notify::EventKind::Remove(_) => AssetChangeKind::Removed,
        // A rename: where the file was is removed, where it went is created.
        notify::EventKind::Modify(ModifyKind::Name(RenameMode::From)) => AssetChangeKind::Removed,
        notify::EventKind::Modify(ModifyKind::Name(RenameMode::To)) => AssetChangeKind::Created,
        // A rename without its side (macOS `Any`, Windows `Both`) is read from
        // the disk: the path still there is where the file went.
        notify::EventKind::Modify(ModifyKind::Name(_)) => {
            if abs.exists() {
                AssetChangeKind::Created
            } else {
                AssetChangeKind::Removed
            }
        }
        notify::EventKind::Modify(_) => AssetChangeKind::Modified,
        // Access / Any / Other: not interesting for hot-reload.
        _ => return None,
    };

    // OS scratch and editor swap files are skipped; the VFS tracks every
    // other extension.
    let file_name = abs.file_name().and_then(|n| n.to_str())?;
    if should_skip_file(file_name) {
        return None;
    }

    let rel = abs
        .strip_prefix(assets_root)
        .ok()
        .or_else(|| resolved_root.and_then(|resolved| abs.strip_prefix(resolved).ok()))?;
    // What a folder moved aside holds is under another name for a while.
    let in_temporary = rel.parent().is_some_and(|folder| {
        (folder.components())
            .any(|part| crate::fs::is_temporary(&part.as_os_str().to_string_lossy()))
    });
    if in_temporary {
        return None;
    }
    Some(AssetChangeEvent {
        kind: our_kind,
        root: Arc::clone(assets_root),
        rel_path: asset_key(rel),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, thread::sleep, time::Duration};
    use tempfile::tempdir;

    /// How long the watcher's backend thread has to deliver an event.
    ///
    /// `notify` is timing-dependent, so the test using it is ignored by default.
    const MAX_WAIT: Duration = Duration::from_secs(2);

    #[test]
    #[ignore = "filesystem-watcher tests are timing-dependent; run manually"]
    fn watcher_emits_event_on_create() {
        let dir = tempdir().unwrap();
        let watcher = AssetWatcher::new(dir.path()).unwrap();

        // Give the watcher backend a moment to arm.
        sleep(Duration::from_millis(100));

        fs::create_dir_all(dir.path().join("textures")).unwrap();
        fs::write(dir.path().join("textures").join("foo.png"), b"PNG").unwrap();

        let mut events = Vec::new();
        let deadline = std::time::Instant::now() + MAX_WAIT;
        while std::time::Instant::now() < deadline {
            events.extend(watcher.poll_for("test"));
            if events.iter().any(|e| e.rel_path == "textures/foo.png") {
                break;
            }
            sleep(Duration::from_millis(50));
        }

        assert!(
            events.iter().any(|e| e.rel_path == "textures/foo.png"),
            "expected at least one event for textures/foo.png; got {:?}",
            events
        );
    }

    mod repeat_tests {
        use super::super::*;

        fn event(kind: AssetChangeKind, path: &str) -> AssetChangeEvent {
            AssetChangeEvent {
                kind,
                root: Arc::from(Path::new("assets")),
                rel_path: path.to_owned(),
            }
        }

        #[test]
        fn a_save_that_fires_twice_is_reported_once() {
            let first = event(AssetChangeKind::Modified, "scripts/guard.erg");
            let again = event(AssetChangeKind::Modified, "scripts/guard.erg");

            assert!(is_immediate_repeat(Some(&first), &again));
        }

        #[test]
        fn a_different_path_is_not_a_repeat() {
            let first = event(AssetChangeKind::Modified, "scripts/guard.erg");
            let other = event(AssetChangeKind::Modified, "scripts/chest.erg");

            assert!(!is_immediate_repeat(Some(&first), &other));
        }

        /// Two `Created` in a row are two files appearing, and a consumer reindexes
        /// on each — collapsing them would hide one.
        #[test]
        fn only_modified_collapses() {
            let first = event(AssetChangeKind::Created, "scripts/guard.erg");
            let again = event(AssetChangeKind::Created, "scripts/guard.erg");

            assert!(!is_immediate_repeat(Some(&first), &again));
        }

        /// A save right after the file appeared is a real second fact: the
        /// consumer that reindexed on the create still has to reload the contents.
        #[test]
        fn a_save_after_a_create_survives() {
            let created = event(AssetChangeKind::Created, "scripts/guard.erg");
            let saved = event(AssetChangeKind::Modified, "scripts/guard.erg");

            assert!(!is_immediate_repeat(Some(&created), &saved));
        }

        /// A change under the root's real path (macOS `/private/var/…`) keeps the root's name.
        #[test]
        fn a_change_reported_under_the_real_path_is_under_the_root() {
            let named: Arc<Path> = Arc::from(Path::new("/var/project/assets"));
            let real = Path::new("/private/var/project/assets");
            let change = translate_event(
                &notify::EventKind::Create(notify::event::CreateKind::File),
                &real.join("scripts").join("guard.erg"),
                &named,
                Some(real),
            )
            .expect("a change under the root");

            assert_eq!(change.rel_path, "scripts/guard.erg");
            assert_eq!(change.root(), &*named);
        }

        /// A rename without its side is read from the disk: the path that exists is where it went.
        #[test]
        fn a_rename_without_its_side_is_read_from_the_disk() {
            use notify::event::{ModifyKind, RenameMode};
            let dir = tempfile::tempdir().expect("a temp dir");
            let root: Arc<Path> = Arc::from(dir.path());
            std::fs::write(dir.path().join("there.erg"), "behavior B {}").expect("writes");
            let rename = notify::EventKind::Modify(ModifyKind::Name(RenameMode::Any));

            let arrived = translate_event(&rename, &dir.path().join("there.erg"), &root, None)
                .expect("a change under the root");
            let left = translate_event(&rename, &dir.path().join("gone.erg"), &root, None)
                .expect("a change under the root");

            assert_eq!(arrived.kind, AssetChangeKind::Created);
            assert_eq!(left.kind, AssetChangeKind::Removed);
        }

        /// Under neither name, a path is not a change of this root.
        #[test]
        fn a_path_under_neither_name_is_not_a_change() {
            let named: Arc<Path> = Arc::from(Path::new("/var/project/assets"));
            let change = translate_event(
                &notify::EventKind::Create(notify::event::CreateKind::File),
                Path::new("/elsewhere/guard.erg"),
                &named,
                Some(Path::new("/private/var/project/assets")),
            );

            assert!(change.is_none());
        }

        /// A file in a folder moved aside under a temporary name is not a change: it is under another name for a while.
        #[test]
        fn a_change_inside_a_folder_moved_aside_is_not_a_change() {
            let root: Arc<Path> = Arc::from(Path::new("/var/project/assets"));
            let create = notify::EventKind::Create(notify::event::CreateKind::File);
            let aside = root.join("Tex.12.3.aside.tmp").join("a.png");

            assert!(translate_event(&create, &aside, &root, None).is_none());
            assert!(
                translate_event(&create, &root.join("Tex").join("a.png"), &root, None).is_some()
            );
        }

        #[test]
        fn the_first_event_is_never_a_repeat() {
            let first = event(AssetChangeKind::Modified, "scripts/guard.erg");

            assert!(!is_immediate_repeat(None, &first));
        }
    }

    mod listener_tests {
        use super::super::*;
        use notify::event::{CreateKind, Flag};
        use notify::{Event, EventKind};
        use std::time::Duration;
        use tempfile::{tempdir, TempDir};

        /// A listener on a folder of its own, and the two places it speaks to.
        struct Heard {
            dir: TempDir,
            listener: Listener,
            changes: Channel<AssetChangeEvent>,
            budget: Arc<Mutex<EventBudget>>,
        }

        impl Heard {
            fn listening() -> Self {
                let dir = tempdir().unwrap();
                let changes = Channel::bounded(16, WhenFull::DropOldest);
                let budget = Arc::new(Mutex::new(EventBudget::new(512)));
                let listener = Listener::new(dir.path(), changes.clone(), Arc::clone(&budget));
                Self {
                    dir,
                    listener,
                    changes,
                    budget,
                }
            }

            /// Takes the changes sent so far, as their kind and path.
            fn sent(&self) -> Vec<(AssetChangeKind, String)> {
                (self.changes.drain().into_iter())
                    .map(|change| (change.kind, change.rel_path))
                    .collect()
            }

            /// Hears `reported`, and asserts it calls for one rescan, a quiet second after.
            fn hear_a_loss(&mut self, reported: notify::Result<Event>) {
                let before = Instant::now();
                self.listener.hear(reported);
                let quiet = Instant::now() + Duration::from_secs(1);

                let mut budget = self.budget.lock_recovered();
                assert!(!budget.take_rescan(before), "none before a quiet second");
                assert!(budget.take_rescan(quiet), "one once quiet");
                assert!(!budget.take_rescan(quiet), "and only one");
            }
        }

        #[test]
        fn a_call_for_a_rescan_without_a_path_is_a_loss_and_no_change() {
            let mut heard = Heard::listening();

            heard.hear_a_loss(Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)));

            assert_eq!(heard.sent(), []);
        }

        /// macOS names the folder whose changes it lost.
        #[test]
        fn a_call_for_a_rescan_with_a_path_is_a_loss_and_no_change() {
            let mut heard = Heard::listening();
            let folder = heard.dir.path().join("textures");

            heard.hear_a_loss(Ok(Event::new(EventKind::Other)
                .add_path(folder)
                .set_flag(Flag::Rescan)));

            assert_eq!(heard.sent(), []);
        }

        #[test]
        fn a_change_that_also_calls_for_a_rescan_is_a_loss_and_a_change() {
            let mut heard = Heard::listening();
            let file = heard.dir.path().join("guard.erg");

            heard.hear_a_loss(Ok(Event::new(EventKind::Create(CreateKind::File))
                .add_path(file)
                .set_flag(Flag::Rescan)));

            assert_eq!(
                heard.sent(),
                [(AssetChangeKind::Created, "guard.erg".to_owned())]
            );
        }

        #[test]
        fn an_error_of_notify_is_a_loss_and_no_change() {
            let mut heard = Heard::listening();

            heard.hear_a_loss(Err(notify::Error::generic("the watch failed")));

            assert_eq!(heard.sent(), []);
        }

        #[test]
        fn a_change_heard_is_sent_and_is_no_loss() {
            let mut heard = Heard::listening();
            let file = heard.dir.path().join("guard.erg");

            (heard.listener).hear(Ok(
                Event::new(EventKind::Create(CreateKind::File)).add_path(file)
            ));

            assert_eq!(
                heard.sent(),
                [(AssetChangeKind::Created, "guard.erg".to_owned())]
            );
            let later = Instant::now() + Duration::from_secs(5);
            assert!(!heard.budget.lock_recovered().take_rescan(later));
        }
    }

    mod lost_change_tests {
        use super::super::*;
        use std::time::Duration;
        use tempfile::tempdir;

        /// How long a rescan may take to come.
        const MAX_WAIT: Duration = Duration::from_secs(30);

        fn is_rescan(event: &AssetChangeEvent) -> bool {
            event.kind == AssetChangeKind::Rescan
        }

        /// Returns what `watcher` reports up to its first rescan, or until the wait ran out.
        fn heard_until_a_rescan(watcher: &AssetWatcher) -> Vec<AssetChangeEvent> {
            let mut heard = Vec::new();
            let deadline = Instant::now() + MAX_WAIT;
            while !heard.iter().any(is_rescan) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
                heard.extend(watcher.poll_for("test"));
            }
            heard
        }

        /// Sends `count` changes to the readers of `watcher`, as its listener does.
        fn send(watcher: &AssetWatcher, count: usize) {
            for number in 0..count {
                watcher.changes.send(AssetChangeEvent {
                    kind: AssetChangeKind::Modified,
                    root: Arc::clone(&watcher.root),
                    rel_path: format!("{number}.erg"),
                });
            }
        }

        #[test]
        fn a_watcher_letting_no_event_through_reports_a_change_as_a_rescan() {
            let dir = tempdir().unwrap();
            let watcher = AssetWatcher::with_events_per_second(dir.path(), 0).unwrap();
            std::fs::write(dir.path().join("guard.erg"), b"behavior Guard {}").unwrap();

            let heard = heard_until_a_rescan(&watcher);

            assert_eq!(heard.len(), 1, "the rescan alone: {heard:?}");
            assert!(is_rescan(&heard[0]), "{heard:?}");
            assert_eq!(heard[0].root(), watcher.assets_root());
            assert_eq!(heard[0].rel_path, "");
        }

        /// Windows keeps a bounded number of changes for a listener that is busy, and loses the rest.
        #[cfg(windows)]
        #[test]
        fn changes_windows_lost_are_followed_by_a_rescan() {
            const FILES: usize = 600;
            let dir = tempdir().unwrap();
            let watcher = AssetWatcher::new(dir.path()).unwrap();
            {
                // Held, it stops the listener at the first change it hears: the
                // names of the others, over 180 KB, overflow Windows' buffer
                // however fast the disk is. The budget itself drops nothing.
                let mut held = watcher.budget.lock_recovered();
                *held = EventBudget::new(u32::MAX);
                for file in 0..FILES {
                    std::fs::write(dir.path().join(format!("{file:0>146}.txt")), b"x").unwrap();
                }
            }

            let heard = heard_until_a_rescan(&watcher);

            let reported = (heard.iter())
                .filter(|event| !is_rescan(event))
                .map(|event| event.rel_path.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            assert!(reported < FILES, "the premise: Windows lost changes");
            assert_eq!(watcher.dropped(), 0, "the premise: the queue lost none");
            assert!(
                heard.iter().any(is_rescan),
                "no rescan in {MAX_WAIT:?}, though {reported} of the {FILES} files were reported"
            );
        }

        /// Linux watches folder by folder: one whose creation it lost has no watch until something looks for it.
        #[cfg(target_os = "linux")]
        #[test]
        fn a_save_in_a_folder_whose_creation_linux_lost_is_still_heard() {
            let kept: usize = std::fs::read_to_string("/proc/sys/fs/inotify/max_queued_events")
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let dir = tempdir().unwrap();
            let watcher = AssetWatcher::new(dir.path()).unwrap();
            let late = dir.path().join("late");
            {
                // Held, it stops the listener at the first file. The hidden ones are
                // no changes, and fill Linux's queue however fast they are written:
                // 1024 over what it keeps, for those already read out of it.
                let _held = watcher.budget.lock_recovered();
                std::fs::write(dir.path().join("first.txt"), b"x").unwrap();
                for file in 0..kept + 1024 {
                    std::fs::File::create(dir.path().join(format!(".{file}"))).unwrap();
                }
                std::fs::create_dir(&late).unwrap();
            }
            let lost = heard_until_a_rescan(&watcher);
            assert!(lost.iter().any(is_rescan), "the premise: a loss: {lost:?}");
            assert!(
                !lost.iter().any(|event| event.rel_path == "late"),
                "the premise: the folder's creation is lost: {lost:?}"
            );

            std::fs::write(late.join("guard.erg"), b"behavior Guard {}").unwrap();

            let deadline = Instant::now() + MAX_WAIT;
            let mut heard = Vec::new();
            while heard.is_empty() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
                heard.extend(watcher.poll_for("test"));
            }
            assert!(
                (heard.iter()).any(|event| is_rescan(event) || event.rel_path == "late/guard.erg"),
                "the save is neither heard nor followed by a rescan: {heard:?}"
            );
        }

        /// The queue keeps the newest changes: a reader that polls too rarely misses the oldest.
        #[test]
        fn a_reader_the_queue_overtook_gets_one_rescan_then_its_unread_changes() {
            let dir = tempdir().unwrap();
            let watcher = AssetWatcher::new(dir.path()).unwrap();
            watcher.poll_for("late");
            send(&watcher, RETAINED);
            assert!(!watcher.poll_for("punctual").iter().any(is_rescan));
            send(&watcher, 10);

            let punctual = watcher.poll_for("punctual");
            let late = watcher.poll_for("late");

            assert!(
                !punctual.iter().any(is_rescan),
                "a reader that kept up missed nothing: {punctual:?}"
            );
            assert_eq!(punctual.len(), 10);
            assert!(
                is_rescan(&late[0]),
                "the late reader is told first: {:?}",
                late[0]
            );
            assert_eq!(late[0].root(), watcher.assets_root());
            assert_eq!(late[0].rel_path, "");
            assert_eq!(late.len(), 1 + RETAINED, "then every change still held");
            assert_eq!(late[1].rel_path, "10.erg", "the oldest first");
            assert!(!late[1..].iter().any(is_rescan), "one rescan, not two");

            assert!(watcher.poll_for("late").is_empty(), "told once");
            assert!(watcher.poll_for("punctual").is_empty());
        }

        #[test]
        fn a_reader_who_first_polls_after_changes_left_the_queue_gets_a_rescan() {
            let dir = tempdir().unwrap();
            let watcher = AssetWatcher::new(dir.path()).unwrap();
            send(&watcher, RETAINED + 1);

            let heard = watcher.poll_for("newcomer");

            assert!(is_rescan(&heard[0]), "told first: {:?}", heard[0]);
            assert_eq!(heard.len(), 1 + RETAINED);
        }
    }
}
