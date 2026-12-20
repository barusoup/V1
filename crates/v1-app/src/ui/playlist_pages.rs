// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! Playlists on screen: the Playlists tab, a playlist's page, its context menu, the new-playlist
//! dialog (and the framing step shared with replacing a playlist's thumbnail), and the pins under
//! the sidebar's tabs.
//!
//! What a playlist holds, and where its files are kept, is `crate::playlists`. This module is how
//! the reader sees and changes them. A playlist's name and picture are changed in place on its own
//! page: the name becomes a field, and the picture opens the file picker and then the crop menu.
//! The editor's work (decoding and baking a picture) runs on threads of its own, and its answers
//! come back through [`pump`], so a frame never waits on it.

use crate::playlists::{self, Framing, PlaylistRec, LOCAL_PREVIEW};
use std::path::PathBuf;

use super::*;

/// A picture is framed in a square of at most this many logical pixels. It shrinks in a short
/// window so the whole crop menu still fits.
const FRAME_MAX: f32 = 300.0;
const FRAME_MIN: f32 = 200.0;
/// How far one zoom step goes, and the most a picture may be zoomed in.
const ZOOM_STEP: f32 = 0.25;
const ZOOM_MAX: f32 = 4.0;
/// The new-playlist dialog's width; dialogs are centred over the window.
const PANEL_W: f32 = 500.0;
/// The crop panel is narrower: it holds one square preview and one row of actions.
const CROP_W: f32 = 440.0;
const PANEL_PAD: f32 = 28.0;
const BUTTON_H: f32 = 38.0;
/// The spinner that stands in for the crop preview until its picture is ready.
const CROP_SPINNER_RADIUS: f32 = 17.0;
/// How far the crop panel rises into place as it opens.
const CROP_ENTER_RISE: f32 = 18.0;
/// The new-playlist dialog's placeholder cover: big enough to read as the coming playlist's art,
/// compact enough to leave the name a clear column beside it.
const NEW_ART: f32 = 136.0;
/// A playlist name on its page, and the tighter editing line that replaces it in place.
const NAME_SIZE: f32 = 26.0;
const NAME_EDIT_H: f32 = 32.0;
/// Breathing room after the last character of a name while editing, so the caret never scrolls
/// the text. The editing width still follows the text itself rather than a fixed box.
const NAME_EDIT_PAD: f32 = 20.0;
/// Extra invisible room in the editing widget beyond the visible line. The widget scrolls only
/// when the caret passes `width - 20`; this cushion keeps a name that fits from ever scrolling a
/// few pixels (and clipping its first glyph) because of rounding between measured and laid-out text.
const NAME_EDIT_CUSHION: f32 = 24.0;
/// The hit area around the containerless confirm check beside an edited name.
const NAME_CONFIRM_HIT: f32 = 32.0;
/// The most playlists the track menu's picker lists. The menu does not scroll.
const PICKER_LIMIT: usize = 8;
/// Pinned playlists keep the sidebar's original compact row footprint. The space inside it is put
/// to better use: a fuller cover, a readable name, and a modest transport disc.
const PIN_THUMB: f32 = 28.0;
const PIN_ROW_H: f32 = 36.0;
const PIN_PITCH: f32 = 40.0;
const PIN_NAME_SIZE: f32 = 15.0;
/// The cover sits on the same centre line as the sidebar's icons; the label follows it closely.
const PIN_ART_X: f32 = 8.0;
const PIN_LABEL_X: f32 = PIN_ART_X + PIN_THUMB + 10.0;
/// The room the play disc owns at the row's trailing end.
const PIN_CONTROL_W: f32 = 36.0;
const PIN_PLAY_R: f32 = 13.5;
/// The pin's glyph does not shrink with its disc: only the circle behind it gets smaller.
const PIN_PLAY_GLYPH: f32 = 16.5;
/// The page's scroll area for the Playlists tab's grid, and for a playlist's songs.
const GRID_ID: &str = "playlists_grid";

/// A playlist's context menu, open at the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistMenu {
    pub id: String,
    pub at: P,
}

/// Work the editor has out on a thread, and the answer when it comes back.
pub enum Work {
    /// A chosen file was looked at for framing.
    Previewed {
        ticket: u64,
        source: PathBuf,
        result: Result<playlists::Preview, String>,
    },
    /// A framed picture was baked. `name` is `Some` for a new playlist; replacing a playlist's
    /// thumbnail sends `None` because its name is not touched.
    Baked {
        ticket: u64,
        id: String,
        name: Option<String>,
        song: Option<Box<yt_client::SongHit>>,
        replacing: bool,
        result: Result<playlists::Baked, String>,
    },
}

/// Where the editor is in making a playlist's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The first step: name the playlist and choose a cover (or retry a file that failed).
    Choose,
    /// A chosen file is being looked at.
    Preparing,
    /// The picture is ready to frame: drag to move, scroll to zoom.
    Frame,
    /// The framed picture is being baked, and the playlist saved with it.
    Saving,
}

/// A chosen picture, ready to frame. `zoom` is at least 1 and `pan` moves the picture's centre
/// from the frame's centre, in pixels.
pub struct Framed {
    pub source: PathBuf,
    pub clip: bool,
    /// Width over height of the source.
    pub aspect: f32,
    /// The preview's cover URL.
    pub preview: String,
    /// The temporary JPEG behind `preview`, removed when the editor closes.
    pub preview_file: PathBuf,
    pub zoom: f32,
    pub pan: P,
}

/// The playlist editor, open over the window while it is up. It creates a new playlist, or it
/// replaces the thumbnail of an existing one after the file was picked from the playlist's page.
pub struct Editor {
    /// Tells the answers of work started for this editor from any that came before it.
    pub ticket: u64,
    /// The playlist being made, or the one whose thumbnail is being replaced.
    pub id: String,
    /// True when an existing playlist's thumbnail is being replaced, rather than making a new one.
    pub replacing: bool,
    pub name: String,
    /// A song to put in a new playlist, when it was made from a song's menu.
    pub song: Option<yt_client::SongHit>,
    pub stage: Stage,
    pub error: Option<String>,
    pub framed: Option<Framed>,
    /// A framing confirmed on the crop menu while the new playlist still lacked a name. It is kept
    /// with the preview so naming the playlist afterwards can save the very same cover.
    draft_cover: Option<Framing>,
    /// Where a drag on the picture began: the pointer, and the pan it began from.
    drag: Option<(P, P)>,
    /// The name field takes the keyboard as soon as a new-playlist dialog opens.
    focus_name: bool,
    /// The popup panel this dialog expanded from, when it was opened by choosing New there:
    /// the dialog grows out of that rectangle instead of appearing. `None` every other way in.
    morph_from: Option<Rect>,
}

/// An inline rename of a playlist's name on its own page. The name in the store is left untouched
/// until the confirm button is pressed; clicking away drops this without saving.
pub struct Rename {
    pub id: String,
    /// The text being shown while editing, or the ghost that collapses back into the stored name
    /// after the edit is committed or cancelled.
    pub text: String,
    /// The field takes the keyboard on the first frame after the name was clicked.
    pub focus: bool,
    /// True once the edit has been confirmed or cancelled: the stored name is already final, and
    /// only the editing line's exit (caret, ghost text, sliding check) is still playing.
    pub closing: bool,
    /// True when the edit was confirmed (the ghost matches the stored name); false while editing
    /// or when it was cancelled (the ghost may be a different string from the stored name).
    pub committed: bool,
    /// True once the edit was confirmed by pressing the check itself. The check then vanishes at
    /// once on the way out instead of fading: it was clicked, so there is nothing to ease away.
    /// Every other way out (Enter, clicking away, cancelling an empty name) still fades it.
    pub by_check: bool,
    /// Where the confirm check sits relative to the name's left edge while editing: the end of
    /// the text as it stands this frame, so the check steps along as the name is typed rather
    /// than gliding on the editing line's width spring. The exit only fades the check where it
    /// was, so its position is kept fixed rather than following the line back.
    pub confirm_at: f32,
    /// The check's colour at the last editing frame, so its exit is a pure opacity fade.
    pub confirm_color: Color,
}

/// The picture's rectangle inside `frame`: scaled so it covers the frame at zoom 1 (its shorter
/// side meets the frame's), zoomed about the centre, then moved by `pan`.
pub fn picture_rect(frame: Rect, aspect: f32, zoom: f32, pan: P) -> Rect {
    let aspect = aspect.max(0.01);
    let (w, h) = if aspect >= 1.0 {
        (frame.h * aspect * zoom, frame.h * zoom)
    } else {
        (frame.w * zoom, frame.w / aspect * zoom)
    };
    let cx = frame.x + frame.w * 0.5 + pan.0;
    let cy = frame.y + frame.h * 0.5 + pan.1;
    Rect::new(cx - w * 0.5, cy - h * 0.5, w, h)
}

/// The pan limited so the picture still covers the frame: nothing shows past its edge.
pub fn clamp_pan(frame: Rect, aspect: f32, zoom: f32, pan: P) -> P {
    let picture = picture_rect(frame, aspect, zoom, (0.0, 0.0));
    let max_x = ((picture.w - frame.w) * 0.5).max(0.0);
    let max_y = ((picture.h - frame.h) * 0.5).max(0.0);
    (pan.0.clamp(-max_x, max_x), pan.1.clamp(-max_y, max_y))
}

/// The part of the picture the frame shows, as fractions of the picture's own width and height.
pub fn crop_of(frame: Rect, picture: Rect) -> Framing {
    Framing {
        x: (frame.x - picture.x) / picture.w.max(1.0),
        y: (frame.y - picture.y) / picture.h.max(1.0),
        w: frame.w / picture.w.max(1.0),
        h: frame.h / picture.h.max(1.0),
    }
}

/// The picture's rectangle inside a square `frame` when the framing is already saved as
/// [`Framing`] fractions, as it is for a new playlist's cover confirmed before it had a name.
/// Deriving it from the fractions keeps a pan made in the (much larger) crop frame the same pan
/// here: reusing that pan in pixels would magnify it by the ratio of the two frames' sides.
pub fn picture_rect_for_crop(frame: Rect, crop: Framing) -> Rect {
    let w = frame.w / crop.w.max(0.01);
    let h = frame.h / crop.h.max(0.01);
    Rect::new(frame.x - crop.x * w, frame.y - crop.y * h, w, h)
}

/// Open the editor for a new playlist (with `song` in it, if given).
pub fn open_new(state: &mut State, song: Option<yt_client::SongHit>) {
    state.playlist_ticket += 1;
    let id = playlists::new_id();
    // Seed the page title's own edit spring at zero so the new dialog's caret and selection ease in,
    // and clear any hover left from an earlier dialog with the same recycled animation slot.
    state.anims.snap("playlist_name_edit", hash(&id), 0.0);
    state.anims.snap("playlist_name_hover", hash(&id), 0.0);
    state.anims.snap("playlist_cover_hover", hash(&id), 0.0);
    let morph_from = state.playlist_morph_from.take();
    if morph_from.is_some() {
        state.anims.snap("playlist_editor_morph", hash(&id), 0.0);
    }
    state.playlist_editor = Some(Editor {
        ticket: state.playlist_ticket,
        id,
        replacing: false,
        name: String::new(),
        song,
        stage: Stage::Choose,
        error: None,
        framed: None,
        draft_cover: None,
        drag: None,
        focus_name: true,
        morph_from,
    });
    state.menu = None;
    state.playlist_menu = None;
    state.new_playlist_menu = false;
    state.playlist_rename = None;
}

/// Close the editor, removing any temporary preview it still holds. Work still out for it is
/// discarded when it comes back.
pub fn close_editor(state: &mut State) {
    if let Some(editor) = state.playlist_editor.take() {
        if let Some(framed) = editor.framed {
            state.gpu.forget_cover(&framed.preview);
            state.cover_inflight.remove(&framed.preview);
            state.cover_retry.remove(&framed.preview);
            let _ = std::fs::remove_file(framed.preview_file);
        }
    }
    state.playlist_ticket += 1;
}

/// Whether the editor has work on a thread right now. The host keeps polling frames while it does,
/// so the answer is drawn the moment it arrives instead of on the next stray mouse move or page
/// change.
pub fn working(state: &State) -> bool {
    state
        .playlist_editor
        .as_ref()
        .is_some_and(|editor| matches!(editor.stage, Stage::Preparing | Stage::Saving))
}

/// Whether the crop menu's spinner is still doing work: a preview is being prepared, the baked
/// media is being produced, or the first preview texture has not reached the GPU yet.
pub fn editor_spinner(state: &State, gpu: &Gpu) -> bool {
    let Some(editor) = state.playlist_editor.as_ref() else {
        return false;
    };
    match editor.stage {
        Stage::Preparing | Stage::Saving => true,
        Stage::Frame => editor
            .framed
            .as_ref()
            .is_some_and(|framed| !gpu.covers.contains_key(&framed.preview)),
        Stage::Choose => false,
    }
}

/// Run `work` on a thread of its own, named for the log.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(work);
}

/// The file types a playlist's picture may come from: pictures, GIFs and videos.
fn choose_media() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Choose a playlist thumbnail")
        .add_filter(
            "Pictures, GIFs & video",
            &[
                "png", "jpg", "jpeg", "webp", "avif", "gif", "bmp", "tif", "tiff", "mp4", "webm",
                "mov", "mkv", "avi", "m4v", "ogv",
            ],
        )
        .pick_file()
}

/// Decode the chosen file's first frame on a thread, for the crop menu to show. `entering` starts
/// the crop panel's entrance; `from_modal` says the dim veil was already up, so it stays up instead
/// of flashing the page bright between the chooser and the crop menu.
fn start_preview(state: &mut State, source: PathBuf, entering: bool, from_modal: bool) {
    let old = state
        .playlist_editor
        .as_mut()
        .and_then(|editor| editor.framed.take());
    if let Some(old) = old {
        state.gpu.forget_cover(&old.preview);
        state.cover_inflight.remove(&old.preview);
        state.cover_retry.remove(&old.preview);
        let _ = std::fs::remove_file(old.preview_file);
    }
    state.playlist_ticket += 1;
    let ticket = state.playlist_ticket;
    state.anims.snap("playlist_preview_reveal", 0, 0.0);
    state.anims.snap("playlist_crop_saving", 0, 0.0);
    if entering {
        state.anims.snap("playlist_crop_enter", 0, 0.0);
        state
            .anims
            .snap("playlist_crop_veil", 0, if from_modal { 1.0 } else { 0.0 });
    }
    let Some(editor) = state.playlist_editor.as_mut() else {
        return;
    };
    editor.ticket = ticket;
    editor.stage = Stage::Preparing;
    editor.error = None;
    editor.draft_cover = None;
    editor.drag = None;
    let dir = state.playlists.dir().to_path_buf();
    let tx = state.playlist_tx.clone();
    spawn("v1-playlist-preview", move || {
        let stamp = playlists::stamp();
        let result = playlists::preview(&source, &dir, stamp);
        let _ = tx.send(Work::Previewed {
            ticket,
            source,
            result,
        });
    });
}

/// The new-playlist dialog's "Choose file": pick a picture, GIF or video for its cover.
fn pick_media(state: &mut State) {
    let Some(source) = choose_media() else {
        return;
    };
    let stage = state.playlist_editor.as_ref().map(|editor| editor.stage);
    // Another file from the crop menu keeps that panel on screen. Choosing from the first dialogs
    // brings the crop panel in over the veil that is already up.
    let entering = stage != Some(Stage::Frame);
    let from_modal = stage == Some(Stage::Choose);
    start_preview(state, source, entering, from_modal);
}

/// Clicking a playlist's thumbnail on its page: open the OS file picker at once and, once a file
/// is chosen, go straight to the crop menu. Cancelling the picker changes nothing.
pub fn pick_thumbnail(state: &mut State, id: &str) {
    if state.playlists.get(id).is_none() {
        return;
    }
    let Some(source) = choose_media() else {
        return;
    };
    if state.playlist_editor.is_some() {
        close_editor(state);
    }
    state.playlist_ticket += 1;
    state.playlist_editor = Some(Editor {
        ticket: state.playlist_ticket,
        id: id.to_owned(),
        replacing: true,
        name: String::new(),
        song: None,
        stage: Stage::Preparing,
        error: None,
        framed: None,
        draft_cover: None,
        drag: None,
        focus_name: false,
        morph_from: None,
    });
    state.menu = None;
    state.playlist_menu = None;
    state.playlist_rename = None;
    start_preview(state, source, true, false);
}

/// Create a new playlist from the first step, with no cover: it shows the quiet placeholder tile.
fn create_without_cover(state: &mut State) {
    let Some(editor) = state.playlist_editor.as_mut() else {
        return;
    };
    if editor.replacing {
        return;
    }
    let name = playlists::clean_title(&editor.name);
    if name.is_empty() {
        return;
    }
    let id = editor.id.clone();
    let songs: Vec<_> = editor.song.take().into_iter().collect();
    state.playlists.add(PlaylistRec {
        id,
        name,
        created_at: crate::store::now_secs(),
        poster: String::new(),
        clip: None,
        songs,
    });
    close_editor(state);
}

/// Bake the framing the listener chose. Only valid in [`Stage::Frame`] with a picture ready.
fn submit_framed(state: &mut State, crop: Framing) {
    let Some(editor) = state.playlist_editor.as_mut() else {
        return;
    };
    let Some(framed) = editor.framed.as_ref() else {
        return;
    };
    let name = if editor.replacing {
        None
    } else {
        let name = playlists::clean_title(&editor.name);
        if name.is_empty() {
            return;
        }
        Some(name)
    };
    let source = framed.source.clone();
    let clip = framed.clip;
    let ticket = editor.ticket;
    let id = editor.id.clone();
    let song = if editor.replacing {
        None
    } else {
        editor.song.clone().map(Box::new)
    };
    let replacing = editor.replacing;
    editor.stage = Stage::Saving;
    editor.error = None;
    let dir = state.playlists.dir().to_path_buf();
    let tx = state.playlist_tx.clone();
    spawn("v1-playlist-bake", move || {
        let stem = format!("{id}-{}", playlists::stamp());
        let result = playlists::bake(&source, clip, crop, &dir, &stem);
        let _ = tx.send(Work::Baked {
            ticket,
            id,
            name,
            song,
            replacing,
            result,
        });
    });
}

/// Take in the answers of the editor's work. Called once per frame, before the build.
pub fn pump(state: &mut State) {
    while let Ok(work) = state.playlist_rx.try_recv() {
        match work {
            Work::Previewed {
                ticket,
                source,
                result,
            } => {
                let current = state
                    .playlist_editor
                    .as_mut()
                    .filter(|editor| editor.ticket == ticket);
                match (current, result) {
                    (Some(editor), Ok(preview)) => {
                        editor.framed = Some(Framed {
                            source,
                            clip: preview.clip,
                            aspect: preview.aspect,
                            preview: format!("{LOCAL_PREVIEW}{}", preview.file.display()),
                            preview_file: preview.file,
                            zoom: 1.0,
                            pan: (0.0, 0.0),
                        });
                        editor.stage = Stage::Frame;
                        editor.error = None;
                    }
                    (Some(editor), Err(error)) => {
                        editor.stage = Stage::Choose;
                        editor.error = Some(error);
                    }
                    (None, Ok(preview)) => {
                        let _ = std::fs::remove_file(preview.file);
                    }
                    (None, Err(_)) => {}
                }
            }
            Work::Baked {
                ticket,
                id,
                name,
                song,
                replacing,
                result,
            } => {
                let current = state
                    .playlist_editor
                    .as_ref()
                    .is_some_and(|editor| editor.ticket == ticket);
                let target_exists = !replacing || state.playlists.get(&id).is_some();
                match result {
                    Ok(baked) if current && target_exists => {
                        if replacing {
                            let old = state.playlists.set_media(&id, baked.poster, baked.clip);
                            // The old clip and poster must stop being drawn at once. Waiting for a
                            // page change would leave the previous thumbnail on screen.
                            state.gpu.forget_clip(&id);
                            for file in &old {
                                let url = state.playlists.cover_url(file);
                                state.gpu.forget_cover(&url);
                                state.cover_inflight.remove(&url);
                                state.cover_retry.remove(&url);
                            }
                            for file in old {
                                let _ = std::fs::remove_file(state.playlists.media_path(&file));
                            }
                        } else {
                            state.playlists.add(PlaylistRec {
                                id,
                                name: name.unwrap_or_default(),
                                created_at: crate::store::now_secs(),
                                poster: baked.poster,
                                clip: baked.clip,
                                songs: song.into_iter().map(|song| *song).collect(),
                            });
                        }
                        close_editor(state);
                    }
                    // The editor was closed, or its playlist deleted, while this was baking: the
                    // picture has no playlist to belong to.
                    Ok(baked) => {
                        let _ = std::fs::remove_file(state.playlists.media_path(&baked.poster));
                        if let Some(clip) = &baked.clip {
                            let _ = std::fs::remove_file(state.playlists.media_path(clip));
                        }
                    }
                    Err(error) => {
                        if let Some(editor) = state
                            .playlist_editor
                            .as_mut()
                            .filter(|editor| editor.ticket == ticket)
                        {
                            editor.stage = if editor.framed.is_some() {
                                Stage::Frame
                            } else {
                                Stage::Choose
                            };
                            editor.error = Some(error);
                        }
                    }
                }
            }
        }
    }
}

/// Remove a playlist: its files, its pin, and any page, rename or menu open on it.
pub fn delete(state: &mut State, id: &str) {
    state.gpu.forget_clip(id);
    let old: Vec<String> = state
        .playlists
        .get(id)
        .map(|rec| {
            std::iter::once(rec.poster.clone())
                .chain(rec.clip.clone())
                .filter(|file| !file.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for file in old {
        let url = state.playlists.cover_url(&file);
        state.gpu.forget_cover(&url);
        state.cover_inflight.remove(&url);
        state.cover_retry.remove(&url);
    }
    if state
        .playlist_editor
        .as_ref()
        .is_some_and(|editor| editor.replacing && editor.id == id)
    {
        close_editor(state);
    }
    state.playlists.delete(id);
    if state
        .playlist_rename
        .as_ref()
        .is_some_and(|rename| rename.id == id)
    {
        state.playlist_rename = None;
    }
    if state.pages.top == Some(Detail::Playlist(id.to_owned())) {
        state.pages.back();
        if state.pages.top.is_none() {
            state.restore_results();
        }
    }
    for below in state.pages.below.iter_mut() {
        if below.as_ref() == Some(&Detail::Playlist(id.to_owned())) {
            *below = None;
        }
    }
    if state
        .playlist_menu
        .as_ref()
        .is_some_and(|menu| menu.id == id)
    {
        state.playlist_menu = None;
    }
}

/// The page's own counts, as shown under its title: "3 songs · 14:05".
fn summary(rec: &PlaylistRec) -> String {
    let count = match rec.songs.len() {
        1 => "1 song".to_owned(),
        n => format!("{n} songs"),
    };
    let seconds: f32 = rec
        .songs
        .iter()
        .map(|hit| hit_seconds(hit.duration.as_deref()))
        .sum();
    if seconds > 0.0 {
        format!("{count}  ·  {}", clock(seconds))
    } else {
        count
    }
}

/// Whether `rect` overlaps the visible `view`, so a clip is only asked for when its thumbnail can
/// actually be seen.
fn on_screen(rect: Rect, view: Rect) -> bool {
    rect.x + rect.w > view.x
        && rect.x < view.x + view.w
        && rect.y + rect.h > view.y
        && rect.y < view.y + view.h
}

/// The picture of a playlist: its still poster, with its looping clip over it when the playlist
/// has one and `play_clip` is set. A playlist with no picture shows only a plain darker tile, with
/// no glyph on it.
fn draw_art(
    cx: &mut Cx,
    state: &State,
    rec: &PlaylistRec,
    rect: Rect,
    radius: f32,
    play_clip: bool,
) {
    if rec.poster.is_empty() {
        cx.draw().round_rect(rect, radius, theme::placeholder());
        return;
    }
    let url = state.playlists.cover_url(&rec.poster);
    cx.cover(Some(url.as_str()), rect, radius, 1.0);
    if let Some(file) = rec.clip.as_ref() {
        if play_clip
            && !state.modal_open()
            && !cx.wanted_clips.iter().any(|(wanted, _)| wanted == &rec.id)
        {
            cx.wanted_clips
                .push((rec.id.clone(), state.playlists.media_path(file)));
        }
        if let Some(texture) = cx.gpu.clip_texture(&rec.id) {
            cx.draw().image_rounded(rect, texture, Color::WHITE, radius);
        }
    }
}

/// The Playlists tab: a grid of the playlists, the first tile making a new one.
pub fn playlists_page(
    cx: &mut Cx,
    state: &State,
    track: Option<&TrackView>,
    view: Rect,
    actions: &mut Vec<Action>,
) {
    let columns = tile_columns(view.w - 44.0);
    let step = TILE + TILE_TEXT_H + TILE_GAP;
    let lists = state.playlists.list();
    let count = lists.len() + 1;
    let content_h = PAGE_TOP + count.div_ceil(columns) as f32 * step + 24.0;
    let body = cx.ui.scroll_begin(GRID_ID, view, content_h);
    let left = body.x + 8.0;
    for k in 0..count {
        let x = left + (k % columns) as f32 * (TILE + TILE_GAP);
        let y = body.y + PAGE_TOP + (k / columns) as f32 * step;
        match k.checked_sub(1).and_then(|at| lists.get(at)) {
            None => new_tile(cx, view, actions, (x, y)),
            Some(rec) => playlist_tile(
                cx,
                state,
                track,
                view,
                actions,
                (x, y),
                rec,
                40_000 + k as u32,
            ),
        }
    }
    cx.ui.scroll_end();
}

/// The tile that starts a new playlist.
fn new_tile(cx: &mut Cx, view: Rect, actions: &mut Vec<Action>, origin: P) {
    let (x, y) = origin;
    let pill = Rect::new(x - 10.0, y - 10.0, TILE + 20.0, TILE + TILE_TEXT_H + 10.0);
    let pointer_in_view = cx.pointer_in(view);
    let visible = on_screen(pill, view);
    let hovered = visible && pointer_in_view && cx.over_clickable(pill);
    let hv = cx.anims.toggle("tile", 40_000, hovered, rate::SNAP);
    draw_card_surface(
        cx,
        pill,
        12.0,
        theme::bg(),
        theme::hover(),
        theme::panel_hover(),
        hv,
    );
    let art = Rect::new(x, y, TILE, TILE);
    // The invitation to make a playlist is a raised step, not a playlist's darker placeholder.
    cx.draw().round_rect(art, 10.0, theme::raised());
    cx.icon(
        Icon::Plus,
        (art.x + TILE * 0.5, art.y + TILE * 0.5),
        40.0,
        mix(theme::muted(), theme::fg(), hv),
    );
    cx.text_fit(
        Rect::new(x, y + TILE + 6.0, TILE, 20.0),
        "New Playlists",
        14.5,
        theme::fg(),
        Align::Center,
    );
    if visible && pointer_in_view && cx.clicked(pill) {
        // Making a playlist from here starts with a choice, so this tile opens its small menu
        // rather than the editor itself: New, or Import a `.v1p` someone shared.
        actions.push(Action::OpenNewPlaylistMenu);
    }
}

/// A playlist's tile in the grid: its picture, its name, its song count. A press opens it, and a
/// right press opens its menu.
#[allow(clippy::too_many_arguments)]
fn playlist_tile(
    cx: &mut Cx,
    state: &State,
    track: Option<&TrackView>,
    view: Rect,
    actions: &mut Vec<Action>,
    origin: P,
    rec: &PlaylistRec,
    key: u32,
) {
    let (x, y) = origin;
    let pill = Rect::new(x - 10.0, y - 10.0, TILE + 20.0, TILE + TILE_TEXT_H + 10.0);
    let visible = on_screen(pill, view);
    if !visible {
        return;
    }
    let pointer_in_view = cx.pointer_in(view);
    let hovered = pointer_in_view && cx.over_clickable(pill);
    let hv = cx.anims.toggle("tile", key, hovered, rate::SNAP);
    draw_card_surface(
        cx,
        pill,
        12.0,
        theme::bg(),
        theme::hover(),
        theme::panel_hover(),
        hv,
    );
    let art = Rect::new(x, y, TILE, TILE);
    // A mosaic animates wherever its tile is visible, not only on the playlist's own page.
    draw_art(cx, state, rec, art, 10.0, visible);
    // On hover (or while this playlist is the source of playback) its cover carries a play disc
    // in the same colours as every other transport button, small enough to stay inside the art.
    let origin = Origin::Playlist(rec.id.clone());
    let play_key = key ^ SALT_ORIGIN_TILE;
    let active = origin_is_active(state, &origin);
    let enabled = !rec.songs.is_empty() || active;
    let reveal = cx
        .anims
        .toggle("origin_reveal", play_key, hovered || active, rate::QUICK);
    let play_center = (art.x + TILE - 28.0, art.y + TILE - 28.0);
    if origin_transport_button(
        cx,
        state,
        track,
        &origin,
        enabled,
        play_center,
        20.0,
        22.0,
        play_key,
        reveal,
    ) {
        actions.push(Action::PlayOrigin(origin));
    }
    let play_zone = Rect::new(play_center.0 - 20.0, play_center.1 - 20.0, 40.0, 40.0);
    cx.text_fit(
        Rect::new(x, y + TILE + 6.0, TILE, 20.0),
        &rec.name,
        14.5,
        theme::fg(),
        Align::Left,
    );
    let meta = match rec.songs.len() {
        1 => "1 song".to_owned(),
        n => format!("{n} songs"),
    };
    cx.text_fit(
        Rect::new(x, y + TILE + 26.0, TILE, 18.0),
        &meta,
        12.5,
        theme::muted(),
        Align::Left,
    );
    if pointer_in_view && cx.clicked(pill) && !(enabled && play_zone.contains(cx.pointer.pos)) {
        actions.push(Action::Open(Detail::Playlist(rec.id.clone())));
    }
    if pointer_in_view && cx.right_clicked(pill) {
        actions.push(Action::OpenPlaylistMenu(PlaylistMenu {
            id: rec.id.clone(),
            at: cx.pointer.pos,
        }));
    }
}

/// The tinted veil and pencil a playlist's cover shows while the pointer is over it.
fn draw_cover_hover(cx: &mut Cx, cover: Rect, radius: f32, hv: f32) {
    if hv <= 0.005 {
        return;
    }
    // A dark veil keeps the pencil legible on a bright cover; a wash of the accent colour is what
    // turns the picture into the hover tint.
    cx.draw().round_rect(
        cover,
        radius,
        Color::rgba(0, 0, 0, (112.0 * hv).round().clamp(0.0, 255.0) as u8),
    );
    cx.draw()
        .round_rect(cover, radius, fade(theme::accent(), 0.10 * hv));
    let center = (cover.x + cover.w * 0.5, cover.y + cover.h * 0.5);
    // Just the pen over the tinted picture: no disc, pill or outline behind it.
    cx.icon(Icon::Pen, center, 22.0, fade(theme::fg(), hv));
}

/// A smooth ease in and out for the hand-off between two pieces of text that differ.
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A quiet character count that joins the title field once it is within this many characters of
/// the limit. It turns to the accent colour at the cap, so a field that stops accepting input is
/// explaining itself rather than seeming broken.
const TITLE_COUNT_HINT: usize = 8;

fn draw_title_count(cx: &mut Cx, rect: Rect, length: usize) {
    if length + TITLE_COUNT_HINT < playlists::TITLE_MAX {
        return;
    }
    let at_limit = length >= playlists::TITLE_MAX;
    cx.text(
        rect,
        &format!("{length} / {}", playlists::TITLE_MAX),
        12.0,
        if at_limit {
            theme::accent()
        } else {
            theme::muted()
        },
        Align::Right,
    );
}

/// The inline confirm control beside an edited playlist name: just a check mark, with no container
/// or pill behind it. It is dim while the name is blank. Its own fade is deliberately quicker
/// than the editing line's (see `playlist_confirm_appear` in [`playlist_page`]): the line's
/// caret and selection ease in over ~200 ms, and a check mark that took as long read as lag.
fn confirm_button(
    cx: &mut Cx,
    rect: Rect,
    enabled: bool,
    key: u32,
    appear: f32,
    interactive: bool,
) -> (bool, Color) {
    let appear = appear.clamp(0.0, 1.0);
    let hover = interactive && enabled && appear > 0.35 && cx.over_clickable(rect);
    let hv = cx
        .anims
        .toggle("playlist_confirm_hv", key, hover, rate::SNAP);
    let live = cx
        .anims
        .toggle("playlist_confirm_on", key, enabled, rate::QUICK);
    let idle = mix(theme::accent(), theme::muted(), 0.18);
    let ink = mix(mix(theme::faint(), idle, live), theme::accent(), hv * live);
    let center = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    cx.icon(Icon::Check, center, 20.0, fade(ink, appear));
    let clicked = interactive && enabled && appear > 0.35 && cx.clicked(rect);
    (clicked, ink)
}

/// A playlist's page, laid out as an album's: its picture, its name and counts, then its songs.
/// The picture and the name are edited in place: the picture is the file picker's entry point,
/// and the name becomes a field with a confirm button. Each song shows its own cover and the
/// album it is from, as on an artist's page.
#[allow(clippy::too_many_arguments)]
pub fn playlist_page(
    cx: &mut Cx,
    state: &mut State,
    track: Option<&TrackView>,
    id: &str,
    main: Rect,
    view: Rect,
    actions: &mut Vec<Action>,
) {
    let (name, meta, rows) = {
        let Some(rec) = state.playlists.get(id) else {
            empty_state(
                cx,
                main,
                Icon::CassetteTape,
                "No such playlist",
                "It may have been deleted.",
            );
            return;
        };
        let rows: Vec<Row> = rec
            .songs
            .iter()
            .map(|hit| Row::from(hit, &state.lengths))
            .collect();
        (rec.name.clone(), summary(rec), rows)
    };
    let rows_top_off = PAGE_TOP + COVER_BIG + 32.0;
    let content_h = rows_top_off + rows.len() as f32 * theme::ROW_H + 24.0;
    let scroll_id = detail_scroll_id(&Detail::Playlist(id.to_owned()));
    let body = cx.ui.scroll_begin(&scroll_id, view, content_h);
    let left = body.x + 8.0;

    let cover = Rect::new(left, body.y + PAGE_TOP, COVER_BIG, COVER_BIG);
    if let Some(rec) = state.playlists.get(id) {
        let visible = on_screen(cover, view);
        draw_art(cx, state, rec, cover, 12.0, visible);
    }
    // Previous input was capped as it arrived; keeping the invariant at the top of the page means
    // measurements and the confirm control never chase a value beyond the limit.
    if let Some(rename) = state.playlist_rename.as_mut() {
        if !rename.closing {
            playlists::cap_title(&mut rename.text);
        }
    }
    let rename_state = state
        .playlist_rename
        .as_ref()
        .filter(|rename| rename.id == id);
    let editing = rename_state.is_some_and(|rename| !rename.closing);
    let closing = rename_state.is_some_and(|rename| rename.closing);
    let renaming = editing || closing;
    let key = hash(id);
    if !renaming {
        let cover_hover = cx.over_clickable(cover);
        let cover_hv = cx
            .anims
            .toggle("playlist_cover_hover", key, cover_hover, rate::SNAP);
        draw_cover_hover(cx, cover, 12.0, cover_hv);
        if cx.clicked(cover) {
            actions.push(Action::PickPlaylistThumbnail(id.to_owned()));
        }
    }
    if cx.pointer_in(view) && cx.right_clicked(cover) {
        actions.push(Action::OpenPlaylistMenu(PlaylistMenu {
            id: id.to_owned(),
            at: cx.pointer.pos,
        }));
    }

    // The name and the counts, standing centred on the height of the picture. A playlist has no
    // artist, so the name sits higher than an album's title does.
    let text_x = cover.x + COVER_BIG + 28.0;
    let text_w = (body.x + body.w - 36.0 - text_x).max(40.0);
    // A touch high of centre, with the info line pulled closer to the name so it has room above
    // the larger play disc instead of sitting down beside it.
    let block_y = cover.y + (COVER_BIG - 70.0) * 0.5 - 5.0;

    // The text's edit springs run in every phase, including the short collapse after the edit has
    // ended, so nothing about the line snaps between states. The title is laid out in exactly the
    // same rectangle in all three phases, which keeps its glyphs from shifting by even a pixel.
    let fitted_name = cx.fit(&name, NAME_SIZE, (text_w - 8.0).max(1.0));
    let static_width = cx.text_width(&fitted_name, NAME_SIZE);
    let max_edit_width = (text_w - NAME_CONFIRM_HIT - 4.0).max(40.0);
    let title_rect = Rect::new(text_x, block_y + 1.0, text_w, NAME_EDIT_H);
    let mut edit_fits = false;
    let edit_target = if editing {
        let shown = state
            .playlist_rename
            .as_ref()
            .expect("editing above")
            .text
            .as_str();
        let shown = if shown.is_empty() {
            "Playlist name"
        } else {
            shown
        };
        let edit_needed = cx.text_width(shown, NAME_SIZE);
        edit_fits = edit_needed + NAME_EDIT_PAD <= max_edit_width;
        (edit_needed + NAME_EDIT_PAD).min(max_edit_width)
    } else {
        static_width
    };
    let edit_p = cx
        .anims
        .toggle("playlist_name_edit", key, editing, rate::QUICK);
    // The check's fade rides a spring of its own, at the quickest preset: in and out in roughly
    // 70 ms either way, rather than inheriting the editing line's slower ~200 ms ease.
    let check_p = cx
        .anims
        .toggle("playlist_confirm_appear", key, editing, rate::QUICKER);
    let width = cx
        .anims
        .spring("playlist_name_width", key, edit_target, rate::SNAP);

    let name_hit = Rect::new(
        text_x - 6.0,
        block_y - 3.0,
        (static_width + 12.0).max(40.0),
        40.0,
    );
    // The hover wash keeps its own spring through the edit: it fades out as the caret arrives and
    // fades back as the line folds away, instead of disappearing on the click frame.
    let nhv = if renaming {
        cx.anims
            .toggle("playlist_name_hover", key, false, rate::SNAP)
    } else {
        let hover = cx.over_clickable(name_hit);
        cx.anims
            .toggle("playlist_name_hover", key, hover, rate::SNAP)
    };
    if nhv > 0.005 {
        cx.draw()
            .round_rect(name_hit, 9.0, fade(theme::hover(), nhv));
    }
    let ink = mix(theme::fg(), theme::accent(), nhv);

    if editing {
        let label = format!("playlist_rename_{id}");
        // The visible line follows the animated width. The widget also gets an invisible cushion,
        // only while the name fits, so its internal scroll stays at zero and the first letter is
        // never clipped. Names too long for the page keep the bounded width and scroll normally.
        let line_width = width.max(edit_target);
        let input = Rect::new(
            text_x,
            block_y + 1.0,
            line_width + if edit_fits { NAME_EDIT_CUSHION } else { 0.0 },
            NAME_EDIT_H,
        );
        let opacity = edit_p.clamp(0.0, 1.0);
        let (clicked_away, submit) = {
            let rename = state.playlist_rename.as_mut().expect("editing above");
            if rename.focus {
                rename.focus = false;
                cx.ui.set_focus(&label);
            }
            // No fill, no ring, no border: while editing, the name stays exactly where the fixed
            // title was, with only a soft caret and selection inside a line sized to the text.
            let mut style = TextFieldStyle::new(cx.font);
            style.size = NAME_SIZE;
            style.text = ink;
            style.normal = Color::TRANSPARENT;
            style.hover = Color::TRANSPARENT;
            style.accent = theme::accent();
            style.selection_alpha = (56.0 * opacity).round() as u8;
            style.corner_radius = 6.0;
            style.border_width = 0.0;
            style.caret = fade(theme::fg(), opacity);
            style.caret_width = 1.5;
            // The caret sits inside the line with real breathing room at both ends, never touching
            // the glyph's top or bottom.
            style.caret_inset = 4.0;
            style.selection_inset = 4.0;
            style.text_inset = 0.0;
            cx.ui.text_field(&label, input, &mut rename.text, style);
            playlists::cap_title(&mut rename.text);
            if rename.text.is_empty() {
                cx.text(
                    input,
                    "Playlist name",
                    NAME_SIZE,
                    theme::faint(),
                    Align::Left,
                );
            }
            let can_commit = !rename.text.trim().is_empty();
            // The check sits at the current text's end (the placeholder's end while the name is
            // empty), tucked slightly into the editing line's trailing breathing room so it is
            // right beside the last letter without colliding with the caret. It only ever fades
            // in with the line's opacity: following the animated line width would slide it.
            let check_needed = if rename.text.is_empty() {
                cx.text_width("Playlist name", NAME_SIZE)
            } else {
                cx.text_width(&rename.text, NAME_SIZE)
            };
            let confirm_at = (check_needed + 4.0).min(max_edit_width);
            let confirm_rect = Rect::new(
                text_x + confirm_at - 6.0,
                block_y + 1.0,
                NAME_CONFIRM_HIT,
                NAME_CONFIRM_HIT,
            );
            let (submit, confirm_color) = confirm_button(
                cx,
                confirm_rect,
                can_commit,
                key,
                check_p.clamp(0.0, 1.0),
                true,
            );
            rename.confirm_at = confirm_at;
            rename.confirm_color = confirm_color;
            rename.by_check = submit;
            // A press anywhere but the editing line or its check confirms, like clicking the check
            // or pressing Enter. The check's own press is not a click away.
            let clicked_away = cx.pointer.pressed
                && !Rect::new(text_x, block_y + 1.0, line_width, NAME_EDIT_H)
                    .contains(cx.pointer.pos)
                && !confirm_rect.contains(cx.pointer.pos);
            (clicked_away, submit)
        };
        if submit || clicked_away {
            actions.push(Action::CommitPlaylistRename);
        }
    } else {
        // The fixed title is always solid here, at full strength. A confirmed edit keeps the same
        // glyphs (the ghost matches the stored name), so nothing swaps. A cancelled edit restores
        // the stored name immediately rather than fading it in from dim, which read as a flash.
        // Only the editing chrome leaves: the caret fades with a confirmed ghost, and the confirm
        // check simply fades out where it was last drawn (unless it was clicked itself, above).
        let mut ghost_opacity = 0.0;
        let mut check_opacity = 0.0;
        if closing {
            let by_check = state
                .playlist_rename
                .as_ref()
                .is_some_and(|rename| rename.by_check);
            let committed = state
                .playlist_rename
                .as_ref()
                .is_some_and(|rename| rename.committed);
            let q = (1.0 - edit_p).clamp(0.0, 1.0);
            // Pressed directly, the check that was just clicked is simply gone. Ended any other
            // way, it rides its own fast spring down (the same one it faded in on, now chasing
            // `editing == false`), so it is gone in roughly 70 ms while the caret keeps the
            // gentler exit below.
            if !by_check {
                check_opacity = check_p.clamp(0.0, 1.0);
            }
            if committed {
                ghost_opacity = 1.0 - smoothstep(q);
            }
        }
        cx.text(title_rect, &fitted_name, NAME_SIZE, ink, Align::Left);
        if closing {
            let rename = state
                .playlist_rename
                .as_ref()
                .expect("closing rename exists");
            if ghost_opacity > 0.005 {
                // The same glyphs sit over themselves, so only the fading caret is visible. It
                // stays at the collapsing line's end and fades away with it.
                let shrink = width.max(1.0);
                let ghost_width = cx.text_width(&rename.text, NAME_SIZE);
                let caret_x = ghost_width.min((shrink - 1.5).max(0.0));
                cx.draw().rect(
                    Rect::new(text_x + caret_x, block_y + 5.0, 1.5, 24.0),
                    fade(theme::fg(), ghost_opacity),
                );
            }
            if check_opacity > 0.005 {
                // Pure opacity fade at the last position and colour; the check does not travel
                // back across the title as the line collapses.
                let center = (
                    text_x + rename.confirm_at - 6.0 + NAME_CONFIRM_HIT * 0.5,
                    block_y + 1.0 + NAME_CONFIRM_HIT * 0.5,
                );
                cx.icon(
                    Icon::Check,
                    center,
                    20.0,
                    fade(rename.confirm_color, check_opacity),
                );
            }
        } else if cx.clicked(name_hit) {
            actions.push(Action::BeginPlaylistRename(id.to_owned()));
        }
    }
    cx.text_fit(
        Rect::new(text_x, block_y + 39.0, text_w, 18.0),
        &meta,
        13.0,
        theme::muted(),
        Align::Left,
    );
    if editing {
        if let Some(rename) = state
            .playlist_rename
            .as_ref()
            .filter(|rename| rename.id == id)
        {
            draw_title_count(
                cx,
                Rect::new(text_x, block_y + 39.0, text_w, 18.0),
                playlists::title_len(&rename.text),
            );
        }
    }
    // The playlist's own play disc sits under its name, in the same place and colours as an album's
    // or an artist's. It follows only a run this playlist's button (or one of its song rows)
    // started; the same songs reached from search or another list leave it idle.
    let origin = Origin::Playlist(id.to_owned());
    let has_play = !rows.is_empty() || origin_is_active(state, &origin);
    let play_center = (text_x + ORIGIN_PAGE_R, cover.y + COVER_BIG - ORIGIN_PAGE_R);
    if origin_transport_button(
        cx,
        state,
        track,
        &origin,
        has_play,
        play_center,
        ORIGIN_PAGE_R,
        ORIGIN_PAGE_GLYPH,
        hash(id) ^ SALT_ORIGIN_PLAYLIST_PAGE,
        1.0,
    ) {
        actions.push(Action::PlayOrigin(origin));
    }
    // Export sits right beside the play disc, where an album's Save button sits on its page:
    // a bare download icon button, opening the save dialog for this playlist's `.v1p` archive.
    let export_center = (play_center.0 + ORIGIN_PAGE_R + 12.0 + 24.0, play_center.1);
    if icon_button(
        cx,
        hash(id) ^ SALT_ORIGIN_PLAYLIST_PAGE ^ 0x9e37_79b9,
        export_center,
        24.0,
        cx.pointer_in(view),
        &[Icon::FolderOutput],
        0,
        30.0,
    ) {
        actions.push(Action::ExportPlaylist(id.to_owned()));
    }
    // The exit animation is the last phase to finish; forget the ghost once it has fully folded.
    if closing
        && edit_p <= 0.005
        && state
            .playlist_rename
            .as_ref()
            .is_some_and(|rename| rename.id == id && rename.closing)
    {
        state.playlist_rename = None;
    }

    if rows.is_empty() {
        cx.text_fit(
            Rect::new(left, body.y + rows_top_off, body.w - 16.0, 24.0),
            "You haven't added any songs to this playlist yet.",
            14.0,
            theme::muted(),
            Align::Left,
        );
    } else {
        track_rows(
            cx,
            track,
            &rows,
            view,
            body,
            body.y + rows_top_off,
            8000,
            f32::INFINITY,
            true,
            false,
            Some(id),
            Action::PlayDetail,
            0,
            actions,
        );
    }
    cx.ui.scroll_end();
}

/// The playlists pinned to the sidebar, under the tabs: each a thumbnail and a name, opening its
/// page on a press, and its menu on a right press.
pub fn draw_pinned(
    cx: &mut Cx,
    state: &State,
    track: Option<&TrackView>,
    rect: Rect,
    top: f32,
    label_a: f32,
    actions: &mut Vec<Action>,
) {
    let item_w = rect.w - 24.0;
    // The room the Update entry and Settings take at the foot of the sidebar.
    let limit = rect.h - 100.0;
    for (index, rec) in state.playlists.pinned().into_iter().enumerate() {
        let item = Rect::new(
            rect.x + 12.0,
            top + index as f32 * PIN_PITCH,
            item_w,
            PIN_ROW_H,
        );
        if item.y + item.h > limit {
            break;
        }
        let selected = state.pages.top.as_ref() == Some(&Detail::Playlist(rec.id.clone()));
        let (opened, menu, played) = pinned_item(
            cx,
            state,
            track,
            item,
            rec,
            selected,
            label_a,
            500 + index as u32,
        );
        if opened {
            actions.push(Action::Open(Detail::Playlist(rec.id.clone())));
        }
        if played {
            actions.push(Action::PlayOrigin(Origin::Playlist(rec.id.clone())));
        }
        if menu {
            actions.push(Action::OpenPlaylistMenu(PlaylistMenu {
                id: rec.id.clone(),
                at: cx.pointer.pos,
            }));
        }
    }
}

/// One pinned playlist in the sidebar, drawn like a sidebar destination with its thumbnail where
/// the icon would be. Returns whether it was pressed, and whether it was right-pressed.
#[allow(clippy::too_many_arguments)]
fn pinned_item(
    cx: &mut Cx,
    state: &State,
    track: Option<&TrackView>,
    item: Rect,
    rec: &PlaylistRec,
    selected: bool,
    label_a: f32,
    key: u32,
) -> (bool, bool, bool) {
    let has_bg = cx.gpu.background.is_some();
    let hover = cx.over_clickable(item);
    // Pinned rows have hover springs of their own; sharing the tabs' name (or index) would light
    // another item's wash at the same time.
    let hv = cx.anims.toggle("pin_hv", key, hover, rate::SNAP);
    if selected {
        let fill = if has_bg {
            fade(theme::panel_select(), 0.72)
        } else {
            theme::panel_select()
        };
        cx.draw().round_rect(item, 11.0, fill);
    } else if has_bg {
        if hv > 0.005 {
            cx.draw()
                .round_rect(item, 11.0, fade(theme::panel_hover(), hv * 0.65));
        }
    } else {
        cx.draw()
            .round_rect(item, 11.0, mix(theme::panel(), theme::panel_hover(), hv));
    }
    let color = mix(
        theme::muted(),
        theme::fg(),
        if selected { 1.0 } else { 0.55 + 0.45 * hv },
    );
    let thumb = Rect::new(
        item.x + PIN_ART_X,
        item.y + (item.h - PIN_THUMB) * 0.5,
        PIN_THUMB,
        PIN_THUMB,
    );
    // Pinned clips animate on every page: the pin is always in view, so it follows the sidebar
    // rather than the page beneath it. A playlist with no picture is just a darker grey swatch.
    draw_art(cx, state, rec, thumb, 8.0, true);
    // The label takes all the room between the larger cover and the trailing transport disc. It
    // ellipsizes at that width rather than being tiny to leave unused space, or clipping mid-glyph.
    let control_zone = Rect::new(
        item.x + item.w - PIN_CONTROL_W,
        item.y,
        PIN_CONTROL_W,
        item.h,
    );
    let label_x = item.x + PIN_LABEL_X;
    let label_w = (control_zone.x - label_x).max(20.0);
    cx.clip(Rect::new(item.x, item.y, item.w - PIN_CONTROL_W, item.h));
    cx.ui.label_ellipsis(
        Rect::new(label_x, item.y, label_w, item.h),
        &rec.name,
        dream::ui::widgets::LabelStyle::new(FontId(2))
            .size(PIN_NAME_SIZE)
            .color(fade(color, label_a))
            .align(Align::Left)
            .vcenter(true),
    );
    cx.unclip();
    // A pinned playlist gets its own small play disc, with the same accent, hover tint, glyphs
    // and origin-following state as its full-size button on the playlist's page.
    let origin = Origin::Playlist(rec.id.clone());
    let enabled = !rec.songs.is_empty() || origin_is_active(state, &origin);
    let played = origin_transport_button(
        cx,
        state,
        track,
        &origin,
        enabled,
        (control_zone.x + PIN_CONTROL_W * 0.5, item.y + item.h * 0.5),
        PIN_PLAY_R,
        PIN_PLAY_GLYPH,
        hash(&rec.id) ^ SALT_ORIGIN_PIN,
        label_a,
    );
    // Only the disc itself takes a press as a play control. The narrow padding around it belongs
    // to the row, so a click that misses the disc by a pixel still opens the playlist as expected.
    let play_center = (control_zone.x + PIN_CONTROL_W * 0.5, item.y + item.h * 0.5);
    let play_rect = Rect::new(
        play_center.0 - PIN_PLAY_R,
        play_center.1 - PIN_PLAY_R,
        PIN_PLAY_R * 2.0,
        PIN_PLAY_R * 2.0,
    );
    let pressed = cx.clicked(item) && !(enabled && play_rect.contains(cx.pointer.pos));
    let right = cx.right_clicked(item);
    (pressed, right, played)
}

/// The lines a playlist's menu shows right now. Editing the name and the picture is done in place
/// on the playlist's page, so the menu carries only actions that act on the whole playlist.
pub fn menu_entries(state: &State, menu: &PlaylistMenu) -> Vec<MenuEntry> {
    let pinned = state.playlists.is_pinned(&menu.id);
    vec![
        MenuEntry {
            label: "Add to queue".to_owned(),
            icon: Icon::ListMusic,
            thumb: MenuThumb::Icon,
            command: MenuCommand::PlaylistQueue(menu.id.clone()),
        },
        MenuEntry {
            label: if pinned {
                "Unpin from sidebar".to_owned()
            } else {
                "Pin to sidebar".to_owned()
            },
            icon: Icon::Pin,
            thumb: MenuThumb::Icon,
            command: MenuCommand::PlaylistPin(menu.id.clone(), !pinned),
        },
        MenuEntry {
            label: "Export playlist".to_owned(),
            icon: Icon::FolderOutput,
            thumb: MenuThumb::Icon,
            command: MenuCommand::PlaylistExport(menu.id.clone()),
        },
        MenuEntry {
            label: "Delete".to_owned(),
            icon: Icon::Trash2,
            thumb: MenuThumb::Icon,
            command: MenuCommand::PlaylistDelete(menu.id.clone()),
        },
    ]
}

/// Draw the playlist menu, if one is open, and act on the line pressed.
pub fn draw_menu(
    cx: &mut Cx,
    state: &mut State,
    entries: &[MenuEntry],
    width: f32,
    height: f32,
    actions: &mut Vec<Action>,
) {
    let Some(menu) = state.playlist_menu.as_ref() else {
        return;
    };
    let rect = menu_rect(menu.at, entries.len(), width, height);
    let previous = cx.draw().set_layer(MENU_LAYER);
    let picked = menu_face(cx, rect, entries);
    cx.draw().set_layer(previous);
    let Some(at) = picked else {
        return;
    };
    match &entries[at].command {
        MenuCommand::PlaylistQueue(id) => actions.push(Action::EnqueuePlaylist(id.clone())),
        MenuCommand::PlaylistPin(id, pinned) => actions.push(Action::SetPinned {
            id: id.clone(),
            pinned: *pinned,
        }),
        MenuCommand::PlaylistExport(id) => actions.push(Action::ExportPlaylist(id.clone())),
        MenuCommand::PlaylistDelete(id) => actions.push(Action::ConfirmDialog(Some(
            ConfirmDialog::DeletePlaylist(id.clone()),
        ))),
        _ => {}
    }
    state.playlist_menu = None;
}

/// The square grey container each option of the new-playlist popup is drawn in: the same
/// raised tile the new-playlist tile itself is, shrunk to popup size.
const NEW_MENU_TILE: f32 = 168.0;
/// Between the two containers.
const NEW_MENU_GAP: f32 = 20.0;
/// The caption's height under its container, and the gap above it.
const NEW_MENU_TEXT_H: f32 = 22.0;
const NEW_MENU_TEXT_GAP: f32 = 8.0;
/// The open space the popup keeps on all four sides of its pair of tiles and captions:
/// the same above, below, left and right, and kept modest beside the tiles themselves,
/// which fill most of the panel.
const NEW_MENU_PAD: f32 = 22.0;

/// The new-playlist popup's rectangle: centred on the window and capped by it, exactly as the
/// confirmation dialogs are sized, holding the two option tiles and their captions.
pub fn new_menu_rect(width: f32, height: f32) -> Rect {
    let w = (NEW_MENU_PAD * 2.0 + NEW_MENU_TILE * 2.0 + NEW_MENU_GAP).min(width - 40.0);
    let h = (NEW_MENU_PAD * 2.0 + NEW_MENU_TILE + NEW_MENU_TEXT_GAP + NEW_MENU_TEXT_H)
        .min(height - 40.0);
    Rect::new(
        ((width - w) * 0.5).round(),
        ((height - h) * 0.5).round(),
        w,
        h,
    )
}

/// Draw the new-playlist tile's popup, if it is open. It is a centred modal in the mould of
/// the confirmation dialogs (see `draw_confirm_dialog`): a dim veil over the whole window
/// and a backdrop-blurred panel in the middle, holding just the two choices as grey
/// containers with an icon in each and its caption beneath. A press on either closes the
/// popup and does its thing (the editor, or the import picker); a press anywhere else closes
/// it and does nothing, through the usual outside-press dismissal in `build`.
pub fn draw_new_menu(
    cx: &mut Cx,
    state: &mut State,
    width: f32,
    height: f32,
    actions: &mut Vec<Action>,
) {
    if !state.new_playlist_menu {
        return;
    }
    cx.draw().rect(
        Rect::new(0.0, 0.0, width, height),
        Color::rgba(0, 0, 0, 168),
    );
    let panel = new_menu_rect(width, height);
    let previous = cx.draw().set_layer(MENU_LAYER + 1);
    cx.draw().backdrop_rounded(panel, Color::WHITE, 20.0);
    cx.draw().round_rect(panel, 20.0, theme::panel());
    // The same hairline the new-playlist dialog keeps on its panel edge.
    cx.draw()
        .round_ring(panel, 20.0, 1.0, fade(theme::raised(), 0.9));
    let options = [
        (Icon::Plus, "New", MenuCommand::NewPlaylist),
        (Icon::FolderInput, "Import", MenuCommand::ImportPlaylist),
    ];
    let mut picked = None;
    let tiles_w = NEW_MENU_TILE * 2.0 + NEW_MENU_GAP;
    for (i, (icon, label, _command)) in options.iter().enumerate() {
        let x = panel.x + (panel.w - tiles_w) * 0.5 + i as f32 * (NEW_MENU_TILE + NEW_MENU_GAP);
        let y = panel.y + NEW_MENU_PAD;
        let hit = Rect::new(
            x,
            y,
            NEW_MENU_TILE,
            NEW_MENU_TILE + NEW_MENU_TEXT_GAP + NEW_MENU_TEXT_H,
        );
        let hovered = cx.over_clickable(hit);
        let hv = cx
            .anims
            .toggle("new_menu_tile", i as u32, hovered, rate::SNAP);
        // The grey container, filled and lifted on hover exactly like a confirmation
        // dialog's button (`dialog_button`).
        cx.draw().round_rect(
            Rect::new(x, y, NEW_MENU_TILE, NEW_MENU_TILE),
            10.0,
            mix(theme::raised(), theme::panel_hover(), hv),
        );
        cx.icon(
            *icon,
            (x + NEW_MENU_TILE * 0.5, y + NEW_MENU_TILE * 0.5),
            48.0,
            mix(theme::muted(), theme::fg(), hv),
        );
        cx.text_fit(
            Rect::new(
                x,
                y + NEW_MENU_TILE + NEW_MENU_TEXT_GAP,
                NEW_MENU_TILE,
                NEW_MENU_TEXT_H,
            ),
            label,
            14.5,
            theme::fg(),
            Align::Center,
        );
        if cx.clicked(hit) {
            picked = Some(i);
        }
    }
    cx.draw().set_layer(previous);
    let Some(at) = picked else {
        return;
    };
    match &options[at].2 {
        MenuCommand::NewPlaylist => {
            state.playlist_morph_from = Some(panel);
            actions.push(Action::OpenPlaylistEditor { song: None })
        }
        MenuCommand::ImportPlaylist => actions.push(Action::ImportPlaylist),
        _ => {}
    }
    state.new_playlist_menu = false;
}

/// The lines the track menu adds for playlists: a picker of playlists to add the song to, and a
/// removal from the playlist whose page is on screen.
pub fn track_menu_playlist_entries(
    state: &State,
    hit: &yt_client::SongHit,
    picker: bool,
    entries: &mut Vec<MenuEntry>,
) {
    if picker {
        entries.push(MenuEntry {
            label: "New playlist".to_owned(),
            icon: Icon::Plus,
            thumb: MenuThumb::Icon,
            command: MenuCommand::NewPlaylist,
        });
        // A playlist that already holds this song is not a destination: leave it out rather than
        // offering an action that can only do nothing. New playlist is always available above.
        for rec in state
            .playlists
            .without_song(&hit.video_id)
            .into_iter()
            .take(PICKER_LIMIT)
        {
            entries.push(MenuEntry {
                label: rec.name.clone(),
                // Shown as the playlist's own picture, or as the blank grey tile a playlist
                // with no picture shows everywhere else: never the cassette icon, which is
                // only how a playlist is referred to in prose, not how it looks.
                icon: Icon::CassetteTape,
                thumb: if rec.poster.is_empty() {
                    MenuThumb::Blank
                } else {
                    MenuThumb::Cover(state.playlists.cover_url(&rec.poster))
                },
                command: MenuCommand::AddTo(rec.id.clone()),
            });
        }
        return;
    }
    if let Some(Detail::Playlist(id)) = state.pages.top.as_ref() {
        if let Some(rec) = state.playlists.get(id) {
            if let Some(index) = rec.songs.iter().position(|s| s.video_id == hit.video_id) {
                entries.push(MenuEntry {
                    label: "Remove from playlist".to_owned(),
                    icon: Icon::Trash2,
                    thumb: MenuThumb::Icon,
                    command: MenuCommand::RemoveFromPlaylist {
                        id: id.clone(),
                        index,
                    },
                });
            }
        }
    }
    entries.push(MenuEntry {
        label: "Add to playlist".to_owned(),
        icon: Icon::Folder,
        thumb: MenuThumb::Icon,
        command: MenuCommand::Pick,
    });
}

// ---------------------------------------------------------------------------------------------
// The new-playlist dialog and the crop menu
// ---------------------------------------------------------------------------------------------

/// How a button in the dialogs is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    /// The one action the panel is asking for: filled with the accent.
    Primary,
    /// Cancel, Back and secondary choices: a raised pill that lifts on hover.
    Secondary,
    /// A quiet text-like choice that only gains a wash on hover.
    Quiet,
}

/// A pill button in the playlist dialogs. `key` keeps each button's hover spring its own.
#[allow(clippy::too_many_arguments)]
fn dialog_action(
    cx: &mut Cx,
    key: u32,
    rect: Rect,
    label: &str,
    icon: Option<Icon>,
    tone: Tone,
    enabled: bool,
    opacity: f32,
) -> bool {
    let hover = enabled && opacity > 0.5 && cx.over_clickable(rect);
    let hv = cx.anims.toggle("playlist_btn_hv", key, hover, rate::SNAP);
    let ink = match tone {
        Tone::Primary => {
            if enabled {
                mix(theme::on_accent(), theme::accent(), 0.15 * hv)
            } else {
                theme::faint()
            }
        }
        _ => mix(theme::muted(), theme::fg(), hv),
    };
    match tone {
        Tone::Primary => {
            let rest = if enabled {
                theme::accent()
            } else {
                mix(theme::raised(), theme::accent(), 0.10)
            };
            let fill = if enabled {
                mix(rest, Color::WHITE, 0.14 * hv)
            } else {
                rest
            };
            cx.draw().round_rect(rect, 10.0, fade(fill, opacity));
        }
        Tone::Secondary => {
            let fill = if enabled {
                mix(theme::raised(), theme::press(), hv)
            } else {
                theme::raised()
            };
            cx.draw().round_rect(rect, 10.0, fade(fill, opacity));
        }
        Tone::Quiet => {
            if hv > 0.005 {
                cx.draw()
                    .round_rect(rect, 10.0, fade(theme::raised(), hv * opacity));
            }
        }
    }
    let ink = fade(ink, opacity);
    if let Some(icon) = icon {
        if label.is_empty() {
            // An icon-only button (a confirm check or a cancel cross) needs no text beside it.
            cx.icon(
                icon,
                (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                18.0,
                ink,
            );
        } else {
            let gap = 8.0;
            let text_w = cx.text_width(label, 13.5);
            let total = 16.0 + gap + text_w;
            let start = rect.x + (rect.w - total) * 0.5;
            cx.icon(icon, (start + 8.0, rect.y + rect.h * 0.5), 16.0, ink);
            cx.text(
                Rect::new(start + 16.0 + gap, rect.y, text_w + 2.0, rect.h),
                label,
                13.5,
                ink,
                Align::Left,
            );
        }
    } else {
        cx.text(rect, label, 13.5, ink, Align::Center);
    }
    enabled && opacity > 0.5 && cx.clicked(rect)
}

/// The little round close button at the top right of the playlist dialogs.
fn dialog_close(cx: &mut Cx, key: u32, rect: Rect) -> bool {
    let hover = cx.over_clickable(rect);
    let hv = cx.anims.toggle("playlist_close_hv", key, hover, rate::SNAP);
    if hv > 0.005 {
        cx.draw()
            .round_rect(rect, rect.w * 0.5, fade(theme::raised(), hv));
    }
    cx.icon(
        Icon::X,
        (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
        17.0,
        mix(theme::muted(), theme::fg(), hv),
    );
    cx.clicked(rect)
}

/// Draw the dim veil and the rounded panel behind a playlist dialog, and put the draw layer above
/// the rest of the window. Returns the previous layer to restore.
fn begin_panel(cx: &mut Cx, width: f32, height: f32, w: f32, h: f32) -> (Rect, i32) {
    cx.draw().rect(
        Rect::new(0.0, 0.0, width, height),
        Color::rgba(0, 0, 0, 168),
    );
    let panel = Rect::new(
        ((width - w) * 0.5).round(),
        ((height - h) * 0.5).round().max(8.0),
        w,
        h,
    );
    let layer = cx.draw().set_layer(MENU_LAYER + 1);
    cx.draw().backdrop_rounded(panel, Color::WHITE, 20.0);
    cx.draw().round_rect(panel, 20.0, theme::panel());
    // A hairline keeps the panel's edge readable over a bright background behind the veil.
    cx.draw()
        .round_ring(panel, 20.0, 1.0, fade(theme::raised(), 0.9));
    (panel, layer)
}

/// [`begin_panel`] at a caller-chosen rectangle: the morphing entrance, where the panel is
/// travelling from the New/Import popup's rectangle to the dialog's own.
fn begin_panel_at(cx: &mut Cx, width: f32, height: f32, panel: Rect) -> (Rect, i32) {
    cx.draw().rect(
        Rect::new(0.0, 0.0, width, height),
        Color::rgba(0, 0, 0, 168),
    );
    let layer = cx.draw().set_layer(MENU_LAYER + 1);
    cx.draw().backdrop_rounded(panel, Color::WHITE, 20.0);
    cx.draw().round_rect(panel, 20.0, theme::panel());
    cx.draw()
        .round_ring(panel, 20.0, 1.0, fade(theme::raised(), 0.9));
    (panel, layer)
}

/// Every side of a rectangle moved partway from `a` to `b`.
fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let t = t.clamp(0.0, 1.0);
    Rect::new(
        (a.x + (b.x - a.x) * t).round(),
        (a.y + (b.y - a.y) * t).round(),
        a.w + (b.w - a.w) * t,
        a.h + (b.h - a.h) * t,
    )
}

/// The crop panel's entrance: the veil fades to its dim, and the panel rises a few pixels while
/// fading in, so the menu settles into place rather than flashing onto the page.
fn begin_crop_panel(
    cx: &mut Cx,
    width: f32,
    height: f32,
    w: f32,
    h: f32,
    appear: f32,
    veil: f32,
) -> (Rect, i32) {
    let appear = appear.clamp(0.0, 1.0);
    let veil = veil.clamp(0.0, 1.0);
    cx.draw().rect(
        Rect::new(0.0, 0.0, width, height),
        Color::rgba(0, 0, 0, (168.0 * veil).round() as u8),
    );
    let panel = Rect::new(
        ((width - w) * 0.5).round(),
        (((height - h) * 0.5).round().max(8.0) + (1.0 - appear) * CROP_ENTER_RISE).round(),
        w,
        h,
    );
    let layer = cx.draw().set_layer(MENU_LAYER + 1);
    if appear > 0.001 {
        cx.draw()
            .backdrop_rounded(panel, fade(Color::WHITE, appear), 20.0);
        cx.draw()
            .round_rect(panel, 20.0, fade(theme::panel(), appear));
        cx.draw()
            .round_ring(panel, 20.0, 1.0, fade(theme::raised(), 0.9 * appear));
    }
    (panel, layer)
}

/// The editor's buttons and picture, drawn over the window. Its work is started here (choosing a
/// file, saving) and its own state changed here, since nothing else reads it in the same frame.
pub fn draw_editor(cx: &mut Cx, state: &mut State, width: f32, height: f32, wheel: f32) {
    let Some(editor) = state.playlist_editor.as_ref() else {
        return;
    };
    let stage = editor.stage;
    let replacing = editor.replacing;
    match stage {
        // Choosing a file opens the crop menu at once: it holds the spinner while the preview is
        // prepared, and stays in place (with a spinner over the dimmed picture) while it is baked.
        Stage::Preparing | Stage::Frame | Stage::Saving => {
            draw_crop(cx, state, width, height, wheel)
        }
        Stage::Choose if !replacing => draw_new_dialog(cx, state, width, height),
        Stage::Choose => draw_retry_thumbnail(cx, state, width, height),
    }
}

/// The first step of making a playlist: a large placeholder cover beside a borderless name line,
/// laid out like the playlist's own page rather than a form. Choosing a picture is optional, so
/// Create is live as soon as the name is not blank.
fn draw_new_dialog(cx: &mut Cx, state: &mut State, width: f32, height: f32) {
    let final_w = PANEL_W.min(width - 40.0);
    let pad = PANEL_PAD;
    let error = state
        .playlist_editor
        .as_ref()
        .and_then(|editor| editor.error.clone());
    let error_h = if error.is_some() { 24.0 } else { 0.0 };
    // Header 24 + title 28 + gap 18, then the large placeholder cover, gap 20, footer 38 and
    // bottom pad 26: the first step shares the crop menu's vertical rhythm.
    let final_h = 290.0 + error_h;
    let editor_id = state
        .playlist_editor
        .as_ref()
        .map(|editor| editor.id.clone());
    let key = editor_id.as_deref().map(hash).unwrap_or(0);
    // Opened by choosing New in the popup, the dialog expands out of that popup's panel: the
    // panel travels from there to its own centred rectangle while the popup's tiles fade away
    // and this dialog's content fades in, so the two read as one surface transforming.
    let morph_from = state
        .playlist_editor
        .as_ref()
        .and_then(|editor| editor.morph_from);
    let morph_p = if morph_from.is_some() {
        cx.anims
            .toggle("playlist_editor_morph", key, true, rate::PANEL)
            .clamp(0.0, 1.0)
    } else {
        1.0
    };
    let final_panel = Rect::new(
        ((width - final_w) * 0.5).round(),
        ((height - final_h) * 0.5).round().max(8.0),
        final_w,
        final_h,
    );
    let panel_rect = morph_from.map_or(final_panel, |from| lerp_rect(from, final_panel, morph_p));
    // A press on the veil cancels the dialog, like clicking off any other popup.
    if cx.pointer.pressed && !panel_rect.contains(cx.pointer.pos) {
        state.editor_veil_closed = true;
        close_editor(state);
        return;
    }
    let content_alpha = if morph_from.is_some() {
        smoothstep((morph_p - 0.35) / 0.65)
    } else {
        1.0
    };
    let (panel, layer) = if morph_from.is_some() {
        begin_panel_at(cx, width, height, panel_rect)
    } else {
        begin_panel(cx, width, height, final_w, final_h)
    };
    let inner_w = panel.w - pad * 2.0;
    let x = panel.x + pad;

    if morph_from.is_some() {
        // The popup's two tiles, fading out over the first part of the expansion: at the
        // morph's start they sit exactly where the popup left them, on the panel that is
        // still the popup's panel.
        let tiles_alpha = 1.0 - smoothstep(morph_p / 0.45);
        if tiles_alpha > 0.005 {
            let tiles_w = NEW_MENU_TILE * 2.0 + NEW_MENU_GAP;
            let options = [(Icon::Plus, "New"), (Icon::FolderInput, "Import")];
            for (i, (icon, label)) in options.iter().enumerate() {
                let tx =
                    panel.x + (panel.w - tiles_w) * 0.5 + i as f32 * (NEW_MENU_TILE + NEW_MENU_GAP);
                let ty = panel.y + NEW_MENU_PAD;
                cx.draw().round_rect(
                    Rect::new(tx, ty, NEW_MENU_TILE, NEW_MENU_TILE),
                    10.0,
                    fade(theme::raised(), tiles_alpha),
                );
                cx.icon(
                    *icon,
                    (tx + NEW_MENU_TILE * 0.5, ty + NEW_MENU_TILE * 0.5),
                    48.0,
                    fade(theme::muted(), tiles_alpha),
                );
                cx.text_fit(
                    Rect::new(
                        tx,
                        ty + NEW_MENU_TILE + NEW_MENU_TEXT_GAP,
                        NEW_MENU_TILE,
                        NEW_MENU_TEXT_H,
                    ),
                    label,
                    14.5,
                    fade(theme::fg(), tiles_alpha),
                    Align::Center,
                );
            }
        }
    }

    cx.text(
        Rect::new(x, panel.y + 24.0, inner_w, 28.0),
        "New playlist",
        20.0,
        fade(theme::fg(), content_alpha),
        Align::Left,
    );

    // The placeholder cover is the playlist page's plain, quiet tile. Hovering it reveals the
    // same tinted cover and bare pen with the same spring, and a press chooses its picture.
    let art = Rect::new(x, panel.y + 70.0, NEW_ART, NEW_ART);
    let art_hover = cx.over_clickable(art);
    let art_hv = cx
        .anims
        .toggle("playlist_cover_hover", key, art_hover, rate::SNAP);
    cx.draw()
        .round_rect(art, 12.0, fade(theme::placeholder(), content_alpha));
    // A cover chosen before the title was filled in stays here as a real preview, not lost work.
    let draft = state.playlist_editor.as_ref().and_then(|editor| {
        editor.draft_cover.and_then(|crop| {
            editor
                .framed
                .as_ref()
                .map(|framed| (framed.preview.clone(), crop))
        })
    });
    if let Some((preview, crop)) = draft {
        let texture = cx.gpu.covers.get(&preview).cloned();
        if let Some(texture) = texture.as_ref() {
            let picture = picture_rect_for_crop(art, crop);
            cx.draw().push_clip_rounded(art, 12.0);
            cx.draw()
                .image_rounded(picture, texture, fade(Color::WHITE, content_alpha), 0.0);
            cx.draw().pop_clip();
        } else if !cx.wanted_covers.iter().any(|wanted| wanted == &preview) {
            cx.wanted_covers.push(preview);
        }
    }
    draw_cover_hover(cx, art, 12.0, art_hv * content_alpha);

    // The name stands beside the cover as the page's title does: no box, fill, ring or focus
    // border. It uses the inline title's own editing springs, so its line grows and shrinks with
    // what is typed, and the soft caret and selection fade in rather than flashing on.
    let text_x = art.x + NEW_ART + 24.0;
    let text_w = (x + inner_w - text_x).max(80.0);
    let name_y = art.y + (NEW_ART - NAME_EDIT_H) * 0.5;
    let shown = state
        .playlist_editor
        .as_ref()
        .map(|editor| editor.name.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("Playlist name");
    let edit_needed = cx.text_width(shown, NAME_SIZE);
    let max_edit_width = (text_w - NAME_EDIT_CUSHION).max(60.0);
    let edit_fits = edit_needed + NAME_EDIT_PAD <= max_edit_width;
    let edit_target = (edit_needed + NAME_EDIT_PAD).min(max_edit_width);
    let edit_p = cx
        .anims
        .toggle("playlist_name_edit", key, true, rate::QUICK)
        .clamp(0.0, 1.0);
    let width = cx
        .anims
        .spring("playlist_name_width", key, edit_target, rate::SNAP);
    let line_width = width.max(edit_target);
    let input = Rect::new(
        text_x,
        name_y,
        line_width + if edit_fits { NAME_EDIT_CUSHION } else { 0.0 },
        NAME_EDIT_H,
    );
    {
        let editor = state.playlist_editor.as_mut().expect("editor open");
        if editor.focus_name {
            editor.focus_name = false;
            cx.ui.set_focus("playlist_name");
        }
        let mut style = TextFieldStyle::new(cx.font);
        style.size = NAME_SIZE;
        style.text = fade(theme::fg(), content_alpha);
        style.normal = Color::TRANSPARENT;
        style.hover = Color::TRANSPARENT;
        style.accent = theme::fg();
        style.selection_alpha = (56.0 * edit_p * content_alpha).round() as u8;
        style.corner_radius = 6.0;
        style.border_width = 0.0;
        style.caret = fade(theme::fg(), edit_p * content_alpha);
        style.caret_width = 1.5;
        style.caret_inset = 4.0;
        style.selection_inset = 4.0;
        style.text_inset = 0.0;
        cx.ui
            .text_field("playlist_name", input, &mut editor.name, style);
        playlists::cap_title(&mut editor.name);
        if editor.name.is_empty() {
            cx.text(
                Rect::new(text_x, name_y, line_width, NAME_EDIT_H),
                "Playlist name",
                NAME_SIZE,
                fade(theme::faint(), content_alpha),
                Align::Left,
            );
        }
    }
    if content_alpha >= 0.99 {
        if let Some(editor) = state.playlist_editor.as_ref() {
            draw_title_count(
                cx,
                Rect::new(text_x, name_y + NAME_EDIT_H + 11.0, text_w, 16.0),
                playlists::title_len(&editor.name),
            );
        }
    }

    if let Some(error) = error.as_deref() {
        cx.text_fit(
            Rect::new(x, art.y + NEW_ART + 4.0, inner_w, 18.0),
            error,
            12.5,
            fade(theme::CLOSE_RED, content_alpha),
            Align::Left,
        );
    }
    let choose = content_alpha > 0.5 && art_hover && cx.clicked(art);

    // The crop menu's footer, without its Choose another: compact icon-only pills for cancel and
    // confirm, with the same widths, gap, tones and icons, aligned to the right edge.
    let footer_y = panel.y + panel.h - 26.0 - BUTTON_H;
    let cancel_w = 44.0;
    let save_w = 44.0;
    let gap = 8.0;
    let create_rect = Rect::new(x + inner_w - save_w, footer_y, save_w, BUTTON_H);
    let cancel_rect = Rect::new(create_rect.x - gap - cancel_w, footer_y, cancel_w, BUTTON_H);
    let can_create = state
        .playlist_editor
        .as_ref()
        .is_some_and(|editor| !editor.name.trim().is_empty());
    let cancel = dialog_action(
        cx,
        12,
        cancel_rect,
        "",
        Some(Icon::X),
        Tone::Secondary,
        true,
        content_alpha,
    );
    let create = dialog_action(
        cx,
        13,
        create_rect,
        "",
        Some(Icon::Check),
        Tone::Primary,
        can_create,
        content_alpha,
    );
    cx.draw().set_layer(layer);

    if choose {
        pick_media(state);
    }
    if cancel {
        close_editor(state);
    } else if create {
        match state
            .playlist_editor
            .as_ref()
            .and_then(|editor| editor.draft_cover)
        {
            Some(crop) => submit_framed(state, crop),
            None => create_without_cover(state),
        }
    }
}

/// If a file chosen for replacing a thumbnail could not be opened, the crop menu steps back here
/// to say so and let the listener choose another. The playlist itself is untouched.
fn draw_retry_thumbnail(cx: &mut Cx, state: &mut State, width: f32, height: f32) {
    let w = PANEL_W.min(width - 40.0);
    let pad = PANEL_PAD;
    let inner_w = w - pad * 2.0;
    let h = 204.0;
    // A press on the veil cancels, like clicking off any other popup.
    let panel_rect = Rect::new(
        ((width - w) * 0.5).round(),
        ((height - h) * 0.5).round().max(8.0),
        w,
        h,
    );
    if cx.pointer.pressed && !panel_rect.contains(cx.pointer.pos) {
        state.editor_veil_closed = true;
        close_editor(state);
        return;
    }
    let (panel, layer) = begin_panel(cx, width, height, w, h);
    let x = panel.x + pad;
    cx.text(
        Rect::new(x, panel.y + 26.0, inner_w, 28.0),
        "Update thumbnail",
        20.0,
        theme::fg(),
        Align::Left,
    );
    let close = Rect::new(panel.x + w - pad - 30.0, panel.y + 22.0, 30.0, 30.0);
    let close_clicked = dialog_close(cx, 0, close);
    if let Some(error) = state
        .playlist_editor
        .as_ref()
        .and_then(|editor| editor.error.clone())
    {
        cx.text_fit(
            Rect::new(x, panel.y + 62.0, inner_w, 36.0),
            &error,
            12.5,
            theme::CLOSE_RED,
            Align::Left,
        );
    }
    let footer_y = panel.y + h - 26.0 - BUTTON_H;
    let choose_w = 146.0;
    let cancel_w = 96.0;
    let gap = 10.0;
    let cancel_rect = Rect::new(
        panel.x + w - pad - choose_w - gap - cancel_w,
        footer_y,
        cancel_w,
        BUTTON_H,
    );
    let choose_rect = Rect::new(cancel_rect.x + cancel_w + gap, footer_y, choose_w, BUTTON_H);
    let cancel = dialog_action(
        cx,
        3,
        cancel_rect,
        "Cancel",
        None,
        Tone::Secondary,
        true,
        1.0,
    ) || close_clicked;
    let choose = dialog_action(
        cx,
        4,
        choose_rect,
        "Choose file…",
        None,
        Tone::Primary,
        true,
        1.0,
    );
    cx.draw().set_layer(layer);
    if choose {
        pick_media(state);
    }
    if cancel {
        close_editor(state);
    }
}

/// The crop menu: one large square preview that pans by dragging and zooms with the wheel, with
/// just the actions it needs at the foot. The preview is the exact square that will be saved.
fn draw_crop(cx: &mut Cx, state: &mut State, width: f32, height: f32, wheel: f32) {
    let w = CROP_W.min(width - 40.0);
    let pad = PANEL_PAD;
    let inner = w - pad * 2.0;
    let floor = FRAME_MIN.min(inner);
    let frame_side = cx.snap((height - 154.0).clamp(floor, FRAME_MAX).min(inner));
    // Header 24 + title 28 + gap 18, then the frame, gap 22, footer 38 and bottom pad 24.
    let h = 154.0 + frame_side;
    let Some(editor) = state.playlist_editor.as_ref() else {
        return;
    };
    let replacing = editor.replacing;
    let stage = editor.stage;
    let saving = stage == Stage::Saving;
    let preview_ready = editor
        .framed
        .as_ref()
        .is_some_and(|framed| cx.gpu.covers.contains_key(&framed.preview));
    let interactive = stage == Stage::Frame && preview_ready;

    // The panel rises and fades in over its veil; the veil starts from the current dim when coming
    // from the first-step dialog so there is no bright flash between the two steps.
    let appear = cx
        .anims
        .spring("playlist_crop_enter", 0, 1.0, rate::PANEL)
        .clamp(0.0, 1.0);
    let veil = cx
        .anims
        .spring("playlist_crop_veil", 0, 1.0, rate::QUICK)
        .clamp(0.0, 1.0);
    let saving_t = cx
        .anims
        .toggle("playlist_crop_saving", 0, saving, rate::QUICK);
    // The preview fades and settles in once its texture exists instead of popping onto the well.
    let reveal = cx
        .anims
        .spring(
            "playlist_preview_reveal",
            0,
            if preview_ready { 1.0 } else { 0.0 },
            rate::QUICK,
        )
        .clamp(0.0, 1.0);

    // A press on the veil cancels, like clicking off any other popup. The panel rect is the
    // one `begin_crop_panel` is about to draw, entrance rise included.
    let crop_panel = Rect::new(
        ((width - w) * 0.5).round(),
        (((height - h) * 0.5).round().max(8.0) + (1.0 - appear) * CROP_ENTER_RISE).round(),
        w,
        h,
    );
    if cx.pointer.pressed && !crop_panel.contains(cx.pointer.pos) {
        state.editor_veil_closed = true;
        close_editor(state);
        return;
    }
    let (panel, layer) = begin_crop_panel(cx, width, height, w, h, appear, veil);
    let inner_w = w - pad * 2.0;
    let x = panel.x + pad;

    cx.text(
        Rect::new(x, panel.y + 24.0, inner_w, 28.0),
        if replacing {
            "Crop thumbnail"
        } else {
            "Crop cover"
        },
        20.0,
        fade(theme::fg(), appear),
        Align::Left,
    );

    let frame = Rect::new(
        (panel.x + (w - frame_side) * 0.5).round(),
        (panel.y + 70.0).round(),
        frame_side,
        frame_side,
    );
    let footer_y = frame.y + frame_side + 22.0;
    let mut reset_view = false;
    let mut choose_another = false;
    let mut cancel = false;
    let mut save = false;
    let crop: Option<Framing>;

    {
        let editor = state.playlist_editor.as_mut().expect("editor open");
        if let Some(framed) = editor.framed.as_mut() {
            if interactive {
                let over = cx.pointer_in(frame) && !cx.blocked;
                if over {
                    cx.hand = true;
                }
                if wheel != 0.0 && over {
                    framed.zoom = (framed.zoom + wheel.signum() * ZOOM_STEP).clamp(1.0, ZOOM_MAX);
                }
                if over && cx.pointer.pressed {
                    editor.drag = Some((cx.pointer.pos, framed.pan));
                }
                if !cx.pointer.down {
                    editor.drag = None;
                }
                if let Some((start, pan0)) = editor.drag {
                    framed.pan = (
                        pan0.0 + cx.pointer.pos.0 - start.0,
                        pan0.1 + cx.pointer.pos.1 - start.1,
                    );
                }
                framed.pan = clamp_pan(frame, framed.aspect, framed.zoom, framed.pan);
            } else {
                editor.drag = None;
            }
            let picture = picture_rect(frame, framed.aspect, framed.zoom, framed.pan);
            let texture = cx.gpu.covers.get(&framed.preview).cloned();
            if texture.is_none()
                && !cx
                    .wanted_covers
                    .iter()
                    .any(|wanted| wanted == &framed.preview)
            {
                cx.wanted_covers.push(framed.preview.clone());
            }

            // A quiet well behind the picture. While loading it holds only the spinner; once the
            // texture is ready the picture crossfades in over it.
            cx.draw()
                .round_rect(frame, 16.0, fade(theme::raised(), appear));
            cx.draw().push_clip_rounded(frame, 16.0);
            if let Some(texture) = texture.as_ref() {
                let picture_alpha = if saving {
                    1.0 - 0.62 * saving_t
                } else {
                    reveal
                };
                if picture_alpha > 0.001 {
                    cx.draw().image_rounded(
                        picture,
                        texture,
                        fade(Color::WHITE, appear * picture_alpha),
                        0.0,
                    );
                }
            }
            cx.draw().pop_clip();
            let spinner_alpha = if saving { saving_t } else { 1.0 - reveal };
            if spinner_alpha > 0.004 {
                draw_spinner(
                    cx,
                    (frame.x + frame.w * 0.5, frame.y + frame.h * 0.5),
                    CROP_SPINNER_RADIUS,
                    fade(theme::muted(), appear * spinner_alpha),
                );
            }
            crop = Some(crop_of(frame, picture));
        } else {
            // The file is still being looked at: the crop menu is already in place with the
            // spinner alone in the frame.
            cx.draw()
                .round_rect(frame, 16.0, fade(theme::raised(), appear));
            draw_spinner(
                cx,
                (frame.x + frame.w * 0.5, frame.y + frame.h * 0.5),
                CROP_SPINNER_RADIUS,
                fade(theme::muted(), appear),
            );
            crop = None;
        }
    }

    // Reset stays in the header so its place never moves; it is greyed out until the picture has
    // been moved or zoomed and there is a view to reset.
    let moved = state
        .playlist_editor
        .as_ref()
        .and_then(|editor| editor.framed.as_ref())
        .is_some_and(|framed| framed.zoom > 1.0 || framed.pan != (0.0, 0.0));
    let reset_enabled = moved && interactive;
    let reset_rect = Rect::new(x + inner_w - 78.0, panel.y + 20.0, 78.0, 32.0);
    if dialog_action(
        cx,
        10,
        reset_rect,
        "Reset",
        Some(Icon::Reset),
        Tone::Quiet,
        reset_enabled,
        if reset_enabled { appear } else { 0.45 * appear },
    ) {
        reset_view = true;
    }

    let another_w = 172.0;
    let save_w = 44.0;
    let cancel_w = 44.0;
    let gap = 8.0;
    let choose_rect = Rect::new(x, footer_y, another_w, BUTTON_H);
    if dialog_action(
        cx,
        11,
        choose_rect,
        "Choose another",
        Some(Icon::ArrowLeftRight),
        Tone::Quiet,
        interactive,
        if interactive { appear } else { 0.45 * appear },
    ) {
        choose_another = true;
    }
    let save_rect = Rect::new(x + inner_w - save_w, footer_y, save_w, BUTTON_H);
    let cancel_rect = Rect::new(save_rect.x - gap - cancel_w, footer_y, cancel_w, BUTTON_H);
    let can_save = state
        .playlist_editor
        .as_ref()
        .is_some_and(|editor| replacing || !editor.name.trim().is_empty());
    if dialog_action(
        cx,
        12,
        cancel_rect,
        "",
        Some(Icon::X),
        Tone::Secondary,
        true,
        appear,
    ) {
        cancel = true;
    }
    if dialog_action(
        cx,
        13,
        save_rect,
        "",
        Some(Icon::Check),
        Tone::Primary,
        // For a new playlist, a ready preview is always confirmable. If its name is still empty,
        // confirming keeps the cover and returns to the naming step, where the name field is
        // already focused and its check button stays greyed out until it is filled in.
        interactive && (can_save || !replacing),
        appear,
    ) {
        save = true;
    }
    cx.draw().set_layer(layer);

    if reset_view && interactive {
        if let Some(framed) = state
            .playlist_editor
            .as_mut()
            .and_then(|editor| editor.framed.as_mut())
        {
            framed.zoom = 1.0;
            framed.pan = (0.0, 0.0);
        }
    }
    if choose_another {
        pick_media(state);
    }
    if cancel {
        close_editor(state);
    } else if save {
        if let Some(crop) = crop {
            let named = state
                .playlist_editor
                .as_ref()
                .is_some_and(|editor| editor.replacing || !editor.name.trim().is_empty());
            if named {
                submit_framed(state, crop);
            } else if let Some(editor) = state.playlist_editor.as_mut() {
                editor.draft_cover = Some(crop);
                editor.stage = Stage::Choose;
                editor.focus_name = true;
                editor.drag = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, y: f32, side: f32) -> Rect {
        Rect::new(x, y, side, side)
    }

    #[test]
    fn a_picture_covers_its_frame_at_rest() {
        // A landscape 2:1 picture in a square frame: its height fills the frame, and it is twice as wide.
        let frame = square(0.0, 0.0, 200.0);
        let picture = picture_rect(frame, 2.0, 1.0, (0.0, 0.0));
        assert!((picture.h - 200.0).abs() < 0.01 && (picture.w - 400.0).abs() < 0.01);
        assert_eq!(clamp_pan(frame, 2.0, 1.0, (120.0, 0.0)), (100.0, 0.0));
    }

    #[test]
    fn zooming_leaves_the_picture_covering_the_frame() {
        let frame = square(0.0, 0.0, 200.0);
        let picture = picture_rect(frame, 1.0, 2.0, (0.0, 0.0));
        assert!((picture.w - 400.0).abs() < 0.01 && (picture.h - 400.0).abs() < 0.01);
        let pan = clamp_pan(frame, 1.0, 2.0, (500.0, -500.0));
        assert_eq!(pan, (100.0, -100.0));
    }

    #[test]
    fn a_saved_crop_reproduces_itself_in_a_frame_of_any_size() {
        // A framing made in the crop frame, redrawn in the new-playlist dialog's much smaller
        // cover tile, must still describe the same part of the picture: the pan it came from was
        // in the large frame's pixels, so reusing it there would magnify it heavily.
        let frame = square(0.0, 0.0, 300.0);
        let picture = picture_rect(frame, 2.0, 1.5, (60.0, -30.0));
        let crop = crop_of(frame, picture);
        for side in [136.0, 300.0, 512.0] {
            let tile = square(10.0, 20.0, side);
            let redrawn = crop_of(tile, picture_rect_for_crop(tile, crop));
            assert!((redrawn.x - crop.x).abs() < 1e-4 && (redrawn.y - crop.y).abs() < 1e-4);
            assert!((redrawn.w - crop.w).abs() < 1e-4 && (redrawn.h - crop.h).abs() < 1e-4);
        }
    }

    #[test]
    fn the_crop_is_the_frame_as_a_share_of_the_picture() {
        let frame = square(0.0, 0.0, 200.0);
        // A 400 × 200 picture, its height filling the frame, shifted so the frame sits on its left half.
        let picture = Rect::new(-100.0, 0.0, 400.0, 200.0);
        let crop = crop_of(frame, picture);
        assert!((crop.x - 0.25).abs() < 1e-4 && crop.y.abs() < 1e-4);
        assert!((crop.w - 0.5).abs() < 1e-4 && (crop.h - 1.0).abs() < 1e-4);
    }
}
