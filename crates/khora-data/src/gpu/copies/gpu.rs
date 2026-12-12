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

//! [`Gpu`]: the graphics device, as the GPU copies are made on it off the frame.

use std::sync::Arc;

use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::DeviceClass;
use khora_core::Runtime;

use super::{GpuReach, SharedSamplers};
use crate::residency::CopyDevice;

/// The graphics device, as the GPU copies reach it.
pub struct Gpu;

impl CopyDevice for Gpu {
    type Reach<'a> = GpuReach<'a>;
    const CLASS: DeviceClass = DeviceClass::Gpu;

    fn ready(runtime: &Runtime) -> bool {
        runtime.look_up::<Arc<dyn GraphicsDevice>>().is_some()
            && runtime.look_up::<Arc<dyn PipelineSystem>>().is_some()
            && runtime.look_up::<SharedSamplers>().is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use khora_core::renderer::traits::PipelineSystem;
    use khora_core::renderer::GraphicsDevice;
    use khora_core::Runtime;

    use super::Gpu;
    use crate::gpu::tests::device::{LayoutOnlyPipelines, RecordingDevice};
    use crate::gpu::SharedSamplers;
    use crate::residency::CopyDevice;

    #[test]
    fn the_gpu_is_ready_only_with_its_whole_reach() {
        let mut runtime = Runtime::new();
        assert!(!Gpu::ready(&runtime), "ready with nothing installed");

        let device = Arc::new(RecordingDevice::default());
        let samplers = SharedSamplers::make(&*device).expect("the device makes samplers");
        runtime.backends.insert(device as Arc<dyn GraphicsDevice>);
        assert!(!Gpu::ready(&runtime), "ready with a device alone");

        runtime.resources.insert(samplers);
        assert!(!Gpu::ready(&runtime), "ready with no pipeline system");

        runtime
            .resources
            .insert(Arc::new(LayoutOnlyPipelines) as Arc<dyn PipelineSystem>);
        assert!(Gpu::ready(&runtime), "not ready with the whole reach");
    }
}
