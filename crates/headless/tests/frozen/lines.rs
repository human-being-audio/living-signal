//! Between the crossings of mute's halfway mark, hold it above half.
//! Both surviving parts of the triangle must switch at the original times.

use crate::heard::{Band, first_difference, number};
use headless::{Which, export};
use project::{Project, Step};
use timing::Quarters;

#[test]
fn the_two_parts_of_a_line_cross_half_with_the_uncut_line() {
    let text = include_str!("../../../project/tests/songs/4-line-parts.json");
    let opened = Project::from_text(text).unwrap();
    let reopened = Project::from_text(&opened.to_text()).unwrap();
    assert_eq!(opened, reopened);
    let mut whole = reopened.clone();
    let end = Quarters::whole(4);
    whole.controls[0].steps = vec![
        Step::line(Quarters::ZERO, 0.0),
        Step::line(Quarters::whole(2), 1.0),
        Step::new(end, 0.0),
    ];
    let hashes = [44_100, 48_000, 96_000].map(|rate| {
        let band = Band::new(&reopened, rate);
        let song = reopened.song(rate).unwrap();
        let output = export(&song, band.rig(), end).unwrap();
        let mix = &output.mix;
        assert_eq!(output.run_up, 0);
        let q = rate as usize / 2;
        assert!(mix[..q].iter().any(|p| p[0].abs() > 0.001));
        assert!(
            mix[q + 512..3 * q]
                .iter()
                .all(|p| p[0] == 0.0 && p[1] == 0.0)
        );
        assert!(mix[3 * q..4 * q].iter().any(|p| p[0].abs() > 0.001));
        let uncut = Band::new(&whole, rate).mix(Which::Reference, 0, mix.len());
        assert_eq!(first_difference(&uncut, mix), None);
        for engine in [Which::Reference, Which::Live] {
            let heard = band.mix(engine, 0, mix.len());
            assert_eq!(first_difference(&heard, mix), None);
        }
        number(mix)
    });
    // Regression fingerprints measured on Apple silicon, 27 December 2026.
    assert_eq!(
        hashes,
        [
            0xd556_a735_519e_0955,
            0xede3_d166_34df_143d,
            0x33a8_80c6_22c9_9a45
        ]
    );
}
