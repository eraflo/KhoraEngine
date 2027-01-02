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

//! The whole of what a read did, as a tree that mirrors the record.

use super::watch::{Event, Step, Watcher};

/// One value the reader went through.
#[derive(Debug, Default)]
pub(super) struct Node {
    pub events: Vec<Event>,
    /// How it was reached from the value around it.
    step: Option<Step>,
    first_child: Option<usize>,
    last_child: Option<usize>,
    next: Option<usize>,
}

/// The whole read, as a tree rooted at node 0.
#[derive(Debug)]
pub(super) struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    pub fn new() -> Self {
        // Room for a component of a few fields: most values read are one.
        let mut nodes = Vec::with_capacity(16);
        nodes.push(Node::default());
        Self { nodes }
    }

    /// Returns whether the reader noted something to report, whatever the value it produced.
    pub fn is_noted(&self) -> bool {
        let is_told = |event: &Event| match event {
            Event::Widened | Event::Ignored | Event::Reported(_) => true,
            Event::Fields(_) | Event::Positional => false,
        };
        self.nodes
            .iter()
            .any(|node| node.events.iter().any(is_told))
    }

    /// Returns the values the reader went to from `node`, in order, each with its step.
    pub fn children(&self, node: usize) -> impl Iterator<Item = (Step, usize)> + '_ {
        let at = |index: usize| self.nodes.get(index);
        let first = at(node).and_then(|node| node.first_child);
        let all = std::iter::successors(first, move |index| at(*index)?.next);
        all.filter_map(move |index| Some((at(index)?.step?, index)))
    }
}

impl Watcher for Tree {
    fn child(&mut self, parent: usize, step: Step) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            step: Some(step),
            ..Node::default()
        });
        let Some(node) = self.nodes.get_mut(parent) else {
            return id;
        };
        node.first_child.get_or_insert(id);
        if let Some(before) = node.last_child.replace(id) {
            self.nodes[before].next = Some(id);
        }
        id
    }

    fn note(&mut self, node: usize, event: Event) {
        if let Some(node) = self.nodes.get_mut(node) {
            node.events.push(event);
        }
    }
}
