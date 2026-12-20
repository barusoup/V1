<p align="center">
  <img src="crates/v1-app/assets/icon/app-256.png" width="128" alt="V1 icon">
</p>

<h1 align="center">V1</h1>

A native YouTube Music client written in Rust. The interface is drawn by
[Dream](https://github.com/barusoup/dream), a Rust rendering engine. Catalogue and search come from
YouTube Music's InnerTube API, and audio is decoded with FFmpeg. There is no WebView or browser engine.

Lyrics are synced line by line from Boidu (the Better Lyrics API), with
[LRCLIB](https://lrclib.net) as a fallback.

## Platform support

Windows is the current target. macOS is planned (Apple Silicon + Metal); Linux is not supported.

## Requirements

- Windows 10/11 on x86-64
- Stable Rust (validated with Rust 1.96.1; the workspace includes Rust 2024 crates and current dependency versions)
- A GPU with Vulkan 1.3
- To run from source: `ffmpeg` and `ffprobe` on `PATH`, set `DREAM_FFMPEG` and `DREAM_FFPROBE`,
  or copy both programs into an `ffmpeg\` folder beside `v1.exe` (the layout the installer uses).
  The Windows installer always bundles them in that folder.

## Install

On Windows, download `V1-Setup-<version>.exe` from the [Releases](https://github.com/barusoup/V1/releases) page.
The installer includes FFmpeg and ffprobe.

V1 checks GitHub for a newer full release in the background and prefetches the verified installer.
When it is ready, an **Update** entry appears above Settings; clicking it restarts V1, installs the
update and relaunches the new version. Only installed copies update: a build run from a folder
never writes to itself.

Only one copy runs at a time. While a self-update replaces the app, launches made before the updated
copy starts exit silently, so the new instance opens cleanly.

## Running

```
cargo run -p v1-app --release
```

## License

V1 is source-available under the [Blackwall License, Version 1.1](LICENSE). You can use, modify and
share it, including as the basis of a fork. Forks must stay public in source form under the same
license, credit V1 and Barusoup, not charge money for the software or lock any feature behind a
paywall, and not use the "V1" name or icon for their own product.

## Credits

- **Dream Engine** and **Dream Media Handler** by Hunter Lehr ([Barusoup](https://github.com/barusoup)),
  vendored in `vendor/`. Both carry local changes, described in
  [Dream's README](vendor/dream/README-v1.md) and
  [Dream Media's README](vendor/dream-media/README-v1.md).
- Fonts and icons are listed in [NOTICE](NOTICE). Rust dependencies and their licenses are listed
  in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

V1 is not affiliated with or endorsed by YouTube or Google.
