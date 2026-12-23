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

//! What is in scope in one behavior or system: its fields, methods and
//! states, and those of the states entered, which come first.

use std::collections::HashMap;

use super::FnInfo;

/// The names in scope in one behavior or system, and the calls among its members.
#[derive(Debug, Default)]
pub(super) struct BehaviorScope {
    /// Whether it is a system's, which has no subject.
    system: bool,
    /// The behavior's own methods, by name.
    methods: HashMap<String, FnInfo>,
    /// The behavior's own fields.
    fields: Vec<String>,
    /// What `become` gives each state, by the state's name.
    states: HashMap<String, FnInfo>,
    /// The states declaring each state method, in declaration order.
    state_methods: HashMap<String, Vec<String>>,
    /// The states entered, innermost last.
    within: Vec<StateScope>,
    /// The members each member calls, both by qualified name, each once.
    calls: HashMap<String, Vec<String>>,
}

impl BehaviorScope {
    /// Builds a system's scope, which has no subject; `default()` is a behavior's.
    pub(super) fn of_system() -> Self {
        Self {
            system: true,
            ..Self::default()
        }
    }

    /// Returns whether this is a system's scope.
    pub(super) fn is_system(&self) -> bool {
        self.system
    }

    /// Declares a field of the state entered last, else of the behavior.
    pub(super) fn declare_field(&mut self, name: &str) {
        let fields = match self.within.last_mut() {
            Some(state) => &mut state.fields,
            None => &mut self.fields,
        };
        fields.push(name.to_owned());
    }

    /// Returns whether a state entered or the behavior declares field `name`.
    pub(super) fn has_field(&self, name: &str) -> bool {
        (self.within.iter().flat_map(|state| &state.fields))
            .chain(&self.fields)
            .any(|field| field == name)
    }

    /// Declares a method of the state entered last, else of the behavior.
    pub(super) fn declare_method(&mut self, name: &str, info: FnInfo) {
        let methods = match self.within.last_mut() {
            Some(state) => &mut state.methods,
            None => &mut self.methods,
        };
        methods.insert(name.to_owned(), info);
    }

    /// Returns the method `name` means: the innermost state's first, the behavior's last.
    pub(super) fn method(&self, name: &str) -> Option<&FnInfo> {
        (self.within.iter().rev())
            .find_map(|state| state.methods.get(name))
            .or_else(|| self.methods.get(name))
    }

    /// Declares a state `become` may name, with what it takes.
    pub(super) fn declare_state(&mut self, name: &str, takes: FnInfo) {
        self.states.insert(name.to_owned(), takes);
    }

    /// Returns what `become` gives state `name`.
    pub(super) fn state(&self, name: &str) -> Option<&FnInfo> {
        self.states.get(name)
    }

    /// Records that `state` declares `method`.
    pub(super) fn declare_state_method(&mut self, state: &str, method: &str) {
        (self.state_methods.entry(method.to_owned()).or_default()).push(state.to_owned());
    }

    /// Returns the states declaring `method`, in declaration order.
    pub(super) fn states_with(&self, method: &str) -> &[String] {
        self.state_methods.get(method).map_or(&[], Vec::as_slice)
    }

    /// Enters `state`: what is declared next is its own.
    pub(super) fn enter(&mut self, state: &str) {
        self.within.push(StateScope {
            name: state.to_owned(),
            methods: HashMap::new(),
            fields: Vec::new(),
        });
    }

    /// Returns the name of the state entered last, `None` outside one.
    pub(super) fn entered(&self) -> Option<&str> {
        self.within.last().map(|state| state.name.as_str())
    }

    /// Leaves the state entered last, its fields and methods with it.
    pub(super) fn leave(&mut self) {
        self.within.pop();
    }

    /// Records that `member` calls `callee`, each named `State.name` when the
    /// state entered last declares it.
    pub(super) fn note_call(&mut self, member: &str, callee: &str) {
        let callee = self.qualified(callee);
        let callees = self.calls.entry(self.qualified(member)).or_default();
        if !callees.contains(&callee) {
            callees.push(callee);
        }
    }

    /// Returns the members `member` calls, all by qualified name, each once
    /// in the order first called.
    pub(super) fn calls_of(&self, member: &str) -> impl Iterator<Item = &str> {
        (self.calls.get(member).into_iter().flatten()).map(String::as_str)
    }

    /// Returns `name` as `State.name` when the state entered last declares it, else as is.
    fn qualified(&self, name: &str) -> String {
        match self.within.last() {
            Some(state) if state.methods.contains_key(name) => format!("{}.{name}", state.name),
            _ => name.to_owned(),
        }
    }
}

/// A state entered, with its own names.
#[derive(Debug)]
struct StateScope {
    /// The state's name.
    name: String,
    /// Its own methods, by name.
    methods: HashMap<String, FnInfo>,
    /// Its own parameters and fields.
    fields: Vec<String>,
}
