// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! Playlists: a name, a square picture or looping clip, and songs in order, kept on this device.
//!
//! A playlist's picture is baked when it is saved, from the framing the listener chose: a square
//! JPEG for a picture, and for a GIF or video a small, silent animated WebP clip beside a square
//! JPEG poster of the framed source. The songs are kept whole, as the lists knew them, so a
//! playlist opens offline and plays through the same path as a search result.
//!
//! Nothing here reaches the network. The store is a small JSON index under `playlists/`, written
//! through [`Writer`] like the collection; the media files sit beside it.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use yt_client::SongHit;

use crate::background;
use crate::store::{now_secs, Writer};

/// Prefix of a cover URL that names a file on disk rather than a picture on the network. The
/// backend reads and decodes it through the same path as every other cover.
pub const LOCAL_COVER: &str = "local:";

/// Prefix of a transient crop-preview URL. Unlike a cover, a preview is not a square thumbnail:
/// the backend keeps its own aspect so the crop menu can lay it out at the source's proportions.
pub const LOCAL_PREVIEW: &str = "local-preview:";

/// The most user-perceived characters a playlist title may contain. Long enough for a descriptive
/// name without letting a mistaken paste become an unbounded sidebar or page heading.
pub const TITLE_MAX: usize = 35;

/// A title's length in the limit's units: extended grapheme clusters, so a combining accent or a
/// joined emoji counts as the one character the reader sees, not as its bytes or code points.
pub fn title_len(title: &str) -> usize {
    title.graphemes(true).count()
}

/// Stop a title field at the limit as it is being typed or pasted. Existing spacing is left alone
/// (a trailing space may be the start of the next word); it is trimmed when the title is saved.
/// Returns whether any characters were removed.
pub fn cap_title(title: &mut String) -> bool {
    let Some((cut, _)) = title.grapheme_indices(true).nth(TITLE_MAX) else {
        return false;
    };
    title.truncate(cut);
    true
}

/// The title as it is stored: surrounding whitespace gone, then at most [`TITLE_MAX`] graphemes,
/// with any trailing spaces exposed by the cut removed as well.
pub fn clean_title(title: &str) -> String {
    let title = title.trim();
    let end = title
        .grapheme_indices(true)
        .nth(TITLE_MAX)
        .map_or(title.len(), |(cut, _)| cut);
    title[..end].trim_end().to_owned()
}

/// The side of a playlist's baked still picture, in pixels.
pub const MEDIA_SIDE: u32 = 512;

/// The side of a playlist's animated thumbnail. It plays at up to the cover's largest on-screen
/// size, so a small square stays sharp while needing a quarter of the pixels of the still poster.
pub const CLIP_SIDE: u32 = 256;

/// The frame rate an animated thumbnail is resampled to. Fast enough for a lively loop, and far
/// below the 60 fps a video source often carries, so neither upload nor playback does that work.
pub const CLIP_FPS: f32 = 15.0;

/// How long a baked clip may run, in seconds. A playlist loops a few seconds; a long video is
/// cut, rather than encoded in full on the spot.
pub const CLIP_SECS: &str = "8";

/// Lossy WebP quality for an animated thumbnail: a little below the encoder's default, which is
/// fair at this size and keeps the loop compact.
pub const CLIP_QUALITY: &str = "65";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistRec {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    /// The square picture, a file name in the playlists folder. For a clip, its first frame.
    pub poster: String,
    /// The looping clip, a file name in the playlists folder, when the playlist has one.
    #[serde(default)]
    pub clip: Option<String>,
    #[serde(default)]
    pub songs: Vec<SongHit>,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    #[serde(default)]
    playlists: Vec<PlaylistRec>,
    /// Pinned playlist ids, in the order they were pinned: the sidebar lists them so.
    #[serde(default)]
    pinned: Vec<String>,
}

/// The index as [`Playlists::persist`] writes it, borrowed so nothing is copied to save it.
#[derive(Serialize)]
struct IndexRef<'a> {
    playlists: &'a [PlaylistRec],
    pinned: &'a [String],
}

/// The playlists the listener made, and the pins in the sidebar.
pub struct Playlists {
    /// The playlists folder. Empty for an in-memory store, which writes nothing.
    dir: PathBuf,
    items: Vec<PlaylistRec>,
    pinned: Vec<String>,
    writer: Option<Writer>,
}

impl Playlists {
    /// A store that keeps nothing on disk, for the tests.
    #[cfg(test)]
    pub fn in_memory() -> Playlists {
        Playlists {
            dir: PathBuf::new(),
            items: Vec::new(),
            pinned: Vec::new(),
            writer: None,
        }
    }

    /// Open the playlists kept under `root`, or start empty when there are none (or the index is
    /// unreadable). A pin that names no playlist is dropped.
    pub fn open(root: &Path) -> Playlists {
        let dir = root.join("playlists");
        let _ = std::fs::create_dir_all(&dir);
        let index: Index = std::fs::read(dir.join("index.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let pinned = index
            .pinned
            .into_iter()
            .filter(|id| index.playlists.iter().any(|p| &p.id == id))
            .collect();
        Playlists {
            dir,
            items: index.playlists,
            pinned,
            writer: Some(Writer::start()),
        }
    }

    /// Every playlist, in the order they were made.
    pub fn list(&self) -> &[PlaylistRec] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&PlaylistRec> {
        self.items.iter().find(|p| p.id == id)
    }

    /// The pinned playlists, in the order they were pinned.
    pub fn pinned(&self) -> Vec<&PlaylistRec> {
        self.pinned.iter().filter_map(|id| self.get(id)).collect()
    }

    /// The playlists that do not already hold this song, in the order they were made: the only
    /// ones worth offering as a place to add it.
    pub fn without_song(&self, video_id: &str) -> Vec<&PlaylistRec> {
        self.items
            .iter()
            .filter(|rec| !rec.songs.iter().any(|song| song.video_id == video_id))
            .collect()
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|pinned| pinned == id)
    }

    /// The playlists folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where a file in the playlists folder lives.
    pub fn media_path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    /// The `local:` cover URL for a file in the playlists folder.
    pub fn cover_url(&self, file: &str) -> String {
        format!("{LOCAL_COVER}{}", self.media_path(file).display())
    }

    /// Add a new playlist at the end of the list. Its title is cleaned and capped here as the
    /// authoritative boundary, whoever constructed the record.
    pub fn add(&mut self, mut rec: PlaylistRec) {
        rec.name = clean_title(&rec.name);
        self.items.push(rec);
        self.persist();
    }

    /// Rename a playlist, with the title cleaned and capped. Returns false when there is no such
    /// playlist.
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let Some(rec) = self.items.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        rec.name = clean_title(name);
        self.persist();
        true
    }

    /// Replace a playlist's picture and clip. Returns the files it had before, which the caller
    /// removes once the new ones are in place.
    pub fn set_media(&mut self, id: &str, poster: String, clip: Option<String>) -> Vec<String> {
        let Some(rec) = self.items.iter_mut().find(|p| p.id == id) else {
            return Vec::new();
        };
        let mut old = vec![std::mem::replace(&mut rec.poster, poster)];
        old.extend(rec.clip.take());
        rec.clip = clip;
        old.retain(|file| *file != rec.poster && Some(file) != rec.clip.as_ref());
        self.persist();
        old
    }

    /// Add a song to the end of a playlist. A song already on it is not added twice. Returns
    /// whether it was added.
    pub fn add_song(&mut self, id: &str, hit: SongHit) -> bool {
        let Some(rec) = self.items.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        if rec.songs.iter().any(|song| song.video_id == hit.video_id) {
            return false;
        }
        rec.songs.push(hit);
        self.persist();
        true
    }

    /// Take a song off a playlist, by its place in it.
    pub fn remove_song(&mut self, id: &str, index: usize) -> Option<SongHit> {
        let rec = self.items.iter_mut().find(|p| p.id == id)?;
        if index >= rec.songs.len() {
            return None;
        }
        let hit = rec.songs.remove(index);
        self.persist();
        Some(hit)
    }

    /// Move one song of a playlist to another place in its order, shifting the songs between them
    /// along as the queue does. Returns whether anything moved.
    pub fn move_song(&mut self, id: &str, from: usize, to: usize) -> bool {
        let Some(rec) = self.items.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        let len = rec.songs.len();
        if from == to || from >= len || to >= len {
            return false;
        }
        let song = rec.songs.remove(from);
        rec.songs.insert(to, song);
        self.persist();
        true
    }

    /// Pin a playlist to the sidebar, or unpin it. Returns whether anything changed.
    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> bool {
        if self.get(id).is_none() || self.is_pinned(id) == pinned {
            return false;
        }
        if pinned {
            self.pinned.push(id.to_owned());
        } else {
            self.pinned.retain(|other| other != id);
        }
        self.persist();
        true
    }

    /// Delete a playlist and its picture and clip from the folder. Returns whether it existed.
    pub fn delete(&mut self, id: &str) -> bool {
        let Some(at) = self.items.iter().position(|p| p.id == id) else {
            return false;
        };
        let rec = self.items.remove(at);
        self.pinned.retain(|other| other != id);
        let files = std::iter::once(rec.poster).chain(rec.clip);
        for file in files {
            let _ = std::fs::remove_file(self.media_path(&file));
        }
        self.persist();
        true
    }

    fn persist(&self) {
        let Some(writer) = &self.writer else {
            return;
        };
        let index = IndexRef {
            playlists: &self.items,
            pinned: &self.pinned,
        };
        if let Ok(bytes) = serde_json::to_vec(&index) {
            writer.put(self.dir.join("index.json"), bytes);
        }
    }
}

/// A new playlist id: unique within the run and across runs, and safe as a file name.
pub fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("pl{:x}{:x}{:x}", now_secs(), nanos & 0xffff_ffff, n)
}

// ---------------------------------------------------------------------------------------------
// Sharing a playlist: the .v1p archive.
//
// A `.v1p` file is a blueprint, not a bundle of music: the playlist's name, its songs whole and
// in their playlist order (so importing needs no lookup, and playback follows the same path as
// a song saved from search), and its picture exactly as the app already stores it (the square
// JPEG poster, plus the looping WebP clip when it has one). Layout, all little-endian:
//
//   magic "V1PL" | version u8 | manifest length u32 | manifest JSON |
//   poster bytes (when the manifest has one) | clip bytes (when it has one) | SHA-256 trailer
//
// The trailer hashes everything before it and is checked before anything is parsed, and every
// length and hash in the manifest is rechecked against the bytes that follow it. The archive
// carries no file names at all: importing mints a fresh playlist id and writes the picture
// under it, so a crafted archive has nowhere to write and nothing to overwrite. Sizes are
// capped at every layer, and the picture is decoded under tight limits before it is kept.

/// The file extension a playlist archive is saved under.
pub const ARCHIVE_EXT: &str = "v1p";

const ARCHIVE_MAGIC: &[u8; 4] = b"V1PL";
const ARCHIVE_VERSION: u8 = 1;
/// The largest archive import will even read, let alone parse. A poster and a clip together
/// stay far below this; the cap exists so a hostile file cannot make the app allocate without
/// bound before its hashes are even checked.
pub const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 32 * 1024 * 1024;
const MAX_ARCHIVE_SONGS: usize = 50_000;
const MAX_POSTER_BYTES: u64 = 8 * 1024 * 1024;
const MAX_CLIP_BYTES: u64 = 32 * 1024 * 1024;
/// The trailer: one SHA-256 over everything before it.
const ARCHIVE_TRAILER: usize = 32;

/// One piece of media in the manifest: how long it is and what it hashes to, so the bytes that
/// follow the manifest can be checked against the manifest that describes them.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveMedia {
    len: u64,
    sha256: String,
}

/// The archive's table of contents, and the playlist itself in portable form. Unknown fields
/// are rejected, so an archive from a newer format cannot be half-read by this one.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveManifest {
    version: u8,
    name: String,
    created_at: u64,
    /// The songs, whole and in playlist order: the archive is a blueprint the app can import
    /// and play from directly, with no lookup in between.
    songs: Vec<SongHit>,
    poster: Option<ArchiveMedia>,
    clip: Option<ArchiveMedia>,
}

/// A playlist archive, parsed and fully checked, ready to become a playlist.
pub struct ParsedArchive {
    pub name: String,
    pub created_at: u64,
    pub songs: Vec<SongHit>,
    pub poster: Option<Vec<u8>>,
    pub clip: Option<Vec<u8>>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn archive_media(bytes: &[u8]) -> ArchiveMedia {
    ArchiveMedia {
        len: bytes.len() as u64,
        sha256: sha256_hex(bytes),
    }
}

/// Read one of the store's own media files. The name must be a plain file name in the folder:
/// a record pointing out of it is not followed.
fn read_media(dir: &Path, file: &str) -> Result<Vec<u8>, String> {
    let plain = Path::new(file).file_name().is_some_and(|name| name == file);
    if !plain {
        return Err("the playlist's picture is not where it should be".to_owned());
    }
    std::fs::read(dir.join(file)).map_err(|error| error.to_string())
}

/// A poster is kept only if it decodes as a JPEG no larger than the app's own baked posters,
/// and is square like them. Decoding runs under explicit limits, so a small file claiming a
/// huge canvas is refused on its header alone.
fn validate_poster(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_POSTER_BYTES || bytes.len() < 4 {
        return Err("the playlist's picture is too large to import".to_owned());
    }
    if bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err("the playlist's picture is not a JPEG".to_owned());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MEDIA_SIDE);
    limits.max_image_height = Some(MEDIA_SIDE);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Jpeg);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| "the playlist's picture could not be read".to_owned())?;
    if image.width() == 0 || image.width() != image.height() {
        return Err("the playlist's picture is not square".to_owned());
    }
    Ok(())
}

/// A clip is kept only if it is a well-formed WebP of at most the app's own poster size,
/// square like the posters beside it.
fn validate_clip(bytes: &[u8]) -> Result<(), String> {
    let too_large = "the playlist's clip is too large to import".to_owned();
    if bytes.len() as u64 > MAX_CLIP_BYTES || bytes.len() < 12 {
        return Err(too_large);
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err("the playlist's clip is not a WebP".to_owned());
    }
    let riff_len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if riff_len.checked_add(8) != Some(bytes.len()) {
        return Err("the playlist's clip is truncated".to_owned());
    }
    let decoder = image_webp::WebPDecoder::new(Cursor::new(bytes))
        .map_err(|_| "the playlist's clip could not be read".to_owned())?;
    let (width, height) = decoder.dimensions();
    if width == 0 || width != height || width > MEDIA_SIDE {
        return Err("the playlist's clip is not a small square".to_owned());
    }
    Ok(())
}

/// Build the `.v1p` archive for a playlist: its name, its songs in order, and its picture
/// exactly as stored. The picture the app baked is already storage-sized, so it travels
/// as-is, losslessly.
pub fn export_archive(rec: &PlaylistRec, dir: &Path) -> Result<Vec<u8>, String> {
    let poster = if rec.poster.is_empty() {
        None
    } else {
        let bytes = read_media(dir, &rec.poster)?;
        validate_poster(&bytes)?;
        Some(bytes)
    };
    let clip = match &rec.clip {
        Some(file) if !file.is_empty() => {
            let bytes = read_media(dir, file)?;
            validate_clip(&bytes)?;
            Some(bytes)
        }
        _ => None,
    };
    if clip.is_some() && poster.is_none() {
        return Err("the playlist's clip has no poster to travel with".to_owned());
    }
    let manifest = ArchiveManifest {
        version: ARCHIVE_VERSION,
        name: rec.name.clone(),
        created_at: rec.created_at,
        songs: rec.songs.clone(),
        poster: poster.as_deref().map(archive_media),
        clip: clip.as_deref().map(archive_media),
    };
    let manifest = serde_json::to_vec(&manifest).map_err(|error| error.to_string())?;
    let mut out = Vec::with_capacity(
        9 + manifest.len()
            + poster.as_ref().map_or(0, Vec::len)
            + clip.as_ref().map_or(0, Vec::len)
            + ARCHIVE_TRAILER,
    );
    out.extend_from_slice(ARCHIVE_MAGIC);
    out.push(ARCHIVE_VERSION);
    out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    out.extend_from_slice(&manifest);
    if let Some(bytes) = &poster {
        out.extend_from_slice(bytes);
    }
    if let Some(bytes) = &clip {
        out.extend_from_slice(bytes);
    }
    let trailer = Sha256::digest(&out);
    out.extend_from_slice(&trailer);
    Ok(out)
}

/// Write `bytes` to `path` through a neighbouring temporary file, so an interrupted write
/// never leaves a half-written archive (or playlist picture) at the destination.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
    }
    let Some(file_name) = path.file_name() else {
        return Err("that file name is not usable".to_owned());
    };
    let tmp = path.with_file_name(format!(".{}.{}.tmp", file_name.to_string_lossy(), stamp()));
    std::fs::write(&tmp, bytes).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        error.to_string()
    })?;
    std::fs::rename(&tmp, path).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        error.to_string()
    })
}

fn take_media<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
    end: usize,
    info: &ArchiveMedia,
    max: u64,
    what: &str,
) -> Result<&'a [u8], String> {
    let len = usize::try_from(info.len)
        .ok()
        .filter(|len| info.len <= max && *len <= end.saturating_sub(*pos))
        .ok_or_else(|| format!("the playlist's {what} claims more bytes than the archive holds"))?;
    let slice = &bytes[*pos..*pos + len];
    *pos += len;
    if sha256_hex(slice) != info.sha256 {
        return Err(format!("the playlist's {what} does not match the archive"));
    }
    Ok(slice)
}

/// A video id worth keeping: the shape the app itself stores. Anything else cannot be looked
/// up or played, and a crafted id has no business reaching the backend as-is.
fn valid_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Parse and fully check an archive. Nothing is written anywhere by this: a playlist is only
/// created from an archive that survives every check here.
pub fn parse_archive(bytes: &[u8]) -> Result<ParsedArchive, String> {
    let invalid = |what: &str| format!("not a V1 playlist archive: {what}");
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err("that archive is too large to import".to_owned());
    }
    // 4 magic + 1 version + 4 manifest length, then at least an empty-ish manifest, then the
    // trailer. Anything shorter cannot be an archive at all.
    let header = 9;
    if bytes.len() < header + ARCHIVE_TRAILER {
        return Err(invalid("too short to be one"));
    }
    let end = bytes.len() - ARCHIVE_TRAILER;
    if Sha256::digest(&bytes[..end])[..] != bytes[end..] {
        return Err(invalid("its checksum does not match its contents"));
    }
    if &bytes[0..4] != ARCHIVE_MAGIC {
        return Err(invalid("wrong magic"));
    }
    if bytes[4] != ARCHIVE_VERSION {
        return Err(invalid("from a newer version of the format"));
    }
    let manifest_len =
        usize::try_from(u32::from_le_bytes(bytes[5..9].try_into().unwrap())).unwrap_or(usize::MAX);
    if manifest_len > MAX_MANIFEST_BYTES || manifest_len > end.saturating_sub(header) {
        return Err(invalid("its manifest claims impossible sizes"));
    }
    let manifest: ArchiveManifest = serde_json::from_slice(&bytes[header..header + manifest_len])
        .map_err(|_| invalid("its manifest does not parse"))?;
    if manifest.version != ARCHIVE_VERSION {
        return Err(invalid("from a newer version of the format"));
    }
    let name = clean_title(&manifest.name);
    if name.is_empty() {
        return Err(invalid("its playlist has no name"));
    }
    if manifest.songs.len() > MAX_ARCHIVE_SONGS {
        return Err(invalid("it holds more songs than a playlist ever should"));
    }
    // The store never holds a song twice (see `add_song`): a repeated id keeps its first
    // place and the later copy goes, so order survives and the invariant does too.
    let mut seen = std::collections::HashSet::new();
    let mut songs = Vec::with_capacity(manifest.songs.len());
    for song in manifest.songs {
        if !valid_video_id(&song.video_id) {
            return Err(invalid("one of its songs has an invalid id"));
        }
        if seen.insert(song.video_id.clone()) {
            songs.push(song);
        }
    }
    let mut pos = header + manifest_len;
    let poster = match &manifest.poster {
        Some(info) => {
            let slice = take_media(bytes, &mut pos, end, info, MAX_POSTER_BYTES, "picture")?;
            validate_poster(slice)?;
            Some(slice.to_vec())
        }
        None => None,
    };
    let clip = match &manifest.clip {
        Some(info) => {
            if poster.is_none() {
                return Err(invalid("its clip travels without a picture"));
            }
            let slice = take_media(bytes, &mut pos, end, info, MAX_CLIP_BYTES, "clip")?;
            validate_clip(slice)?;
            Some(slice.to_vec())
        }
        None => None,
    };
    if pos != end {
        return Err(invalid("it holds bytes its manifest does not account for"));
    }
    Ok(ParsedArchive {
        name,
        created_at: manifest.created_at,
        songs,
        poster,
        clip,
    })
}

/// Import a checked archive as a new playlist, with a fresh id and file names of the app's own
/// choosing. The archive is parsed and validated in full before a single byte is written, and
/// a failed write takes its partial files with it and adds nothing.
pub fn import_archive(bytes: &[u8], store: &mut Playlists) -> Result<String, String> {
    let parsed = parse_archive(bytes)?;
    if store.dir().as_os_str().is_empty() {
        return Err("this playlist store has nowhere to keep an imported picture".to_owned());
    }
    let mut id = new_id();
    while store.get(&id).is_some() {
        id = new_id();
    }
    let poster_name = if parsed.poster.is_some() {
        format!("{id}.jpg")
    } else {
        String::new()
    };
    let clip_name = if parsed.clip.is_some() {
        format!("{id}.webp")
    } else {
        String::new()
    };
    let mut written: Vec<PathBuf> = Vec::new();
    let write_media =
        |written: &mut Vec<PathBuf>, file: &str, data: &Option<Vec<u8>>| -> Result<(), String> {
            match data {
                Some(bytes) => {
                    let path = store.media_path(file);
                    write_atomic(&path, bytes)?;
                    written.push(path);
                    Ok(())
                }
                None => Ok(()),
            }
        };
    if let Err(error) = write_media(&mut written, &poster_name, &parsed.poster)
        .and_then(|()| write_media(&mut written, &clip_name, &parsed.clip))
    {
        for path in &written {
            let _ = std::fs::remove_file(path);
        }
        return Err(error);
    }
    store.add(PlaylistRec {
        id: id.clone(),
        name: parsed.name,
        created_at: parsed.created_at,
        poster: poster_name,
        clip: if clip_name.is_empty() {
            None
        } else {
            Some(clip_name)
        },
        songs: parsed.songs,
    });
    Ok(id)
}

/// A file name for a playlist archive: the playlist's name with the characters a file system
/// cannot hold taken out, so the suggestion is safe to offer and safe to accept.
pub fn archive_file_name(name: &str) -> String {
    let stem: String = name
        .chars()
        .filter(|ch| !matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .filter(|ch| !ch.is_control())
        .take(60)
        .collect();
    let stem = stem.trim().trim_matches('.');
    if stem.is_empty() {
        format!("playlist.{ARCHIVE_EXT}")
    } else {
        format!("{stem}.{ARCHIVE_EXT}")
    }
}

/// The folder a launched-with-an-archive copy leaves its file in for the running copy to pick
/// up. Opening a `.v1p` from the file manager starts a process; if V1 is already running that
/// process exits at the single-instance guard, so it drops the path here first and brings the
/// running window forward (see `main`). The running copy polls this from its frame pump.
pub fn pending_import_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("pending-imports")
}

/// Leave an archive path for the running copy to import, named so concurrent drops cannot
/// overwrite each other.
pub fn queue_import(data_dir: &Path, archive: &Path) -> Result<(), String> {
    let dir = pending_import_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let file = dir.join(format!("import-{}-{}.path", stamp(), std::process::id()));
    write_atomic(&file, archive.as_os_str().as_encoded_bytes())
}

/// Take every queued archive path, removing each note as it is read: a note is handled once,
/// even if it names a file that has since moved or gone.
pub fn take_pending_imports(data_dir: &Path) -> Vec<PathBuf> {
    let dir = pending_import_dir(data_dir);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut notes: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    notes.sort();
    let mut paths = Vec::new();
    for note in notes {
        if note.extension().is_some_and(|ext| ext == "path") {
            if let Ok(text) = std::fs::read_to_string(&note) {
                let text = text.trim();
                if !text.is_empty() {
                    paths.push(PathBuf::from(text));
                }
            }
            let _ = std::fs::remove_file(&note);
        }
    }
    paths
}

/// A square crop of a picture, as fractions of its width and height. The listener frames the
/// picture by dragging and zooming, and this is what that framing comes to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The crop in whole pixels of a `width` × `height` picture, as `(x, y, side)`: a square that lies
/// inside the picture.
pub fn pixel_square(frame: Framing, width: u32, height: u32) -> (u32, u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let side = (frame.w * width as f32)
        .min(frame.h * height as f32)
        .round()
        .max(1.0) as u32;
    let side = side.min(width).min(height);
    let x = ((frame.x * width as f32).round().max(0.0) as u32).min(width - side);
    let y = ((frame.y * height as f32).round().max(0.0) as u32).min(height - side);
    (x, y, side)
}

/// The most a picture or clip can shrink to fit a box of `side` pixels, keeping its shape.
fn fit_within(width: u32, height: u32, side: u32) -> (u32, u32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (side as f32 / w.max(h)).min(1.0);
    (
        ((w * scale).round() as u32).max(1),
        ((h * scale).round() as u32).max(1),
    )
}

/// What a chosen file is, once it has been looked at for framing.
pub struct Preview {
    /// A JPEG to frame on: the picture, or the first frame of the clip.
    pub file: PathBuf,
    /// Width over height of the source.
    pub aspect: f32,
    /// Whether the source moves (a GIF or video), so it bakes to a clip.
    pub clip: bool,
}

/// Look at a chosen file for framing. Pictures are decoded; a GIF or video gives its first frame.
/// The JPEG is written under `dir` with `stamp` in its name.
pub fn preview(src: &Path, dir: &Path, stamp: u128) -> Result<Preview, String> {
    let file = dir.join(format!("preview-{stamp}.jpg"));
    let clip = background::is_animated_path(src);
    let aspect = if clip {
        let info = dream_media::probe(src).map_err(|e| e.to_string())?;
        let (w, h) = info
            .size()
            .ok_or_else(|| "This file has no picture to frame.".to_owned())?;
        background::still(src, &file, MEDIA_SIDE)?;
        w as f32 / h.max(1) as f32
    } else {
        let image = dream_media::Image::open(src, 1024).map_err(|e| e.to_string())?;
        let (w, h) = image.size();
        let full = image::RgbaImage::from_raw(w, h, image.rgba().to_vec())
            .ok_or_else(|| "This picture could not be read.".to_owned())?;
        let (tw, th) = fit_within(w, h, MEDIA_SIDE);
        let small = image::imageops::resize(&full, tw, th, image::imageops::FilterType::Triangle);
        save_jpeg(image::DynamicImage::ImageRgba8(small), &file)?;
        w as f32 / h.max(1) as f32
    };
    Ok(Preview { file, aspect, clip })
}

/// The files a baked playlist media left in the folder.
pub struct Baked {
    pub poster: String,
    pub clip: Option<String>,
}

/// Bake the chosen framing of `src` into the playlists folder `dir`, as square media named after
/// `stem`: a JPEG, and for a moving source a compact looping WebP clip with its JPEG poster.
pub fn bake(
    src: &Path,
    clip: bool,
    frame: Framing,
    dir: &Path,
    stem: &str,
) -> Result<Baked, String> {
    if clip {
        let info = dream_media::probe(src).map_err(|e| e.to_string())?;
        let (w, h) = info
            .size()
            .ok_or_else(|| "This file has no picture to frame.".to_owned())?;
        let crop = pixel_square(frame, w, h);
        let clip_path = background::encode_clip(src, dir, stem, crop, CLIP_SIDE)?;
        let poster = dir.join(format!("{stem}.jpg"));
        background::still_square(src, &poster, crop, MEDIA_SIDE)?;
        Ok(Baked {
            poster: file_name(&poster)?,
            clip: Some(file_name(&clip_path)?),
        })
    } else {
        let image = dream_media::Image::open(src, 2048).map_err(|e| e.to_string())?;
        let (w, h) = image.size();
        let full = image::RgbaImage::from_raw(w, h, image.rgba().to_vec())
            .ok_or_else(|| "This picture could not be read.".to_owned())?;
        let (x, y, side) = pixel_square(frame, w, h);
        let cropped = image::imageops::crop_imm(&full, x, y, side, side).to_image();
        let square = image::imageops::resize(
            &cropped,
            MEDIA_SIDE,
            MEDIA_SIDE,
            image::imageops::FilterType::Lanczos3,
        );
        let poster = dir.join(format!("{stem}.jpg"));
        save_jpeg(image::DynamicImage::ImageRgba8(square), &poster)?;
        Ok(Baked {
            poster: file_name(&poster)?,
            clip: None,
        })
    }
}

fn save_jpeg(image: image::DynamicImage, path: &Path) -> Result<(), String> {
    let rgb = image.to_rgb8();
    rgb.save_with_format(path, image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())
}

fn file_name(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| "The playlist's picture could not be saved.".to_owned())
}

/// A stamp for file names: unique enough for one run's uploads.
pub fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(id: &str) -> SongHit {
        SongHit {
            video_id: id.to_owned(),
            title: format!("Song {id}"),
            artists: Vec::new(),
            album: None,
            duration: None,
            thumbnail: None,
            artist_id: None,
            album_id: None,
            artist_ids: Vec::new(),
        }
    }

    fn rec(id: &str) -> PlaylistRec {
        PlaylistRec {
            id: id.to_owned(),
            name: format!("List {id}"),
            created_at: 0,
            poster: format!("{id}.jpg"),
            clip: None,
            songs: Vec::new(),
        }
    }

    #[test]
    fn a_square_crop_stays_inside_a_wide_picture() {
        let frame = Framing {
            x: 0.25,
            y: 0.1,
            w: 0.5,
            h: 0.625,
        };
        // 1000 × 800: the square is 500 wide but only 500 tall (0.625 × 800), so it is 500 px.
        assert_eq!(pixel_square(frame, 1000, 800), (250, 80, 500));
    }

    #[test]
    fn a_crop_pushed_past_the_edge_is_pulled_back_inside() {
        let frame = Framing {
            x: 0.9,
            y: 0.9,
            w: 0.5,
            h: 0.5,
        };
        let (x, y, side) = pixel_square(frame, 400, 300);
        assert!(x + side <= 400 && y + side <= 300, "{x} {y} {side}");
    }

    #[test]
    fn a_picture_fits_its_box_keeping_its_shape() {
        assert_eq!(fit_within(2000, 1000, 512), (512, 256));
        assert_eq!(fit_within(300, 600, 512), (256, 512));
        assert_eq!(fit_within(100, 100, 512), (100, 100));
    }

    #[test]
    fn title_length_counts_user_perceived_characters_not_bytes() {
        assert_eq!(title_len("Plain title"), 11);
        // A base letter plus its combining accent is one character.
        assert_eq!(title_len("e\u{301}"), 1);
        // A joined family emoji is one character too.
        assert_eq!(title_len("👩‍👩‍👧‍👦"), 1);
        assert_eq!(title_len(&"é".repeat(TITLE_MAX)), TITLE_MAX);
    }

    #[test]
    fn typing_or_pasting_stops_at_the_title_limit_without_cutting_a_character() {
        let mut title = format!("{}😀😀", "a".repeat(TITLE_MAX - 1));
        assert!(cap_title(&mut title));
        assert_eq!(title_len(&title), TITLE_MAX);
        assert!(title.ends_with("😀"), "the emoji that fits stays whole");
        assert!(
            !title.ends_with("😀😀"),
            "the one past the limit is dropped"
        );
        assert!(
            !cap_title(&mut title),
            "an already capped title is unchanged"
        );

        let mut accents = "e\u{301}".repeat(TITLE_MAX + 4);
        assert!(cap_title(&mut accents));
        assert_eq!(title_len(&accents), TITLE_MAX);
        assert_eq!(accents, "e\u{301}".repeat(TITLE_MAX));
    }

    #[test]
    fn saved_titles_are_trimmed_and_capped_at_the_store_boundary() {
        let raw = "word ".repeat(25);
        let mut title = raw.clone();
        assert!(cap_title(&mut title));
        assert_eq!(title_len(&title), TITLE_MAX);
        let long = format!("  {raw}   ");
        let cleaned = clean_title(&long);
        assert_eq!(
            cleaned,
            title.trim_end(),
            "a space exposed by the cut is trimmed on save"
        );
        assert_eq!(clean_title("  A fair title  "), "A fair title");

        let mut store = Playlists::in_memory();
        let mut record = rec("a");
        record.name = long.clone();
        store.add(record);
        assert_eq!(store.get("a").unwrap().name, cleaned);
        assert!(store.rename("a", &long));
        assert_eq!(store.get("a").unwrap().name, cleaned);
        assert!(store.rename("a", "  A new name  "));
        assert_eq!(store.get("a").unwrap().name, "A new name");
    }

    #[test]
    fn pins_keep_the_order_they_were_made_in() {
        let mut store = Playlists::in_memory();
        store.add(rec("a"));
        store.add(rec("b"));
        store.add(rec("c"));
        assert!(store.set_pinned("c", true));
        assert!(store.set_pinned("a", true));
        assert!(
            !store.set_pinned("a", true),
            "pinning twice changes nothing"
        );
        let order: Vec<&str> = store.pinned().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(order, ["c", "a"]);
        assert!(store.set_pinned("c", false));
        let order: Vec<&str> = store.pinned().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(order, ["a"]);
    }

    #[test]
    fn a_song_is_not_added_to_a_playlist_twice_and_leaves_by_place() {
        let mut store = Playlists::in_memory();
        store.add(rec("a"));
        assert!(store.add_song("a", hit("x")));
        assert!(store.add_song("a", hit("y")));
        assert!(!store.add_song("a", hit("x")));
        assert_eq!(store.get("a").unwrap().songs.len(), 2);
        assert_eq!(store.remove_song("a", 0).unwrap().video_id, "x");
        assert!(store.remove_song("a", 5).is_none());
        assert_eq!(store.get("a").unwrap().songs[0].video_id, "y");
    }

    #[test]
    fn a_song_already_on_a_playlist_is_not_offered_as_a_destination() {
        let mut store = Playlists::in_memory();
        store.add(rec("has"));
        store.add(rec("free"));
        store.add_song("has", hit("x"));
        let destinations: Vec<&str> = store
            .without_song("x")
            .into_iter()
            .map(|rec| rec.id.as_str())
            .collect();
        assert_eq!(destinations, ["free"]);
        // A different song is still welcome on either playlist.
        assert_eq!(store.without_song("y").len(), 2);
    }

    #[test]
    fn moving_a_playlist_song_reorders_the_others_and_keeps_every_song() {
        let mut store = Playlists::in_memory();
        store.add(rec("p"));
        for id in ["x", "y", "z", "w"] {
            assert!(store.add_song("p", hit(id)));
        }
        assert!(store.move_song("p", 0, 2));
        let order: Vec<&str> = store
            .get("p")
            .unwrap()
            .songs
            .iter()
            .map(|song| song.video_id.as_str())
            .collect();
        assert_eq!(order, ["y", "z", "x", "w"]);
        assert!(store.move_song("p", 3, 1));
        let order: Vec<&str> = store
            .get("p")
            .unwrap()
            .songs
            .iter()
            .map(|song| song.video_id.as_str())
            .collect();
        assert_eq!(order, ["y", "w", "z", "x"]);
        assert!(!store.move_song("p", 2, 2));
        assert!(!store.move_song("p", 0, 9));
        assert!(!store.move_song("missing", 0, 1));
        assert_eq!(store.get("p").unwrap().songs.len(), 4);
    }

    #[test]
    fn deleting_a_playlist_unpins_it() {
        let mut store = Playlists::in_memory();
        store.add(rec("a"));
        store.set_pinned("a", true);
        assert!(store.delete("a"));
        assert!(store.get("a").is_none());
        assert!(store.pinned().is_empty());
        assert!(!store.delete("a"));
    }

    #[test]
    fn replacing_media_returns_the_old_files() {
        let mut store = Playlists::in_memory();
        store.add(rec("a"));
        let old = store.set_media("a", "new.jpg".to_owned(), Some("new.webm".to_owned()));
        assert_eq!(old, vec!["a.jpg".to_owned()]);
        assert_eq!(store.get("a").unwrap().poster, "new.jpg");
        let old = store.set_media("a", "newer.jpg".to_owned(), None);
        assert_eq!(old, vec!["new.jpg".to_owned(), "new.webm".to_owned()]);
    }

    #[test]
    fn ids_are_new_each_time_and_safe_as_file_names() {
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        assert!(crate::store::safe_id(&a));
    }

    #[test]
    fn an_animated_upload_bakes_a_compact_looping_webp_thumbnail_and_a_still_poster() {
        let Ok(tools) = dream_media::Tools::discover() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("v1-playlist-bake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.mp4");
        let made = std::process::Command::new(&tools.ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=0.5",
                "-c:v",
                "mpeg4",
                "-q:v",
                "5",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&source)
            .status()
            .is_ok_and(|status| status.success());
        if !made || !source.exists() {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let framing = Framing {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        let baked = bake(&source, true, framing, &dir, "clip-test").expect("a moving source bakes");
        assert!(baked.poster.ends_with(".jpg"));
        let clip = baked.clip.as_deref().expect("a moving source makes a clip");
        assert!(
            clip.ends_with(".webp"),
            "an in-process animated thumbnail: {clip}"
        );
        let clip_path = dir.join(clip);
        let poster_path = dir.join(&baked.poster);
        assert!(clip_path.is_file() && poster_path.is_file());

        // The still behind the clip stays crisp at the poster size.
        let poster = image::open(&poster_path).expect("poster decodes");
        assert_eq!((poster.width(), poster.height()), (MEDIA_SIDE, MEDIA_SIDE));

        // The clip is a small square, sampled down from the source cadence, with alpha so the
        // in-process decoder writes RGBA straight into its reusable upload buffer.
        let bytes = std::fs::read(&clip_path).unwrap();
        let mut decoder =
            image_webp::WebPDecoder::new(std::io::Cursor::new(bytes.clone())).expect("clip opens");
        assert!(decoder.is_animated() && decoder.has_alpha());
        assert_eq!(decoder.dimensions(), (CLIP_SIDE, CLIP_SIDE));
        assert!(
            decoder.num_frames() as usize
                <= (CLIP_SECS.parse::<usize>().unwrap() * CLIP_FPS as usize) + 2
        );
        let mut pixels = vec![0u8; decoder.output_buffer_size().unwrap()];
        assert_eq!(pixels.len(), (CLIP_SIDE * CLIP_SIDE * 4) as usize);
        assert!(decoder.read_frame(&mut pixels).is_ok());
        assert!(
            bytes.len() < 512 * 1024,
            "compact clip: {} bytes",
            bytes.len()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "v1-playlist-{tag}-{}-{}",
            std::process::id(),
            stamp()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut image = image::RgbaImage::new(width, height);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = image::Rgba([x as u8, y as u8, 128, 255]);
        }
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        bytes
    }

    #[test]
    fn an_archive_round_trips_a_playlist_losslessly() {
        let root = temp_root("archive-roundtrip");
        let mut store = Playlists::open(&root);
        let poster = jpeg_bytes(64, 64);
        std::fs::write(store.media_path("seed.jpg"), &poster).unwrap();
        let mut original = rec("seed");
        original.name = "Road Trip".to_owned();
        original.created_at = 4242;
        original.songs = vec![hit("bbb"), hit("aaa")];
        store.add(original.clone());

        let archive = export_archive(&original, store.dir()).expect("the playlist exports");
        let other_root = temp_root("archive-import");
        let mut other = Playlists::open(&other_root);
        let id = import_archive(&archive, &mut other).expect("the archive imports");
        assert_ne!(id, original.id, "importing mints its own id");
        let imported = other.get(&id).expect("the imported playlist is stored");
        assert_eq!(imported.name, "Road Trip");
        assert_eq!(imported.created_at, 4242);
        let order: Vec<&str> = imported
            .songs
            .iter()
            .map(|song| song.video_id.as_str())
            .collect();
        assert_eq!(order, ["bbb", "aaa"], "song order survives the trip");
        let kept = std::fs::read(other.media_path(&imported.poster)).unwrap();
        assert_eq!(kept, poster, "the picture travels byte for byte");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&other_root);
    }

    #[test]
    fn an_archive_without_a_picture_round_trips_and_dedupes() {
        let root = temp_root("archive-bare");
        let store = Playlists::open(&root);
        let mut original = rec("bare");
        original.poster = String::new();
        original.name = "Bare".to_owned();
        original.songs = vec![hit("aaa"), hit("aaa"), hit("bbb")];
        let archive = export_archive(&original, store.dir()).expect("a bare playlist exports");
        let parsed = parse_archive(&archive).expect("its own archive parses");
        assert_eq!(parsed.name, "Bare");
        assert!(parsed.poster.is_none() && parsed.clip.is_none());
        let order: Vec<&str> = parsed
            .songs
            .iter()
            .map(|song| song.video_id.as_str())
            .collect();
        assert_eq!(
            order,
            ["aaa", "bbb"],
            "a repeated song is kept once, in place"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_tampered_or_truncated_archive_is_refused() {
        let dir = temp_root("archive-tamper");
        let mut original = rec("seed");
        original.poster = String::new();
        original.songs = vec![hit("aaa")];
        let archive = export_archive(&original, &dir).expect("the playlist exports");
        for broken in [
            // A flipped manifest byte no longer matches the trailer checksum.
            {
                let mut bytes = archive.clone();
                bytes[20] ^= 1;
                bytes
            },
            // Trailing truncation eats into the checksum itself.
            archive[..archive.len() - 10].to_vec(),
            // Not an archive at all.
            b"just some text".to_vec(),
            Vec::new(),
        ] {
            assert!(parse_archive(&broken).is_err(), "refused: {broken:?}");
        }
        // And nothing was imported from any of them.
        let store = Playlists::open(&dir);
        assert!(store.list().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_non_square_picture_does_not_export() {
        let root = temp_root("archive-nonsquare");
        let store = Playlists::open(&root);
        std::fs::write(store.media_path("wide.jpg"), jpeg_bytes(64, 32)).unwrap();
        let mut original = rec("wide");
        original.poster = "wide.jpg".to_owned();
        assert!(export_archive(&original, store.dir()).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_file_names_are_safe_to_offer() {
        assert_eq!(archive_file_name("Road Trip"), "Road Trip.v1p");
        assert_eq!(archive_file_name("a/b:c*?.txt"), "abc.txt.v1p");
        assert_eq!(archive_file_name("..."), "playlist.v1p");
        assert_eq!(archive_file_name(""), "playlist.v1p");
    }
}
