//! Repeated captures and recovery share the same input without ever
//! writing over what undo, save or a previous recovery still needs.

use super::*;

#[test]
fn a_second_capture_leaves_the_first_playable_after_undo_and_save() {
    let folder = Folder::new("capture-twice");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    wait(&mut studio, &room, 7 * BEAT);
    capture(&mut studio, &room);
    let (_, _, from, first) = vocals(&studio);
    let original = folder.files("vault", "wav").pop().unwrap();
    let bytes = fs::read(&original).unwrap();
    assert_eq!(wrong(&read(&original), from, 0..6 * BEAT), RIGHT);

    wait(&mut studio, &room, 8 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    capture(&mut studio, &room);
    assert!(
        fs::read(&original).is_ok_and(|now| now == bytes),
        "the first WAV changed"
    );
    assert_eq!(folder.files("vault", "wav").len(), 2);
    studio.act(Command::Undo);
    assert_eq!(vocals(&studio).3, first);
    let saved = folder.at("First.song");
    studio.act(Command::SaveAs(saved.clone()));
    until(&mut studio, |studio| {
        !studio.is_unsaved() || studio.problem().is_some()
    });
    assert_eq!(studio.problem(), None);
    let path = folder.at("Sounds").join(&first.file);
    assert!(fs::read(path).is_ok_and(|saved| saved == bytes));
    studio.close();

    let mut opened = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    opened.act(Command::Open(saved));
    until(&mut opened, |studio| studio.reads() == 0);
    assert_eq!(opened.problem(), None);
    assert_eq!(vocals(&opened).3.hash, first.hash);
}

#[test]
fn recovery_keeps_the_previous_tape_until_the_captured_song_is_published() {
    let folder = Folder::new("failed-publication");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    wait(&mut studio, &room, 7 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(studio.settle());
    let tape = folder.files("vault", "tape").pop().unwrap();
    let moments = tape.with_extension("tape.moments");
    let journal = folder.files("vault", "kept").pop().unwrap();
    let backup = folder.at("previous.kept");
    fs::rename(&journal, &backup).unwrap();
    // A directory cannot be replaced by the new snapshot.
    fs::create_dir(&journal).unwrap();
    studio.act(Command::Capture);
    until(&mut studio, |studio| !studio.is_capturing());
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 1);
    assert!(!studio.settle());
    assert!(
        tape.is_file() && moments.is_file(),
        "the old take must still play"
    );

    fs::remove_dir(&journal).unwrap();
    fs::rename(&backup, &journal).unwrap();
    assert!(studio.settle());
    // Closing the song ends the need for it, but only once that is written down.
    fs::rename(&journal, &backup).unwrap();
    fs::create_dir(&journal).unwrap();
    let expected = vocals(&studio).3;
    studio.close();
    drop(studio);
    assert!(tape.is_file() && moments.is_file());
    fs::remove_dir(&journal).unwrap();
    fs::rename(&backup, &journal).unwrap();
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let lost = vault.lost().pop().unwrap();
    let previous = lost.read().unwrap();
    assert!(previous.take.is_none());
    let [captured] = &previous.takes[..] else {
        panic!("one that Undo can want");
    };
    assert!(captured.path.is_file());
    let part = captured.label.captured.as_ref().unwrap();
    assert!(part.recordings.iter().eq([&expected.id]));
    assert_eq!(
        previous.project.sound(expected.id).unwrap().hash,
        expected.hash
    );
    assert!(previous.sounds[&expected.hash].is_file());
    assert!(previous.tapes.values().eq([&tape]));
    // The next start gets that far.
    let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    studio.resume(lost, vault);
    assert_eq!(studio.takes().list, []);
    studio.close();
    assert!(!tape.exists() && !moments.exists());
}

#[test]
fn missing_tape_stays_in_a_recovered_take_until_it_can_be_captured() {
    let folder = Folder::new("missing-tape");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    wait(&mut studio, &room, 7 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(studio.settle());
    drop(studio);
    let tape = folder.files("vault", "tape").pop().unwrap();
    let elsewhere = folder.at("back-up");
    fs::rename(&tape, &elsewhere).unwrap();
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let lost = vault.lost().pop().unwrap();
    let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    studio.resume(lost, vault);
    assert!(studio.can_capture());
    studio.act(Command::Capture);
    until(&mut studio, |studio| !studio.is_capturing());
    assert!(studio.can_capture());
    assert!(
        studio
            .problem()
            .is_some_and(|words| words.contains("can't be captured"))
    );
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
    fs::rename(&elsewhere, &tape).unwrap();
    studio.act(Command::Capture);
    until(&mut studio, |studio| !studio.is_capturing());
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 1);
}

#[test]
fn closing_after_undo_does_not_break_an_older_copy_if_recovery_fails() {
    let folder = Folder::new("failed-cleanup");
    let (mut studio, room) = singing(&folder);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    listen(&mut studio, VOCALS);
    studio.act(Command::Play);
    wait(&mut studio, &room, 7 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    capture(&mut studio, &room);
    assert!(studio.settle());
    let wav = folder.files("vault", "wav").pop().unwrap();
    let journal = folder.files("vault", "kept").pop().unwrap();
    let backup = folder.at("previous.kept");
    fs::rename(&journal, &backup).unwrap();
    fs::create_dir(&journal).unwrap();
    studio.act(Command::Undo);
    studio.close();
    assert!(wav.is_file(), "the previous copy still needs the recording");
}

#[test]
fn a_recovery_path_does_not_give_permission_to_remove_other_files() {
    let folder = Folder::new("foreign-file");
    let (source, _) = singing(&folder);
    let mut studio = silent(Rehearsal::default());
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let elsewhere = folder.at("My song.wav");
    fs::write(&elsewhere, b"original").unwrap();
    let project = source.project().clone();
    let path = folder.at("vault").join("..").join("My song.wav");
    studio
        .recover(project::Unsaved {
            path: None,
            revision: None,
            project,
            before: None,
            take: None,
            taken: None,
            takes: vec![],
            sounds: [("unrelated".into(), path.clone())].into(),
            tapes: [(12, path)].into(),
        })
        .expect("fresh studio");
    studio.keep_in(vault);
    studio.close();
    assert_eq!(fs::read(elsewhere).unwrap(), b"original");
}
