//! A crop can leave the joining cut on its own.

use std::{
    fs,
    time::{Duration, Instant},
};

use project::{Exact, Id, Onto, Reading, Track};
use studio::Command;

use super::*;

fn joined(old: Id, new: Id) -> Clip {
    let mut clip = clip(Quarters::whole(1));
    clip.sounds.push(project::Cut {
        reading: Reading {
            to: Some(Exact::whole(24_000)),
            fade_in: Exact::new(9, 48_000).unwrap(),
            ..Reading::new(new, 0)
        },
        crossfade: Some(Box::new(project::Crossfade {
            reading: Reading {
                to: Some(Exact::whole(24_012)),
                backwards: true,
                ..Reading::new(old, 3)
            },
            before: Quarters::whole(1),
            unknown: project::Settings::new(),
        })),
        ..project::Cut::default()
    });
    clip
}

/// One file in the library and one missing. Use the same loader as the window.
fn library() -> (Studio, Id, Id) {
    with_tempos(vec![])
}

fn with_tempos(tempos: Vec<TempoPoint>) -> (Studio, Id, Id) {
    let lost = project::Sound::new("Gone.wav".as_ref(), "0".repeat(64), (48_000, 24_020, 2));
    let gone = lost.id;
    let project = Project {
        tempos,
        tracks: vec![Track::default()].into(),
        sounds: vec![lost].into(),
        clips: vec![joined(gone, gone)].into(),
        ..Project::default()
    };
    let mut studio = Studio::new(project, Box::new(Rehearsal::default()));
    let path = std::env::temp_dir().join(format!("waves-{}.wav", Id::new()));
    let mut data = vec![[0.5, -0.5]; 24_020];
    data[7] = [1.0, -1.0];
    fs::write(&path, sound::write(48_000, &data)).unwrap();
    studio.act(Command::AddSound {
        path: path.clone(),
        onto: Onto::At {
            track: 0,
            at: Quarters::ZERO,
        },
    });
    let began = Instant::now();
    while studio.reads() > 0 {
        assert!(began.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
        studio.look();
    }
    fs::remove_file(path).unwrap();
    let loaded = studio.project().sounds[1].id;
    (studio, loaded, gone)
}

#[test]
fn the_outgoing_file_still_counts_when_the_previous_cut_is_gone() {
    let (studio, loaded, gone) = library();
    assert!(!is_missing(&studio, &joined(loaded, loaded)));
    assert!(is_missing(&studio, &joined(gone, loaded)));
    assert!(is_missing(&studio, &joined(loaded, gone)));
}

#[test]
fn the_clip_lane_names_both_files_even_after_crop() {
    let a = project::Sound {
        name: "One".into(),
        ..project::Sound::default()
    };
    let b = project::Sound {
        name: "Two".into(),
        ..project::Sound::default()
    };
    let mut clip = joined(a.id, b.id);
    let first = project::Cut {
        reading: Reading::new(a.id, 0),
        ..project::Cut::default()
    };
    let project = Project {
        sounds: vec![a, b].into(),
        ..Project::default()
    };
    assert_eq!(
        label(&project, &clip, true, None),
        "Sound One, crossfade to Two, missing"
    );
    clip.sounds.insert(0, first);
    assert_eq!(
        label(&project, &clip, false, None),
        "Sound One, crossfade to Two"
    );
}

#[test]
fn a_missing_incoming_file_leaves_the_outgoing_ramp_in_view() {
    let (studio, loaded, gone) = library();
    let clip = joined(loaded, gone);
    let sounds = studio.sounds_in(&clip);
    let shown = pieces(&studio, &sounds, &clip, &placed(clip.length, 0), 24_000.0).unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(
        shown[0].extent().unwrap().width.to_bits(),
        9.0_f32.to_bits()
    );
    // The outgoing reversed file plays frames 11 down to 3. Frame 7
    // is twice as loud and is halfway through the fade.
    let pixels = edits::drawn(&shown[0]);
    for (i, rows) in [
        (0, 16..48),
        (2, 20..44),
        (4, 16..48),
        (6, 28..36),
        (8, 31..33),
        (9, 0..0),
    ] {
        assert_eq!(
            edits::solid(&pixels, i),
            rows.collect::<Vec<_>>(),
            "column {i}"
        );
    }
}

#[test]
fn a_crop_starts_both_pictures_in_the_middle_of_the_same_ramp() {
    let (studio, loaded, _) = library();
    let mut clip = joined(loaded, loaded);
    clip.sounds[0].offset = Quarters::new(4, 24_000).unwrap();
    let sounds = studio.sounds_in(&clip);
    let shown = pieces(&studio, &sounds, &clip, &placed(clip.length, 0), 24_000.0).unwrap();
    let mut peaks: Vec<_> = shown
        .iter()
        .filter(|piece| piece.x[0] == 0.0)
        .map(|piece| {
            let at = usize::try_from(piece.frames[0]).unwrap();
            piece.source.peak(at, at + 1)[1].to_bits()
        })
        .collect();
    peaks.sort_unstable();
    assert_eq!(peaks, [0.25_f32.to_bits(), 0.5_f32.to_bits()]);
}

#[test]
fn the_origins_can_have_a_tempo_change_between_them() {
    let (studio, loaded, gone) = with_tempos(vec![TempoPoint {
        at: Quarters::whole(2),
        speed: Quarters::whole(90),
        ramp: false,
    }]);
    let mut clip = joined(loaded, gone);
    // Half a beat at 24,000 frames per beat and 3/8 at 32,000.
    // The reversed reading is again 24,000 frames in at the join.
    clip.sounds[0].crossfade.as_mut().unwrap().before = Quarters::new(7, 8).unwrap();
    let placement = Placement {
        at: Quarters::new(19, 8).unwrap(),
        ..placed(clip.length, 0)
    };
    let sounds = studio.sounds_in(&clip);
    let shown = pieces(&studio, &sounds, &clip, &placement, 32_000.0).unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].frames, [0, 9]);
    let pixels = edits::drawn(&shown[0]);
    assert_eq!(edits::solid(&pixels, 4), (16..48).collect::<Vec<_>>());
}

#[test]
fn a_ramp_converted_to_one_frame_shows_only_the_old_sample_there() {
    let (studio, loaded, _) = library();
    let mut clip = joined(loaded, loaded);
    let cut = &mut clip.sounds[0];
    let old = cut.crossfade.as_mut().unwrap();
    old.reading = Reading::new(old.reading.sound, 7);
    old.before = Quarters::ZERO;
    cut.reading.fade_in = Exact::new(2, 96_000).unwrap();
    let sounds = studio.sounds_in(&clip);
    let shown = pieces(&studio, &sounds, &clip, &placed(clip.length, 0), 24_000.0).unwrap();
    assert_eq!(shown.len(), 3);
    let pixels = edits::drawn(&shown[0]);
    assert_eq!(edits::solid(&pixels, 0), (0..64).collect::<Vec<_>>());
    assert_eq!(edits::solid(&pixels, 1), Vec::<usize>::new());
    assert_eq!(edits::solid(&edits::drawn(&shown[1]), 0), [31, 32]);
    assert_eq!(shown[2].frames[0], 1);
}

#[test]
fn a_short_overlap_cannot_pick_up_a_peak_after_the_ramp() {
    let (studio, loaded, _) = library();
    for (reverse, frames) in [(false, 24_000), (true, 13)] {
        let mut clip = joined(loaded, loaded);
        let new = &mut clip.sounds[0].reading;
        new.fade_in = Exact::new(5, 48_000).unwrap();
        new.to = Some(Exact::whole(frames));
        new.backwards = reverse;
        // Frame seven is twice as loud, but outside both [0, 5) and [8, 13).
        let sounds = studio.sounds_in(&clip);
        let shown = pieces(&studio, &sounds, &clip, &placed(clip.length, 0), 40.0).unwrap();
        let pixels = edits::drawn(&shown[1]);
        assert_eq!(edits::solid(&pixels, 0), (16..48).collect::<Vec<_>>());
        assert_eq!(edits::solid(&pixels, 1), Vec::<usize>::new());
    }
}

#[test]
fn the_overview_stays_between_the_outgoing_edges_in_both_directions() {
    let incoming = SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: None,
        first: 0,
        end: 641,
        reverse: false,
        fade_in: 641,
        fade_out: 0,
    };
    for (reverse, played, lead) in [(false, 144..785, 144), (true, 714..1355, 181)] {
        let mut frames = vec![[1.0, -1.0]; 1_600];
        frames[played].fill([0.0, 0.0]);
        let file = Sound::new(48_000, frames);
        let window = SoundWindow {
            gain: model::ClipGain::UNITY,
            map_rate: None,
            original: None,
            first: 7,
            end: 1492,
            reverse,
            fade_in: 0,
            fade_out: 0,
        };
        let old = Source::outgoing(&file, Some(window), 137, incoming).unwrap();
        assert_eq!(old.lead(256), lead);
        let pixels = picture(old, 256, 0, 0).pixels.rgba();
        for i in 0..4 {
            assert_eq!(edits::solid(&pixels, i), [31, 32]);
        }
        assert_eq!(edits::solid(&pixels, 4), Vec::<usize>::new());
    }
}

#[test]
fn the_outgoing_envelope_and_the_distance_between_origins_belong_to_the_picture() {
    let waves = Waves::default();
    let file = Sound::new(48_000, vec![[1.0, -1.0]; 16]);
    let window = SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: None,
        first: 1,
        end: 16,
        reverse: false,
        fade_in: 9,
        fade_out: 0,
    };
    // At new age four the old window's own gain is 1/2 or 3/4.
    // The shared ramp then halves it or brings it to zero.
    for (ahead, fade_in, rows) in [
        (0, 9, 24..40),
        (2, 9, 20..44),
        (2, 5, 31..33),
        (0, 9, 24..40),
    ] {
        let incoming = SoundWindow { fade_in, ..window };
        let old = Source::outgoing(&file, Some(window), ahead, incoming).unwrap();
        let pixels = waves.picture(old, 1, 0).rgba();
        assert_eq!(edits::solid(&pixels, 4), rows.collect::<Vec<_>>());
    }
    assert_eq!(waves.0.borrow().pictures.len(), 3);
}

#[test]
fn a_repeated_join_stays_within_one_drawing_budget() {
    let (studio, loaded, _) = library();
    let clip = joined(loaded, loaded);
    let sounds = studio.sounds_in(&clip);
    let many = placed(Quarters::whole(600), 0);
    let shown = pieces(&studio, &sounds, &clip, &many, 16.0).unwrap();
    assert_eq!(shown.len(), 500);
    // Two rows over the overlap, then the full height again.
    let room = |piece: &Piece<'_>| {
        let (top, height) = piece.band.room((17.0, 23.0));
        [top, height].map(f32::to_bits)
    };
    assert_eq!(room(&shown[0]), [17.0_f32, 11.0].map(f32::to_bits));
    assert_eq!(room(&shown[1]), [29.0_f32, 11.0].map(f32::to_bits));
    assert_eq!(room(&shown[2]), [17.0_f32, 23.0].map(f32::to_bits));
    assert!(shown[0].mark(17.0, Color::WHITE).is_some());
    assert!(shown[1].mark(17.0, Color::WHITE).is_none());
}
