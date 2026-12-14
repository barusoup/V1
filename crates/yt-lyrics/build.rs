//! With `--features goose-lyrics`, requires the Goose lyrics module
//! (`native/build/v1lyrics.dll`, built by `native/build-backends.ps1`)
//! and copies the DLL beside the built binaries so they can load it at runtime.
//! Without the feature nothing here happens and the pure-Rust parsers
//! in `model.rs`/`lrc.rs`/`ttml.rs` are used.

use std::env;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let native_build = manifest.join("../../native/build");
    let dll = native_build.join("v1lyrics.dll");
    let lib = native_build.join("v1lyrics.lib");
    println!("cargo:rerun-if-changed={}", dll.display());
    println!("cargo:rerun-if-changed={}", lib.display());

    if env::var_os("CARGO_FEATURE_GOOSE_LYRICS").is_none() {
        return;
    }
    assert!(
        dll.exists() && lib.exists(),
        "goose-lyrics needs {dll:?} and {lib:?}; build them with ./native/build-backends.ps1"
    );

    // Test binaries can land in any ancestor of OUT_DIR within the
    // workspace depending on the harness (out/, the hash dir, deps/,
    // the profile dir), and the exact depth varies, so put the DLL
    // next to all of them — but never above the workspace root
    // (two levels up from this crate's manifest dir).
    let workspace = manifest.join("../..");
    let Ok(workspace) = workspace.canonicalize() else {
        return;
    };
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    for dir in out_dir.ancestors() {
        let Ok(dir_canon) = dir.canonicalize() else {
            continue;
        };
        if !dir_canon.starts_with(&workspace) || dir_canon == workspace {
            break;
        }
        let _ = std::fs::copy(&dll, dir.join("v1lyrics.dll"));
        let _ = std::fs::copy(&dll, dir.join("deps/v1lyrics.dll"));
    }
}
