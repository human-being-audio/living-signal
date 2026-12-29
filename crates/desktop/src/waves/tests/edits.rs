use model::SoundWindow;

use super::*;

const WINDOW: SoundWindow = SoundWindow {
    gain: model::ClipGain::UNITY,
    map_rate: None,
    original: None,
    first: 7,
    end: 15,
    reverse: true,
    fade_in: 0,
    fade_out: 0,
};

fn one_cut<'a>(
    studio: &'a Studio,
    sounds: &'a [(Cut, Option<&'a Reading>)],
    beat: f32,
) -> Piece<'a> {
    let length = Quarters::whole(1);
    let mut shown = pieces(studio, sounds, &clip(length), &placed(length, 0), beat).unwrap();
    assert_eq!(shown.len(), 1);
    shown.pop().unwrap()
}

/// The single cached picture for a short piece at this zoom.
pub(super) fn drawn(piece: &Piece<'_>) -> Vec<u8> {
    let waves = Waves::default();
    assert!(
        piece
            .view(
                (&waves, Seen::ALL),
                (0.0, 20.0),
                (Color::BLACK, Color::WHITE)
            )
            .is_some()
    );
    let drawn = waves.0.borrow();
    assert_eq!(drawn.pictures.len(), 1);
    drawn.pictures.values().next().unwrap().pixels.rgba()
}

fn picture_of(sound: Sound, window: SoundWindow, beat: f32) -> Vec<u8> {
    let cut = Cut {
        window: Some(window.into()),
        ..Cut::default()
    };
    drawn(&one_cut(
        &studio(false),
        &[(cut, Some(&Reading::Ready(sound)))],
        beat,
    ))
}

/// Rows covered in full. Silence has two full rows and two half rows.
pub(super) fn solid(pixels: &[u8], column: usize) -> Vec<usize> {
    (0..ROWS)
        .filter(|row| pixels[(row * COLUMNS + column) * 4 + 3] == 255)
        .collect()
}

#[test]
fn reverse_changes_the_order_of_the_samples_but_not_the_fades() {
    let mut frames = vec![[1.0, -1.0]; 32];
    frames[8..10].fill([0.75, -0.75]);
    frames[10] = [-1.0, 0.25];
    frames[11] = [0.5, -0.25];
    frames[12..14].fill([0.75, -0.375]);
    let sound = Sound::new(48_000, frames);
    let window = SoundWindow {
        fade_in: 4,
        fade_out: 4,
        ..WINDOW
    };
    let pixels = picture_of(sound, window, 24_000.0);
    let spans = [
        31..33,
        24..36,
        16..40,
        16..40,
        24..64,
        16..48,
        24..40,
        31..33,
    ];
    for (col, rows) in spans.into_iter().enumerate() {
        assert_eq!(
            solid(&pixels, col),
            rows.collect::<Vec<_>>(),
            "column {col}"
        );
    }
    assert_eq!(solid(&pixels, 8), Vec::<usize>::new());
}

#[test]
fn overview_blocks_cannot_borrow_loud_neighbors_from_outside_the_window() {
    let mut frames = vec![[1.0, -1.0]; 1_100];
    frames[7..1_031].fill([0.25, -0.125]);
    frames[512] = [-0.5, 0.125];
    let sound = Sound::new(48_000, frames);
    for reverse in [false, true] {
        let window = SoundWindow {
            reverse,
            end: 1_031,
            ..WINDOW
        };
        // One column spans 1,024 frames, over four misaligned overview blocks.
        let pixels = picture_of(sound.clone(), window, 10.0);
        assert_eq!(solid(&pixels, 0), (24..48).collect::<Vec<_>>());
        assert_eq!(solid(&pixels, 1), Vec::<usize>::new());
    }
}

#[test]
fn a_zoomed_out_window_uses_whole_file_blocks_between_its_partial_edges() {
    let mut frames = vec![[1.0, -1.0]; 1_024];
    frames[7..256].fill([0.25, -0.125]);
    frames[256..512].fill([0.5, -0.25]);
    frames[512..768].fill([0.75, -0.375]);
    frames[768..775].fill([0.125, -0.5]);
    let sound = Sound::new(48_000, frames);
    for reverse in [false, true] {
        let window = SoundWindow {
            reverse,
            end: 775,
            ..WINDOW
        };
        let pixels = picture_of(sound.clone(), window, 40.0);
        let mut spans = [24..36, 16..40, 8..44, 28..48];
        if reverse {
            spans.reverse();
        }
        for (col, rows) in spans.into_iter().enumerate() {
            assert_eq!(solid(&pixels, col), rows.collect::<Vec<_>>());
        }
        assert_eq!(solid(&pixels, 4), Vec::<usize>::new());
    }
}

#[test]
fn a_short_fade_removes_a_peak_even_in_an_overview() {
    let mut frames = vec![[0.25, -0.125]; 512];
    frames[0] = [-1.0, 1.0];
    frames[511] = [-1.0, 1.0];
    let sound = Sound::new(48_000, frames);
    let window = SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: None,
        first: 0,
        end: 512,
        reverse: true,
        fade_in: 256,
        fade_out: 256,
    };
    let pixels = picture_of(sound, window, 40.0);
    for column in 0..2 {
        assert_eq!(solid(&pixels, column), (24..36).collect::<Vec<_>>());
    }
}

#[test]
fn a_long_fade_uses_the_middle_gain_of_each_full_overview_block() {
    let sound = Sound::new(48_000, vec![[1.0, -1.0]; 32_768]);
    let window = SoundWindow {
        first: 0,
        end: 32_768,
        fade_in: 32_768,
        ..WINDOW
    };
    let pixels = picture_of(sound, window, 40.0);
    // The gains at ages 128, 16,512 and 32,640 cover these rows in full.
    for (column, rows) in [(0, 31..33), (64, 16..48), (127, 1..63)] {
        assert_eq!(solid(&pixels, column), rows.collect::<Vec<_>>());
    }
}

#[test]
fn a_crop_after_the_last_aligned_block_starts_with_the_next_picture() {
    let studio = studio(false);
    let mut frames = vec![[1.0, -1.0]; 262_151];
    // One picture is 1,024 columns of 256 frames here. The window starts
    // seven frames into it and spills seven frames into the next.
    frames[262_144..].fill([0.25, -0.5]);
    let ready = Reading::Ready(Sound::new(48_000, frames));
    let cut = Cut {
        offset: Quarters::from_ratio(262_137, 24_000).unwrap(),
        window: Some(
            SoundWindow {
                end: 262_151,
                reverse: false,
                ..WINDOW
            }
            .into(),
        ),
        ..Cut::default()
    };
    let pixels = drawn(&one_cut(&studio, &[(cut, Some(&ready))], 40.0));
    assert_eq!(solid(&pixels, 0), (24..48).collect::<Vec<_>>());
    assert_eq!(solid(&pixels, 1), Vec::<usize>::new());
}

#[test]
fn a_crop_and_a_placement_offset_skip_into_the_same_fade() {
    let studio = studio(false);
    let mut frames = vec![[0.0; 2]; 25_000];
    // The reversed window starts with frame 24,007. Peaks at 6,007 and
    // 12,007 are three quarters and halfway through its fade.
    frames[6_007] = [-1.0, 1.0];
    frames[12_007] = [-1.0, 1.0];
    let ready = Reading::Ready(Sound::new(48_000, frames));
    let cut = Cut {
        offset: Quarters::from_ratio(1, 2).unwrap(),
        window: Some(
            SoundWindow {
                end: 24_008,
                fade_in: 24_001,
                ..WINDOW
            }
            .into(),
        ),
        ..Cut::default()
    };
    let length = Quarters::whole(2);
    let placement = Placement {
        offset: Quarters::from_ratio(1, 4).unwrap(),
        ..placed(length, 0)
    };
    let sounds = [(cut, Some(&ready))];
    let shown = pieces(&studio, &sounds, &clip(length), &placement, 24_000.0).unwrap();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].frames, [18_000, 60_000]);
    assert_eq!(
        shown[0].extent().unwrap().width.to_bits(),
        6_001.0_f32.to_bits()
    );
    assert_eq!(shown[1].frames, [12_000, 18_000]);
    assert_eq!(shown[1].x[0].to_bits(), 42_000.0_f32.to_bits());
    assert_eq!(
        shown[1].extent().unwrap().width.to_bits(),
        6_000.0_f32.to_bits()
    );
    let waves = Waves::default();
    for (piece, age, rows) in [(&shown[0], 18_000, 8..56), (&shown[1], 12_000, 16..48)] {
        let image = waves.picture(piece.source, 1, age / COLUMNS).rgba();
        assert_eq!(solid(&image, age % COLUMNS), rows.collect::<Vec<_>>());
    }
}

#[test]
fn a_tempo_change_moves_the_window_end_in_beats_without_stretching_it() {
    let studio = studio(true);
    let ready = Reading::Ready(Sound::new(48_000, vec![[0.0; 2]; 80_000]));
    let length = Quarters::whole(4);
    let cut = Cut {
        offset: Quarters::from_ratio(1, 4).unwrap(),
        window: Some(
            SoundWindow {
                end: 72_007,
                ..WINDOW
            }
            .into(),
        ),
        ..Cut::default()
    };
    let sounds = [(cut, Some(&ready))];
    let shown = pieces(&studio, &sounds, &clip(length), &placed(length, 0), 64.0).unwrap();
    // 6,000 skipped, two beats at 24,000 each, then 32,000 per beat.
    assert_eq!(shown[7].frames, [48_000, 54_000]);
    assert_eq!(shown[8].frames, [54_000, 62_000]);
    assert_eq!(shown[10].frames, [70_000, 78_000]);
    let last = shown[10].extent().unwrap();
    assert_eq!(last.end, 72_000);
    assert_eq!(last.width.to_bits(), 4.0_f32.to_bits());
    assert!(shown[11].extent().is_none());
}

#[test]
fn a_placement_past_the_window_draws_no_more_of_the_file() {
    let studio = studio(false);
    let ready = Reading::Ready(Sound::new(48_000, vec![[1.0; 2]; 64]));
    let cut = Cut {
        // Eight frames at 120 BPM, 48 kHz.
        offset: Quarters::from_ratio(1, 3_000).unwrap(),
        window: Some(WINDOW.into()),
        ..Cut::default()
    };
    let sounds = [(cut, Some(&ready))];
    let piece = one_cut(&studio, &sounds, 40.0);
    let waves = Waves::default();
    assert!(
        piece
            .view(
                (&waves, Seen::ALL),
                (0.0, 20.0),
                (Color::BLACK, Color::WHITE)
            )
            .is_none()
    );
    assert!(waves.0.borrow().pictures.is_empty());
}

#[test]
fn a_cached_picture_is_shared_only_by_the_same_window() {
    let studio = studio(false);
    let ready = Reading::Ready(Sound::new(48_000, vec![[0.5; 2]; 64]));
    let waves = Waves::default();
    let draw = |window: Option<SoundWindow>| {
        let cut = Cut {
            window: window.map(Into::into),
            ..Cut::default()
        };
        let sounds = [(cut, Some(&ready))];
        let piece = one_cut(&studio, &sounds, 40.0);
        assert!(
            piece
                .view(
                    (&waves, Seen::ALL),
                    (0.0, 20.0),
                    (Color::BLACK, Color::WHITE)
                )
                .is_some()
        );
    };
    draw(None);
    draw(Some(WINDOW));
    draw(Some(WINDOW));
    draw(Some(SoundWindow { first: 6, ..WINDOW }));
    draw(Some(SoundWindow { end: 16, ..WINDOW }));
    draw(Some(SoundWindow {
        reverse: false,
        ..WINDOW
    }));
    draw(Some(SoundWindow {
        fade_in: 4,
        ..WINDOW
    }));
    draw(Some(SoundWindow {
        fade_out: 4,
        ..WINDOW
    }));
    assert_eq!(waves.0.borrow().pictures.len(), 7);
}

fn half(first: i64, end: i64, reverse: bool) -> SoundWindow {
    SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: Some(model::OriginalFrames {
            first: 7,
            end: 3_077,
            rate: 96_000,
            output: 48_000,
            speed: model::Speed::new(1, 2).unwrap(),
        }),
        first,
        end,
        reverse,
        fade_in: 0,
        fade_out: 0,
    }
}

#[test]
fn a_slowed_picture_counts_original_samples_even_after_an_advance() {
    let mut pcm = vec![[1.0, -1.0]; 3_200];
    pcm[7..3_077].fill([0.0; 2]);
    pcm[7] = [-0.25, 0.25];
    pcm[3_076] = [-0.75, 0.75];
    pcm[3_074] = [-0.5, 0.5];
    let sound = Sound::new(48_000, vec![[0.0; 2]; 1_600]).with_original(Sound::new(96_000, pcm));
    let old = Source::new(&sound, Some(half(0, 3_070, true)));
    assert_eq!(old.len(), 3_070);
    assert_eq!(old.peak(0, 1), [-0.75, 0.75]);
    assert_eq!(old.peak(2, 3), [-0.5, 0.5]);
    assert_eq!(old.peak(3, 3_069), [0.0; 2]);
    assert_eq!(old.peak(3, 3_070), [-0.25, 0.25]);
    let window = SoundWindow {
        fade_in: 3,
        ..half(2, 3_070, true)
    };
    let joined = Source::new(&sound, Some(window)).incoming();
    assert_eq!(joined.len(), 3);
    assert_eq!(joined.window.unwrap().first, 2);
    assert_eq!(joined.peak(0, 3), [0.0; 2]);
    let outgoing = Source::outgoing(&sound, Some(half(0, 3_070, true)), 2, window).unwrap();
    assert_eq!(outgoing.len(), 3);
    assert_eq!(outgoing.peak(0, 3), [-0.5, 0.5]);
    let seen = Waves::default();
    let source = Source::new(&sound, Some(half(2, 3_070, true)));
    let pixels = seen.picture(source, 1, 0).rgba();
    let tail = seen.picture(source, 1, 2).rgba();
    assert_eq!(solid(&tail, 1019), (24..40).collect::<Vec<_>>());
    assert_eq!(solid(&tail, 1020), Vec::<usize>::new());
    assert_eq!(solid(&pixels, 0), (16..48).collect::<Vec<_>>());
    assert_eq!(solid(&pixels, 1), [31, 32]);
}

#[test]
fn changing_the_original_invalidates_the_picture_even_with_the_same_preview_buffer() {
    let draft = Sound::new(48_000, vec![[0.0; 2]; 1_600]);
    let waves = Waves::default();
    for level in [0.25, 0.5] {
        let sound = draft
            .clone()
            .with_original(Sound::new(96_000, vec![[level, -level]; 3_200]));
        let _picture = waves.picture(Source::new(&sound, Some(half(0, 3_070, false))), 1, 0);
    }
    assert_eq!(waves.0.borrow().pictures.len(), 2);
}

#[test]
fn a_cut_gain_changes_the_picture_at_ordinary_speed_and_on_the_original() {
    let frames = vec![[-0.5, 0.25]; 3_200];
    let sound = Sound::new(48_000, frames.clone()).with_original(Sound::new(96_000, frames));
    for mut window in [WINDOW, half(0, 3_070, true)] {
        let end = usize::try_from(window.end - window.first).unwrap();
        for (tenths, want) in [
            (-200, [-0.05_f32, 0.025]),
            (-600, [0.0, 0.0]),
            (0, [-0.5, 0.25]),
        ] {
            window.gain = model::ClipGain::from_tenths(tenths).unwrap();
            let source = Source::new(&sound, Some(window));
            for length in [1, end] {
                assert_eq!(
                    source.peak(0, length).map(f32::to_bits),
                    want.map(f32::to_bits)
                );
            }
        }
    }
}
