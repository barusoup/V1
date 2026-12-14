//! With `--features goose-pick`, checks the Goose pick module
//! (`native/build/v1pick.dll`, built by `native/build-backends.ps1`)
//! and copies the DLL beside the built binaries so they can load it
//! at runtime (not linked: see the note in `pick.rs`).
//! Without the feature nothing here happens and the pure-Rust
//! implementation in `pick.rs` is used.

use std::env;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let native_build = manifest.join("../../native/build");
    let dll = native_build.join("v1pick.dll");
    let lib = native_build.join("v1pick.lib");
    println!("cargo:rerun-if-changed={}", dll.display());
    println!("cargo:rerun-if-changed={}", lib.display());

    if env::var_os("CARGO_FEATURE_GOOSE_PICK").is_none() {
        return;
    }
    assert!(
        dll.exists() && lib.exists(),
        "goose-pick needs {dll:?} and {lib:?}; build them with ./native/build-backends.ps1"
    );
    // Test binaries can land in any ancestor of OUT_DIR within the
    // workspace depending on the harness (out/, the hash dir, deps/,
    // the profile dir), and the exact depth varies, so put the DLL
    // next to all of them — but never above (or in) the workspace root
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
        let _ = std::fs::copy(&dll, dir.join("v1pick.dll"));
        let _ = std::fs::copy(&dll, dir.join("deps/v1pick.dll"));
    }
}
