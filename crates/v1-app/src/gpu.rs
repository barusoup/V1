// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! Textures the UI draws: icons, album covers and looping playlist thumbnails.
//!
//! Building a frame is pure CPU work with no access to the device, so drawing code only *asks* for
//! textures: a missing one is recorded, the frame draws a stand-in (a nearby icon size, or a
//! placeholder tile), and the host makes the texture before the next frame. Covers arrive decoded
//! from the network thread; icons are rasterized here on demand.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dream::gfx::GpuContext;
use dream::texture::{GpuTexture, SamplerDesc, TextureFormat, TextureOptions, TextureUploader};
use dream::ui::Color;
use image_webp::{DecodingError, WebPDecoder};

use crate::background::{encode_bc7_rgba, BackgroundImage, BackgroundPixels};
use crate::icons::{self, Icon};
use crate::theme;

/// A decoded cover waiting to be uploaded.
pub struct CoverImage {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The backgroundless V1 mark for the sidebar, in the app's grey text colour (`theme::MUTED`) with
/// no outline. Rendered from `assets/icon/V1_wordmark.svg`.
const WORDMARK_PNG: &[u8] = include_bytes!("../assets/icon/V1_wordmark_sidebar.png");

/// Covers uploaded per frame. Each upload is a blocking round trip to the GPU; see [`Gpu::sync`].
const COVER_UPLOADS_PER_FRAME: usize = 4;

/// How many cover textures are kept. A 256×256 RGBA cover is 256 KiB, so this bounds the cover
/// cache to 16 MiB; a screenful of rows and pages is far below it. Older covers are dropped first,
/// and a row that still shows one simply asks for it again on the next frame.
const COVER_CACHE: usize = 64;
/// Keep decoded covers waiting for upload within the same 16 MiB budget as the texture cache.
const COVER_PENDING: usize = 64;

/// Session cache cap for extracted album cover accent colours. Colours are 4 bytes each, so
/// keeping hundreds in memory avoids re-extracting even after a cover texture is evicted.
const COVER_COLOR_CACHE: usize = 512;

/// How many playlist clips may play at once. Only clips the last frame actually drew are asked
/// for, so a hidden page costs nothing; this bounds a wall of visible animated thumbnails.
const MAX_ACTIVE_CLIPS: usize = 10;

/// An animated WebP thumbnail, decoded in this process. Unlike a video session this holds one
/// reusable RGBA frame buffer and the small compressed file, with no child process or pipe.
struct WebpClip {
    bytes: Arc<[u8]>,
    decoder: WebPDecoder<Cursor<Arc<[u8]>>>,
    /// The frame buffer, reused for every frame of every loop.
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    /// How long the frame currently on screen stays up.
    frame_ms: u32,
    /// When the next frame is due.
    next_due: Instant,
}

impl WebpClip {
    fn open(path: &Path, now: Instant) -> Option<WebpClip> {
        let bytes: Arc<[u8]> = std::fs::read(path).ok()?.into();
        let mut decoder = WebPDecoder::new(Cursor::new(Arc::clone(&bytes))).ok()?;
        // A clip baked from a one-frame GIF can collapse to a still. That is fine: the poster is
        // already the right picture, so it simply stays still.
        if !decoder.is_animated() || decoder.num_frames() < 2 || !decoder.has_alpha() {
            return None;
        }
        let (width, height) = decoder.dimensions();
        let frame_bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0 || height == 0 || decoder.output_buffer_size() != Some(frame_bytes) {
            return None;
        }
        let mut pixels = vec![0u8; frame_bytes];
        let frame_ms = decoder.read_frame(&mut pixels).ok()?;
        Some(WebpClip {
            bytes,
            decoder,
            pixels,
            width,
            height,
            frame_ms,
            next_due: now,
        })
    }

    /// Decode the next frame into the reused buffer and return its display time. At the end of the
    /// file the decoder rewinds, so playback loops without reopening or allocating anything.
    fn next_frame(&mut self) -> Option<u32> {
        match self.decoder.read_frame(&mut self.pixels) {
            Ok(ms) => Some(ms),
            Err(DecodingError::NoMoreFrames) => {
                let mut decoder = WebPDecoder::new(Cursor::new(Arc::clone(&self.bytes))).ok()?;
                if decoder.output_buffer_size() != Some(self.pixels.len()) {
                    return None;
                }
                let ms = decoder.read_frame(&mut self.pixels).ok()?;
                self.decoder = decoder;
                Some(ms)
            }
            Err(_) => None,
        }
    }
}

/// Where a playlist clip's frames come from. New uploads are animated WebP; clips saved by earlier
/// builds are still video files, so those keep using the video player.
enum ClipKind {
    Webp(Box<WebpClip>),
    /// Boxed: a video session is much larger than the in-process thumbnail player, and the enum is
    /// kept small for every clip that does not need one.
    Video(Option<Box<dream_media::VideoPlayer>>),
    /// The file could not be opened or decoded; the playlist's still poster stays on screen.
    Unavailable,
}

/// A playlist's looping clip, playing. `texture` is its latest frame, once one has been produced.
struct ClipPlayer {
    path: PathBuf,
    kind: ClipKind,
    texture: Option<Arc<GpuTexture>>,
}

impl ClipPlayer {
    fn open(ctx: &Arc<GpuContext>, path: &Path, now: Instant) -> ClipPlayer {
        let webp = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"));
        let kind = if webp {
            match WebpClip::open(path, now) {
                Some(clip) => ClipKind::Webp(Box::new(clip)),
                None => ClipKind::Unavailable,
            }
        } else {
            let options = dream_media::PlayerOptions {
                max_size: (512, 512),
                audio: false,
                looping: true,
                hwaccel: false,
            };
            ClipKind::Video(
                dream_media::VideoPlayer::open(ctx, path, options)
                    .ok()
                    .map(Box::new),
            )
        };
        ClipPlayer {
            path: path.to_path_buf(),
            kind,
            texture: None,
        }
    }

    /// Whether a decoder is alive. A missing one leaves the still poster up and needs no frames.
    fn live(&self) -> bool {
        match &self.kind {
            ClipKind::Webp(_) => true,
            ClipKind::Video(player) => player.is_some(),
            ClipKind::Unavailable => false,
        }
    }

    /// Make the first frame's texture or advance playback to the frame due now. `uploader` is one
    /// shared staging ring for every WebP clip, so idle clips cost no staging memory.
    fn advance(
        &mut self,
        ctx: &Arc<GpuContext>,
        uploader: &mut Option<TextureUploader>,
        now: Instant,
    ) {
        let mut failed = false;
        match &mut self.kind {
            ClipKind::Webp(clip) => {
                if self.texture.is_none() {
                    if uploader.is_none() {
                        *uploader = Some(TextureUploader::new(ctx));
                    }
                    let staging = uploader.as_mut().expect("clip uploader");
                    let texture = GpuTexture::blank(
                        ctx,
                        "playlist clip",
                        clip.width,
                        clip.height,
                        TextureOptions {
                            format: TextureFormat::Srgb,
                            sampler: SamplerDesc::default(),
                            mip_levels: Some(1),
                        },
                    );
                    staging.upload(&texture, &clip.pixels);
                    clip.next_due = now + Duration::from_millis(u64::from(clip.frame_ms.max(1)));
                    self.texture = Some(Arc::new(texture));
                } else if now >= clip.next_due {
                    match clip.next_frame() {
                        Some(ms) => {
                            if let (Some(texture), Some(staging)) =
                                (self.texture.as_ref(), uploader.as_mut())
                            {
                                staging.upload(texture, &clip.pixels);
                            }
                            clip.next_due = now + Duration::from_millis(u64::from(ms.max(1)));
                        }
                        None => failed = true,
                    }
                }
            }
            ClipKind::Video(player) => {
                if let Some(player) = player.as_mut() {
                    if let Some(texture) = player.poll(now) {
                        self.texture = Some(texture);
                    }
                }
            }
            ClipKind::Unavailable => {}
        }
        if failed {
            self.kind = ClipKind::Unavailable;
            self.texture = None;
        }
    }
}

/// The decoded wordmark texture and its pixel size, so the caller can keep its aspect ratio.
pub struct Wordmark {
    pub texture: Arc<GpuTexture>,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
pub struct Gpu {
    pub icons: HashMap<(Icon, u32), Arc<GpuTexture>>,
    pub covers: HashMap<String, Arc<GpuTexture>>,
    /// Cover URLs in the order they entered the cache, oldest first. `covers` may lose entries as
    /// they are evicted; stale URLs in here are skipped when the next eviction runs.
    cover_order: VecDeque<String>,
    /// Session cache of each cover URL's extracted "interesting" colour, computed once on upload.
    cover_colors: HashMap<String, Color>,
    cover_color_order: VecDeque<String>,
    pub wordmark: Option<Wordmark>,
    /// The custom background, softened on a loading thread and uploaded here.
    pub background: Option<Arc<GpuTexture>>,
    background_animated: bool,
    background_bc7: bool,
    /// Reuses staging buffers and the same single-mip texture for decoded
    /// animation frames; dropping a texture per frame otherwise churns GPU
    /// allocations and forces a synchronous upload.
    background_uploader: Option<TextureUploader>,
    /// Its pixel size, for fitting it to the window without stretching it.
    pub background_size: (u32, u32),
    /// A softened background waiting to be uploaded, newest only.
    pub incoming_background: Option<BackgroundImage>,
    /// The looping clips the last frame drew, in priority order: each playlist's id and its clip
    /// file. The UI sets this list; the host opens and advances only those clips.
    clip_wanted: Vec<(String, PathBuf)>,
    /// The clips being played, by playlist id.
    clips: HashMap<String, ClipPlayer>,
    /// One shared staging ring for uploading WebP clip frames.
    clip_uploader: Option<TextureUploader>,
    /// Icon sizes the last frame wanted and did not have.
    pub wanted_icons: HashSet<(Icon, u32)>,
    pub incoming: Vec<CoverImage>,
}

impl Gpu {
    /// Clear the background after retiring any upload that still targets its texture.
    pub fn clear_background(&mut self) {
        if let Some(uploader) = self.background_uploader.as_mut() {
            uploader.wait_idle();
        }
        // Return the staging buffers too when no animation needs them.
        self.background_uploader = None;
        self.background = None;
        self.background_animated = false;
        self.background_bc7 = false;
        self.background_size = (0, 0);
        self.incoming_background = None;
    }

    /// Tell the GPU which playlists on screen have a clip to play, most important first. Only these
    /// are decoded; anything no longer listed is dropped on the next sync.
    pub fn want_clips(&mut self, wanted: Vec<(String, PathBuf)>) {
        self.clip_wanted = wanted;
    }

    /// The latest frame of a playlist's clip, when that clip is playing.
    pub fn clip_texture(&self, id: &str) -> Option<&Arc<GpuTexture>> {
        self.clips.get(id).and_then(|clip| clip.texture.as_ref())
    }

    /// Whether any wanted clip is playing or still waiting to be opened, so the host keeps frames
    /// coming at a playback pace. A clip that failed to open does not keep the loop awake.
    pub fn clip_playing(&self) -> bool {
        self.clip_wanted
            .iter()
            .take(MAX_ACTIVE_CLIPS)
            .any(|(id, _)| match self.clips.get(id) {
                Some(clip) => clip.live(),
                None => true,
            })
    }

    /// Stop playing a playlist's clip at once, waiting for any copy still in flight to its texture.
    pub fn forget_clip(&mut self, id: &str) {
        if self.clips.contains_key(id) {
            if let Some(uploader) = self.clip_uploader.as_mut() {
                uploader.wait_idle();
            }
            self.clips.remove(id);
        }
        self.clip_wanted.retain(|(other, _)| other != id);
    }

    /// Forget a cached cover texture and its colour, for a playlist picture that was replaced.
    pub fn forget_cover(&mut self, url: &str) {
        self.covers.remove(url);
        self.cover_colors.remove(url);
        self.cover_order.retain(|old| old != url);
        self.incoming.retain(|queued| queued.url != url);
    }

    fn sync_clips(&mut self, ctx: &Arc<GpuContext>) {
        let wanted = self.clip_wanted.clone();
        // Drop clips that left the screen or whose playlist has new media, but only after any copy
        // into their textures has finished.
        let removing = self.clips.iter().any(|(id, clip)| {
            let still_wanted = wanted
                .iter()
                .take(MAX_ACTIVE_CLIPS)
                .find(|(wanted_id, _)| wanted_id == id);
            match still_wanted {
                Some((_, path)) => clip.path != *path,
                None => true,
            }
        });
        if removing {
            if let Some(uploader) = self.clip_uploader.as_mut() {
                uploader.wait_idle();
            }
            self.clips.retain(|id, clip| {
                wanted
                    .iter()
                    .take(MAX_ACTIVE_CLIPS)
                    .any(|(wanted_id, path)| wanted_id == id && clip.path == *path)
            });
        }
        let now = Instant::now();
        for (id, path) in wanted.iter().take(MAX_ACTIVE_CLIPS) {
            self.clips
                .entry(id.clone())
                .or_insert_with(|| ClipPlayer::open(ctx, path, now));
        }
        for (id, _) in wanted.iter().take(MAX_ACTIVE_CLIPS) {
            if let Some(clip) = self.clips.get_mut(id) {
                clip.advance(ctx, &mut self.clip_uploader, now);
            }
        }
    }

    /// Queue the newest decoded copy of a cover. Repeated requests for one URL do not retain
    /// multiple 256 KiB buffers, and a burst cannot grow memory without bound while uploads wait.
    pub fn queue_cover(&mut self, cover: CoverImage) {
        if self.covers.contains_key(&cover.url) {
            return;
        }
        self.incoming.retain(|queued| queued.url != cover.url);
        if self.incoming.len() >= COVER_PENDING {
            self.incoming.remove(0);
        }
        self.incoming.push(cover);
    }

    /// Make every texture that was asked for. Called by the host between frames.
    pub fn sync(&mut self, ctx: &Arc<GpuContext>) {
        self.sync_clips(ctx);
        if self.wordmark.is_none() {
            if let Ok(image) =
                image::load_from_memory_with_format(WORDMARK_PNG, image::ImageFormat::Png)
            {
                let rgba = image.to_rgba8();
                let (width, height) = rgba.dimensions();
                let texture = GpuTexture::from_rgba8(
                    ctx,
                    "wordmark",
                    rgba.as_raw(),
                    width,
                    height,
                    TextureOptions {
                        format: TextureFormat::Srgb,
                        sampler: SamplerDesc::default(),
                        // Full mip chain: the mark is drawn smaller than its texture, and
                        // without mips the GPU samples one level and aliases.
                        mip_levels: None,
                    },
                );
                self.wordmark = Some(Wordmark {
                    texture: Arc::new(texture),
                    width,
                    height,
                });
            }
        }
        // The background is one texture, so it goes first: a frame that asks for it is about to
        // show it.
        if let Some(background) = self.incoming_background.take() {
            let animated = background.animated;
            let use_bc7 = ctx.supports_bc();
            let payload = match (use_bc7, background.pixels) {
                (true, BackgroundPixels::Bc7(blocks)) => blocks,
                (true, BackgroundPixels::Rgba(rgba)) => {
                    encode_bc7_rgba(&rgba, background.width, background.height)
                }
                (false, BackgroundPixels::Rgba(rgba)) => rgba,
                // Only reachable if GPU lacked BC7; background.rs is synced with ctx.supports_bc().
                (false, BackgroundPixels::Bc7(_)) => Vec::new(),
            };
            if !payload.is_empty() {
                let same_size = animated
                    && self.background_animated
                    && self.background_bc7 == use_bc7
                    && self.background.as_ref().is_some_and(|texture| {
                        texture.size() == (background.width, background.height)
                    });
                if same_size {
                    let uploader = self
                        .background_uploader
                        .get_or_insert_with(|| TextureUploader::new(ctx));
                    uploader.upload(
                        self.background.as_deref().expect("same-size background"),
                        &payload,
                    );
                    self.background_size = (background.width, background.height);
                } else {
                    // An in-flight copy still owns the old texture as its target.
                    // Retire it before replacing or dropping that allocation.
                    if let Some(uploader) = self.background_uploader.as_mut() {
                        uploader.wait_idle();
                    }
                    let texture = if use_bc7 {
                        if animated {
                            GpuTexture::blank_bc7(
                                ctx,
                                "background",
                                background.width,
                                background.height,
                                SamplerDesc::default(),
                            )
                        } else {
                            GpuTexture::from_bc7(
                                ctx,
                                "background",
                                &payload,
                                background.width,
                                background.height,
                                SamplerDesc::default(),
                            )
                        }
                    } else {
                        let options = TextureOptions {
                            format: TextureFormat::Srgb,
                            sampler: SamplerDesc::default(),
                            mip_levels: Some(1),
                        };
                        if animated {
                            GpuTexture::blank(
                                ctx,
                                "background",
                                background.width,
                                background.height,
                                options,
                            )
                        } else {
                            GpuTexture::from_rgba8(
                                ctx,
                                "background",
                                &payload,
                                background.width,
                                background.height,
                                options,
                            )
                        }
                    };
                    self.background_size = (background.width, background.height);
                    self.background = Some(Arc::new(texture));
                    self.background_animated = animated;
                    self.background_bc7 = use_bc7;
                    if !animated {
                        self.background_uploader = None;
                    }
                    if animated {
                        let uploader = self
                            .background_uploader
                            .get_or_insert_with(|| TextureUploader::new(ctx));
                        uploader.upload(
                            self.background.as_deref().expect("just created background"),
                            &payload,
                        );
                    }
                }
            }
        }
        for (icon, size) in self.wanted_icons.drain().collect::<Vec<_>>() {
            if self.icons.contains_key(&(icon, size)) {
                continue;
            }
            let pixels = icons::rasterize(icon, size);
            let texture = GpuTexture::from_rgba8(
                ctx,
                "icon",
                &pixels,
                size,
                size,
                TextureOptions {
                    format: TextureFormat::Srgb,
                    sampler: SamplerDesc::default(),
                    mip_levels: Some(1),
                },
            );
            self.icons.insert((icon, size), Arc::new(texture));
        }
        // Each upload waits for the GPU to drain, so a search result list bringing in dozens of covers
        // at once would stall one frame. The rest wait their turn; the grey tile stands in meanwhile.
        let take = self.incoming.len().min(COVER_UPLOADS_PER_FRAME);
        let incoming: Vec<_> = self.incoming.drain(..take).collect();
        for cover in incoming {
            self.cache_cover_color(&cover.url, &cover.rgba, cover.width, cover.height);
            let texture = GpuTexture::from_rgba8(
                ctx,
                "cover",
                &cover.rgba,
                cover.width,
                cover.height,
                TextureOptions {
                    format: TextureFormat::Srgb,
                    sampler: SamplerDesc::default(),
                    mip_levels: None,
                },
            );
            self.insert_cover(cover.url, Arc::new(texture));
        }
    }

    /// Cached "interesting" colour for `url`, if already extracted this session.
    pub fn cover_color(&self, url: &str) -> Option<Color> {
        self.cover_colors.get(url).copied()
    }

    /// Compute and cache the most interesting colour for `url` once per session.
    pub fn cache_cover_color(&mut self, url: &str, rgba: &[u8], width: u32, height: u32) {
        if self.cover_colors.contains_key(url) {
            return;
        }
        let Some(color) = theme::interesting_color(rgba, width, height) else {
            return;
        };
        if self.cover_colors.insert(url.to_owned(), color).is_none() {
            self.cover_color_order.push_back(url.to_owned());
        }
        while self.cover_colors.len() > COVER_COLOR_CACHE {
            let Some(oldest) = self.cover_color_order.pop_front() else {
                break;
            };
            self.cover_colors.remove(&oldest);
        }
    }

    /// Put a cover in the cache, evicting the oldest ones once it is full. The caller asked for this
    /// URL because a row on screen needs it, so it goes at the newest end.
    fn insert_cover(&mut self, url: String, texture: Arc<GpuTexture>) {
        if self.covers.insert(url.clone(), texture).is_none() {
            self.cover_order.push_back(url);
        }
        while self.covers.len() > COVER_CACHE {
            let Some(oldest) = self.cover_order.pop_front() else {
                break;
            };
            self.covers.remove(&oldest);
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // The uploader's command buffers refer to the background texture; wait
        // before normal field destruction releases that texture.
        if let Some(uploader) = self.background_uploader.as_mut() {
            uploader.wait_idle();
        }
        if let Some(uploader) = self.clip_uploader.as_mut() {
            uploader.wait_idle();
        }
        self.clips.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(url: &str, byte: u8) -> CoverImage {
        CoverImage {
            url: url.to_owned(),
            width: 1,
            height: 1,
            rgba: vec![byte; 4],
        }
    }

    #[test]
    fn pending_covers_coalesce_and_remain_bounded() {
        let mut gpu = Gpu::default();
        gpu.queue_cover(cover("same", 1));
        gpu.queue_cover(cover("same", 2));
        assert_eq!(gpu.incoming.len(), 1);
        assert_eq!(gpu.incoming[0].rgba[0], 2);

        for index in 0..=COVER_PENDING {
            gpu.queue_cover(cover(&format!("cover-{index}"), 3));
        }
        assert_eq!(gpu.incoming.len(), COVER_PENDING);
        assert!(!gpu.incoming.iter().any(|cover| cover.url == "same"));
        assert_eq!(
            gpu.incoming.last().unwrap().url,
            format!("cover-{COVER_PENDING}")
        );
    }

    #[test]
    fn an_animated_webp_clip_decodes_frames_reuses_its_buffer_and_loops() {
        let Ok(tools) = dream_media::Tools::discover() else {
            return;
        };
        let path = std::env::temp_dir().join(format!("v1-webp-clip-{}.webp", std::process::id()));
        let made = std::process::Command::new(&tools.ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=64x64:rate=15:duration=0.5",
                "-c:v",
                "libwebp_anim",
                "-pix_fmt",
                "yuva420p",
                "-lossless",
                "0",
                "-quality",
                "65",
                "-loop",
                "0",
            ])
            .arg(&path)
            .status()
            .is_ok_and(|status| status.success());
        if !made || !path.exists() {
            return;
        }
        let mut clip = WebpClip::open(&path, Instant::now()).expect("the baked clip opens");
        assert_eq!((clip.width, clip.height), (64, 64));
        assert!(clip.decoder.is_animated() && clip.decoder.num_frames() >= 2);
        assert_eq!(clip.pixels.len(), 64 * 64 * 4, "decoded straight to RGBA");
        let buffer = clip.pixels.as_ptr();
        let first = clip.pixels.clone();
        let frames = clip.decoder.num_frames();
        let mut changed = false;
        // Walk every frame and one step past the end, where playback must loop to the first.
        for _ in 0..frames {
            assert!(clip.next_frame().expect("a frame or the looped restart") >= 1);
            assert_eq!(clip.pixels.as_ptr(), buffer, "the frame buffer is reused");
            changed |= clip.pixels != first;
        }
        assert!(changed, "the animation actually advances");
        assert_eq!(clip.pixels, first, "the loop returns to its opening frame");
        let _ = std::fs::remove_file(&path);
    }
}
