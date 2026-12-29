//! Two sends to Room, a pan that crosses centre, and a brief mute
//! on the mix, with a delay on Room and a nudge on the track.

use crate::heard::{Band, first_difference, number};
use headless::{Which, export};
use project::Project;
use timing::Quarters;

#[test]
fn a_strip_turns_together_with_its_sends() {
    let text = include_str!("../../../project/tests/songs/4-mixer.json");
    let opened = Project::from_text(text).unwrap();
    let reopened = Project::from_text(&opened.to_text()).unwrap();
    assert_eq!(opened, reopened);
    let hashes = [44_100, 48_000, 96_000].map(|rate| {
        let band = Band::new(&reopened, rate);
        let song = reopened.song(rate).unwrap();
        let output = export(&song, band.rig(), Quarters::whole(4)).unwrap();
        assert_eq!(output.run_up, 0);
        assert!(output.mix.len() >= rate as usize * 2);
        assert_eq!(output.stems.len(), 2);
        for stem in &output.stems {
            assert!(stem.iter().any(|p| p[0].abs() > 0.001));
        }
        for engine in [Which::Reference, Which::Live] {
            let heard = band.mix(engine, 0, output.mix.len());
            assert_eq!(first_difference(&heard, &output.mix), None);
        }
        number(&output.mix)
    });
    // Regression fingerprints measured on Apple silicon, 27 December 2026.
    assert_eq!(
        hashes,
        [
            0xfbef_3f23_1d24_8585,
            0x3b17_7dc6_45f1_65ad,
            0x4c88_460b_6970_de65
        ]
    );
}
