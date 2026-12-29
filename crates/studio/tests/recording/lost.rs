//! What never arrived is said, and the tape knows where it was.

use super::{
    BEAT, Command, Duration, Edit, Folder, Frame, Quarters, Rehearsal, Studio, VOCALS, Vault,
    beats, fs, listen, noise, passes, read, singing,
    takes::{capture_by, kept, killed, run},
    until, vocals, wait,
};
use project::LostSound;
use tape::{Gap, Tape};

fn recording(folder: &Folder) -> (Studio, Rehearsal) {
    let (mut studio, room) = singing(folder);
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a recovery folder"));
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    let _before = room.heard();
    // Time goes by much faster here than it does for whoever writes the tape. It begins with
    // the last second, so what is lost before it has begun could be too long ago by then.
    until(&mut studio, |studio| studio.recording().is_some());
    (studio, room)
}

/// The song has stopped, and so has everything that was recorded.
fn ended(studio: &mut Studio) {
    until(studio, |studio| {
        !studio.is_playing() && !studio.finishing_recording()
    });
    studio.look();
}

#[test]
fn how_much_was_lost_is_said_once_it_is_over_and_the_tape_knows_where() {
    let folder = Folder::new("lost");
    let (mut studio, room) = recording(&folder);
    wait(&mut studio, &room, 3 * BEAT);
    room.lose(960);
    wait(&mut studio, &room, BEAT);
    room.lose(480);
    wait(&mut studio, &room, BEAT);
    assert_eq!(studio.problem(), None, "it isn't known yet how much it is");
    // Every sample of the song is noise, so it began with the first that was heard.
    let heard = room.heard();
    let is_noise = |frame: &Frame| frame.iter().any(|side| side.abs() > 0.0);
    let began = heard.iter().position(is_noise).unwrap();
    let place = |at: usize, frames| Gap {
        first: i64::try_from(at - began).unwrap(),
        frames,
    };
    let places = [
        place(3 * BEAT, 960),
        // After the first gap and one more beat.
        place(4 * BEAT + 960, 480),
    ];
    studio.act(Command::Stop);
    ended(&mut studio);
    assert_eq!(
        studio.problems().collect::<Vec<_>>(),
        ["30 ms of the recording never arrived, in 2 places. It is silent there"]
    );
    let tapes = folder.files("vault", "tape");
    let tape = Tape::open(&tapes[0]).unwrap();
    let end = i64::try_from(5 * BEAT).unwrap();
    let lost = tape.lost((0, end), Rehearsal::SAMPLE_RATE).unwrap();
    assert_eq!((&lost.gaps[..], lost.may_have_more), (&places[..], false));
}

#[test]
fn what_is_lost_at_the_very_end_is_said_too() {
    let folder = Folder::new("lost-last");
    let (mut studio, room) = recording(&folder);
    wait(&mut studio, &room, 2 * BEAT);
    studio.act(Command::Stop);
    studio.look();
    // It writes for two more seconds, and nobody looks until that is over.
    room.lose(480);
    room.wait(480);
    std::thread::sleep(Duration::from_millis(2_300));
    ended(&mut studio);
    assert_eq!(
        studio.problems().collect::<Vec<_>>(),
        ["10 ms of the recording never arrived. It is silent there"]
    );
}

#[test]
fn nothing_is_said_if_everything_arrived() {
    let folder = Folder::new("lost-nothing");
    let (mut studio, room) = recording(&folder);
    wait(&mut studio, &room, 2 * BEAT);
    // Somebody holds their breath.
    room.feed(&vec![[0.0; 2]; BEAT]);
    wait(&mut studio, &room, BEAT);
    studio.act(Command::Stop);
    ended(&mut studio);
    assert_eq!(studio.problems().len(), 0);
}

#[test]
fn what_was_lost_is_said_if_the_song_is_played_again_at_once() {
    let folder = Folder::new("lost-again");
    let (mut studio, room) = recording(&folder);
    wait(&mut studio, &room, 2 * BEAT);
    room.lose(480);
    wait(&mut studio, &room, BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    // The old tape would go on for two seconds, but there is a new one now.
    studio.act(Command::Play);
    wait(&mut studio, &room, 4 * BEAT);
    until(&mut studio, |studio| studio.problem().is_some());
    // The new one goes on, so what was said is about the one before.
    until(&mut studio, |studio| studio.recording().is_some());
    assert_eq!(
        studio.problems().collect::<Vec<_>>(),
        ["10 ms of the recording never arrived. It is silent there"]
    );
}

/// Play from a beat on. The room is faster than whoever writes the tape, so wait for that
/// after every beat. For each beat there is what gets lost right after it.
fn play(studio: &mut Studio, room: &Rehearsal, folder: &Folder, from: u32, lose: &[usize]) {
    let before = folder.files("vault", "tape");
    drop(room.heard());
    studio.act(Command::PlayFrom(beats(from)));
    until(studio, |studio| studio.recording().is_some());
    let mut so_far = 0;
    for lost in lose {
        wait(studio, room, BEAT);
        room.lose(*lost);
        so_far += BEAT + lost;
        // Two channels of four bytes. A gap is only written with what comes after it.
        let written = 8 * (so_far - lost - 4_800) as u64;
        until(studio, |_| {
            let new = folder.files("vault", "tape");
            let new = new.iter().find(|tape| !before.contains(tape));
            new.is_some_and(|new| fs::metadata(new).expect("a tape").len() >= written)
        });
    }
}

/// How many frames had passed when the song began to be heard. Every sample of it is noise.
fn began(room: &Rehearsal, from: u32) -> usize {
    let (heard, song) = (room.heard(), noise());
    let from = from as usize * BEAT;
    // It fades in.
    let is_song = |at: &usize| heard[at + 64..at + 128] == song[from + 64..from + 128];
    let mut all = 0..heard.len() - 128;
    all.find(is_song).expect("it was heard")
}

pub(super) fn whole(places: u64, frames: usize, first: usize) -> LostSound {
    LostSound {
        places,
        microseconds: frames as u64 * 1_000_000 / u64::from(Rehearsal::SAMPLE_RATE),
        at: beat_of(first),
        is_all: true,
    }
}

fn beat_of(frame: usize) -> Quarters {
    let ratio = |n: usize| i128::try_from(n).expect("a few seconds");
    Quarters::from_ratio(ratio(frame), ratio(BEAT)).expect("a place")
}

/// The song hands over what was played once the room has gone on for a moment.
fn stop(studio: &mut Studio, room: &Rehearsal) {
    studio.act(Command::Stop);
    wait(studio, room, BEAT);
    ended(studio);
}

pub(super) fn knows(studio: &Studio) -> bool {
    missing(studio).iter().any(Option::is_some)
}

pub(super) fn missing(studio: &Studio) -> Vec<Option<LostSound>> {
    let takes = studio.takes().list;
    takes.iter().map(|take| take.lost).collect()
}

/// One run that begins on beat 4 and loses 20 and 10 ms. Returns the frames of the song
/// that never arrived.
pub(super) fn torn(folder: &Folder) -> (Studio, Rehearsal, [std::ops::Range<usize>; 2]) {
    let (mut studio, room) = singing(folder);
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a recovery folder"));
    listen(&mut studio, VOCALS);
    play(&mut studio, &room, folder, 4, &[0, 960, 480, 0]);
    let began = began(&room, 4);
    stop(&mut studio, &room);
    let first = 4 * BEAT + 2 * BEAT - began;
    let second = first + 960 + BEAT;
    (studio, room, [first..first + 960, second..second + 480])
}

/// The clip has the noise of the song wherever it arrived, silence everywhere else, and it
/// says which is which.
pub(super) fn is_marked(studio: &Studio, folder: &Folder, torn: &[std::ops::Range<usize>]) {
    let (at, _, first, sound) = vocals(studio);
    assert_eq!(at, beats(4));
    let is_it =
        |path: &std::path::PathBuf| sound::hash(&fs::read(path).expect("a sound")) == sound.hash;
    let files = ["vault", "next"].map(|place| folder.files(place, "wav"));
    let path = files.into_iter().flatten().find(is_it).expect("a file");
    let (heard, song) = (read(&path), noise());
    // Frame `first` of the file is heard on beat 4.
    let place = |frame: usize| first + frame - 4 * BEAT;
    let lost: Vec<_> = sound
        .lost
        .iter()
        .map(|gap| (gap.from, gap.frames))
        .collect();
    let expected = torn
        .iter()
        .map(|part| (place(part.start) as u64, Some(part.len() as u64)));
    assert_eq!(lost, expected.collect::<Vec<_>>());
    for frame in 4 * BEAT + 64..8 * BEAT {
        let is_lost = torn.iter().any(|part| part.contains(&frame));
        let expected = if is_lost { [0.0; 2] } else { song[frame] };
        assert_eq!(
            heard[place(frame)].map(f32::to_bits),
            expected.map(f32::to_bits),
            "{frame}"
        );
    }
}

#[test]
fn a_take_and_its_clip_say_where_nothing_arrived() {
    let folder = Folder::new("lost-marks");
    let (mut studio, _room, torn) = torn(&folder);
    until(&mut studio, knows);
    let lost = Some(whole(2, 960 + 480, torn[0].start));
    assert_eq!(missing(&studio), [lost]);
    // The message about it has been read.
    studio.act(Command::Dismiss);
    capture_by(&mut studio, Command::Capture);
    is_marked(&studio, &folder, &torn);
    // It stays with the take, and with the song in its file.
    studio.act(Command::Undo);
    assert_eq!(missing(&studio), [lost]);
    studio.act(Command::Redo);
    let to = folder.at("Song.json");
    studio.act(Command::SaveAs(to.clone()));
    until(&mut studio, |studio| {
        studio.path() == Some(&to) && !studio.is_unsaved()
    });
    let saved = project::open(&to).unwrap().project;
    assert_eq!(saved.sounds, studio.project().sounds);
}

#[test]
fn what_was_lost_is_known_after_the_program_was_killed() {
    let folder = Folder::new("lost-killed");
    let (mut studio, _room, torn) = torn(&folder);
    until(&mut studio, knows);
    assert!(studio.settle());
    let lost = Some(whole(2, 960 + 480, torn[0].start));
    let (mut studio, _room) = killed(studio, &folder, "next");
    until(&mut studio, knows);
    assert_eq!(missing(&studio), [lost]);
    capture_by(&mut studio, Command::Capture);
    is_marked(&studio, &folder, &torn);
}

/// The disk has lost the end of a tape, say when the power went. What is left is still right.
#[test]
fn what_the_disk_has_lost_of_a_tape_is_said_too() {
    let folder = Folder::new("lost-end");
    let (mut studio, room) = kept(&folder);
    run(&mut studio, &room, &folder, 4);
    until(&mut studio, Studio::can_change_buffer);
    assert!(studio.settle());
    let tape = folder.files("vault", "tape").pop().expect("a tape");
    let whole = fs::read(&tape).expect("a tape");
    fs::write(&tape, &whole[..whole.len() / 2]).expect("there is room");
    // Which frame of the song came in last says the room.
    let (left, song) = (read(&tape), noise());
    let last = &left[left.len() - 64..];
    let gone = song.windows(64).position(|some| some == last);
    let gone = gone.expect("it was heard") + 64;
    assert!((6 * BEAT..8 * BEAT).contains(&gone), "{gone}");

    let (mut studio, _room) = killed(studio, &folder, "next");
    until(&mut studio, knows);
    let said = missing(&studio)[0].expect("the end is missing");
    assert_eq!((said.places, said.at), (1, beat_of(gone)));
    capture_by(&mut studio, Command::Capture);
    let (at, _, first, sound) = vocals(&studio);
    assert_eq!(at, beats(4));
    let place = |frame: usize| first + frame - 4 * BEAT;
    assert_eq!(sound.lost[0].from, place(gone) as u64);
    let path = folder.files("next", "wav").pop().expect("a file for it");
    let heard = read(&path);
    let bits = |frame: Frame| frame.map(f32::to_bits);
    let is_song = |frame: usize| bits(heard[place(frame)]) == bits(song[frame]);
    assert!((4 * BEAT + 64..gone).all(is_song));
    assert!(
        heard[place(gone)..]
            .iter()
            .all(|&frame| bits(frame) == [0; 2])
    );
}

/// Somebody closes the song right after Stop.
#[test]
fn nobody_has_to_wait_for_what_was_lost() {
    let folder = Folder::new("lost-closed");
    let (mut studio, room) = recording(&folder);
    wait(&mut studio, &room, 2 * BEAT);
    room.lose(480);
    wait(&mut studio, &room, BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, 4_800);
    assert!(studio.finishing_recording());
    assert_eq!(missing(&studio), [None], "nobody knows yet");
    studio.close();
    let lost = missing(&studio)[0].expect("it is known now");
    assert_eq!((lost.places, lost.microseconds), (1, 10_000));
}

/// Around beats 4 to 8 again and again, and only the second time something gets lost. Whoever
/// looks for a good pass finds one.
#[test]
fn only_the_pass_that_has_lost_something_says_so() {
    let folder = Folder::new("lost-pass");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a recovery folder"));
    listen(&mut studio, VOCALS);
    passes::repeat(&mut studio);
    let mut lose = [0; 17];
    lose[8] = 960;
    play(&mut studio, &room, &folder, 0, &lose);
    let began = began(&room, 0);
    stop(&mut studio, &room);
    let of_passes = |studio: &Studio| {
        let passes = passes::passes(studio);
        passes
            .iter()
            .map(|pass| (pass.number, pass.lost))
            .collect::<Vec<_>>()
    };
    until(&mut studio, |studio| {
        of_passes(studio).iter().any(|(_, lost)| lost.is_some())
    });
    // After nine beats the song is on beat 5 again.
    let torn = whole(1, 960, 5 * BEAT - began);
    let expected = [(3, None), (2, None), (1, Some(torn)), (0, None)];
    assert_eq!(of_passes(&studio), expected);
    // Capture means the last whole one, and nothing is missing in that.
    assert_eq!(missing(&studio), [None]);
    let take = studio.takes().list[0].id;
    studio.act(Command::Dismiss);
    capture_by(&mut studio, Command::CapturePass { take, pass: 1 });
    let sound = vocals(&studio).3;
    assert_eq!(sound.lost.len(), 1, "{:?}", sound.lost);
    assert_eq!(sound.lost[0].frames, Some(960));
}

/// Both tracks hear the same room, so for whoever plays that is one place.
#[test]
fn what_two_tracks_have_lost_together_counts_once() {
    let folder = Folder::new("lost-twice");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a recovery folder"));
    listen(&mut studio, VOCALS);
    studio.act(Command::Edit(Edit::AddTrack));
    listen(&mut studio, VOCALS + 1);
    play(&mut studio, &room, &folder, 0, &[0, 480, 0]);
    let began = began(&room, 0);
    stop(&mut studio, &room);
    until(&mut studio, knows);
    assert_eq!(studio.takes().list[0].tracks.len(), 2);
    assert_eq!(missing(&studio), [Some(whole(1, 480, 2 * BEAT - began))]);
}

#[test]
fn a_take_that_has_lost_nothing_says_nothing() {
    let folder = Folder::new("lost-none");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a recovery folder"));
    listen(&mut studio, VOCALS);
    play(&mut studio, &room, &folder, 0, &[0, 0, 0]);
    stop(&mut studio, &room);
    studio.close();
    assert_eq!(missing(&studio), [None]);
}

/// The room drops one block. It leaves two marks in different places
/// on the tracks, but the musician heard only one hole.
#[test]
fn nudged_inputs_share_one_lost_moment_and_keep_both_file_marks() {
    let folder = Folder::new("lost-nudged");
    let (mut studio, room) = kept(&folder);
    studio.act(Command::Edit(Edit::AddTrack));
    listen(&mut studio, VOCALS + 1);
    for (track, microseconds) in [(VOCALS, 10_000), (VOCALS + 1, -10_000)] {
        studio.act(Command::Nudge {
            track,
            microseconds,
        });
    }
    play(&mut studio, &room, &folder, 0, &[0, 480, 0]);
    let first = 2 * BEAT - began(&room, 0);
    stop(&mut studio, &room);
    until(&mut studio, knows);
    assert_eq!(missing(&studio), [Some(whole(1, 480, first))]);
    studio.act(Command::Dismiss);
    capture_by(&mut studio, Command::Capture);
    let path = folder.at("Voices.song");
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |s| s.path() == Some(&path) && !s.is_unsaved());
    let song = project::open(&path).unwrap().project;
    let mut capture = None;
    for (track, shift) in [(VOCALS, -480), (VOCALS + 1, 480)] {
        let placed = song.tracks[track].placements[0];
        let cut = &song.clips[placed.clip as usize].sounds[0];
        let sound = song.sound(cut.reading.sound).unwrap();
        let from = cut.reading.from.as_whole().unwrap();
        let [gap] = sound.lost.as_slice() else {
            panic!("one gap")
        };
        assert_eq!(gap.frames, Some(480));
        let (batch, start) = sound.recorded.unwrap();
        assert_eq!(
            start + i64::try_from(gap.from).unwrap(),
            i64::try_from(first).unwrap()
        );
        assert_eq!(*capture.get_or_insert(batch), batch);
        let age = beat_of(usize::try_from(gap.from - from).unwrap());
        let at = placed.at.plus(cut.at).unwrap().minus(cut.offset).unwrap();
        assert_eq!(
            at.plus(age).unwrap(),
            beat_of(first.checked_add_signed(shift).unwrap())
        );
        let audio = read(&folder.at("Sounds").join(&sound.file));
        let start = usize::try_from(gap.from).unwrap();
        assert!(
            audio[start..start + 480]
                .iter()
                .all(|f| f.map(f32::to_bits) == [0; 2])
        );
    }
}
