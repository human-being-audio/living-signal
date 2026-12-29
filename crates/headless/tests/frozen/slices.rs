//! First two directions of a shared map, then the fixed slice that
//! a key plays. Keep the sound of each independently of the older song.

use headless::{Frame, Session, Setup, Which, export};
use project::Project;
use timing::Quarters;

use crate::{
    files::frame,
    heard::{Band, first_difference, number},
};

fn phrase(project: &Project, rate: u32) -> Vec<Frame> {
    let band = Band::new(project, rate);
    let song = project.song(rate).expect("song");
    let output = export(&song, band.rig(), Quarters::whole(2)).expect("phrase");
    assert_eq!(output.run_up, 0);
    assert_eq!(first_difference(&output.mix, &output.stems[0]), None);
    for engine in [Which::Reference, Which::Live] {
        let heard = band.mix(engine, 0, output.mix.len());
        assert_eq!(first_difference(&heard, &output.mix), None);
    }
    output.mix
}

fn hit(project: &Project, rate: u32, engine: Which) -> Vec<Frame> {
    let band = Band::new(project, rate);
    let song = project.song(rate).expect("song");
    let pad = project.banks[0].pads[0].id;
    let (scene, length) = project.pads().hit(pad).expect("first slice");
    let mut session = Session::new(
        song,
        band.rig(),
        Setup {
            engine,
            ..Setup::default()
        },
    )
    .expect("play");
    session.hit(&scene, length).expect("down");
    let mut left = rate;
    while left > 0 {
        let block = left.min(349);
        session.render(block).expect("hear");
        left -= block;
    }
    let taken = session.capture(Quarters::whole(2)).expect("capture");
    let taken = project
        .try_with_recorded(&taken, &std::collections::HashMap::new())
        .expect("in song");
    let reopened = Project::from_text(&taken.to_text()).expect("open");
    let heard = phrase(&reopened, rate);
    assert_eq!(
        first_difference(&heard, &session.heard()[..heard.len()]),
        None
    );
    heard
}

#[test]
fn beats_in_both_directions_and_a_slice_after_capture() {
    let text = include_str!("../../../project/tests/songs/4-slices.json");
    // Reference renders on Apple silicon, 27 December 2026.
    // Each number covers the entire mix, including attacks and tails.
    for (rate, frozen) in [
        (
            44_100,
            [
                0xf564_cb41_a499_f070,
                0x41b4_b743_df70_f746,
                0xc382_73a7_0626_f94b,
            ],
        ),
        (
            48_000,
            [
                0x85a6_f838_01fb_6855,
                0x218e_e468_2b43_9c5c,
                0xe993_d2c8_e47c_9f7e,
            ],
        ),
        (
            96_000,
            [
                0xb8fd_3e82_86dd_8a6f,
                0xf7df_4d10_49c8_9fdb,
                0x8a75_ae30_178a_8a13,
            ],
        ),
    ] {
        let mut song = Project::from_text(text).unwrap();
        let backwards = phrase(&song, rate);
        song.clips[0].sounds[0].reading.backwards = false;
        let forward = phrase(&song, rate);
        let slice = hit(&song, rate, Which::Live);
        let reference = hit(&song, rate, Which::Reference);
        assert_eq!(first_difference(&slice, &reference), None);
        assert_eq!(
            [number(&backwards), number(&forward), number(&slice)],
            frozen,
            "{rate} Hz"
        );
        if rate == 48_000 {
            // The slice starts half a second into the sound. At 174
            // the join at half a beat is on ceil(240000/29) = 8,276.
            for i in 64..8_276 {
                assert_eq!(slice[i as usize], frame("Sand", 24_000 + i));
            }
            for i in 8_756..16_488 {
                assert_eq!(slice[i as usize], frame("Sand", 48_000 + i - 8_276));
            }
            assert!(slice[16_616..].iter().flatten().all(|s| *s == 0.0));
        }
    }
}

#[test]
fn each_half_of_the_map_can_be_made_to_play_at_the_file_rate() {
    let text = include_str!("../../../project/tests/songs/4-slices.json");
    let mut song = Project::from_text(text).unwrap();
    // Leave the 25,000 and 23,000 frame intervals alone. At 120
    // beats a minute and 2N output frames a second, a beat of N
    // file frames needs no filter or fractional stepping.
    for (n, zero) in [(25_000_u32, 0_u32), (23_000, 25_000)] {
        song.speed = Quarters::whole(120);
        for reverse in [false, true] {
            song.clips[0].sounds[0].reading.backwards = reverse;
            let out = phrase(&song, 2 * n);
            let first = if (zero == 0) == reverse { n } else { 0 };
            for i in 64..n - 64 {
                let source = zero + if reverse { n - 1 - i } else { i };
                assert_eq!(out[(first + i) as usize], frame("Sand", source));
            }
        }
    }
}
