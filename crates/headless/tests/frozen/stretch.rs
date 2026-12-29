//! An additive example. Preserve the exact mix of a tuned reading
//! joined to its reverse, with a different grain clock on either side.

use crate::heard::{Band, first_difference, number};
use headless::{Which, export};
use project::Project;
use timing::Quarters;

#[test]
fn an_attack_on_each_side_of_a_tuned_crossfade() {
    let text = include_str!("../../../project/tests/songs/4-stretch.json");
    let project = Project::from_text(text).unwrap();
    let hashes = [44_100, 48_000, 96_000].map(|rate| {
        let band = Band::new(&project, rate);
        let song = project.song(rate).unwrap();
        let output = export(&song, band.rig(), Quarters::whole(4)).unwrap();
        assert_eq!(output.run_up, 0);
        assert_eq!(output.mix.len(), rate as usize * 2);
        assert_eq!(first_difference(&output.mix, &output.stems[0]), None);
        for segment in output.mix.chunks_exact(rate as usize / 5) {
            assert!(segment.iter().any(|p| p[0].abs() > 0.001));
        }
        for engine in [Which::Reference, Which::Live] {
            let heard = band.mix(engine, 0, output.mix.len());
            assert_eq!(first_difference(&heard, &output.mix), None);
        }
        number(&output.mix)
    });
    // Reference renders measured on Apple silicon, 27 December 2026.
    // Cover every channel and frame of the two seconds at each rate.
    assert_eq!(
        hashes,
        [
            0x1cc5_b318_9cc4_2a84,
            0xcda6_13b3_6584_0e2f,
            0x5efa_b584_542d_849d
        ]
    );
}
