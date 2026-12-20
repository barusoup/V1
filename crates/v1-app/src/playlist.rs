// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! The order of songs: what is playing, what is up next, and what played before it.
//!
//! This holds the rules and no playback, so every transition can be tested without audio or the
//! network. The screen calls into it and then starts or stops the player to match.
//!
//! The rules:
//! - Moving forward (Next, a pick from a list, or the end of a song) files the song that was
//!   playing into the history. Only a song that actually started is filed.
//! - Going back takes the newest history entry and files the song being left at the front of the
//!   queue, so Next walks back to it and the queue keeps its order.
//! - Back restarts the current song instead when it is past its first few seconds, or when there
//!   is no history.
//! - A load can be superseded before it starts. A skipped song is dropped. A song that was being
//!   loaded by going back returns to the history, and one loaded forward returns to the queue
//!   when a back takes over, so nothing is lost by pressing buttons quickly.
//! - A song that fails to load is dropped without being filed, because it never played.

use std::collections::{HashSet, VecDeque};

use rand::Rng;
use yt_client::SongHit;

/// Songs kept in the history. Older ones fall off the front.
pub const HISTORY_LIMIT: usize = 100;

/// Where the current run of playback was started from, when it came from a parent collection's
/// own play button. This is deliberately not derived from the current song's album or playlists it
/// belongs to: playing a song from an album by another route must not light up that album's button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Album(String),
    Playlist(String),
}

/// Which way a song is being loaded. It decides where the song that was playing goes once the
/// new one starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Back,
}

/// An artist radio run: every song in the artist's discography, picked at random, once each.
///
/// The screen fetches the album pages in the background and feeds their tracks in as they arrive,
/// so a large discography starts playing at once and fills in while the first songs play. Only a
/// set of song ids is kept to drop duplicates; the pool holds each song once, and picking the next
/// one is a swap-remove, so a big discography costs no ordering work up front.
#[derive(Debug, Default)]
pub struct Radio {
    pub artist_id: String,
    pub name: String,
    /// Album pages not asked for yet.
    albums_to_request: VecDeque<String>,
    /// Album pages asked for and not answered yet.
    albums_pending: HashSet<String>,
    /// Songs found but not played yet.
    pool: Vec<SongHit>,
    /// Every song id seen in this run, so a track on several albums is only played once.
    seen: HashSet<String>,
    /// The next song, picked and set aside so its stream can be resolved before it plays.
    upcoming: Option<SongHit>,
}

impl Radio {
    fn pick(&mut self) -> Option<SongHit> {
        let len = self.pool.len();
        if len == 0 {
            return None;
        }
        let index = rand::thread_rng().gen_range(0..len);
        Some(self.pool.swap_remove(index))
    }

    fn add(&mut self, hits: impl IntoIterator<Item = SongHit>) -> usize {
        let mut added = 0;
        for hit in hits {
            if self.seen.insert(hit.video_id.clone()) {
                self.pool.push(hit);
                added += 1;
            }
        }
        added
    }

    /// True while any album page for this run is still to ask for or still on its way.
    pub fn is_fetching(&self) -> bool {
        !self.albums_to_request.is_empty() || !self.albums_pending.is_empty()
    }

    pub fn in_flight(&self) -> usize {
        self.albums_pending.len()
    }

    fn next_album_request(&mut self) -> Option<String> {
        let id = self.albums_to_request.pop_front()?;
        self.albums_pending.insert(id.clone());
        Some(id)
    }

    fn album_finished(&mut self, id: &str) -> bool {
        self.albums_pending.remove(id)
    }

    pub fn upcoming(&self) -> Option<&SongHit> {
        self.upcoming.as_ref()
    }

    /// Whether the radio has another song ready to play now.
    pub fn has_next(&self) -> bool {
        self.upcoming.is_some() || !self.pool.is_empty()
    }
}

#[derive(Debug, Default)]
pub struct Playlist {
    /// Up next, in order.
    pub queue: VecDeque<SongHit>,
    /// What played before the current song, oldest first. Back takes from the end.
    pub history: VecDeque<SongHit>,
    /// The song that is audible, once it has started.
    pub current: Option<SongHit>,
    /// A song asked for and not yet started.
    loading: Option<(SongHit, Direction)>,
    /// When on, moving forward picks a random song from the queue instead of its head. The
    /// queue itself stays in its own order, so turning this off restores the normal run.
    pub shuffle: bool,
    /// The artist radio run that has taken over the queue, when one is active.
    pub radio: Option<Radio>,
    /// The album or playlist whose own play button started this run, while it is still the source
    /// playback is following. Any unrelated pick clears it; Next, Back and end-of-song keep it.
    origin: Option<Origin>,
    /// How many of the newest history entries belong to `origin`; going back past them leaves it.
    origin_history: usize,
    /// True until the origin's first song has actually started, when any current song is still
    /// from the previous run and must not be counted as part of this origin's history.
    origin_fresh: bool,
}

impl Playlist {
    /// The video id of the song being loaded, so a backend reply can be matched to it.
    pub fn loading_id(&self) -> Option<&str> {
        self.loading.as_ref().map(|(hit, _)| hit.video_id.as_str())
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// The browse id of the artist whose radio is active, if any.
    pub fn radio_artist(&self) -> Option<&str> {
        self.radio.as_ref().map(|radio| radio.artist_id.as_str())
    }

    pub fn radio_is_for(&self, artist_id: &str) -> bool {
        self.radio_artist() == Some(artist_id)
    }

    pub fn radio_add_tracks(&mut self, hits: &[SongHit]) -> usize {
        self.radio
            .as_mut()
            .map_or(0, |radio| radio.add(hits.iter().cloned()))
    }

    pub fn radio_album_finished(&mut self, id: &str) -> bool {
        self.radio
            .as_mut()
            .is_some_and(|radio| radio.album_finished(id))
    }

    pub fn radio_next_album_request(&mut self) -> Option<String> {
        self.radio.as_mut()?.next_album_request()
    }

    pub fn radio_in_flight(&self) -> usize {
        self.radio.as_ref().map_or(0, Radio::in_flight)
    }

    #[cfg(test)]
    pub fn radio_is_fetching(&self) -> bool {
        self.radio.as_ref().is_some_and(Radio::is_fetching)
    }

    pub fn radio_upcoming(&self) -> Option<&SongHit> {
        self.radio.as_ref().and_then(Radio::upcoming)
    }

    /// Whether moving forward has a song ready now: the queue head, or a radio song.
    pub fn has_next(&self) -> bool {
        match &self.radio {
            Some(radio) => radio.has_next(),
            None => !self.queue.is_empty(),
        }
    }

    /// True when a radio has no songs left and no more albums to fetch, so it is over.
    pub fn radio_exhausted(&self) -> bool {
        self.radio
            .as_ref()
            .is_some_and(|radio| !radio.has_next() && !radio.is_fetching())
    }

    pub fn end_radio(&mut self) {
        self.radio = None;
    }

    /// Playback of a parent collection ran out with nothing else queued: its button goes idle.
    pub fn end_origin(&mut self) {
        self.clear_origin();
    }

    /// The parent album or playlist this run is playing from, if any.
    pub fn origin(&self) -> Option<&Origin> {
        self.origin.as_ref()
    }

    fn clear_origin(&mut self) {
        self.origin = None;
        self.origin_history = 0;
        self.origin_fresh = false;
    }

    /// Replace the queue with an artist radio. `songs` are the tracks already known and `albums`
    /// are album page ids to fetch; their tracks are fed in later with [`Self::radio_add_tracks`].
    /// Returns the first song to load, when one is already known.
    pub fn start_radio(
        &mut self,
        artist_id: String,
        name: String,
        songs: Vec<SongHit>,
        albums: Vec<String>,
    ) -> Option<SongHit> {
        self.cancel(Direction::Forward);
        self.queue.clear();
        let mut radio = Radio {
            artist_id,
            name,
            ..Radio::default()
        };
        radio.add(songs);
        let mut seen_albums = HashSet::new();
        for id in albums {
            if seen_albums.insert(id.clone()) {
                radio.albums_to_request.push_back(id);
            }
        }
        self.radio = Some(radio);
        self.clear_origin();
        self.advance()
    }

    /// Fill in what the songs here are missing from fresher copies of them (see
    /// [`crate::library::fill_gaps`]): the queue, the history, and the current and loading song.
    pub fn fill_in<'a>(&mut self, hits: impl IntoIterator<Item = &'a SongHit>) {
        let by_id: std::collections::HashMap<&str, &SongHit> = hits
            .into_iter()
            .map(|hit| (hit.video_id.as_str(), hit))
            .collect();
        if by_id.is_empty() {
            return;
        }
        let songs = self
            .queue
            .iter_mut()
            .chain(self.history.iter_mut())
            .chain(self.current.as_mut())
            .chain(self.loading.as_mut().map(|(hit, _)| hit))
            .chain(
                self.radio
                    .iter_mut()
                    .flat_map(|radio| radio.pool.iter_mut().chain(radio.upcoming.iter_mut())),
            );
        for song in songs {
            if let Some(other) = by_id.get(song.video_id.as_str()) {
                crate::library::fill_gaps(song, other);
            }
        }
    }

    /// The song being loaded, so the bar can show its details before it starts.
    pub fn loading_song(&self) -> Option<&SongHit> {
        self.loading.as_ref().map(|(hit, _)| hit)
    }

    /// Play `results[index]`. The songs after it become the queue. Returns the song to load.
    pub fn play_from(&mut self, results: &[SongHit], index: usize) -> Option<SongHit> {
        self.play_from_as(results, index, None)
    }

    /// Play `results[index]` as a run sourced from `origin`: that parent's button started it. The
    /// songs after it become the queue in their existing order. Returns the first song to load.
    pub fn play_from_as(
        &mut self,
        results: &[SongHit],
        index: usize,
        origin: Option<Origin>,
    ) -> Option<SongHit> {
        let hit = results.get(index)?.clone();
        self.cancel(Direction::Forward);
        self.radio = None;
        let fresh = origin.is_some();
        self.origin = origin;
        self.origin_history = 0;
        self.origin_fresh = fresh;
        self.queue = results[index + 1..].iter().cloned().collect();
        Some(self.begin(hit, Direction::Forward))
    }

    /// Repeat the whole queue of an origin run without losing its source or the history that
    /// belongs to it. Used only by the queue-repeat loop at the natural end of a run.
    pub fn replay_origin(&mut self, songs: &[SongHit], origin: Origin) -> Option<SongHit> {
        let keep = self.origin_history;
        let hit = self.play_from_as(songs, 0, Some(origin))?;
        self.origin_history = keep;
        self.origin_fresh = false;
        Some(hit)
    }

    /// Play one song on its own, as a single pick from a search: the queue is left as it is.
    pub fn play_one(&mut self, hit: SongHit) -> SongHit {
        self.cancel(Direction::Forward);
        self.radio = None;
        self.clear_origin();
        self.begin(hit, Direction::Forward)
    }

    /// Next: skip whatever is loading and take the head of the queue.
    pub fn next(&mut self) -> Option<SongHit> {
        self.cancel(Direction::Forward);
        self.advance()
    }

    /// Pick the queue entry at `index`; the entries before it are skipped. The chosen song is
    /// played even while shuffle is on, so picking a queued song always plays that song.
    pub fn skip_to(&mut self, index: usize) -> Option<SongHit> {
        if index >= self.queue.len() {
            return None;
        }
        self.cancel(Direction::Forward);
        for _ in 0..index {
            self.queue.pop_front();
        }
        let hit = self.queue.pop_front()?;
        Some(self.begin(hit, Direction::Forward))
    }

    /// Add a song to the end of the queue. Nothing starts: the queue only waits for Next.
    pub fn enqueue(&mut self, hit: SongHit) {
        self.queue.push_back(hit);
    }

    /// Take the queue entry at `index` out of the queue, so it will not play.
    pub fn remove_queued(&mut self, index: usize) -> Option<SongHit> {
        self.queue.remove(index)
    }

    /// Move the queue entry at `from` so it ends up at `to`; the others keep their order.
    pub fn move_queued(&mut self, from: usize, to: usize) {
        let len = self.queue.len();
        if from == to || from >= len || to >= len {
            return;
        }
        if let Some(hit) = self.queue.remove(from) {
            self.queue.insert(to, hit);
        }
    }

    /// Back to the previous song. `None` means there is nothing to go back to, or the current song
    /// is far enough in that it should restart: the caller restarts it.
    pub fn back(&mut self, past_start: bool) -> Option<SongHit> {
        self.cancel(Direction::Back);
        if past_start || self.history.is_empty() {
            return None;
        }
        let hit = self.history.pop_back()?;
        if self.origin.is_some() {
            if self.origin_history > 0 {
                self.origin_history -= 1;
            } else {
                // The previous song came from before this origin's run began.
                self.clear_origin();
            }
        }
        Some(self.begin(hit, Direction::Back))
    }

    /// The song at `video_id` has started, so it becomes current and the song it replaces is filed.
    /// Returns the song, or `None` when that load was superseded.
    pub fn started(&mut self, video_id: &str) -> Option<SongHit> {
        if self.loading_id() != Some(video_id) {
            return None;
        }
        let (hit, direction) = self.loading.take()?;
        if let Some(old) = self.current.replace(hit.clone()) {
            match direction {
                Direction::Forward => {
                    let belongs = self.origin.is_some() && !self.origin_fresh;
                    self.file(old);
                    if belongs {
                        self.origin_history += 1;
                    }
                }
                Direction::Back => {
                    // Radio owns the queue: going back replays an earlier song without putting one
                    // into the queue that would outlive the radio run.
                    if self.radio.is_none() {
                        self.queue.push_front(old);
                    }
                }
            }
        }
        self.origin_fresh = false;
        Some(hit)
    }

    /// The load for `video_id` failed, so the song is dropped. Returns whether it was the one
    /// loading; a reply for a superseded load is ignored.
    pub fn load_failed(&mut self, video_id: &str) -> bool {
        if self.loading_id() == Some(video_id) {
            self.loading = None;
            // A failed first load never became an origin run, and there is no song of that origin
            // to resume. (A later song failing leaves the run and its paused current song intact.)
            if self.origin_fresh {
                self.clear_origin();
            }
            true
        } else {
            false
        }
    }

    /// The current song ended and nothing is loading: file it and move on to the queue head.
    pub fn finished(&mut self) -> Option<SongHit> {
        if let Some(old) = self.current.take() {
            let belongs = self.origin.is_some() && !self.origin_fresh;
            self.file(old);
            if belongs {
                self.origin_history += 1;
            }
            self.origin_fresh = false;
        }
        self.next()
    }

    /// Playback stopped on its own (the stream failed mid-song). The song is not filed.
    pub fn stopped(&mut self) {
        self.current = None;
        self.clear_origin();
    }

    fn begin(&mut self, hit: SongHit, direction: Direction) -> SongHit {
        self.loading = Some((hit.clone(), direction));
        hit
    }

    fn advance(&mut self) -> Option<SongHit> {
        if self.radio.is_some() {
            let picked = {
                let radio = self.radio.as_mut().expect("radio checked");
                let hit = match radio.upcoming.take() {
                    Some(hit) => Some(hit),
                    None => radio.pick(),
                };
                if hit.is_some() {
                    // Pick the following song now, so its stream can resolve while this one plays.
                    radio.upcoming = radio.pick();
                }
                hit
            };
            return match picked {
                Some(hit) => Some(self.begin(hit, Direction::Forward)),
                None => {
                    if self
                        .radio
                        .as_ref()
                        .is_some_and(|radio| !radio.is_fetching())
                    {
                        self.radio = None;
                    }
                    None
                }
            };
        }
        let hit = if self.shuffle {
            let len = self.queue.len();
            if len == 0 {
                return None;
            }
            let index = rand::thread_rng().gen_range(0..len);
            self.queue.remove(index)?
        } else {
            self.queue.pop_front()?
        };
        Some(self.begin(hit, Direction::Forward))
    }

    /// Undo a load that has not started, because the user moved on before it did.
    fn cancel(&mut self, incoming: Direction) {
        let Some((hit, direction)) = self.loading.take() else {
            return;
        };
        match (direction, incoming) {
            (Direction::Forward, Direction::Forward) => {}
            (Direction::Forward, Direction::Back) => self.queue.push_front(hit),
            (Direction::Back, _) => self.history.push_back(hit),
        }
    }

    fn file(&mut self, hit: SongHit) {
        self.history.push_back(hit);
        while self.history.len() > HISTORY_LIMIT {
            self.history.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> SongHit {
        SongHit {
            video_id: id.to_owned(),
            title: id.to_owned(),
            artists: Vec::new(),
            album: None,
            duration: None,
            thumbnail: None,
            artist_id: None,
            album_id: None,
            artist_ids: Vec::new(),
        }
    }

    fn ids(songs: &VecDeque<SongHit>) -> Vec<&str> {
        songs.iter().map(|hit| hit.video_id.as_str()).collect()
    }

    /// Play a list of songs starting at `a`, and let it start: the usual opening.
    fn playing(list: &[&str]) -> Playlist {
        let results: Vec<SongHit> = list.iter().map(|id| song(id)).collect();
        let mut playlist = Playlist::default();
        let first = playlist.play_from(&results, 0).expect("first song");
        assert!(playlist.started(&first.video_id).is_some());
        playlist
    }

    fn load(playlist: &mut Playlist, hit: Option<SongHit>) {
        let hit = hit.expect("a song to load");
        assert!(playlist.started(&hit.video_id).is_some());
    }

    #[test]
    fn next_files_the_song_that_was_playing() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["c"]);
    }

    #[test]
    fn back_goes_to_the_previous_song_and_next_returns_to_the_one_left() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);

        let hit = playlist.back(false);
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(playlist.history.is_empty());
        assert_eq!(ids(&playlist.queue), ["b", "c"]);

        let hit = playlist.next();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["c"]);
    }

    #[test]
    fn back_restarts_when_the_song_is_past_its_start() {
        let mut playlist = playing(&["a", "b"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        assert!(playlist.back(true).is_none());
        assert!(!playlist.is_loading());
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
    }

    #[test]
    fn back_with_no_history_restarts() {
        let mut playlist = playing(&["a", "b"]);
        assert!(playlist.back(false).is_none());
        assert!(!playlist.is_loading());
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert_eq!(ids(&playlist.queue), ["b"]);
    }

    #[test]
    fn a_playlist_pick_files_the_current_song_too() {
        let results: Vec<SongHit> = ["a", "b", "c", "d"].iter().map(|id| song(id)).collect();
        let mut playlist = playing(&["a"]);
        let hit = playlist.play_from(&results, 2).expect("c");
        load(&mut playlist, Some(hit));
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "c");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["d"]);
    }

    #[test]
    fn skipping_a_queue_entry_drops_the_ones_before_it() {
        let mut playlist = playing(&["a", "b", "c", "d"]);
        let hit = playlist.skip_to(1);
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "c");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["d"]);
    }

    #[test]
    fn next_while_loading_skips_the_loading_song() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        assert_eq!(hit.map(|hit| hit.video_id), Some("b".to_owned()));
        let hit = playlist.next();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "c");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert!(playlist.queue.is_empty());
    }

    #[test]
    fn back_while_loading_forward_returns_the_pending_song_to_the_queue() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        // `c` is loading forward: it has left the queue but has not started.
        let hit = playlist.next();
        assert_eq!(hit.map(|hit| hit.video_id), Some("c".to_owned()));
        // Going back takes over: `c` returns to the queue and `a` loads from the history.
        let hit = playlist.back(false);
        assert_eq!(hit.map(|hit| hit.video_id), Some("a".to_owned()));
        assert_eq!(ids(&playlist.queue), ["c"]);
        load(&mut playlist, Some(song("a")));
        // `b`, which was playing, goes to the front of the queue so Next returns to it.
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert_eq!(ids(&playlist.queue), ["b", "c"]);
        assert!(playlist.history.is_empty());
    }

    #[test]
    fn repeated_back_while_loading_asks_for_the_same_song_again() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        let hit = playlist.next();
        load(&mut playlist, hit);
        // History is a and b, c is playing. Back asks for b.
        let hit = playlist.back(false);
        assert_eq!(hit.map(|hit| hit.video_id), Some("b".to_owned()));
        // Back again before b has started: b returns to the history and is asked for again,
        // so the same song is loaded and nothing is lost.
        let hit = playlist.back(false);
        assert_eq!(hit.map(|hit| hit.video_id), Some("b".to_owned()));
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(playlist.loading_id(), Some("b"));
    }

    #[test]
    fn a_reply_for_a_superseded_load_is_ignored() {
        let mut playlist = playing(&["a", "b", "c"]);
        let _ = playlist.next(); // `b` loading
        let _ = playlist.next(); // `c` loading, `b` skipped
        assert!(playlist.started("b").is_none());
        assert!(!playlist.load_failed("b"));
        assert_eq!(playlist.loading_id(), Some("c"));
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
    }

    #[test]
    fn a_failed_load_is_dropped_and_not_filed() {
        let mut playlist = playing(&["a", "b", "c"]);
        let _ = playlist.next(); // `b` loading
        assert!(playlist.load_failed("b"));
        assert!(!playlist.is_loading());
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(playlist.history.is_empty());
        assert_eq!(ids(&playlist.queue), ["c"]);
    }

    #[test]
    fn moving_a_queue_entry_reorders_the_queue_and_keeps_the_rest() {
        let mut playlist = playing(&["a", "b", "c", "d"]);
        playlist.move_queued(0, 2);
        assert_eq!(ids(&playlist.queue), ["c", "d", "b"]);
        playlist.move_queued(2, 0);
        assert_eq!(ids(&playlist.queue), ["b", "c", "d"]);
        // Out of range, or no move: nothing changes.
        playlist.move_queued(0, 9);
        playlist.move_queued(1, 1);
        assert_eq!(ids(&playlist.queue), ["b", "c", "d"]);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
    }

    #[test]
    fn enqueueing_appends_and_leaves_the_playing_song_alone() {
        let mut playlist = playing(&["a", "b"]);
        playlist.enqueue(song("c"));
        assert_eq!(ids(&playlist.queue), ["b", "c"]);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(!playlist.is_loading());
    }

    #[test]
    fn removing_a_queue_entry_leaves_the_playing_song_alone() {
        let mut playlist = playing(&["a", "b", "c"]);
        let removed = playlist.remove_queued(0).expect("b");
        assert_eq!(removed.video_id, "b");
        assert_eq!(ids(&playlist.queue), ["c"]);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(playlist.history.is_empty());
        assert!(playlist.remove_queued(5).is_none());
    }

    #[test]
    fn finishing_with_an_empty_queue_files_the_song_and_stops() {
        let mut playlist = playing(&["a"]);
        assert!(playlist.finished().is_none());
        assert!(playlist.current.is_none());
        assert_eq!(ids(&playlist.history), ["a"]);
        // Back can still reach it.
        let hit = playlist.back(false);
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
    }

    #[test]
    fn playing_one_search_result_leaves_the_queue_alone() {
        let mut playlist = playing(&["a", "b"]);
        playlist.enqueue(song("q"));
        let hit = playlist.play_one(song("s"));
        assert!(playlist.started(&hit.video_id).is_some());
        assert_eq!(ids(&playlist.queue), ["b", "q"]);
    }

    #[test]
    fn finishing_moves_on_to_the_queue() {
        let mut playlist = playing(&["a", "b"]);
        let hit = playlist.finished();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
    }

    #[test]
    fn a_failure_mid_song_does_not_file_it() {
        let mut playlist = playing(&["a", "b"]);
        playlist.stopped();
        assert!(playlist.current.is_none());
        assert!(playlist.history.is_empty());
    }

    #[test]
    fn history_is_capped() {
        let list: Vec<String> = (0..HISTORY_LIMIT + 5).map(|i| format!("s{i}")).collect();
        let refs: Vec<&str> = list.iter().map(String::as_str).collect();
        let mut playlist = playing(&refs[..1]);
        for id in &refs[1..] {
            playlist.queue.push_back(song(id));
        }
        for _ in 1..refs.len() {
            let hit = playlist.next();
            load(&mut playlist, hit);
        }
        // 104 songs were filed; the oldest four fell off.
        assert_eq!(playlist.history.len(), HISTORY_LIMIT);
        assert_eq!(playlist.history.front().unwrap().video_id, "s4");
    }

    #[test]
    fn shuffle_picks_from_the_queue_without_reordering_it() {
        let mut playlist = playing(&["a", "b", "c", "d"]);
        playlist.shuffle = true;
        let hit = playlist.next().expect("one of the queue");
        let picked = hit.video_id.clone();
        load(&mut playlist, Some(hit));
        let expected: Vec<&str> = ["b", "c", "d"]
            .into_iter()
            .filter(|id| *id != picked)
            .collect();
        assert_eq!(ids(&playlist.queue), expected);
        // Turning shuffle off restores the queue's own chronological order.
        playlist.shuffle = false;
        let next = playlist.next().expect("the head");
        assert_eq!(next.video_id, expected[0]);
    }

    #[test]
    fn shuffle_plays_every_queued_song_once() {
        let mut playlist = playing(&["a", "b", "c", "d", "e"]);
        playlist.shuffle = true;
        let mut played = vec![playlist.current.as_ref().unwrap().video_id.clone()];
        while let Some(hit) = playlist.next() {
            played.push(hit.video_id.clone());
            load(&mut playlist, Some(hit));
        }
        played.sort();
        assert_eq!(played, ["a", "b", "c", "d", "e"]);
        assert!(playlist.queue.is_empty());
    }

    #[test]
    fn skipping_to_a_queue_entry_plays_that_song_even_with_shuffle_on() {
        let mut playlist = playing(&["a", "b", "c", "d"]);
        playlist.shuffle = true;
        let hit = playlist.skip_to(1).expect("c");
        load(&mut playlist, Some(hit));
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "c");
        assert_eq!(ids(&playlist.queue), ["d"]);
    }

    #[test]
    fn radio_replaces_the_queue_plays_every_song_once_and_ends() {
        let mut playlist = playing(&["old", "queued"]);
        playlist.enqueue(song("extra"));
        let songs = vec![song("a"), song("b"), song("c")];
        let first = playlist
            .start_radio("UC1".into(), "Artist".into(), songs, Vec::new())
            .expect("first song");
        assert!(playlist.queue.is_empty());
        let mut played = Vec::new();
        load(&mut playlist, Some(first));
        played.push(playlist.current.as_ref().unwrap().video_id.clone());
        while let Some(hit) = playlist.next() {
            load(&mut playlist, Some(hit));
            played.push(playlist.current.as_ref().unwrap().video_id.clone());
        }
        played.sort();
        assert_eq!(played, ["a", "b", "c"]);
        assert!(playlist.radio.is_none());
    }

    #[test]
    fn radio_waits_for_album_tracks_and_drops_duplicates() {
        let mut playlist = Playlist::default();
        let first = playlist
            .start_radio(
                "UC1".into(),
                "Artist".into(),
                vec![song("a")],
                vec!["MPRE1".into()],
            )
            .expect("first song");
        load(&mut playlist, Some(first));
        // Nothing else is known yet: the radio waits for the album page instead of ending.
        assert!(playlist.next().is_none());
        assert!(playlist.radio_is_fetching());
        assert_eq!(
            playlist.radio_next_album_request().as_deref(),
            Some("MPRE1")
        );
        assert_eq!(
            playlist.radio_add_tracks(&[song("a"), song("b"), song("c")]),
            2,
            "a is already in the run"
        );
        let second = playlist.next().expect("second song");
        let second_id = second.video_id.clone();
        assert!(second_id == "b" || second_id == "c");
        load(&mut playlist, Some(second));
        let third = playlist.next().expect("third song");
        assert!(third.video_id != "a" && third.video_id != second_id);
        load(&mut playlist, Some(third));
        assert!(playlist.radio_album_finished("MPRE1"));
        assert!(!playlist.radio_album_finished("MPRE1"));
        assert!(playlist.next().is_none());
        assert!(playlist.radio.is_none());
    }

    #[test]
    fn radio_back_does_not_put_songs_into_the_queue() {
        let mut playlist = Playlist::default();
        let first = playlist
            .start_radio(
                "UC1".into(),
                "Artist".into(),
                vec![song("a"), song("b")],
                Vec::new(),
            )
            .expect("first song");
        load(&mut playlist, Some(first));
        let first_id = playlist.current.as_ref().unwrap().video_id.clone();
        let second = playlist.next().expect("second song");
        load(&mut playlist, Some(second));
        let hit = playlist.back(false).expect("back to the first");
        assert_eq!(hit.video_id, first_id);
        load(&mut playlist, Some(hit));
        assert!(playlist.queue.is_empty());
    }

    #[test]
    fn an_origin_play_starts_at_the_first_song_then_follows_the_rest_in_order() {
        let mut playlist = Playlist::default();
        let album = Origin::Album("MPRE1".into());
        let tracks = [song("a"), song("b"), song("c")];
        let first = playlist
            .play_from_as(&tracks, 0, Some(album.clone()))
            .expect("first song");
        assert_eq!(first.video_id, "a");
        assert_eq!(ids(&playlist.queue), ["b", "c"]);
        assert_eq!(playlist.origin(), Some(&album));
        load(&mut playlist, Some(first));
        for expected in ["b", "c"] {
            let hit = playlist.next().expect("next in order");
            assert_eq!(hit.video_id, expected);
            load(&mut playlist, Some(hit));
            assert_eq!(playlist.origin(), Some(&album));
        }
        // Another kind of pick is a new source: the album button must stop following playback.
        let other = playlist.play_one(song("x"));
        assert!(playlist.origin().is_none());
        load(&mut playlist, Some(other));
        assert!(playlist.origin().is_none());
    }

    #[test]
    fn going_back_past_the_start_of_an_origin_run_leaves_it() {
        let mut playlist = playing(&["old-a", "old-b"]);
        let old = playlist.next().expect("old-b");
        load(&mut playlist, Some(old));
        assert!(playlist.origin().is_none());
        let album = Origin::Album("MPRE1".into());
        let first = playlist
            .play_from_as(&[song("a"), song("b")], 0, Some(album.clone()))
            .expect("a");
        load(&mut playlist, Some(first));
        let second = playlist.next().expect("b");
        load(&mut playlist, Some(second));
        // Back to the album's first song keeps the album as the source.
        let back = playlist.back(false).expect("first album song");
        assert_eq!(back.video_id, "a");
        load(&mut playlist, Some(back));
        assert_eq!(playlist.origin(), Some(&album));
        // One more back crosses into the previous, unrelated run.
        let older = playlist.back(false).expect("old-b");
        assert_eq!(older.video_id, "old-b");
        assert!(playlist.origin().is_none());
    }

    #[test]
    fn radio_clears_an_origin_and_a_failed_first_load_does_not_keep_one() {
        let mut playlist = Playlist::default();
        let album = Origin::Album("MPRE1".into());
        let first = playlist
            .play_from_as(&[song("a")], 0, Some(album))
            .expect("a");
        assert!(playlist.load_failed(&first.video_id));
        assert!(playlist.origin().is_none());

        playlist
            .play_from_as(&[song("a")], 0, Some(Origin::Playlist("p1".into())))
            .expect("a");
        playlist
            .start_radio("UC1".into(), "Artist".into(), vec![song("r")], Vec::new())
            .expect("radio song");
        assert!(playlist.origin().is_none());
    }

    #[test]
    fn repeating_a_queue_can_keep_the_origin_that_started_it() {
        let mut playlist = Playlist::default();
        let album = Origin::Album("MPRE1".into());
        let first = playlist
            .play_from_as(&[song("a"), song("b")], 0, Some(album.clone()))
            .expect("a");
        load(&mut playlist, Some(first));
        let next = playlist.next().expect("b");
        load(&mut playlist, Some(next));
        assert!(playlist.finished().is_none());
        let looped = playlist
            .replay_origin(&[song("a"), song("b")], album.clone())
            .expect("a again");
        load(&mut playlist, Some(looped));
        assert_eq!(playlist.origin(), Some(&album));
        // Back from the looped first song reaches the run's previous last song, still the album.
        let back = playlist.back(false).expect("the previous b");
        assert_eq!(back.video_id, "b");
        load(&mut playlist, Some(back));
        assert_eq!(playlist.origin(), Some(&album));
    }
}
