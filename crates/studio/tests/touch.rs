//! How hard keys are played, from the controller to the ear and into a take.

mod common;

use common::jam;
use project::Note;
use studio::{Command, Midi, Rehearsal, Studio};

/// The loudest since the last time.
fn peak(room: &Rehearsal) -> f32 {
    let heard = room.heard();
    let loudest = |most: f32, frame: &[f32; 2]| most.max(frame[0].abs());
    heard.iter().fold(0.0, loudest)
}

/// This is what a keyboard sends, byte for byte.
#[test]
fn a_key_is_heard_and_captured_as_hard_as_it_was_played() {
    let mut song = jam();
    song.tracks
        .iter_mut()
        .for_each(|track| track.placements.clear());
    let room = Rehearsal::default();
    let mut studio = Studio::new(song, Box::new(room.clone()));
    let keys = studio.controller();
    let say = |studio: &mut Studio, bytes: [u8; 3]| {
        keys.say(Midi::read(&bytes).expect("it is MIDI"));
        room.wait(24_000);
        studio.look();
        peak(&room)
    };
    studio.act(Command::PlayOn(Some(0)));
    studio.act(Command::Play);
    // A kick, struck softly, hard, and as hard as it goes.
    let soft = say(&mut studio, [0x90, 36, 32]);
    say(&mut studio, [0x90, 36, 0]);
    let hard = say(&mut studio, [0x90, 36, 64]);
    say(&mut studio, [0x80, 36, 127]);
    let hardest = say(&mut studio, [0x99, 38, 127]);
    say(&mut studio, [0x89, 38, 1]);
    // Twice as hard is four times as loud.
    let ratio = hard / soft;
    assert!((3.95..4.05).contains(&ratio), "{soft} and {hard}");
    assert!(hardest > 2.0 * hard, "{hard} and {hardest}");

    studio.act(Command::Capture);
    room.wait(480);
    studio.look();
    assert_eq!(studio.problem(), None);
    let how = |note: &Note| (note.key, note.velocity.get(), note.release.get());
    let clip = &studio.project().clips[4];
    let played: Vec<_> = clip.notes.iter().map(how).collect();
    let expected = [(36, 16_384, 0), (36, 32_768, 65_535), (38, 65_535, 512)];
    assert_eq!(played, expected);

    // The take is played the way it was. It is all in its file, and nowhere else.
    let text = studio.project().to_text();
    assert!(text.contains("\"velocity\": 16384") && text.contains("\"release\": 512"));
    assert_eq!(
        project::Project::from_text(&text).as_ref(),
        Ok(studio.project())
    );
}

#[test]
fn a_repeated_midi_key_has_the_same_velocity_live_and_after_capture() {
    use project::{Device, Project, Settings, Track};
    use studio::{Buffer, Venue};
    for buffer in Buffer::ALL {
        let mut room = Rehearsal::default();
        room.set_buffer(buffer);
        let track = Track {
            devices: vec![Device::new("kick", Settings::new())],
            ..Track::default()
        };
        let song = Project {
            tracks: vec![track].into(),
            ..Project::default()
        };
        let mut studio = Studio::new(song, Box::new(room.clone()));
        let keys = studio.controller();
        studio.act(Command::PlayOn(Some(0)));
        studio.act(Command::Play);
        for velocity in [100, 50] {
            keys.say(Midi::read(&[0x90, 60, velocity]).expect("key down"));
        }
        room.wait(8_192);
        studio.look();
        assert_eq!(studio.audio_health().frames, buffer.frames());
        let live = peak(&room);
        keys.say(Midi::read(&[0x80, 60, 20]).expect("key up"));
        room.wait(8_192);
        studio.look();
        studio.act(Command::Capture);
        room.wait(4_096);
        studio.look();
        assert_eq!(studio.problem(), None);
        let saved = Project::from_text(&studio.project().to_text()).expect("a take");
        let id = saved.tracks[0].placements[0].clip as usize;
        let [note] = saved.clips[id].notes.as_slice() else {
            panic!("one key")
        };
        assert_eq!((note.velocity.get(), note.release.get()), (51_492, 10_240));
        let rig = headless::build(&saved, 48_000).expect("one kick").rig;
        let song = saved.song(48_000).expect("playable");
        let audio = headless::export(&song, rig, timing::Quarters::whole(1)).expect("a beat");
        // 0.7 times the square of 51,492 / 52,428.
        assert!(
            (0.675_228_7..0.675_229).contains(&live),
            "{buffer:?} gave {live}"
        );
        assert_eq!(live.to_bits(), audio.mix[0][0].to_bits());
        assert_eq!(live.to_bits(), audio.stems[0][0][0].to_bits());
    }
}
