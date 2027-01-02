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

//! One instance carried from the program its fields were laid out for into
//! another: by a hot reload of its module, or — its behavior moved to another
//! module — at its next turn.

use std::sync::Arc;

use khora_script::vm::{Program, ResumeTier};

use crate::script::persistence;
use crate::script::report::Resumed;
use crate::script::resumption;
use crate::script::runtime::{member_of, Instance};

/// Carries `instance` of `behavior` from `old_program`, which its fields are
/// laid out for, into `program`.
///
/// Fields, the current state, its data and every countdown cross by name; a
/// field the edit added starts at its default. Nothing is carried when either
/// program lacks the behavior. Returns how each body part-way through came
/// back below the exact tier.
///
/// See the book: concepts/scripting/saves-and-edits.md, "Fields, by name".
pub(in crate::script) fn carry_instance(
    instance: &mut Instance,
    old_program: &Arc<Program>,
    program: &Arc<Program>,
    behavior: &str,
) -> Vec<Resumed> {
    let (Some(old), Some(layout)) = (old_program.layout(behavior), program.layout(behavior)) else {
        return Vec::new();
    };
    let fingerprint = program.fingerprint();
    let mut resumes = Vec::new();
    instance.fields =
        persistence::carried_across(old, layout, &instance.fields, instance.pending.as_ref());
    // A body part-way through (and one a load restored behind its `OnLoad`)
    // is a position in the former program. Carried now rather than when it next
    // runs, so nothing, a save taken in between above all, goes on holding a
    // position the program has dropped.
    for slot in [&mut instance.pending, &mut instance.restored.after_load] {
        let Some(pending) = slot.take() else {
            continue;
        };
        if pending.fingerprint == fingerprint {
            *slot = Some(pending);
            continue;
        }
        match resumption::carry(&pending, old_program, old, program, layout) {
            Ok((carried, tier)) => {
                if tier != ResumeTier::Exact {
                    resumes.push(Resumed {
                        behavior: behavior.to_owned(),
                        member: member_of(&carried, program),
                        tier: Ok(tier),
                    });
                }
                *slot = Some(carried);
            }
            Err(abandoned) => {
                resumes.push(Resumed {
                    behavior: behavior.to_owned(),
                    member: abandoned.member.clone(),
                    tier: Err(abandoned.clone()),
                });
                // A schedule whose body it was waits its interval: the carry
                // left it rearmed.
                instance.resume_failed.push(abandoned.member);
            }
        }
    }
    // An edit is the author's answer to whatever faulted. Refusing to try
    // again would make a script unfixable without a restart.
    instance.fault = None;
    instance.built_for = Some(Arc::clone(program));
    // What the World holds of it is the old program's until it is written
    // again: written this frame, whether or not it runs.
    instance.rewritten = true;
    resumes
}
