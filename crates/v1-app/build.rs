// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! Embeds the app icon into the Windows executable, so Explorer and the taskbar show it.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winres::WindowsResource::new()
            .set_icon("assets/icon/app.ico")
            // Explorer, Task Manager and the media flyout read these. Without them the crate name
            // ("v1-app") is shown instead of the product name.
            .set("ProductName", "V1")
            .set("FileDescription", "V1")
            .set("CompanyName", "Barusoup")
            .set(
                "LegalCopyright",
                "Copyright (c) 2026 Hunter Lehr (Barusoup)",
            )
            .set("OriginalFilename", "v1.exe")
            .set("InternalName", "V1")
            .compile()
            .expect("embed the app icon and version information");
    }
    goose_modules();
    v1http_sidecar();
}

/// With `--features goose-http`, compile the WinHTTP C sidecar
/// (`native/csidecar/v1http.c`) into a static library in `OUT_DIR` and link
/// it, for `httpget.rs`. Without the feature this is a no-op and covers are
/// fetched with reqwest. The compiler is located the same way as in
/// `vendor/dream-media/build.rs`: `$CL_PATH`, then `PATH`, then the newest
/// toolset under `C:\BuildTools\VC\Tools\MSVC`.
fn v1http_sidecar() {
    use std::path::PathBuf;
    use std::process::Command;

    if std::env::var_os("CARGO_FEATURE_GOOSE_HTTP").is_none() {
        return;
    }
    if cfg!(not(windows)) {
        panic!("v1-app: the `goose-http` feature needs Windows (the sidecar uses WinHTTP)");
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let sidecar = manifest.join("../../native/csidecar");
    let c_file = sidecar.join("v1http.c");
    let h_file = sidecar.join("v1http.h");
    for file in [&c_file, &h_file] {
        assert!(
            file.is_file(),
            "v1-app: `goose-http` needs the C sidecar at {}, which was not found",
            file.display()
        );
        println!("cargo:rerun-if-changed={}", file.display());
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let obj_file = out_dir.join("v1http.obj");
    let lib_file = out_dir.join("v1http.lib");

    let cl = find_cl().unwrap_or_else(|| {
        panic!(
            "v1-app: `goose-http` needs MSVC cl.exe, but none was found via \
             $CL_PATH, PATH, or C:\\BuildTools\\VC\\Tools\\MSVC\\*\\bin\\HostX64\\x64\\cl.exe; \
             install Visual Studio Build Tools (\"Desktop development with C++\") or set CL_PATH"
        )
    });
    let (include_env, lib_env) = msvc_env_for(&cl);

    let mut compile = Command::new(&cl);
    compile
        .arg("/nologo")
        .arg("/O2")
        .arg("/W4")
        .arg("/c")
        .arg(&c_file)
        .arg(format!("/Fo{}", obj_file.display()))
        .arg(format!("/I{}", sidecar.display()));
    if let Some(value) = &include_env {
        compile.env("INCLUDE", value);
    }
    if let Some(value) = &lib_env {
        compile.env("LIB", value);
    }
    run_checked(&mut compile, &cl);

    let lib_exe = cl.parent().expect("cl.exe has a parent dir").join("lib.exe");
    assert!(
        lib_exe.is_file(),
        "v1-app: lib.exe was not found beside cl.exe at {}",
        lib_exe.display()
    );
    let mut archive = Command::new(&lib_exe);
    archive
        .arg("/nologo")
        .arg(format!("/OUT:{}", lib_file.display()))
        .arg(&obj_file);
    run_checked(&mut archive, &lib_exe);

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=v1http");
}

fn run_checked(cmd: &mut std::process::Command, program: &std::path::Path) {
    let output = cmd
        .output()
        .unwrap_or_else(|error| panic!("v1-app: failed to run {}: {error}", program.display()));
    assert!(
        output.status.success(),
        "v1-app: {} failed ({}):\n{}{}",
        program.display(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn find_cl() -> Option<std::path::PathBuf> {
    use std::path::{Path, PathBuf};
    if let Some(path) = std::env::var_os("CL_PATH") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
        panic!("v1-app: CL_PATH is set to {} but that file does not exist", path.display());
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("cl.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let tools_dir = Path::new(r"C:\BuildTools\VC\Tools\MSVC");
    let mut versions: Vec<(Vec<u64>, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(tools_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let key: Option<Vec<u64>> = name.split('.').map(|p| p.parse().ok()).collect();
            if let Some(key) = key {
                let cl = entry
                    .path()
                    .join("bin")
                    .join("HostX64")
                    .join("x64")
                    .join("cl.exe");
                if cl.is_file() {
                    versions.push((key, cl));
                }
            }
        }
    }
    versions.sort();
    versions.pop().map(|(_, cl)| cl)
}

/// `INCLUDE`/`LIB` values for running a full-path `cl.exe` without a
/// developer-prompt environment, from the MSVC tree holding `cl.exe` plus
/// the newest Windows 10 SDK. `(None, None)` when `cl.exe` does not have
/// the MSVC shape, leaving the inherited environment untouched.
fn msvc_env_for(
    cl: &std::path::Path,
) -> (Option<std::ffi::OsString>, Option<std::ffi::OsString>) {
    use std::path::Path;
    let Some(x64) = cl.parent() else { return (None, None) };
    let Some(host) = x64.parent() else { return (None, None) };
    let Some(bin) = host.parent() else { return (None, None) };
    if bin.file_name().and_then(|n| n.to_str()) != Some("bin") {
        return (None, None);
    }
    let Some(msvc_root) = bin.parent() else { return (None, None) };
    if !msvc_root.join("include").is_dir() {
        return (None, None);
    }

    let mut includes = vec![msvc_root.join("include")];
    let mut libs = vec![msvc_root.join("lib").join("x64")];
    let sdk_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10");
    let mut versions: Vec<(Vec<u64>, String)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(sdk_root.join("Include")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let key: Option<Vec<u64>> = name.split('.').map(|p| p.parse().ok()).collect();
            if let Some(key) = key {
                versions.push((key, name));
            }
        }
    }
    versions.sort();
    if let Some((_, name)) = versions.pop() {
        let include_root = sdk_root.join("Include").join(&name);
        let lib_root = sdk_root.join("Lib").join(&name);
        for sub in ["ucrt", "shared", "um"] {
            let dir = include_root.join(sub);
            if dir.is_dir() {
                includes.push(dir);
            }
        }
        for sub in ["um\\x64", "ucrt\\x64"] {
            let dir = lib_root.join(sub);
            if dir.is_dir() {
                libs.push(dir);
            }
        }
    }
    (
        Some(std::env::join_paths(&includes).expect("INCLUDE paths")),
        Some(std::env::join_paths(&libs).expect("LIB paths")),
    )
}

/// With a `goose-*` feature enabled, link the matching Goose module
/// from `native/build/` (built by `native/build-backends.ps1`) and
/// copy its DLL beside the built binaries so they can load it.
/// Without the feature, no-op for that module.
fn goose_modules() {
    use std::path::PathBuf;
    // (feature env var, DLL stem in native/build)
    let modules = [
        ("CARGO_FEATURE_GOOSE_BACKGROUND", "v1background"),
        ("CARGO_FEATURE_GOOSE_PREFS", "v1prefs"),
        ("CARGO_FEATURE_GOOSE_CLOCK", "v1clock"),
        ("CARGO_FEATURE_GOOSE_ANIM", "v1anim"),
        ("CARGO_FEATURE_GOOSE_PLAYLIST", "v1playlist"),
        ("CARGO_FEATURE_GOOSE_LIBRARY", "v1library"),
        ("CARGO_FEATURE_GOOSE_BACKEND", "v1backend"),
    ];
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let native_build = manifest.join("../../native/build");
    let enabled: Vec<&str> = modules
        .iter()
        .filter(|(env, _)| std::env::var_os(env).is_some())
        .map(|(_, stem)| *stem)
        .collect();
    for stem in &enabled {
        let dll = native_build.join(format!("{stem}.dll"));
        let lib = native_build.join(format!("{stem}.lib"));
        println!("cargo:rerun-if-changed={}", dll.display());
        println!("cargo:rerun-if-changed={}", lib.display());
        assert!(
            dll.exists() && lib.exists(),
            "{stem} needs {dll:?} and {lib:?}; build them with ./native/build-backends.ps1"
        );
    }
    if enabled.is_empty() {
        return;
    }
    // No import-library linking: every Goose DLL exports `goose_init`,
    // and MSVC binds all modules' goose_init references to the first
    // DLL defining it. Modules LoadLibrary their DLL at runtime instead
    // (see the goose_ffi modules); the copies below put each DLL beside
    // the built binaries for the loader search path.

    // Test binaries can land in any ancestor of OUT_DIR within the
    // workspace depending on the harness; put each DLL next to all of
    // them — but never above (or in) the workspace root.
    let workspace = manifest.join("../..");
    let Ok(workspace) = workspace.canonicalize() else {
        return;
    };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for dir in out_dir.ancestors() {
        let Ok(dir_canon) = dir.canonicalize() else {
            continue;
        };
        if !dir_canon.starts_with(&workspace) || dir_canon == workspace {
            break;
        }
        for stem in &enabled {
            let name = format!("{stem}.dll");
            let _ = std::fs::copy(
                native_build.join(&name),
                dir.join(&name),
            );
            let _ = std::fs::copy(
                native_build.join(&name),
                dir.join("deps").join(&name),
            );
        }
    }
}
