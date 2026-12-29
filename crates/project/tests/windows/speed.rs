//! A reset restores the old converter. A changed speed needs physical PCM.

use super::{assert_kept, at_rate, plain, read, with, written};
use project::{Cut, Exact, Project, Sound};
use serde_json::json;
use std::path::Path;

#[test]
fn two_distinct_file_windows_cannot_merge_in_a_slower_playback_view() {
    let whole = plain(96_000, 4_096);
    let reading = |from: u32, speed: &str| {
        let to = (from + 2002).to_string();
        let patch = json!({"from":from.to_string(), "to":to, "speed":speed});
        at_rate(&read(&whole, &patch), 48_000)
    };
    for from in [11, 12] {
        let ordinary = reading(from, "1");
        assert_eq!((ordinary.first, ordinary.end), (6, 1007));
    }
    let (a, b) = (reading(11, "1/2"), reading(12, "1/2"));
    assert_ne!(a, b);
    for w in [a, b] {
        assert_eq!((w.first, w.end), (0, 2002));
        assert_eq!(w.frame_at(2001), Some(2001));
        assert_eq!(w.frame_at(2002), None);
    }
}

#[test]
fn a_faster_backwards_reading_preserves_the_tail_and_both_ramp_endpoints() {
    // The fades have 3 and 4 frames of 48 kHz.
    let patch = json!({"backwards":true, "speed":"4/2", "fade_in":"1/16000",
        "fade_out":"1/12000", "later":[1,2]});
    let song = read(&plain(44_100, 12), &patch);
    // At twice the speed the positions are strictly before 6/44100 seconds. At 44.1 kHz the
    // fades last 2.76 and 3.68 frames, and only 3 are left for the second.
    for (rate, duration, a, b) in [(44_100, 6, 3, 3), (48_000, 7, 3, 4), (96_000, 14, 6, 8)] {
        let w = at_rate(&song, rate);
        assert_eq!((w.first, w.end, w.fade_in, w.fade_out), (0, duration, a, b));
        assert_eq!(w.gain_at(0).to_bits(), 0);
        assert_eq!(w.gain_at(a - 1).to_bits(), 1.0_f32.to_bits());
        assert_eq!(w.gain_at(duration - 1).to_bits(), 0);
    }
    let reading = json!({"sound":song.sounds[0].id, "from":"0", "backwards":true, "speed":"2",
        "fade_in":"1/16000", "fade_out":"1/12000", "later":[1,2]});
    assert_eq!(written(&song)["clips"][0]["sounds"][0]["reading"], reading);
}

#[test]
fn a_crossfade_can_be_the_last_user_of_an_original_recording() {
    let mut song = plain(48_000, 96_000);
    let other = Sound::new(Path::new("B.wav"), "dc".repeat(32), (96_000, 192_000, 2));
    let id = other.id;
    song.sounds.push(other);
    let mut text = with(&song, &json!({"to":"24000", "fade_in":"1/1500"}));
    let join = json!({"before":"1", "reading":{"sound":id, "from":"0", "to":"96000",
        "speed":"1/2", "future":3}});
    text["clips"][0]["sounds"][0]["join"] = join;
    let song = Project::from_text(&text.to_string()).unwrap();
    assert_eq!(written(&song), text);
    let mut joined = song.clips[0].sounds[0].clone();
    let speeds = |piece: &Cut| {
        piece
            .file_speeds()
            .map(|(id, s)| (id, s.ratio()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        speeds(&joined),
        [(joined.reading.sound, (1, 1)), (id, (1, 2))]
    );
    joined.reading.sound = id;
    assert_eq!(speeds(&joined), [(id, (1, 1)), (id, (1, 2))]);
    joined.crossfade = None;
    assert_eq!(speeds(&joined), [(id, (1, 1))]);
    let cut = song.cut(&song.clips[0].sounds[0], 48_000).unwrap();
    let other = cut.crossfade.unwrap();
    let old = other.window.unwrap();
    assert_eq!(old.end - old.first, 96_000);
}

#[test]
fn a_bad_speed_or_an_advance_past_the_end_never_exposes_a_different_cut() {
    let whole = read(&plain(48_000, 200), &json!({"to":"20"}));
    for speed in [
        json!("0"),
        json!("1/0"),
        json!("0/1"),
        json!("1/3"),
        json!("3"),
        json!("1/2/2"),
        json!("4294967296/2147483648"),
        json!(1.25),
        json!(null),
        json!({"extra":true}),
    ] {
        let text = with(&whole, &json!({"speed":speed}));
        assert_kept(&text, "read", &speed.to_string());
    }
    // There are 10 frames at twice the speed, and 40 at half.
    for (speed, advance) in [("2", "1/4800"), ("2", "1/2"), ("1/2", "1/1200")] {
        let text = with(&whole, &json!({"speed":speed, "advance":advance}));
        assert_kept(&text, "played", advance);
    }
}

fn at_speed(p: u32, q: u32) -> project::SoundSettings {
    project::SoundSettings {
        speed: model::Speed::new(p, q),
        ..project::SoundSettings::default()
    }
}

#[test]
fn time_and_fades_move_in_one_edit_or_the_whole_song_stays_as_it_was() {
    let mut history = project::History::new(plain(48_000, 24));
    let original = history.now().to_text();
    let selected = history.now().clip_sounds(0, 48_000).unwrap();
    let settings = project::SoundSettings {
        reverse: Some(true),
        fade_in: Some(30),
        fade_out: Some(18),
        ..at_speed(1, 2)
    };
    let preview = selected.preview(0, settings).unwrap();
    assert_eq!((preview.first, preview.end, preview.reverse), (0, 48, true));
    assert_eq!((preview.fade_in, preview.fade_out), (30, 18));
    assert_eq!(history.now().to_text(), original);
    let plan = selected
        .edit(None, project::SoundChange::Set(settings))
        .unwrap();
    history.edit("Speed", |song| song.apply(&plan));
    let edited = history.now().to_text();
    assert_eq!(at_rate(history.now(), 48_000), preview);
    let id = history.now().sounds[0].id;
    assert_eq!(history.now().sped_sounds(), [id].into_iter().collect());
    let again = history.now().clip_sounds(0, 48_000).unwrap();
    again.preview(0, at_speed(2, 1)).unwrap_err();
    again
        .edit(None, project::SoundChange::Set(at_speed(2, 1)))
        .unwrap_err();
    assert_eq!(history.now().to_text(), edited);
    assert!(history.undo());
    assert_eq!(history.now().to_text(), original);
    assert!(history.redo());
    assert_eq!(history.now().to_text(), edited);
    let reset = project::SoundSettings {
        gain: None,
        speed: Some(model::Speed::NORMAL),
        reverse: Some(false),
        fade_in: Some(0),
        fade_out: Some(0),
    };
    let plan = again.edit(None, project::SoundChange::Set(reset)).unwrap();
    history.edit("Reset", |song| song.apply(&plan));
    assert_eq!(history.now().to_text(), original);
    assert!(history.now().sped_sounds().is_empty());
}

#[test]
fn a_saved_advance_keeps_the_full_filter_interval_in_both_directions() {
    for reverse in [false, true] {
        let patch = json!({"from":"11", "to":"2013", "speed":"3/4", "advance":"31/48000",
            "backwards":reverse, "fade_in":"1/600"});
        let song = read(&plain(96_000, 4_096), &patch);
        // The step is 1.5 samples, duration ceil(2002 / 1.5) = 1335.
        for (rate, first, end, count) in [(48_000, 31, 1335, 80), (96_000, 62, 2670, 160)] {
            let w = at_rate(&song, rate);
            assert_eq!(
                (w.first, w.end, w.fade_in, w.reverse),
                (first, end, count, reverse)
            );
            assert_eq!(w.frame_at(0), Some(first));
            let original = w.original.unwrap();
            assert_eq!(
                (original.first, original.end, original.rate, original.output),
                (11, 2013, 96_000, rate)
            );
            assert_eq!(
                original.whole_at(first, reverse),
                Some(if reverse { 1966 } else { 57 })
            );
        }
    }
}

#[test]
fn no_selected_cut_changes_if_another_would_lose_its_fade() {
    let mut song = plain(48_000, 1200);
    let mut other = song.clips[0].sounds[0].clone();
    other.at = timing::Quarters::whole(1);
    other.reading.from = Exact::whole(1188);
    song.clips[0].sounds.push(other);
    let selected = song.clip_sounds(0, 48_000).unwrap();
    let settings = project::SoundSettings {
        fade_in: Some(7),
        ..at_speed(2, 1)
    };
    assert_eq!(selected.preview(0, settings).unwrap().end, 600);
    selected.preview(1, settings).unwrap_err();
    let before = song.to_text();
    selected
        .edit(None, project::SoundChange::Set(settings))
        .unwrap_err();
    assert_eq!(song.to_text(), before);
    let one = selected
        .edit(Some(0), project::SoundChange::Set(settings))
        .unwrap();
    song.apply(&one);
    assert_eq!(at_rate(&song, 48_000).end, 600);
    assert_eq!(song.clips[0].sounds[1].reading.to, None);
}

#[test]
fn a_permitted_file_conversion_cannot_commit_a_speed_outside_the_filter_budget() {
    use project::{SoundChange, SoundSettings};
    // The reduced rate ratio 192:1 is accepted by the file converter.
    // 5/4 is still inside the reader limit, but twice speed needs 384:1.
    let p = plain(1_536_000, 153_600);
    let panel = p.clip_sounds(0, 8_000).unwrap();
    let small = SoundSettings {
        speed: model::Speed::new(5, 4),
        ..SoundSettings::default()
    };
    panel.preview(0, small).expect("a step of 240");
    panel
        .edit(None, SoundChange::Set(small))
        .expect("a step of 240");
    let large = SoundSettings {
        speed: model::Speed::new(2, 1),
        ..SoundSettings::default()
    };
    panel.preview(0, large).expect_err("a step of 384");
    panel
        .edit(None, SoundChange::Set(large))
        .expect_err("a step of 384");
    assert_eq!(p.clips[0].sounds[0].reading.speed, model::Speed::NORMAL);
}
