//! Tracks that listen to the room, where a microphone hears the very song that is played.
//! So a recording has to be the song, on the same frames. `WebAssembly` has no files to
//! try this on.
#![cfg(not(target_family = "wasm"))]

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[path = "recording/waiting.rs"]
mod waiting;

use headless::Frame;
use project::{Edit, Project, Region, Sound, Track, Vault, What};
use sound::Recording;
use studio::{Choice, Command, Midi, Rehearsal, Studio, Venue};
use timing::Quarters;
use waiting::{until, wait};

const RATE: usize = Rehearsal::SAMPLE_RATE as usize;

/// At 120 beats in a minute.
const BEAT: usize = RATE / 2;

const SONG: usize = 0;
const VOCALS: usize = 1;

const fn beats(beats: u32) -> Quarters {
    Quarters::whole(beats)
}

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("recording-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// The files with an ending in a folder in it.
    fn files(&self, name: &str, ending: &str) -> Vec<PathBuf> {
        let files = fs::read_dir(self.at(name)).into_iter().flatten().flatten();
        let files = files.map(|file| file.path());
        let files = files.filter(|path| path.extension().is_some_and(|its| its == ending));
        files.collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

/// Ten seconds that never come back.
fn noise() -> Vec<Frame> {
    let mut state = 5_u32;
    let mut side = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f32::from(u16::try_from(state >> 16).expect("16 bits")) / 131_072.0 - 0.2
    };
    (0..RATE * 10).map(|_| [side(), side()]).collect()
}

/// A song that is only noise, with a track for vocals that listens to it.
fn singing(folder: &Folder) -> (Studio, Rehearsal) {
    singing_at(folder, Rehearsal::default())
}

fn singing_at(folder: &Folder, room: Rehearsal) -> (Studio, Rehearsal) {
    let mut studio = silent(room.clone());
    sing(&mut studio, folder);
    (studio, room)
}

fn singing_in(folder: &Folder, venue: impl Venue + 'static) -> Studio {
    let mut studio = silent(venue);
    sing(&mut studio, folder);
    studio
}

/// A track for the song and one for the vocals, without anything on them.
fn silent(venue: impl Venue + 'static) -> Studio {
    let named = |name: &str| Track {
        name: name.into(),
        ..Track::default()
    };
    let project = Project {
        tracks: vec![named("Song"), named("Vocals")].into(),
        ..Project::default()
    };
    Studio::new(project, Box::new(venue))
}

/// Put the noise on the song's track.
fn sing(studio: &mut Studio, folder: &Folder) {
    let path = folder.at("Noise.wav");
    fs::write(&path, sound::write(Rehearsal::SAMPLE_RATE, &noise())).expect("there is room");
    let onto = project::Onto::At {
        track: SONG,
        at: Quarters::ZERO,
    };
    studio.act(Command::AddSound { path, onto });
    until(studio, |studio| studio.reads() == 0);
    assert_eq!(studio.problem(), None);
}

/// Both channels of the first input.
fn room_of(studio: &Studio) -> Choice {
    let choices = studio.choices();
    let names: Vec<_> = choices.iter().map(Choice::name).collect();
    let all = [
        "Room 1",
        "Room 2",
        "Room 1 and 2",
        "Line in 1",
        "Line in 2",
        "Line in 1 and 2",
    ];
    assert_eq!(names, all);
    choices[2].clone()
}

fn listen(studio: &mut Studio, track: usize) {
    let choice = Some(room_of(studio));
    studio.act(Command::Listen { track, choice });
    until(studio, |_| true);
}

/// Capture, and wait until it is in the song.
fn capture(studio: &mut Studio, room: &Rehearsal) {
    let before = studio.project().clone();
    studio.act(Command::Capture);
    until(studio, |studio| {
        assert_eq!(studio.problem(), None);
        let done = *studio.project() != before;
        // Advance the show to handle Capture. Polling the disk adds no input.
        if !done && !studio.is_capturing() {
            room.wait(480);
        }
        done
    });
}

/// Where the vocals are, from which frame of their file on, and that file.
fn vocals(studio: &Studio) -> (Quarters, Quarters, usize, Sound) {
    let song = studio.project();
    let placements = &song.tracks[VOCALS].placements;
    assert_eq!(placements.len(), 1, "{placements:?}");
    let placed = placements[0];
    let cuts = &song.clips[placed.clip as usize].sounds;
    assert_eq!(cuts.len(), 1, "{cuts:?}");
    let cut = &cuts[0];
    let sound = song.sound(cut.reading.sound).expect("it is there").clone();
    let from = cut.reading.from.as_whole().expect("nobody has cut it");
    let from = usize::try_from(from).expect("it is short");
    (placed.at, placed.length, from, sound)
}

fn read(path: &Path) -> Vec<Frame> {
    let file = fs::read(path).expect("it is there");
    Recording::read(&file).expect("it is a sound").frames
}

/// How many frames are wrong, and the first of them, by its number in the song.
fn wrong(heard: &[Frame], from: usize, frames: std::ops::Range<usize>) -> (usize, Option<usize>) {
    let noise = noise();
    let first = frames.start;
    let is_wrong = |&frame: &usize| {
        let (heard, played) = (heard[from + frame - first], noise[frame]);
        heard.map(f32::to_bits) != played.map(f32::to_bits)
    };
    let mut wrong = frames.filter(is_wrong);
    let first = wrong.next();
    (usize::from(first.is_some()) + wrong.count(), first)
}

/// Every frame is right.
const RIGHT: (usize, Option<usize>) = (0, None);

#[test]
fn what_is_captured_is_what_was_heard_on_the_very_same_frames() {
    let folder = Folder::new("same");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    assert_eq!(studio.recording(), None);
    studio.act(Command::Play);
    wait(&mut studio, &room, 7 * BEAT);
    // Who writes it down goes by the clock on the wall.
    let is_long = |seconds| seconds > 3.0;
    until(&mut studio, |studio| {
        studio.recording().is_some_and(is_long)
    });
    let level = studio.take_input_level(VOCALS).unwrap();
    assert!(level[0] > 0.1 && level[1] > 0.1, "{level:?}");
    capture(&mut studio, &room);
    // It goes on, and what was captured is as far as it had come.
    assert!(studio.is_playing() && studio.recording().is_some());
    let (at, length, from, sound) = vocals(&studio);
    assert_eq!((at, length), (beats(0), beats(8)));
    assert_eq!((sound.name.as_str(), sound.channels), ("Vocals", 2));
    let heard = read(&folder.files("vault", "wav")[0]);
    assert_eq!(wrong(&heard, from, 0..6 * BEAT), RIGHT);
    studio.act(Command::Stop);
    studio.act(Command::Undo);
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
}

#[test]
fn a_take_can_be_captured_after_the_song_has_stopped_and_then_saved() {
    let folder = Folder::new("later");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::PlayFrom(beats(4)));
    wait(&mut studio, &room, 5 * BEAT);
    studio.act(Command::Stop);
    assert_eq!(studio.recording(), None);
    wait(&mut studio, &room, BEAT);
    assert!(studio.can_capture());
    capture(&mut studio, &room);
    assert!(!studio.can_capture());
    let (at, length, from, sound) = vocals(&studio);
    assert_eq!((at, length), (beats(4), beats(8)));
    let path = folder.at("Sung.song");
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |studio| !studio.is_unsaved());
    assert_eq!(studio.problem(), None);
    let heard = read(&folder.at("Sounds").join(&sound.file));
    // It started in the middle of a sound, which fades in then, and that was heard.
    assert_eq!(wrong(&heard, from + 64, 4 * BEAT + 64..8 * BEAT), RIGHT);
    // The file that was made of the tape has done its work. Undo can still want the tape.
    studio.settle();
    assert_eq!(folder.files("vault", "tape").len(), 1);
    assert_eq!(folder.files("vault", "wav").len(), 0);
    // It is still played, also after an undo and a redo.
    studio.act(Command::Undo);
    studio.act(Command::Redo);
    until(&mut studio, |studio| studio.reads() == 0);
    assert_eq!(studio.problem(), None);
    // What nobody saved and nobody wants goes with the program.
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    capture(&mut studio, &room);
    assert_eq!(folder.files("vault", "wav").len(), 1);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    studio.act(Command::Undo);
    assert!(!studio.is_unsaved());
    assert_eq!(folder.files("vault", "tape").len(), 2);
    studio.close();
    assert_eq!(folder.files("vault", "wav").len(), 0);
    // The song has the first one. The second is a take that somebody can still capture.
    assert_eq!(folder.files("vault", "tape").len(), 1);
}

#[test]
fn a_loop_keeps_the_last_whole_pass() {
    let folder = Folder::new("loop");
    let (mut studio, room) = singing(&folder);
    studio.act(Command::Edit(Edit::Loop(Region {
        at: beats(4),
        length: beats(4),
        on: true,
    })));
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    // To beat 8, then twice from 4 to 8, and a little more.
    wait(&mut studio, &room, 17 * BEAT + 4_800);
    capture(&mut studio, &room);
    let (at, length, from, _) = vocals(&studio);
    assert_eq!((at, length), (beats(4), beats(4)));
    studio.act(Command::Stop);
    let path = folder.at("Loop.song");
    studio.act(Command::SaveAs(path));
    until(&mut studio, |studio| !studio.is_unsaved());
    let (.., sound) = vocals(&studio);
    let heard = read(&folder.at("Sounds").join(&sound.file));
    // The first frames of a pass still have the end of the one before in them.
    assert_eq!(wrong(&heard, from + 64, 4 * BEAT + 64..8 * BEAT), RIGHT);
}

#[test]
fn a_take_outlives_a_program_that_stops_in_the_middle() {
    let folder = Folder::new("gone");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::PlayFrom(beats(4)));
    wait(&mut studio, &room, 7 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(studio.settle());
    drop(studio);
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let lost = vault.lost().pop().expect("it was kept");
    let room = Rehearsal::default();
    let mut studio = Studio::new(Project::default(), Box::new(room.clone()));
    studio.resume(lost, vault);
    assert_eq!(studio.problem(), None);
    assert!(studio.can_capture());
    assert_eq!(room.open_inputs(), 0, "nobody has asked for that again");
    capture(&mut studio, &room);
    let (at, _, from, _) = vocals(&studio);
    assert_eq!(at, beats(4));
    let heard = read(&folder.files("vault", "wav")[0]);
    assert_eq!(wrong(&heard, from + 64, 4 * BEAT + 64..10 * BEAT), RIGHT);
}

#[test]
fn an_absent_track_keeps_its_tape_until_undo_and_capture() {
    for live in [false, true] {
        let folder = Folder::new("deleted");
        let (mut studio, room) = singing(&folder);
        studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
        listen(&mut studio, VOCALS);
        studio.act(Command::PlayFrom(beats(4)));
        wait(&mut studio, &room, 7 * BEAT);
        let remove = Command::Edit(Edit::RemoveTrack(VOCALS));
        if live {
            studio.act(remove.clone());
            wait(&mut studio, &room, BEAT);
        }
        studio.act(Command::Stop);
        wait(&mut studio, &room, BEAT);
        if !live {
            studio.act(remove);
        }
        studio.act(Command::Capture);
        assert!(
            studio.problem().is_some_and(|p| p.contains("Undo")),
            "{:?}",
            studio.problem()
        );
        assert!(studio.can_capture());
        assert!(studio.settle(), "{:?}", studio.problem());
        studio.close();
        drop(studio);
        assert_eq!(folder.files("vault", "tape").len(), 1);
        let vault = Vault::open(&folder.at("vault")).unwrap();
        let lost = vault.lost().pop().expect("tape kept");
        let room = Rehearsal::default();
        let mut next = Studio::new(Project::default(), Box::new(room.clone()));
        next.resume(lost, vault);
        assert_eq!(next.project().tracks.len(), 1);
        next.act(Command::Undo);
        assert_eq!(room.open_inputs(), 0);
        capture(&mut next, &room);
        let (at, _, from, _) = vocals(&next);
        assert_eq!(at, beats(4));
        let heard = read(&folder.files("vault", "wav")[0]);
        assert_eq!(wrong(&heard, from + 64, 4 * BEAT + 64..10 * BEAT), RIGHT);
    }
}

#[test]
fn an_input_is_open_for_as_long_as_a_track_listens() {
    let folder = Folder::new("open");
    let (mut studio, room) = singing(&folder);
    assert_eq!(room.open_inputs(), 0);
    listen(&mut studio, VOCALS);
    listen(&mut studio, SONG);
    assert_eq!(room.open_inputs(), 1, "both listen to the same one");
    studio.act(Command::Listen {
        track: SONG,
        choice: None,
    });
    assert_eq!(room.open_inputs(), 1);
    studio.act(Command::Edit(Edit::RemoveTrack(VOCALS)));
    studio.look();
    assert_eq!(room.open_inputs(), 0);
    studio.act(Command::Undo);
    studio.look();
    assert_eq!(room.open_inputs(), 1, "it is back as it was");
    studio.act(Command::Listen {
        track: VOCALS,
        choice: None,
    });
    assert_eq!((room.open_inputs(), studio.listens_to(VOCALS)), (0, None));
}

#[test]
fn a_track_can_begin_and_end_to_listen_while_the_song_plays() {
    let folder = Folder::new("middle");
    let (mut studio, room) = singing(&folder);
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    assert!(!studio.can_capture());
    listen(&mut studio, VOCALS);
    wait(&mut studio, &room, 3 * BEAT);
    // Another one joins, and this one goes on.
    listen(&mut studio, SONG);
    assert!(studio.is_recorded(SONG) && studio.is_recorded(VOCALS));
    wait(&mut studio, &room, 2 * BEAT);
    studio.act(Command::Listen {
        track: VOCALS,
        choice: None,
    });
    wait(&mut studio, &room, 4 * BEAT);
    assert!(studio.is_recorded(SONG) && !studio.is_recorded(VOCALS));
    capture(&mut studio, &room);
    wait(&mut studio, &room, BEAT);
    assert!(studio.is_recorded(SONG) && !studio.is_recorded(VOCALS));
    assert_eq!(studio.problem(), None);
    let (at, length, ..) = vocals(&studio);
    assert_eq!(
        (at, length),
        (beats(4), beats(8)),
        "the bars that it was in"
    );
}

#[test]
fn an_input_that_is_gone_is_said_and_what_was_recorded_stays() {
    let folder = Folder::new("unplugged");
    let (mut studio, room) = singing(&folder);
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    room.unplug("somebody pulled the cable");
    studio.look();
    let problem = studio.problem().map(str::to_owned);
    assert_eq!(
        problem.as_deref(),
        Some("Room stopped: somebody pulled the cable")
    );
    assert_eq!(
        (studio.listens_to(VOCALS), studio.recording()),
        (None, None)
    );
    studio.act(Command::Dismiss);
    wait(&mut studio, &room, 4 * BEAT);
    capture(&mut studio, &room);
    let (at, length, ..) = vocals(&studio);
    assert_eq!((at, length), (beats(0), beats(8)));
}

#[test]
fn the_last_copy_of_a_recording_is_never_deleted() {
    let folder = Folder::new("last");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    capture(&mut studio, &room);
    // The song can be written, but there can be no folder for its sounds.
    fs::write(folder.at("Sounds"), "something else").unwrap();
    studio.act(Command::SaveAs(folder.at("Full.song")));
    until(&mut studio, |studio| studio.problem().is_some());
    let said = studio.problem().unwrap();
    assert!(said.starts_with("Saved without some sounds"), "{said}");
    studio.close();
    assert_eq!(folder.files("vault", "wav").len(), 1);
}

/// Whoever sings can play as well, and then there are several clips of one recording.
#[test]
fn a_recording_with_keys_in_it_sounds_like_the_first_time() {
    let folder = Folder::new("keys");
    let (mut studio, room) = singing(&folder);
    listen(&mut studio, VOCALS);
    studio.act(Command::PlayOn(Some(VOCALS)));
    studio.act(Command::Play);
    let _before = room.heard();
    wait(&mut studio, &room, 5 * BEAT);
    let hands = studio.controller();
    let (channel, key) = (0, 60);
    let velocity = touch::Velocity::from_7_bits(100);
    hands.say(Midi::NoteOn {
        channel,
        key,
        velocity,
    });
    wait(&mut studio, &room, BEAT);
    hands.say(Midi::NoteOff {
        channel,
        key,
        velocity,
    });
    wait(&mut studio, &room, 12 * BEAT);
    let first = room.heard();
    capture(&mut studio, &room);
    let placed = &studio.project().tracks[VOCALS].placements;
    let bars: Vec<_> = placed
        .iter()
        .map(|placed| (placed.at, placed.length))
        .collect();
    let expected = [(0, 4), (4, 4), (8, 12)];
    assert_eq!(
        bars,
        expected.map(|(at, length)| (beats(at), beats(length)))
    );
    studio.act(Command::Stop);
    wait(&mut studio, &room, 2 * BEAT);
    // Now the vocals play what the song did.
    let choice = None;
    studio.act(Command::Listen {
        track: VOCALS,
        choice,
    });
    let track = studio.project().tracks[SONG].id;
    studio.act(Command::Edit(Edit::set(track, What::MUTED, true)));
    until(&mut studio, |studio| studio.reads() == 0);
    let _before = room.heard();
    studio.act(Command::Play);
    wait(&mut studio, &room, 18 * BEAT);
    let again = room.heard();
    // What was on before takes a moment to go.
    let begins = |heard: &[Frame]| {
        let sounds = |frame: &Frame| frame.iter().any(|side| side.abs() > 0.0);
        heard.iter().position(sounds).expect("it is heard")
    };
    let (first, again) = (&first[begins(&first)..], &again[begins(&again)..]);
    let is_wrong = |at: &usize| first[*at].map(f32::to_bits) != again[*at].map(f32::to_bits);
    // To the end of what had been heard when it was captured, or nearly.
    assert_eq!((0..17 * BEAT).find(is_wrong), None);
}

/// Nobody is listened to for longer than they know.
#[test]
fn nothing_is_written_any_more_once_the_song_has_stopped() {
    let folder = Folder::new("over");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    wait(&mut studio, &room, 2 * BEAT);
    until(&mut studio, |s| s.recording().is_some());
    let stopped = Instant::now();
    studio.act(Command::Stop);
    assert!(!studio.is_playing());
    // The worker keeps the last two seconds from when it receives Stop.
    // It may still be catching up with the input when we send it.
    until(&mut studio, |s| !s.finishing_recording());
    assert!(stopped.elapsed() >= Duration::from_secs(2));
    let files = folder.files("vault", "tape");
    assert_eq!(files.len(), 1);
    let length = || fs::metadata(&files[0]).unwrap().len();
    let before = length();
    assert!(
        before > 44,
        "the tape contains samples beyond the WAV header"
    );
    wait(&mut studio, &room, 4 * BEAT);
    assert_eq!(room.open_inputs(), 1, "how loud it is can still be seen");
    assert!(!studio.finishing_recording());
    // Join the writer so a late write cannot escape the comparison.
    drop(studio);
    assert_eq!(folder.files("vault", "tape"), files);
    assert_eq!(length(), before);
}

#[test]
fn the_monitor_is_never_on_the_tape_in_the_take_or_in_an_export() {
    let voice = [0.125, -0.25];
    let mut copies = vec![];
    for on in [false, true] {
        let folder = Folder::new(if on { "through" } else { "dry" });
        let (mut studio, room) = singing(&folder);
        studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
        listen(&mut studio, VOCALS);
        let change = project::Chain::Add {
            at: 0,
            device: project::Device::new("drive", project::Settings::new()),
            control: None,
        };
        studio.act(Command::Edit(Edit::Chain {
            track: VOCALS,
            change,
        }));
        studio.act(Command::Monitor { track: VOCALS, on });
        let block = vec![voice; 4800];
        let feed = |studio: &mut Studio, blocks| {
            for _ in 0..blocks {
                room.feed(&block);
                studio.look();
            }
        };
        // Start both runs while the resting stage is still awake, so both
        // give way over the same 256 frames.
        feed(&mut studio, 5);
        studio.act(Command::Play);
        feed(&mut studio, 35);
        until(&mut studio, |studio| {
            studio.recording().is_some_and(|s| s > 3.0)
        });
        studio.act(Command::Stop);
        // Keep feeding the same input until the recording has settled.
        // room.wait() would put the microphone in front of the speakers.
        feed(&mut studio, 10);
        studio.act(Command::Capture);
        until(&mut studio, |studio| {
            !studio.project().tracks[VOCALS].placements.is_empty()
        });

        let (at, length, from, _) = vocals(&studio);
        assert_eq!((at, length), (beats(0), beats(8)));
        let raw = read(&folder.files("vault", "wav")[0]);
        assert!(
            raw[from..from + 6 * BEAT]
                .iter()
                .all(|frame| frame.map(f32::to_bits) == voice.map(f32::to_bits))
        );
        until(&mut studio, |studio| studio.reads() == 0);
        studio.act(Command::Export(folder.0.clone()));
        until(&mut studio, |studio| studio.exporting().is_none());
        assert_eq!(studio.problem(), None);
        let path = studio.exported().expect("the export finished");
        let mix = fs::read(path.join("Mix.wav")).unwrap();
        let vocals = fs::read(path.join("2 Vocals.wav")).unwrap();
        copies.push((mix, vocals, raw[from..from + 8 * BEAT].to_vec()));
    }
    assert!(copies[0].2 == copies[1].2, "the recording changed");
    assert!(copies[0].0 == copies[1].0, "the mix changed");
    assert!(copies[0].1 == copies[1].1, "the stem changed");
}

#[test]
fn changing_the_buffer_cannot_interrupt_or_discard_a_take() {
    let folder = Folder::new("buffer");
    let (mut studio, room) = singing(&folder);
    listen(&mut studio, VOCALS);
    let smaller = Command::Buffer(studio::Buffer::ALL[1]);
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    assert!(!studio.can_change_buffer());
    studio.act(smaller.clone());
    assert_eq!(studio.buffer().frames(), 256);
    assert!(studio.is_recorded(VOCALS));
    studio.act(Command::Stop);
    assert!(!studio.can_change_buffer());
    studio.act(smaller.clone());
    assert_eq!(studio.buffer().frames(), 256);
    wait(&mut studio, &room, BEAT);
    // Stop has handed back its take. The writer still needs the last
    // input buffers, which can arrive after the matching output.
    assert!(!studio.can_change_buffer());
    studio.act(smaller.clone());
    assert_eq!(studio.buffer().frames(), 256);
    until(&mut studio, Studio::can_change_buffer);
    studio.act(smaller);
    room.wait(4_800);
    studio.look();
    assert_eq!(studio.audio_health().frames, 64);
    assert!(studio.can_capture());
    capture(&mut studio, &room);
    let (at, length, from, sound) = vocals(&studio);
    assert_eq!((at, length), (beats(0), beats(8)));
    studio.act(Command::SaveAs(folder.at("Take.song")));
    until(&mut studio, |studio| !studio.is_unsaved());
    let heard = read(&folder.at("Sounds").join(&sound.file));
    assert_eq!(wrong(&heard, from + 64, 64..4 * BEAT), RIGHT);
}

#[path = "recording/publishing.rs"]
mod publishing;

#[path = "recording/switching.rs"]
mod switching;

#[path = "recording/refused.rs"]
mod refused;

#[path = "recording/lost.rs"]
mod lost;

#[path = "common/computer.rs"]
mod computer;

#[path = "recording/outputs.rs"]
mod outputs;

#[path = "recording/ran.rs"]
mod ran;
#[path = "recording/takes.rs"]
mod takes;
#[path = "recording/undone.rs"]
mod undone;

#[path = "recording/nudged.rs"]
mod nudged;
#[path = "recording/passes.rs"]
mod passes;
