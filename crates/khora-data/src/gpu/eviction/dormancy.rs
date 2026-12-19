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

//! [`Dormancy`]: the copies nothing names, asleep until they are freed.

use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;

use super::{Dormant, LivenessConfig};

/// The copies nothing names, each under its holder (a residency's name), with when it fell asleep.
///
/// A copy seen unnamed becomes dormant; seen wanted again, or gone, it wakes
/// and leaves. It is chosen to be freed once it has slept long enough, as the
/// [`LivenessConfig`] says.
#[derive(Debug, Default)]
pub struct Dormancy {
    asleep: HashMap<(&'static str, AssetUUID), Dormant>,
}

impl Dormancy {
    /// Records what `holder` holds that nothing wants at the maintenance `run`, at real time `seconds`.
    ///
    /// A copy of `unwanted` not yet dormant falls asleep now; one already
    /// dormant keeps when it fell asleep. A dormant copy of `holder` missing
    /// from `unwanted` (wanted again, or gone from the holder) leaves. The
    /// copies of the other holders are untouched.
    pub fn observe(
        &mut self,
        holder: &'static str,
        unwanted: &[AssetUUID],
        run: u64,
        seconds: f64,
    ) {
        let unwanted: HashSet<AssetUUID> = unwanted.iter().copied().collect();
        self.asleep
            .retain(|(of, uuid), _| *of != holder || unwanted.contains(uuid));
        for uuid in unwanted {
            self.asleep.entry((holder, uuid)).or_insert(Dormant {
                since_run: run,
                since_seconds: seconds,
            });
        }
    }

    /// Returns the dormant copies to free at the maintenance `run`, at real time `seconds`, oldest first.
    ///
    /// A copy is chosen when it has been dormant at least
    /// `config.min_dormant_runs` runs and `config.max_dormant_seconds`
    /// seconds; at most `config.frees_per_run` are chosen, every holder together.
    pub fn choose(
        &self,
        config: &LivenessConfig,
        run: u64,
        seconds: f64,
    ) -> Vec<(&'static str, AssetUUID)> {
        let mut ready: Vec<(&(&'static str, AssetUUID), &Dormant)> = self
            .asleep
            .iter()
            .filter(|(_, dormant)| {
                run.saturating_sub(dormant.since_run) >= u64::from(config.min_dormant_runs)
                    && seconds - dormant.since_seconds >= config.max_dormant_seconds
            })
            .collect();
        // Oldest first; copies that fell asleep together in a fixed order.
        ready.sort_by(|(key_a, a), (key_b, b)| {
            a.since_run
                .cmp(&b.since_run)
                .then(a.since_seconds.total_cmp(&b.since_seconds))
                .then(key_a.cmp(key_b))
        });
        ready
            .into_iter()
            .take(config.frees_per_run)
            .map(|(key, _)| *key)
            .collect()
    }

    /// Forgets the copy of `uuid` held by `holder`: it was freed.
    pub fn observe_gone(&mut self, holder: &'static str, uuid: AssetUUID) {
        self.asleep.remove(&(holder, uuid));
    }

    /// Returns when the copy of `uuid` held by `holder` fell asleep, if it is dormant.
    pub fn dormant(&self, holder: &'static str, uuid: AssetUUID) -> Option<Dormant> {
        self.asleep.get(&(holder, uuid)).copied()
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::AssetUUID;

    use super::{Dormancy, Dormant, LivenessConfig};

    /// A holder of copies, as a residency's name.
    const MESHES: &str = "meshes";
    /// Another holder of copies.
    const TEXTURES: &str = "textures";

    /// A config whose copies sleep `runs` runs and `seconds` seconds, `frees` going a run.
    fn sleeping(runs: u32, seconds: f64, frees: usize) -> LivenessConfig {
        LivenessConfig {
            min_dormant_runs: runs,
            max_dormant_seconds: seconds,
            frees_per_run: frees,
        }
    }

    /// **A copy named again before its sleep ends is never freed.**
    ///
    /// Unnamed at one run, wanted again at the next: it leaves the dormant,
    /// and no later run chooses it. Unnamed once more, its sleep starts over.
    #[test]
    fn a_copy_named_again_is_not_freed() {
        let config = sleeping(2, 0.0, 16);
        let mut dormancy = Dormancy::default();
        let copy = AssetUUID::new();

        dormancy.observe(MESHES, &[copy], 1, 0.0);
        assert!(
            dormancy.dormant(MESHES, copy).is_some(),
            "the premise: unnamed, it is dormant"
        );
        dormancy.observe(MESHES, &[], 2, 1.0);

        assert_eq!(
            dormancy.dormant(MESHES, copy),
            None,
            "named again, it is no longer dormant"
        );
        for run in 3..10 {
            assert!(
                dormancy.choose(&config, run, 100.0).is_empty(),
                "run {run}: a copy named again is never chosen"
            );
        }

        dormancy.observe(MESHES, &[copy], 10, 100.0);
        assert_eq!(
            dormancy.dormant(MESHES, copy),
            Some(Dormant {
                since_run: 10,
                since_seconds: 100.0,
            }),
            "unnamed once more, it falls asleep anew"
        );
        assert!(
            dormancy.choose(&config, 11, 200.0).is_empty(),
            "its sleep starts over: one run is below the floor"
        );
    }

    /// **A copy seen unnamed run after run keeps when it fell asleep.**
    #[test]
    fn a_dormant_copy_keeps_when_it_fell_asleep() {
        let mut dormancy = Dormancy::default();
        let copy = AssetUUID::new();

        dormancy.observe(MESHES, &[copy], 1, 0.0);
        dormancy.observe(MESHES, &[copy], 2, 5.0);
        dormancy.observe(MESHES, &[copy], 3, 9.0);

        assert_eq!(
            dormancy.dormant(MESHES, copy),
            Some(Dormant {
                since_run: 1,
                since_seconds: 0.0,
            })
        );
    }

    /// **No copy is freed before the floor of runs.**
    ///
    /// No sleep in seconds, a floor of two runs: dormant one run, it stays;
    /// dormant two, it is chosen.
    #[test]
    fn nothing_is_freed_before_the_floor() {
        let config = sleeping(2, 0.0, 16);
        let mut dormancy = Dormancy::default();
        let copy = AssetUUID::new();

        dormancy.observe(MESHES, &[copy], 1, 0.0);
        assert!(
            dormancy.choose(&config, 1, 0.0).is_empty(),
            "seen unnamed this run: kept"
        );
        dormancy.observe(MESHES, &[copy], 2, 0.0);
        assert!(
            dormancy.choose(&config, 2, 0.0).is_empty(),
            "dormant one run, below the floor of two: kept"
        );
        dormancy.observe(MESHES, &[copy], 3, 0.0);
        assert_eq!(
            dormancy.choose(&config, 3, 0.0),
            vec![(MESHES, copy)],
            "dormant two runs: chosen"
        );
    }

    /// **No copy is freed before its sleep in seconds ends, however many runs pass.**
    #[test]
    fn nothing_is_freed_before_its_sleep_ends() {
        let config = sleeping(2, 30.0, 16);
        let mut dormancy = Dormancy::default();
        let copy = AssetUUID::new();
        dormancy.observe(MESHES, &[copy], 1, 10.0);

        for run in 2..100 {
            dormancy.observe(MESHES, &[copy], run, 39.9);
            assert!(
                dormancy.choose(&config, run, 39.9).is_empty(),
                "run {run}: 29.9 s asleep, below the 30 s sleep: kept"
            );
        }
        dormancy.observe(MESHES, &[copy], 100, 40.0);
        assert_eq!(
            dormancy.choose(&config, 100, 40.0),
            vec![(MESHES, copy)],
            "30 s asleep: chosen"
        );
    }

    /// **The copies that fell asleep first are freed first, every holder together.**
    ///
    /// Five copies fall asleep one run apart, under two holders; two go a run:
    /// the two oldest, then the next two the run after.
    #[test]
    fn the_oldest_go_first() {
        let config = sleeping(2, 0.0, 2);
        let mut dormancy = Dormancy::default();
        let [a, b, c, d, e] = [(); 5].map(|()| AssetUUID::new());
        let asleep = [
            (MESHES, a),
            (TEXTURES, b),
            (MESHES, c),
            (TEXTURES, d),
            (MESHES, e),
        ];
        for run in 1..=5u64 {
            let seconds = run as f64;
            for holder in [MESHES, TEXTURES] {
                let unwanted: Vec<AssetUUID> = asleep[..run as usize]
                    .iter()
                    .filter(|(by, _)| *by == holder)
                    .map(|(_, uuid)| *uuid)
                    .collect();
                dormancy.observe(holder, &unwanted, run, seconds);
            }
        }

        assert_eq!(
            dormancy.choose(&config, 10, 10.0),
            vec![(MESHES, a), (TEXTURES, b)],
            "the two oldest, oldest first"
        );

        // The two chosen are freed: the holders list only what they still hold.
        dormancy.observe(MESHES, &[c, e], 11, 11.0);
        dormancy.observe(TEXTURES, &[d], 11, 11.0);
        assert_eq!(
            dormancy.choose(&config, 11, 11.0),
            vec![(MESHES, c), (TEXTURES, d)],
            "the next two the run after"
        );
    }

    /// **At most `frees_per_run` copies are chosen a run.**
    #[test]
    fn at_most_frees_per_run() {
        let config = sleeping(2, 0.0, 16);
        let mut dormancy = Dormancy::default();
        let copies: Vec<AssetUUID> = (0..40).map(|_| AssetUUID::new()).collect();
        dormancy.observe(MESHES, &copies, 1, 0.0);

        let chosen = dormancy.choose(&config, 3, 0.0);

        assert_eq!(chosen.len(), 16, "forty eligible, sixteen chosen");
        let distinct: std::collections::HashSet<_> = chosen.iter().collect();
        assert_eq!(distinct.len(), 16, "each chosen once");
        assert!(
            chosen
                .iter()
                .all(|(holder, uuid)| *holder == MESHES && copies.contains(uuid)),
            "only dormant copies are chosen"
        );
    }

    /// **What one holder observes leaves the other holders' dormant copies alone.**
    ///
    /// One uuid is held by two holders: wanted again by one, it is still
    /// dormant under the other.
    #[test]
    fn observing_one_holder_leaves_the_others_asleep() {
        let config = sleeping(0, 0.0, 16);
        let mut dormancy = Dormancy::default();
        let copy = AssetUUID::new();
        dormancy.observe(MESHES, &[copy], 1, 0.0);
        dormancy.observe(TEXTURES, &[copy], 1, 0.0);

        dormancy.observe(MESHES, &[], 2, 0.0);

        assert_eq!(dormancy.dormant(MESHES, copy), None);
        assert!(dormancy.dormant(TEXTURES, copy).is_some());
        assert_eq!(dormancy.choose(&config, 2, 0.0), vec![(TEXTURES, copy)]);
    }

    /// **With no floor and no sleep, a copy is chosen the run it is first seen unnamed.**
    #[test]
    fn no_floor_and_no_sleep_free_a_copy_the_run_it_is_seen_unnamed() {
        let config = sleeping(0, 0.0, 16);
        let mut dormancy = Dormancy::default();
        let copy = AssetUUID::new();

        dormancy.observe(MESHES, &[copy], 7, 3.0);

        assert_eq!(dormancy.choose(&config, 7, 3.0), vec![(MESHES, copy)]);
    }
}
