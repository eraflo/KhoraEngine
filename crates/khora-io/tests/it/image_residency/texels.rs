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

//! The texels the textures of a fake GPU hold: its uploads and its submitted
//! copies, run in the order they were asked.

use std::collections::HashMap;

use khora_core::math::dimension::{Extent3D, Origin3D};
use khora_core::renderer::api::resource::TextureId;
use khora_testkit::{Event, FakeGpu, GpuObject, Made};

/// The bytes of one texel of every texture the tests make.
const TEXEL: u32 = 4;

/// What a texture holds.
struct Texels {
    width: u32,
    bytes: Vec<u8>,
}

impl Texels {
    /// Returns the bytes of each row of the `size` region at `origin`.
    fn rows(&mut self, origin: Origin3D, size: Extent3D) -> impl Iterator<Item = &mut [u8]> {
        let bytes = |texels: u32| (texels * TEXEL) as usize;
        let row = bytes(self.width);
        let (first, end) = (origin.y as usize, (origin.y + size.height) as usize);
        self.bytes[first * row..end * row]
            .chunks_exact_mut(row)
            .map(move |row| &mut row[bytes(origin.x)..bytes(origin.x + size.width)])
    }

    /// Returns the texels of the `size` region at `origin`, row after row.
    fn read(&mut self, origin: Origin3D, size: Extent3D) -> Vec<u8> {
        self.rows(origin, size)
            .flat_map(|row| row.to_vec())
            .collect()
    }

    /// Writes `texels` in the `size` region at `origin`, row after row.
    fn write(&mut self, origin: Origin3D, size: Extent3D, texels: &[u8]) {
        let given = texels.chunks_exact((size.width * TEXEL) as usize);
        for (row, given) in self.rows(origin, size).zip(given) {
            row.copy_from_slice(given);
        }
    }
}

/// Returns what `texture` holds among `textures`.
fn of(textures: &mut HashMap<usize, Texels>, texture: TextureId) -> &mut Texels {
    let made = textures.get_mut(&texture.0);
    made.unwrap_or_else(|| panic!("{texture:?} was never made"))
}

/// Returns the texels `texture` of `device` holds now in the `size` region at
/// `origin`, row after row.
///
/// # Panics
///
/// Panics when a texture written, copied or read was not made by `device`, and
/// when a region goes past the end of its texture.
pub(super) fn held(
    device: &FakeGpu,
    texture: TextureId,
    origin: Origin3D,
    size: Extent3D,
) -> Vec<u8> {
    let mut textures: HashMap<usize, Texels> = HashMap::new();
    let mut recorded = Vec::new();
    for event in device.events() {
        match event {
            Event::Made(Made {
                id,
                object: GpuObject::Texture { size, .. },
                ..
            }) => {
                let blank = Texels {
                    width: size.width,
                    bytes: vec![0; (size.width * size.height * TEXEL) as usize],
                };
                textures.insert(id, blank);
            }
            Event::Uploaded(upload) => {
                let written = of(&mut textures, upload.texture);
                written.write(upload.origin, upload.size, &upload.data);
            }
            Event::Copied(copy) => recorded.push(copy),
            Event::Submitted(buffer) => {
                for copy in recorded.iter().filter(|copy| copy.buffer == buffer) {
                    let source = of(&mut textures, copy.source);
                    let region = source.read(copy.source_origin, copy.size);
                    let destination = of(&mut textures, copy.destination);
                    destination.write(copy.destination_origin, copy.size, &region);
                }
            }
            _ => {}
        }
    }
    of(&mut textures, texture).read(origin, size)
}
