//! Go through discovery, the live rack, an independent render rack
//! and the real worker. Only the test plugin is in this folder.

use project::{Edit, Format, Memory, Patch, Port, PortEdit, Project, Track};
use rack::Plugins;
use std::{fs, path::Path, sync::Arc};
use studio::{Command, Condition, Rack, Wanted};

use crate::{
    Folder, LONG,
    common::{GAIN, ID, state, worker_that},
    export, plugin, settled, song, studio_with, until, until_it_is,
};

fn folder(name: &str, mode: &str) -> Folder {
    let folder = Folder::new(name).with_plugin();
    worker_that(
        &format!("export EXACT_ROUTES={mode}"),
        &folder.0.join("plugin-worker"),
    );
    folder
}

fn patch(format: Format) -> Patch {
    let vst = format == Format::Vst3;
    let mono = Port {
        number: if vst { 3 } else { 10 },
        name: "Mono".into(),
        channels: 1,
        auxiliary: true,
    };
    let stereo = Port {
        number: if vst { 1 } else { 30 },
        name: "Stereo".into(),
        channels: 2,
        auxiliary: true,
    };
    let mut ports = vec![mono, stereo];
    ports.sort_by_key(|p| p.number);
    Patch {
        inputs: ports.clone(),
        outputs: ports,
    }
}

fn wired(format: Format) -> Project {
    let device = match format {
        Format::Clap => plugin(&[]),
        #[cfg(target_os = "macos")]
        Format::Vst3 => crate::vst3(&[]),
        #[cfg(not(target_os = "macos"))]
        Format::Vst3 => project::Device::plugin(format, "vst3", "VST3", false),
    };
    let id = device.id;
    let mut project = song(vec![device]);
    let mut key = song(vec![]).tracks[0].clone();
    key.name = "Key".into();
    key.mix.pan = 0.5;
    let from = key.id;
    project.tracks.push(key);
    for port in patch(format).inputs {
        let track = Track {
            name: port.name.clone(),
            ..Track::default()
        };
        let receiver = track.id;
        project.tracks.push(track);
        project
            .connect(&PortEdit::Listen {
                device: id,
                input: port.clone(),
                source: Some((from, port.channels == 2)),
            })
            .expect("key");
        project
            .connect(&PortEdit::Receive {
                track: receiver,
                device: id,
                output: port,
                on: true,
            })
            .expect("output");
    }
    project
}

fn audio(file: &Path) -> Vec<[f32; 2]> {
    let bytes = fs::read(file).expect("a file");
    let data = bytes
        .windows(4)
        .position(|w| w == b"data")
        .expect("samples");
    bytes[data + 8..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|&[a, b, c, d, e, f, g, h]| {
            [
                f32::from_le_bytes([a, b, c, d]),
                f32::from_le_bytes([e, f, g, h]),
            ]
        })
        .collect()
}

#[test]
fn every_stem_comes_from_the_saved_plugin_port() {
    let folder = folder("four-buses", "pairs");
    let library = folder.library();
    settled(&library);
    let mut dry = studio_with(song(vec![]), &library).0;
    let reference = crate::left(&export(&mut dry, &folder.0, None));
    assert!(reference.len() >= 96_000 && reference.iter().any(|&s| s.abs() > 0.01));
    for format in [
        Format::Clap,
        #[cfg(target_os = "macos")]
        Format::Vst3,
    ] {
        let saved = wired(format).to_text();
        let project = Project::from_text(&saved).unwrap();
        let (mut studio, room) = studio_with(project, &library);
        // The worker reports Running before the studio rebuilds the graph.
        until("the graph has the running plugin", || {
            crate::wait(&mut studio, &room);
            studio.condition(0, 1) == Some(Condition::Running) && studio.missing().is_empty()
        });
        assert_eq!(studio.audio_ports(0, 1).unwrap().extra(), [2, 2]);
        assert_eq!(studio.missing(), []);
        let _mix = export(&mut studio, &folder.0, None);
        let files = studio.exported().unwrap();
        let main = audio(&files.join("1 Bass.wav"));
        let key = audio(&files.join("2 Key.wav"));
        let mono = if format == Format::Vst3 {
            "4 Mono.wav"
        } else {
            "3 Mono.wav"
        };
        let stereo = if format == Format::Vst3 {
            "3 Stereo.wav"
        } else {
            "4 Stereo.wav"
        };
        let mono = audio(&files.join(mono));
        let stereo = audio(&files.join(stereo));
        for (i, &a) in reference.iter().take(96_000).enumerate() {
            assert_eq!(key[i], [a / 2.0, a], "{format:?} key {i}");
            assert_eq!(
                main[i],
                [a + a / 4.0 + a / 4.0, a + a / 2.0 + a / 4.0],
                "{format:?} main {i}"
            );
            assert_eq!(mono[i], [a / 2.0 - a / 4.0; 2], "{format:?} mono {i}");
            assert_eq!(stereo[i], [a - a / 4.0; 2], "{format:?} stereo {i}");
        }
        let device = studio.project().tracks[0].devices[1].id;
        let source = studio.project().tracks[1].id;
        let input = patch(format)
            .inputs
            .into_iter()
            .find(|p| p.channels == 2)
            .unwrap();
        studio.act(Command::Edit(Edit::Connect(PortEdit::Listen {
            device,
            input,
            source: Some((source, false)),
        })));
        assert_eq!(studio.condition(0, 1), Some(Condition::Running));
        let _mix = export(&mut studio, &folder.0, None);
        let main = audio(&studio.exported().unwrap().join("1 Bass.wav"));
        for (i, &a) in reference.iter().take(96_000).enumerate() {
            assert_eq!(
                main[i],
                [a + a / 2.0 + a / 4.0; 2],
                "{format:?} before volume {i}"
            );
        }
    }
}

#[test]
fn reassigning_a_port_retires_the_previous_worker_even_across_undo() {
    let folder = folder("new-panel", "pairs");
    let mut rack = Plugins::new(folder.library());
    let mut want = Wanted {
        number: 9,
        format: Format::Clap,
        id: ID.into(),
        rate: 48_000,
        memory: Some(Memory::of(&state(&[(GAIN, 0.75)]))),
        patch: patch(Format::Clap),
    };
    let mut use_this = |wanted: &Wanted| {
        rack.run(vec![wanted.clone()]);
        until("a running processor", || {
            rack.condition(9) == Condition::Running
        });
        rack.find(9).expect("it is there")
    };
    let original = use_this(&want);
    assert_eq!(original.ports().extra(), [2, 2]);
    want.patch.inputs[0].name = "New title".into();
    let same = use_this(&want);
    assert!(Arc::ptr_eq(&original, &same));
    want.patch = Patch::default();
    let plain = use_this(&want);
    assert_eq!(plain.ports().extra(), [0, 0]);
    assert!(!Arc::ptr_eq(&original, &plain));
    want.patch = patch(Format::Clap);
    want.memory = Some(Memory::of(&state(&[(GAIN, 0.5)])));
    let back = use_this(&want);
    assert_eq!(back.ports().extra(), [2, 2]);
    assert!(!Arc::ptr_eq(&original, &back));
    let (snapshot, silent) = rack.before_rewiring(&[9], LONG);
    assert_eq!(silent, Vec::<u64>::new());
    assert_eq!(snapshot, [(9, want.memory.unwrap())]);
    let old = [Arc::downgrade(&original), Arc::downgrade(&plain)];
    drop((original, same, plain));
    let mut events = vec![];
    until("only the newest instance", || {
        events.extend(rack.news());
        old.iter().all(|o| o.upgrade().is_none())
    });
    assert!(
        events
            .iter()
            .any(|e| matches!(e, studio::Heard::Remembers(9, _)))
    );
    for event in events {
        if let studio::Heard::Remembers(_, memory) = event {
            assert_eq!(memory, snapshot[0].1);
        }
    }
}

#[test]
fn a_changed_output_is_named_and_stays_silent_in_the_export() {
    let folder = folder("changed-output", "pairs");
    let library = folder.library();
    settled(&library);
    let mut project = wired(Format::Clap);
    let mut port = patch(Format::Clap).outputs[1].clone();
    port.channels = 1;
    project
        .connect(&PortEdit::Receive {
            device: project.tracks[0].devices[1].id,
            track: project.tracks[3].id,
            output: port,
            on: true,
        })
        .unwrap();
    let (mut studio, room) = studio_with(project, &library);
    until("a visible mismatch", || {
        crate::wait(&mut studio, &room);
        studio.problem().is_some()
    });
    assert_eq!(studio.missing(), [(0, 1)]);
    assert_eq!(
        studio.problem(),
        Some("Missing Mono input of Exact on Bass and 3 more connections")
    );
    assert_eq!(studio.audio_ports(0, 1).unwrap().extra(), [2, 1]);
    studio.act(Command::Export(folder.0.clone()));
    until("the incomplete export", || {
        studio.look();
        studio.exporting().is_none()
    });
    let warning = "Exported without Mono input of Exact on Bass, Stereo input of Exact on Bass, Mono output to Mono, Stereo output to Stereo, Exact";
    assert!(
        studio.problems().any(|p| p == warning),
        "{:?}",
        studio.problems().collect::<Vec<_>>()
    );
    let files = studio.exported().unwrap();
    let heard = audio(&files.join("1 Bass.wav"));
    assert!(heard.iter().any(|frame| frame[0] != 0.0));
    for stem in ["3 Mono.wav", "4 Stereo.wav"] {
        let silent = audio(&files.join(stem));
        assert!(
            silent.len() >= 96_000 && silent.iter().all(|frame| frame.map(f32::to_bits) == [0; 2])
        );
    }
    studio.act(Command::Edit(Edit::Connect(PortEdit::Receive {
        track: studio.project().tracks[3].id,
        device: studio.project().tracks[0].devices[1].id,
        output: patch(Format::Clap).outputs[1].clone(),
        on: true,
    })));
    until("reconnected", || {
        crate::wait(&mut studio, &room);
        studio
            .audio_ports(0, 1)
            .is_some_and(|p| p.extra() == [2, 2])
            && studio.missing().is_empty()
    });
    assert!(!studio.problems().any(|p| p.starts_with("Missing Mono")));
}

#[test]
fn a_plugin_that_refuses_to_save_keeps_its_running_ports() {
    let folder = folder("refused-connection", "pairs");
    let library = folder.library();
    settled(&library);
    let mut project = song(vec![plugin(&[(crate::MODE, 0.5)])]);
    project.tracks.push(Track::default());
    let device = project.tracks[0].devices[1].id;
    let source = project.tracks[1].id;
    let (mut studio, room) = studio_with(project, &library);
    until_it_is(&mut studio, &room, &Condition::Running);
    let before = studio.undo_step();
    let input = patch(Format::Clap).inputs[0].clone();
    studio.act(Command::Edit(Edit::Connect(PortEdit::Listen {
        device,
        input,
        source: Some((source, false)),
    })));
    assert_eq!(studio.undo_step(), before);
    assert_eq!(
        studio.problem(),
        Some("Exact did not return its settings. The connections are unchanged.")
    );
    assert_eq!(studio.audio_ports(0, 1).unwrap().extra(), [0, 0]);
    assert_eq!(studio.condition(0, 1), Some(Condition::Running));
}

/// The live path has a real callback deadline, even in a rehearsal.
/// Look for a whole correct block in each of the four notes. A
/// missed block cannot pass as a match for a quiet spot.
#[test]
fn a_live_worker_returns_the_same_connected_pairs_as_the_render_rack() {
    let folder = folder("live-ports", "pairs");
    let library = folder.library();
    settled(&library);
    for format in [
        Format::Clap,
        #[cfg(target_os = "macos")]
        Format::Vst3,
    ] {
        let (mut studio, room) = studio_with(wired(format), &library);
        until_it_is(&mut studio, &room, &Condition::Running);
        let _mix = export(&mut studio, &folder.0, None);
        let rendered = audio(&studio.exported().unwrap().join("Mix.wav"));
        drop(room.heard());
        studio.act(Command::Play);
        for _ in 0..240 {
            crate::wait(&mut studio, &room);
        }
        let live = room.heard();
        assert!(live.len() >= 96_000);
        // Find the playback start independently. Both traces must
        // agree on that offset on each note.
        let blocks = live.as_chunks::<480>().0.iter();
        let mut matched = std::collections::BTreeMap::new();
        for (n, block) in blocks.take(216).enumerate() {
            if !block.iter().flatten().any(|s| s.abs() > 0.02) {
                continue;
            }
            let low = (n * 480).saturating_sub(8_000);
            let high = (n * 480 + 480).min(96_000);
            if let Some(i) = rendered[low..high]
                .windows(480)
                .position(|frames| frames == block)
            {
                let start = low + i;
                matched.entry(n * 480 - start).or_insert([false; 4])[start / 24_000] = true;
            }
        }
        assert!(
            matched.values().any(|&notes| notes == [true; 4]),
            "{format:?} {matched:?} {:?}",
            studio.problem()
        );
    }
}

#[test]
fn changing_one_plugin_does_not_snapshot_its_neighbours() {
    let folder = folder("targeted-ports", "pairs");
    let mut rack = Plugins::new(folder.library());
    let saved = Memory::of(&state(&[(GAIN, 0.25)]));
    let plugin = |number| Wanted {
        number,
        format: Format::Clap,
        id: ID.into(),
        rate: 48_000,
        memory: Some(saved.clone()),
        patch: patch(Format::Clap),
    };
    rack.run(vec![plugin(4), plugin(7)]);
    until("both running", || {
        [4, 7]
            .iter()
            .all(|&n| rack.condition(n) == Condition::Running)
    });
    let _before = rack.news();
    let (snapshots, silent) = rack.before_rewiring(&[7], LONG);
    assert_eq!(snapshots, [(7, saved)]);
    assert_eq!(silent, Vec::<u64>::new());
    assert!(
        !rack
            .news()
            .iter()
            .any(|n| matches!(n, studio::Heard::Remembers(4, _)))
    );
}
