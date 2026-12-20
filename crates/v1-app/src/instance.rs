// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! One running copy of V1 per Windows session.
//!
//! The guard is a named mutex: a second launch exits silently instead of opening another window,
//! and the kernel releases it if the process crashes. The updater needs a second layer for the
//! gap between this process exiting and the installer starting the updated build; that handoff
//! marker lives in [`crate::update`].

/// What a launch found when it asked to be the one running copy.
pub enum Acquire {
    /// This process owns the app; keep the guard until exit.
    First(Guard),
    /// Another copy already has the guard: exit silently.
    AlreadyRunning,
    /// The guard could not be created; the app starts anyway rather than fail shut.
    Unavailable,
}

mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const ERROR_ALREADY_EXISTS: u32 = 183;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
        fn SetLastError(code: u32);
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// Keeps the named mutex alive for as long as this process runs.
    pub struct Guard(*mut c_void);

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: `self.0` is the handle returned by CreateMutexW and is closed once here.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub fn acquire() -> Acquire {
        acquire_named("Local\\V1.App.SingleInstance")
    }

    // Bring the running copy's window forward: a second launch handing it an archive (see
    // `main`) is no use if the window stays buried, and the poll that takes the archive in
    // only runs while frames do.
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        fn ShowWindow(window: *mut c_void, command: i32) -> i32;
        fn SetForegroundWindow(window: *mut c_void) -> i32;
    }

    pub fn foreground_existing() {
        let title: Vec<u16> = "V1".encode_utf16().chain(Some(0)).collect();
        // SAFETY: the title string outlives the call; a null handle (no window found) is
        // checked before either call that takes one.
        let window = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if !window.is_null() {
            // `SW_RESTORE`, then foreground: un-minimise first so the foreground request
            // is honoured rather than left to the shell's flashing taskbar button.
            unsafe {
                ShowWindow(window, 9);
                SetForegroundWindow(window);
            }
        }
    }

    fn acquire_named(name: &str) -> Acquire {
        let wide: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain(Some(0))
            .collect();
        // CreateMutexW reports an existing object through GetLastError, so clear any stale value.
        // SAFETY: SetLastError takes a plain integer and touches no shared state.
        unsafe { SetLastError(0) };
        // SAFETY: `wide` is a NUL-terminated UTF-16 name that lives for the call.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        if handle.is_null() {
            return Acquire::Unavailable;
        }
        // SAFETY: no other thread has changed this thread's last-error since CreateMutexW.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: the handle is ours and the existing mutex has other owners.
            unsafe { CloseHandle(handle) };
            Acquire::AlreadyRunning
        } else {
            Acquire::First(Guard(handle))
        }
    }

    #[cfg(test)]
    pub fn test_acquire(name: &str) -> Acquire {
        acquire_named(name)
    }
}

pub use imp::Guard;

/// Ask to be the one running copy of V1.
pub fn acquire() -> Acquire {
    imp::acquire()
}

/// Bring the running copy's window to the front, if it has one.
pub fn foreground_existing() {
    imp::foreground_existing()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_copy_is_refused_until_the_first_guard_drops() {
        let name = format!("Local\\V1.Test.{}", std::process::id());
        let first = imp::test_acquire(&name);
        assert!(matches!(first, Acquire::First(_)));
        let second = imp::test_acquire(&name);
        assert!(matches!(second, Acquire::AlreadyRunning));
        drop(first);
        let third = imp::test_acquire(&name);
        assert!(matches!(third, Acquire::First(_)));
    }
}
