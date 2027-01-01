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

//! What a studio says of the games saved before a patch: `saves.ron`, its directives in order.

mod applying;
mod back_home;
mod defaults;
mod draft;
mod forget;
mod listed;
mod moved;
mod named;
mod onward;
mod project;
mod values;
mod whereabouts;

use std::collections::HashSet;

use khora_core::ecs::PersistentId;
use ron::extensions::Extensions;
use serde::Deserialize;

use super::record::Record;

pub(super) use applying::direct;

/// The directives of a game, in the order its studio wrote them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Directives(Vec<Directive>);

impl Directives {
    /// Reads the directives `text`, that of a `saves.ron`, holds.
    ///
    /// # Errors
    ///
    /// Why it is refused, as a whole: it does not parse, a name is empty or given twice, or an
    /// entity is moved from a level to itself.
    pub fn parse(text: &str) -> Result<Self, String> {
        let options = ron::Options::default();
        let options =
            options.with_default_extension(Extensions::IMPLICIT_SOME | Extensions::UNWRAP_NEWTYPES);
        let read: Vec<Directive> = options.from_str(text).map_err(|error| error.to_string())?;
        let mut names = HashSet::new();
        for directive in &read {
            directive.check()?;
            let name = directive.name();
            if !names.insert(name) {
                return Err(format!("two directives have the name \"{name}\""));
            }
        }
        Ok(Self(read))
    }

    /// Returns the name of each directive, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(Directive::name)
    }

    /// Returns whether there is none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Returns each directive, in order.
    pub fn iter(&self) -> impl Iterator<Item = &Directive> {
        self.0.iter()
    }
}

/// One thing a studio says of the games saved before it said it.
///
/// A level is named by its path under `assets/`, or by its uuid.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Directive {
    /// The value is the studio's again: what the player made of it goes.
    Forget {
        /// What tells the directive from the others.
        name: String,
        /// The level the entity is of.
        level: String,
        /// The entity, by its id in the level's file or by the one a report gives.
        entity: PersistentId,
        /// The component, by name.
        component: String,
        /// Where the value is in it, as a report writes it; `None` for all of it.
        #[serde(default)]
        path: Option<String>,
    },
    /// The entity lives in another level: what the player made of it follows.
    Moved {
        /// What tells the directive from the others.
        name: String,
        /// The entity, by its id in the files of both levels.
        entity: PersistentId,
        /// The level it was of.
        from: String,
        /// The level it is of.
        to: String,
    },
    /// The field starts at a value where it was not saved.
    Default {
        /// What tells the directive from the others.
        name: String,
        /// The component, by name.
        component: String,
        /// Where the field is in it, as a report writes it.
        path: String,
        /// The value, as a text scene writes it.
        value: Record,
    },
}

impl Directive {
    /// Returns what tells the directive from the others.
    pub fn name(&self) -> &str {
        match self {
            Self::Forget { name, .. } | Self::Moved { name, .. } | Self::Default { name, .. } => {
                name
            }
        }
    }

    /// Checks what tells the directive says something, whatever the game.
    ///
    /// # Errors
    ///
    /// What is wrong with it.
    fn check(&self) -> Result<(), String> {
        let name = self.name();
        if name.is_empty() {
            return Err("a directive has an empty name".to_owned());
        }
        match self {
            Self::Moved { from, to, .. } if from == to => {
                Err(format!("\"{name}\" moves an entity from a level to itself"))
            }
            Self::Forget {
                path: Some(path), ..
            }
            | Self::Default { path, .. }
                if path.is_empty() =>
            {
                Err(format!("the path of \"{name}\" is empty"))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
