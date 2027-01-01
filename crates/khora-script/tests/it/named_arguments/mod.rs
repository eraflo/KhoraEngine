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

//! Named arguments and parameter defaults: `F(x, speed: 2.0)`,
//! `fn int F(int x, float speed = 1.0)`.
//!
//! An argument starting with `name:` fills the parameter of that name.
//! Positional arguments come first, filling parameters in order; named ones
//! follow, in any order. A parameter is given once, a name must be one of the
//! callee's, and every parameter without a default must be given. A default is
//! a constant, and a parameter with one is followed only by parameters with
//! one; a lifecycle method, a handler and an event take none.
//!
//! What takes names: a script `fn`, a behavior method, a state method, an
//! engine function (its Rust parameter names), an engine constructor (its
//! fields), an event's payload, and `become`'s state data — which is
//! checked against the state's parameters, labelled or not. Array methods, the
//! component operations and `Spawn` take none.
//!
//! Arguments are evaluated in the order they are written, whatever order the
//! parameters are declared in. A call written without names compiles exactly
//! as it did before named arguments existed.

mod calls;
mod defaults;
mod field_defaults;
mod refusals;
mod resume;
mod unchanged;

use crate::support::{call, field, finish, function, instance, SUBJECT};
use khora_core::script::ScriptEvent;
use khora_script::arena::Persisted;
use khora_script::dispatch::deliver;
use khora_script::vm::{Program, Run, Value};
use khora_script::Host;

/// One instance of a behavior, as the engine creates one: its store at its
/// defaults, its first state entered, an entity to be `this`.
struct Instance<'p> {
    program: &'p Program,
    behavior: &'static str,
    host: Host,
}

impl<'p> Instance<'p> {
    fn of(program: &'p Program, behavior: &'static str) -> Self {
        Self {
            program,
            behavior,
            host: instance(program, behavior),
        }
    }

    /// Calls `member` with no argument, resolved as the engine resolves it —
    /// the current state's first, the behavior's own otherwise.
    fn call(&mut self, member: &str) -> Value {
        call(self.program, self.behavior, member, &[], &mut self.host).expect("runs to its end")
    }

    /// What the instance has raised since the last look.
    fn raised(&mut self) -> Vec<ScriptEvent> {
        self.host.take_events().as_slice().to_vec()
    }

    /// Delivers every event raised so far to the instance itself.
    fn deliver_raised(&mut self) {
        for event in self.raised() {
            let delivered = deliver(
                self.program,
                self.behavior,
                &event,
                &mut self.host,
                u64::MAX,
                |id| id == SUBJECT,
            )
            .unwrap_or_else(|why| panic!("`{}` was not delivered: {why}", event.name));
            match (delivered.outcome, delivered.suspended) {
                (Run::Faulted(fault), _) => panic!("`{}` faulted: {fault:?}", event.name),
                (_, Some(mut machine)) => {
                    self.host.awaiting = None;
                    finish(&mut machine, self.program, &mut self.host).expect("runs to its end");
                }
                _ => {}
            }
        }
    }

    /// The behavior field `name` as it stands.
    fn field(&self, name: &str) -> Value {
        match field(self.program, self.behavior, name, &self.host) {
            Some(Persisted::Scalar(value)) => *value,
            other => panic!("`{name}` holds a scalar, found {other:?}"),
        }
    }
}

/// Every site name of the function `name`, in program-counter order: the
/// statement keys it is made of, as a frame frozen there would name them.
fn site_names(program: &Program, name: &str) -> Vec<String> {
    function(program, name)
        .sites
        .iter()
        .map(|site| site.name.clone())
        .collect()
}
