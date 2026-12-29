use touch::Velocity;

/// Seven bits as sixteen, the way M2-115-U, "MIDI 2.0 Bit Scaling and Resolution",
/// draws it in figure 1. Up to the middle, zeros follow. Above it, everything but
/// the first bit is written again and again until there is no more room.
fn drawn(seven: u8) -> u16 {
    let bits = format!("{seven:07b}");
    let again = bits.strip_prefix('1').unwrap_or("0");
    let bits: String = bits.chars().chain(again.chars().cycle()).take(16).collect();
    u16::from_str_radix(&bits, 2).expect("sixteen bits")
}

#[test]
fn seven_bits_become_sixteen_the_way_midi_2_does_it() {
    for seven in 0..128 {
        let velocity = Velocity::from_7_bits(seven);
        assert_eq!(velocity.get(), drawn(seven), "{seven}");
        assert_eq!(velocity.to_7_bits(), seven, "and back");
    }
    // Table 5 of the same paper.
    for (seven, sixteen) in [
        (0, 0),
        (5, 2_560),
        (30, 15_360),
        (32, 16_384),
        (64, 32_768),
        (70, 35_888),
        (96, 49_412),
        (120, 61_895),
        (127, 65_535),
    ] {
        assert_eq!(Velocity::from_7_bits(seven), Velocity::new(sixteen));
    }
    let all: Vec<_> = (0..128).map(Velocity::from_7_bits).collect();
    assert!(all.is_sorted_by(|one, next| one < next), "harder is more");
    // It can't be said in 7 bits, so it is nonsense and not a surprise.
    assert_eq!(Velocity::from_7_bits(200), Velocity::FULL);
}

#[test]
fn sixteen_bits_become_seven_by_leaving_the_rest_out() {
    for sixteen in 0..=u16::MAX {
        let seven = Velocity::new(sixteen).to_7_bits();
        assert_eq!(u16::from(seven), sixteen / 512, "{sixteen}");
    }
}

/// Before notes had a velocity, plugins were told 0.8, or 102 of 127, and that keys
/// are let go with none. Songs from then have to sound the same to the last bit.
#[test]
fn a_note_that_says_nothing_is_played_as_it_always_was() {
    let usual = Velocity::default();
    assert_eq!(usual, Velocity::USUAL);
    assert_eq!(usual.share().to_bits(), 0.8_f64.to_bits());
    #[expect(clippy::cast_possible_truncation, reason = "VST3 has 32 bits")]
    let short = usual.share() as f32;
    assert_eq!(short.to_bits(), 0.8_f32.to_bits());
    assert_eq!(usual.to_7_bits(), 102);
    assert_eq!(Velocity::NONE.share().to_bits(), 0.0_f64.to_bits());
    assert_eq!(Velocity::NONE.to_7_bits(), 0);
}

#[test]
fn a_share_goes_from_nothing_to_exactly_one_and_loses_nothing() {
    assert_eq!(Velocity::FULL.share().to_bits(), 1.0_f64.to_bits());
    let mut last = -1.0;
    for sixteen in 0..=u16::MAX {
        let share = Velocity::new(sixteen).share();
        assert!(last < share && share <= 1.0, "{sixteen}");
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is from 0 to 65,535"
        )]
        let back = (share * 65_535.0).round() as u16;
        assert_eq!(back, sixteen);
        last = share;
    }
}
