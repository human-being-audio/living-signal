//! A groove may move a strike into an earlier block.
use headless::{Moment, Player, Rig, Session, Setup, Which, build, export};
use model::NoteEvent;
use project::{Clip, Device, Hit, Placement, Project, Settings, Track};
use touch::Velocity;

use super::{RATE, note, q};

fn part() -> Project {
    let mut rhythm = note(1, 1, 43);
    rhythm.at = q(119, 480); // fifty frames early
    let mut target = note(1, 1, 60);
    target.velocity = Velocity::new(26_214);
    let mut project = Project {
        speed: q(120, 1),
        clips: [target, rhythm]
            .map(|hit| Clip {
                length: q(1, 1),
                notes: vec![hit],
                ..Clip::default()
            })
            .to_vec()
            .into(),
        tracks: vec![Track {
            placements: vec![Placement {
                clip: 0,
                length: q(4, 1),
                ..Placement::default()
            }],
            devices: vec![Device::new("kick", Settings::new())],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let [target, source] = [0_usize, 1].map(|index| {
        let clip = &project.clips[index];
        Hit {
            clip: clip.id,
            note: clip.notes[0].clone(),
        }
    });
    let groove = project
        .copy_groove(&[source], q(1, 4), q(4, 1))
        .expect("an early second step");
    let edit = project
        .groove(&[target], &groove, 100, 100)
        .expect("both timing and accent");
    project.apply(&edit);
    project.clips.pop();
    project
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("one kick").rig
}

fn setup(engine: Which) -> Setup {
    Setup {
        ahead: 2_400,
        warm_up: Some(480_000),
        engine,
        ..Setup::default()
    }
}

fn check(sound: &[[f32; 2]], block: u32, hand: usize) {
    // One live key. Four quarter-note loops. At the usual velocity a
    // kick alone peaks at 0.7 on its first frame.
    let hits = [hand, 5_950, 29_950, 53_950, 77_950];
    let expected = super::kick(&hits, 96_000);
    for (i, (&frame, value)) in sound[..96_000].iter().zip(expected).enumerate() {
        assert_eq!(
            frame.map(f32::to_bits),
            [value.to_bits(); 2],
            "block {block}, frame {i}"
        );
    }
}

#[test]
fn an_early_accent_sounds_in_every_loop_through_an_overdub_and_reopen() {
    let project = part();
    for block in [32_u32, 64, 128, 256, 512, 1_024] {
        let song = project.song(RATE).unwrap();
        let (mut player, mut stage) =
            Player::live(song, rig(&project), setup(Which::Live)).unwrap();
        let mut live = vec![[0.0; 2]; 98_304];
        let margin = block + 96;
        for (chunk, out) in live.chunks_mut(block as usize).enumerate() {
            let start = i64::try_from(chunk).unwrap() * i64::from(block);
            // The hand comes in while the preceding buffer is being heard.
            for (sound, event) in [(3_000, NoteEvent::on(67)), (4_000, NoteEvent::off(67))] {
                if (start - i64::from(block)..start).contains(&sound) {
                    player
                        .press(0, event, Some(Moment { sound, margin }))
                        .unwrap();
                }
            }
            player.keep_up().unwrap();
            stage.play(out);
        }
        assert_eq!(player.health(), engine::Health::default());
        assert_eq!(player.refused(), None);
        // Only the live key waits for a buffer and 2 ms. Capture places it
        // at the frame the player was listening to.
        check(&live, block, 3_000 + block as usize + 96);
        let take = player.take(q(4, 1)).unwrap();
        let saved = Project::from_text(&project.with_take(&take).to_text()).unwrap();
        let song = saved.song(RATE).unwrap();
        for engine in [Which::Live, Which::Reference] {
            let mut session = Session::new(song.clone(), rig(&saved), setup(engine)).unwrap();
            for _ in (0..96_000).step_by(block as usize) {
                session.render(block).unwrap();
            }
            check(&session.heard(), block, 3_000);
        }
        let rendered = export(&song, rig(&saved), q(4, 1)).unwrap();
        check(&rendered.mix, block, 3_000);
        check(&rendered.stems[0], block, 3_000);
    }
}
