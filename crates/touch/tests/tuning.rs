use touch::Tuning;

#[test]
fn a_semitone_is_the_same_however_it_is_said() {
    let bits = |number: f64| number.to_bits();
    assert_eq!(bits(Tuning::NONE.semitones()), bits(0.0));
    assert_eq!(Tuning::default(), Tuning::NONE);
    // A quarter tone up, and a sixteenth of a semitone down.
    for (parts, semitones, cents) in [
        (1 << 24, 0.5, 50.0),
        (-(1 << 21), -0.0625, -6.25),
        (1 << 25, 1.0, 100.0),
        (i32::MIN, -64.0, -6_400.0),
    ] {
        let tuning = Tuning::new(parts);
        assert_eq!(bits(tuning.semitones()), bits(semitones));
        assert_eq!(bits(tuning.cents()), bits(cents));
        assert_eq!(tuning.get(), parts);
    }
}

/// Nothing that comes in from MIDI 2.0 or goes out to a CLAP is rounded.
#[test]
fn every_step_is_there_in_semitones_and_in_cents() {
    let steps = (i32::MIN..=i32::MAX).step_by(65_521);
    for parts in steps.chain([i32::MAX, i32::MAX - 1, 1, -1]) {
        let tuning = Tuning::new(parts);
        let back = tuning.semitones() * 33_554_432.0;
        assert_eq!(back.to_bits(), f64::from(parts).to_bits());
        let back = tuning.cents() * 33_554_432.0;
        assert_eq!(back.to_bits(), (f64::from(parts) * 100.0).to_bits());
    }
}
