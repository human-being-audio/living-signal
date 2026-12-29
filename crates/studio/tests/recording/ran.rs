//! How long the song was played for a take, whatever that changes in the song.
//!
//! It is known here from how much sound the room was given.

use super::{
    BEAT, Command, Duration, Folder, Project, Rehearsal, Vault, beats, fs, passes,
    takes::{begin, ids, kept, killed, run, three},
};
use studio::Studio;

fn ran(studio: &Studio) -> Vec<Option<Duration>> {
    studio.takes().list.iter().map(|take| take.ran).collect()
}

#[test]
fn each_take_still_says_it_after_a_restart() {
    let folder = Folder::new("ran");
    let (mut studio, _room) = three(&folder);
    let all = ran(&studio);
    // Five beats at 120 BPM each. The sound is on already when the second and the third
    // begin, so those start with the next buffer of 256 frames.
    let [third, second, first] = all[..] else {
        panic!("{all:?}")
    };
    assert_eq!(first, Some(Duration::from_millis(2_500)));
    for later in [second, third] {
        assert_eq!(later, Some(Duration::from_millis((120_000 - 256) / 48)));
    }
    assert!(studio.settle());
    // The newest is in the record and the others are in files.
    let (mut next, _room) = killed(studio, &folder, "next");
    assert_eq!(ran(&next), all);
    let newest = ids(&next)[0];
    next.act(Command::DiscardTake(newest));
    next.act(Command::Undo);
    assert_eq!(ran(&next), all);
}

/// The song goes from its first beat to the eighth, twice from the fourth to that, and then
/// a little further. That is 17.6 beats, although it has only eight.
#[test]
fn every_time_round_a_loop_counts() {
    let folder = Folder::new("ran-round");
    let (mut studio, _room, first) = passes::looped(&folder);
    let heard = 88 * 4_800 - first;
    let expected = Duration::from_millis(heard as u64 / 48);
    assert_eq!(ran(&studio), [Some(expected)]);
    let take = &studio.takes().list[0];
    assert!(take.lasts < expected, "{:?}", take.lasts);
    // The last pass has what the others leave of it.
    let last = expected.saturating_sub(Duration::from_secs(8));
    let each = [last, SECONDS[2], SECONDS[2], SECONDS[4]];
    assert_eq!(each_ran(&studio), each);
    assert!(studio.settle());
    let (next, _room) = killed(studio, &folder, "next");
    assert_eq!(each_ran(&next), each);
}

/// The loop is from the fourth beat to the eighth. The run has three beats of the first
/// pass, all four of the second, and one of the third.
#[test]
fn a_pass_that_began_in_the_middle_of_the_loop_is_shorter() {
    let folder = Folder::new("ran-middle");
    let (mut studio, room) = kept(&folder);
    passes::repeat(&mut studio);
    begin(&mut studio, &room, &folder, 5, 8);
    studio.act(Command::Stop);
    super::wait(&mut studio, &room, BEAT);
    super::until(&mut studio, |studio| !passes::passes(studio).is_empty());
    let each = [500, 2_000, 1_500].map(Duration::from_millis);
    assert_eq!(each_ran(&studio), each);
    assert_eq!(ran(&studio), [Some(SECONDS[4])]);
}

const SECONDS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(3),
    Duration::from_secs(4),
];

/// The newest first.
fn each_ran(studio: &Studio) -> Vec<Duration> {
    let passes = passes::passes(studio).into_iter();
    passes.map(|pass| pass.ran).collect()
}

/// The voice is on the tape from the first beat on, so the take in the last copy is as long
/// as the song had been played for by then.
#[test]
fn a_run_that_nobody_stopped_says_how_long_it_was_at_the_last_copy() {
    let folder = Folder::new("ran-on");
    let (mut studio, room) = kept(&folder);
    begin(&mut studio, &room, &folder, 4, 10);
    assert!(studio.settle());
    let (next, _room) = killed(studio, &folder, "next");
    let take = &next.takes().list[0];
    assert!(take.length >= beats(4), "{:?}", take.length);
    assert_eq!(take.ran, Some(take.lasts));
    let most = Duration::from_millis(10 * BEAT as u64 / 48);
    assert!(take.ran <= Some(most), "{:?}", take.ran);
}

/// The record that is written for a Capture while the song goes on has the take and no time.
/// It is only there until the next one, so this takes the time out of another.
#[test]
fn a_record_without_a_time_says_nothing_of_how_long_the_run_was() {
    let folder = Folder::new("ran-captured");
    let (mut studio, room) = kept(&folder);
    run(&mut studio, &room, &folder, 4);
    assert!(studio.settle());
    let record = folder.files("vault", "kept").pop().expect("a record");
    let text = fs::read_to_string(&record).expect("a record");
    let mut text: serde_json::Value = serde_json::from_str(&text).expect("a record");
    let fields = text.as_object_mut().expect("a record");
    assert!(fields.remove("taken").is_some());
    let next = folder.at("next");
    fs::create_dir_all(&next).expect("there is room");
    fs::write(next.join("captured.kept"), text.to_string()).expect("there is room");
    let opened = || {
        let vault = Vault::open(&next).expect("a recovery folder");
        let lost = vault.lost().pop().expect("a record");
        let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
        studio.resume(lost, vault);
        studio
    };
    let mut first = opened();
    let take = first.takes().list.remove(0);
    // The time of the file stands for when it was played.
    assert!(take.is_newest && take.played > 0);
    assert_eq!((take.ran, take.length), (None, beats(8)));
    first.close();
    drop(first);
    // From then on it is a take like any other, and that stays unknown.
    let same = opened().takes().list.remove(0);
    assert_eq!(
        (same.id, same.played, same.ran),
        (take.id, take.played, None)
    );
}
