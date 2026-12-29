//! Edits that were made for a note that has gone since.

use project::{SoundChange, SoundSettings};

use super::*;

const UP: Chord = Chord::Move {
    by: Quarters::ZERO,
    keys: 1,
};

/// Cut the last note of the phrase and paste it where it was. The song looks as before,
/// down to the order of its notes, but the last one is 4 now.
fn replace_last(song: &mut History) {
    let start = song.now().clone();
    let last = hits(song, 0, &[3]);
    let (copied, cut) = song.now().cut_notes(&last).expect("a note");
    apply(song, &cut);
    let paste = song.now().paste_notes(&copied, PHRASE, q(4, 1));
    apply(song, &paste.expect("there is room"));
    assert_eq!(song.now(), &start);
    let expected = [(1, 60, q(0, 1)), (2, 64, q(2, 1)), (4, 67, q(4, 1))];
    assert_eq!(notes(&song.now().clips[0]), expected);
}

/// It does nothing, not even to the numbers.
fn refuses(song: &mut History, edit: &Edit) {
    let before = song.now().clone();
    let numbers = notes(&before.clips[0]);
    apply(song, edit);
    assert_eq!(song.now(), &before, "{}", edit.name());
    assert_eq!(notes(&song.now().clips[0]), numbers, "{}", edit.name());
}

#[test]
fn an_edit_is_about_the_note_that_it_was_made_for() {
    let mut song = song();
    let old = hits(&song, 0, &[3]);
    let waiting = song.now().chord(&old, UP).expect("it can move");
    replace_last(&mut song);
    let stale = "Select the notes again";
    assert_eq!(song.now().preview_chord(&old, UP), Err(stale));
    refuses(&mut song, &waiting);

    // One that moved away and one that took its place are not mixed up either.
    let mut song = self::song();
    let (first, second) = (hits(&song, 0, &[1]), hits(&song, 0, &[2]));
    let by = |by, keys| Chord::Move { by, keys };
    chord(&mut song, &second, by(q(3, 1), 0));
    chord(&mut song, &first, by(q(2, 1), 4));
    assert_eq!(hits(&song, 0, &[1]), second, "the same beat and key");
    assert_eq!(song.now().preview_chord(&second, UP), Err(stale));
}

/// Two ways on from one version can reach the same highest number.
#[test]
fn an_edit_from_before_an_undo_is_not_made_after_another_one() {
    let mut song = song();
    replace_last(&mut song);
    let new = hits(&song, 0, &[4]);
    let waiting = song.now().chord(&new, UP).expect("it can move");
    assert!(song.undo() && song.undo());
    apply(&mut song, &add(0, note(6, 72)));
    let other = hits(&song, 0, &[4]);
    chord(&mut song, &other, Chord::Delete);
    assert_eq!(song.now().clips[0].numbers, 4);
    refuses(&mut song, &waiting);
}

/// These replace all the clips at once, and would bring back the old numbers.
#[test]
fn an_edit_of_whole_clips_is_not_made_over_other_notes() {
    let mut song = song();
    let placed = song.now().tracks[0].placements.clone();
    let scene = song.now().make_scene(&[(0, placed[0])]);
    let own = song.now().make_independent(&[(0, placed[1])]);
    replace_last(&mut song);
    refuses(&mut song, &scene.expect("a scene"));
    refuses(&mut song, &own.expect("it is linked"));

    let mut song = cut_up();
    let quiet = SoundSettings {
        gain: model::ClipGain::from_tenths(-200),
        ..SoundSettings::default()
    };
    let quiet = SoundChange::Set(quiet);
    let quieter = song.now().edit_sound(0, None, 48_000, quiet);
    replace_last(&mut song);
    refuses(&mut song, &quieter.expect("a sound"));
}
