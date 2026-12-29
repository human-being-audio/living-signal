//! Change the hardware request between performances. The room supplies
//! 480 frames until the musician chooses a size.
#![cfg(not(target_family = "wasm"))]

use project::{Project, Track};
use studio::{AudioHealth, Buffer, Command, Rehearsal, Show, Sounds, Studio, Venue};

fn playing_in(room: impl Venue + 'static) -> Studio {
    let song = Project {
        tracks: vec![Track::default()].into(),
        ..Project::default()
    };
    let mut studio = Studio::new(song, Box::new(room));
    studio.look();
    studio
}

#[test]
fn a_request_is_distinct_from_what_the_hardware_supplies() {
    let room = Rehearsal::default();
    let mut studio = playing_in(room.clone());
    let song = studio.project().clone();
    assert_eq!(
        Buffer::ALL.map(Buffer::frames),
        [32, 64, 128, 256, 512, 1024]
    );
    assert_eq!(studio.buffer().frames(), 256);
    assert_eq!(studio.audio_health(), AudioHealth::default());
    room.wait(480);
    room.faults(7, 2);
    assert_eq!(
        studio.audio_health(),
        AudioHealth {
            frames: 480,
            missed: 7,
            dropouts: 2
        }
    );
    studio.act(Command::Buffer(Buffer::default()));
    assert_eq!(studio.audio_health().missed, 7);
    studio.act(Command::Buffer(Buffer::ALL[0]));
    assert_eq!(studio.audio_health(), AudioHealth::default());
    room.wait(32);
    studio.look();
    assert_eq!(
        studio.audio_health(),
        AudioHealth {
            frames: 32,
            missed: 0,
            dropouts: 0
        }
    );
    assert_eq!(room.open_inputs(), 0);
    assert_eq!(studio.project(), &song);
    assert!(!studio.is_unsaved());
    assert!(studio.undo_name().is_none());
}

#[test]
fn a_monitor_reopens_on_the_same_track_and_the_measured_delay_follows_the_size() {
    let room = Rehearsal::default();
    let mut studio = playing_in(room.clone());
    let stereo = studio.choices()[2].clone();
    studio.act(Command::Listen {
        track: 0,
        choice: Some(stereo.clone()),
    });
    studio.act(Command::Monitor { track: 0, on: true });
    let signal = [0.125, -0.0625];
    room.feed(&vec![signal; 480 * 20]);
    studio.look();
    assert!(room.heard().ends_with(&[signal; 480]));
    for (buffer, count) in Buffer::ALL.into_iter().zip([32, 64, 128, 256, 512, 1024]) {
        assert!(studio.can_change_buffer());
        studio.act(Command::Buffer(buffer));
        assert_eq!(studio.buffer(), buffer);
        assert_eq!(room.open_inputs(), 1);
        assert_eq!(studio.listens_to(0), Some(&stereo));
        assert!(studio.is_monitoring(0));
        assert!(studio.monitor_delay(0).is_none());
        drop(room.heard());
        room.feed(&vec![signal; 16384]);
        studio.look();
        let heard = room.heard();
        assert!(heard.ends_with(&vec![signal; 4096]), "{count} frames");
        let (ms, _) = studio.monitor_delay(0).expect("two running clocks");
        // Here the input arrives immediately after the matching output call.
        // Keep another 32 frames for the filter and its margin.
        assert!(
            (ms * 48.0 - f64::from(count + 32)).abs() < 0.51,
            "{count} frames took {ms} ms"
        );
        assert_eq!(studio.audio_health().frames, count);
        assert_eq!(studio.problem(), None);
    }
}

/// One device refuses the smallest request even though it is in its range.
#[derive(Default)]
struct Picky {
    room: Rehearsal,
}

impl Venue for Picky {
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn buffer(&self) -> Buffer {
        self.room.buffer()
    }
    fn set_buffer(&mut self, buffer: Buffer) {
        self.room.set_buffer(buffer);
    }
    fn audio_health(&self) -> AudioHealth {
        self.room.audio_health()
    }
    fn begin(&mut self, mut show: Show, sounds: Sounds) {
        if self.buffer().frames() == 32 {
            show.fail("Unsupported size".into());
        } else {
            self.room.begin(show, sounds);
        }
    }
}

#[test]
fn an_output_that_refuses_a_size_goes_back_to_the_last_working_one() {
    let venue = Picky::default();
    let room = venue.room.clone();
    let mut studio = playing_in(venue);
    studio.act(Command::Buffer(Buffer::ALL[1]));
    room.wait(640);
    studio.look();
    studio.act(Command::Buffer(Buffer::ALL[0]));
    studio.look();
    room.wait(640);
    studio.look();
    assert_eq!(studio.buffer().frames(), 64);
    assert_eq!(studio.audio_health().frames, 64);
    assert!(studio.problem().unwrap().contains("Unsupported size"));
    assert!(studio.can_change_buffer());
}

#[test]
fn changing_size_cannot_rearm_a_monitor_that_just_detected_feedback() {
    let room = Rehearsal::default();
    let mut studio = playing_in(room.clone());
    let choice = Some(studio.choices()[2].clone());
    studio.act(Command::Listen { track: 0, choice });
    studio.act(Command::Monitor { track: 0, on: true });
    room.wait(9600);
    studio.look();
    let loud = [0.0, 0.5, 0.7, 0.5, 0.0, -0.5, -0.7, -0.5].map(|sample| [sample; 2]);
    room.feed(&loud.repeat(300));
    room.wait(48_000);
    // The guard has gone off but the window hasn't heard the news yet.
    studio.act(Command::Buffer(Buffer::Frames64));
    studio.look();
    assert!(!studio.is_monitoring(0));
    assert!(studio.problem().unwrap().contains("feedback"));
    assert!(studio.listens_to(0).is_some());
}
