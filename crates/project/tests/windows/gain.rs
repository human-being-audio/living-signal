//! A level cannot silently turn a whole file into a time selection.

use super::{assert_kept, plain, with, written};
use project::{Exact, Project};
use serde_json::json;

#[test]
fn gain_alone_adds_no_saved_interval_and_zero_is_not_said() {
    let whole = plain(44_100, 441_000);
    let sound = whole.sounds[0].id;
    for amount in [-600, -599, -200, -1, 0, 1, 60] {
        let mut text = with(&whole, &json!({"from":"441", "gain_tenths":amount}));
        text["clips"][0]["sounds"][0]["future"] = json!({"take": "second"});
        let read = Project::from_text(&text.to_string()).unwrap();
        let mut reading = json!({"sound": sound, "from": "441"});
        if amount != 0 {
            reading["gain_tenths"] = json!(amount);
        }
        let cut = json!({"number": 1, "at": "0", "future": {"take": "second"}, "reading": reading});
        let saved = written(&read);
        assert_eq!(saved["clips"][0]["sounds"], json!([cut]));
        assert_eq!(Project::from_text(&saved.to_string()).unwrap(), read);
    }
}

#[test]
fn an_invalid_gain_on_either_side_cannot_expose_a_loud_recording() {
    let whole = plain(48_000, 96_000);
    let sound = whole.sounds[0].id;
    for bad in [
        json!(61),
        json!(-601),
        json!(1.3),
        json!(null),
        json!("0"),
        json!(u64::MAX),
    ] {
        assert_kept(
            &with(&whole, &json!({"gain_tenths":bad})),
            "read",
            &bad.to_string(),
        );
        let mut text = with(&whole, &json!({"to":"24000", "fade_in":"1/1500"}));
        let reading = json!({"sound":sound, "from":"0", "gain_tenths":bad});
        text["clips"][0]["sounds"][0]["join"] = json!({"before":"1", "reading":reading});
        assert_kept(&text, "read", &format!("{bad} on the other side"));
    }
}

#[test]
fn the_last_copy_of_an_outgoing_gain_is_still_there() {
    let whole = plain(48_000, 96_000);
    let mut text = with(&whole, &json!({"to":"24000", "fade_in":"1/1500"}));
    let reading = json!({"sound":whole.sounds[0].id, "from":"0", "gain_tenths":-315});
    text["clips"][0]["sounds"][0]["join"] = json!({"before":"1", "reading":reading});
    let read = Project::from_text(&text.to_string()).unwrap();
    assert_eq!(written(&read), text);
    let cut = read.cut(&read.clips[0].sounds[0], 48_000).unwrap();
    let outgoing = cut.crossfade.as_ref().unwrap().window.unwrap();
    assert_eq!(outgoing.gain.tenths(), -315);
}

#[test]
fn changing_only_the_level_keeps_exact_offsets_and_clears_in_one_undo() {
    use model::ClipGain;
    use project::{History, SoundChange, SoundSettings};
    use timing::Quarters;

    let mut song = plain(44_100, 441_000);
    song.clips[0].sounds[0].reading.from = Exact::whole(441);
    song.clips[0].sounds[0].offset = Quarters::new(1, 3).unwrap();
    let before = song.to_text();
    let mut history = History::new(song);
    let selection = history.now().clip_sounds(0, 48_000).unwrap();
    let change = SoundSettings {
        gain: ClipGain::from_tenths(-35),
        ..SoundSettings::default()
    };
    let plan = selection.edit(None, SoundChange::Set(change)).unwrap();
    history.edit("Gain", |s| s.apply(&plan));
    let piece = &history.now().clips[0].sounds[0];
    assert_eq!(piece.reading.to, None);
    let prepared = history.now().cut(piece, 48_000).unwrap();
    assert_eq!(prepared.offset, Quarters::new(1, 3).unwrap());
    let reading = prepared.window().unwrap();
    assert_eq!(reading.gain.tenths(), -35);
    assert_eq!((reading.first, reading.end), (480, 480_000));
    let after = history.now().to_text();
    assert!(history.undo());
    assert_eq!(history.now().to_text(), before);
    assert!(history.redo());
    assert_eq!(history.now().to_text(), after);
    let reset = SoundSettings {
        gain: Some(ClipGain::UNITY),
        ..SoundSettings::default()
    };
    let clear = history
        .now()
        .clip_sounds(0, 48_000)
        .unwrap()
        .edit(None, SoundChange::Set(reset))
        .unwrap();
    history.edit("Gain", |s| s.apply(&clear));
    assert_eq!(history.now().to_text(), before);
}
