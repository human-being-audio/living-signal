//! Clips that are cut, detached and grown, some of them while they play.

use super::{BEAT, Band, Dice, RATE, Stand, assert_same, q};
use headless::Which;
use project::{Note, Project};

/// A single, unwarped recording across a change from 120 to 60 BPM.
/// Beat two starts at 24,000. The next two quarters take 96,000 frames.
/// There is no reason to repeat a sample or fade anywhere inside it.
#[test]
fn cutting_across_a_tempo_change_preserves_every_frame_through_an_edit_and_export() {
    cut_while_playing(false);
}

#[test]
fn detaching_the_middle_piece_while_playing_it_preserves_every_frame() {
    cut_while_playing(true);
}

fn cut_while_playing(detach: bool) {
    let mut band = Band::new(1, vec![Dice(218).noise(180_000)]);
    let clip = band.clip(0, 4);
    band.place(0, clip, q(0, 1), q(4, 1));
    band.project.tempos.push(project::TempoPoint {
        at: q(1, 1),
        speed: q(60, 1),
        ramp: false,
    });
    let mut running = Stand::new(&band);
    running.play(10);
    for at in [q(7, 3), q(1, 1), q(2, 3)] {
        let selected: Vec<_> = band.project.tracks[0]
            .placements
            .iter()
            .map(|&p| (0, p))
            .collect();
        let edit = band
            .project
            .phrase(&selected, project::Phrase::Split { at })
            .expect("the split point falls inside a clip");
        band.project.apply(&edit);
        running.change(&band);
    }
    assert_eq!(band.project.tracks[0].placements.len(), 4);
    if detach {
        running.play(60);
        let piece = band.project.tracks[0].placements[2];
        assert_eq!(piece.at, q(1, 1));
        // This piece starts on frame 24,000 and ends on 88,000.
        assert!((24_000..88_000).contains(&running.song().len()));
        let edit = band
            .project
            .make_independent(&[(0, piece)])
            .expect("no note is held through either edge");
        band.project.apply(&edit);
        assert_ne!(band.project.tracks[0].placements[2].clip, clip);
        running.change(&band);
        band.project = Project::from_text(&band.project.to_text()).expect("a saved clip");
    }
    let expected = &band.sounds[0].1.whole().expect("it is in memory")[..120_000];
    running.play(250);
    assert_same(&running.song()[..120_000], expected);
    for engine in [Which::Live, Which::Reference] {
        assert_same(&band.heard(engine, None, 120_000), expected);
    }
    let song = band.project.song(RATE).expect("the song plays at 48 kHz");
    let file = headless::export(&song, band.rig(), q(3, 1)).expect("the mix and stem");
    assert_same(&file.mix[..120_000], expected);
    assert_same(&file.stems[0][..120_000], expected);
}

/// A two-bar pattern with short sound at the top. Repeating the note
/// in its second bar creates a third bar. If the clip stopped there,
/// the next sound would be a whole bar early on every other turn.
#[test]
fn growing_a_mixed_clip_never_shortens_the_next_audio_cycle() {
    use project::{Chord, Hit};
    let mut band = Band::new(1, vec![Dice(173).noise(500)]);
    let id = band.clip(0, 8);
    band.place(0, id, q(0, 1), q(24, 1));
    let note = Note {
        key: 60,
        at: q(7, 1),
        length: q(1, 1),
        ..Note::default()
    };
    band.project.clips[0].notes.push(note.clone());
    let source = band.project.clips[0].id;
    let selection = [Hit {
        clip: source,
        note: note.clone(),
    }];
    let copied = band.project.copy_notes(&selection).unwrap();
    let mut expected = vec![[0.0; 2]; 24 * BEAT];
    for frame in [0, 192_000, 384_000] {
        expected[frame..frame + 500]
            .copy_from_slice(band.sounds[0].1.whole().expect("it is in memory"));
    }
    for change in [
        band.project
            .chord(&selection, Chord::Duplicate { step: q(1, 4) })
            .unwrap(),
        band.project.again(0, &[note], q(1, 4)).unwrap(),
        band.project.paste_notes(&copied, source, q(8, 1)).unwrap(),
    ] {
        let before = band.project.clone();
        band.project.apply(&change);
        assert_eq!(band.project.clips[0].notes.len(), 2);
        assert_eq!(band.project.tracks, before.tracks);
        for engine in [Which::Live, Which::Reference] {
            let samples = band.heard(engine, None, 24 * BEAT);
            assert_same(&samples, &expected);
        }
        assert_eq!(band.project.clips[0].length, q(16, 1));
        band.project = before;
    }
}
