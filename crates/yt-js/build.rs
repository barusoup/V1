// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! With `--features v1js`, compiles the vendored C sidecar in
//! `native/csidecar` (quickjs-ng plus the thin `v1js.c` wrapper) into a static
//! library in `OUT_DIR` and links it. Without the feature this script does
//! nothing and the rquickjs engine is used, exactly as before.
//!
//! `cl.exe` is discovered in this order:
//! 1. the `V1JS_CL_EXE` environment variable (path to `cl.exe`, or its dir),
//! 2. `PATH`,
//! 3. the newest `C:\BuildTools\VC\Tools\MSVC\*\bin\HostX64\x64\cl.exe`.
//!
//! When the compiler path has the MSVC tools shape
//! (`<root>\bin\HostX64\x64\cl.exe`) and `INCLUDE` is not already set, the
//! compiler environment is built from that MSVC tree plus the newest Windows
//! Kits SDK (ucrt/shared/um/winrt/cppwinrt includes, ucrt/um x64 libs),
//! preserving any existing `INCLUDE`/`LIB`. `lib.exe` beside `cl.exe`
//! (falling back to `PATH`, then the same MSVC directory) archives the
//! objects. Upstream QuickJS builds at `/O2` with no `/WX`; `v1js.c` at
//! `/W4`; the CRT is `/MD`, matching the MSVC Rust targets.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if env::var_os("CARGO_FEATURE_V1JS").is_none() {
        return;
    }
    if !cfg!(windows) {
        panic!("the v1js feature builds the C sidecar with cl.exe and is Windows-only");
    }
    println!("cargo:rerun-if-env-changed=V1JS_CL_EXE");
    println!("cargo:rerun-if-env-changed=INCLUDE");
    println!("cargo:rerun-if-env-changed=LIB");

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let sidecar = manifest.join("../../native/csidecar");
    let quickjs_dir = sidecar.join("quickjs");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    let cl = find_tool("V1JS_CL_EXE", "cl.exe").unwrap_or_else(|| {
        panic!(
            "the v1js feature needs cl.exe, but none was found: set V1JS_CL_EXE to its path, \
             put the MSVC bin directory on PATH (or load a Visual Studio developer \
             environment), or install the MSVC build tools under \
             C:\\BuildTools\\VC\\Tools\\MSVC"
        )
    });
    let lib = find_lib(&cl).unwrap_or_else(|| {
        panic!(
            "the v1js feature needs lib.exe beside cl.exe ({:?}) or on PATH; \
             install the full MSVC build tools",
            cl.parent()
        )
    });
    let envs = compiler_env(&cl);

    let upstream = ["quickjs.c", "dtoa.c", "libregexp.c", "libunicode.c"];
    let mut objects: Vec<PathBuf> = Vec::new();
    for name in &upstream {
        rerun(&quickjs_dir.join(name));
        objects.push(compile(&cl, &envs, &quickjs_dir.join(name), &out_dir, &["/O2"], &sidecar, &quickjs_dir));
    }
    for header in [
        "quickjs.h", "dtoa.h", "libregexp.h", "libunicode.h", "cutils.h", "list.h",
        "quickjs-atom.h", "quickjs-c-atomics.h", "quickjs-opcode.h", "libregexp-opcode.h",
        "libunicode-table.h", "builtin-array-fromasync.h", "builtin-iterator-zip.h",
        "builtin-iterator-zip-keyed.h",
    ] {
        rerun(&quickjs_dir.join(header));
    }
    rerun(&sidecar.join("v1js.c"));
    rerun(&sidecar.join("v1js.h"));
    objects.push(compile(&cl, &envs, &sidecar.join("v1js.c"), &out_dir, &["/W4"], &sidecar, &quickjs_dir));

    let archive = out_dir.join("v1js.lib");
    let mut cmd = Command::new(&lib);
    cmd.arg("/nologo")
        .arg(format!("/OUT:{}", archive.display()))
        .args(&objects)
        .envs(envs.iter().map(|(k, v)| (k, v)));
    run(&mut cmd, "lib.exe");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=v1js");
}

fn rerun(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

fn run(cmd: &mut Command, what: &str) {
    let out = cmd.output().unwrap_or_else(|e| panic!("failed to run {what}: {e}"));
    assert!(
        out.status.success(),
        "{what} failed ({})\nstdout:\n{}\nstderr:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn compile(
    cl: &Path,
    envs: &[(OsString, OsString)],
    src: &Path,
    out_dir: &Path,
    flags: &[&str],
    sidecar: &Path,
    quickjs_dir: &Path,
) -> PathBuf {
    let stem = src.file_stem().unwrap().to_string_lossy().into_owned();
    let obj = out_dir.join(format!("{stem}.obj"));
    let mut cmd = Command::new(cl);
    cmd.arg("/nologo")
        .arg("/c")
        .arg("/std:c11")
        .arg("/MD")
        .args(flags)
        .arg("/D_CRT_SECURE_NO_WARNINGS")
        .arg(format!("/I{}", sidecar.display()))
        .arg(format!("/I{}", quickjs_dir.display()))
        .arg(format!("/Fo{}", obj.display()))
        .arg(src)
        .envs(envs.iter().map(|(k, v)| (k, v)));
    run(&mut cmd, &format!("cl.exe ({stem}.c)"));
    obj
}

/// `cl.exe`/`lib.exe` discovery: env override, then PATH, then the newest
/// toolset under `C:\BuildTools\VC\Tools\MSVC`.
fn find_tool(env_name: &str, exe: &str) -> Option<PathBuf> {
    if let Some(v) = env::var_os(env_name) {
        let p = PathBuf::from(&v);
        if p.is_dir() {
            let cand = p.join(exe);
            if cand.exists() {
                return Some(cand);
            }
        } else if p.exists() {
            return Some(p);
        }
    }
    on_path(exe).or_else(|| newest_buildtools(exe))
}

fn find_lib(cl: &Path) -> Option<PathBuf> {
    if let Some(dir) = cl.parent() {
        let cand = dir.join("lib.exe");
        if cand.exists() {
            return Some(cand);
        }
    }
    if let Some(root) = msvc_root(cl) {
        let cand = root.join("bin").join("HostX64").join("x64").join("lib.exe");
        if cand.exists() {
            return Some(cand);
        }
    }
    on_path("lib.exe")
}

fn on_path(exe: &str) -> Option<PathBuf> {
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .map(|d| d.join(exe))
            .find(|p| p.exists())
    })
}

fn newest_buildtools(exe: &str) -> Option<PathBuf> {
    let root = Path::new(r"C:\BuildTools\VC\Tools\MSVC");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    versions.reverse();
    versions.iter().find_map(|v| {
        let cand = v.join("bin").join("HostX64").join("x64").join(exe);
        cand.exists().then_some(cand)
    })
}

/// `<root>\bin\HostX64\x64\cl.exe` -> `<root>`, when that shape exists.
fn msvc_root(cl: &Path) -> Option<PathBuf> {
    let root = cl
        .ancestors()
        .nth(4)
        .map(Path::to_path_buf)?;
    root.join("include").exists().then_some(root)
}

fn newest_sdk_include_lib() -> Option<(PathBuf, PathBuf)> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = env::var_os("WindowsSdkDir") {
        roots.push(PathBuf::from(dir));
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10"));
    roots.push(PathBuf::from(r"C:\Program Files\Windows Kits\10"));
    for root in roots {
        let include_root = root.join("Include");
        let mut versions: Vec<PathBuf> = match std::fs::read_dir(&include_root) {
            Ok(rd) => rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect(),
            Err(_) => continue,
        };
        versions.sort();
        versions.reverse();
        if let Some(ver) = versions.into_iter().next() {
            let name = ver.file_name()?.to_string_lossy().into_owned();
            return Some((ver, root.join("Lib").join(name)));
        }
    }
    None
}

/// `INCLUDE`/`LIB` pairs to pass to cl/lib: only derived when the compiler
/// path reveals an MSVC tree and `INCLUDE` is not already set; existing
/// values are kept and prepended to.
fn compiler_env(cl: &Path) -> Vec<(OsString, OsString)> {
    let mut envs: Vec<(OsString, OsString)> = Vec::new();
    if env::var_os("INCLUDE").is_some() {
        return envs;
    }
    let Some(msvc) = msvc_root(cl) else {
        return envs;
    };
    let join_env = |parts: Vec<PathBuf>, existing: Option<OsString>| -> OsString {
        let mut all: Vec<PathBuf> = parts;
        if let Some(ex) = existing {
            all.extend(env::split_paths(&ex));
        }
        env::join_paths(all).unwrap_or_default()
    };
    let mut includes = vec![msvc.join("include")];
    let mut libs = vec![msvc.join("lib").join("x64")];
    if let Some((inc, lib)) = newest_sdk_include_lib() {
        for sub in ["ucrt", "shared", "um", "winrt", "cppwinrt"] {
            let p = inc.join(sub);
            if p.exists() {
                includes.push(p);
            }
        }
        for sub in ["ucrt", "um"] {
            let p = lib.join(sub).join("x64");
            if p.exists() {
                libs.push(p);
            }
        }
    }
    envs.push(("INCLUDE".into(), join_env(includes, None)));
    envs.push(("LIB".into(), join_env(libs, env::var_os("LIB"))));
    envs
}
