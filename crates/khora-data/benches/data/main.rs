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

//! The data layer's benchmarks, in one binary: queries, scene loads, game
//! saves, the script commands' writes, the imprints of an edited stamp, and
//! zones. One binary links the crate and criterion once.

mod crpecs;
mod game_save;
mod levels;
mod query;
mod scene_files;
mod scene_load;
mod script_commands;
mod stamp_follow;
mod zones;

/// Returns how many of `full` things a bench builds: all to measure, one in fifty to be tried.
///
/// Criterion runs a bench once, as a test, unless `cargo bench` starts it.
fn sized(full: usize) -> usize {
    let measured = std::env::args().any(|arg| arg == "--bench");
    if measured {
        full
    } else {
        full.div_ceil(50)
    }
}

criterion::criterion_main!(
    crpecs::benches,
    game_save::benches,
    levels::benches,
    query::benches,
    scene_files::benches,
    scene_load::benches,
    script_commands::benches,
    stamp_follow::benches,
    zones::benches
);
