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

//! Asks another process to close its windows, as their close button does.

/// Posts a close request to every titled window `pid` shows, minimised or not,
/// and returns how many it asked.
#[cfg(windows)]
pub fn ask_to_close(pid: u32) -> usize {
    let mut asked = windows::Asked { pid, windows: 0 };
    // SAFETY: `EnumWindows` calls `ask` before it returns, on this thread, with
    // the pointer given here: `asked` outlives every use and has no other user.
    unsafe { windows::EnumWindows(windows::ask, &raw mut asked as isize) };
    asked.windows
}

/// Asks nothing: the platform offers no close request. Returns 0.
#[cfg(not(windows))]
pub fn ask_to_close(_pid: u32) -> usize {
    0
}

/// The few functions of `user32` a close request needs.
#[cfg(windows)]
mod windows {
    /// The message a window's close button posts.
    const WM_CLOSE: u32 = 0x0010;

    /// The process whose windows are asked, and how many were.
    pub(super) struct Asked {
        pub(super) pid: u32,
        pub(super) windows: usize,
    }

    #[link(name = "user32")]
    extern "system" {
        pub(super) fn EnumWindows(
            visit: unsafe extern "system" fn(isize, isize) -> i32,
            context: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
        fn IsWindowVisible(window: isize) -> i32;
        fn GetWindowTextLengthW(window: isize) -> i32;
        fn PostMessageW(window: isize, message: u32, wparam: usize, lparam: isize) -> i32;
    }

    /// Asks `window` to close when it is one of the process's, then goes on to the next.
    ///
    /// # Safety
    ///
    /// `context` is the address of an [`Asked`] nothing else uses during the call.
    pub(super) unsafe extern "system" fn ask(window: isize, context: isize) -> i32 {
        // SAFETY: the caller gives the address of an `Asked` it alone holds.
        let asked = unsafe { &mut *(context as *mut Asked) };
        let mut pid = 0;
        // SAFETY: `window` comes from `EnumWindows`; a window gone since makes
        // each of these fail, and `pid` is a valid place to write.
        unsafe {
            GetWindowThreadProcessId(window, &raw mut pid);
            // winit's event window is visible too, and has no title.
            if pid == asked.pid
                && IsWindowVisible(window) != 0
                && GetWindowTextLengthW(window) > 0
                && PostMessageW(window, WM_CLOSE, 0, 0) != 0
            {
                asked.windows += 1;
            }
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ask_to_close_finds_no_window_in_a_process_without_one() {
        assert_eq!(ask_to_close(std::process::id()), 0);
    }
}
