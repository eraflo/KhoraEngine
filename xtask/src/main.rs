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

//! Build automation and scripting tasks for Khora Engine, run with
//! `cargo xtask <command>`.

#![expect(
    clippy::print_stdout,
    reason = "xtask is a CLI: what it prints is its output"
)]

mod commands;
mod exec;
mod term;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[clap(
    name = "xtask",
    author = "Khora Engine Developers",
    version,
    about = "Build and maintenance tasks for the Khora Engine workspace.",
    long_about = crate::term::BANNER,
    disable_help_subcommand = true
)]
struct Cli {
    #[clap(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Build all crates in the workspace.
    Build,
    /// Run all tests in the workspace.
    Test,
    /// Run `cargo check` on all crates.
    Check,
    /// Check the formatting of all code in the workspace.
    Format,
    /// Run clippy on all crates with warnings as errors.
    Clippy,
    /// Run all CI tasks (build, test, check, format, clippy).
    All,
    /// Run what CI checks and stop at the first failure.
    ///
    /// Format, feature unification, clippy, docs, tests and doc tests: the
    /// check to run before a commit. A step that already passed on this very
    /// tree is skipped.
    Gate {
        /// Run every step, those that already passed on this tree included.
        #[clap(long)]
        fresh: bool,
    },

    /// Pre-build editor + runtime in debug, then run the hub in release.
    ///
    /// The contributor dev loop, also the `cargo hub-dev` alias from
    /// `.cargo/config.toml`.
    HubDev,

    /// Run the per-file convention checks on the given Rust files.
    ///
    /// In-file order, file and function sizes, comments (plan labels,
    /// history, summary length and verb, book citations) and the crate
    /// boundaries one file shows, as `xtask/tests/layout.rs` checks them over
    /// the whole tree, without compiling. Honours the entries of
    /// `xtask/tests/layout_allow.txt`. Skips any file that is not `.rs` or lies outside `crates/`, `xtask/`
    /// and `examples/`. Prints `path:line: check: message` per finding; exits
    /// 0 when clean, 1 on a finding, 2 when a file cannot be read.
    LintFile {
        /// The files to check, relative to the current folder or absolute.
        #[clap(required = true)]
        paths: Vec<std::path::PathBuf>,
    },

    /// Run the sandbox and the editor for a while and check their logs.
    ///
    /// Builds both, runs them one at a time, closes each window, and compares
    /// the warnings, errors, panics and Vulkan validation lines to the known
    /// ones of `xtask/smoke.toml`. Fails on a line it does not know, an early
    /// exit, a crash or a hang at shutdown. Logs stay in `target/smoke/`.
    Smoke {
        /// Run this application only.
        #[clap(long)]
        only: Option<commands::smoke::App>,
        /// How long each application runs [default: 50 for the sandbox, 78 for the editor].
        #[clap(long, value_parser = clap::value_parser!(u64).range(1..))]
        secs: Option<u64>,
    },

    /// Run the benches on two versions of the code and say what moved.
    ///
    /// Builds the last commit apart, then runs each bench on it and on the
    /// working tree, seconds apart: the machine's own pace moves too much
    /// for a time taken another day to compare. Takes minutes and wants a
    /// quiet machine; a slower bench is told, never a failure.
    Bench {
        /// Run only the benches whose name matches this regex.
        filter: Option<String>,
        /// The commit to compare with.
        #[clap(long, value_name = "REV", default_value = "HEAD")]
        against: String,
        /// Add both versions' measures to `benchmarks/measures.jsonl`, under the name of this step of work.
        #[clap(long, value_name = "STEP")]
        record: Option<String>,
    },

    /// Make the last image drawn of a scene its reference image.
    ///
    /// Copies `target/render/<scene>/got.png`, which the scene's test wrote,
    /// over the reference the test compares with. Draws nothing: what is
    /// accepted is the image that was looked at. An agent never runs it
    /// before a person has seen that image and said yes.
    AcceptRender {
        /// The scenes, named as their folders in `target/render/`.
        #[clap(required = true)]
        scenes: Vec<String>,
    },

    /// Commands for asset pipeline management.
    #[clap(subcommand)]
    Assets(AssetCommand),

    /// Generate the per-provider AI wrappers from `.agent/<profile>/`.
    ///
    /// Forwards to the Node installer, e.g. `cargo xtask ai install all` or
    /// `cargo xtask ai --profile gamedev install all`.
    Ai {
        /// Which documentation profile to install ("engine" or "gamedev").
        #[clap(long, default_value = "engine")]
        profile: String,
        /// Arguments forwarded to the installer (install <provider|all>, sync, …).
        #[clap(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

/// The asset pipeline's commands.
#[derive(Subcommand, Debug)]
pub enum AssetCommand {
    /// Scans, builds metadata, and packs all assets into optimized archives.
    Pack,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    if let Some(command) = cli.command {
        match command {
            Commands::Build => commands::ci::build()?,
            Commands::Test => commands::ci::test()?,
            Commands::Check => commands::ci::check()?,
            Commands::Format => commands::ci::format()?,
            Commands::Clippy => commands::ci::clippy()?,
            Commands::All => commands::ci::all()?,
            Commands::Gate { fresh } => commands::gate::gate(fresh)?,

            Commands::HubDev => commands::dev::hub_dev()?,
            Commands::LintFile { paths } => std::process::exit(commands::lint_file::run(&paths)),

            Commands::Smoke { only, secs } => commands::smoke::run(only, secs)?,

            Commands::Bench {
                filter,
                against,
                record,
            } => commands::bench::run(filter.as_deref(), &against, record.as_deref())?,

            Commands::AcceptRender { scenes } => commands::accept_render::run(&scenes)?,
            Commands::Assets(command) => match command {
                AssetCommand::Pack => commands::assets::pack()?,
            },

            Commands::Ai { profile, args } => commands::ai::run(&profile, &args)?,
        }
    } else {
        term::print_custom_help();
    }

    Ok(())
}
