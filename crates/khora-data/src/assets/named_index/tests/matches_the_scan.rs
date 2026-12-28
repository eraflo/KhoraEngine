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

//! The index equals the full scan after every edit of random sequences: rows,
//! references, script fields, compaction and slot reuse, resources and stored values.

use khora_core::ecs::entity::EntityId;
use khora_core::renderer::api::resource::CpuTexture;

use super::*;
use crate::gpu::ibl::EnvironmentMap;
use crate::ui::UiImage;

/// A seeded xorshift source: each sequence replays from its seed.
pub(super) struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // Never zero: xorshift stays at zero forever.
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number in `0..n`.
    pub(super) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// One of `items`.
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// The meshes, materials, textures and sounds the sequences name.
pub(super) struct Pools {
    pub(super) meshes: [AssetUUID; 4],
    pub(super) materials: [AssetUUID; 3],
    pub(super) textures: [AssetUUID; 4],
    pub(super) sounds: [AssetUUID; 2],
}

impl Pools {
    fn new() -> Self {
        Self {
            meshes: ["m0", "m1", "m2", "m3"].map(AssetUUID::new_v5),
            materials: ["mat0", "mat1", "mat2"].map(AssetUUID::new_v5),
            textures: ["t0", "t1", "t2", "t3"].map(AssetUUID::new_v5),
            sounds: ["s0", "s1"].map(AssetUUID::new_v5),
        }
    }
}

/// One world, runtime and store edited at random, and the one index read after each edit.
pub(super) struct Sequence {
    pub(super) rng: Rng,
    pub(super) pools: Pools,
    pub(super) store: AssetStore,
    pub(super) runtime: Runtime,
    pub(super) world: World,
    pub(super) entities: Vec<EntityId>,
    turret: Option<ComponentKey>,
    turret_kind: AssetKind,
    turret_domain: SemanticDomain,
    pub(super) index: NamedIndex,
}

impl Sequence {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            pools: Pools::new(),
            store: AssetStore::new(),
            runtime: Runtime::default(),
            world: World::new(),
            entities: Vec::new(),
            turret: None,
            turret_kind: kinds::SOUND,
            turret_domain: SemanticDomain::Spatial,
            index: NamedIndex::default(),
        }
    }

    /// A mesh reference: a file's, or a value made in code.
    fn mesh(&mut self) -> AssetRef<Mesh> {
        let uuid = self.rng.pick(&self.pools.meshes);
        match self.rng.below(3) {
            0 => AssetRef::Made(uuid),
            _ => AssetRef::Asset(uuid),
        }
    }

    /// A material reference: a file's, or a value made in code.
    fn material(&mut self) -> AssetRef<Box<dyn Material>> {
        let uuid = self.rng.pick(&self.pools.materials);
        match self.rng.below(4) {
            0 => AssetRef::Made(uuid),
            _ => AssetRef::Asset(uuid),
        }
    }

    /// A UI image showing a texture, or nothing.
    fn image(&mut self) -> UiImage {
        let texture = match self.rng.below(4) {
            0 => None,
            _ => Some(AssetRef::<CpuTexture>::Asset(
                self.rng.pick(&self.pools.textures),
            )),
        };
        UiImage { texture }
    }

    /// A living entity, if any.
    fn some_entity(&mut self) -> Option<EntityId> {
        (!self.entities.is_empty()).then(|| self.entities[self.rng.below(self.entities.len())])
    }

    /// Applies one random edit; returns what it was, for the failure message.
    pub(super) fn edit(&mut self) -> &'static str {
        match self.rng.below(14) {
            0 | 1 => self.spawn(),
            2 => self.despawn(),
            3 => self.attach(),
            4 => self.detach(),
            5 | 6 => self.write_reference(),
            7 => self.declare_or_attach_turret(),
            8 => self.write_turret(),
            9 => self.reshape_turret(),
            10 => {
                self.world.run_compaction(usize::MAX);
                "compaction"
            }
            11 => self.environment(),
            _ => self.store_material(),
        }
    }

    fn spawn(&mut self) -> &'static str {
        let entity = match self.rng.below(6) {
            0 => {
                let mesh = self.mesh();
                self.world.spawn(mesh)
            }
            1 => {
                let (mesh, material) = (self.mesh(), self.material());
                self.world.spawn((mesh, material))
            }
            2 => {
                let material = self.material();
                self.world.spawn(material)
            }
            3 => {
                let image = self.image();
                self.world.spawn(image)
            }
            4 => {
                let mesh = self.mesh();
                self.world.spawn((Transform::identity(), mesh))
            }
            _ => self.world.spawn(Transform::identity()),
        };
        self.entities.push(entity);
        "spawn"
    }

    fn despawn(&mut self) -> &'static str {
        if !self.entities.is_empty() {
            let at = self.rng.below(self.entities.len());
            let entity = self.entities.swap_remove(at);
            self.world.despawn(entity);
        }
        "despawn"
    }

    fn attach(&mut self) -> &'static str {
        let Some(entity) = self.some_entity() else {
            return "attach to nothing";
        };
        match self.rng.below(3) {
            0 => {
                let mesh = self.mesh();
                let _ = self.world.add_component(entity, mesh);
                "attach a mesh"
            }
            1 => {
                let material = self.material();
                let _ = self.world.add_component(entity, material);
                "attach a material"
            }
            _ => {
                let image = self.image();
                let _ = self.world.add_component(entity, image);
                "attach an image"
            }
        }
    }

    fn detach(&mut self) -> &'static str {
        let Some(entity) = self.some_entity() else {
            return "detach from nothing";
        };
        match self.rng.below(3) {
            0 => {
                let _ = self.world.remove_component::<AssetRef<Mesh>>(entity);
                "detach a mesh"
            }
            1 => {
                let _ = self
                    .world
                    .remove_component::<AssetRef<Box<dyn Material>>>(entity);
                "detach a material"
            }
            _ => {
                let _ = self.world.remove_component::<UiImage>(entity);
                "detach an image"
            }
        }
    }

    /// Writes a held reference through `Mut`, or by value.
    fn write_reference(&mut self) -> &'static str {
        let Some(entity) = self.some_entity() else {
            return "write nothing";
        };
        match self.rng.below(4) {
            0 => {
                let mesh = self.mesh();
                if let Some(mut held) = self.world.get_mut::<AssetRef<Mesh>>(entity) {
                    *held = mesh;
                }
                "write a mesh through `Mut`"
            }
            1 => {
                let material = self.material();
                if let Some(mut held) = self.world.get_mut::<AssetRef<Box<dyn Material>>>(entity) {
                    *held = material;
                }
                "write a material through `Mut`"
            }
            2 => {
                let image = self.image();
                if let Some(mut held) = self.world.get_mut::<UiImage>(entity) {
                    *held = image;
                }
                "write an image through `Mut`"
            }
            _ => {
                let mesh = self.mesh();
                self.world.set_component(entity, mesh);
                "set a mesh by value"
            }
        }
    }

    /// Declares the script component the first time, then attaches it to an entity.
    fn declare_or_attach_turret(&mut self) -> &'static str {
        let Some(turret) = self.turret else {
            self.turret = Some(declare_turret(&mut self.world, self.turret_kind));
            return "declare the turret";
        };
        let Some(entity) = self.some_entity() else {
            return "attach a turret to nothing";
        };
        let shot = self.rng.pick(&self.pools.sounds);
        let _ = self
            .world
            .add_runtime_component(entity, turret, &shooting(shot));
        "attach a turret"
    }

    /// Writes a held turret's field: a sound, a texture or nothing.
    fn write_turret(&mut self) -> &'static str {
        let (Some(turret), Some(entity)) = (self.turret, self.some_entity()) else {
            return "write no turret";
        };
        let value = match self.rng.below(3) {
            0 => ScriptValue::Null,
            1 => ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(
                    self.rng.pick(&self.pools.sounds),
                    kinds::SOUND,
                ),
            )),
            _ => ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(
                    self.rng.pick(&self.pools.textures),
                    kinds::TEXTURE,
                ),
            )),
        };
        if let Some(mut row) = self.world.row_mut(entity, turret) {
            let _ = row.set_field(0, &value);
        }
        "write a turret's field"
    }

    /// Relays the turret out under the other kind, or moves it to the other domain.
    fn reshape_turret(&mut self) -> &'static str {
        let Some(turret) = self.turret else {
            return "reshape no turret";
        };
        if self.rng.below(2) == 0 {
            self.turret_kind = if self.turret_kind == kinds::SOUND {
                kinds::TEXTURE
            } else {
                kinds::SOUND
            };
            self.world
                .relayout(turret, turret_layout(self.turret_kind))
                .expect("the turret is relaid out");
            "relayout the turret"
        } else {
            self.turret_domain = if self.turret_domain == SemanticDomain::Spatial {
                SemanticDomain::Render
            } else {
                SemanticDomain::Spatial
            };
            self.world
                .move_component_domain(turret, self.turret_domain)
                .expect("the turret moves");
            "move the turret's domain"
        }
    }

    /// Inserts an environment naming a texture, or removes it.
    fn environment(&mut self) -> &'static str {
        if self.rng.below(3) == 0 {
            self.runtime.resources.remove::<EnvironmentMap>();
            "remove the environment"
        } else {
            let texture = self.rng.pick(&self.pools.textures);
            self.runtime
                .resources
                .insert(EnvironmentMap::from_asset(texture));
            "insert an environment"
        }
    }

    /// Stores or replaces a material naming a texture, or takes one out of the store.
    fn store_material(&mut self) -> &'static str {
        let uuid = self.rng.pick(&self.pools.materials);
        if self.rng.below(4) == 0 {
            self.store
                .store::<Box<dyn Material>>()
                .write()
                .expect("the store's lock")
                .remove(&uuid);
            "remove a stored material"
        } else {
            let texture = self.rng.pick(&self.pools.textures);
            store_material(&self.store, uuid, painted(texture));
            "store a material"
        }
    }

    /// Runs `steps` edits, each in a run of its own, the index refreshed and compared after each.
    fn run(&mut self, seed: u64, steps: usize) {
        for step in 0..steps {
            self.world.end_run();
            let edit = self.edit();
            self.index.refresh(&self.world, &self.runtime, &self.store);
            assert_eq!(
                *self.index.named(),
                NamedSet::scan(&self.world, &self.runtime, &self.store),
                "seed {seed}, step {step} ({edit}): the index differs from the full scan"
            );
        }
    }
}

/// **The index equals the full scan after every edit**, whatever the sequence.
///
/// Spawns, despawns, attached, detached and written references, a script
/// component declared, written, relaid out and moved, compaction and the
/// slots it frees taken again, a resource and stored materials, one index
/// across the whole sequence.
#[test]
fn the_index_matches_the_full_scan_after_random_edits() {
    for seed in 1..=32u64 {
        Sequence::new(seed).run(seed, 80);
    }
}
