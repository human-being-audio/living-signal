use std::{fs, path::Path, sync::Arc};

use headless::sampler::Request;
use project::{Device, Id, Project, Reading, Sound, Track};

use super::{super::Catalog, SampleDraft, Target};
use crate::{Rehearsal, Studio};

#[test]
fn a_take_that_needs_the_room_can_still_refuse_after_a_sample_is_prepared() {
    let old = Sound::new(
        Path::new("Bass.wav"),
        "ab".repeat(32),
        (48_000, 1_048_576, 2),
    );
    let track = || Track {
        devices: vec![Device::sampler(Reading::new(old.id, 0))],
        ..Track::default()
    };
    let held = Project {
        sounds: vec![old.clone()].into(),
        tracks: (0..8).map(|_| track()).collect(),
        ..Project::default()
    };
    held.check_samples().unwrap();

    let mut s = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    s.take_base = Some(Arc::new(held.clone()));
    let folder = std::env::temp_dir().join(format!("sample-on-hold-{}", Id::new()));
    fs::create_dir(&folder).unwrap();
    let path = folder.join("Other.wav");
    let bytes = sound::write(48_000, &[[0.5, -0.25]; 100]);
    fs::write(&path, &bytes).unwrap();
    let file = Sound::new(&path, sound::hash(&bytes), (48_000, 100, 2));
    let catalog = Catalog::scan(&folder, || false).unwrap();
    let choice = catalog.matching("other").next().unwrap().choice;
    let pick = catalog.pick(choice).unwrap();
    let incoming = s
        .library
        .sample_import(&file, pick.clone())
        .check(&file, 48_000)
        .unwrap();
    let selection = project::Sample::whole(&file);
    let original = incoming.view().clone();
    let request = Request::for_sample(&original, &file, selection).unwrap();
    let prepared = request.prepare().unwrap();
    s.finder.editor.draft = Some(SampleDraft {
        id: Id::new(),
        file: file.clone(),
        original,
        selection,
        target: Target::for_song(s.project(), None).unwrap(),
        pick: Some((pick, project::Checked::default())),
    });
    let why = s
        .finish_sample(selection, Some(incoming), prepared)
        .unwrap_err();
    assert!(why.contains("Capture the take first"), "{why}");
    assert!(s.library.origins().is_empty());
    assert!(s.library.reading_for(&file, true).is_none());
    assert!(s.library.sample(&request).is_none());
    assert_eq!(s.take_base.as_deref(), Some(&held));
    assert!(s.project().tracks.is_empty());
    assert!(s.sample_draft().is_some());
    assert_eq!(s.undo_step(), None);
    fs::remove_dir_all(folder).unwrap();
}
