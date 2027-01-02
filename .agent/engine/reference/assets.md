# Assets — reference

References, stored values, copies on devices, and the boundary every project file is read through.
Book: `docs/src/concepts/assets.md`, `residency.md`, `trust.md`. A new kind: `docs/src/how-to/add-an-asset-kind.md`.

## Key files
- Residencies: the trait in `crates/khora-core/src/residency/mod.rs` (`Residency`,
  `DeviceClass`); `register_residency!` and one entry per residency in `crates/khora-data/src/residency/`,
  a file or a folder with its `mod.rs` (`MeshOnGpu` as `gpu_mesh_sync`, `ImageOnGpu` in `image_on_gpu/`
  onto the UI atlas's pages, carried to a fresh page by the device, `TextureOnGpu` in `texture_on_gpu/` (one
  copy per form, each with its mip chain drawn on the GPU, `mip_chain.rs`),
  `MaterialOnGpu` in `material_on_gpu/`: the residency, `projector.rs`, `uploads.rs`; `FontsOnText` in
  `font_on_text/`, a font on the text shaper and the glyph rasteriser, released only while they hold its very file).
  `make` and `derive` are given the asset's uuid; the runner in `runner/` (`ledger/`, `off_frame/`, `registration/`).
- Liveness: `crates/khora-data/src/assets/eviction/` (`AssetEviction::tick`, `Dormancy` by `Holder`,
  `LivenessConfig`), what is named in `assets/named.rs` (`NamedSet::scan`, the oracle) and `assets/named_index/`
  (`SharedNamedIndex`, a store ledger kept by page, refreshed on read), pins in `assets/pins.rs` (`AssetPins`),
  shedding: `CpuReaderRegistration`, `Rereadable`, `Restores`, the shed slot of `Assets<A>` (`storage.rs`).
  Book: `docs/src/concepts/assets.md` §What stays in memory, `residency.md` §Dormant copies.
- Asset references held: `crates/khora-data/src/assets/references/` (`AssetReferences`, the blanket
  impl for every `Serialize` type; `reference_collector/` the serializer that walks a value;
  `AssetReferenceRegistration` + `ReferenceScan` + `holders()`, `declared_references`).
- Service, decoders, packs, trust: `crates/khora-io/src/asset/`, `crates/khora-io/src/trust/`.

## Hard rules
- **Every project file is read through the trust boundary** (`khora-io/src/trust/`): the `FileGuard` checks the path, the size cap of the file's kind at its `Trust`, and the content, and reports a refusal to the run's `Refusals` (quarantine). A restricted project (`ProjectTrust::Restricted`) is read under the strict caps and runs nothing (no script, no shader overlay, no Build Game). Never read a project file around the guard. A shipped pack is signed (`khora-io/src/asset/packs/signing.rs`) and a stamped runtime refuses an unsealed one (`khora-sdk/src/game_seal.rs`). Detail: `docs/src/concepts/trust.md`.
- Reference an asset with an `AssetRef<A>` (a component, or a field at any depth of one): the asset resolver asks for what it names, by kind, and the copy lives in the asset store under its uuid. Readers look it up there; nothing is attached to the entity. Never store raw asset data inline.
- **A copy lives while something names it** (a component, a resource, a script field, a value they name, or a pin), whoever holds it: the store, the service or a device. One nothing names sleeps, then goes oldest first (`LivenessConfig`: two maintenance runs and 30 s by default; an app provides its own in `EngineApp::provide`). The data layer reads no budget: memory is lent by the DCC to the agents only. Keep an asset across a gap where nothing names it (a level transition) with a pin (`GameWorld::pin(scope, &asset_ref)`, `unpin(scope)`), never by holding a handle. A system that reads a stored value's bytes on the CPU declares it (`inventory::submit!{ CpuReaderRegistration::of::<A>(name, Wanted::…) }`): a value no CPU reader wants is shed once its device copies are made.
