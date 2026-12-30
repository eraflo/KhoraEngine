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

//! The sections of random games, against a model of what they are.

use super::*;

/// How many games are played, and how long each is.
const GAMES: u64 = 24;
const STEPS: usize = 60;

/// The most checkpoints laid at once.
const LAID: usize = 4;

/// The name of a section no build registers.
const UNKNOWN: &str = "tests/io/unknown";

/// Draws numbers, the same for the same seed.
struct Draws(u64);

impl Draws {
    /// Returns a number below `bound`.
    fn below(&mut self, bound: usize) -> usize {
        // SplitMix64: any seed will do.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut drawn = self.0;
        drawn = (drawn ^ (drawn >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        drawn = (drawn ^ (drawn >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((drawn ^ (drawn >> 31)) % bound as u64) as usize
    }

    fn is_heads(&mut self) -> bool {
        self.below(2) == 0
    }
}

/// What the sections of a game are to be.
#[derive(Debug, Clone, Default, PartialEq)]
struct Told {
    stage: u32,
    seconds: f64,
    unknown: Option<Vec<u8>>,
}

/// A game, and what is to be found of it.
struct Model {
    play: Play,
    now: Told,
    laid: Vec<Told>,
    saves: Vec<(SceneFile, Told)>,
}

impl Model {
    fn new() -> Self {
        let mut play = Play::new();
        let first = play.saved();
        Self {
            play,
            now: Told::default(),
            laid: Vec::new(),
            saves: vec![(first, Told::default())],
        }
    }

    /// Does something of the game, and returns what.
    fn step(&mut self, draws: &mut Draws) -> &'static str {
        match draws.below(10) {
            0..=2 => {
                self.now.stage = draws.below(50) as u32;
                self.play.set(Quests::at(self.now.stage));
                "the story goes on"
            }
            3 => {
                self.now.seconds += draws.below(100) as f64;
                let seconds = self.now.seconds;
                self.play.set(Clock { seconds });
                "time goes by"
            }
            4 => {
                let file = if draws.is_heads() {
                    self.play.saved()
                } else {
                    let ticket = self.play.file_save();
                    self.play.set(Quests::at(99));
                    let file = self.play.written(ticket);
                    self.play.set(Quests::at(self.now.stage));
                    file
                };
                self.saves.push((file, self.now.clone()));
                "saved"
            }
            5 => {
                let unknown = vec![draws.below(256) as u8; draws.below(6)];
                let (file, told) = self.one_saved(draws);
                let file = with_sections(&file, |sections| {
                    sections.insert(UNKNOWN.to_owned(), unknown.clone());
                });
                let unknown = Some(unknown);
                self.saves.push((file, Told { unknown, ..told }));
                "a save of another build"
            }
            6 => {
                let (file, told) = self.one_saved(draws);
                self.play.load(&file, draws.is_heads());
                self.now = told;
                "loaded"
            }
            7 if self.laid.len() < LAID => {
                self.play.lay();
                self.laid.push(self.now.clone());
                "laid"
            }
            8 if !self.laid.is_empty() => {
                if draws.is_heads() {
                    // Filed before the return: it lands first, and is undone.
                    let game = self.one_saved(draws).0;
                    let game = self.play.game(&game);
                    let loads = self.play.loads();
                    loads.file(&mut self.play.world, game, Arc::new(NoStamps));
                }
                self.play.go_back();
                self.now = self.laid.last().expect("one is laid").clone();
                "gone back"
            }
            9 if !self.laid.is_empty() => {
                let checkpoints = self.play.checkpoints();
                assert!(checkpoints.keep(&mut self.play.world));
                self.laid.pop();
                "kept"
            }
            _ => {
                self.play.settle();
                "nothing"
            }
        }
    }

    /// Returns one of the saves made, and what it holds.
    fn one_saved(&self, draws: &mut Draws) -> (SceneFile, Told) {
        self.saves[draws.below(self.saves.len())].clone()
    }

    #[track_caller]
    fn assert_as_told(&mut self, context: &str) {
        let Told {
            stage,
            seconds,
            unknown,
        } = &self.now;
        assert_eq!(self.play.get::<Quests>(), Quests::at(*stage), "{context}");
        let clock = Clock { seconds: *seconds };
        assert_eq!(self.play.get::<Clock>(), clock, "{context}");
        let kept = parts(&self.play.saved()).sections.remove(UNKNOWN);
        assert_eq!(&kept, unknown, "{context}");
    }
}

/// **The sections are what a model says**, whatever is changed, saved, loaded, laid, gone back to
/// and kept, in any order.
#[test]
fn random_sections() {
    for seed in 0..GAMES {
        let mut draws = Draws(seed);
        let mut model = Model::new();
        let mut done = Vec::new();
        for _ in 0..STEPS {
            done.push(model.step(&mut draws));
            model.assert_as_told(&format!("seed {seed}: {done:?}"));
        }
    }
}
