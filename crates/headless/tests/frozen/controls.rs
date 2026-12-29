//! A filter sweep, a drive set by hand and a test plugin with
//! a known base before the first point.

use crate::heard::{Band, first_difference, number};
use headless::{Which, export};
use project::Project;
use timing::Quarters;

#[test]
fn a_filter_opens_under_a_second_instrument() {
    let text = include_str!("../../../project/tests/songs/4-controls.json");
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
    // Full mix of the test song measured from the offline render
    // on Apple silicon, 27 December 2026.
    assert_eq!(
        hashes,
        [
            0xb4b9_192a_6715_ef32,
            0x7316_694b_0924_b187,
            0xae56_0e35_4d69_6cea
        ]
    );
}
