//! Use only the test plugin in the private folder.

use project::{Id, Layer, RackPreset, racks::EFFECT};
use studio::{Heard, RackFile, RackResult};

use super::*;

fn group(effect: Device) -> (Project, Id) {
    let layer = Layer::new("One");
    let rack = Device::rack(EFFECT, vec![layer.clone()]);
    let id = rack.id;
    (song(vec![rack, effect.inside(&layer)]), id)
}

fn wait_for(s: &mut Studio, room: &Rehearsal, slots: &[usize]) {
    until("the plugins are running", || {
        wait(s, room);
        slots
            .iter()
            .all(|&slot| s.condition(0, slot) == Some(Condition::Running))
    });
}

fn run(s: &mut Studio, action: RackFile) -> Option<RackResult> {
    s.act(Command::RackFile(action));
    until("the file is ready", || {
        s.look();
        s.rack_file().is_none()
    });
    s.take_rack_result()
}

fn variants(set: &[(usize, f32)]) -> impl IntoIterator<Item = Device> {
    [
        plugin(set),
        #[cfg(target_os = "macos")]
        vst3(set),
    ]
}

#[test]
fn two_independent_copies_match_two_effects_down_to_the_last_exported_sample() {
    let folder = Folder::new("rack-recall").with_plugin();
    let library = folder.library();
    let path = folder.0.join("Effect.rack");
    let mut plain = studio_with(song(vec![]), &library).0;
    let dry = export(&mut plain, &folder.0, None);
    for effect in variants(&[(GAIN, 0.5), (LATENCY, 700.)]) {
        let expected = song(vec![effect.clone(), effect.clone()]);
        let mut direct = studio_with(expected, &library).0;
        let twice = export(&mut direct, &folder.0, None);
        assert!(twice != dry);
        let (p, rack) = group(effect);
        let (mut original, room) = studio_with(p, &library);
        wait_for(&mut original, &room, &[2]);
        let once = export(&mut original, &folder.0, None);
        assert!(once != twice && once != dry);
        let saved = run(
            &mut original,
            RackFile::Save {
                rack,
                path: path.clone(),
            },
        );
        assert!(
            matches!(saved, Some(RackResult::Saved { .. })),
            "{:?}",
            original.problem()
        );
        let (mut s, room) = studio_with(song(vec![]), &library);
        let on = Some(s.project().tracks[0].id);
        let mut ids = vec![rack];
        for expected in [&once, &twice] {
            let action = RackFile::Load {
                on,
                path: path.clone(),
            };
            let Some(RackResult::Loaded { rack, .. }) = run(&mut s, action) else {
                panic!("not loaded: {:?}", s.problem())
            };
            assert!(!ids.contains(&rack));
            ids.push(rack);
            wait_for(&mut s, &room, &[2, 4][..ids.len() - 1]);
            assert!(export(&mut s, &folder.0, None) == *expected);
        }
        assert_ne!(s.project().plugged(0, 2), s.project().plugged(0, 4));
        s.act(Command::Undo);
        assert!(export(&mut s, &folder.0, None) == once);
        s.act(Command::Redo);
        wait_for(&mut s, &room, &[2, 4]);
        assert!(export(&mut s, &folder.0, None) == twice);
        let project = folder.0.join("Bass.song");
        s.act(Command::SaveAs(project.clone()));
        let mut opened = studio_with(open(&project).unwrap().project, &library).0;
        assert!(export(&mut opened, &folder.0, None) == twice);
    }
}

#[test]
fn an_unanswered_snapshot_does_not_replace_an_earlier_preset() {
    let folder = Folder::new("rack-refused").with_plugin();
    let library = folder.library();
    let path = folder.0.join("Effect.rack");
    let (p, good) = group(plugin(&[]));
    let (file, _) = p
        .rack_preset(good, &std::collections::HashMap::new())
        .unwrap();
    file.save(&path).unwrap();
    for effect in variants(&[(MODE, 0.5), (GAIN, 2.)]) {
        let (p, rack) = group(effect);
        let (mut s, room) = studio_with(p, &library);
        wait_for(&mut s, &room, &[2]);
        assert_eq!(
            run(
                &mut s,
                RackFile::Save {
                    rack,
                    path: path.clone()
                }
            ),
            None
        );
        assert!(
            s.problems()
                .any(|msg| msg.contains("Exact did not return its settings"))
        );
        assert_eq!(RackPreset::open(&path).unwrap(), file);
        assert_eq!(s.condition(0, 2), Some(Condition::Running));
    }
}

#[test]
fn a_targeted_snapshot_only_asks_the_rack_and_leaves_pending_changes_for_the_song() {
    let folder = Folder::new("rack-target").with_plugin();
    let mut host = Plugins::new(folder.library());
    let memory = Memory::of(&state(&[(GAIN, 0.25)]));
    let slot = |number| Wanted {
        number,
        format: Format::Clap,
        id: ID.into(),
        rate: 48_000,
        memory: Some(memory.clone()),
        patch: project::Patch::default(),
    };
    host.run(vec![slot(1), slot(3)]);
    until("both running", || {
        [1, 3]
            .iter()
            .all(|&n| host.condition(n) == Condition::Running)
    });
    let _initial = host.news();
    let told = |item: &Heard| matches!(item, Heard::Remembers(_, _));
    let expected = (vec![(3, memory.clone())], vec![]);
    assert_eq!(host.snapshot_of(&[3], LONG), expected);
    assert!(!host.news().iter().any(told));
    assert_eq!(host.before_rewiring(&[3], LONG), expected);
    assert!(host.news().iter().any(told));
}

#[cfg(target_os = "macos")]
#[test]
fn a_stateless_component_can_still_have_controller_settings() {
    let folder = Folder::new("rack-forgetful").with_plugin();
    worker_that(FORGETFUL, &folder.0.join("plugin-worker"));
    let effect = Device::plugin(Format::Vst3, VST3_ID, "Exact", false);
    let (p, rack) = group(effect);
    let (mut s, room) = studio_with(p, &folder.library());
    wait_for(&mut s, &room, &[2]);
    let path = folder.0.join("No state.rack");
    let result = run(
        &mut s,
        RackFile::Save {
            rack,
            path: path.clone(),
        },
    );
    assert!(
        matches!(result, Some(RackResult::Saved { .. })),
        "{:?}",
        s.problem()
    );
    assert_eq!(s.problem(), None);
    let preset = RackPreset::open(&path).unwrap();
    // The component has never had state. Its controller still has four bytes.
    assert_eq!(
        preset.devices()[1].settings["state"],
        encoded(b"\0\0\0\0ctrl")
    );
}
#[test]
fn closing_a_test_library_waits_for_the_last_catalog_write() {
    let folder = Folder::new("catalog-close").with_plugin();
    let path = folder.0.clone();
    let library = folder.library();
    drop(folder);
    assert!(!library.is_looking());
    assert!(!path.exists());
}
