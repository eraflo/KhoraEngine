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

//! Game saves filed, written, given back and finished by several threads at once.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use khora_data::scene::saving::{GameSaveRequest, SaveTicket};
use khora_io::game_saves::SaveEnd;

use super::game_saves_off_the_frame::{written, Game, Host};
use super::game_saves_refused_off_the_frame::with_a_damaged_level;

/// How long the saves of a test may take to end.
const PATIENCE: Duration = Duration::from_secs(60);

/// How many files each game saves to.
const FILES: usize = 3;

/// Sets its flag when dropped, so a thread that fails does not leave the others waiting.
struct Ends<'a>(&'a AtomicBool);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// One run of the paced loading lane: it takes all, writes `count` and gives the rest back.
fn paced_run(host: &Host, count: usize) {
    let mut taken = host.requests.drain();
    for request in taken.drain(..count.min(taken.len())) {
        host.saving.save(request);
    }
    host.requests.restore(taken);
}

/// Takes the outcomes ready among `filed`: a save ends once, written, replaced or refused.
///
/// Those not refused go to `ended`, each with the number of its file.
fn collect(host: &Host, filed: &mut Vec<(SaveTicket, usize)>, ended: &mut Vec<(usize, Ended)>) {
    filed.retain(|(ticket, slot)| {
        // Asked first: a save that does not pend has its outcome.
        let pending = host.hub.is_pending(*ticket);
        let Some(outcome) = host.hub.take_outcome(*ticket) else {
            assert!(pending, "{ticket:?} ended without an outcome");
            return true;
        };
        assert!(!host.hub.is_pending(*ticket), "{ticket:?} ended and pends");
        assert!(host.hub.take_outcome(*ticket).is_none(), "ended twice");
        let end = match outcome {
            Ok(SaveEnd::Written(_)) => Ended::Written(*ticket),
            Ok(SaveEnd::Replaced) => Ended::Replaced(*ticket),
            Err(error) => {
                assert!(error.to_string().contains("already waiting"), "{error}");
                return false;
            }
        };
        ended.push((*slot, end));
        false
    });
}

/// How a save accepted ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Ended {
    Written(SaveTicket),
    Replaced(SaveTicket),
}

impl Ended {
    fn ticket(self) -> SaveTicket {
        match self {
            Self::Written(ticket) | Self::Replaced(ticket) => ticket,
        }
    }
}

/// Gives `taken` back from another thread, after `spins` turns of a loop, while `file` runs.
///
/// `file` reads whether they were given back.
fn give_back_while<R>(
    host: &Host,
    taken: Vec<GameSaveRequest>,
    spins: usize,
    file: impl FnOnce(&AtomicBool) -> R,
) -> R {
    let (filing, given_back) = (AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let (filing, back) = (&filing, &given_back);
        scope.spawn(move || {
            let _back = Ends(back);
            while !filing.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
            for _ in 0..spins {
                std::hint::spin_loop();
            }
            host.requests.restore(taken);
        });
        filing.store(true, Ordering::Release);
        file(&given_back)
    })
}

/// Files `saves` saves in turn, then waits for the background to end them all.
fn play(host: &Host, number: usize, saves: usize) {
    let mut game = Game::new();
    let paths: Vec<PathBuf> = (0..FILES)
        .map(|file| host.path(&format!("{number}-{file}.sav")))
        .collect();
    let (mut filed, mut ended) = (Vec::new(), Vec::new());
    let mut places = BTreeMap::new();
    for n in 0..saves {
        let slot = n * n % FILES;
        let save = game.save_to(paths[slot].clone());
        let ticket = host.file(game.at(n as f32), save);
        places.insert(ticket, n as f32);
        filed.push((ticket, slot));
        collect(host, &mut filed, &mut ended);
        // Some saves replace one waiting, others find theirs written or under way.
        if n % 3 == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let deadline = Instant::now() + PATIENCE;
    while !filed.is_empty() {
        assert!(Instant::now() < deadline, "never answered: {filed:?}");
        collect(host, &mut filed, &mut ended);
        std::thread::yield_now();
    }
    for (slot, path) in paths.iter().enumerate() {
        let of_file = ended.iter().filter(|(of, _)| *of == slot);
        let Some((_, last)) = of_file.max_by_key(|(_, end)| end.ticket()) else {
            continue;
        };
        assert!(matches!(last, Ended::Written(_)), "the newest: {last:?}");
        assert_eq!(game.hero_in(path), places[&last.ticket()], "{path:?}");
    }
}

/// Three games save to three files each while paced runs write and give back, and while
/// another thread finishes over and over: each save ends once, and each file holds its
/// newest save.
#[test]
fn each_save_ends_once_and_each_file_holds_its_newest_whoever_writes() {
    const GAMES: usize = 3;
    const SAVES: usize = 150;
    let host = Host::new();
    let filed_all = AtomicBool::new(false);

    std::thread::scope(|scope| {
        let (host, over) = (&host, &filed_all);
        scope.spawn(move || {
            let mut turn = 0;
            while !over.load(Ordering::Acquire) {
                paced_run(host, turn % 3);
                turn += 1;
                std::thread::yield_now();
            }
        });
        scope.spawn(move || {
            while !over.load(Ordering::Acquire) {
                host.hub.finish();
                std::thread::sleep(Duration::from_micros(300));
            }
        });
        let _over = Ends(over);
        let games: Vec<_> = (0..GAMES)
            .map(|number| scope.spawn(move || play(host, number, SAVES)))
            .collect();
        for game in games {
            game.join().expect("its saves ended as they should");
        }
    });
}

/// A save is given back while others are filed: two names of one file are still written in
/// the order they were filed, and the file holds the newest.
#[test]
fn two_names_of_one_file_keep_their_order_when_a_run_gives_one_back() {
    let host = Host::new();
    let mut game = Game::new();
    std::fs::create_dir(host.path("slots")).expect("a folder");
    let (path, spelled) = (host.path("slot.sav"), host.path("slots/../slot.sav"));

    for round in 0..400 {
        let save = game.save_to(path.clone());
        host.file(game.at(1.0), save);
        let taken = host.requests.drain();
        let save = game.save_to(spelled.clone());
        let newer = host.file(game.at(2.0), save);

        let other = game.save_to(host.path("other.sav"));
        give_back_while(&host, taken, round % 50, |given_back| {
            while !given_back.load(Ordering::Acquire) {
                host.file(&mut game.world, other.clone());
            }
        });
        host.run();

        written(host.hub.take_outcome(newer));
        assert_eq!(game.hero_in(&path), 2.0, "round {round}: the older stands");
    }
}

/// A save replaced meanwhile is given back while another file is saved: the background still
/// comes to the newer one, and to the other.
#[test]
fn a_save_whose_former_one_is_given_back_is_still_answered() {
    let host = Host::new();
    let mut game = Game::new();
    // Refused before anything is written, so the test costs no disk.
    let save_to = |name: &str| with_a_damaged_level(game.save_to(host.path(name)));
    let (slot, other) = (save_to("slot.sav"), save_to("other.sav"));

    for round in 0..4000 {
        host.file(&mut game.world, slot.clone());
        let taken = host.requests.drain();
        let newer = host.file(&mut game.world, slot.clone());

        let last = give_back_while(&host, taken, round % 50, |given_back| loop {
            let ticket = host.file(&mut game.world, other.clone());
            if given_back.load(Ordering::Acquire) {
                return ticket;
            }
        });
        host.run();

        for ticket in [newer, last] {
            let pending = host.hub.is_pending(ticket);
            assert!(!pending, "round {round}: no run is told of {ticket:?}");
        }
    }
}
