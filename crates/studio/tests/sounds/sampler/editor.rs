//! Choosing a key, auditioning it and giving it to a player are
//! three different actions, also while audio callbacks are running.

use super::{
    Command, Duration, Folder, Frame, Instant, Project, RATE, Studio, export, find, fs, open,
    plays, q, read, second, studio, written,
};
use crate::computer::Computer;
use project::{Edit, Id, Sample, Vault};
use studio::{Output, Sampling, SoundChoice, Venue};

fn until(s: &mut Studio, ready: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !ready(s) {
        s.look();
        std::thread::yield_now();
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "{:?} {:?}",
            s.sample_problem(),
            s.problem()
        );
    }
}

fn choose(s: &mut Studio, folder: &Folder, name: &str) -> SoundChoice {
    s.act(Command::FindSounds(folder.0.clone()));
    until(s, |s| !s.finding());
    s.found()
        .expect("a list")
        .matching(name)
        .next()
        .expect("the file")
        .choice
}

fn draft(s: &mut Studio) -> (Id, Sample) {
    until(s, |s| !s.loading_sample());
    assert_eq!(s.sample_problem(), None);
    let draft = s.sample_draft().expect("a selection");
    (draft.id, draft.selection)
}

fn chosen(s: &mut Studio, file: SoundChoice, on: Option<Id>) -> (Id, Sample) {
    s.act(Command::Sample(Sampling::Choose { file, on }));
    draft(s)
}

fn apply(draft: Id, selection: Sample) -> Command {
    Command::Sample(Sampling::Apply { draft, selection })
}

fn set(s: &mut Studio, draft: Id, selection: Sample) -> Id {
    s.act(apply(draft, selection));
    until(s, |s| !s.applying_sample());
    assert_eq!(s.sample_problem(), None);
    assert!(s.sample_draft().is_none());
    let id = s.take_sampled().expect("the instrument");
    assert_eq!(s.take_sampled(), None);
    id
}

fn listen(s: &mut Studio, draft: Id, selection: Sample, frames: usize) {
    s.act(Command::Sample(Sampling::Audition { draft, selection }));
    until(s, |s| {
        s.sample_progress().is_some() || !s.auditioning_sample()
    });
    assert_eq!(s.sample_problem(), None);
    assert_eq!(s.sample_progress(), Some((0, frames)));
    assert_eq!(s.auditioning(), None);
}

#[test]
fn audition_is_a_root_strike_from_the_selected_frames_in_either_direction() {
    let source = Folder::new("sample-hear");
    let (_, noise) = source.noise("Left.wav", 42, 24);
    let (mut s, room) = studio(Project::default());
    let before = s.project().clone();
    let choice = choose(&mut s, &source, "Left");
    let (d, mut sample) = chosen(&mut s, choice, None);
    assert_eq!((sample.from, sample.end), (0, 24));
    assert!(!s.auditioning_sample());
    sample.from = 4;
    sample.end = 12;
    for backwards in [true, false] {
        sample.backwards = backwards;
        listen(&mut s, d, sample, 8);
        room.wait(480);
        s.look();
        let heard = room.heard();
        assert_eq!(heard.len(), 480);
        for (i, pair) in heard[..8].iter().enumerate() {
            let original = if backwards { 11 - i } else { 4 + i };
            assert_eq!(*pair, noise[original].map(|v| v * 0.25));
        }
        assert!(heard[8..].iter().flatten().all(|v| *v == 0.));
        assert!(!s.auditioning_sample());
    }
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_step(), None);
    assert!(!s.is_playing());
    assert!(s.waiting_takes().next().is_none());
}

#[test]
fn opening_an_editor_or_cancelling_it_cannot_add_or_play_a_file() {
    let source = Folder::new("sample-abandon");
    source.noise("Hit.wav", 178, 12_000);
    let (mut s, room) = studio(Project::default());
    let before = s.project().clone();
    let file = choose(&mut s, &source, "Hit");
    let (first, sample) = chosen(&mut s, file, None);
    s.act(Command::Sample(Sampling::Audition {
        draft: first,
        selection: sample,
    }));
    s.act(Command::StopAudition);
    assert!(!s.auditioning_sample());
    assert_eq!(draft(&mut s).0, first);
    s.act(apply(first, sample));
    assert!(s.applying_sample());
    s.act(Command::Sample(Sampling::Cancel));
    assert!(!s.applying_sample());
    assert!(s.sample_draft().is_none());
    let (next, new) = chosen(&mut s, file, None);
    assert_ne!(first, next);
    s.act(apply(first, new));
    assert!(s.sample_problem().is_some());
    second(&mut s, &room);
    assert!(room.heard().iter().flatten().all(|v| *v == 0.));
    assert_eq!(s.project(), &before);
    assert_eq!(s.take_sampled(), None);
    assert_eq!(s.undo_step(), None);
}

#[test]
fn apply_imports_only_the_instrument_and_is_one_undo() {
    let source = Folder::new("sample-apply");
    source.noise("Bell.wav", 70, 12000);
    let target = Folder::new("sample-reopen");
    let (mut s, _room) = studio(Project::default());
    let before = s.project().clone();
    let file = choose(&mut s, &source, "Bell");
    let (draft, mut sample) = chosen(&mut s, file, None);
    sample.from = 92;
    sample.end = 801;
    sample.backwards = true;
    let new = set(&mut s, draft, sample);
    assert_eq!(
        s.reads(),
        0,
        "the prepared selection is already on the keys"
    );
    let written = s.project().clone();
    assert_eq!(written.tracks.len(), 1);
    assert!(written.clips.is_empty());
    assert_eq!(written.sounds.len(), 1);
    let d = &written.tracks[0].devices[0];
    assert_eq!(d.id, new);
    assert!(d.settings.is_empty());
    let r = d.reading.as_deref().unwrap();
    assert_eq!(Sample::of(&written.sounds[0], r), Ok(sample));
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_step(), None);
    s.act(Command::Redo);
    read(&mut s);
    assert_eq!(s.project(), &written);
    let song = target.0.join("Bell.song");
    s.act(Command::SaveAs(song.clone()));
    read(&mut s);
    s.close();
    drop(s);
    drop(source);
    let (s, _room) = open(&song);
    assert_eq!(s.missing(), []);
    assert_eq!(s.project().tracks, written.tracks);
}

#[test]
fn a_new_file_is_checked_again_before_apply_even_after_an_audition() {
    let source = Folder::new("sample-changed");
    source.noise("Hit.wav", 1, 480);
    let (mut s, room) = studio(Project::default());
    let before = s.project().clone();
    let file = choose(&mut s, &source, "Hit");
    let (draft, sample) = chosen(&mut s, file, None);
    listen(&mut s, draft, sample, 480);
    room.wait(480);
    s.look();
    source.noise("Hit.wav", 2, 480);
    s.act(apply(draft, sample));
    until(&mut s, |s| !s.applying_sample());
    assert!(s.sample_problem().is_some());
    assert_eq!(s.sample_draft().unwrap().id, draft);
    assert_eq!(s.undo_step(), None);
    assert_eq!(s.project(), &before);
    // The old choice still means the file they heard.
    s.act(Command::Sample(Sampling::Choose { file, on: None }));
    until(&mut s, |s| !s.loading_sample());
    assert!(s.sample_problem().unwrap().contains("changed"));
    assert!(s.sample_draft().is_none());
    let fresh = choose(&mut s, &source, "Hit");
    let (draft, sample) = chosen(&mut s, fresh, None);
    set(&mut s, draft, sample);
}

#[test]
fn a_change_to_the_song_or_the_output_while_applying_keeps_the_editor() {
    let source = Folder::new("sample-rates");
    source.noise("Hit.wav", 67, 24_000);
    let computer = Computer::new(vec![]);
    let slow = computer
        .outputs()
        .iter()
        .flat_map(Output::pairs)
        .find(|p| p.name() == Computer::SLOW)
        .unwrap();
    let mut s = Studio::new(super::empty(), Box::new(computer));
    let before = s.project().clone();
    let file = choose(&mut s, &source, "Hit");
    let (draft, mut sample) = chosen(&mut s, file, None);
    sample.from = 56;
    s.act(apply(draft, sample));
    s.act(Command::Output(slow));
    assert_eq!(s.sample_rate(), 44_100);
    until(&mut s, |s| !s.applying_sample());
    assert_eq!(s.project(), &before);
    assert!(s.sample_problem().is_some());
    s.act(apply(draft, sample));
    s.act(Command::Edit(Edit::RemoveTrack(0)));
    until(&mut s, |s| !s.applying_sample());
    assert_eq!(s.project().tracks.len(), 1);
    assert_eq!(s.project().sounds.len(), 0);
    assert!(s.sample_problem().is_some());
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
    assert_eq!(s.sample_draft().unwrap().original.rate(), 48_000);
    let id = set(&mut s, draft, sample);
    assert_eq!(s.reads(), 0);
    let sound = &s.project().sounds[0];
    let r = s.project().device(id).unwrap().reading.as_ref().unwrap();
    assert_eq!(r.selection(sound).unwrap(), 56..24_000);
    let Some(studio::Reading::Ready(view)) = s.reading_for(sound.id, true) else {
        panic!("prepared")
    };
    assert_eq!(view.rate(), 44_100);
    let native = view.original(RATE).unwrap();
    assert_eq!(native.length(), 24_000);
}

#[test]
fn edit_a_long_recording_on_the_keys_without_moving_its_notes() {
    let source = Folder::new("sample-keys");
    let (song, original) = written(&source, 1_200_000);
    let (mut s, room) = open(&song);
    let before = s.project().clone();
    let d = &before.tracks[0].devices[0];
    let selection = Sample::of(&before.sounds[0], d.reading.as_deref().unwrap()).unwrap();
    let on = Some(d.id);
    s.act(Command::Sample(Sampling::Song { on, selection }));
    let (draft, mut changed) = draft(&mut s);
    assert_eq!(s.sample_draft().unwrap().on(), on);
    assert_eq!(selection, changed);
    assert_eq!(s.sample_draft().unwrap().original.length(), 1_200_000);
    changed.backwards = false;
    changed.from += 17;
    changed.end -= 44;
    let expected: Vec<Frame> = original[44..12_000 - 17].iter().copied().rev().collect();
    listen(&mut s, draft, changed, expected.len());
    room.wait(12_480);
    s.look();
    let scaled: Vec<Frame> = expected.iter().map(|pair| pair.map(|v| v * 0.25)).collect();
    assert_eq!(&room.heard()[..expected.len()], scaled.as_slice());
    assert_eq!(s.project(), &before);
    assert_eq!(set(&mut s, draft, changed), d.id);
    assert_eq!(s.reads(), 0, "no second read of the selected frames");
    assert_eq!(s.project().clips, before.clips);
    assert_eq!(
        s.project().tracks[0].placements,
        before.tracks[0].placements
    );
    assert_eq!(s.project().sounds, before.sounds);
    plays(&mut s, &room, &expected);
    let printed = Folder::new("sample-output");
    let audio = export(&mut s, &printed.0);
    assert_eq!(find(&audio, &expected), Some(0));
    s.act(Command::Undo);
    read(&mut s);
    assert_eq!(s.project(), &before);
    plays(&mut s, &room, &original);
}

#[test]
fn a_replacement_plays_after_recovery_and_undo_restores_the_first_file() {
    let source = Folder::new("sample-original");
    let (song, original) = written(&source, 32_000);
    let added = Folder::new("sample-second");
    let (_, noise) = added.noise("Tom.wav", 28, 19_200);
    let vault = Folder::new("sample-recovery");
    let (mut s, room) = open(&song);
    s.keep_in(Vault::open(&vault.0).unwrap());
    let before = s.project().clone();
    let id = before.tracks[0].devices[0].id;
    let file = choose(&mut s, &added, "Tom");
    let (draft, mut sample) = chosen(&mut s, file, Some(id));
    sample.from = 330;
    sample.end = 12_100;
    let expected = &noise[330..12_100];
    assert_eq!(set(&mut s, draft, sample), id);
    assert_eq!(s.project().sounds.len(), 2);
    plays(&mut s, &room, expected);
    s.act(Command::Undo);
    read(&mut s);
    assert_eq!(s.project(), &before);
    plays(&mut s, &room, &original);
    s.act(Command::Redo);
    read(&mut s);
    assert!(s.settle());
    s.close();
    drop(s);
    let vault = Vault::open(&vault.0).unwrap();
    let saved = vault.lost().into_iter().next().unwrap().read().unwrap();
    let (mut s, room) = studio(Project::default());
    s.recover(saved).expect("fresh studio");
    read(&mut s);
    assert_eq!(s.project().tracks[0].devices[0].id, id);
    plays(&mut s, &room, expected);
}

#[test]
fn gain_speed_loudness_and_the_end_of_ten_seconds_are_heard_only_in_audition() {
    let source = Folder::new("sample-limit");
    for (name, pair) in [("Flat.wav", [0.5, -0.25]), ("Hot.wav", [8., -1.])] {
        fs::write(
            source.0.join(name),
            sound::write(RATE, &vec![pair; 500_000]),
        )
        .unwrap();
    }
    let (mut s, room) = studio(super::empty());
    let before = s.project().clone();
    let file = choose(&mut s, &source, "Flat");
    let (id, mut sample) = chosen(&mut s, file, None);
    sample.gain = model::ClipGain::from_tenths(-200).unwrap();
    listen(&mut s, id, sample, 480_000);
    room.wait(480_480);
    s.look();
    let heard = room.heard();
    assert_eq!(heard[0], [0.0125, -0.00625]);
    assert_eq!(heard[479_998], [0.0125 / 64., -0.00625 / 64.]);
    assert!(heard[479_999..].iter().flatten().all(|v| *v == 0.));
    sample.speed = model::Speed::new(2, 1).unwrap();
    listen(&mut s, id, sample, 250_000);
    room.wait(480);
    s.look();
    assert_eq!(s.sample_progress(), Some((480, 250_000)));
    s.act(Command::StopAudition);
    assert!(s.sample_draft().is_some());
    room.wait(480);
    let heard = room.heard();
    assert!(heard[480][0] > 0.);
    assert!(heard[543..].iter().flatten().all(|v| *v == 0.));
    let hot = choose(&mut s, &source, "Hot");
    let (id, mut sample) = chosen(&mut s, hot, None);
    sample.end = 960;
    listen(&mut s, id, sample, 960);
    room.wait(960);
    s.look();
    assert_eq!(room.heard(), [[0.25, -0.03125]; 960]);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_step(), None);
}

#[test]
fn only_the_selected_part_of_an_oversize_file_can_be_applied() {
    let source = Folder::new("sample-large");
    let (_, noise) = source.noise("Room.wav", 19, 1_100_000);
    let (mut s, room) = studio(super::empty());
    let file = choose(&mut s, &source, "Room");
    let (id, mut sample) = chosen(&mut s, file, None);
    assert_eq!(sample.end, 1_100_000);
    for bad in [
        sample,
        Sample { end: 0, ..sample },
        Sample {
            from: 100_000,
            end: 1_100_001,
            ..sample
        },
    ] {
        s.act(Command::Sample(Sampling::Audition {
            draft: id,
            selection: bad,
        }));
        assert!(s.sample_problem().is_some());
        assert!(!s.auditioning_sample());
        s.act(apply(id, bad));
        assert!(s.sample_problem().is_some());
        assert!(!s.applying_sample());
        assert_eq!(s.undo_step(), None);
        assert_eq!(s.sample_draft().unwrap().id, id);
    }
    sample.from = 1_099_520;
    listen(&mut s, id, sample, 480);
    room.wait(480);
    let expected: Vec<_> = noise[1_099_520..]
        .iter()
        .map(|v| v.map(|x| x * 0.25))
        .collect();
    assert_eq!(room.heard(), expected);
    set(&mut s, id, sample);
    assert_eq!(s.project().sounds[0].frames, 1_100_000);
    assert_eq!(s.reads(), 0);
}

#[test]
fn the_draft_is_absent_from_a_playing_song_and_its_export() {
    let source = Folder::new("sample-along");
    let (song, original) = written(&source, 48_000);
    let (mut s, room) = open(&song);
    let before = s.project().clone();
    let other = Folder::new("sample-other");
    let (_, noise) = other.noise("Bass.wav", 114, 16_000);
    let file = choose(&mut s, &other, "Bass");
    let (draft, sample) = chosen(&mut s, file, None);
    s.act(Command::PlayFrom(q(0, 1)));
    second(&mut s, &room);
    assert_eq!(find(&room.heard(), &original), Some(0));
    listen(&mut s, draft, sample, 16_000);
    assert!(s.is_playing());
    room.wait(480);
    s.look();
    let expected: Vec<_> = noise[..480].iter().map(|v| v.map(|x| x * 0.25)).collect();
    assert_eq!(room.heard(), expected);
    let destination = Folder::new("sample-mix");
    let printed = export(&mut s, &destination.0);
    assert_eq!(&printed[..12_000], &original);
    assert!(printed[12_000..].iter().flatten().all(|v| *v == 0.));
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_step(), None);
    s.act(Command::Stop);
    second(&mut s, &room);
    assert!(s.waiting_takes().next().is_none());
}

#[test]
fn another_song_and_a_newer_instrument_edit_win_over_the_draft() {
    let source = Folder::new("sample-retarget");
    let (song, _) = written(&source, 32_000);
    let (mut s, _room) = open(&song);
    let on = Some(s.project().tracks[0].devices[0].id);
    let selection = Sample::whole(&s.project().sounds[0]);
    s.act(Command::Sample(Sampling::Song { on, selection }));
    let (id, mut changed) = draft(&mut s);
    changed.end = 1100;
    s.act(Command::Edit(Edit::Sample {
        on,
        selection: changed,
        import: None,
    }));
    let step = s.undo_step();
    s.act(apply(id, selection));
    assert!(s.sample_problem().is_some());
    assert_eq!(s.undo_step(), step);
    // New is refused while the newer edit is unsaved. Keep the draft too.
    assert!(s.is_unsaved());
    s.act(Command::New);
    assert_eq!(s.sample_draft().unwrap().id, id);
    assert_eq!(s.undo_step(), step);
    s.act(Command::Undo);
    read(&mut s);
    assert!(!s.is_unsaved());
    s.act(Command::Sample(Sampling::Song { on, selection }));
    let (id, changed) = draft(&mut s);
    s.act(apply(id, changed));
    assert!(s.applying_sample());
    s.act(Command::New);
    s.look();
    assert!(s.sample_draft().is_none());
    assert_eq!(s.take_sampled(), None);
    assert_eq!(s.project().samples().count(), 0);
}

#[test]
fn another_audition_never_uses_the_audio_of_a_changed_choice() {
    let source = Folder::new("sample-stamp");
    let (file, _) = source.noise("Voice.wav", 7, 1_000);
    let (mut s, room) = studio(super::empty());
    let choice = choose(&mut s, &source, "Voice");
    let (draft, sample) = chosen(&mut s, choice, None);
    listen(&mut s, draft, sample, 1000);
    room.wait(1440);
    s.look();
    assert!(room.heard().iter().flatten().any(|v| *v != 0.));
    fs::write(file, sound::write(RATE, &[[0.; 2]; 1_001])).unwrap();
    s.act(Command::Sample(Sampling::Audition {
        draft,
        selection: sample,
    }));
    until(&mut s, |s| {
        !s.auditioning_sample() || s.sample_progress().is_some()
    });
    assert!(s.sample_problem().is_some());
    room.wait(1440);
    assert!(room.heard().iter().flatten().all(|v| *v == 0.));
    assert_eq!(s.undo_step(), None);
}

#[test]
fn supplying_the_missing_frames_is_an_explicit_choice_even_when_the_edges_are_unchanged() {
    let source = Folder::new("sample-missing");
    let (song, expected) = written(&source, 19_000);
    let found = Folder::new("sample-located");
    let old = fs::read_dir(source.0.join("Sounds"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::rename(old, found.0.join("Located.wav")).unwrap();
    let (mut s, room) = open(&song);
    let before = s.project().clone();
    let part = &before.tracks[0].devices[0];
    let file = choose(&mut s, &found, "Located");
    let (draft, mut sample) = chosen(&mut s, file, Some(part.id));
    assert_eq!(s.missing(), [(0, 0)]);
    sample.from = 6_000;
    sample.end = 18_000;
    sample.backwards = true;
    assert_eq!(set(&mut s, draft, sample), part.id);
    read(&mut s);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_step(), None);
    plays(&mut s, &room, &expected);
    let target = Folder::new("sample-fixed");
    let path = target.0.join("Repaired.song");
    s.act(Command::SaveAs(path.clone()));
    read(&mut s);
    s.close();
    drop(s);
    drop(found);
    let (mut s, room) = open(&path);
    plays(&mut s, &room, &expected);
}

#[test]
fn changing_output_during_a_draft_prepares_the_file_the_live_graph_will_use() {
    let source = Folder::new("sample-existing-rate");
    let (song, _) = written(&source, 24_000);
    let computer = Computer::new(vec![]);
    let slow = computer
        .outputs()
        .iter()
        .flat_map(Output::pairs)
        .find(|p| p.name() == Computer::SLOW)
        .unwrap();
    let mut s = Studio::new(Project::default(), Box::new(computer));
    s.act(Command::Open(song));
    read(&mut s);
    let id = s.project().tracks[0].devices[0].id;
    let selection = Sample::whole(&s.project().sounds[0]);
    s.act(Command::Sample(Sampling::Song {
        on: Some(id),
        selection,
    }));
    let (draft, mut new) = draft(&mut s);
    s.act(Command::Output(slow));
    read(&mut s);
    assert_eq!(s.sample_rate(), 44_100);
    new.from = 600;
    assert_eq!(set(&mut s, draft, new), id);
    assert_eq!(s.reads(), 0, "Apply must prepare the file currently in use");
    assert_eq!(s.missing(), []);
}

#[test]
fn a_familiar_file_cannot_vouch_for_another_or_lose_its_path_to_it() {
    let original = Folder::new("sample-keep");
    let other = Folder::new("sample-alias");
    let save = Folder::new("sample-shared");
    let (file, _) = original.noise("First.wav", 17, 48_000);
    let second = other.0.join("Second.wav");
    fs::copy(&file, &second).unwrap();
    let (mut s, _) = studio(Project::default());
    let first = choose(&mut s, &original, "First");
    let (d, a) = chosen(&mut s, first, None);
    let one = set(&mut s, d, a);
    let before = s.project().clone();
    let later = choose(&mut s, &other, "Second");
    let (d, b) = chosen(&mut s, later, None);
    other.noise("Second.wav", 81, 48_000);
    s.act(apply(d, b));
    until(&mut s, |s| !s.applying_sample());
    assert!(s.sample_problem().is_some());
    assert_eq!(s.project(), &before);
    fs::copy(&file, &second).unwrap();
    let (d, b) = chosen(&mut s, later, None);
    let two = set(&mut s, d, b);
    assert_ne!(one, two);
    assert_eq!(s.project().sounds.len(), 1);
    assert_eq!(s.reads(), 0);
    drop(other);
    let path = save.0.join("Two.song");
    s.act(Command::SaveAs(path.clone()));
    read(&mut s);
    assert_eq!(s.problem(), None);
    s.close();
    drop(s);
    drop(original);
    let (s, _) = open(&path);
    assert_eq!(s.missing(), []);
    assert_eq!(s.project().samples().count(), 2);
}

#[test]
fn closing_a_window_cancels_the_prepared_edit_too() {
    let folder = Folder::new("sample-leave");
    folder.noise("Kit.wav", 1, 1024);
    let (mut s, _) = studio(Project::default());
    let file = choose(&mut s, &folder, "Kit");
    let (id, sample) = chosen(&mut s, file, None);
    s.act(apply(id, sample));
    assert!(s.applying_sample());
    s.close();
    s.look();
    assert!(s.sample_draft().is_none());
    assert!(!s.applying_sample());
    assert_eq!(s.take_sampled(), None);
    assert_eq!(s.project().samples().count(), 0);
}
