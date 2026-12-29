//! Reusing a WAV in a later take, then undoing the earlier Capture.

use super::super::{RIGHT, fs, read as samples, wrong};
use super::{
    BEAT, Command, Folder, Studio, VOCALS, beats, capture_by, ids, is_empty, kept, reopened, run,
};

pub(super) fn hear_both(studio: &Studio, folder: &Folder) {
    let project = studio.project();
    let placed = &project.tracks[VOCALS].placements;
    assert_eq!(placed.len(), 2);
    for (part, beat) in placed.iter().zip([4, 12]) {
        assert_eq!(part.at, beats(beat));
        let sounds = &project.clips[part.clip as usize].sounds;
        assert_eq!(sounds.len(), 1, "missing recording at beat {beat}");
        let read = &sounds[0].reading;
        let file = project.sound(read.sound).expect("a file for each part");
        let path = ["vault", "next", "Sounds"]
            .into_iter()
            .flat_map(|place| folder.files(place, "wav"))
            .find(|path| sound::hash(&fs::read(path).expect("sound")) == file.hash)
            .expect("the WAV is still here");
        let from = beat as usize * BEAT;
        let first = usize::try_from(read.from.as_whole().expect("a whole frame"))
            .expect("a short recording");
        assert_eq!(
            wrong(
                &samples(&path),
                first + 64,
                from + 64..from + 5 * BEAT - 4_800
            ),
            RIGHT
        );
    }
}

#[test]
fn a_waiting_take_keeps_the_wav_of_an_earlier_capture_across_restart() {
    let folder = Folder::new("undone-borrowed");
    let (mut studio, room) = kept(&folder);
    run(&mut studio, &room, &folder, 4);
    capture_by(&mut studio, Command::Capture);
    run(&mut studio, &room, &folder, 12);
    studio.act(Command::Undo);
    assert!(is_empty(&studio));
    assert!(studio.settle());
    let (studio, _) = reopened(studio, &folder);
    assert_eq!(folder.files("vault", "wav").len(), 1);
    let (mut studio, _room) = reopened(studio, &folder);
    assert_eq!(ids(&studio).len(), 2);
    capture_by(&mut studio, Command::Capture);
    hear_both(&studio, &folder);
    assert_eq!(ids(&studio).len(), 1);
}

#[test]
fn the_last_borrower_releases_the_private_wav_only_at_close() {
    let folder = Folder::new("undone-let-go");
    let (mut studio, room) = kept(&folder);
    run(&mut studio, &room, &folder, 4);
    capture_by(&mut studio, Command::Capture);
    run(&mut studio, &room, &folder, 12);
    studio.act(Command::Undo);
    let (mut studio, _) = reopened(studio, &folder);
    let borrower = ids(&studio)[0];
    assert_eq!(folder.files("vault", "wav").len(), 1);
    studio.act(Command::DiscardTake(borrower));
    assert!(studio.settle());
    assert_eq!(ids(&studio).len(), 1);
    assert_eq!(
        folder.files("vault", "wav").len(),
        1,
        "Undo can still bring it back"
    );
    let (studio, _) = reopened(studio, &folder);
    assert_eq!(ids(&studio).len(), 1);
    assert_eq!(folder.files("vault", "wav").len(), 0);
    assert_eq!(folder.files("vault", "tape").len(), 1);
}
