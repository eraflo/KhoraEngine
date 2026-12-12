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

//! The typed lane contract: what a lane's derived inputs declare and fetch,
//! the guards a fetch runs, the boot checks over every agent registration, and
//! the compile errors the derives and `register_agent!` give.

mod after;
mod background;
mod background_outputs;
mod bakery;
mod boot;
mod chores;
mod compile_fail;
mod cost_impact;
mod fixed_step;
mod fixtures;
mod frame_inputs;
mod give_back;
mod guards;
mod inputs;
mod outputs;
mod pass_device;
mod pass_pipelines;
mod passes;
mod phases;
mod prepare_ahead;
mod quote;
mod reserve;
mod run;
mod staged;
mod take;
mod target_key_pipelines;
mod works;
