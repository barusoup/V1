//! Build script for the opt-in `v1proc` feature: compiles
//! `../../native/csidecar/v1proc.c` into a static library in `OUT_DIR`
//! with MSVC `cl.exe`/`lib.exe`, and links it into the crate. Without the
//! feature this script does nothing and the pure-Rust process layer in
//! `src/process.rs` is used unchanged. No external crates are used: the
//! compiler is located by hand so a plain `cargo build --features v1proc`
//! works on a machine with Visual Studio Build Tools installed but with no
//! developer prompt environment loaded.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if env::var_os("CARGO_FEATURE_V1PROC").is_none() {
        return;
    }
    if !cfg!(windows) {
        panic!("dream-media: the `v1proc` feature requires Windows (the C sidecar uses CreateProcessW)");
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let sidecar_dir = manifest_dir.join("../../native/csidecar");
    let c_file = sidecar_dir.join("v1proc.c");
    let h_file = sidecar_dir.join("v1proc.h");
    for file in [&c_file, &h_file] {
        if !file.is_file() {
            panic!(
                "dream-media: `v1proc` feature needs the C sidecar at {}, which was not found",
                file.display()
            );
        }
        println!("cargo:rerun-if-changed={}", file.display());
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let obj_file = out_dir.join("v1proc.obj");
    let lib_file = out_dir.join("v1proc.lib");

    let cl = find_cl().unwrap_or_else(|| {
        panic!(
            "dream-media: `v1proc` feature needs MSVC cl.exe, but none was found via \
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
        .arg(format!("/I{}", sidecar_dir.display()));
    if let Some(value) = &include_env {
        compile.env("INCLUDE", value);
    }
    if let Some(value) = &lib_env {
        compile.env("LIB", value);
    }
    run_checked(&mut compile, &cl);

    let lib_exe = cl.parent().expect("cl.exe has a parent dir").join("lib.exe");
    if !lib_exe.is_file() {
        panic!(
            "dream-media: lib.exe was not found beside cl.exe at {}",
            lib_exe.display()
        );
    }
    let mut archive = Command::new(&lib_exe);
    archive
        .arg("/nologo")
        .arg(format!("/OUT:{}", lib_file.display()))
        .arg(&obj_file);
    run_checked(&mut archive, &lib_exe);

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=v1proc");
}

fn run_checked(cmd: &mut Command, program: &Path) {
    let output = cmd
        .output()
        .unwrap_or_else(|error| panic!("dream-media: failed to run {}: {error}", program.display()));
    if !output.status.success() {
        panic!(
            "dream-media: {} failed ({}):\n{}{}",
            program.display(),
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// Locate `cl.exe`: (1) `$CL_PATH`, (2) `PATH`, (3) the newest
/// `C:\BuildTools\VC\Tools\MSVC\<version>\bin\HostX64\x64\cl.exe`.
fn find_cl() -> Option<PathBuf> {
    if let Some(path) = env::var_os("CL_PATH") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
        panic!(
            "dream-media: CL_PATH is set to {} but that file does not exist",
            path.display()
        );
    }
    if let Some(path) = env::var_os("PATH") {
        for dir in env::split_paths(&path) {
            for name in ["cl.exe", "cl"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let tools_dir = Path::new(r"C:\BuildTools\VC\Tools\MSVC");
    let mut versions: Vec<(Vec<u64>, PathBuf)> = Vec::new();
    for entry in read_dir_best_effort(tools_dir) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(version) = version_key(&name) {
            let cl = entry
                .path()
                .join("bin")
                .join("HostX64")
                .join("x64")
                .join("cl.exe");
            if cl.is_file() {
                versions.push((version, cl));
            }
        }
    }
    versions.sort();
    versions.pop().map(|(_, cl)| cl)
}

/// `INCLUDE`/`LIB` env values for running a full-path `cl.exe` without a
/// developer-prompt environment, taken from the MSVC tools directory that
/// holds `cl.exe` (`VC\Tools\MSVC\<ver>\include`, `lib\x64`) plus the newest
/// Windows 10 SDK (`Windows Kits\10\Include\<ver>` with `ucrt`, `shared`,
/// `um`; `Lib\<ver>\um\x64` and `Lib\<ver>\ucrt\x64`). Returns `(None, None)`
/// when the `cl.exe` path does not have that shape, so the inherited
/// environment is left untouched.
fn msvc_env_for(cl: &Path) -> (Option<OsString>, Option<OsString>) {
    // cl.exe lives at <msvc_root>/bin/HostX64/x64/cl.exe.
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

    let mut includes = vec![
        msvc_root.join("include"),
    ];
    let mut libs = vec![msvc_root.join("lib").join("x64")];
    if let Some(sdk) = newest_sdk() {
        let (include_root, lib_root) = sdk;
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
    } else {
        eprintln!(
            "dream-media: warning: no Windows Kits 10 SDK found under \
             C:\\Program Files (x86)\\Windows Kits\\10; compiling v1proc.c \
             with only the MSVC include/lib dirs (windows.h may be missing)"
        );
    }
    (
        Some(env::join_paths(&includes).expect("INCLUDE paths")),
        Some(env::join_paths(&libs).expect("LIB paths")),
    )
}

/// Newest SDK version present under both `Include` and `Lib`.
fn newest_sdk() -> Option<(PathBuf, PathBuf)> {
    let root = Path::new(r"C:\Program Files (x86)\Windows Kits\10");
    let mut versions: Vec<(Vec<u64>, String)> = Vec::new();
    for entry in read_dir_best_effort(&root.join("Include")) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(version) = version_key(&name) {
            versions.push((version, name));
        }
    }
    versions.sort();
    while let Some((_, name)) = versions.pop() {
        let include_root = root.join("Include").join(&name);
        let lib_root = root.join("Lib").join(&name);
        if include_root.is_dir() && lib_root.is_dir() {
            return Some((include_root, lib_root));
        }
    }
    None
}

/// Numeric dotted version (`14.44.35207`, `10.0.26100.0`) as a sort key.
fn version_key(name: &str) -> Option<Vec<u64>> {
    let mut key = Vec::new();
    for part in name.split('.') {
        key.push(part.parse::<u64>().ok()?);
    }
    if key.is_empty() { None } else { Some(key) }
}

fn read_dir_best_effort(dir: &Path) -> Vec<std::fs::DirEntry> {
    std::fs::read_dir(dir)
        .map(|entries| entries.filter_map(Result::ok).collect())
        .unwrap_or_default()
}
