# Why this copy exists

This is [`barusoup/dream`](https://github.com/barusoup/dream) at `main` (`c69f873`, 2026-12-13;
merged onto the previous base `799f744`),
vendored so V1 builds against a known engine and keeps a few app-specific changes that upstream
does not carry.

Windows is the only target, as upstream's `main` is Windows-only (macOS + Metal lives on
`macos-metal`; Linux is unsupported). The `src/bin/strata_dream` demo binary added upstream after
`799f744` is not vendored: it is a standalone chat client, and nothing in it is used by V1.

## Local changes on top of upstream

- `GpuContext::supports_bc()` plus the `texture_compression_bc` device feature, and
  `GpuTexture::from_bc7` / `blank_bc7` in `src/texture/gpu.rs` — the custom background is uploaded
  as BC7 (4:1 VRAM) when the GPU supports it. `src/texture/upload.rs` accepts BC7 too, for the
  animated background's asynchronous uploads.
- `DrawList::backdrop_rect` and `DrawList::concave_corner` in `src/bedframe/draw.rs`, with the
  concave mode kept in the UA `finish()` scale pass and in `src/bedframe/ui.wgsl`, for the
  frosted-glass chrome and the sidebar's inward fillets.
- `Ui::label_wrapped_scaled` in `src/bedframe/widgets/controls.rs` — scales an already laid-out
  text run without re-rasterizing, used for the animated lyric transitions.
- `text_field` in `src/bedframe/widgets/text.rs` — its horizontal scroll now relaxes when text is
  removed or the field widens, so deleting or retyping no longer leaves the start of a short value
  clipped off-screen. V1's inline playlist rename depends on this.

## Keeping this copy current

The base is a plain upstream commit, so a future update is a three-way merge:

```
git clone https://github.com/barusoup/dream upstream
cd upstream
git checkout -B v1 <old-base>
rsync -a --delete --exclude=.git --exclude=target /path/to/V1/vendor/dream/ ./
git add -A && git commit -m "V1 patches on <old-base>"
git merge <new-base>
```

Resolve conflicts toward upstream except for the local changes listed above. After copying the
merged tree back, drop `src/bin/strata_dream` and this file stays as the record of the patches.
