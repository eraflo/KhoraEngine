# Graphics & Rendering — reference

Domain knowledge for Khora rendering. Read before changing its crates. Follow [`../RULES.md`](../RULES.md) and [`../conventions.md`](../conventions.md)
§10 (bind-group budget).

## Scope
PBR/BRDF (Cook-Torrance GGX), shadows (CSM, PCF 2D, point-light cube), Forward+ tiled light culling,
HDR/tone mapping, post-processing, GPU occupancy and synchronization (no Vulkan validation errors).

## Key files
- Render lanes: `crates/khora-lanes/src/render/` (`SimpleUnlitLane`, `LitForwardLane`, `ForwardPlusLane`;
  `RenderFamily`, agent `renderer`); shadows `shadows/` (`ShadowsLane`, family `shadows`); overlays
  `overlay/{grid,wireframe,gizmo}/` (`GridLane`, `WireframeLane`, `GizmoLane`, one family each); `skybox/`, `ui/`.
  Each family folder holds its `registration.rs`; every family's agent is the one `LaneAgent`, and the
  chosen lane runs as the family's layer. What they build alike is in `util/` (`TargetPipeline`, `Block`, `camera_uniforms`,
  `target_state.rs` for depth and blending, `single_uniform_layout`): look there before writing a layout or a state.
- Device copies of assets are residencies (`crates/khora-data/src/residency/`: meshes, textures, materials, UI images on
  atlas pages, fonts on the text backends), made off the frame by the residency runner,
  read by a lane through its `#[resource]` inputs (`AssetStore`), never built by the lane; pass order is `register_pass!` (`crates/khora-data/src/render/frame_graph.rs`).
  A device copy nothing names sleeps, then is freed oldest first by `AssetEviction` (`LivenessConfig`), and a
  target out of room frees the sleeping copies first; a stored value's CPU bytes are shed once its device copies
  are made, unless a `CpuReaderRegistration` reads its kind. No VRAM budget is read in the data layer.
- Shaders: `crates/khora-infra/src/graphics/shader/shaders/` — `pipelines/` (entry points), `lib/` (`std`/`lighting`/`shadow`), `standalone/egui.wgsl` (the one raw string). `graphics/wgpu/pipeline_system/mod.rs` (the `PipelineSystem` backend) composes them via `naga_oil #import`.
- Backend: `crates/khora-infra/src/graphics/wgpu/` (`WgpuRenderSystem` into a window, `OffscreenRenderSystem` into textures read back, `WgpuDevice`).
- Render API traits: `crates/khora-core/src/renderer/`.

## Hard rules
- Never inline WGSL source as a Rust `const`/`static`. Shaders are `.wgsl` files under `crates/khora-infra/src/graphics/shader/shaders/` (`pipelines/` entry points, `lib/` reusable modules), embedded with `include_str!` and composed by the `PipelineSystem` backend (`khora-infra/src/graphics/wgpu/pipeline_system/mod.rs`) using `naga_oil` `#import`. Lanes resolve a pipeline **by name** (`khora::pipelines::grid`), never by handing over source.
  - **One exception, and it is the only one:** `EGUI_WGSL` in `khora-infra/src/graphics/shader/mod.rs` (its `.wgsl` file sits in the shaders tree with the others, under `standalone/`). Its consumer, the egui overlay, takes a raw string rather than a pipeline handle. No new `_WGSL` constant should appear — UI text is drawn by the UI lane through `khora::pipelines::ui_text` like any other pipeline.
- Every render technique is a `Lane` of a family, chosen via GORNA. The backend owns **no** render pipeline. A lane builds its pipelines per `TargetKey` (the target's colour and depth formats) in `prepare`, never from the surface format.
- **Exactly 4 bind groups** (Frame/Object/Material/Lighting). New lighting features add bindings to group 3, never a 5th group. Shadow bindings fixed at group-3 indices 1/2/3.
- WGSL only, no GLSL nor SPIR-V; never a runtime read of a shader file.
- **A GPU test takes its adapter from `test_adapter()` and holds `exclusive_gpu()`** (`khora-infra/src/graphics/wgpu/tests/gpu.rs`, and `tests/it/gpu_test.rs` for the integration binary) for as long as its device lives; across processes the nextest group `gpu` (`.config/nextest.toml`, 2 at a time) does the same. Several devices driven at once crash the Vulkan validation layer; validation and object labels stay on. Never turn validation off to dodge it.
- Which lights exist for a frame is decided once, by `khora_data::render::shining_lights`: RenderFlow, ShadowFlow and the IBL sun read it, so light index `i` means the same light everywhere. A light whose own `check` holds an Error, or whose world values are not finite, is not in it (it lights nothing, casts nothing; its problem is listed, its values kept) — never filter lights again in a lane.
- No `smoothstep` with edges an author can make equal (WGSL leaves `low >= high` undefined): write the fade out with a hard step for an empty span (`attenuation.wgsl`).
- **What the engine draws is pinned by reference images** (`crates/khora-sdk/tests/it/reference_images/` on WARP). A new render technique or a new input of a shader gets its place in a scene; run `cargo t -p khora-sdk reference_images` after touching a lane, a shader or the backend.
- GPU resources via typed IDs (`TextureId`, `BufferId`, `PipelineId`) — never raw wgpu handles in public APIs. No `unwrap()` on GPU paths.
- **One mesh vertex.** Every mesh is uploaded as `Mesh::VERTEX_ATTRIBUTES` (`khora-core/src/renderer/api/gpu_scene/mesh/mod.rs`): position, normal, UV, linear RGBA colour — 48 bytes, absent attributes filled (normal +Y, UV 0, colour white). Every mesh pipeline binds `Mesh::vertex_buffer_layout()`, or `Mesh::position_layout()` when its shader reads the position alone (shadow, wireframe): an attribute no shader reads is a Vulkan validation warning; never write a stride or an attribute list by hand. The WGSL mirror is `lib/std/vertex.wgsl`. The vertex colour multiplies the base colour (glTF). A future attribute that only some passes need (skin joints/weights, UV1) goes in a second vertex buffer, not in this one.
- **Every texture has its mip chain**, drawn on the GPU when `TextureOnGpu` makes it (`khora::pipelines::mip_downsample`, one render pass per level, exact box, `texture_on_gpu/mip_chain.rs`). A material slot reads its texture in a form (`TextureForm`: `Linear`, `Srgb` filtered in linear light, `Normal` renormalised), each its own copy with its own chain; never bind a view of one form's texture as another form, and never sample a material texture without mips.
- Decoders normalise: a glTF decoded as a `Mesh` is its default scene as one mesh (node transforms baked, strips/fans → lists, flat normals when NORMAL is absent).
- For any visual-design decision (editor look, debug viz style), use `/impeccable`.

Trace lane↔shader↔backend wiring before editing.

## Skills
- [`add-a-shader`](../skills/add-a-shader/SKILL.md) — add a `.wgsl` + pipeline (4-group budget).
- [`add-a-lane`](../skills/add-a-lane/SKILL.md) — add a render lane / strategy.
- [`debug-frame`](../skills/debug-frame/SKILL.md) — diagnose a render glitch / GORNA pick.
- [`run-the-engine`](../skills/run-the-engine/SKILL.md) · [`build-and-test`](../skills/build-and-test/SKILL.md) — verify.
- **`/impeccable`** (`audit`/`critique`/`polish`) — for any visual-style decision (debug viz, editor look).
