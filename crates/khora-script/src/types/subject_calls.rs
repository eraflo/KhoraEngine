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

//! Which free functions read the subject, themselves or through those they
//! call, and which of them a system calls.

use std::collections::{HashMap, HashSet};

use super::behavior_scope::BehaviorScope;
use crate::diagnostics::Span;

/// The calls among free functions, and those of systems to free functions.
#[derive(Debug, Default)]
pub(super) struct SubjectCalls {
    /// Every free function the module declares.
    free: HashSet<String>,
    /// The free function whose body is being checked.
    caller: Option<String>,
    /// Each free function's calls to free functions.
    calls: HashMap<String, Vec<String>>,
    /// The free functions calling a native that reads the subject, with it.
    reads: HashMap<String, String>,
    /// Each call a system makes to a free function: callee, call.
    from_systems: Vec<(String, Span)>,
}

impl SubjectCalls {
    /// Declares a free function of the module.
    pub(super) fn declare(&mut self, function: &str) {
        self.free.insert(function.to_owned());
    }

    /// Enters the body of `function`: the calls noted next are its own.
    pub(super) fn enter(&mut self, function: &str) {
        self.caller = Some(function.to_owned());
    }

    /// Leaves the body entered.
    pub(super) fn leave(&mut self) {
        self.caller = None;
    }

    /// Records a call to `name` at `span`, made where `scope` is in scope.
    ///
    /// A method of `scope` is no free function.
    pub(super) fn note(&mut self, name: &str, span: Span, scope: &BehaviorScope) {
        let free = self.free.contains(name) && scope.method(name).is_none();
        if let Some(caller) = self.caller.clone() {
            if free {
                (self.calls.entry(caller).or_default()).push(name.to_owned());
            } else if crate::native::world::SUBJECT_NATIVES.contains(&name) {
                (self.reads.entry(caller)).or_insert_with(|| name.to_owned());
            }
        } else if scope.is_system() && free {
            self.from_systems.push((name.to_owned(), span));
        }
    }

    /// Returns each call a system makes to a free function reading the subject,
    /// in the order called: the callee, the native it reads through, the call.
    pub(super) fn refused(&self) -> impl Iterator<Item = (&str, &str, Span)> {
        (self.from_systems.iter()).filter_map(|(callee, span)| {
            let native = self.reading(callee)?;
            Some((callee.as_str(), native, *span))
        })
    }

    /// Returns the subject-reading native `function` reaches, itself or through the
    /// free functions it calls.
    fn reading<'c>(&'c self, function: &'c str) -> Option<&'c str> {
        // Each followed once, so a cycle ends.
        let mut seen: HashSet<&str> = HashSet::new();
        let mut next = vec![function];
        while let Some(current) = next.pop() {
            if !seen.insert(current) {
                continue;
            }
            if let Some(native) = self.reads.get(current) {
                return Some(native);
            }
            if let Some(callees) = self.calls.get(current) {
                next.extend(callees.iter().map(String::as_str));
            }
        }
        None
    }
}
