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

//! Forms: one source made in several aspects, each a copy of its own.
//!
//! `Tint` copies a pigment plain or glossy, each form a copy of its own.
//! `Steep` copies a dye raw or bright, the bright form derived from the raw
//! copy; its copies are made off the frame on an `Easel` while the runtime
//! holds the easel's channel, on the frame otherwise. `Soak` copies a stain as
//! `Steep` a dye, off the frame, its raw copy refused when the stain says so.
//! `Mural` copies a fresco a `Gallery` names, made on the pigments, dyes and
//! stains of its slots, each in the form its slot names. All of them make on an
//! `Atelier`, a resource recording every make and release: without it in the
//! runtime they have no target.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use khora_core::asset::{
    Asset, AssetHandle, AssetKind, AssetUUID, NamedAsset, NoLocalSource, Stored,
};
use khora_core::event::Channel;
use khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_core::residency::{DeviceClass, Form, Needed, Residency, ResidencyError};
use khora_core::script::{ErgonType, ScriptValue};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use super::super::registration::retire_copy;
use super::{assert_uses_agree, system};
use crate::assets::AssetEviction;
use crate::assets::{
    AssetReferenceRegistration, AssetStore, AssetValueRegistration, Restores, ARRIVALS_KEPT,
};
use crate::ecs::{
    AssetRef, ComponentProvenance, FieldKind, Observer, PackedField, PackedLayout,
    RuntimeComponentDecl, SemanticDomain, SystemContext, Transform, World,
};
use crate::gpu::tests::free_unnamed_at_once;
use crate::residency::{
    take_in_copies, Copies, CopyDevice, CopyRequest, MadeOffFrame, MadeWith, ResidencyLedger,
    ResidencyRegistration,
};

khora_core::register_asset_kind!(
    /// A test-only kind: a value made in two forms of its own.
    const PIGMENT = "residency_runner_pigment"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a value made in a base form and a form derived from it.
    const DYE = "residency_runner_dye"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a value something names, made on pigments and dyes in the forms it names.
    const FRESCO = "residency_runner_fresco"
);

/// A pigment: its label.
#[derive(Debug)]
struct Pigment {
    label: &'static str,
}

impl Stored for Pigment {}

impl Asset for Pigment {
    const KIND: AssetKind = PIGMENT;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

/// A dye: its label.
#[derive(Debug)]
struct Dye {
    label: &'static str,
}

impl Stored for Dye {}

impl Asset for Dye {
    const KIND: AssetKind = DYE;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

/// One slot of a fresco: the pigment or dye it is painted with, in the form it names.
#[derive(Debug, Clone, Copy)]
struct Slot {
    kind: AssetKind,
    uuid: AssetUUID,
    form: &'static str,
}

/// A fresco: its label and its slots.
#[derive(Debug)]
struct Fresco {
    label: &'static str,
    slots: Vec<Slot>,
}

impl Stored for Fresco {}

impl Asset for Fresco {
    const KIND: AssetKind = FRESCO;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.extend(
            self.slots
                .iter()
                .map(|slot| NamedAsset::asset(slot.uuid, slot.kind)),
        );
    }
}

inventory::submit!(AssetValueRegistration::of::<Pigment>());
inventory::submit!(AssetValueRegistration::of::<Dye>());
inventory::submit!(AssetValueRegistration::of::<Fresco>());

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Pigment>(
    "residency_runner_forms_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Dye>(
    "residency_runner_forms_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Fresco>(
    "residency_runner_forms_tests",
    crate::residency::Wanted::Named
));

/// A resource naming frescoes: what keeps them wanted.
#[derive(serde::Serialize)]
struct Gallery(Vec<AssetRef<Fresco>>);

inventory::submit! {
    AssetReferenceRegistration::resource::<Gallery>("ResidencyRunnerGallery")
}

/// A copy made in the atelier: its id there, the label of its source, its
/// form's label, and the id of the base copy it was derived from (none for a
/// copy made from its source).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stroke {
    id: u64,
    label: &'static str,
    form: &'static str,
    base: Option<u64>,
}

/// The device copy of a pigment.
#[derive(Debug)]
struct TintCopy(Stroke);

impl Stored for TintCopy {}

/// The device copy of a dye.
#[derive(Debug)]
struct SteepCopy(Stroke);

impl Stored for SteepCopy {}

/// The device copy of a fresco.
#[derive(Debug)]
struct MuralCopy(Stroke);

impl Stored for MuralCopy {}

/// What the atelier was asked, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// A copy was made by `residency`.
    Made {
        residency: &'static str,
        stroke: Stroke,
    },
    /// A copy was released by `residency`.
    Released {
        residency: &'static str,
        stroke: Stroke,
    },
}

/// A recording target: makes every copy, and logs every make and release.
#[derive(Debug, Default)]
struct Atelier {
    next_id: AtomicU64,
    events: Mutex<Vec<Event>>,
}

impl Atelier {
    /// Makes, for `residency`, the copy of the source labelled `label` in the form labelled `form`, on the base copy `base`.
    fn make(
        &self,
        residency: &'static str,
        label: &'static str,
        form: &'static str,
        base: Option<u64>,
    ) -> Stroke {
        let stroke = Stroke {
            id: self.next_id.fetch_add(1, Ordering::Relaxed) + 1,
            label,
            form,
            base,
        };
        self.events
            .lock_recovered()
            .push(Event::Made { residency, stroke });
        stroke
    }

    /// Records that `residency` released `stroke`.
    fn release(&self, residency: &'static str, stroke: Stroke) {
        self.events
            .lock_recovered()
            .push(Event::Released { residency, stroke });
    }

    /// Returns every copy `residency` made, in order.
    fn made_by(&self, residency: &'static str) -> Vec<Stroke> {
        self.events
            .lock_recovered()
            .iter()
            .filter_map(|event| match event {
                Event::Made {
                    residency: by,
                    stroke,
                } if *by == residency => Some(*stroke),
                _ => None,
            })
            .collect()
    }

    /// Returns every copy `residency` released, in order.
    fn released_by(&self, residency: &'static str) -> Vec<Stroke> {
        self.events
            .lock_recovered()
            .iter()
            .filter_map(|event| match event {
                Event::Released {
                    residency: by,
                    stroke,
                } if *by == residency => Some(*stroke),
                _ => None,
            })
            .collect()
    }
}

/// What every residency here makes on: the atelier.
struct Canvas<'a> {
    atelier: &'a Atelier,
}

/// Returns the canvas of a runtime holding an atelier and an asset store.
fn canvas(runtime: &Runtime) -> Option<Canvas<'_>> {
    runtime.resources.get::<AssetStore>()?;
    Some(Canvas {
        atelier: runtime.resources.get::<Atelier>()?,
    })
}

/// The finish of a pigment's copy: plain, its base, or glossy, a copy of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Finish {
    Plain,
    Glossy,
}

impl Form for Finish {
    const BASE: Self = Finish::Plain;
    const ALL: &'static [Self] = &[Finish::Plain, Finish::Glossy];

    fn label(self) -> &'static str {
        match self {
            Finish::Plain => "",
            Finish::Glossy => "glossy",
        }
    }
}

/// The strength of a dye's copy: raw, its base, or bright, made from the raw copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Strength {
    Raw,
    Bright,
}

impl Form for Strength {
    const BASE: Self = Strength::Raw;
    const ALL: &'static [Self] = &[Strength::Raw, Strength::Bright];

    fn label(self) -> &'static str {
        match self {
            Strength::Raw => "",
            Strength::Bright => "bright",
        }
    }
}

/// A test-only device whose copies are made off the frame: its kind of work reaches the atelier.
struct Easel;

impl CopyDevice for Easel {
    type Reach<'a> = &'a Atelier;
    const CLASS: DeviceClass = DeviceClass::Other;
}

/// A pigment in the atelier: copied plain or glossy, in each form a dependent needs.
struct Tint;

impl Residency for Tint {
    const NAME: &'static str = "residency_runner_tint";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Pigment;
    type Resident = TintCopy;
    type Form = Finish;
    type Target<'a> = Canvas<'a>;

    fn target(runtime: &Runtime) -> Option<Canvas<'_>> {
        canvas(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        pigment: &Pigment,
        finish: Finish,
        canvas: &mut Canvas<'_>,
    ) -> Result<TintCopy, ResidencyError> {
        Ok(TintCopy(canvas.atelier.make(
            Self::NAME,
            pigment.label,
            finish.label(),
            None,
        )))
    }

    fn release(copy: &TintCopy, canvas: &mut Canvas<'_>) {
        canvas.atelier.release(Self::NAME, copy.0);
    }
}

crate::register_residency!(Tint, wanted = Dependency);

/// A dye in the atelier: copied raw from the dye, or derived bright from its raw copy.
struct Steep;

impl Residency for Steep {
    const NAME: &'static str = "residency_runner_steep";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Dye;
    type Resident = SteepCopy;
    type Form = Strength;
    type Target<'a> = Canvas<'a>;

    fn target(runtime: &Runtime) -> Option<Canvas<'_>> {
        canvas(runtime)
    }

    /// Makes a copy from the dye, recording no base: a bright copy made this
    /// way is one never derived from its raw copy.
    fn make(
        _uuid: khora_core::asset::AssetUUID,
        dye: &Dye,
        strength: Strength,
        canvas: &mut Canvas<'_>,
    ) -> Result<SteepCopy, ResidencyError> {
        Ok(SteepCopy(canvas.atelier.make(
            Self::NAME,
            dye.label,
            strength.label(),
            None,
        )))
    }

    fn derives(strength: Strength, _runtime: &Runtime) -> Option<Strength> {
        match strength {
            Strength::Raw => None,
            Strength::Bright => Some(Strength::Raw),
        }
    }

    /// Derives the copy in `strength` from `raw`, recording the raw copy it was given.
    fn derive(
        _uuid: khora_core::asset::AssetUUID,
        raw: &SteepCopy,
        strength: Strength,
        canvas: &mut Canvas<'_>,
    ) -> Result<SteepCopy, ResidencyError> {
        Ok(SteepCopy(canvas.atelier.make(
            Self::NAME,
            raw.0.label,
            strength.label(),
            Some(raw.0.id),
        )))
    }

    fn release(copy: &SteepCopy, canvas: &mut Canvas<'_>) {
        canvas.atelier.release(Self::NAME, copy.0);
    }
}

impl MadeOffFrame for Steep {
    type Device = Easel;

    fn copy_target<'a>(reach: &&'a Atelier, _copies: Copies<'a>) -> Canvas<'a> {
        Canvas { atelier: reach }
    }
}

crate::register_residency!(Steep, wanted = Dependency, off_frame = Easel);

khora_core::register_asset_kind!(
    /// A test-only kind: a value made in a base form and a form derived from it, whose base make may be refused.
    const STAIN = "residency_runner_stain"
);

/// A stain: its label, and whether the atelier refuses to make its raw copy.
#[derive(Debug)]
struct Stain {
    label: &'static str,
    refused: bool,
}

impl Stored for Stain {}

impl Asset for Stain {
    const KIND: AssetKind = STAIN;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

inventory::submit!(AssetValueRegistration::of::<Stain>());

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Stain>(
    "residency_runner_forms_tests",
    crate::residency::Wanted::Named
));

/// The device copy of a stain.
#[derive(Debug)]
struct SoakCopy(Stroke);

impl Stored for SoakCopy {}

/// A stain in the atelier, off the frame on the easel: copied raw from the
/// stain, refused when the stain says so, or derived bright from its raw copy.
struct Soak;

impl Residency for Soak {
    const NAME: &'static str = "residency_runner_soak";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Stain;
    type Resident = SoakCopy;
    type Form = Strength;
    type Target<'a> = Canvas<'a>;

    fn target(runtime: &Runtime) -> Option<Canvas<'_>> {
        canvas(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        stain: &Stain,
        strength: Strength,
        canvas: &mut Canvas<'_>,
    ) -> Result<SoakCopy, ResidencyError> {
        if stain.refused {
            return Err(ResidencyError::refused(
                Self::NAME,
                format!("`{}` does not take", stain.label),
            ));
        }
        Ok(SoakCopy(canvas.atelier.make(
            Self::NAME,
            stain.label,
            strength.label(),
            None,
        )))
    }

    fn derives(strength: Strength, _runtime: &Runtime) -> Option<Strength> {
        match strength {
            Strength::Raw => None,
            Strength::Bright => Some(Strength::Raw),
        }
    }

    fn derive(
        _uuid: khora_core::asset::AssetUUID,
        raw: &SoakCopy,
        strength: Strength,
        canvas: &mut Canvas<'_>,
    ) -> Result<SoakCopy, ResidencyError> {
        Ok(SoakCopy(canvas.atelier.make(
            Self::NAME,
            raw.0.label,
            strength.label(),
            Some(raw.0.id),
        )))
    }

    fn release(copy: &SoakCopy, canvas: &mut Canvas<'_>) {
        canvas.atelier.release(Self::NAME, copy.0);
    }
}

impl MadeOffFrame for Soak {
    type Device = Easel;

    fn copy_target<'a>(reach: &&'a Atelier, _copies: Copies<'a>) -> Canvas<'a> {
        Canvas { atelier: reach }
    }
}

crate::register_residency!(Soak, wanted = Dependency, off_frame = Easel);

/// A fresco in the atelier: copied for what a gallery names, on its slots in their forms.
struct Mural;

impl Residency for Mural {
    const NAME: &'static str = "residency_runner_mural";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Fresco;
    type Resident = MuralCopy;
    type Form = ();
    type Target<'a> = Canvas<'a>;

    fn target(runtime: &Runtime) -> Option<Canvas<'_>> {
        canvas(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        fresco: &Fresco,
        _form: (),
        canvas: &mut Canvas<'_>,
    ) -> Result<MuralCopy, ResidencyError> {
        Ok(MuralCopy(canvas.atelier.make(
            Self::NAME,
            fresco.label,
            "",
            None,
        )))
    }

    fn needs(fresco: &Fresco, out: &mut Vec<Needed>) {
        out.extend(
            fresco
                .slots
                .iter()
                .map(|slot| Needed::in_form(slot.kind, slot.uuid, slot.form)),
        );
    }

    fn release(copy: &MuralCopy, canvas: &mut Canvas<'_>) {
        canvas.atelier.release(Self::NAME, copy.0);
    }
}

crate::register_residency!(Mural, wanted = Named, after = [Tint::NAME, Steep::NAME]);

/// The slot painted with the pigment `uuid`, in the form labelled `form`.
fn pigment_in(uuid: AssetUUID, form: &'static str) -> Slot {
    Slot {
        kind: PIGMENT,
        uuid,
        form,
    }
}

/// The slot painted with the dye `uuid`, in the form labelled `form`.
fn dye_in(uuid: AssetUUID, form: &'static str) -> Slot {
    Slot {
        kind: DYE,
        uuid,
        form,
    }
}

/// A world and a runtime holding the asset store, the reserve, an atelier and a gallery, run as the scheduler runs them.
struct Exhibition {
    store: AssetStore,
    reserve: Reserve,
    runtime: Runtime,
    world: World,
}

impl Exhibition {
    /// An exhibition whose gallery names `hung`, its dyes steeped on the frame.
    fn new(hung: &[AssetUUID]) -> Self {
        let store = AssetStore::new();
        let reserve = Reserve::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime.resources.insert(reserve.clone());
        runtime.resources.insert(Atelier::default());
        runtime.resources.insert(Gallery(
            hung.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        ));
        free_unnamed_at_once(&mut runtime);
        Self {
            store,
            reserve,
            runtime,
            world: World::new(),
        }
    }

    /// An exhibition whose gallery names `hung`, holding the easel's channel: its dyes are steeped off the frame.
    fn with_easel(hung: &[AssetUUID]) -> Self {
        let mut show = Self::new(hung);
        show.runtime
            .resources
            .insert(CopyRequest::<Easel>::channel());
        show
    }

    fn atelier(&self) -> &Atelier {
        self.runtime
            .resources
            .get::<Atelier>()
            .expect("the exhibition holds an atelier")
    }

    /// Makes the gallery name `hung`, and nothing else.
    fn hang_only(&mut self, hung: &[AssetUUID]) {
        self.runtime.resources.insert(Gallery(
            hung.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        ));
    }

    /// Runs the data system `name` once: handed the tick of its last run, its writes stamped with this one.
    fn run(&mut self, name: &'static str) {
        let observer = Observer::DataSystem(name);
        let ctx = SystemContext {
            since: self.world.observer_last_seen(observer),
            resumed: self.world.observer_resumes(observer),
            scope: None,
        };
        let tick = self.world.begin_run();
        let mut deck = OutputDeck::new();
        (system(name).run)(&mut self.world, &self.runtime, &mut deck, ctx);
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
        self.assert_uses_agree();
    }

    /// One frame of the residencies, in their order: pigments, dyes, then frescoes.
    fn frame(&mut self) {
        self.run(Tint::NAME);
        self.run(Steep::NAME);
        self.run(Mural::NAME);
    }

    /// Runs `count` frames.
    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    /// The end-of-frame maintenance, by a fresh eviction.
    fn maintenance(&self) {
        AssetEviction::new().tick(&self.world, &self.runtime);
        self.assert_uses_agree();
    }

    /// Asserts that the uses count of every ledger of the exhibition equals its recount.
    fn assert_uses_agree(&self) {
        assert_uses_agree::<Tint>(&self.store);
        assert_uses_agree::<Steep>(&self.store);
        assert_uses_agree::<Soak>(&self.store);
        assert_uses_agree::<Mural>(&self.store);
    }

    /// Lands a pigment labelled `label` under `uuid`.
    fn paint(&self, uuid: AssetUUID, label: &'static str) {
        self.store
            .store::<Pigment>()
            .write()
            .expect("the pigment store")
            .insert(uuid, AssetHandle::new(Pigment { label }));
    }

    /// Takes the pigment held under `uuid` out of the store.
    fn scrape(&self, uuid: AssetUUID) {
        self.store
            .store::<Pigment>()
            .write()
            .expect("the pigment store")
            .remove(&uuid);
    }

    /// Lands a dye labelled `label` under `uuid`.
    fn steep(&self, uuid: AssetUUID, label: &'static str) {
        self.store
            .store::<Dye>()
            .write()
            .expect("the dye store")
            .insert(uuid, AssetHandle::new(Dye { label }));
    }

    /// Lands a fresco labelled `label`, painted with `slots`, under `uuid`.
    fn hang(&self, uuid: AssetUUID, label: &'static str, slots: &[Slot]) {
        self.store
            .store::<Fresco>()
            .write()
            .expect("the fresco store")
            .insert(
                uuid,
                AssetHandle::new(Fresco {
                    label,
                    slots: slots.to_vec(),
                }),
            );
    }

    /// The copy the store holds under `uuid` for a pigment.
    fn tint(&self, uuid: AssetUUID) -> Option<Stroke> {
        self.store
            .store::<TintCopy>()
            .read_recovered()
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// The copy the store holds under `uuid` for a dye.
    fn steeped(&self, uuid: AssetUUID) -> Option<Stroke> {
        self.store
            .store::<SteepCopy>()
            .read_recovered()
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// The copy the store holds under `uuid` for a fresco.
    fn mural(&self, uuid: AssetUUID) -> Option<Stroke> {
        self.store
            .store::<MuralCopy>()
            .read_recovered()
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// The generation of the pigment copy held under `uuid`.
    fn tint_generation(&self, uuid: AssetUUID) -> u64 {
        self.store
            .store::<TintCopy>()
            .read_recovered()
            .generation(&uuid)
            .expect("the store holds the pigment copy")
    }

    /// The generation of the dye copy held under `uuid`.
    fn steeped_generation(&self, uuid: AssetUUID) -> u64 {
        self.store
            .store::<SteepCopy>()
            .read_recovered()
            .generation(&uuid)
            .expect("the store holds the dye copy")
    }

    /// Returns whether the fresco `uuid`'s copy was made from its stored fresco
    /// on exactly the copies `with`, in either order (at most two).
    fn mural_made_on(&self, uuid: AssetUUID, with: &[(AssetUUID, u64)]) -> bool {
        let generation = self
            .store
            .store::<Fresco>()
            .read_recovered()
            .generation(&uuid)
            .expect("the store holds the fresco");
        let ledger = self.store.ledger::<ResidencyLedger<Mural>>();
        let made = ledger.lineage.made.lock_recovered();
        let forward: MadeWith = with.to_vec();
        let mut backward = forward.clone();
        backward.reverse();
        made.is_current(&uuid, generation, &forward)
            || made.is_current(&uuid, generation, &backward)
    }

    /// Takes every request the runner filed on the easel, as the easel's kind of work does.
    fn filed(&self) -> Vec<CopyRequest<Easel>> {
        self.runtime
            .resources
            .get::<Channel<CopyRequest<Easel>>>()
            .expect("the exhibition holds the easel's channel")
            .drain()
    }

    /// Makes `requests` off the frame on the atelier, then lands them as the next boundary does.
    fn fire(&self, requests: Vec<CopyRequest<Easel>>) {
        let reach: &Atelier = self.atelier();
        let mut staging = Staging::new();
        for request in requests {
            let (made, lease) = request.make(&self.store, &reach);
            match lease {
                Some(lease) => staging.stage_while(made, lease),
                None => staging.stage(made),
            }
        }
        self.reserve.receive(staging);
        take_in_copies(&self.runtime);
        self.assert_uses_agree();
    }
}

/// Spawns, in `show`'s world, an entity whose script field names the fresco `fresco`.
///
/// What names it is a component, read only when written: no resource names
/// it, so nothing reads it again on its own.
fn name_in_a_script_field(show: &mut Exhibition, fresco: AssetUUID) {
    let ty = ErgonType::Optional(Box::new(ErgonType::Asset(FRESCO)));
    let layout = PackedLayout::typed(
        vec![PackedField {
            name: "fresco".to_owned(),
            kind: FieldKind::of(&ty),
            default: ScriptValue::Null,
        }],
        vec![ty],
    )
    .expect("a valid layout");
    let holder = show
        .world
        .register_runtime_component(RuntimeComponentDecl {
            name: "ResidencyRunnerFrescoHolder".to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("`FrescoHolder` registers");
    let entity = show.world.spawn(Transform::identity());
    show.world
        .add_runtime_component(
            entity,
            holder,
            &ScriptValue::Struct(vec![(
                "fresco".to_owned(),
                ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                    khora_core::asset::NamedAsset::asset(fresco, FRESCO),
                )),
            )]),
        )
        .expect("`FrescoHolder` attaches");
}

/// Lands in `show` a stain labelled `label` under `uuid`, whose raw copy the atelier refuses when `refused`.
fn stain(show: &Exhibition, uuid: AssetUUID, label: &'static str, refused: bool) {
    show.store
        .store::<Stain>()
        .write_recovered()
        .insert(uuid, AssetHandle::new(Stain { label, refused }));
}

/// The slot painted with the stain `uuid`, in the form labelled `form`.
fn stain_in(uuid: AssetUUID, form: &'static str) -> Slot {
    Slot {
        kind: STAIN,
        uuid,
        form,
    }
}

/// The copy `show`'s store holds under `uuid` for a stain.
fn soaked(show: &Exhibition, uuid: AssetUUID) -> Option<Stroke> {
    show.store
        .store::<SoakCopy>()
        .read_recovered()
        .get(&uuid)
        .map(|copy| copy.0)
}

/// Runs the stains' residency then the frescoes', and makes and lands what they filed on the easel.
fn soak_cycle(show: &mut Exhibition) {
    show.run(Soak::NAME);
    show.run(Mural::NAME);
    let filed = show.filed();
    show.fire(filed);
}

/// **A residency of one form keeps its copy under its source's uuid.**
///
/// A form-less copy is the base form's, whose uuid is the source's own:
/// meshes and every residency of one form keep their copies where they were.
#[test]
fn a_residency_of_one_form_keeps_its_copy_under_the_source_uuid() {
    let fresco = AssetUUID::new();
    let mut show = Exhibition::new(&[fresco]);
    show.hang(fresco, "bare wall", &[]);
    show.frames(2);

    assert_eq!(
        AssetUUID::form_of(fresco, <() as Form>::BASE.label()),
        fresco,
        "the base form's copy is kept under the source's uuid"
    );
    let copy = show.mural(fresco).expect("the fresco's copy is made");
    assert_eq!(copy.label, "bare wall");
    assert_eq!(
        show.store.store::<MuralCopy>().read_recovered().len(),
        1,
        "one copy, under the fresco's uuid"
    );
}

/// **Two forms of one source are two copies.**
///
/// A fresco needing a pigment plain and glossy has the pigment made twice,
/// once per form: the plain copy under the pigment's uuid, the glossy one
/// under the uuid of its form.
#[test]
fn two_forms_of_one_source_are_two_copies() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    show.hang(
        fresco,
        "sunset",
        &[pigment_in(pigment, ""), pigment_in(pigment, "glossy")],
    );
    show.frames(4);

    let plain = show.tint(pigment).expect("the plain copy is made");
    let glossy = show
        .tint(AssetUUID::form_of(pigment, "glossy"))
        .expect("the glossy copy is made under its form's uuid");
    assert_eq!((plain.label, plain.form), ("ochre", ""));
    assert_eq!((glossy.label, glossy.form), ("ochre", "glossy"));
    assert_ne!(plain.id, glossy.id, "two copies");
    assert_eq!(
        show.atelier().made_by(Tint::NAME).len(),
        2,
        "two makes, one per form"
    );
    assert_eq!(show.store.store::<TintCopy>().read_recovered().len(), 2);
}

/// **A dependent names the form it needs.**
///
/// A fresco needing a pigment glossy only is made on the glossy copy, under
/// its form's uuid; the plain form, needed by nothing, is never made.
#[test]
fn a_dependent_names_the_form_it_needs() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    show.hang(fresco, "sunset", &[pigment_in(pigment, "glossy")]);
    show.frames(4);

    show.mural(fresco).expect("the fresco's copy is made");
    assert!(
        show.mural_made_on(fresco, &[(glossy, show.tint_generation(glossy))]),
        "the fresco is made on the glossy copy"
    );
    let ledger = show.store.ledger::<ResidencyLedger<Mural>>();
    assert!(ledger.depends_on(&glossy));
    assert!(
        !ledger.depends_on(&pigment),
        "the fresco does not depend on the plain copy"
    );
    assert_eq!(show.tint(pigment), None, "no plain copy is made");
}

/// **One source needed in two forms is two dependencies.**
#[test]
fn a_dependent_needing_one_source_in_two_forms_is_made_on_both_copies() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    show.hang(
        fresco,
        "sunset",
        &[pigment_in(pigment, ""), pigment_in(pigment, "glossy")],
    );
    show.frames(4);

    show.mural(fresco).expect("the fresco's copy is made");
    assert!(
        show.mural_made_on(
            fresco,
            &[
                (pigment, show.tint_generation(pigment)),
                (glossy, show.tint_generation(glossy)),
            ]
        ),
        "the fresco is made on both copies of the pigment"
    );
}

/// **One form needed twice is one dependency.**
#[test]
fn one_form_needed_twice_is_one_dependency() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    show.hang(
        fresco,
        "sunset",
        &[pigment_in(pigment, "glossy"), pigment_in(pigment, "glossy")],
    );
    show.frames(4);

    show.mural(fresco).expect("the fresco's copy is made");
    assert!(
        show.mural_made_on(fresco, &[(glossy, show.tint_generation(glossy))]),
        "the glossy copy is one dependency"
    );
    assert_eq!(show.atelier().made_by(Tint::NAME).len(), 1, "made once");
}

/// **Dependents needing one form share its copy.**
#[test]
fn two_dependents_needing_one_form_share_its_copy() {
    let (pigment, dawn, dusk) = (AssetUUID::new(), AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[dawn, dusk]);
    show.paint(pigment, "ochre");
    show.hang(dawn, "dawn", &[pigment_in(pigment, "glossy")]);
    show.hang(dusk, "dusk", &[pigment_in(pigment, "glossy")]);
    show.frames(4);

    let generation = show.tint_generation(glossy);
    assert!(show.mural_made_on(dawn, &[(glossy, generation)]));
    assert!(show.mural_made_on(dusk, &[(glossy, generation)]));
    assert_eq!(
        show.atelier().made_by(Tint::NAME).len(),
        1,
        "one glossy copy"
    );
}

/// **A derived form is made after its base, in one run, on the frame.**
///
/// The bright form is made on the raw one: the run that makes a dye's first
/// copy makes the raw copy first, then the bright copy on it.
#[test]
fn a_derived_form_is_made_after_its_base_in_one_run() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);

    let mut first_run = None;
    for _ in 0..4 {
        show.run(Tint::NAME);
        let before = show.atelier().made_by(Steep::NAME).len();
        show.run(Steep::NAME);
        let made = show.atelier().made_by(Steep::NAME);
        if made.len() > before {
            first_run = Some(made[before..].to_vec());
            break;
        }
        show.run(Mural::NAME);
    }
    let first_run = first_run.expect("the dye is made within four frames");
    assert_eq!(
        first_run.len(),
        2,
        "one run makes both forms: {first_run:?}"
    );
    let (raw, bright) = (first_run[0], first_run[1]);
    assert_eq!((raw.form, bright.form), ("", "bright"), "the base first");
    assert_eq!(
        bright.base,
        Some(raw.id),
        "the bright copy is made on the raw one"
    );

    show.run(Mural::NAME);
    show.frames(2);
    assert_eq!(
        show.steeped(dye),
        Some(raw),
        "the raw copy is under the dye's uuid"
    );
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    assert_eq!(show.steeped(bright_uuid), Some(bright));
    assert!(show.mural_made_on(
        fresco,
        &[(bright_uuid, show.steeped_generation(bright_uuid))]
    ));
}

/// **A derived form made off the frame is made on its base, in its base's pass.**
///
/// The raw copy is filed; the bright one, waiting on it, is never filed: the
/// raw copy's pass chains it, derived from the raw copy made there, and both
/// land at the same boundary, the bright one current on the raw copy landed.
#[test]
fn a_derived_form_off_the_frame_is_made_on_its_base_in_its_bases_pass() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::with_easel(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);

    let mut raw_filed = 0;
    for _ in 0..8 {
        show.frame();
        let requests = show.filed();
        for request in &requests {
            assert_ne!(
                request.uuid, bright_uuid,
                "the bright copy is chained in its base's pass, never filed"
            );
            raw_filed += usize::from(request.uuid == dye);
        }
        show.fire(requests);
        assert_eq!(
            show.steeped(dye).is_some(),
            show.steeped(bright_uuid).is_some(),
            "the bright copy lands at the boundary its raw copy lands at"
        );
        if show.steeped(bright_uuid).is_some() {
            break;
        }
    }
    assert_eq!(raw_filed, 1, "the raw copy is filed once");

    let raw = show.steeped(dye).expect("the raw copy landed");
    let bright = show
        .steeped(bright_uuid)
        .expect("the bright copy landed under its form's uuid");
    assert_eq!(bright.form, "bright");
    assert_eq!(
        bright.base,
        Some(raw.id),
        "the bright copy is derived from the raw copy made in its pass"
    );
    for made in show.atelier().made_by(Steep::NAME) {
        if made.form == "bright" {
            assert!(
                made.base.is_some(),
                "no bright copy is made from its dye: {made:?}"
            );
        }
    }
    let dye_generation = show
        .store
        .store::<Dye>()
        .read_recovered()
        .generation(&dye)
        .expect("the store holds the dye");
    assert!(
        show.store
            .ledger::<ResidencyLedger<Steep>>()
            .lineage
            .made
            .lock_recovered()
            .is_current(
                &bright_uuid,
                dye_generation,
                &vec![(dye, show.steeped_generation(dye))]
            ),
        "the bright copy is current on the raw copy's landed generation"
    );
    show.frame();
    show.mural(fresco)
        .expect("the fresco, made on the frame, is made on the bright copy");
}

/// **A derived form is derived from its base copy in the store, never made from its source.**
///
/// On the frame, the run that makes the dye's raw copy derives the bright
/// one from it: the copy it is handed is the raw copy the store holds.
#[test]
fn a_derived_form_is_derived_from_the_base_copy_in_the_store_on_the_frame() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);

    show.frames(2);

    let raw = show.steeped(dye).expect("the raw copy is made");
    let bright = show.steeped(bright_uuid).expect("the bright copy is made");
    assert_eq!(
        bright.base,
        Some(raw.id),
        "derived from the raw copy the store holds"
    );
    for made in show.atelier().made_by(Steep::NAME) {
        if made.form == "bright" {
            assert!(
                made.base.is_some(),
                "no bright copy is made from its dye: {made:?}"
            );
        }
    }
}

/// **A derived request finding another base copy in the store makes nothing.**
///
/// Off the frame, the bright copy is filed by its runner on the raw copy the
/// store holds, at one generation: the fresco is hung again on the bright
/// form once the raw copy is in the store. Made while the store holds the raw
/// copy at another generation, nothing is derived: a request derives only
/// from the copy it was filed on, which the same request, made on that copy,
/// is derived from.
#[test]
fn a_derived_request_finding_another_base_copy_in_the_store_makes_nothing() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::with_easel(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "")]);
    for _ in 0..8 {
        show.frame();
        let requests = show.filed();
        show.fire(requests);
    }
    assert!(
        show.steeped(dye).is_some() && show.mural(fresco).is_some(),
        "the premise: the fresco is made on the dye's raw copy"
    );

    show.hang(fresco, "night", &[dye_in(dye, "bright")]);
    let mut bright_request = None;
    for _ in 0..8 {
        show.frame();
        let mut requests = show.filed();
        let bright = requests
            .iter()
            .position(|request| request.uuid == bright_uuid);
        if let Some(at) = bright {
            bright_request = Some(requests.swap_remove(at));
            show.fire(requests);
            break;
        }
        show.fire(requests);
    }
    let filed = bright_request.expect("the bright copy is filed once its raw copy landed");
    let raw_generation = show.steeped_generation(dye);
    assert_eq!(
        filed.with,
        vec![(dye, raw_generation)],
        "the premise: filed on the raw copy the store holds"
    );
    let dye_generation = show
        .store
        .store::<Dye>()
        .read_recovered()
        .generation(&dye)
        .expect("the store holds the dye");

    let made_before = show.atelier().made_by(Steep::NAME).len();
    let on_another =
        CopyRequest::<Easel>::of::<Steep>(bright_uuid, dye_generation, vec![(dye, u64::MAX)])
            .on_base(Some(dye));
    show.fire(vec![on_another]);
    assert_eq!(
        show.atelier().made_by(Steep::NAME).len(),
        made_before,
        "nothing is derived from a raw copy the request was not filed on"
    );
    assert_eq!(show.steeped(bright_uuid), None, "no bright copy lands");

    show.fire(vec![filed]);
    let raw = show.steeped(dye).expect("the raw copy is held");
    let derived: Vec<Stroke> = show
        .atelier()
        .made_by(Steep::NAME)
        .into_iter()
        .filter(|made| made.form == "bright")
        .collect();
    assert_eq!(
        derived.len(),
        1,
        "the request on the raw copy held is derived: {derived:?}"
    );
    assert_eq!(
        derived[0].base,
        Some(raw.id),
        "derived from the raw copy it was filed on"
    );
}

/// **A repainted source remakes every form of it.**
#[test]
fn a_repainted_source_remakes_every_form_of_it() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    show.hang(
        fresco,
        "sunset",
        &[pigment_in(pigment, ""), pigment_in(pigment, "glossy")],
    );
    show.frames(4);
    let old_plain = show.tint(pigment).expect("the plain copy is made");
    let old_glossy = show.tint(glossy).expect("the glossy copy is made");

    show.paint(pigment, "umber");
    show.frames(4);

    assert_eq!(show.tint(pigment).map(|copy| copy.label), Some("umber"));
    assert_eq!(
        show.tint(glossy).map(|copy| copy.label),
        Some("umber"),
        "the glossy copy is made again from the repainted pigment"
    );
    assert!(
        show.mural_made_on(
            fresco,
            &[
                (pigment, show.tint_generation(pigment)),
                (glossy, show.tint_generation(glossy)),
            ]
        ),
        "the fresco is made again on both new copies"
    );
    show.maintenance();
    let released = show.atelier().released_by(Tint::NAME);
    assert!(
        released.contains(&old_plain),
        "the old plain copy is released"
    );
    assert!(
        released.contains(&old_glossy),
        "the old glossy copy is released"
    );
}

/// **A repainted source remakes its derived form on its new base.**
#[test]
fn a_repainted_source_remakes_its_derived_form_on_its_new_base() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);
    show.frames(4);
    show.steeped(bright_uuid).expect("the bright copy is made");

    show.steep(dye, "woad");
    show.frames(4);

    let raw = show.steeped(dye).expect("the raw copy is made again");
    let bright = show
        .steeped(bright_uuid)
        .expect("the bright copy is made again");
    assert_eq!((raw.label, bright.label), ("woad", "woad"));
    assert_eq!(bright.base, Some(raw.id), "made on the new raw copy");
}

/// **A source read by a resync remakes every form of it.**
///
/// More repaints than the journal keeps are read as a resync, which wakes
/// every form copy of every source, as the arrivals do.
#[test]
fn a_source_read_by_a_resync_remakes_every_form_of_it() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    show.hang(fresco, "sunset", &[pigment_in(pigment, "glossy")]);
    show.frames(4);
    show.tint(glossy).expect("the glossy copy is made");

    for _ in 0..=ARRIVALS_KEPT {
        show.paint(pigment, "umber");
    }
    show.frames(4);

    assert_eq!(show.tint(glossy).map(|copy| copy.label), Some("umber"));
}

/// **A source gone takes off every form of it, in one run.**
#[test]
fn a_source_gone_takes_off_every_form_of_it() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    show.hang(
        fresco,
        "sunset",
        &[pigment_in(pigment, ""), pigment_in(pigment, "glossy")],
    );
    show.frames(4);
    let plain = show.tint(pigment).expect("the plain copy is made");
    let shiny = show.tint(glossy).expect("the glossy copy is made");

    show.scrape(pigment);
    show.run(Tint::NAME);

    assert_eq!(show.tint(pigment), None);
    assert_eq!(
        show.tint(glossy),
        None,
        "the glossy copy goes with its source"
    );
    show.maintenance();
    let released = show.atelier().released_by(Tint::NAME);
    assert!(released.contains(&plain) && released.contains(&shiny));
}

/// **A base form its derived form needs is not evicted.**
///
/// Nothing but the bright form needs the raw one: the eviction counts the
/// residency's own copies among what keeps a copy wanted.
#[test]
fn a_base_form_its_derived_form_needs_is_not_evicted() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);
    show.frames(4);
    let raw = show.steeped(dye).expect("the raw copy is made");
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let bright = show.steeped(bright_uuid).expect("the bright copy is made");
    assert!(
        !show
            .store
            .ledger::<ResidencyLedger<Mural>>()
            .depends_on(&dye),
        "the fresco needs only the bright copy"
    );

    for _ in 0..3 {
        show.maintenance();
        show.frame();
    }

    assert_eq!(show.steeped(dye), Some(raw), "the raw copy is kept");
    assert_eq!(show.steeped(bright_uuid), Some(bright));
    assert!(
        show.atelier().released_by(Steep::NAME).is_empty(),
        "no copy of the dye is released"
    );
}

/// **A base form goes once no form made from it is needed.**
#[test]
fn a_base_form_goes_with_the_last_form_made_from_it() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);
    show.frames(4);
    let raw = show.steeped(dye).expect("the raw copy is made");
    let bright = show.steeped(bright_uuid).expect("the bright copy is made");

    show.hang_only(&[]);
    for _ in 0..4 {
        show.maintenance();
    }

    assert_eq!(show.steeped(bright_uuid), None);
    assert_eq!(
        show.steeped(dye),
        None,
        "the raw copy goes once nothing is made from it"
    );
    let released = show.atelier().released_by(Steep::NAME);
    assert!(released.contains(&raw) && released.contains(&bright));
}

/// **A base form gone unbinds its derived forms.**
///
/// The bright copy is made on the raw one; once the raw copy is taken off,
/// the bright copy, and the fresco made on it, are taken off at once: nothing
/// stays bound to a copy the maintenance releases.
#[test]
fn a_base_form_gone_unbinds_its_derived_forms() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);
    show.frames(4);
    let raw = show.steeped(dye).expect("the raw copy is made");
    let bright = show.steeped(bright_uuid).expect("the bright copy is made");
    let mural = show.mural(fresco).expect("the fresco's copy is made");

    retire_copy::<Steep>(&show.store, dye);

    assert_eq!(show.steeped(dye), None);
    assert_eq!(
        show.steeped(bright_uuid),
        None,
        "the bright copy goes with the raw copy it was made on"
    );
    assert_eq!(
        show.mural(fresco),
        None,
        "the fresco goes with the bright copy it was made on"
    );
    show.maintenance();
    let released = show.atelier().released_by(Steep::NAME);
    assert!(released.contains(&raw) && released.contains(&bright));
    assert!(show.atelier().released_by(Mural::NAME).contains(&mural));
}

/// **A form asked before its source landed is made once the source lands.**
///
/// A fresco named by an entity needs a pigment glossy before the pigment is
/// decoded: it waits on the glossy copy, which the pigment's landing must
/// wake, as it wakes the plain copy a dependent waits on.
#[test]
fn a_form_asked_before_its_source_landed_is_made_once_it_lands() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[]);
    show.hang(fresco, "sunset", &[pigment_in(pigment, "glossy")]);
    name_in_a_script_field(&mut show, fresco);
    show.frames(2);
    assert_eq!(show.mural(fresco), None, "the fresco waits for its pigment");

    show.paint(pigment, "ochre");
    show.frames(4);

    assert!(
        show.tint(glossy).is_some(),
        "the glossy copy is made once the pigment lands"
    );
    show.mural(fresco)
        .expect("the fresco is made on the glossy copy");
}

/// **A form whose source went and came back is made again for the dependent waiting on it.**
#[test]
fn a_form_whose_source_came_back_is_made_again() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[]);
    show.paint(pigment, "ochre");
    show.hang(fresco, "sunset", &[pigment_in(pigment, "glossy")]);
    name_in_a_script_field(&mut show, fresco);
    show.frames(4);
    show.mural(fresco).expect("the fresco is made");

    show.scrape(pigment);
    show.frames(2);
    assert_eq!(show.tint(glossy), None);
    show.paint(pigment, "umber");
    show.frames(4);

    assert_eq!(
        show.tint(glossy).map(|copy| copy.label),
        Some("umber"),
        "the glossy copy is made from the pigment that came back"
    );
    show.mural(fresco)
        .expect("the fresco is made again on the glossy copy");
}

/// **A form copy evicted leaves no record of its form.**
///
/// Once nothing names the fresco, the eviction takes off the bright and
/// glossy copies; the ledgers keep no form of a copy that is gone.
#[test]
fn a_form_copy_evicted_leaves_no_record_of_its_form() {
    let (dye, pigment, fresco) = (AssetUUID::new(), AssetUUID::new(), AssetUUID::new());
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.paint(pigment, "ochre");
    show.hang(
        fresco,
        "night",
        &[dye_in(dye, "bright"), pigment_in(pigment, "glossy")],
    );
    show.frames(4);
    show.mural(fresco).expect("the fresco's copy is made");

    show.hang_only(&[]);
    for _ in 0..4 {
        show.maintenance();
    }

    assert!(show.store.store::<SteepCopy>().read_recovered().is_empty());
    assert!(show.store.store::<TintCopy>().read_recovered().is_empty());
    assert!(
        show.store
            .ledger::<ResidencyLedger<Steep>>()
            .lineage
            .forms
            .lock_recovered()
            .every_copy()
            .is_empty(),
        "no bright copy is listed once it is evicted"
    );
    assert!(
        show.store
            .ledger::<ResidencyLedger<Tint>>()
            .lineage
            .forms
            .lock_recovered()
            .every_copy()
            .is_empty(),
        "no glossy copy is listed once it is evicted"
    );
}

/// **A replaced base form keeps what was made on it until each is made again.**
///
/// The dye is steeped again: its run makes the raw and bright copies again,
/// and the fresco keeps its copy made on the old bright one until its own
/// run. The maintenance between releases none of the old copies: the old
/// bright copy is kept for the fresco, the old raw one for the old bright.
/// Once the fresco is made again, the maintenances release all three.
#[test]
fn a_replaced_base_form_keeps_what_was_made_on_it_until_each_is_made_again() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::new(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);
    show.frames(4);
    let old_raw = show.steeped(dye).expect("the raw copy is made");
    let old_bright = show.steeped(bright_uuid).expect("the bright copy is made");
    let old_mural = show.mural(fresco).expect("the fresco's copy is made");

    show.steep(dye, "woad");
    show.run(Tint::NAME);
    show.run(Steep::NAME);
    assert_eq!(
        show.steeped(bright_uuid).map(|copy| copy.label),
        Some("woad"),
        "the premise: the bright copy is made again in the dye's run"
    );
    assert_eq!(
        show.mural(fresco),
        Some(old_mural),
        "the fresco stays in the store, still the copy made on the old bright one"
    );

    show.maintenance();
    let released = show.atelier().released_by(Steep::NAME);
    assert!(
        !released.contains(&old_bright),
        "the old bright copy is kept: the fresco in the store was made on it"
    );
    assert!(
        !released.contains(&old_raw),
        "the old raw copy is kept: the old bright copy, still kept, was made on it"
    );
    assert!(show.atelier().released_by(Mural::NAME).is_empty());

    show.run(Mural::NAME);
    let new_mural = show.mural(fresco).expect("the fresco is made again");
    assert_ne!(new_mural.id, old_mural.id, "a new copy");
    for _ in 0..3 {
        show.maintenance();
    }
    let released = show.atelier().released_by(Steep::NAME);
    assert!(
        released.contains(&old_raw) && released.contains(&old_bright),
        "the old raw and bright copies go once nothing kept is made on them"
    );
    assert!(show.atelier().released_by(Mural::NAME).contains(&old_mural));
    assert_eq!(show.mural(fresco), Some(new_mural), "the new fresco stays");
}

/// **A derived form made off the frame never leaves a frame without its copy.**
///
/// The dye is steeped again while its copies are made off the frame: the
/// raw copy lands first, the bright one a boundary later. At every step the
/// store holds a raw copy, a bright copy and the fresco: the old ones until
/// the new ones replace them. Once all are made again, the old ones are
/// released.
#[test]
fn a_derived_form_made_off_the_frame_never_leaves_a_frame_without_its_copy() {
    let (dye, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright_uuid = AssetUUID::form_of(dye, "bright");
    let mut show = Exhibition::with_easel(&[fresco]);
    show.steep(dye, "indigo");
    show.hang(fresco, "night", &[dye_in(dye, "bright")]);
    for _ in 0..8 {
        if show.mural(fresco).is_some() {
            break;
        }
        show.frame();
        let requests = show.filed();
        show.fire(requests);
    }
    let old_raw = show.steeped(dye).expect("the raw copy landed");
    let old_bright = show.steeped(bright_uuid).expect("the bright copy landed");
    let old_mural = show.mural(fresco).expect("the fresco's copy is made");

    show.steep(dye, "woad");
    let whole = |show: &Exhibition| {
        show.steeped(dye).is_some()
            && show.steeped(bright_uuid).is_some()
            && show.mural(fresco).is_some()
    };
    for step in 0..8 {
        show.frame();
        assert!(
            whole(&show),
            "a copy is missing after the frame of step {step}"
        );
        let requests = show.filed();
        show.fire(requests);
        assert!(
            whole(&show),
            "a copy is missing after the boundary of step {step}"
        );
        show.maintenance();
        assert!(
            whole(&show),
            "a copy is missing after the maintenance of step {step}"
        );
    }

    let raw = show.steeped(dye).expect("the raw copy");
    let bright = show.steeped(bright_uuid).expect("the bright copy");
    assert_eq!((raw.label, bright.label), ("woad", "woad"));
    assert_eq!(bright.base, Some(raw.id), "made on the new raw copy");
    assert!(
        show.mural_made_on(
            fresco,
            &[(bright_uuid, show.steeped_generation(bright_uuid))]
        ),
        "the fresco is made again on the new bright copy"
    );
    let released = show.atelier().released_by(Steep::NAME);
    assert!(released.contains(&old_raw) && released.contains(&old_bright));
    assert!(show.atelier().released_by(Mural::NAME).contains(&old_mural));
}

/// **A derived form never made, whose base's remake is refused, is derived from the base copy held.**
///
/// The fresco reads the stain raw. The stain is replaced by one whose raw
/// copy the atelier refuses each time it is filed, so the old raw copy stays;
/// the fresco is hung again reading the stain raw and bright, a form never
/// made. The bright form is derived from the raw copy the store holds, and the
/// fresco is made on it, not left waiting for a raw copy that never comes.
#[test]
fn a_derived_form_never_made_whose_bases_remake_is_refused_is_derived_from_the_base_held() {
    let (oak, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright = AssetUUID::form_of(oak, "bright");
    let mut show = Exhibition::with_easel(&[fresco]);
    stain(&show, oak, "oak", false);
    show.hang(fresco, "dusk", &[stain_in(oak, "")]);
    for _ in 0..4 {
        soak_cycle(&mut show);
    }
    let raw = soaked(&show, oak).expect("the premise: the raw copy is made");
    assert!(
        show.mural(fresco).is_some(),
        "the premise: the fresco is made on the raw copy"
    );

    stain(&show, oak, "knotted oak", true);
    show.hang(
        fresco,
        "dawn",
        &[stain_in(oak, ""), stain_in(oak, "bright")],
    );
    for _ in 0..6 {
        soak_cycle(&mut show);
    }

    assert_eq!(
        soaked(&show, oak),
        Some(raw),
        "the premise: the refused stain leaves the old raw copy in the store"
    );
    let derived = soaked(&show, bright);
    assert_eq!(
        derived.and_then(|copy| copy.base),
        Some(raw.id),
        "the bright form is derived from the raw copy held: {derived:?}"
    );
    assert_eq!(
        show.mural(fresco).map(|copy| copy.label),
        Some("dawn"),
        "the fresco hung again is made on the bright form"
    );
}

/// **A base form stays while a derived form asked of it waits.**
///
/// The fresco reads the stain raw, and is hung again reading it bright only:
/// the bright form is asked of the stain, and nothing has been made on the
/// raw copy for it yet. The maintenance that follows keeps the raw copy, and
/// the bright form is then derived from it, without the raw copy being made
/// again.
#[test]
fn a_base_stays_while_its_derived_form_waits() {
    let (oak, fresco) = (AssetUUID::new(), AssetUUID::new());
    let bright = AssetUUID::form_of(oak, "bright");
    let mut show = Exhibition::with_easel(&[fresco]);
    stain(&show, oak, "oak", false);
    show.hang(fresco, "dusk", &[stain_in(oak, "")]);
    for _ in 0..4 {
        soak_cycle(&mut show);
    }
    let raw = soaked(&show, oak).expect("the premise: the raw copy is made");
    assert!(
        show.mural(fresco).is_some(),
        "the premise: the fresco is made on the raw copy"
    );

    show.hang(fresco, "dawn", &[stain_in(oak, "bright")]);
    show.run(Mural::NAME);
    assert_eq!(
        soaked(&show, bright),
        None,
        "the premise: the bright form is asked, not made yet"
    );
    show.maintenance();
    assert_eq!(
        soaked(&show, oak),
        Some(raw),
        "the raw copy a derived form waits for is not evicted"
    );

    for _ in 0..6 {
        soak_cycle(&mut show);
    }
    assert_eq!(
        soaked(&show, oak),
        Some(raw),
        "the raw copy is still the one held, never made again"
    );
    let derived = soaked(&show, bright);
    assert_eq!(
        derived.and_then(|copy| copy.base),
        Some(raw.id),
        "the bright form is derived from the raw copy kept: {derived:?}"
    );
    assert!(
        !show.atelier().released_by(Soak::NAME).contains(&raw),
        "the raw copy is never released"
    );
    assert_eq!(
        show.mural(fresco).map(|copy| copy.label),
        Some("dawn"),
        "the fresco hung again is made on the bright form"
    );
}

/// **A superseded base form goes in the maintenance its superseded derived form goes.**
///
/// The fresco reads four dyes bright. The dyes are repainted: their raw and
/// bright copies are made again, the old ones superseded, each old bright copy
/// made on its old raw one. Once the fresco is made on the new bright copies,
/// one maintenance releases every old copy, whatever order it looks at them in.
#[test]
fn a_superseded_base_goes_with_its_superseded_derived_form() {
    let dyes = [
        AssetUUID::new(),
        AssetUUID::new(),
        AssetUUID::new(),
        AssetUUID::new(),
    ];
    let fresco = AssetUUID::new();
    let mut show = Exhibition::new(&[fresco]);
    for dye in dyes {
        show.steep(dye, "indigo");
    }
    let slots: Vec<Slot> = dyes.iter().map(|dye| dye_in(*dye, "bright")).collect();
    show.hang(fresco, "night", &slots);
    show.frames(4);
    let old: Vec<Stroke> = dyes
        .iter()
        .flat_map(|dye| [*dye, AssetUUID::form_of(*dye, "bright")])
        .map(|copy| show.steeped(copy).expect("the premise: every form is made"))
        .collect();

    for dye in dyes {
        show.steep(dye, "woad");
    }
    show.frames(4);
    for dye in dyes {
        assert_eq!(
            show.steeped(AssetUUID::form_of(dye, "bright"))
                .map(|copy| copy.label),
            Some("woad"),
            "the premise: each bright copy is made again"
        );
    }
    assert!(
        show.atelier().released_by(Steep::NAME).is_empty(),
        "the premise: no maintenance ran yet"
    );

    show.maintenance();
    let released = show.atelier().released_by(Steep::NAME);
    let kept: Vec<&Stroke> = old.iter().filter(|copy| !released.contains(copy)).collect();
    assert!(
        kept.is_empty(),
        "one maintenance releases every old bright copy and the old raw copy it was made on; kept: {kept:?}"
    );
}

/// Sheds the pigment held under `uuid`; returns its value, to restore it with.
fn shed_pigment(show: &Exhibition, uuid: AssetUUID) -> AssetHandle<Pigment> {
    let pigments = show.store.store::<Pigment>();
    let mut pigments = pigments.write_recovered();
    let value = pigments
        .get(&uuid)
        .cloned()
        .expect("the premise: the pigment is stored");
    assert!(pigments.shed(&uuid), "the premise: the pigment is shed");
    value
}

/// Returns whether the pigments' residency holds every copy asked of `pigment`, current.
fn tints_settled(show: &Exhibition, pigment: AssetUUID) -> bool {
    ResidencyRegistration::named(Tint::NAME)
        .expect("the pigments' residency is registered")
        .copies
        .settled(&show.store, pigment)
}

/// **A source is settled once every copy asked of it is held and current.**
///
/// A pigment nothing asked a copy of is settled. Asked plain and glossy, it
/// is not until both are made; changed, it is not until both are made again.
#[test]
fn a_source_is_settled_once_every_copy_asked_of_it_is_made() {
    let (pigment, fresco) = (AssetUUID::new(), AssetUUID::new());
    let mut show = Exhibition::new(&[fresco]);
    show.paint(pigment, "ochre");
    assert!(
        tints_settled(&show, pigment),
        "nothing was asked of it: nothing waits"
    );

    show.hang(
        fresco,
        "sunset",
        &[pigment_in(pigment, ""), pigment_in(pigment, "glossy")],
    );
    show.run(Mural::NAME);
    assert!(
        !tints_settled(&show, pigment),
        "both forms are asked, none is made"
    );

    show.frames(4);
    assert!(
        show.tint(pigment).is_some() && show.tint(AssetUUID::form_of(pigment, "glossy")).is_some(),
        "the premise: both forms are made"
    );
    assert!(tints_settled(&show, pigment), "every form asked is made");

    show.paint(pigment, "umber");
    assert!(
        !tints_settled(&show, pigment),
        "changed, its copies are of the old pigment"
    );
    show.frames(4);
    assert!(
        tints_settled(&show, pigment),
        "both forms are made again from the new pigment"
    );
}

/// **A new form of a shed source restores it.**
///
/// A fresco is made on a pigment's plain copy, and the pigment is shed. A
/// second fresco asks its glossy form: the pigment is asked back, and nothing
/// is made from it until it is restored. The plain copy is untouched all along.
#[test]
fn a_new_form_of_a_shed_source_restores_it() {
    let (pigment, first, second) = (AssetUUID::new(), AssetUUID::new(), AssetUUID::new());
    let glossy = AssetUUID::form_of(pigment, "glossy");
    let mut show = Exhibition::new(&[first]);
    show.paint(pigment, "ochre");
    show.hang(first, "dawn", &[pigment_in(pigment, "")]);
    show.frames(4);
    let plain = show
        .tint(pigment)
        .expect("the premise: the plain copy is made");
    let value = shed_pigment(&show, pigment);

    show.hang(second, "dusk", &[pigment_in(pigment, "glossy")]);
    show.hang_only(&[first, second]);
    show.frames(4);

    assert_eq!(
        show.tint(glossy),
        None,
        "nothing is made from a shed pigment"
    );
    assert_eq!(
        show.store.ledger::<Restores>().take(),
        vec![(pigment, PIGMENT)],
        "the pigment is asked back"
    );
    assert_eq!(
        show.tint(pigment),
        Some(plain),
        "the plain copy is untouched"
    );
    assert!(
        show.atelier().released_by(Tint::NAME).is_empty(),
        "no copy of the pigment is released"
    );

    assert!(
        show.store
            .store::<Pigment>()
            .write_recovered()
            .restore(pigment, value),
        "the pigment was shed"
    );
    show.frames(4);

    let made = show
        .tint(glossy)
        .expect("restored, its glossy copy is made");
    assert_eq!((made.label, made.form), ("ochre", "glossy"));
    assert_eq!(
        show.tint(pigment),
        Some(plain),
        "the plain copy is still untouched"
    );
    assert_eq!(
        show.atelier().made_by(Tint::NAME).len(),
        2,
        "the pigment is made once per form"
    );
    assert!(
        show.mural(second).is_some(),
        "the second fresco is made on the glossy copy"
    );
}
