use timing::{Quarters, Tempo, TempoMap};

use super::{Performance, Song, Step};

#[test]
fn a_short_block_needs_only_the_points_here_and_its_two_neighbors() {
    let map = TempoMap::steady(Tempo::new(48_000, 120, 1).unwrap()).unwrap();
    let q = |n| Quarters::new(n, 2).unwrap();
    let steps = (0..1_000_i32)
        .map(|i| Step::line(Quarters::whole(i.unsigned_abs()), f64::from(i)))
        .collect();
    let song = Song::new(map, vec![], vec![])
        .unwrap()
        .with_controls(vec![steps])
        .unwrap();
    let mut player = Performance::new(&song);
    let around = |live: &Performance| {
        let (steps, _) = live.steps(&song, 0, Some(q(999)), q(1_001)).unwrap();
        steps
            .into_iter()
            .map(|step| step.value)
            .take(5)
            .collect::<Vec<_>>()
    };
    assert_eq!(around(&player), [499.0, 500.0, 501.0]);
    for i in 0..1_000_i32 {
        player
            .turn(&song, 0, -f64::from(i), Quarters::whole(i.unsigned_abs()))
            .unwrap();
    }
    assert_eq!(around(&player), [-499.0, -500.0, -501.0]);

    // Return also cancels the turns waiting beyond beat 200. A block
    // at 499.5 must not rebuild the earlier touch or its release.
    player.release(&song, 0, q(400)).unwrap();
    let here = player.picked_up(&[], &[timing::Occurrence::new(11_988_000)]);
    assert_eq!(around(&here), [499.0, 500.0, 501.0]);
}

#[test]
fn a_fraction_too_fine_to_subtract_can_still_let_the_whole_pass_play() {
    let third = Quarters::new(1, 3).unwrap();
    let pass = timing::Pass {
        from: Some(third),
        to: Some(Quarters::new(2, 3).unwrap()),
        repeated: third,
    };
    // Half a quarter plus 2^-126. Its denominator times three cannot fit.
    let from = Quarters::from_ratio((1_i128 << 125) + 1, 1_i128 << 126).unwrap();
    let steps = [
        Step::new(Quarters::ZERO, 1.0),
        Step::new(Quarters::new(1, 4).unwrap(), 0.0),
    ];
    let kept = super::in_pass(&steps, &pass, Some(from), Quarters::new(3, 5).unwrap());
    assert_eq!(kept, 0..2);
}
