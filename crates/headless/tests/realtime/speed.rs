//! The control side builds both readers. Playback cannot allocate or free them.

use headless::{Player, build_for};
use model::Speed;
use project::{Clip, Cut, Exact, Id, Placement, Project, Reading, Track};
use sound::Sound;

use super::{LIVE, TOUCHED, q};

fn region(sound: Id, speed: Speed, backwards: bool) -> Reading {
    let lasts = |frames| Exact::new(frames, 44_100).expect("a time");
    Reading {
        to: Some(Exact::whole(36_017)),
        backwards,
        speed,
        fade_in: lasts(129),
        fade_out: lasts(257),
        ..Reading::new(sound, 17)
    }
}

#[test]
fn speed_direction_and_gain_can_change_without_touching_the_heap() {
    let id = Id::new();
    let file = project::Sound {
        id,
        rate: 44_100,
        frames: 44_100,
        channels: 2,
        ..project::Sound::default()
    };
    let pcm = Sound::new(44_100, vec![[0.25, -0.5]; 44_100]);
    let view = Sound::new(48_000, vec![[0.0; 2]; 48_000]).with_original(pcm);
    let cut = Cut {
        reading: region(id, Speed::new(3, 2).unwrap(), false),
        ..Cut::default()
    };
    let clip = Clip {
        id: Id::new(),
        length: q(1, 4),
        sounds: vec![cut],
        ..Clip::default()
    };
    let track = Track {
        id: Id::new(),
        placements: vec![Placement {
            id: Id::new(),
            length: q(4, 1),
            ..Placement::default()
        }],
        ..Track::default()
    };
    let song = Project {
        tracks: vec![track].into(),
        sounds: vec![file].into(),
        clips: vec![clip].into(),
        ..Project::default()
    };
    let rig = |song: &Project| {
        build_for(song, 48_000, None, (&|_, _| None, &|_| Some(view.clone())))
            .unwrap()
            .rig
    };
    let mut faster = song.clone();
    faster.clips[0].sounds[0].reading = region(id, Speed::new(7, 4).unwrap(), true);
    check_transition(&song, &faster, rig, 0.25);
    faster.clips[0].sounds[0].reading.gain = model::ClipGain::from_tenths(-200).unwrap();
    check_transition(&song, &faster, rig, 0.025);
}

fn check_transition(
    song: &Project,
    faster: &Project,
    rig: impl Fn(&Project) -> headless::Rig,
    expected: f32,
) {
    for block in [32, 64, 128, 256, 512, 1024] {
        let (mut player, mut stage) =
            Player::live(song.song(48_000).expect("a valid song"), rig(song), LIVE)
                .expect("a live player");
        let mut heard = vec![[0.; 2]; 48_000];
        for (i, out) in heard.chunks_mut(block).enumerate() {
            if i == 11_000 / block {
                player
                    .edit(faster.song(48_000).expect("the new reading"))
                    .expect("a live edit");
                player.change(rig(faster)).expect("a prepared handover");
                // The control thread may yield between warm-up blocks.
                // Advancing a whole 1,024 frames for every yield could
                // keep it exactly as far behind forever. Wait for the
                // offer, without changing the frame the stage is on.
                let began = std::time::Instant::now();
                while player.changed_at().is_none() {
                    assert!(began.elapsed() < std::time::Duration::from_secs(10));
                    player.keep_up().expect("warm up both readers");
                    assert_eq!(player.refused(), None);
                }
                let at = i * block + LIVE.ahead as usize;
                assert_eq!(
                    player.changed_at().expect("the offered frame").get(),
                    i64::try_from(at).expect("one second")
                );
            }
            player.keep_up().expect("playback advances");
            let before = TOUCHED.get();
            stage.play(out);
            assert_eq!(TOUCHED.get(), before, "{i} at {block}");
        }
        assert!(!player.is_changing());
        // At this point the reading is well beyond the fade and far from
        // either file edge. The left channel is constant on the original.
        assert!((heard[45_000][0] - expected).abs() < 0.00001, "{block}");
        assert_eq!(player.refused(), None);
        assert_eq!(player.health(), engine::Health::default());
        assert!(heard[2_000..].iter().all(|[l, r]| *l > 0.0 && *r < 0.0));
    }
}
