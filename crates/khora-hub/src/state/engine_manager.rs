// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! Engine Manager screen state.

/// Engine Manager screen state.
#[derive(Default)]
pub struct EngineManagerState {
    /// Version awaiting an uninstall confirmation. Wiping an engine off disk
    /// is irreversible and breaks every project pinned to it, so it asks.
    pub uninstall_confirm: Option<String>,
}
