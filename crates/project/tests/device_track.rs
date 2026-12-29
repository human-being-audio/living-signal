//! Starting a track must not move a device or pin a running instance.
use project::{Device, Edit, Format, Project};

#[test]
fn a_new_launcher_track_keeps_its_own_instrument_and_reuses_the_scene() {
    let mut song = Project::default();
    let edit = Edit::DeviceTrack {
        name: " New\nVoice\u{0}   ".into(),
        device: Box::new(Device::plugin(Format::Vst3, "test.Voice", "Voice", true)),
        control: None,
        launcher: true,
    };
    song.try_apply(&edit).unwrap();
    assert_eq!(song.tracks[0].name, "New Voice");
    let id = song.tracks[0].devices[0].id;
    song.try_apply(&Edit::NewClip { track: 0, row: 0 }).unwrap();
    let first = song.tracks[0].clone();
    let scene = song.scenes[0].clone();
    song.try_apply(&edit).unwrap();
    assert_eq!(song.tracks.len(), 2);
    assert_eq!(song.tracks[0], first);
    assert_ne!(song.tracks[1].devices[0].id, id);
    assert_eq!(song.scenes.len(), 1);
    assert_eq!(song.scenes[0], scene);
    assert_eq!(song.plug_in(&mut 1), []);
    assert_eq!(song.plugins().len(), 2);
    assert_ne!(song.plugins()[0].number, song.plugins()[1].number);
    let mut read = Project::from_text(&song.to_text()).unwrap();
    read.plug_in(&mut 1);
    assert_eq!(read.plugins()[1].format, Format::Vst3);
    assert!(read.tracks[1].devices[0].is_instrument());
}

#[test]
fn an_audio_effect_track_has_no_instrument_and_owns_its_control() {
    let mut song = Project::default();
    song.try_apply(&Edit::DeviceTrack {
        name: "  ".into(),
        device: Box::new(Device::new("drive", project::Settings::new())),
        control: Some("Oversampling".into()),
        launcher: false,
    })
    .unwrap();
    assert!(song.scenes.is_empty());
    let track = &song.tracks[0];
    assert_eq!(track.name, "Track 1");
    assert_eq!(track.devices.len(), 1);
    assert_eq!(track.devices[0].kind, "drive");
    assert_eq!(song.controls[0].turns.part, track.devices[0].id);
}
