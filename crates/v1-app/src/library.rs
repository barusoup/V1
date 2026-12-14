// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! The collection: the songs, albums and artists the listener saved, and the files behind them.
//!
//! - **Songs and albums are downloaded**, quietly, as 128 kbps Opus under `downloads/`. Saving an
//!   album downloads every song on it, but does not like those songs: they are kept for the album
//!   alone and stay out of the Songs list. A song is liked only when saved on its own. A song held
//!   by several things (liked, and on one or more saved albums) is one file, and goes only when the
//!   last of them lets go: unliking a song keeps it while an album still holds it, and unliking an
//!   album keeps the songs that are liked.
//! - **Unsaving is forgiving.** The song leaves the collection at once, but its file waits a minute
//!   in limbo: saved again inside that minute, it simply comes back, with no second download. The
//!   wait is invisible, and closing the app skips it. If the app dies first, the next launch sweeps
//!   any file that no saved song owns.
//! - **Artists** keep their page metadata instead of audio; see [`crate::vault`].
//!
//! Nothing here touches the network or the disk on the UI thread: it decides, and hands back
//! [`Effects`] (downloads to start, covers to keep) for the caller to carry out.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use yt_client::{AlbumPage, ArtistPage, SongHit};

use crate::store::{cover_key, now_secs, safe_id, Writer};
use crate::vault::ArtistVault;

/// How long an unsaved song's file is kept in case it is saved again.
pub const GRACE: Duration = Duration::from_secs(60);
/// A failed download is tried again after this long, doubling each time up to [`RETRY_MAX`].
const RETRY_FIRST: Duration = Duration::from_secs(120);
const RETRY_MAX: Duration = Duration::from_secs(3600);

/// A download for the backend to make.
#[derive(Debug, Clone)]
pub struct Job {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
}

/// What a change to the collection asks the caller to do.
#[derive(Debug, Default)]
pub struct Effects {
    pub downloads: Vec<Job>,
    /// Cover URLs to keep on disk, so the saved item looks right offline.
    pub covers: Vec<String>,
}

impl Effects {
    fn merge(&mut self, other: Effects) {
        self.downloads.extend(other.downloads);
        self.covers.extend(other.covers);
    }
}

/// Which ids are saved, cheap to share with the frame being built.
#[derive(Debug, Default, Clone)]
pub struct SavedIds {
    pub songs: HashSet<String>,
    pub albums: HashSet<String>,
    pub artists: HashSet<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongRec {
    pub hit: SongHit,
    pub saved_at: u64,
    /// Saved on its own.
    pub direct: bool,
    /// Saved because these albums are.
    pub albums: Vec<String>,
    /// The Opus file is complete.
    pub downloaded: bool,
    pub loudness_db: Option<f64>,
    pub duration_secs: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlbumRec {
    pub page: AlbumPage,
    pub saved_at: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    #[serde(default)]
    songs: Vec<SongRec>,
    #[serde(default)]
    albums: Vec<AlbumRec>,
}

/// The index as [`Library::write_index`] writes it: borrowed, so saving the collection does not
/// deep-copy every song record it holds first. It serializes to the same JSON [`Index`] reads.
#[derive(Serialize)]
struct IndexRef<'a> {
    songs: Vec<&'a SongRec>,
    albums: Vec<&'a AlbumRec>,
}

/// A saved song's file, as the player needs it.
#[derive(Debug, Clone)]
pub struct Local {
    pub path: PathBuf,
    pub loudness_db: Option<f64>,
    pub duration_secs: Option<f64>,
}

/// Goose-side state behind feature `goose-library` (see `mod goose_ffi` below the fallbacks).
///
/// The `*_rust` bodies above keep operating on the plain fields of [`Library`]; under the
/// feature those fields are a *mirror* of the Goose state, re-synced from `v1lib_index_json`
/// after every mutating call. The mirror is what the reference-returning getters
/// (`song_hit`, `albums`, `local`, ...) serve, because a Goose handle cannot lend Rust
/// references. `limbo` is not part of the index JSON, so it is mirrored separately by the
/// wrappers (unsave really does move the mirror record there; save/tick/settle take it out).
#[cfg(feature = "goose-library")]
struct GooseState {
    /// `v1lib_new` handle (1-based pool slot); 0 when unavailable.
    handle: i64,
    /// Transport never came up (or the pool was exhausted): every call uses the `*_rust` body.
    /// Only ever set before the first successful mutating Goose call.
    failed: bool,
    /// A mutating Goose call has succeeded. After this, a dead transport cannot fall back to
    /// the mirror (it is stale by definition); `goose_lost` panics instead of dropping saves.
    started: bool,
    /// Origin for the monotonic-seconds clock the Goose exports take in place of `Instant`.
    epoch: Instant,
    /// The `root` the current handle was created for (`has_disk = !root.is_empty()`). The test
    /// helper in this file sets `root` after `in_memory()`; while nothing has mutated yet the
    /// pristine handle is simply recreated for the new root.
    root_snapshot: PathBuf,
    /// Interned text id <-> u64 caches (Goose interns via `v1lib_intern`).
    text2id: HashMap<String, u64>,
    id2text: HashMap<u64, String>,
}

#[cfg(feature = "goose-library")]
impl GooseState {
    fn new_empty() -> GooseState {
        let handle = goose_ffi::new_lib(false).unwrap_or(0);
        GooseState {
            handle,
            failed: handle == 0,
            started: false,
            epoch: Instant::now(),
            root_snapshot: PathBuf::new(),
            text2id: HashMap::new(),
            id2text: HashMap::new(),
        }
    }

    /// Monotonic seconds since this library was created, as the Goose `now` parameters expect.
    fn secs(&self, now: Instant) -> i64 {
        now.checked_duration_since(self.epoch)
            .map_or(0, |d| d.as_secs() as i64)
    }

    fn from_secs(&self, secs: i64) -> Instant {
        self.epoch + Duration::from_secs(secs.max(0) as u64)
    }

    fn remember(&mut self, pairs: Vec<(String, u64)>) {
        for (text, id) in pairs {
            if id != 0 {
                self.text2id.insert(text.clone(), id);
                self.id2text.insert(id, text);
            }
        }
    }
}

pub struct Library {
    /// The app's data folder. Empty for an in-memory library.
    root: PathBuf,
    writer: Option<Writer>,
    songs: HashMap<String, SongRec>,
    albums: HashMap<String, AlbumRec>,
    /// Unsaved songs whose files are waiting out [`GRACE`], with when they go.
    limbo: HashMap<String, (SongRec, Instant)>,
    pub vault: ArtistVault,
    ids: Arc<SavedIds>,
    /// Songs with a download under way.
    inflight: HashSet<String>,
    /// Whether saved songs are kept on this device. Off means no new downloads, and the files
    /// already here were removed when it was turned off.
    downloading: bool,
    /// Failed downloads: how many times, and when to try again.
    retry: HashMap<String, (u32, Instant)>,
    /// Bumped on every change, so cached orderings know when to rebuild.
    version: u64,
    song_order: Vec<String>,
    song_order_key: Option<(u64, usize)>,
    /// The saved albums' ids, newest first, valid for the `version` it was built at.
    album_order: Vec<String>,
    album_order_key: Option<u64>,
    #[cfg(feature = "goose-library")]
    g: GooseState,
}

#[allow(dead_code)]
impl Library {
    /// A library with nothing on disk behind it, for `--shot`.
    pub fn in_memory() -> Library {
        Library {
            root: PathBuf::new(),
            writer: None,
            songs: HashMap::new(),
            albums: HashMap::new(),
            limbo: HashMap::new(),
            vault: ArtistVault::in_memory(),
            ids: Arc::new(SavedIds::default()),
            inflight: HashSet::new(),
            downloading: true,
            retry: HashMap::new(),
            version: 0,
            song_order: Vec::new(),
            song_order_key: None,
            album_order: Vec::new(),
            album_order_key: None,
            #[cfg(feature = "goose-library")]
            g: GooseState::new_empty(),
        }
    }

    /// Open the collection stored under `root`. Anything on disk that no saved item owns (the files
    /// of songs unsaved when the app last stopped, half-made downloads) is cleared away.
    pub fn open_rust(root: PathBuf) -> Library {
        let mut library = Library::in_memory();
        let index_path = root.join("library.json");
        let (index, readable): (Index, bool) = match std::fs::read(&index_path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(index) => (index, true),
                Err(_) => {
                    // Keep an unreadable index for inspection rather than overwrite it, and do not
                    // sweep the disk against an index that says nothing: the downloads are the
                    // listener's, and are only cleared when we know what owns them.
                    let _ = std::fs::rename(&index_path, root.join("library.json.bad"));
                    (Index::default(), false)
                }
            },
            Err(_) => (Index::default(), true),
        };
        library.songs = index
            .songs
            .into_iter()
            .filter(|rec| safe_id(&rec.hit.video_id))
            .map(|mut rec| {
                // A song saved from a list that gave no length still knows it from its file.
                if rec.hit.duration.is_none() {
                    rec.hit.duration = rec.duration_secs.map(length_text);
                }
                (rec.hit.video_id.clone(), rec)
            })
            .collect();
        library.albums = index
            .albums
            .into_iter()
            .map(|rec| (rec.page.browse_id.clone(), rec))
            .collect();
        library.root = root.clone();
        if readable {
            library.sweep_disk_rust();
        }
        library.vault = ArtistVault::open(root.join("artists"));
        library.writer = Some(Writer::start());
        library.refresh_ids_rust();
        library
    }

    fn downloads_dir(&self) -> PathBuf {
        self.root.join("downloads")
    }

    fn song_path(&self, id: &str) -> PathBuf {
        self.downloads_dir().join(format!("{id}.opus"))
    }

    /// Startup housekeeping: drop files no saved song owns, forget downloads whose file is gone,
    /// and drop kept covers nothing refers to.
    fn sweep_disk_rust(&mut self) {
        // One listing answers both questions below (which files are unowned, and which saved songs
        // have lost theirs), where a stat per saved song would cost a system call each.
        let mut present: HashSet<String> = HashSet::new();
        if let Ok(files) = std::fs::read_dir(self.downloads_dir()) {
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                let owned = name
                    .strip_suffix(".opus")
                    .and_then(|id| self.songs.get(id))
                    .is_some_and(|rec| rec.downloaded);
                if owned {
                    present.insert(name);
                } else {
                    let _ = std::fs::remove_file(file.path());
                }
            }
        }
        let missing: Vec<String> = self
            .songs
            .values()
            .filter(|rec| {
                rec.downloaded && !present.contains(&format!("{}.opus", rec.hit.video_id))
            })
            .map(|rec| rec.hit.video_id.clone())
            .collect();
        for id in missing {
            if let Some(rec) = self.songs.get_mut(&id) {
                rec.downloaded = false;
            }
        }
        // Covers: keep those the collection uses.
        let mut used: HashSet<String> = HashSet::new();
        for rec in self.songs.values() {
            used.extend(rec.hit.thumbnail.iter().map(|u| cover_key(u)));
        }
        for rec in self.albums.values() {
            used.extend(rec.page.thumbnail.iter().map(|u| cover_key(u)));
        }
        // The vault is opened after this, so read its index directly.
        if let Ok(bytes) = std::fs::read(self.root.join("artists").join("index.json")) {
            if let Ok(entries) = serde_json::from_slice::<Vec<crate::vault::ArtistEntry>>(&bytes) {
                for entry in entries {
                    used.extend(entry.thumbnail.iter().map(|u| cover_key(u)));
                }
            }
        }
        if let Ok(files) = std::fs::read_dir(self.root.join("covers")) {
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if !used.contains(&name) {
                    let _ = std::fs::remove_file(file.path());
                }
            }
        }
    }

    // ---- Reading ------------------------------------------------------------------------------

    /// Which ids are saved. Cloning this is cheap; it changes only when the collection does.
    pub fn ids(&self) -> Arc<SavedIds> {
        self.ids.clone()
    }

    /// Whether the listener has liked the song itself. A song held only by a saved album is downloaded
    /// but not liked.
    pub fn song_saved_rust(&self, id: &str) -> bool {
        self.songs.get(id).is_some_and(|rec| rec.direct)
    }

    pub fn album_count_rust(&self) -> usize {
        self.albums.len()
    }

    /// The liked songs, newest first, plus any in `ghosts` (songs just unliked from the list on
    /// screen, which stay put until the reader leaves it). Songs held only by albums are left out.
    pub fn song_list_rust(&mut self, ghosts: &HashSet<String>) -> &[String] {
        let key = (self.version, ghosts.len());
        if self.song_order_key != Some(key) {
            let mut recs: Vec<&SongRec> = self
                .songs
                .values()
                .filter(|rec| rec.direct || ghosts.contains(&rec.hit.video_id))
                .collect();
            recs.extend(
                self.limbo
                    .values()
                    .map(|(rec, _)| rec)
                    .filter(|rec| ghosts.contains(&rec.hit.video_id)),
            );
            recs.sort_by(|a, b| {
                b.saved_at
                    .cmp(&a.saved_at)
                    .then_with(|| a.hit.title.cmp(&b.hit.title))
                    .then_with(|| a.hit.video_id.cmp(&b.hit.video_id))
            });
            self.song_order = recs
                .into_iter()
                .map(|rec| rec.hit.video_id.clone())
                .collect();
            self.song_order_key = Some(key);
        }
        &self.song_order
    }

    /// A song of the collection, or one still in limbo.
    pub fn song_hit_rust(&self, id: &str) -> Option<&SongHit> {
        self.songs
            .get(id)
            .or_else(|| self.limbo.get(id).map(|(rec, _)| rec))
            .map(|rec| &rec.hit)
    }

    /// Every saved song.
    pub fn song_hits_rust(&self) -> impl Iterator<Item = &SongHit> {
        self.songs.values().map(|rec| &rec.hit)
    }

    /// Fill in what saved songs are missing (album, length, artist link) from fresher copies of
    /// the same songs, as pages and searches bring them in. Writes the index only on a change.
    pub fn fill_in_rust<'a>(&mut self, hits: impl IntoIterator<Item = &'a SongHit>) {
        let mut changed = false;
        for hit in hits {
            if let Some(rec) = self.songs.get_mut(&hit.video_id) {
                changed |= fill_gaps(&mut rec.hit, hit);
            }
            if let Some((rec, _)) = self.limbo.get_mut(&hit.video_id) {
                fill_gaps(&mut rec.hit, hit);
            }
        }
        if changed {
            self.version += 1;
            self.write_index_rust();
        }
    }

    /// A length fetched for a song: kept on a saved song whose list gave none.
    pub fn set_length_rust(&mut self, id: &str, text: &str) {
        let Some(rec) = self
            .songs
            .get_mut(id)
            .filter(|rec| rec.hit.duration.is_none())
        else {
            return;
        };
        rec.hit.duration = Some(text.to_owned());
        self.version += 1;
        self.write_index_rust();
    }

    /// The saved albums, newest first.
    pub fn albums_rust(&self) -> Vec<&AlbumRec> {
        let mut list: Vec<&AlbumRec> = self.albums.values().collect();
        list.sort_by(|a, b| {
            b.saved_at
                .cmp(&a.saved_at)
                .then_with(|| a.page.title.cmp(&b.page.title))
        });
        list
    }

    /// `albums()[from..to]`, from an ordering that is only rebuilt when the collection changes. The
    /// Albums list asks every frame, and sorting the lot every frame is wasted work.
    pub fn albums_between_rust(&mut self, from: usize, to: usize) -> Vec<&AlbumRec> {
        if self.album_order_key != Some(self.version) {
            self.album_order = self
                .albums()
                .into_iter()
                .map(|rec| rec.page.browse_id.clone())
                .collect();
            self.album_order_key = Some(self.version);
        }
        let to = to.min(self.album_order.len());
        let from = from.min(to);
        self.album_order[from..to]
            .iter()
            .filter_map(|id| self.albums.get(id))
            .collect()
    }

    pub fn album_page_rust(&self, id: &str) -> Option<&AlbumPage> {
        self.albums.get(id).map(|rec| &rec.page)
    }

    /// The downloaded file for a saved song, when it is there to play.
    pub fn local_rust(&self, id: &str) -> Option<Local> {
        let rec = self.songs.get(id).filter(|rec| rec.downloaded)?;
        let path = self.song_path(id);
        let there = path.exists();
        there.then_some(Local {
            path,
            loudness_db: rec.loudness_db,
            duration_secs: rec.duration_secs,
        })
    }

    // ---- Changing -----------------------------------------------------------------------------

    fn changed_rust(&mut self) {
        self.version += 1;
        self.refresh_ids_rust();
        self.write_index_rust();
    }

    fn refresh_ids_rust(&mut self) {
        self.ids = Arc::new(SavedIds {
            songs: self
                .songs
                .values()
                .filter(|rec| rec.direct)
                .map(|rec| rec.hit.video_id.clone())
                .collect(),
            albums: self.albums.keys().cloned().collect(),
            artists: self.vault.ids().cloned().collect(),
        });
    }

    fn write_index_rust(&self) {
        let Some(writer) = &self.writer else { return };
        let index = IndexRef {
            songs: self.songs.values().collect(),
            albums: self.albums.values().collect(),
        };
        if let Ok(bytes) = serde_json::to_vec(&index) {
            writer.put(self.root.join("library.json"), bytes);
        }
    }

    fn remove_file(&self, id: &str) {
        if let Some(writer) = &self.writer {
            writer.remove(self.song_path(id));
        }
    }

    /// Put `hit` in the collection (not persisted; callers do that once per action).
    fn insert_song_rust(&mut self, hit: &SongHit, direct: bool, album: Option<&str>) -> Effects {
        let id = hit.video_id.clone();
        let mut fx = Effects::default();
        if !safe_id(&id) {
            return fx;
        }
        if let Some(rec) = self.songs.get_mut(&id) {
            rec.direct |= direct;
            if let Some(album) = album {
                if !rec.albums.iter().any(|a| a == album) {
                    rec.albums.push(album.to_owned());
                }
            }
            return fx;
        }
        let mut rec = match self.limbo.remove(&id) {
            // Saved again inside the minute: the file is still there, so there is nothing to fetch.
            Some((mut rec, _)) => {
                rec.direct = direct;
                rec.albums.clear();
                rec.saved_at = now_secs();
                rec
            }
            None => SongRec {
                hit: hit.clone(),
                saved_at: now_secs(),
                direct,
                albums: Vec::new(),
                downloaded: false,
                loudness_db: None,
                duration_secs: None,
            },
        };
        if let Some(album) = album {
            rec.albums.push(album.to_owned());
        }
        // (A library with no disk behind it has no files to look for.)
        if rec.downloaded && self.writer.is_some() && !self.song_path(&id).exists() {
            rec.downloaded = false;
        }
        if !rec.downloaded {
            fx.downloads.extend(self.job_for_rust(&rec));
        }
        fx.covers.extend(hit.thumbnail.clone());
        self.songs.insert(id, rec);
        fx
    }

    fn job_for_rust(&mut self, rec: &SongRec) -> Option<Job> {
        let id = &rec.hit.video_id;
        if !self.downloading || self.inflight.contains(id) || self.root.as_os_str().is_empty() {
            return None;
        }
        self.inflight.insert(id.clone());
        Some(Job {
            video_id: id.clone(),
            title: rec.hit.title.clone(),
            artist: rec.hit.artists.join(", "),
            album: rec.hit.album.clone(),
        })
    }

    /// Move a song out of the collection. Its file waits in limbo.
    fn doom_rust(&mut self, id: &str, now: Instant) {
        if let Some(rec) = self.songs.remove(id) {
            self.limbo.insert(id.to_owned(), (rec, now + GRACE));
        }
    }

    pub fn save_song_rust(&mut self, hit: &SongHit, now: Instant) -> Effects {
        self.sweep_rust(now);
        let fx = self.insert_song_rust(hit, true, None);
        self.changed_rust();
        fx
    }

    /// Unlike a song. Its file stays while a saved album still holds it, and goes (after the minute)
    /// once nothing does.
    pub fn unsave_song_rust(&mut self, id: &str, now: Instant) {
        let held = match self.songs.get_mut(id) {
            Some(rec) => {
                rec.direct = false;
                !rec.albums.is_empty()
            }
            None => false,
        };
        if !held {
            self.doom_rust(id, now);
        }
        self.changed_rust();
    }

    pub fn save_album_rust(&mut self, page: &AlbumPage, now: Instant) -> Effects {
        self.sweep_rust(now);
        let mut fx = Effects::default();
        for track in &page.tracks {
            // A track on an album page may not name its own album or cover; the page knows both.
            let mut hit = track.clone();
            hit.album.get_or_insert_with(|| page.title.clone());
            hit.album_id.get_or_insert_with(|| page.browse_id.clone());
            if hit.thumbnail.is_none() {
                hit.thumbnail = page.thumbnail.clone();
            }
            fx.merge(self.insert_song_rust(&hit, false, Some(&page.browse_id)));
        }
        fx.covers.extend(page.thumbnail.clone());
        // Saving again (to fill in a page that was stored without its tracks) keeps its place.
        let saved_at = self
            .albums
            .get(&page.browse_id)
            .map_or_else(now_secs, |rec| rec.saved_at);
        self.albums.insert(
            page.browse_id.clone(),
            AlbumRec {
                page: page.clone(),
                saved_at,
            },
        );
        self.changed_rust();
        fx
    }

    /// Unsave an album, and with it the songs that were saved only for its sake.
    pub fn unsave_album_rust(&mut self, id: &str, now: Instant) {
        let Some(rec) = self.albums.remove(id) else {
            return;
        };
        for track in &rec.page.tracks {
            let orphan = match self.songs.get_mut(&track.video_id) {
                Some(song) => {
                    song.albums.retain(|a| a != id);
                    song.albums.is_empty() && !song.direct
                }
                None => false,
            };
            if orphan {
                self.doom_rust(&track.video_id, now);
            }
        }
        self.changed_rust();
    }

    pub fn save_artist_rust(&mut self, page: &ArtistPage) -> Effects {
        let cover = self.vault.save(page, self.writer.as_ref());
        self.changed_rust();
        Effects {
            downloads: Vec::new(),
            covers: cover.into_iter().collect(),
        }
    }

    pub fn unsave_artist_rust(&mut self, id: &str) {
        self.vault.remove(id, self.writer.as_ref());
        self.changed_rust();
    }

    /// A fresh artist page arrived: if the artist is saved, keep the new copy.
    pub fn refresh_artist_rust(&mut self, page: &ArtistPage) {
        if !self.vault.contains(&page.browse_id) {
            return;
        }
        self.vault.refresh(page, self.writer.as_ref());
        // The picture or name may have changed; the id set has not, so no `changed`.
        self.version += 1;
    }

    // ---- Downloads ----------------------------------------------------------------------------

    /// Turn local downloads on or off. Turning it on does not fetch anything by itself: the caller
    /// asks for [`Self::resume`] once the backend is ready.
    pub fn set_downloading_rust(&mut self, enabled: bool) {
        if self.downloading == enabled {
            return;
        }
        self.downloading = enabled;
        if !enabled {
            self.inflight.clear();
            self.retry.clear();
        }
    }

    /// Delete every downloaded file. The songs stay in the collection, and are downloaded again if
    /// local downloads are turned back on. This is final: there is no undo.
    pub fn clear_downloads_rust(&mut self) {
        self.inflight.clear();
        self.retry.clear();
        // Songs waiting out the grace minute go too, with their files.
        self.limbo.clear();
        // A library with no disk behind it has no folder to clear (and must never sweep the
        // working directory, which an empty root would resolve to).
        if !self.root.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(self.downloads_dir());
        }
        for rec in self.songs.values_mut() {
            rec.downloaded = false;
        }
        self.changed_rust();
    }

    /// Downloads for every saved song that has no file yet, for when the backend is ready.
    pub fn resume_rust(&mut self) -> Effects {
        if !self.downloading {
            return Effects::default();
        }
        let pending: Vec<SongRec> = self
            .songs
            .values()
            .filter(|r| !r.downloaded)
            .cloned()
            .collect();
        let mut fx = Effects::default();
        for rec in pending {
            fx.downloads.extend(self.job_for_rust(&rec));
        }
        fx
    }

    /// A download finished.
    pub fn downloaded_rust(&mut self, id: &str, loudness_db: Option<f64>, duration_secs: Option<f64>) {
        self.inflight.remove(id);
        self.retry.remove(id);
        // A download that was already in the backend when the listener turned local downloads off
        // lands after the folder was cleared. It is not wanted: delete it rather than keep a file
        // that the setting says does not exist.
        if !self.downloading {
            self.remove_file(id);
            return;
        }
        if let Some(rec) = self.songs.get_mut(id) {
            rec.downloaded = true;
            rec.loudness_db = loudness_db.or(rec.loudness_db);
            rec.duration_secs = duration_secs.or(rec.duration_secs);
            if rec.hit.duration.is_none() {
                rec.hit.duration = rec.duration_secs.map(length_text);
            }
            self.changed_rust();
        } else if let Some((rec, _)) = self.limbo.get_mut(id) {
            // Unsaved while it downloaded, and still inside the minute: if it is saved again the file
            // is ready, and if not, the sweep takes it.
            rec.downloaded = true;
            rec.loudness_db = loudness_db.or(rec.loudness_db);
            rec.duration_secs = duration_secs.or(rec.duration_secs);
        } else {
            // Nobody wants it any more.
            self.remove_file(id);
        }
    }

    /// A download failed; try again later, a little less eagerly each time.
    pub fn download_failed_rust(&mut self, id: &str, now: Instant) {
        self.inflight.remove(id);
        if !self.songs.contains_key(id) {
            return;
        }
        let tries = self.retry.get(id).map_or(0, |(n, _)| *n);
        let wait = (RETRY_FIRST * 2u32.saturating_pow(tries.min(6))).min(RETRY_MAX);
        self.retry.insert(id.to_owned(), (tries + 1, now + wait));
    }

    // ---- Time ---------------------------------------------------------------------------------

    /// Remove the files of songs whose minute is up.
    fn sweep_rust(&mut self, now: Instant) {
        let expired: Vec<String> = self
            .limbo
            .iter()
            .filter(|(_, (_, until))| *until <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.limbo.remove(&id);
            self.remove_file(&id);
        }
    }

    /// Once per frame: clear what has expired, and say what is due to be tried again.
    pub fn tick_rust(&mut self, now: Instant) -> Effects {
        if !self.limbo.is_empty() {
            self.sweep_rust(now);
        }
        let mut fx = Effects::default();
        if !self.retry.is_empty() {
            let due: Vec<String> = self
                .retry
                .iter()
                .filter(|(id, (_, at))| *at <= now && !self.inflight.contains(*id))
                .map(|(id, _)| id.clone())
                .collect();
            for id in due {
                match self.songs.get(&id).cloned() {
                    Some(rec) => fx.downloads.extend(self.job_for_rust(&rec)),
                    None => {
                        self.retry.remove(&id);
                    }
                }
            }
        }
        fx
    }

    /// When [`Self::tick`] next has something to do, so the host can sleep until then.
    pub fn next_wake_rust(&self) -> Option<Instant> {
        self.limbo
            .values()
            .map(|(_, until)| *until)
            .chain(
                self.retry
                    .iter()
                    .filter(|(id, _)| !self.inflight.contains(*id))
                    .map(|(_, (_, at))| *at),
            )
            .min()
    }

    /// Skip every wait: files in limbo go now. Called as the app closes.
    pub fn settle_rust(&mut self) {
        let doomed: Vec<String> = self.limbo.keys().cloned().collect();
        self.limbo.clear();
        for id in doomed {
            self.remove_file(&id);
        }
    }
}

/// Goose-backed implementation (feature `goose-library`), mirroring `range.rs`'s `goose_ffi`:
/// the exports may only be called from the thread that ran `goose_init`, so every call is
/// funnelled through one dedicated thread that owns the runtime for the life of the process.
/// Signatures mirror `native/build/v1library.h` (`v1lib_*`/`v1v_*`), resolved at runtime
/// from `v1library.dll` (see `load` below): import-library linking would bind every
/// module's `goose_init` to the first DLL defining it.
///
/// Transport failure: `call` returns `None` only when that thread is gone. Callers may fall
/// back to the `*_rust` bodies only before the first mutating call has succeeded; after that
/// the mirror is stale and the wrappers panic (`goose_lost`) rather than silently drop saves.
/// A dead Goose thread mid-session is process-fatal territory, not a recoverable error.
#[cfg(feature = "goose-library")]
mod goose_ffi {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;
    use std::thread;

    use crate::library::Effects;
    use yt_client::{AlbumPage, ArtistPage, SongHit};

    #[repr(C)]
    struct SlU8 {
        data: *const u8,
        len: i64,
    }

    #[repr(C)]
    struct SlU64 {
        data: *mut u64,
        len: i64,
    }

    type IdsFn = unsafe extern "C" fn(i64, SlU64, i64) -> i64;

    type FnInit = unsafe extern "C" fn(c_int, *mut *mut c_char);

    /// Every `v1lib_*`/`v1v_*` export of `v1library.dll`, resolved at runtime. Link-time
    /// import-library binding is wrong here: every Goose DLL defines `goose_init`, so the
    /// linker binds all modules' references to the first DLL that defines it.
    #[allow(dead_code)]
    #[derive(Clone, Copy)]
    struct Native {
        init: FnInit,
        v1lib_new: unsafe extern "C" fn(i64) -> i64,
        v1lib_free: unsafe extern "C" fn(i64),
        v1lib_set_now: unsafe extern "C" fn(i64, i64),
        v1lib_intern: unsafe extern "C" fn(i64, SlU8) -> i64,
        v1lib_id_text: unsafe extern "C" fn(i64, u64, SlU8, i64) -> i64,
        v1lib_version: unsafe extern "C" fn(i64) -> i64,
        v1lib_put_hit: unsafe extern "C" fn(i64, u64, SlU8, SlU8, SlU8, SlU8, SlU8, i64, i64, i64, i64, u64, i64, u64, SlU64) -> i64,
        v1lib_save_song: unsafe extern "C" fn(i64, u64, i64) -> i64,
        v1lib_unsave_song: unsafe extern "C" fn(i64, u64, i64),
        v1lib_put_album: unsafe extern "C" fn(i64, u64, SlU8, SlU8, SlU8, SlU8, i64, i64, u64) -> i64,
        v1lib_album_add_track: unsafe extern "C" fn(i64, u64, SlU8, SlU8, SlU8, SlU8, SlU8, i64, i64, i64, i64, u64, i64, u64, SlU64) -> i64,
        v1lib_save_album: unsafe extern "C" fn(i64, u64, i64) -> i64,
        v1lib_unsave_album: unsafe extern "C" fn(i64, u64, i64),
        v1lib_save_artist: unsafe extern "C" fn(i64, u64, SlU8, i64, SlU8) -> i64,
        v1lib_unsave_artist: unsafe extern "C" fn(i64, u64),
        v1lib_refresh_artist: unsafe extern "C" fn(i64, u64, SlU8, i64, SlU8),
        v1lib_downloaded: unsafe extern "C" fn(i64, u64, i64, f64, i64, f64) -> i64,
        v1lib_download_failed: unsafe extern "C" fn(i64, u64, i64),
        v1lib_tick: unsafe extern "C" fn(i64, i64, SlU64, i64) -> i64,
        v1lib_next_wake: unsafe extern "C" fn(i64) -> i64,
        v1lib_set_downloading: unsafe extern "C" fn(i64, i64),
        v1lib_clear_downloads: unsafe extern "C" fn(i64),
        v1lib_resume: unsafe extern "C" fn(i64, SlU64, i64) -> i64,
        v1lib_settle: unsafe extern "C" fn(i64),
        v1lib_job_count: unsafe extern "C" fn(i64) -> i64,
        v1lib_job_at: unsafe extern "C" fn(i64, i64, *mut u64, *mut i64, SlU8, i64, SlU8, i64, SlU8, i64, *mut i64, *mut i64, *mut i64) -> i64,
        v1lib_cover_count: unsafe extern "C" fn(i64) -> i64,
        v1lib_cover_at: unsafe extern "C" fn(i64, i64, SlU8, i64) -> i64,
        v1lib_song_saved: unsafe extern "C" fn(i64, u64) -> i64,
        v1lib_song_exists: unsafe extern "C" fn(i64, u64) -> i64,
        v1lib_local_ok: unsafe extern "C" fn(i64, u64) -> i64,
        v1lib_song_count: unsafe extern "C" fn(i64) -> i64,
        v1lib_album_count: unsafe extern "C" fn(i64) -> i64,
        v1lib_ids_songs: unsafe extern "C" fn(i64, SlU64, i64) -> i64,
        v1lib_ids_albums: unsafe extern "C" fn(i64, SlU64, i64) -> i64,
        v1lib_ids_artists: unsafe extern "C" fn(i64, SlU64, i64) -> i64,
        v1lib_song_list_count: unsafe extern "C" fn(i64, SlU64) -> i64,
        v1lib_song_list_at: unsafe extern "C" fn(i64, SlU64, i64, *mut u64) -> i64,
        v1lib_album_order_count: unsafe extern "C" fn(i64) -> i64,
        v1lib_album_order_at: unsafe extern "C" fn(i64, i64, *mut u64) -> i64,
        v1lib_fill_in: unsafe extern "C" fn(i64) -> i64,
        v1lib_set_length: unsafe extern "C" fn(i64, u64, SlU8),
        v1lib_index_json: unsafe extern "C" fn(i64, SlU8, i64) -> i64,
        v1lib_open_index: unsafe extern "C" fn(i64, SlU8) -> i64,
        v1v_new: unsafe extern "C" fn(i64) -> i64,
        v1v_free: unsafe extern "C" fn(i64),
        v1v_save: unsafe extern "C" fn(i64, u64, SlU8, i64, SlU8, i64) -> i64,
        v1v_refresh: unsafe extern "C" fn(i64, u64, SlU8, i64, SlU8, i64),
        v1v_remove: unsafe extern "C" fn(i64, u64),
        v1v_contains: unsafe extern "C" fn(i64, u64) -> i64,
        v1v_len: unsafe extern "C" fn(i64) -> i64,
        v1v_list_count: unsafe extern "C" fn(i64) -> i64,
        v1v_list_at: unsafe extern "C" fn(i64, i64, *mut u64) -> i64,
        v1v_stale_count: unsafe extern "C" fn(i64, i64, i64) -> i64,
        v1v_stale_at: unsafe extern "C" fn(i64, i64, i64, i64, *mut u64) -> i64,
        v1v_stale: unsafe extern "C" fn(i64, i64, i64, SlU64, i64) -> i64,
        v1v_get: unsafe extern "C" fn(i64, u64, SlU8, i64, SlU8, i64, *mut i64, *mut i64, *mut i64) -> i64,
        v1v_index_json: unsafe extern "C" fn(i64, SlU8, i64) -> i64,
        v1v_open_index: unsafe extern "C" fn(i64, SlU8) -> i64,
        v1v_page_json: unsafe extern "C" fn(i64, u64, SlU8, i64) -> i64,
    }

    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    fn sym<T>(module: *mut c_void, name: &[u8]) -> Option<T> {
        let proc = unsafe { GetProcAddress(module, name.as_ptr() as *const c_char) };
        if proc.is_null() {
            return None;
        }
        // Safety: every `T` here is a plain `unsafe extern "C" fn` pointer, same size as
        // the FARPROC just resolved for this exact name.
        Some(unsafe { std::mem::transmute_copy(&proc) })
    }

    fn load() -> Option<Native> {
        let name: Vec<u16> = "v1library.dll\0".encode_utf16().collect();
        let module = unsafe { LoadLibraryW(name.as_ptr()) };
        if module.is_null() {
            return None;
        }
        Some(Native {
            init: sym(module, b"goose_init\0")?,
            v1lib_new: sym(module, b"v1lib_new\0")?,
            v1lib_free: sym(module, b"v1lib_free\0")?,
            v1lib_set_now: sym(module, b"v1lib_set_now\0")?,
            v1lib_intern: sym(module, b"v1lib_intern\0")?,
            v1lib_id_text: sym(module, b"v1lib_id_text\0")?,
            v1lib_version: sym(module, b"v1lib_version\0")?,
            v1lib_put_hit: sym(module, b"v1lib_put_hit\0")?,
            v1lib_save_song: sym(module, b"v1lib_save_song\0")?,
            v1lib_unsave_song: sym(module, b"v1lib_unsave_song\0")?,
            v1lib_put_album: sym(module, b"v1lib_put_album\0")?,
            v1lib_album_add_track: sym(module, b"v1lib_album_add_track\0")?,
            v1lib_save_album: sym(module, b"v1lib_save_album\0")?,
            v1lib_unsave_album: sym(module, b"v1lib_unsave_album\0")?,
            v1lib_save_artist: sym(module, b"v1lib_save_artist\0")?,
            v1lib_unsave_artist: sym(module, b"v1lib_unsave_artist\0")?,
            v1lib_refresh_artist: sym(module, b"v1lib_refresh_artist\0")?,
            v1lib_downloaded: sym(module, b"v1lib_downloaded\0")?,
            v1lib_download_failed: sym(module, b"v1lib_download_failed\0")?,
            v1lib_tick: sym(module, b"v1lib_tick\0")?,
            v1lib_next_wake: sym(module, b"v1lib_next_wake\0")?,
            v1lib_set_downloading: sym(module, b"v1lib_set_downloading\0")?,
            v1lib_clear_downloads: sym(module, b"v1lib_clear_downloads\0")?,
            v1lib_resume: sym(module, b"v1lib_resume\0")?,
            v1lib_settle: sym(module, b"v1lib_settle\0")?,
            v1lib_job_count: sym(module, b"v1lib_job_count\0")?,
            v1lib_job_at: sym(module, b"v1lib_job_at\0")?,
            v1lib_cover_count: sym(module, b"v1lib_cover_count\0")?,
            v1lib_cover_at: sym(module, b"v1lib_cover_at\0")?,
            v1lib_song_saved: sym(module, b"v1lib_song_saved\0")?,
            v1lib_song_exists: sym(module, b"v1lib_song_exists\0")?,
            v1lib_local_ok: sym(module, b"v1lib_local_ok\0")?,
            v1lib_song_count: sym(module, b"v1lib_song_count\0")?,
            v1lib_album_count: sym(module, b"v1lib_album_count\0")?,
            v1lib_ids_songs: sym(module, b"v1lib_ids_songs\0")?,
            v1lib_ids_albums: sym(module, b"v1lib_ids_albums\0")?,
            v1lib_ids_artists: sym(module, b"v1lib_ids_artists\0")?,
            v1lib_song_list_count: sym(module, b"v1lib_song_list_count\0")?,
            v1lib_song_list_at: sym(module, b"v1lib_song_list_at\0")?,
            v1lib_album_order_count: sym(module, b"v1lib_album_order_count\0")?,
            v1lib_album_order_at: sym(module, b"v1lib_album_order_at\0")?,
            v1lib_fill_in: sym(module, b"v1lib_fill_in\0")?,
            v1lib_set_length: sym(module, b"v1lib_set_length\0")?,
            v1lib_index_json: sym(module, b"v1lib_index_json\0")?,
            v1lib_open_index: sym(module, b"v1lib_open_index\0")?,
            v1v_new: sym(module, b"v1v_new\0")?,
            v1v_free: sym(module, b"v1v_free\0")?,
            v1v_save: sym(module, b"v1v_save\0")?,
            v1v_refresh: sym(module, b"v1v_refresh\0")?,
            v1v_remove: sym(module, b"v1v_remove\0")?,
            v1v_contains: sym(module, b"v1v_contains\0")?,
            v1v_len: sym(module, b"v1v_len\0")?,
            v1v_list_count: sym(module, b"v1v_list_count\0")?,
            v1v_list_at: sym(module, b"v1v_list_at\0")?,
            v1v_stale_count: sym(module, b"v1v_stale_count\0")?,
            v1v_stale_at: sym(module, b"v1v_stale_at\0")?,
            v1v_stale: sym(module, b"v1v_stale\0")?,
            v1v_get: sym(module, b"v1v_get\0")?,
            v1v_index_json: sym(module, b"v1v_index_json\0")?,
            v1v_open_index: sym(module, b"v1v_open_index\0")?,
            v1v_page_json: sym(module, b"v1v_page_json\0")?,
        })
    }

    type Job = Box<dyn FnOnce(&Native) + Send>;
    static TX: OnceLock<Sender<Job>> = OnceLock::new();

    fn tx() -> Sender<Job> {
        TX.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            thread::spawn(move || {
                let Some(native) = load() else {
                    return;
                };
                let args: Vec<CString> = std::env::args()
                    .map(|a| CString::new(a).unwrap_or_default())
                    .collect();
                let mut ptrs: Vec<*mut c_char> =
                    args.iter().map(|a| a.as_ptr() as *mut c_char).collect();
                // Safety: args/ptrs outlive the call; Goose copies what it keeps. This thread
                // is the only goose_init caller.
                unsafe { (native.init)(ptrs.len() as c_int, ptrs.as_mut_ptr()) };
                while let Ok(job) = rx.recv() {
                    job(&native);
                }
            });
            tx
        })
        .clone()
    }

    fn call<T: Send + 'static>(
        f: impl FnOnce(&Native) -> T + Send + 'static,
    ) -> Option<T> {
        let (reply_tx, reply_rx) = channel();
        tx().send(Box::new(move |native: &Native| {
            let _ = reply_tx.send(f(native));
        }))
        .ok()?;
        reply_rx.recv().ok()
    }

    fn sl(bytes: &[u8]) -> SlU8 {
        SlU8 {
            data: bytes.as_ptr(),
            len: bytes.len() as i64,
        }
    }

    fn sl_mut(data: *mut u64, len: usize) -> SlU64 {
        SlU64 {
            data,
            len: len as i64,
        }
    }

    /// Per-call scratch living on the Goose thread: the handle plus every text<->id pair
    /// resolved along the way, handed back so the caller can refresh its intern caches.
    struct Ctx {
        native: Native,
        h: i64,
        pairs: Vec<(String, u64)>,
    }

    impl Ctx {
        /// Intern `text`; 0 when it is not a safe id (Goose refuses, as `safe_id` does).
        fn intern(&mut self, text: &str) -> u64 {
            // Safety: text outlives the call; the slice is read-only.
            let id = unsafe { (self.native.v1lib_intern)(self.h, sl(text.as_bytes())) };
            let id = if id > 0 { id as u64 } else { 0 };
            if id != 0 {
                self.pairs.push((text.to_owned(), id));
            }
            id
        }

        /// Resolve an interned id back to text (sizing call first, then the copy).
        fn text_of(&mut self, id: u64) -> String {
            let probe = [0u8; 1];
            // Safety: cap 0 copies nothing; this is a pure sizing query.
            let total = unsafe { (self.native.v1lib_id_text)(self.h, id, sl(&probe), 0) };
            if total <= 0 {
                return String::new();
            }
            let mut buf = vec![0u8; total as usize];
            // Safety: buf is exactly sized for the copy.
            let got = unsafe { (self.native.v1lib_id_text)(self.h, id, sl(&buf), total) };
            let n = got.clamp(0, total) as usize;
            buf.truncate(n);
            let text = String::from_utf8_lossy(&buf).into_owned();
            self.pairs.push((text.clone(), id));
            text
        }

        /// Ids out through a count+array export (sizing call first, then the copy).
        fn ids(&mut self, f: IdsFn) -> Vec<u64> {
            let mut probe: [u64; 1] = [0];
            // Safety: cap 0 copies nothing.
            let total = unsafe { f(self.h, sl_mut(probe.as_mut_ptr(), 0), 0) };
            if total <= 0 {
                return Vec::new();
            }
            let mut out = vec![0u64; total as usize];
            // Safety: out is exactly sized for the copy.
            unsafe { f(self.h, sl_mut(out.as_mut_ptr(), out.len()), total) };
            out
        }

        fn texts(&mut self, ids: &[u64]) -> Vec<String> {
            ids.iter().map(|id| self.text_of(*id)).collect()
        }

        /// Drain the one-deep pending Effects slot into the Rust shape, jobs and covers in
        /// slot order (the order the `*_rust` bodies produce them).
        fn drain(&mut self) -> Effects {
            let mut fx = Effects::default();
            let jobs = unsafe { (self.native.v1lib_job_count)(self.h) };
            for idx in 0..jobs {
                let title = [0u8; 256];
                let artist = [0u8; 256];
                let album = [0u8; 256];
                let (mut id, mut has_album) = (0u64, 0i64);
                let (mut tl, mut al, mut bl) = (0i64, 0i64, 0i64);
                // Safety: buffers and out-pointers outlive the call; Goose caps copies at
                // both cap and each buffer's own length (256-byte internal caps).
                let ok = unsafe {
                    (self.native.v1lib_job_at)(
                        self.h, idx, &mut id, &mut has_album,
                        sl(&title), 256, sl(&artist), 256, sl(&album), 256,
                        &mut tl, &mut al, &mut bl,
                    )
                };
                if ok != 1 {
                    continue;
                }
                let video_id = self.text_of(id);
                let cut = |buf: &[u8; 256], len: i64| {
                    String::from_utf8_lossy(&buf[..(len.clamp(0, 256) as usize)]).into_owned()
                };
                fx.downloads.push(crate::library::Job {
                    video_id,
                    title: cut(&title, tl),
                    artist: cut(&artist, al),
                    album: (has_album != 0).then(|| cut(&album, bl)),
                });
            }
            let covers = unsafe { (self.native.v1lib_cover_count)(self.h) };
            for idx in 0..covers {
                let buf = [0u8; 256];
                // Safety: buf outlives the call and is capped at its own length.
                let total = unsafe { (self.native.v1lib_cover_at)(self.h, idx, sl(&buf), 256) };
                if total < 0 {
                    continue;
                }
                let n = (total.min(256)) as usize;
                fx.covers
                    .push(String::from_utf8_lossy(&buf[..n]).into_owned());
            }
            fx
        }

        fn index_bytes(&mut self) -> Vec<u8> {
            let probe = [0u8; 1];
            // Safety: cap 0 copies nothing; pure sizing query (-1 on a bad handle).
            let total = unsafe { (self.native.v1lib_index_json)(self.h, sl(&probe), 0) };
            if total <= 0 {
                return Vec::new();
            }
            let mut buf = vec![0u8; total as usize];
            // Safety: buf is exactly sized for the copy; never NUL-terminated by Goose.
            let got = unsafe { (self.native.v1lib_index_json)(self.h, sl(&buf), total) };
            buf.truncate(got.clamp(0, total) as usize);
            buf
        }
    }
    /// One hit flattened for `put_hit`/`album_add_track`: artists SEP-joined (byte 31), ids
    /// still text (interned inside the call, on the Goose thread).
    struct HitData {
        video_id: String,
        title: String,
        artists: Vec<u8>,
        album: Option<String>,
        duration: Option<String>,
        thumbnail: Option<String>,
        artist_id: Option<String>,
        album_id: Option<String>,
        artist_ids: Vec<Option<String>>,
    }

    fn hit_data(hit: &SongHit) -> HitData {
        HitData {
            video_id: hit.video_id.clone(),
            title: hit.title.clone(),
            artists: hit.artists.join("\u{1f}").into_bytes(),
            album: hit.album.clone(),
            duration: hit.duration.clone(),
            thumbnail: hit.thumbnail.clone(),
            artist_id: hit.artist_id.clone(),
            album_id: hit.album_id.clone(),
            artist_ids: hit.artist_ids.clone(),
        }
    }

    /// Stage one hit (interning every id it carries). Unsafe exports only; runs on the
    /// Goose thread inside `call`.
    fn put_hit(ctx: &mut Ctx, hit: &HitData) {
        let id = ctx.intern(&hit.video_id);
        let artist_id = hit.artist_id.as_deref().map(|t| ctx.intern(t)).unwrap_or(0);
        let album_id = hit.album_id.as_deref().map(|t| ctx.intern(t)).unwrap_or(0);
        let mut artist_ids: Vec<u64> = Vec::with_capacity(hit.artist_ids.len());
        for aid in &hit.artist_ids {
            artist_ids.push(aid.as_deref().map(|t| ctx.intern(t)).unwrap_or(0));
        }
        fn opt<'a>(o: &'a Option<String>) -> (i64, &'a str) { (o.is_some() as i64, o.as_deref().unwrap_or("")) }
        let (has_album, album) = opt(&hit.album);
        let (has_dur, duration) = opt(&hit.duration);
        let (has_thumb, thumb) = opt(&hit.thumbnail);
        // Safety: every slice outlives the call; artist_ids is a plain u64 array.
        unsafe {
            (ctx.native.v1lib_put_hit)(
                ctx.h, id, sl(hit.title.as_bytes()), sl(&hit.artists), sl(album.as_bytes()),
                sl(duration.as_bytes()), sl(thumb.as_bytes()),
                has_album, has_dur, has_thumb,
                (hit.artist_id.is_some() && artist_id != 0) as i64, artist_id,
                (hit.album_id.is_some() && album_id != 0) as i64, album_id,
                sl_mut(artist_ids.as_mut_ptr(), artist_ids.len()),
            );
        }
    }

    fn ctx(native: &Native, h: i64) -> Ctx {
        Ctx {
            native: *native,
            h,
            pairs: Vec::new(),
        }
    }

    pub fn new_lib(has_disk: bool) -> Option<i64> {
        call(move |native| {
            // Safety: plain scalar.
            let h = unsafe { (native.v1lib_new)(has_disk as i64) };
            (h != 0).then_some(h)
        })
        .flatten()
    }

    pub fn free_lib(h: i64) {
        if h == 0 {
            return;
        }
        let _ = call(move |native| {
            // Safety: handle made by new_lib on this thread.
            unsafe { (native.v1lib_free)(h) }
        });
    }

    /// `now_secs` is the wall clock (Goose `lib.now_secs`, used for `saved_at` stamps).
    pub fn open_index(
        h: i64, bytes: Vec<u8>, now_secs: i64,
    ) -> Option<(bool, Vec<(String, u64)>)> {
        call(move |native| {
            let c = ctx(native, h);
            // Safety: now_secs is a plain scalar.
            unsafe { (native.v1lib_set_now)(h, now_secs) };
            // Safety: bytes outlive the call.
            let ok = unsafe { (native.v1lib_open_index)(h, sl(&bytes)) };
            (ok == 1, c.pairs)
        })
    }

    /// Seed one modeled file at open (see `Library::open`): a no-op for the index bytes.
    pub fn seed_downloaded(h: i64, id_text: String) -> Option<Vec<(String, u64)>> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: plain scalars.
                unsafe { (native.v1lib_downloaded)(h, id, 0, 0.0, 0, 0.0) };
            }
            c.pairs
        })
    }

    pub fn save_song(
        h: i64, hit: SongHit, now: i64, now_secs: i64,
    ) -> Option<(Effects, Vec<(String, u64)>)> {
        let data = hit_data(&hit);
        call(move |native| {
            let mut c = ctx(native, h);
            // Safety: plain scalar.
            unsafe { (native.v1lib_set_now)(h, now_secs) };
            put_hit(&mut c, &data);
            let id = c.intern(&hit.video_id);
            // Safety: plain scalars; staged hit was just put on this handle.
            unsafe { (native.v1lib_save_song)(h, id, now) };
            let fx = c.drain();
            (fx, c.pairs)
        })
    }

    pub fn unsave_song(h: i64, id_text: String, now: i64) -> Option<Vec<(String, u64)>> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: plain scalars.
                unsafe { (native.v1lib_unsave_song)(h, id, now) };
            }
            c.pairs
        })
    }

    pub fn save_album(
        h: i64, page: AlbumPage, now: i64, now_secs: i64,
    ) -> Option<(Effects, Vec<(String, u64)>)> {
        let tracks: Vec<HitData> = page.tracks.iter().map(hit_data).collect();
        let album_id_text = page.browse_id.clone();
        call(move |native| {
            let mut c = ctx(native, h);
            // Safety: plain scalar.
            unsafe { (native.v1lib_set_now)(h, now_secs) };
            let id = c.intern(&album_id_text);
            let artist_id = page.artist_id.as_deref().map(|t| c.intern(t)).unwrap_or(0);
            // Safety: every slice outlives the call.
            unsafe {
                (native.v1lib_put_album)(
                    h, id, sl(page.title.as_bytes()), sl(page.artist.as_bytes()),
                    sl(page.meta.as_bytes()),
                    sl(page.thumbnail.as_deref().unwrap_or("").as_bytes()),
                    page.thumbnail.is_some() as i64,
                    (page.artist_id.is_some() && artist_id != 0) as i64, artist_id,
                );
            }
            for track in &tracks {
                let tid = c.intern(&track.video_id);
                let t_artist = track.artist_id.as_deref().map(|t| c.intern(t)).unwrap_or(0);
                let t_album = track.album_id.as_deref().map(|t| c.intern(t)).unwrap_or(0);
                let mut artist_ids: Vec<u64> = Vec::with_capacity(track.artist_ids.len());
                for aid in &track.artist_ids {
                    artist_ids.push(aid.as_deref().map(|t| c.intern(t)).unwrap_or(0));
                }
                fn opt<'a>(o: &'a Option<String>) -> (i64, &'a str) { (o.is_some() as i64, o.as_deref().unwrap_or("")) }
                let (has_album, album) = opt(&track.album);
                let (has_dur, duration) = opt(&track.duration);
                let (has_thumb, thumb) = opt(&track.thumbnail);
                // Safety: every slice outlives the call.
                unsafe {
                    (native.v1lib_album_add_track)(
                        h, tid, sl(track.title.as_bytes()), sl(&track.artists),
                        sl(album.as_bytes()), sl(duration.as_bytes()), sl(thumb.as_bytes()),
                        has_album, has_dur, has_thumb,
                        (track.artist_id.is_some() && t_artist != 0) as i64, t_artist,
                        (track.album_id.is_some() && t_album != 0) as i64, t_album,
                        sl_mut(artist_ids.as_mut_ptr(), artist_ids.len()),
                    );
                }
            }
            // Safety: plain scalars; staged album was just put on this handle.
            unsafe { (native.v1lib_save_album)(h, id, now) };
            let fx = c.drain();
            (fx, c.pairs)
        })
    }

    pub fn unsave_album(h: i64, id_text: String, now: i64) -> Option<Vec<(String, u64)>> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: plain scalars.
                unsafe { (native.v1lib_unsave_album)(h, id, now) };
            }
            c.pairs
        })
    }
    /// Artist pages cross flat (id, name, thumbnail). `songs`/`shelves`/`songs_title` of
    /// `ArtistPage` do not cross — the Rust vault stays authoritative for page content.
    pub fn save_artist(
        h: i64, page: ArtistPage, now_secs: i64,
    ) -> Option<(Effects, Vec<(String, u64)>)> {
        let id_text = page.browse_id.clone();
        let name = page.name.clone();
        let thumb = page.thumbnail.clone();
        call(move |native| {
            let mut c = ctx(native, h);
            // Safety: plain scalar.
            unsafe { (native.v1lib_set_now)(h, now_secs) };
            let id = c.intern(&id_text);
            // Safety: slices outlive the call.
            unsafe {
                (native.v1lib_save_artist)(h, id, sl(name.as_bytes()), thumb.is_some() as i64,
                    sl(thumb.as_deref().unwrap_or("").as_bytes()));
            }
            let fx = c.drain();
            (fx, c.pairs)
        })
    }

    pub fn unsave_artist(h: i64, id_text: String) -> Option<Vec<(String, u64)>> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: plain scalars.
                unsafe { (native.v1lib_unsave_artist)(h, id) };
            }
            c.pairs
        })
    }

    pub fn refresh_artist(h: i64, page: ArtistPage, now_secs: i64) -> Option<Vec<(String, u64)>> {
        let id_text = page.browse_id.clone();
        let name = page.name.clone();
        let thumb = page.thumbnail.clone();
        call(move |native| {
            let mut c = ctx(native, h);
            // Safety: plain scalar.
            unsafe { (native.v1lib_set_now)(h, now_secs) };
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: slices outlive the call.
                unsafe {
                    (native.v1lib_refresh_artist)(h, id, sl(name.as_bytes()), thumb.is_some() as i64,
                        sl(thumb.as_deref().unwrap_or("").as_bytes()));
                }
            }
            c.pairs
        })
    }

    pub fn downloaded(
        h: i64, id_text: String, loudness: Option<f64>, duration: Option<f64>,
    ) -> Option<Vec<(String, u64)>> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: plain scalars.
                unsafe {
                    (native.v1lib_downloaded)(h, id, loudness.is_some() as i64,
                        loudness.unwrap_or(0.0), duration.is_some() as i64,
                        duration.unwrap_or(0.0));
                }
            }
            c.pairs
        })
    }

    pub fn download_failed(h: i64, id_text: String, now: i64) -> Option<Vec<(String, u64)>> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: plain scalars.
                unsafe { (native.v1lib_download_failed)(h, id, now) };
            }
            c.pairs
        })
    }

    pub fn tick(h: i64, now: i64) -> Option<(Effects, Vec<(String, u64)>)> {
        call(move |native| {
            let mut c = ctx(native, h);
            let mut probe: [u64; 1] = [0];
            // Safety: cap 0 copies nothing; the jobs themselves are drained from the slot.
            unsafe { (native.v1lib_tick)(h, now, sl_mut(probe.as_mut_ptr(), 0), 0) };
            let fx = c.drain();
            (fx, c.pairs)
        })
    }

    pub fn next_wake(h: i64) -> Option<Option<i64>> {
        call(move |native| {
            // Safety: plain scalar. -1 when nothing is pending.
            let s = unsafe { (native.v1lib_next_wake)(h) };
            (s >= 0).then_some(s)
        })
    }

    pub fn set_downloading(h: i64, enabled: bool) -> Option<()> {
        call(move |native| {
            // Safety: plain scalar.
            unsafe { (native.v1lib_set_downloading)(h, enabled as i64) }
        })
    }

    pub fn clear_downloads(h: i64) -> Option<()> {
        call(move |native| {
            // Safety: plain scalar.
            unsafe { (native.v1lib_clear_downloads)(h) }
        })
    }

    pub fn resume(h: i64) -> Option<(Effects, Vec<(String, u64)>)> {
        call(move |native| {
            let mut c = ctx(native, h);
            let mut probe: [u64; 1] = [0];
            // Safety: cap 0 copies nothing; the jobs themselves are drained from the slot.
            unsafe { (native.v1lib_resume)(h, sl_mut(probe.as_mut_ptr(), 0), 0) };
            let fx = c.drain();
            (fx, c.pairs)
        })
    }

    pub fn settle(h: i64) -> Option<()> {
        call(move |native| {
            // Safety: plain scalar.
            unsafe { (native.v1lib_settle)(h) }
        })
    }

    pub fn song_saved(h: i64, id: u64) -> Option<bool> {
        call(move |native| {
            // Safety: plain scalars.
            let r = unsafe { (native.v1lib_song_saved)(h, id) };
            r == 1
        })
    }

    pub fn album_count(h: i64) -> Option<i64> {
        call(move |native| {
            // Safety: plain scalar.
            unsafe { (native.v1lib_album_count)(h) }
        })
    }

    pub fn intern(h: i64, text: String) -> Option<u64> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&text);
            (id != 0).then_some(id)
        })
        .flatten()
    }

    /// (direct songs, albums, artists) as texts, for the `SavedIds` mirror.
    pub fn ids(
        h: i64,
    ) -> Option<((Vec<String>, Vec<String>, Vec<String>), Vec<(String, u64)>)> {
        call(move |native| {
            let mut c = ctx(native, h);
            let songs = c.ids(native.v1lib_ids_songs);
            let albums = c.ids(native.v1lib_ids_albums);
            let artists = c.ids(native.v1lib_ids_artists);
            let out = (c.texts(&songs), c.texts(&albums), c.texts(&artists));
            (out, c.pairs)
        })
    }

    pub fn song_list(h: i64, ghost_ids: Vec<u64>) -> Option<(Vec<String>, Vec<(String, u64)>)> {
        call(move |native| {
            let mut c = ctx(native, h);
            let mut ghosts = ghost_ids;
            // Safety: ghosts outlives the calls.
            let total = unsafe {
                (native.v1lib_song_list_count)(h, sl_mut(ghosts.as_mut_ptr(), ghosts.len()))
            };
            let mut ids = Vec::new();
            for idx in 0..total.max(0) {
                let mut id = 0u64;
                // Safety: out-pointer outlives the call; untouched on a 0 return.
                let ok = unsafe {
                    (native.v1lib_song_list_at)(h, sl_mut(ghosts.as_mut_ptr(), ghosts.len()), idx, &mut id)
                };
                if ok == 1 {
                    ids.push(id);
                }
            }
            let out = c.texts(&ids);
            (out, c.pairs)
        })
    }

    pub fn album_order(h: i64) -> Option<(Vec<String>, Vec<(String, u64)>)> {
        call(move |native| {
            let mut c = ctx(native, h);
            // Safety: plain scalar.
            let total = unsafe { (native.v1lib_album_order_count)(h) };
            let mut ids = Vec::new();
            for idx in 0..total.max(0) {
                let mut id = 0u64;
                // Safety: out-pointer outlives the call; untouched on a 0 return.
                let ok = unsafe { (native.v1lib_album_order_at)(h, idx, &mut id) };
                if ok == 1 {
                    ids.push(id);
                }
            }
            let out = c.texts(&ids);
            (out, c.pairs)
        })
    }

    /// Stage each hit in turn and fill; returns whether the index changed (Goose version moved).
    pub fn fill_in(
        h: i64, hits: Vec<SongHit>,
    ) -> Option<(bool, Vec<(String, u64)>)> {
        let datas: Vec<HitData> = hits.iter().map(hit_data).collect();
        call(move |native| {
            let mut c = ctx(native, h);
            // Safety: plain scalar.
            let before = unsafe { (native.v1lib_version)(h) };
            for data in &datas {
                put_hit(&mut c, data);
                // Safety: a hit is staged on this handle.
                unsafe { (native.v1lib_fill_in)(h) };
            }
            // Safety: plain scalar.
            let after = unsafe { (native.v1lib_version)(h) };
            (after != before, c.pairs)
        })
    }

    pub fn set_length(h: i64, id_text: String, text: String) -> Option<Vec<(String, u64)>> {
        call(move |native| {
            let mut c = ctx(native, h);
            let id = c.intern(&id_text);
            if id != 0 {
                // Safety: slices outlive the call.
                unsafe { (native.v1lib_set_length)(h, id, sl(text.as_bytes())) };
            }
            c.pairs
        })
    }

    pub fn index_json(h: i64) -> Option<Vec<u8>> {
        call(move |native| {
            let mut c = ctx(native, h);
            c.index_bytes()
        })
    }
}

/// Without the feature every public method is the original body, verbatim (`*_rust` above).
#[cfg(not(feature = "goose-library"))]
impl Library {
    pub fn open(root: PathBuf) -> Library {
        Library::open_rust(root)
    }
    pub fn song_saved(&self, id: &str) -> bool {
        self.song_saved_rust(id)
    }
    pub fn album_count(&self) -> usize {
        self.album_count_rust()
    }
    pub fn song_list(&mut self, ghosts: &HashSet<String>) -> &[String] {
        self.song_list_rust(ghosts)
    }
    pub fn song_hit(&self, id: &str) -> Option<&SongHit> {
        self.song_hit_rust(id)
    }
    pub fn song_hits(&self) -> impl Iterator<Item = &SongHit> {
        self.song_hits_rust()
    }
    pub fn fill_in<'a>(&mut self, hits: impl IntoIterator<Item = &'a SongHit>) {
        self.fill_in_rust(hits);
    }
    pub fn set_length(&mut self, id: &str, text: &str) {
        self.set_length_rust(id, text);
    }
    pub fn albums(&self) -> Vec<&AlbumRec> {
        self.albums_rust()
    }
    pub fn albums_between(&mut self, from: usize, to: usize) -> Vec<&AlbumRec> {
        self.albums_between_rust(from, to)
    }
    pub fn album_page(&self, id: &str) -> Option<&AlbumPage> {
        self.album_page_rust(id)
    }
    pub fn local(&self, id: &str) -> Option<Local> {
        self.local_rust(id)
    }
    pub fn save_song(&mut self, hit: &SongHit, now: Instant) -> Effects {
        self.save_song_rust(hit, now)
    }
    pub fn unsave_song(&mut self, id: &str, now: Instant) {
        self.unsave_song_rust(id, now);
    }
    pub fn save_album(&mut self, page: &AlbumPage, now: Instant) -> Effects {
        self.save_album_rust(page, now)
    }
    pub fn unsave_album(&mut self, id: &str, now: Instant) {
        self.unsave_album_rust(id, now);
    }
    pub fn save_artist(&mut self, page: &ArtistPage) -> Effects {
        self.save_artist_rust(page)
    }
    pub fn unsave_artist(&mut self, id: &str) {
        self.unsave_artist_rust(id);
    }
    pub fn refresh_artist(&mut self, page: &ArtistPage) {
        self.refresh_artist_rust(page);
    }
    pub fn set_downloading(&mut self, enabled: bool) {
        self.set_downloading_rust(enabled);
    }
    pub fn clear_downloads(&mut self) {
        self.clear_downloads_rust();
    }
    pub fn resume(&mut self) -> Effects {
        self.resume_rust()
    }
    pub fn downloaded(&mut self, id: &str, loudness_db: Option<f64>, duration_secs: Option<f64>) {
        self.downloaded_rust(id, loudness_db, duration_secs);
    }
    pub fn download_failed(&mut self, id: &str, now: Instant) {
        self.download_failed_rust(id, now);
    }
    // `tick` sweeps on its own; only the tests sweep directly.
    #[cfg(test)]
    fn sweep(&mut self, now: Instant) {
        self.sweep_rust(now);
    }
    pub fn tick(&mut self, now: Instant) -> Effects {
        self.tick_rust(now)
    }
    pub fn next_wake(&self) -> Option<Instant> {
        self.next_wake_rust()
    }
    pub fn settle(&mut self) {
        self.settle_rust();
    }
}

/// With the feature, decisions come from the Goose exports; the plain fields are the mirror
/// described on `GooseState`. Each mutator: bail to the `*_rust` body only while no mutating
/// Goose call has succeeded (`g.failed` / first transport loss), otherwise mirror the Rust
/// body's side effects (limbo bookkeeping, real file removals, the Rust vault) around the
/// Goose call, then re-sync the mirror and persist the Goose index bytes exactly where the
/// Rust `changed()` used to write.
#[cfg(feature = "goose-library")]
impl Library {
    /// Whether Goose calls may proceed. Recreates a pristine handle if `root` was assigned
    /// after `in_memory()` (the in-file test helper does this) before anything mutated.
    fn g_ready(&mut self) -> bool {
        if self.g.failed {
            return false;
        }
        if !self.g.started && self.root != self.g.root_snapshot {
            goose_ffi::free_lib(self.g.handle);
            self.g.handle =
                goose_ffi::new_lib(!self.root.as_os_str().is_empty()).unwrap_or(0);
            self.g.root_snapshot = self.root.clone();
            self.g.text2id.clear();
            self.g.id2text.clear();
            if self.g.handle == 0 {
                self.g.failed = true;
                return false;
            }
        }
        self.g.handle != 0
    }

    /// Transport died after mutations began: the mirror no longer describes the collection,
    /// and falling back would silently lose track of saves. This is process-fatal territory.
    fn goose_lost(&self) -> ! {
        panic!(
            "goose library thread died after mutations began; the Rust mirror is stale \
             and cannot take over. This is a fatal transport failure, not a fallback."
        );
    }

    fn g_intern(&mut self, text: &str) -> Option<u64> {
        if let Some(id) = self.g.text2id.get(text) {
            return Some(*id);
        }
        let id = goose_ffi::intern(self.g.handle, text.to_owned())?;
        self.g.text2id.insert(text.to_owned(), id);
        self.g.id2text.insert(id, text.to_owned());
        Some(id)
    }

    /// Re-read songs/albums from `v1lib_index_json` into the mirror, refresh `ids` from the
    /// Goose id lists (artists from the Rust vault: the library's Goose vault is never seeded
    /// from `artists/index.json` -- see `open`), and bump the mirror `version` so cached
    /// orderings rebuild. Returns the index bytes for the caller to persist where the Rust
    /// body called `write_index`.
    fn sync_mirror(&mut self) -> Option<Vec<u8>> {
        let bytes = match goose_ffi::index_json(self.g.handle) {
            Some(bytes) => bytes,
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                return None;
            }
        };
        if let Ok(index) = serde_json::from_slice::<Index>(&bytes) {
            self.songs = index
                .songs
                .into_iter()
                .filter(|rec| safe_id(&rec.hit.video_id))
                .map(|mut rec| {
                    if rec.hit.duration.is_none() {
                        rec.hit.duration = rec.duration_secs.map(length_text);
                    }
                    (rec.hit.video_id.clone(), rec)
                })
                .collect();
            self.albums = index
                .albums
                .into_iter()
                .map(|rec| (rec.page.browse_id.clone(), rec))
                .collect();
        }
        match goose_ffi::ids(self.g.handle) {
            Some(((songs, albums, _artists), pairs)) => {
                self.g.remember(pairs);
                self.ids = Arc::new(SavedIds {
                    songs: songs.into_iter().collect(),
                    albums: albums.into_iter().collect(),
                    artists: self.vault.ids().cloned().collect(),
                });
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
            }
        }
        self.version += 1;
        Some(bytes)
    }

    /// The Rust `write_index`, with bytes from `v1lib_index_json` instead of the mirror.
    fn g_write_index(&self, bytes: &[u8]) {
        if let Some(writer) = &self.writer {
            writer.put(self.root.join("library.json"), bytes.to_vec());
        }
    }

    /// `changed()` for the mirror: sync, then persist -- in the same places the Rust bodies
    /// called it. `sync_mirror` already bumped `version` and rebuilt `ids`.
    fn g_changed(&mut self) {
        if let Some(bytes) = self.sync_mirror() {
            self.g_write_index(&bytes);
        }
    }

    /// Open the collection stored under `root`. Anything on disk that no saved item owns (the files
    /// of songs unsaved when the app last stopped, half-made downloads) is cleared away.
    pub fn open(root: PathBuf) -> Library {
        let mut library = Library::in_memory();
        if library.g.failed {
            return Library::open_rust(root);
        }
        library.root = root.clone();
        if !library.g_ready() {
            return Library::open_rust(root);
        }
        let index_path = root.join("library.json");
        let (index, readable): (Index, bool) = match std::fs::read(&index_path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(index) => (index, true),
                Err(_) => {
                    // Keep an unreadable index for inspection rather than overwrite it, and do not
                    // sweep the disk against an index that says nothing: the downloads are the
                    // listener's, and are only cleared when we know what owns them.
                    let _ = std::fs::rename(&index_path, root.join("library.json.bad"));
                    (Index::default(), false)
                }
            },
            Err(_) => (Index::default(), true),
        };
        // Mirror first (the open() filter/backfill), so sweep_disk_rust can run verbatim on it:
        // it deletes unowned .opus files, forgets downloads whose file is gone, and drops
        // unused covers (vault covers read from artists/index.json, as in Rust).
        library.songs = index
            .songs
            .into_iter()
            .filter(|rec| safe_id(&rec.hit.video_id))
            .map(|mut rec| {
                if rec.hit.duration.is_none() {
                    rec.hit.duration = rec.duration_secs.map(length_text);
                }
                (rec.hit.video_id.clone(), rec)
            })
            .collect();
        library.albums = index
            .albums
            .into_iter()
            .map(|rec| (rec.page.browse_id.clone(), rec))
            .collect();
        if readable {
            library.sweep_disk_rust();
        }
        // Feed Goose the swept index: songs whose file is missing read downloaded=false there
        // exactly as sweep_disk left them in the mirror (no export unsets the flag later).
        let swept = IndexRef {
            songs: library.songs.values().collect(),
            albums: library.albums.values().collect(),
        };
        let bytes = serde_json::to_vec(&swept).unwrap_or_default();
        match goose_ffi::open_index(library.g.handle, bytes, now_secs() as i64) {
            Some((true, pairs)) => {
                library.g.remember(pairs);
                library.g.started = true;
            }
            // Transport fine but Goose refused the bytes serde accepted: nothing has mutated
            // yet, so the Rust open (same mirror work) is still a safe fallback.
            Some((false, _)) => return Library::open_rust(root),
            None => {
                library.g.failed = true;
                return Library::open_rust(root);
            }
        }
        // Seed Goose's modeled file set (`lib.files` starts empty after a parse): one
        // downloaded() per present file. This bumps the Goose version; the mirror version is
        // ours to bump (sync_mirror), so that is invisible outside.
        let present: Vec<String> = library
            .songs
            .values()
            .filter(|rec| rec.downloaded)
            .map(|rec| rec.hit.video_id.clone())
            .collect();
        for id in present {
            match goose_ffi::seed_downloaded(library.g.handle, id) {
                Some(pairs) => library.g.remember(pairs),
                None => library.goose_lost(),
            }
        }
        // The Rust vault opens exactly as before and stays authoritative for page content and
        // its on-disk files (page JSON does not cross the flat artist exports). Deliberately
        // NOT seeded into the Goose vault: there is no export that loads a standalone vault
        // index into a library's vault slot (v1v_open_index targets standalone slots), and
        // replaying save_artist would collapse saved_at/fetched_at. Consequence: Goose-side
        // refresh_artist is a no-op for artists saved before this launch, and ids_artists is
        // not used for SavedIds (artists come from the Rust vault above).
        library.vault = ArtistVault::open(root.join("artists"));
        library.writer = Some(Writer::start());
        library.sync_mirror();
        library
    }
    // ---- Reading (mirror serves the borrowed references; &self queries ask Goose when cheap)

    pub fn song_saved(&self, id: &str) -> bool {
        if !self.g.failed && self.g.handle != 0 {
            if let Some(gid) = self.g.text2id.get(id) {
                match goose_ffi::song_saved(self.g.handle, *gid) {
                    Some(saved) => return saved,
                    None => return self.song_saved_rust(id),
                }
            }
        }
        self.song_saved_rust(id)
    }

    pub fn album_count(&self) -> usize {
        if !self.g.failed && self.g.handle != 0 {
            if let Some(n) = goose_ffi::album_count(self.g.handle) {
                return n.max(0) as usize;
            }
        }
        self.album_count_rust()
    }

    pub fn song_list(&mut self, ghosts: &HashSet<String>) -> &[String] {
        if self.g_ready() {
            let mut ghost_ids = Vec::with_capacity(ghosts.len());
            let mut resolvable = true;
            for ghost in ghosts {
                match self.g_intern(ghost) {
                    Some(id) => ghost_ids.push(id),
                    None => {
                        // Not a safe text id (or transport just died pre-start): the Rust
                        // ordering over the mirror is the same ordering, so use it.
                        resolvable = false;
                        break;
                    }
                }
            }
            if resolvable {
                match goose_ffi::song_list(self.g.handle, ghost_ids) {
                    Some((texts, pairs)) => {
                        self.g.remember(pairs);
                        self.song_order = texts;
                        let key = (self.version, ghosts.len());
                        self.song_order_key = Some(key);
                        return &self.song_order;
                    }
                    None => {
                        if self.g.started {
                            self.goose_lost();
                        }
                        self.g.failed = true;
                    }
                }
            }
        }
        self.song_list_rust(ghosts)
    }

    pub fn song_hit(&self, id: &str) -> Option<&SongHit> {
        self.song_hit_rust(id)
    }

    pub fn song_hits(&self) -> impl Iterator<Item = &SongHit> {
        self.song_hits_rust()
    }

    pub fn albums(&self) -> Vec<&AlbumRec> {
        self.albums_rust()
    }

    pub fn albums_between(&mut self, from: usize, to: usize) -> Vec<&AlbumRec> {
        if self.g_ready() {
            match goose_ffi::album_order(self.g.handle) {
                Some((texts, pairs)) => {
                    self.g.remember(pairs);
                    self.album_order = texts;
                    self.album_order_key = Some(self.version);
                    let to = to.min(self.album_order.len());
                    let from = from.min(to);
                    return self.album_order[from..to]
                        .iter()
                        .filter_map(|id| self.albums.get(id))
                        .collect();
                }
                None => {
                    if self.g.started {
                        self.goose_lost();
                    }
                    self.g.failed = true;
                }
            }
        }
        self.albums_between_rust(from, to)
    }

    pub fn album_page(&self, id: &str) -> Option<&AlbumPage> {
        self.album_page_rust(id)
    }

    /// The downloaded file for a saved song, when it is there to play. Served from the mirror
    /// plus the real `path.exists()` check exactly as Rust does; Goose's `v1lib_local_ok`
    /// (modeled `lib.files`, seeded at open) is not consulted, because the modeled set cannot
    /// see a file deleted under it during the session.
    pub fn local(&self, id: &str) -> Option<Local> {
        self.local_rust(id)
    }

    // ---- Changing

    pub fn save_song(&mut self, hit: &SongHit, now: Instant) -> Effects {
        if !self.g_ready() {
            return self.save_song_rust(hit, now);
        }
        self.sweep_rust(now);
        match goose_ffi::save_song(
            self.g.handle, hit.clone(), self.g.secs(now), now_secs() as i64,
        ) {
            Some((fx, pairs)) => {
                self.g.started = true;
                self.g.remember(pairs);
                self.limbo.remove(&hit.video_id);
                self.g_changed();
                fx
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.save_song_rust(hit, now)
            }
        }
    }

    pub fn unsave_song(&mut self, id: &str, now: Instant) {
        if !self.g_ready() {
            self.unsave_song_rust(id, now);
            return;
        }
        let held = self
            .songs
            .get(id)
            .is_some_and(|rec| !rec.albums.is_empty());
        let rec = self.songs.get(id).cloned();
        match goose_ffi::unsave_song(self.g.handle, id.to_owned(), self.g.secs(now)) {
            Some(pairs) => {
                self.g.started = true;
                self.g.remember(pairs);
                if !held {
                    if let Some(rec) = rec {
                        self.limbo.insert(id.to_owned(), (rec, now + GRACE));
                    }
                }
                self.g_changed();
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.unsave_song_rust(id, now);
            }
        }
    }

    pub fn save_album(&mut self, page: &AlbumPage, now: Instant) -> Effects {
        if !self.g_ready() {
            return self.save_album_rust(page, now);
        }
        self.sweep_rust(now);
        match goose_ffi::save_album(
            self.g.handle, page.clone(), self.g.secs(now), now_secs() as i64,
        ) {
            Some((fx, pairs)) => {
                self.g.started = true;
                self.g.remember(pairs);
                for track in &page.tracks {
                    self.limbo.remove(&track.video_id);
                }
                self.g_changed();
                fx
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.save_album_rust(page, now)
            }
        }
    }

    pub fn unsave_album(&mut self, id: &str, now: Instant) {
        if !self.g_ready() {
            self.unsave_album_rust(id, now);
            return;
        }
        let Some(album) = self.albums.get(id).cloned() else {
            // Rust returns without changed(): nothing written, nothing synced.
            return;
        };
        let mut orphans: Vec<SongRec> = Vec::new();
        for track in &album.page.tracks {
            if let Some(mut song) = self.songs.get(&track.video_id).cloned() {
                song.albums.retain(|a| a != id);
                if song.albums.is_empty() && !song.direct {
                    orphans.push(song);
                }
            }
        }
        match goose_ffi::unsave_album(self.g.handle, id.to_owned(), self.g.secs(now)) {
            Some(pairs) => {
                self.g.started = true;
                self.g.remember(pairs);
                for rec in orphans {
                    self.limbo
                        .insert(rec.hit.video_id.clone(), (rec, now + GRACE));
                }
                self.g_changed();
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.unsave_album_rust(id, now);
            }
        }
    }

    pub fn save_artist(&mut self, page: &ArtistPage) -> Effects {
        if !self.g_ready() {
            return self.save_artist_rust(page);
        }
        match goose_ffi::save_artist(self.g.handle, page.clone(), now_secs() as i64) {
            Some((fx, pairs)) => {
                self.g.started = true;
                self.g.remember(pairs);
                // The Rust vault owns the page files; Goose owns the cover decision above.
                self.vault.save(page, self.writer.as_ref());
                self.g_changed();
                fx
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.save_artist_rust(page)
            }
        }
    }

    pub fn unsave_artist(&mut self, id: &str) {
        if !self.g_ready() {
            self.unsave_artist_rust(id);
            return;
        }
        match goose_ffi::unsave_artist(self.g.handle, id.to_owned()) {
            Some(pairs) => {
                self.g.started = true;
                self.g.remember(pairs);
                self.vault.remove(id, self.writer.as_ref());
                self.g_changed();
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.unsave_artist_rust(id);
            }
        }
    }

    pub fn refresh_artist(&mut self, page: &ArtistPage) {
        if !self.vault.contains(&page.browse_id) {
            return;
        }
        if self.g_ready() {
            match goose_ffi::refresh_artist(self.g.handle, page.clone(), now_secs() as i64) {
                Some(pairs) => {
                    self.g.started = true;
                    self.g.remember(pairs);
                }
                None => {
                    if self.g.started {
                        self.goose_lost();
                    }
                    self.g.failed = true;
                }
            }
        }
        // As Rust: keep the fresh copy; the id set is unchanged, so no write -- but the
        // mirror version still bumps so cached orderings rebuild. (Goose may not have
        // bumped its own version for a pre-launch artist it was never seeded with.)
        self.vault.refresh(page, self.writer.as_ref());
        self.version += 1;
    }

    pub fn fill_in<'a>(&mut self, hits: impl IntoIterator<Item = &'a SongHit>) {
        if !self.g_ready() {
            self.fill_in_rust(hits);
            return;
        }
        let hits: Vec<SongHit> = hits.into_iter().cloned().collect();
        match goose_ffi::fill_in(self.g.handle, hits.clone()) {
            Some((changed, pairs)) => {
                self.g.started = true;
                self.g.remember(pairs);
                if changed {
                    self.g_changed();
                }
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                // `hits` was consumed into the failed call attempt only on the goose side;
                // replay through the Rust body with what we cloned.
                self.fill_in_rust(&hits);
            }
        }
    }

    pub fn set_length(&mut self, id: &str, text: &str) {
        let applies = self
            .songs
            .get(id)
            .is_some_and(|rec| rec.hit.duration.is_none());
        if !applies || !self.g_ready() {
            self.set_length_rust(id, text);
            return;
        }
        match goose_ffi::set_length(self.g.handle, id.to_owned(), text.to_owned()) {
            Some(pairs) => {
                self.g.started = true;
                self.g.remember(pairs);
                self.g_changed();
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.set_length_rust(id, text);
            }
        }
    }

    // ---- Downloads

    pub fn set_downloading(&mut self, enabled: bool) {
        if self.downloading == enabled {
            return;
        }
        self.downloading = enabled;
        if self.g_ready() {
            match goose_ffi::set_downloading(self.g.handle, enabled) {
                Some(()) => self.g.started = true,
                None => {
                    if self.g.started {
                        self.goose_lost();
                    }
                    self.g.failed = true;
                }
            }
        }
        if !enabled {
            self.inflight.clear();
            self.retry.clear();
        }
    }

    pub fn clear_downloads(&mut self) {
        if !self.g_ready() {
            self.clear_downloads_rust();
            return;
        }
        match goose_ffi::clear_downloads(self.g.handle) {
            Some(()) => {
                self.g.started = true;
                self.inflight.clear();
                self.retry.clear();
                self.limbo.clear();
                if !self.root.as_os_str().is_empty() {
                    let _ = std::fs::remove_dir_all(self.downloads_dir());
                }
                self.g_changed();
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.clear_downloads_rust();
            }
        }
    }

    pub fn resume(&mut self) -> Effects {
        if !self.g_ready() {
            return self.resume_rust();
        }
        match goose_ffi::resume(self.g.handle) {
            Some((fx, pairs)) => {
                self.g.started = true;
                self.g.remember(pairs);
                fx
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.resume_rust()
            }
        }
    }

    pub fn downloaded(&mut self, id: &str, loudness_db: Option<f64>, duration_secs: Option<f64>) {
        if !self.g_ready() {
            self.downloaded_rust(id, loudness_db, duration_secs);
            return;
        }
        // Capture the Rust body's branches from the mirror before Goose moves:
        //  - downloads off: file unwanted (removed), no index write
        //  - saved song: marked downloaded, changed() writes the index
        //  - limbo song: remembered in limbo only, no write
        //  - nobody: file unwanted (removed), no write
        let in_songs = self.songs.contains_key(id);
        let in_limbo = self.limbo.contains_key(id);
        let downloading = self.downloading;
        match goose_ffi::downloaded(self.g.handle, id.to_owned(), loudness_db, duration_secs) {
            Some(pairs) => {
                self.g.started = true;
                self.g.remember(pairs);
                self.inflight.remove(id);
                self.retry.remove(id);
                if !downloading || (!in_songs && !in_limbo) {
                    self.remove_file(id);
                    return;
                }
                if in_limbo {
                    if let Some((rec, _)) = self.limbo.get_mut(id) {
                        rec.downloaded = true;
                        rec.loudness_db = loudness_db.or(rec.loudness_db);
                        rec.duration_secs = duration_secs.or(rec.duration_secs);
                    }
                    return;
                }
                self.g_changed();
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.downloaded_rust(id, loudness_db, duration_secs);
            }
        }
    }

    pub fn download_failed(&mut self, id: &str, now: Instant) {
        if !self.g_ready() {
            self.download_failed_rust(id, now);
            return;
        }
        match goose_ffi::download_failed(self.g.handle, id.to_owned(), self.g.secs(now)) {
            Some(pairs) => {
                self.g.started = true;
                self.g.remember(pairs);
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                self.download_failed_rust(id, now);
            }
        }
    }

    // ---- Time

    /// Mirror-only expiry of limbo files. The in-file tests call this private Rust name;
    /// Goose's own limbo deadlines are driven by the `now` of save/tick calls (there is no
    /// standalone sweep export), and the mirror deadlines are the same instants.
    // `tick` sweeps on its own; only the tests sweep directly.
    #[cfg(test)]
    fn sweep(&mut self, now: Instant) {
        self.sweep_rust(now);
    }

    pub fn tick(&mut self, now: Instant) -> Effects {
        if !self.g_ready() {
            return self.tick_rust(now);
        }
        // Real files first, exactly as Rust tick sweeps before retry jobs.
        self.sweep_rust(now);
        match goose_ffi::tick(self.g.handle, self.g.secs(now)) {
            Some((fx, pairs)) => {
                self.g.started = true;
                self.g.remember(pairs);
                fx
            }
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
                // The mirror sweep above already removed expired limbo files; the Rust tick
                // would only add retry jobs from the mirror retry map (unused under Goose).
                self.tick_rust(now)
            }
        }
    }

    pub fn next_wake(&self) -> Option<Instant> {
        if !self.g.failed && self.g.handle != 0 {
            match goose_ffi::next_wake(self.g.handle) {
                Some(Some(secs)) => return Some(self.g.from_secs(secs)),
                Some(None) => return None,
                None => return self.next_wake_rust(),
            }
        }
        self.next_wake_rust()
    }

    pub fn settle(&mut self) {
        if self.g.failed || self.g.handle == 0 {
            self.settle_rust();
            return;
        }
        // Real limbo files go now (the mirror record), then Goose settles its modeled set.
        self.settle_rust();
        match goose_ffi::settle(self.g.handle) {
            Some(()) => self.g.started = true,
            None => {
                if self.g.started {
                    self.goose_lost();
                }
                self.g.failed = true;
            }
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // Closing the app skips the wait. The writer finishes its queue as it drops.
        self.settle();
        #[cfg(feature = "goose-library")]
        goose_ffi::free_lib(self.g.handle);
    }
}

/// Copy into `song` what `other` (the same song, seen elsewhere) knows and `song` does not: the
/// album and its link, the length, the artist link and the cover. Never overwrites. Says whether
/// anything changed.
pub fn fill_gaps(song: &mut SongHit, other: &SongHit) -> bool {
    if song.video_id != other.video_id {
        return false;
    }
    let before = song.clone();
    if song.album_id.is_none() && other.album_id.is_some() {
        song.album_id = other.album_id.clone();
        song.album = other.album.clone().or(song.album.take());
    }
    if song.album.is_none() {
        song.album = other.album.clone();
    }
    if song.duration.is_none() {
        song.duration = other.duration.clone();
    }
    if song.artist_id.is_none() {
        song.artist_id = other.artist_id.clone();
    }
    if song.artists.is_empty() {
        song.artists = other.artists.clone();
    }
    // Songs saved before each artist's link was kept pick the links up from a fresher copy.
    if song.artist_ids.is_empty() && !other.artist_ids.is_empty() && song.artists == other.artists {
        song.artist_ids = other.artist_ids.clone();
    }
    if song.thumbnail.is_none() {
        song.thumbnail = other.thumbnail.clone();
    }
    *song != before
}

/// A length in seconds as a list shows it: `m:ss`, or `h:mm:ss` past the hour.
pub fn length_text(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_filled_from_a_fresher_copy_and_nothing_is_overwritten() {
        let mut song = hit("a");
        song.album = None;
        song.album_id = None;
        song.duration = None;
        let mut fresher = hit("a");
        fresher.album = Some("Discovery".to_owned());
        fresher.album_id = Some("MPREb_disc".to_owned());
        fresher.duration = Some("5:20".to_owned());
        fresher.title = "Another title".to_owned();
        assert!(fill_gaps(&mut song, &fresher));
        assert_eq!(song.album.as_deref(), Some("Discovery"));
        assert_eq!(song.album_id.as_deref(), Some("MPREb_disc"));
        assert_eq!(song.duration.as_deref(), Some("5:20"));
        assert_eq!(song.title, "Song a");
        assert!(
            !fill_gaps(&mut song, &fresher),
            "a second pass changes nothing"
        );
        assert!(
            !fill_gaps(&mut song, &hit("b")),
            "another song is never used"
        );
    }

    #[test]
    fn a_saved_song_learns_its_album_and_length() {
        let mut library = Library::in_memory();
        let mut bare = hit("a");
        bare.album = None;
        bare.album_id = None;
        bare.duration = None;
        let _ = library.save_song(&bare, Instant::now());
        let mut fresher = bare.clone();
        fresher.album = Some("Discovery".to_owned());
        fresher.album_id = Some("MPREb_disc".to_owned());
        library.fill_in([&fresher]);
        library.set_length("a", "4:01");
        let saved = library.song_hit("a").unwrap();
        assert_eq!(saved.album_id.as_deref(), Some("MPREb_disc"));
        assert_eq!(saved.duration.as_deref(), Some("4:01"));
    }

    #[test]
    fn lengths_read_like_the_lists() {
        assert_eq!(length_text(338.0), "5:38");
        assert_eq!(length_text(59.6), "1:00");
        assert_eq!(length_text(3723.0), "1:02:03");
    }

    fn hit(id: &str) -> SongHit {
        SongHit {
            video_id: id.to_owned(),
            title: format!("Song {id}"),
            artists: vec!["Someone".to_owned()],
            album: None,
            duration: Some("3:00".to_owned()),
            thumbnail: Some(format!("https://example.test/{id}")),
            artist_id: None,
            album_id: None,
            artist_ids: Vec::new(),
        }
    }

    fn album(id: &str, tracks: &[&str]) -> AlbumPage {
        AlbumPage {
            browse_id: id.to_owned(),
            title: "An Album".to_owned(),
            tracks: tracks.iter().map(|t| hit(t)).collect(),
            ..AlbumPage::default()
        }
    }

    /// A library that behaves as if it had a disk, without one: an empty `root` would stop jobs
    /// from being made, so give it a name that is never touched (no writer is attached).
    fn library() -> Library {
        let mut library = Library::in_memory();
        library.root = PathBuf::from("v1-test-root-never-written");
        library
    }

    #[test]
    fn saving_a_song_starts_one_download_and_marks_it_saved() {
        let mut lib = library();
        let now = Instant::now();
        let fx = lib.save_song(&hit("aaa"), now);
        assert_eq!(fx.downloads.len(), 1);
        assert!(lib.song_saved("aaa") && lib.ids().songs.contains("aaa"));
        let again = lib.save_song(&hit("aaa"), now);
        assert!(
            again.downloads.is_empty(),
            "already saved, already downloading"
        );
    }

    #[test]
    fn saving_again_within_a_minute_restores_without_a_second_download() {
        let mut lib = library();
        let t0 = Instant::now();
        lib.save_song(&hit("aaa"), t0);
        lib.downloaded("aaa", Some(1.0), Some(180.0));
        lib.unsave_song("aaa", t0);
        assert!(!lib.song_saved("aaa"), "gone from the collection at once");
        assert!(lib.next_wake().is_some(), "but its file is waiting");
        let fx = lib.save_song(&hit("aaa"), t0 + Duration::from_secs(59));
        assert!(
            fx.downloads.is_empty(),
            "the file was kept, so nothing is fetched"
        );
        assert!(lib.songs["aaa"].downloaded);
        assert!(lib.next_wake().is_none());
    }

    #[test]
    fn saving_after_the_minute_downloads_afresh() {
        let mut lib = library();
        let t0 = Instant::now();
        lib.save_song(&hit("aaa"), t0);
        lib.downloaded("aaa", None, None);
        lib.unsave_song("aaa", t0);
        // No tick ran in between: saving still honours the deadline.
        let fx = lib.save_song(&hit("aaa"), t0 + Duration::from_secs(61));
        assert_eq!(fx.downloads.len(), 1);
        assert!(!lib.songs["aaa"].downloaded);
    }

    #[test]
    fn closing_skips_the_wait() {
        let mut lib = library();
        let now = Instant::now();
        lib.save_song(&hit("aaa"), now);
        lib.unsave_song("aaa", now);
        lib.settle();
        assert!(lib.next_wake().is_none());
    }

    #[test]
    fn an_album_saves_its_songs_and_unsaving_it_takes_back_only_those() {
        let mut lib = library();
        let now = Instant::now();
        lib.save_song(&hit("b"), now); // saved on its own as well
        let fx = lib.save_album(&album("MPREb_x", &["a", "b", "c"]), now);
        assert_eq!(fx.downloads.len(), 2, "b was already on its way");
        assert!(
            ["a", "b", "c"].iter().all(|id| lib.songs.contains_key(*id)),
            "all downloaded"
        );
        assert!(
            !lib.song_saved("a") && !lib.song_saved("c"),
            "but not liked"
        );
        assert!(lib.song_saved("b"), "b was liked on its own too");
        assert!(lib.ids().albums.contains("MPREb_x"));

        lib.unsave_album("MPREb_x", now);
        assert!(!lib.songs.contains_key("a") && !lib.songs.contains_key("c"));
        assert!(lib.song_saved("b"), "b was liked on its own too");
        assert!(!lib.ids().albums.contains("MPREb_x"));
    }

    #[test]
    fn album_songs_are_not_in_the_songs_list() {
        let mut lib = library();
        let now = Instant::now();
        lib.save_album(&album("one", &["a", "b"]), now);
        assert!(lib.song_list(&HashSet::new()).is_empty());
        assert!(lib.ids().songs.is_empty());
        lib.save_song(&hit("a"), now);
        assert_eq!(lib.song_list(&HashSet::new()), ["a".to_owned()]);
    }

    #[test]
    fn a_song_on_two_saved_albums_stays_until_both_go() {
        let mut lib = library();
        let now = Instant::now();
        lib.save_album(&album("one", &["a"]), now);
        lib.save_album(&album("two", &["a"]), now);
        lib.unsave_album("one", now);
        assert!(lib.songs.contains_key("a"));
        lib.unsave_album("two", now);
        assert!(!lib.songs.contains_key("a"));
    }

    #[test]
    fn unliking_a_song_keeps_it_while_a_saved_album_holds_it() {
        let mut lib = library();
        let t0 = Instant::now();
        lib.save_album(&album("one", &["a"]), t0);
        lib.save_song(&hit("a"), t0);
        lib.downloaded("a", None, None);
        lib.unsave_song("a", t0);
        assert!(!lib.song_saved("a"), "no longer liked");
        assert!(lib.songs["a"].downloaded, "file kept for the album");
        assert!(lib.next_wake().is_none(), "nothing waiting to be removed");
        lib.sweep(t0 + Duration::from_secs(61));
        assert!(lib.songs.contains_key("a"));
        lib.unsave_album("one", t0);
        assert!(
            lib.next_wake().is_some(),
            "now nothing holds it: it waits to go"
        );
    }

    #[test]
    fn unliking_an_album_keeps_songs_that_are_liked() {
        let mut lib = library();
        let now = Instant::now();
        lib.save_song(&hit("a"), now);
        lib.save_album(&album("one", &["a"]), now);
        lib.unsave_album("one", now);
        assert!(lib.song_saved("a") && lib.songs.contains_key("a"));
    }

    #[test]
    fn songs_just_unsaved_stay_listed_only_for_the_reader_who_asks_for_them() {
        let mut lib = library();
        let now = Instant::now();
        lib.save_song(&hit("a"), now);
        lib.save_song(&hit("b"), now);
        lib.unsave_song("a", now);
        assert_eq!(lib.song_list(&HashSet::new()).len(), 1);
        let ghosts: HashSet<String> = ["a".to_owned()].into();
        assert_eq!(lib.song_list(&ghosts).len(), 2);
    }

    #[test]
    fn a_failed_download_is_retried_later_and_a_finished_one_is_not() {
        let mut lib = library();
        let t0 = Instant::now();
        lib.save_song(&hit("a"), t0);
        lib.download_failed("a", t0);
        assert!(
            lib.tick(t0 + Duration::from_secs(10)).downloads.is_empty(),
            "too soon"
        );
        assert_eq!(
            lib.tick(t0 + RETRY_FIRST + Duration::from_secs(1))
                .downloads
                .len(),
            1
        );
        lib.downloaded("a", None, None);
        assert!(lib
            .tick(t0 + Duration::from_secs(99_999))
            .downloads
            .is_empty());
    }

    #[test]
    fn a_download_finishing_for_a_song_nobody_wants_is_not_kept() {
        let mut lib = library();
        let t0 = Instant::now();
        lib.save_song(&hit("a"), t0);
        lib.unsave_song("a", t0);
        lib.sweep(t0 + Duration::from_secs(61));
        lib.downloaded("a", None, None);
        assert!(!lib.song_saved("a"));
    }
}
