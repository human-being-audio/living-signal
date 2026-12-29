//! Ages and addresses of a prepared file interval are different things.
use model::{
    Clip, ClipId, Cue, Cut, FileSource, NoteEvent, Performance, Placement, Song, SoundWindow,
};
use timing::{Latency, Occurrence, Quarters, Tempo, TempoMap};

const SHORT: SoundWindow = SoundWindow {
    gain: model::ClipGain::UNITY,
    map_rate: None,
    original: None,
    first: 100,
    end: 108,
    reverse: false,
    fade_in: 3,
    fade_out: 5,
};

#[test]
fn addresses_reverse_and_the_written_fades_stay_in_playback_order() {
    for reverse in [false, true] {
        let window = SoundWindow { reverse, ..SHORT };
        let addresses = if reverse {
            [107, 106, 105, 104, 103, 102, 101, 100]
        } else {
            [100, 101, 102, 103, 104, 105, 106, 107]
        };
        let gains = [0.0_f32, 0.5, 1.0, 1.0, 0.75, 0.5, 0.25, 0.0];
        for ((age, address), gain) in (0..).zip(addresses).zip(gains) {
            assert_eq!(window.frame_at(age), Some(address));
            assert_eq!(window.gain_at(age).to_bits(), gain.to_bits());
        }
        for age in [i64::MIN, -1, 8, i64::MAX] {
            assert_eq!(window.frame_at(age), None);
            assert_eq!(window.gain_at(age).to_bits(), 0);
        }
    }
}

#[test]
fn a_collapsed_ramp_is_quiet_and_the_last_readable_frame_fits() {
    let window = SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: None,
        first: i64::MAX - 3,
        end: i64::MAX,
        reverse: true,
        fade_in: 1,
        fade_out: 1,
    };
    assert_eq!(window.frame_at(0), Some(i64::MAX - 1));
    assert_eq!(window.frame_at(2), Some(i64::MAX - 3));
    assert_eq!(window.gain_at(0).to_bits(), 0);
    assert_eq!(window.gain_at(1).to_bits(), 1.0_f32.to_bits());
    assert_eq!(window.gain_at(2).to_bits(), 0);
    for age in [3, i64::MAX] {
        assert_eq!(window.frame_at(age), None);
        assert_eq!(window.gain_at(age).to_bits(), 0);
    }
    for (first, end) in [(7, 7), (100, 0), (i64::MIN, i64::MAX)] {
        let empty = SoundWindow {
            first,
            end,
            ..window
        };
        assert_eq!(empty.frame_at(0), None);
        assert_eq!(empty.gain_at(0).to_bits(), 0);
    }
}

#[test]
fn one_frame_without_a_fade_keeps_exactly_its_original_gain() {
    let one = SoundWindow { end: 20, ..REVERSE };
    assert_eq!(one.frame_at(0), Some(19));
    assert_eq!(one.gain_at(0).to_bits(), 1.0_f32.to_bits());
    assert_eq!(one.frame_at(1), None);
    assert_eq!(one.gain_at(1).to_bits(), 0);
}

#[test]
fn a_long_fade_divides_before_rounding_to_the_sample_precision() {
    // 2^24 / (2^24 + 1) rounds to the f32 immediately before unity.
    // Rounding the denominator first would give unity a frame early.
    let window = SoundWindow {
        first: 0,
        end: 16_777_218,
        fade_in: 16_777_218,
        ..FORWARD
    };
    assert_eq!(window.gain_at(16_777_216).to_bits(), 0x3f7f_ffff);
    assert_eq!(window.gain_at(16_777_217).to_bits(), 1.0_f32.to_bits());
}

// At 120 BPM the two directions coincide at quarter one, file frame 24,019.
const FORWARD: SoundWindow = SoundWindow {
    gain: model::ClipGain::UNITY,
    map_rate: None,
    original: None,
    first: 19,
    end: 48_020,
    reverse: false,
    fade_in: 0,
    fade_out: 0,
};
const REVERSE: SoundWindow = SoundWindow {
    reverse: true,
    ..FORWARD
};

const fn at(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

const fn beat(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn cut(window: SoundWindow) -> Cut {
    Cut {
        sound: 7,
        window: Some(window.into()),
        ..Cut::default()
    }
}

fn placed(start: u32, length: u32, offset: u32) -> Placement {
    Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        at: beat(start),
        length: beat(length),
        offset: beat(offset),
    }
}

fn song(cuts: Vec<Cut>, line: Vec<Placement>) -> Song {
    let clip = Clip::new(beat(2), vec![]).expect("two quarters");
    arranged(clip.with_cuts(cuts).expect("valid cuts"), line)
}

fn arranged(clip: Clip, line: Vec<Placement>) -> Song {
    let speed = Tempo::new(48_000, 120, 1).expect("24,000 frames per quarter");
    let tempo = TempoMap::steady(speed).expect("constant tempo");
    Song::new(tempo, vec![clip], vec![line]).expect("disjoint placements")
}

const fn cue(window: SoundWindow, age: i64) -> Cue {
    Cue::Window {
        sound: 7,
        window,
        at: age,
        begins: age == 0,
    }
}

#[test]
fn only_an_unchanged_window_and_origin_cross_a_cut_without_a_cue() {
    for (next, offset, expected) in [
        (REVERSE, 1, None),
        (REVERSE, 0, Some(cue(REVERSE, 0))),
        (FORWARD, 1, Some(cue(FORWARD, 24_000))),
    ] {
        let second = Cut {
            at: beat(1),
            offset: beat(offset),
            ..cut(next)
        };
        let s = song(vec![cut(REVERSE), second], vec![placed(0, 2, 0)]);
        let mut performance = Performance::new(&s);
        let first = performance.play(&s, 0, at(24_000)).unwrap();
        assert_eq!(first.sounds, [(at(0), cue(REVERSE, 0))]);
        let later = performance.play(&s, 0, at(48_001)).unwrap();
        let mut cues = Vec::new();
        if let Some(new) = expected {
            cues.push((at(24_000), new));
        }
        cues.push((at(48_000), Cue::Silence));
        assert_eq!(later.sounds, cues);
    }
}

#[test]
fn entering_and_leaving_a_window_at_the_same_origin_each_send_one_cue() {
    let plain = Cut {
        sound: 7,
        ..Cut::default()
    };
    let interval = SoundWindow {
        first: 0,
        ..FORWARD
    };
    let middle = Cut {
        at: Quarters::new(1, 2).unwrap(),
        offset: Quarters::new(1, 2).unwrap(),
        ..cut(interval)
    };
    let last = Cut {
        at: beat(1),
        offset: beat(1),
        ..plain.clone()
    };
    let s = song(vec![plain, middle, last], vec![placed(0, 2, 0)]);
    let heard = Performance::new(&s).play(&s, 0, at(24_001)).unwrap();
    assert_eq!(
        heard.sounds,
        [
            (
                at(0),
                Cue::Sound {
                    sound: 7,
                    at: 0,
                    begins: true
                }
            ),
            (at(12_000), cue(interval, 12_000)),
            (
                at(24_000),
                Cue::Sound {
                    sound: 7,
                    at: 24_000,
                    begins: false
                }
            ),
        ]
    );
}

#[test]
fn a_seek_preserves_the_skipped_part_and_a_split_does_not_restart_it() {
    let line = vec![placed(0, 1, 0), placed(1, 1, 1)];
    let s = song(vec![cut(REVERSE)], line);
    let mut playing = Performance::new(&s);
    let heard = playing.play(&s, 0, at(48_001)).unwrap();
    assert_eq!(
        heard.sounds,
        [(at(0), cue(REVERSE, 0)), (at(48_000), Cue::Silence)]
    );
    for frame in [0, 1, 23_999, 24_000, 24_001, 47_999] {
        let mut joining = playing.picked_up(&[at(frame)], &[]);
        let heard = joining.play(&s, 0, at(frame + 1)).unwrap();
        assert_eq!(heard.sounds, [(at(frame), cue(REVERSE, frame))]);
    }
    let cropped = song(vec![cut(REVERSE)], vec![placed(0, 1, 1)]);
    let heard = Performance::new(&cropped).play(&cropped, 0, at(1)).unwrap();
    assert_eq!(heard.sounds, [(at(0), cue(REVERSE, 24_000))]);
}

#[test]
fn a_live_edit_at_the_same_file_frame_can_change_direction_or_envelope() {
    let before = song(vec![cut(FORWARD)], vec![placed(0, 2, 0)]);
    for changed in [
        REVERSE,
        SoundWindow {
            gain: model::ClipGain::from_tenths(-125).unwrap(),
            ..FORWARD
        },
        SoundWindow {
            fade_in: 32_000,
            ..FORWARD
        },
        SoundWindow {
            fade_out: 32_000,
            ..FORWARD
        },
        SoundWindow {
            end: 44_000,
            ..FORWARD
        },
    ] {
        let after = song(vec![cut(changed)], vec![placed(0, 2, 0)]);
        let mut playing = Performance::new(&before);
        playing.play(&before, 0, at(24_000)).unwrap();
        playing.follow(&before, &after, at(24_000)).unwrap();
        let heard = playing.play(&after, 0, at(24_001)).unwrap();
        assert_eq!(heard.sounds, [(at(24_000), cue(changed, 24_000))]);
    }
}

#[test]
fn capturing_keys_over_a_cropped_sound_keeps_its_original_file_fields() {
    let original = FileSource {
        frame: 123,
        fields: Some("fields".into()),
        window: Some("original interval".into()),
        crossfade: None,
    };
    let clip = Clip::new(beat(2), vec![])
        .unwrap()
        .with_sources(vec![(cut(REVERSE), Some(original.clone()))])
        .unwrap();
    let s = arranged(clip, vec![placed(0, 1, 1)]);
    let mut performance = Performance::new(&s);
    performance.press(0, at(40), Latency::ZERO, NoteEvent::on(60));
    performance.press(0, at(256), Latency::ZERO, NoteEvent::off(60));
    let take = performance.capture(&s, beat(4)).unwrap();
    let written = take.clip(take.track(0)[0].clip).unwrap();
    assert_eq!(written.notes().len(), 1);
    assert_eq!(written.file_source(0), Some(&original));
    assert_eq!(written.cuts()[0].window(), Some(REVERSE));
    assert_eq!(written.cuts()[0].offset, beat(1));
    let heard = Performance::new(&take).play(&take, 0, at(24_001)).unwrap();
    assert_eq!(
        heard.sounds,
        [(at(0), cue(REVERSE, 24_000)), (at(24_000), Cue::Silence)]
    );
}

#[test]
fn an_ordinary_cut_does_not_reserve_a_second_window_and_clock() {
    let bytes = size_of::<Cut>();
    assert!(bytes <= 192, "{bytes} bytes for one ordinary cut");
}

fn named(id: u64, cuts: Vec<Cut>) -> Song {
    let clip = Clip::new(beat(2), vec![]).expect("a clip").with_origin(id);
    arranged(
        clip.with_cuts(cuts).expect("valid cuts"),
        vec![placed(0, 6, 0)],
    )
}

#[test]
fn a_waiting_edit_cannot_make_a_player_guess_which_file_or_gate_it_replaced() {
    let saved = named(8, vec![cut(FORWARD)]);
    let first = at(1024);
    let play = |song: Song, ready: fn(&Cut) -> bool| {
        let mut sources = model::PreparedCuts::of(&saved);
        let mut run = Performance::new(&saved);
        run.play(&saved, 0, first).unwrap();
        run.follow(&saved, &song, first).unwrap();
        let (heard, _) = run
            .play_prepared(&song, 0, at(24_001), &mut sources, &ready)
            .unwrap();
        heard.sounds
    };
    let knows = |c: &Cut| c == &cut(FORWARD);
    assert_eq!(
        play(named(8, vec![cut(REVERSE)]), knows),
        [] as [(Occurrence, Cue); 0]
    );
    // A reader already in this player can be used straight away.
    let changed = [(first, cue(REVERSE, 1024))];
    assert_eq!(play(named(8, vec![cut(REVERSE)]), |_| true), changed);
    assert_eq!(play(named(8, vec![cut(REVERSE)]), |_| false), changed);
    assert_eq!(play(named(9, vec![cut(REVERSE)]), knows), changed);
    let removed = play(named(8, vec![]), knows);
    assert_eq!(removed, [(first, Cue::Silence)]);
    let later = Cut {
        at: beat(1),
        ..cut(REVERSE)
    };
    assert_eq!(
        play(named(8, vec![later]), knows),
        [(first, Cue::Silence), (at(24_000), cue(REVERSE, 0))]
    );
    let shorter = Cut {
        length: Some(beat(1)),
        ..cut(REVERSE)
    };
    assert_eq!(
        play(named(8, vec![shorter]), knows),
        [(first, cue(REVERSE, 1024)), (at(24_000), Cue::Silence)]
    );
    let other = Cut {
        sound: 6,
        ..cut(REVERSE)
    };
    assert_eq!(
        play(named(8, vec![other]), knows),
        [(
            first,
            Cue::Window {
                sound: 6,
                window: REVERSE,
                at: 1024,
                begins: false
            }
        )]
    );
}

#[test]
fn successive_edits_keep_the_prepared_age_including_a_crop_and_a_file_offset() {
    let saved = named(
        8,
        vec![Cut {
            sound: 7,
            from: 11,
            offset: beat(1),
            ..Cut::default()
        }],
    );
    let mut sources = model::PreparedCuts::of(&saved);
    let mut run = Performance::new(&saved);
    let mut before = saved.clone();
    let mut first = at(0);
    for (i, window) in [REVERSE, FORWARD, REVERSE].into_iter().enumerate() {
        let edited = named(8, vec![cut(window)]);
        run.follow(&before, &edited, first).unwrap();
        let end = at(48_000 * i64::try_from(i).unwrap() + 50);
        let (heard, _) = run
            .play_prepared(&edited, 0, end, &mut sources, &|c| c.window.is_none())
            .unwrap();
        assert_eq!(
            heard.sounds,
            [(
                at(end.get() - 50),
                Cue::Sound {
                    sound: 7,
                    at: 24_011,
                    begins: false
                }
            )]
        );
        before = edited;
        first = end;
    }
}

#[test]
fn a_new_file_offset_that_was_already_heard_survives_another_edit() {
    let plain = |from| {
        named(
            9,
            vec![Cut {
                sound: 7,
                from,
                ..Cut::default()
            }],
        )
    };
    let initial = plain(0);
    let mut sources = model::PreparedCuts::of(&initial);
    let adjusted = plain(900);
    let edited = named(9, vec![cut(REVERSE)]);
    let mut run = Performance::new(&initial);
    run.play(&initial, 0, at(1_000)).unwrap();
    run.follow(&initial, &adjusted, at(1_000)).unwrap();
    let knows = |c: &Cut| c.window.is_none();
    let (heard, _) = run
        .play_prepared(&adjusted, 0, at(2_000), &mut sources, &knows)
        .unwrap();
    assert_eq!(
        heard.sounds,
        [(
            at(1_000),
            Cue::Sound {
                sound: 7,
                at: 1_900,
                begins: false
            }
        )]
    );
    run.follow(&adjusted, &edited, at(2_000)).unwrap();
    let (heard, _) = run
        .play_prepared(&edited, 0, at(48_001), &mut sources, &knows)
        .unwrap();
    assert_eq!(
        heard.sounds,
        [(
            at(48_000),
            Cue::Sound {
                sound: 7,
                at: 900,
                begins: true
            }
        )]
    );
}
