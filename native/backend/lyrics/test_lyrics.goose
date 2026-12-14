// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// test_lyrics.goose -- standalone harness for model.goose, lrc.goose and
// ttml.goose. Mirrors every Rust #[cfg(test)] case:
//   model.rs (6): one_cue_is_plain_not_synced, synced_sorts_and_keeps_pauses,
//     no_text_is_no_lyrics, plain_trims_outer_blanks_only,
//     active_line_is_the_last_one_started, length_must_be_positive_and_finite
//   lrc.rs (9): basic_lines_and_fraction_widths, repeated_stamps_repeat_the_line,
//     metadata_tags_are_not_lines, offset_shifts_every_stamp_and_never_goes_negative,
//     bracketed_words_stay_in_the_text, bom_and_crlf_are_accepted,
//     a_timed_empty_line_is_a_pause, no_stamps_is_not_synced,
//     every_line_at_zero_is_plain
//   ttml.rs (8): reads_a_real_word_timed_document, spaces_between_word_spans_survive,
//     entities_are_resolved, a_line_without_begin_takes_its_div, clock_forms,
//     untimed_text_is_plain, empty_document_has_no_lyrics,
//     malformed_xml_is_an_error_not_a_miss
// Option<T> becomes (value, ok); Body::Synced/Plain become kind checks
// plus per-line time/text checks. The TTML sample is the exact bytes of
// crates/yt-lyrics/tests/fixtures/boidu_sample.ttml, escaped.
// Prints PASS/FAIL per case, exits nonzero if any case fails.
// Run: goose build test_lyrics.goose && ./test_lyrics

import std;
import model;
import lrc;
import ttml;

var failures: i64 = 0;
var checks:   i64 = 0;

fn check(ok: bool, name: const u8[:]) {
    checks += 1;
    if ok {
        print("PASS ", name);
    } else {
        failures += 1;
        print("FAIL ", name);
    }
}

fn line_eq(ln: TimedLine&, time_ms: u64, text: const u8[:]) -> bool {
    return ln.time_ms == time_ms && line_text(ln) == text;
}

fn text_eq(ln: TimedLine&, text: const u8[:]) -> bool {
    return line_text(ln) == text;
}

// Build a TimedLine input array from nothing yet: tests push into it.
fn input_lines() -> TimedLine[>..] {
    var lines: TimedLine[>..] = [];
    return lines;
}

const SAMPLE: const u8[:] = "<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\" xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\" itunes:timing=\"Word\" xml:lang=\"en\"><head><metadata><ttm:agent type=\"person\" xml:id=\"v1\"><ttm:name type=\"full\">Vocal 1</ttm:name></ttm:agent><iTunesMetadata xmlns=\"http://music.apple.com/lyric-ttml-internal\" leadingSilence=\"0\"><translations/><songwriters><songwriter>Freddie Mercury</songwriter></songwriters><audio lyricOffset=\"0.148\" role=\"spatial\"/></iTunesMetadata></metadata></head><body dur=\"5:54.320\"><div begin=\"0.000\" end=\"50.625\" itunes:songPart=\"Intro\"><p begin=\"0.000\" end=\"2.956\" itunes:key=\"L1\" ttm:agent=\"v1\"><span begin=\"0.000\" end=\"0.508\">Is</span> <span begin=\"0.508\" end=\"0.856\">this</span> <span begin=\"0.856\" end=\"1.274\">the</span> <span begin=\"1.274\" end=\"2.107\">real</span> <span begin=\"2.107\" end=\"2.956\">life?</span></p><p begin=\"3.775\" end=\"6.286\" itunes:key=\"L2\" ttm:agent=\"v1\"><span begin=\"3.775\" end=\"4.190\">Is</span> <span begin=\"4.190\" end=\"4.576\">this</span> <span begin=\"4.576\" end=\"4.941\">just</span> <span begin=\"4.941\" end=\"5.324\">fan</span><span begin=\"5.324\" end=\"5.577\">ta</span><span begin=\"5.577\" end=\"6.286\">sy?</span></p><p begin=\"7.176\" end=\"10.086\" itunes:key=\"L3\" ttm:agent=\"v1\"><span begin=\"7.176\" end=\"7.609\">Caught</span> <span begin=\"7.609\" end=\"8.059\">in</span> <span begin=\"8.059\" end=\"8.477\">a</span> <span begin=\"8.477\" end=\"9.208\">land</span><span begin=\"9.208\" end=\"10.086\">slide</span></p><p begin=\"10.137\" end=\"14.364\" itunes:key=\"L4\" ttm:agent=\"v1\"><span begin=\"10.137\" end=\"10.537\">No</span> <span begin=\"10.537\" end=\"10.913\">es</span><span begin=\"10.952\" end=\"11.370\">cape</span> <span begin=\"11.370\" end=\"11.779\">from</span> <span begin=\"11.779\" end=\"12.180\">re</span><span begin=\"12.180\" end=\"12.545\">al</span><span begin=\"12.545\" end=\"12.914\">i</span><span begin=\"12.914\" end=\"14.364\">ty</span></p><p begin=\"14.657\" end=\"17.530\" itunes:key=\"L5\" ttm:agent=\"v1\"><span begin=\"14.657\" end=\"15.040\">Op</span><span begin=\"15.040\" end=\"15.475\">en</span> <span begin=\"15.475\" end=\"15.943\">your</span> <span begin=\"15.943\" end=\"17.530\">eyes</span></p><p begin=\"17.710\" end=\"24.986\" itunes:key=\"L6\" ttm:agent=\"v1\"><span begin=\"17.710\" end=\"18.128\">Look</span> <span begin=\"18.128\" end=\"18.543\">up</span> <span begin=\"18.543\" end=\"18.993\">to</span> <span begin=\"18.993\" end=\"19.411\">the</span> <span begin=\"19.411\" end=\"20.377\">skies</span> <span begin=\"20.377\" end=\"21.277\">and</span> <span begin=\"21.277\" end=\"24.986\">see</span></p><p begin=\"25.011\" end=\"28.468\" itunes:key=\"L7\" ttm:agent=\"v1\"><span begin=\"25.011\" end=\"25.444\">I'm</span> <span begin=\"25.444\" end=\"25.862\">just</span> <span begin=\"25.862\" end=\"26.315\">a</span> <span begin=\"26.344\" end=\"27.194\">poor</span> <span begin=\"27.194\" end=\"28.444\">boy</span> <span ttm:role=\"x-bg\"><span begin=\"25.102\" end=\"27.599\">(Ooh,</span> <span begin=\"27.599\" end=\"28.468\">poor)</span></span></p></div></body></tt>";

fn main() {
    // ---- model.rs: one_cue_is_plain_not_synced (model.rs:146-156) ----
    {
        var lines = input_lines();
        lines.push(timed_line(0, "a"));
        lines.push(timed_line(0, "b"));
        lines.push(timed_line(0, "c"));
        let ly, ok = lyrics_synced(Source.Lrclib, copy(lines));
        check(ok && ly.kind == BodyKind.Plain && ly.lines.len == 3
            && text_eq(ly.lines[0], "a") && text_eq(ly.lines[1], "b") && text_eq(ly.lines[2], "c"),
            "model/one_cue_is_plain_not_synced");
    }

    // ---- model.rs: synced_sorts_and_keeps_pauses (model.rs:159-173) ----
    {
        var lines = input_lines();
        lines.push(timed_line(5000, "later"));
        lines.push(timed_line(1000, ""));
        lines.push(timed_line(2000, "first"));
        let ly, ok = lyrics_synced(Source.Boidu, copy(lines));
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 3
            && line_eq(ly.lines[0], 1000, "") && line_eq(ly.lines[1], 2000, "first")
            && line_eq(ly.lines[2], 5000, "later"),
            "model/synced_sorts_and_keeps_pauses");
    }

    // ---- model.rs: no_text_is_no_lyrics (model.rs:176-179) ----
    {
        var lines = input_lines();
        lines.push(timed_line(1000, "  "));
        let _, ok_synced = lyrics_synced(Source.Boidu, copy(lines));
        var plain_in = input_lines();
        plain_in.push(timed_line(0, ""));
        plain_in.push(timed_line(0, " "));
        let _, ok_plain = lyrics_plain(Source.Lrclib, copy(plain_in));
        check(!ok_synced && !ok_plain, "model/no_text_is_no_lyrics");
    }

    // ---- model.rs: plain_trims_outer_blanks_only (model.rs:182-198) ----
    {
        var lines = input_lines();
        lines.push(timed_line(0, ""));
        lines.push(timed_line(0, "verse"));
        lines.push(timed_line(0, ""));
        lines.push(timed_line(0, "chorus"));
        lines.push(timed_line(0, "  "));
        let ly, ok = lyrics_plain(Source.Lrclib, copy(lines));
        check(ok && ly.kind == BodyKind.Plain && ly.lines.len == 3
            && text_eq(ly.lines[0], "verse") && text_eq(ly.lines[1], "") && text_eq(ly.lines[2], "chorus"),
            "model/plain_trims_outer_blanks_only");
    }

    // ---- model.rs: active_line_is_the_last_one_started (model.rs:200-213) ----
    {
        var lines = input_lines();
        lines.push(timed_line(1000, "a"));
        lines.push(timed_line(3000, "b"));
        lines.push(timed_line(3000, "b2"));
        lines.push(timed_line(9000, "c"));
        check(active_line(lines, 0) == -1
            && active_line(lines, 999) == -1
            && active_line(lines, 1000) == 0
            && active_line(lines, 3000) == 2
            && active_line(lines, 500000) == 3,
            "model/active_line_is_the_last_one_started");
    }

    // ---- model.rs: length_must_be_positive_and_finite (model.rs:216-229) ----
    {
        var q: Query = Query {
            video_id:     "v", title: "t", artist: "a",
            has_album:    false, album: "",
            has_duration: true, duration_secs: 0.0,
        };
        let _, ok_zero = query_length(q);
        let nan_v, _ = parse_flt("nan");
        q.duration_secs = nan_v;
        let _, ok_nan = query_length(q);
        q.duration_secs = 215.4;
        let len_v, ok_len = query_length(q);
        check(!ok_zero && !ok_nan && ok_len && len_v == 215.4,
            "model/length_must_be_positive_and_finite");
    }

    // ---- lrc.rs: basic_lines_and_fraction_widths (lrc.rs:100-110) ----
    {
        let ly, ok = lrc_parse(Source.Lrclib, "[00:01.00]one\n[00:03.5]two\n[01:02.345]three");
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 3
            && line_eq(ly.lines[0], 1000, "one") && line_eq(ly.lines[1], 3500, "two")
            && line_eq(ly.lines[2], 62345, "three"),
            "lrc/basic_lines_and_fraction_widths");
    }

    // ---- lrc.rs: repeated_stamps_repeat_the_line (lrc.rs:113-123) ----
    {
        let ly, ok = lrc_parse(Source.Lrclib, "[00:10.00][01:05.00]chorus\n[00:05.00]verse");
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 3
            && line_eq(ly.lines[0], 5000, "verse") && line_eq(ly.lines[1], 10000, "chorus")
            && line_eq(ly.lines[2], 65000, "chorus"),
            "lrc/repeated_stamps_repeat_the_line");
    }

    // ---- lrc.rs: metadata_tags_are_not_lines (lrc.rs:126-129) ----
    {
        let ly, ok = lrc_parse(Source.Lrclib, "[ar:Queen]\n[ti:Song]\n[by:someone]\n[00:01.00]hi\n[00:02.00]there");
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 2
            && line_eq(ly.lines[0], 1000, "hi") && line_eq(ly.lines[1], 2000, "there"),
            "lrc/metadata_tags_are_not_lines");
    }

    // ---- lrc.rs: offset_shifts_every_stamp_and_never_goes_negative (lrc.rs:132-135) ----
    {
        let ly, ok = lrc_parse(Source.Lrclib, "[offset:+500]\n[00:02.00]x\n[00:00.20]early");
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 2
            && line_eq(ly.lines[0], 0, "early") && line_eq(ly.lines[1], 1500, "x"),
            "lrc/offset_shifts_every_stamp_and_never_goes_negative");
    }

    // ---- lrc.rs: bracketed_words_stay_in_the_text (lrc.rs:138-144) ----
    {
        let ly, ok = lrc_parse(Source.Lrclib, "[00:01.00][Chorus] la la\n[00:03.00]tail");
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 2
            && line_eq(ly.lines[0], 1000, "[Chorus] la la") && line_eq(ly.lines[1], 3000, "tail"),
            "lrc/bracketed_words_stay_in_the_text");
    }

    // ---- lrc.rs: bom_and_crlf_are_accepted (lrc.rs:147-150) ----
    {
        var text: u8[>..] = [];
        push_utf8(text, 0xFEFF);
        text.append("[00:01.00]a\r\n[00:02.00]b\r\n");
        let ly, ok = lrc_parse(Source.Lrclib, text);
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 2
            && line_eq(ly.lines[0], 1000, "a") && line_eq(ly.lines[1], 2000, "b"),
            "lrc/bom_and_crlf_are_accepted");
    }

    // ---- lrc.rs: a_timed_empty_line_is_a_pause (lrc.rs:153-159) ----
    {
        let ly, ok = lrc_parse(Source.Lrclib, "[00:01.00]a\n[00:04.00]\n[00:06.00]b");
        check(ok && ly.kind == BodyKind.Synced && ly.lines.len == 3
            && line_eq(ly.lines[0], 1000, "a") && line_eq(ly.lines[1], 4000, "")
            && line_eq(ly.lines[2], 6000, "b"),
            "lrc/a_timed_empty_line_is_a_pause");
    }

    // ---- lrc.rs: no_stamps_is_not_synced (lrc.rs:162-164) ----
    {
        let _, ok = lrc_parse(Source.Lrclib, "just words\nmore words");
        check(!ok, "lrc/no_stamps_is_not_synced");
    }

    // ---- lrc.rs: every_line_at_zero_is_plain (lrc.rs:167-170) ----
    {
        let ly, ok = lrc_parse(Source.Lrclib, "[00:00.00]a\n[00:00.00]b");
        check(ok && ly.kind == BodyKind.Plain && ly.lines.len == 2
            && text_eq(ly.lines[0], "a") && text_eq(ly.lines[1], "b"),
            "lrc/every_line_at_zero_is_plain");
    }

    // ---- ttml.rs: reads_a_real_word_timed_document (ttml.rs:147-167) ----
    {
        let ly, has, err = ttml_parse(Source.Boidu, SAMPLE);
        var sorted_ok = true;
        var bg_found = false;
        var i: i64 = 1;
        while i < ly.lines.len {
            if ly.lines[i - 1].time_ms > ly.lines[i].time_ms { sorted_ok = false; }
            i++;
        }
        var j: i64 = 0;
        while j < ly.lines.len {
            if find(line_text(ly.lines[j]), "(Ooh, poor)") >= 0 { bg_found = true; }
            j++;
        }
        check(!err && has && ly.source == Source.Boidu
            && ly.kind == BodyKind.Synced && ly.lines.len == 7
            && line_eq(ly.lines[0], 0, "Is this the real life?")
            && sorted_ok && bg_found,
            "ttml/reads_a_real_word_timed_document");
    }

    // ---- ttml.rs: spaces_between_word_spans_survive (ttml.rs:170-175) ----
    {
        let ly, has, err = ttml_parse(Source.Boidu,
            "<tt><body><div><p begin=\"1\"><span begin=\"1\">Is</span> <span begin=\"2\">this</span></p><p begin=\"3\">ok</p></div></body></tt>");
        check(!err && has && ly.kind == BodyKind.Synced && ly.lines.len == 2
            && line_eq(ly.lines[0], 1000, "Is this") && line_eq(ly.lines[1], 3000, "ok"),
            "ttml/spaces_between_word_spans_survive");
    }

    // ---- ttml.rs: entities_are_resolved (ttml.rs:178-189) ----
    {
        let ly, has, err = ttml_parse(Source.Boidu,
            "<tt><body><div><p begin=\"1\">Rock &amp; roll &#39;n&#39; &apos;x&apos; &lt;3</p><p begin=\"2\">two</p></div></body></tt>");
        check(!err && has && ly.kind == BodyKind.Synced && ly.lines.len == 2
            && line_eq(ly.lines[0], 1000, "Rock & roll 'n' 'x' <3")
            && line_eq(ly.lines[1], 2000, "two"),
            "ttml/entities_are_resolved");
    }

    // ---- ttml.rs: a_line_without_begin_takes_its_div (ttml.rs:192-199) ----
    {
        let ly, has, err = ttml_parse(Source.Boidu,
            "<tt><body><div begin=\"10\"><p>early</p></div><div begin=\"20\"><p begin=\"21.5\">own</p></div></body></tt>");
        check(!err && has && ly.kind == BodyKind.Synced && ly.lines.len == 2
            && line_eq(ly.lines[0], 10000, "early") && line_eq(ly.lines[1], 21500, "own"),
            "ttml/a_line_without_begin_takes_its_div");
    }

    // ---- ttml.rs: clock_forms (ttml.rs:202-211) ----
    {
        let t0, ok0 = ttml_parse_time("0.000");
        let t1, ok1 = ttml_parse_time("5:54.320");
        let t2, ok2 = ttml_parse_time("1:02:03.5");
        let t3, ok3 = ttml_parse_time("1.5s");
        let t4, ok4 = ttml_parse_time("1500ms");
        let _, ok5 = ttml_parse_time("-1");
        let _, ok6 = ttml_parse_time("soon");
        check(ok0 && t0 == 0 && ok1 && t1 == 354320 && ok2 && t2 == 3723500
            && ok3 && t3 == 1500 && ok4 && t4 == 1500 && !ok5 && !ok6,
            "ttml/clock_forms");
    }

    // ---- ttml.rs: untimed_text_is_plain (ttml.rs:214-222) ----
    {
        let ly, has, err = ttml_parse(Source.Boidu,
            "<tt><body><div><p>one</p><p>two</p></div></body></tt>");
        check(!err && has && ly.kind == BodyKind.Plain && ly.lines.len == 2
            && text_eq(ly.lines[0], "one") && text_eq(ly.lines[1], "two"),
            "ttml/untimed_text_is_plain");
    }

    // ---- ttml.rs: empty_document_has_no_lyrics (ttml.rs:225-227) ----
    {
        let _, has, err = ttml_parse(Source.Boidu, "<tt><body/></tt>");
        check(!err && !has, "ttml/empty_document_has_no_lyrics");
    }

    // ---- ttml.rs: malformed_xml_is_an_error_not_a_miss (ttml.rs:230-232) ----
    {
        let _, _, err = ttml_parse(Source.Boidu, "<tt><body><p begin=\"1\">oops</div>");
        check(err, "ttml/malformed_xml_is_an_error_not_a_miss");
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
