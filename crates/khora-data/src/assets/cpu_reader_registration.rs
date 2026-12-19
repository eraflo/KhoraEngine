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

//! [`CpuReaderRegistration`]: a system that reads an asset kind's values on the CPU.

use khora_core::asset::{Asset, AssetKind};

use crate::residency::Wanted;

/// A system reading the values of an asset kind on the CPU, which keeps their bytes from being shed.
///
/// Submitted with `inventory::submit!`; `wanted` says which values it reads,
/// as a residency says which sources it copies.
#[derive(Debug, Clone, Copy)]
pub struct CpuReaderRegistration {
    /// The reader's name, for the logs.
    pub name: &'static str,
    /// The kind whose values it reads.
    pub kind: AssetKind,
    /// Which values of the kind it reads.
    pub wanted: Wanted,
}

impl CpuReaderRegistration {
    /// Returns the registration of the reader `name`, reading the values of `A` that `wanted` says.
    pub const fn of<A: Asset>(name: &'static str, wanted: Wanted) -> Self {
        Self {
            name,
            kind: A::KIND,
            wanted,
        }
    }

    /// Returns every reader registered for `kind`.
    pub fn readers_of(kind: AssetKind) -> impl Iterator<Item = &'static Self> {
        inventory::iter::<Self>
            .into_iter()
            .filter(move |reader| reader.kind == kind)
    }
}

inventory::collect!(CpuReaderRegistration);

#[cfg(test)]
mod tests {
    use khora_core::asset::{kinds, NamedAsset, NoLocalSource, Stored};

    use super::*;

    khora_core::register_asset_kind!(
        /// A test-only kind two readers read.
        const READ = "cpu_reader_registration_read"
    );

    khora_core::register_asset_kind!(
        /// A test-only kind no reader reads.
        const UNREAD = "cpu_reader_registration_unread"
    );

    /// A value of the kind two readers read.
    struct Read;

    impl Stored for Read {}

    impl Asset for Read {
        const KIND: AssetKind = READ;
        type LocalSource = NoLocalSource;

        fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
    }

    inventory::submit!(CpuReaderRegistration::of::<Read>(
        "cpu_reader_tests_every",
        Wanted::Named
    ));
    inventory::submit!(CpuReaderRegistration::of::<Read>(
        "cpu_reader_tests_listed",
        Wanted::NamedBy(&["CpuReaderTestsHolder"])
    ));

    /// Returns the names of the readers of `kind`, sorted.
    fn names_of(kind: AssetKind) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = CpuReaderRegistration::readers_of(kind)
            .map(|reader| reader.name)
            .collect();
        names.sort_unstable();
        names
    }

    /// **The readers of a kind are listed by that kind.**
    ///
    /// Every reader registered for a kind is listed, with what it reads; a kind
    /// no reader reads lists none.
    #[test]
    fn lists_the_readers_of_a_kind() {
        assert_eq!(
            names_of(READ),
            vec!["cpu_reader_tests_every", "cpu_reader_tests_listed"]
        );
        let listed = CpuReaderRegistration::readers_of(READ)
            .find(|reader| reader.name == "cpu_reader_tests_listed")
            .expect("the listed reader is registered");
        assert_eq!(listed.wanted, Wanted::NamedBy(&["CpuReaderTestsHolder"]));
        assert!(names_of(UNREAD).is_empty(), "a kind no reader reads");
    }

    /// **The data layer declares the readers it holds.**
    ///
    /// The IBL bake reads the textures an environment map names; the audio flow
    /// reads every sound something names.
    #[test]
    fn the_data_layer_declares_its_cpu_readers() {
        assert!(
            CpuReaderRegistration::readers_of(kinds::TEXTURE)
                .any(|reader| reader.wanted == Wanted::NamedBy(&["EnvironmentMap"])),
            "the IBL bake reads what an environment map names"
        );
        assert!(
            CpuReaderRegistration::readers_of(kinds::SOUND)
                .any(|reader| reader.wanted == Wanted::Named),
            "the audio flow reads every named sound"
        );
    }
}
