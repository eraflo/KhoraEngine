# Play 3D positional audio

This guide shows you how to put a listener on the camera, emit a positional sound from an
entity, and control its volume and looping.

> **Prerequisites.** Your app wires the audio backend in the `run_winit` bootstrap
> (the CPAL device + mix bus, as the sandbox does) so the mixer has somewhere to send
> samples. You have a `SoundData` handle ([Load and reference assets](./load-assets.md)).

## Mark the listener

The listener is the entity whose `GlobalTransform` defines where the ears are — usually
the camera. Add an `AudioListener` (a marker component) alongside the camera's transform.
There should be exactly one; if several exist, the first encountered wins.

```rust
use khora_sdk::khora_data::ecs::AudioListener;
use khora_sdk::prelude::ecs::Camera;
use khora_sdk::prelude::math::Vec3;

let camera = Camera::new_perspective(std::f32::consts::FRAC_PI_4, 0.1, 1000.0);
khora_sdk::Vessel::at(world, Vec3::new(0.0, 2.0, 10.0))
    .with_component(camera)
    .with_component(AudioListener)
    .build();
```

## Emit a positional sound

An `AudioSource` names its sound with an `AssetRef<SoundData>` (saved with the scene) plus
playback flags. Build one with `AudioSource::new(sound)` (which sets `autoplay = true`) and place it in the world with a
`Transform` + `GlobalTransform`. Spatialization is automatic: a source that has a
`GlobalTransform` is panned and attenuated relative to the listener.

```rust
use khora_sdk::khora_data::ecs::AudioSource;
use khora_sdk::prelude::ecs::{AssetRef, GlobalTransform, Transform};
use khora_sdk::prelude::math::Vec3;
use khora_sdk::prelude::AssetUUID;

// The sound is decoded off the frame; the source plays it once it lands.
let mut footstep = AudioSource::new(AssetRef::Asset(AssetUUID::new_v5("sounds/step.wav")));
footstep.volume = 0.7;

world.spawn((
    Transform::from_translation(Vec3::new(3.0, 0.0, -6.0)),
    GlobalTransform::default(),
    footstep,
));
```

## Control volume and looping

`AudioSource` fields are plain data — set them at spawn time, or mutate them later through
a query:

```rust
use khora_sdk::khora_data::ecs::AudioSource;

let mut music = AudioSource::new(theme);
music.looping = true;   // restart on end
music.volume = 0.5;     // linear gain; 1.0 is unattenuated
music.autoplay = true;  // begin on first encounter
```

To change a live source, query it mutably in `update`:

```rust
for (mut source,) in world.query_mut::<(&mut AudioSource,)>() {
    source.volume = 0.2;
}
```

A source with **no** `GlobalTransform` is not mixed at all: `AudioFlow` queries
`(&AudioSource, &GlobalTransform)`, so such an entity never enters the audio view. What
does play unspatialised — no distance attenuation, no panning — is a scene with **no
listener**: the mixing lane leaves the pan centred. To stop a sound, despawn its entity; to silence it, set
`volume` to `0.0`. Playback is tied to entity lifetime — there is no global "playing
sounds" registry.

## Keep a sound heard when many play

The mixer mixes a limited number of **voices** — 8, 32 or 128, whichever its envelope
affords. When more sources play, the most audible keep a voice and the rest go silent for
a while, their playback still advancing, so each one is heard again from where it would
have been. Raise `priority` (0–255, 128 by default) on a sound that must never drop out,
such as a voice line or the music: a higher priority wins over any loudness.

```rust
let mut line = AudioSource::new(dialogue);
line.priority = 220; // kept over every louder effect of a lower priority
```

## What the spatial mixer does

Each frame the `SpatialMixingLane` reads the audio view (listener pose + a snapshot of
every source), ranks the sources, and mixes the most audible into the buffer the CPAL
callback drains. A source's gain is its `volume` divided by `1 + d²`, `d` being its
distance to the listener: it grows quieter with distance and is never cut off. The mix
runs at frame rate; the callback runs at the device sample rate, decoupled through the
mix bus. See [Audio](../concepts/audio.md) for the model.

## Expected result

The footstep grows louder as the listener approaches and pans left/right as it moves past.
Every source is placed: a sound meant to be heard the same everywhere, such as music, is
kept near the listener (a child of the listener's entity, at its origin).

## Related

- [Load and reference assets](./load-assets.md) — obtain the `SoundData` handle.
- [Spawn entities and move them](./spawn-and-transform.md) — move the listener each frame.
- [Audio](../concepts/audio.md) — the mixer, the mix bus, and the GORNA source budget.
