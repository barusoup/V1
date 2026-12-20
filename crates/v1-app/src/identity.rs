// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! Windows app identity.
//!
//! The taskbar and the media flyout identify a process by its AppUserModelID and resolve the
//! display name from the Start Menu shortcut that carries the same ID. An explicit ID without a
//! matching shortcut shows up as "Unknown app", so an installed copy repairs its own shortcut.
//! Builds run from `target/` are left alone: installing a shortcut for a development binary would
//! put an entry in the Start Menu for something the user never installed.
//!
//! Only the two parts the window itself needs run before it: setting the process ID, and (for an
//! installed copy) starting the repair. The repair is COM work and a handful of file operations,
//! none of which anything on screen reads, so it runs on a thread beside start-up instead of
//! holding the window shut for it.

#[cfg(windows)]
pub const APP_ID: &str = "Barusoup.V1";

#[cfg(windows)]
pub fn apply() {
    // Before the first window, or the taskbar groups the app by its executable path rather than
    // by its own icon and name. This is a single call into the shell; it needs no COM apartment.
    set_process_id();
    if crate::update::install_target().is_some() {
        let _ = std::thread::Builder::new()
            .name("v1-identity".to_owned())
            .spawn(repair_shortcut_in_background);
    }
}

/// Run [`repair_shortcut`] on its own COM apartment. A detached thread: the app may close while
/// it runs, and a shortcut that is one repair behind is repaired by the next launch.
#[cfg(windows)]
fn repair_shortcut_in_background() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    // SAFETY: CoInitializeEx takes no borrowed pointers, and this thread does its own COM work
    // from here on. The apartment is torn down with the thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _ = repair_shortcut();
}

/// The ProgId `.v1p` archives open with: registered under the current user (no administrator
/// rights, matching the per-user install), so double-clicking an archive launches V1 with the
/// file as its argument.
#[cfg(windows)]
pub const ARCHIVE_PROG_ID: &str = "V1.Playlist";

/// Register V1 as the handler **and the default** for `.v1p` archives, on a thread of its own:
/// the registry writes and the COM call to set the default are quick, but neither should hold
/// up the window. Best effort throughout (a locked-down policy can refuse every write); the
/// result is simply that Explorer's Open With lists V1 and double-clicks reach it. Runs on
/// every launch of the owning copy, so the registration always names the executable that is
/// running now (an update replaces the exe in place, and a build from `target/` points at
/// itself rather than at a stale install).
#[cfg(windows)]
pub fn associate_archive_in_background() {
    let _ = std::thread::Builder::new()
        .name("v1-associate".to_owned())
        .spawn(register_archive_handler_in_background);
}

#[cfg(windows)]
fn register_archive_handler_in_background() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    register_archive_handler();
}

#[cfg(windows)]
fn register_archive_handler() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe = exe.to_string_lossy();
    let exe_name = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "v1.exe".to_owned());
    // The ProgId and its open command: what Explorer runs for a double-click.
    let _ = reg_set_str(r"Software\Classes\.v1p", None, ARCHIVE_PROG_ID);
    let _ = reg_set_str(r"Software\Classes\V1.Playlist", None, "V1 Playlist");
    let _ = reg_set_str(
        r"Software\Classes\V1.Playlist\DefaultIcon",
        None,
        &format!("\"{exe}\",0"),
    );
    let _ = reg_set_str(
        r"Software\Classes\V1.Playlist\shell\open\command",
        None,
        &format!("\"{exe}\" \"%1\""),
    );
    // Listed under Open With for the running executable, and as the legacy default candidate.
    let _ = reg_set_str(
        &format!(r"Software\Classes\Applications\{exe_name}\SupportedTypes"),
        Some(".v1p"),
        "",
    );
    let _ = reg_set_str(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.v1p\OpenWithProgids",
        Some(ARCHIVE_PROG_ID),
        "",
    );
    // The app's own capabilities, which is what the default-setting call below keys on.
    let _ = reg_set_str(r"Software\V1\Capabilities", Some("ApplicationName"), "V1");
    let _ = reg_set_str(
        r"Software\V1\Capabilities",
        Some("ApplicationDescription"),
        "V1 music player",
    );
    let _ = reg_set_str(
        r"Software\V1\Capabilities\FileAssociations",
        Some(".v1p"),
        ARCHIVE_PROG_ID,
    );
    let _ = reg_set_str(
        r"Software\RegisteredApplications",
        Some("V1"),
        r"Software\V1\Capabilities",
    );
    notify_shell_of_association_change();
    set_archive_default();
}

/// Set V1 as the default app for `.v1p` through the shell's own association API, unless it
/// already is. Windows 10 and later ignore the plain `Software\Classes` default alone; this
/// is the supported write (the same one the Settings app makes), and it is a no-op when V1 is
/// already the default, so a choice the listener made since is not fought on every launch
/// beyond that first claim.
#[cfg(windows)]
fn set_archive_default() {
    use windows::core::w;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{
        ApplicationAssociationRegistration, IApplicationAssociationRegistration, AL_USER,
        AT_FILEEXTENSION,
    };

    // SAFETY: a live COM object from this thread's apartment; strings outlive the calls.
    let registration: IApplicationAssociationRegistration = match unsafe {
        CoCreateInstance(
            &ApplicationAssociationRegistration,
            None,
            CLSCTX_INPROC_SERVER,
        )
    } {
        Ok(registration) => registration,
        Err(_) => return,
    };
    // Asked at the user level: the plain ProgId registration above already makes V1 the
    // *effective* handler, and there is nothing more to claim in that case.
    let already =
        unsafe { registration.QueryAppIsDefault(w!(".v1p"), AT_FILEEXTENSION, AL_USER, w!("V1")) }
            .map(|is_default| is_default.as_bool())
            .unwrap_or(false);
    if !already {
        let _ = unsafe { registration.SetAppAsDefault(w!("V1"), w!(".v1p"), AT_FILEEXTENSION) };
        let _ = unsafe { registration.SetAppAsDefaultAll(w!("V1")) };
    }
}

/// Tell Explorer the associations changed, so a double-click sees the new handler without a
/// sign-out.
#[cfg(windows)]
fn notify_shell_of_association_change() {
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(
            event_id: i32,
            flags: u16,
            item1: *const std::ffi::c_void,
            item2: *const std::ffi::c_void,
        );
    }
    /// `SHCNE_ASSOCCHANGED`.
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    // SAFETY: null item pointers are right for an association change with `SHCNF_IDLIST`.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
}

/// Set one `REG_SZ` value (the key's default when `value` is `None`) under the current user,
/// creating the key path as needed. Raw `advapi32` calls, in the same spirit as
/// [`set_process_id`]'s raw `shell32` call: three functions do not justify a dependency.
#[cfg(windows)]
fn reg_set_str(subkey: &str, value: Option<&str>, data: &str) -> bool {
    use std::ffi::c_void;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            key: *mut c_void,
            subkey: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            rights: u32,
            security: *const c_void,
            result: *mut *mut c_void,
            disposition: *mut u32,
        ) -> u32;
        fn RegSetValueExW(
            key: *mut c_void,
            value: *const u16,
            reserved: u32,
            kind: u32,
            data: *const u8,
            len: u32,
        ) -> u32;
        fn RegCloseKey(key: *mut c_void) -> u32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// `HKEY_CURRENT_USER` as the predefined handle value.
    const HKCU: *mut c_void = 0x8000_0001usize as *mut c_void;
    /// `KEY_SET_VALUE | KEY_CREATE_SUB_KEY`.
    const KEY_SET: u32 = 0x0002 | 0x0004;
    /// `REG_SZ`.
    const REG_SZ: u32 = 1;

    let subkey_wide = wide(subkey);
    let mut handle: *mut c_void = std::ptr::null_mut();
    // SAFETY: every string outlives its call, the key handle comes back from the create call
    // and is closed once below, and the value bytes are the wide string's own with its null.
    let created = unsafe {
        RegCreateKeyExW(
            HKCU,
            subkey_wide.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET,
            std::ptr::null(),
            &mut handle,
            std::ptr::null_mut(),
        )
    };
    if created != 0 || handle.is_null() {
        return false;
    }
    let value_wide = value.map(wide);
    let data_wide = wide(data);
    let data_bytes =
        unsafe { std::slice::from_raw_parts(data_wide.as_ptr() as *const u8, data_wide.len() * 2) };
    let set = unsafe {
        RegSetValueExW(
            handle,
            value_wide
                .as_ref()
                .map_or(std::ptr::null(), |name| name.as_ptr()),
            0,
            REG_SZ,
            data_bytes.as_ptr(),
            data_bytes.len() as u32,
        )
    };
    let _ = unsafe { RegCloseKey(handle) };
    set == 0
}

#[cfg(windows)]
fn set_process_id() {
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }

    let id: Vec<u16> = APP_ID.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `id` is a NUL-terminated UTF-16 string that outlives the call.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

#[cfg(windows)]
fn repair_shortcut() -> windows::core::Result<()> {
    use windows::core::{Interface, GUID, HSTRING, PROPVARIANT};
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::System::Com::{
        CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READWRITE,
    };
    use windows::Win32::UI::Shell::IShellLinkW;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};

    /// `PKEY_AppUserModel_ID`: {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5.
    const APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c_2855_9f79_4b39_a8d0_e1d4_2de1_d5f3),
        pid: 5,
    };
    /// `CLSID_ShellLink`.
    const SHELL_LINK: GUID = GUID::from_u128(0x0002_1401_0000_0000_c000_0000_0000_0046);

    let exe = std::env::current_exe()?;
    let Some(link_path) = start_menu_shortcut() else {
        return Ok(());
    };
    if let Some(parent) = link_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let path = hstring(&link_path);

    // SAFETY: every call below uses a live COM object created here; strings are NUL-terminated
    // HSTRINGs that outlive their calls.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&SHELL_LINK, None, CLSCTX_INPROC_SERVER)?;
        let persist: IPersistFile = link.cast()?;
        if link_path.is_file() {
            persist.Load(&path, STGM_READWRITE)?;
        } else {
            let target = hstring(&exe);
            link.SetPath(&target)?;
            link.SetDescription(&HSTRING::from("V1"))?;
            link.SetIconLocation(&target, 0)?;
            if let Some(dir) = exe.parent() {
                link.SetWorkingDirectory(&hstring(dir))?;
            }
        }

        let store: IPropertyStore = link.cast()?;
        let present = store
            .GetValue(&APP_USER_MODEL_ID)
            .ok()
            .is_some_and(|value| value.to_string() == APP_ID);
        if !present {
            let value = PROPVARIANT::from(APP_ID);
            store.SetValue(&APP_USER_MODEL_ID, &value)?;
            store.Commit()?;
            persist.Save(&path, BOOL(1))?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn start_menu_shortcut() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(std::path::PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\V1\V1.lnk"))
}

#[cfg(windows)]
fn hstring(path: &std::path::Path) -> windows::core::HSTRING {
    windows::core::HSTRING::from(path.as_os_str().to_string_lossy().as_ref())
}
