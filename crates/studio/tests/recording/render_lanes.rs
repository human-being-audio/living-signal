//! The input alone supplies the expected samples. With 65 frames
//! the two weights are exact fractions of 64.

#[path = "jam.rs"]
mod jam;

use super::super::{BEAT, until};
use super::{Command, Folder, Project, Studio, VOCALS, beats, capture_by, looped, read, voice};
use headless::{Frame, Session, Setup, Which, build_for, export};
use project::TakeEdit;
use studio::Rehearsal;

fn change(studio: &mut Studio, change: TakeEdit) {
    let song = studio.project();
    let id = song.comps[0].members[0].clip;
    let edit = song
        .comp_edit(id, beats(4), studio.sample_rate(), change)
        .expect("pick");
    studio.act(Command::Edit(edit));
    assert_eq!(studio.problem(), None);
}

fn expected(first: usize) -> Vec<Frame> {
    from_input(&voice(), first)
}

fn from_input(sung: &[Frame], first: usize) -> Vec<Frame> {
    let selected = &sung[first + 12 * BEAT..][..4 * BEAT];
    let earlier = &sung[first + 4 * BEAT..][..4 * BEAT];
    let mut want = selected.to_vec();
    want[BEAT..2 * BEAT].copy_from_slice(&earlier[BEAT..2 * BEAT]);
    for n in 0..=64_u16 {
        let gain = f32::from(n) / 64.;
        for (at, a, b) in [(BEAT, selected, earlier), (2 * BEAT, earlier, selected)] {
            let i = at + usize::from(n);
            want[i] = std::array::from_fn(|ch| a[i][ch] * (1. - gain) + b[i][ch] * gain);
        }
    }
    want
}

fn compare(heard: &[Frame], want: &[Frame]) {
    let difference = heard
        .iter()
        .zip(want)
        .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
    assert!(heard.len() >= want.len());
    assert_eq!(difference.map(|n| (n, heard[n], want[n])), None);
}

fn check(song: &Project, folder: &Folder, want: &[Frame]) {
    let rate = Rehearsal::SAMPLE_RATE;
    let sounds: Vec<_> = song
        .sounds
        .iter()
        .map(|file| {
            let frames = read(&folder.at("Sounds").join(&file.file));
            (file.id.get(), sound::Sound::new(rate, frames))
        })
        .collect();
    let find = |id| {
        sounds
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, file)| file.clone())
    };
    let rig = || {
        build_for(song, rate, None, (&|_, _| None, &find))
            .expect("recordings")
            .rig
    };
    let model = song.song(rate).expect("plays");
    for engine in [Which::Live, Which::Reference] {
        for (from, block) in [(0, 32), (4, 127), (5, 1024)] {
            let setup = Setup {
                engine,
                from: beats(from),
                ..Setup::default()
            };
            let mut session = Session::new(model.clone(), rig(), setup).expect("an engine");
            let latency = session.wait().get() as usize;
            let mut rendered = 0;
            while rendered < latency + (8 - from as usize) * BEAT {
                session.render(block).expect("a block");
                rendered += block as usize;
            }
            let start = from.max(4) as usize;
            // A seek already inside a recording has its own attack.
            let rise = if from == 5 { 64 } else { 0 };
            let got = latency + (start - from as usize) * BEAT + rise;
            let expected = (start - 4) * BEAT + rise;
            compare(&session.heard()[got..], &want[expected..]);
        }
    }
    let file = export(&model, rig(), beats(8)).expect("export");
    compare(&file.mix[4 * BEAT..], want);
    compare(&file.stems[VOCALS][4 * BEAT..], want);
}

#[test]
fn the_recorded_choice_matches_the_input_live_offline_and_on_the_stem() {
    let folder = Folder::new("lanes-render");
    let (mut studio, _room, first) = looped(&folder);
    capture_by(&mut studio, Command::Capture);
    let before = studio.project().to_text();
    change(
        &mut studio,
        TakeEdit::Pick {
            pass: 0,
            start: beats(1),
            end: beats(2),
        },
    );
    studio.act(Command::Undo);
    assert_eq!(studio.project().to_text(), before);
    studio.act(Command::Redo);
    for join in [beats(1), beats(2)] {
        change(&mut studio, TakeEdit::Fade { join, frames: 65 });
    }
    until(&mut studio, |s| s.reads() == 0);
    let path = folder.at("Comp.song");
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |s| s.path() == Some(&path) && !s.is_unsaved());
    assert_eq!(studio.problem(), None);
    studio.close();
    drop(studio);
    let saved = project::open(&path).unwrap();
    assert_eq!(saved.mended, Vec::<String>::new());
    let mut song = saved.project;
    song.tracks[0].mix.muted = true;
    check(&song, &folder, &expected(first));
}

#[test]
fn hear_pass_and_hear_comp_compare_the_same_beat_without_an_edit() {
    use studio::AuditionPhrase;
    let folder = Folder::new("compare-phrases");
    let (mut studio, room, first) = looped(&folder);
    capture_by(&mut studio, Command::Capture);
    until(&mut studio, |s| s.reads() == 0);
    room.wait(960);
    drop(room.heard());
    let before = studio.project().to_text();
    let step = studio.undo_step();
    let clip = studio.project().comps[0].members[0].clip;
    let choice = |pass| AuditionPhrase {
        clip,
        origin: beats(4),
        start: beats(1),
        end: beats(2),
        pass,
    };
    let input = voice();
    for (pass, start) in [(Some(0), 120_000), (None, 312_000)] {
        studio.act(Command::HearPhrase(choice(Some(1))));
        studio.act(Command::HearPhrase(choice(pass)));
        until(&mut studio, |s| {
            assert_eq!(s.audition_problem(), None);
            s.phrase_progress().is_some()
        });
        assert_eq!(studio.auditioning_phrase(), Some(choice(pass)));
        assert_eq!(studio.auditioning(), None);
        assert_eq!(studio.phrase_progress(), Some((0, 24_000)));
        room.wait(24_480);
        studio.look();
        let heard = room.heard();
        let want: Vec<_> = input[first + start + 64..first + start + 23_936]
            .iter()
            .map(|sample| sample.map(|v| v * 0.25))
            .collect();
        compare(&heard[64..], &want);
        assert_eq!(&heard[24_000..], &[[0.; 2]; 480]);
        assert_eq!(studio.auditioning_phrase(), None);
    }
    studio.act(Command::HearPhrase(choice(Some(3))));
    assert!(
        studio.audition_problem().is_some(),
        "that pass ends at beat 1.6"
    );
    assert_eq!(studio.auditioning_phrase(), None);
    studio.act(Command::HearPhrase(choice(Some(0))));
    studio.act(Command::StopAudition);
    room.wait(480);
    studio.look();
    assert_eq!(room.heard(), [[0.; 2]; 480]);
    assert_eq!(studio.undo_step(), step);
    assert_eq!(studio.project().to_text(), before);
    studio.act(Command::HearPhrase(choice(Some(0))));
    until(&mut studio, |s| s.phrase_progress().is_some());
    room.wait(480);
    assert_ne!(room.heard(), [[0.; 2]; 480]);
    change(
        &mut studio,
        TakeEdit::Pick {
            pass: 0,
            start: beats(1),
            end: beats(2),
        },
    );
    room.wait(480);
    assert_eq!(&room.heard()[64..], &[[0.; 2]; 416]);
    assert_eq!(studio.auditioning_phrase(), None);
}
