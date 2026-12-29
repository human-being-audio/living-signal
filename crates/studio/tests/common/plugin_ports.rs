//! A route and its Undo use the current state of the affected plugin.
//! Other plugins never get to veto the change.

use super::*;
use project::{Patch, Port, PortEdit, Track};

fn bus() -> Port {
    Port {
        number: 12,
        name: "Detector".into(),
        channels: 1,
        auxiliary: true,
    }
}

fn key(song: &Project, track: usize) -> Command {
    let input = bus();
    Command::Edit(Edit::Connect(PortEdit::Listen {
        device: song.tracks[1].devices[1].id,
        input,
        source: Some((song.tracks[track].id, false)),
    }))
}

#[test]
fn assigning_a_port_and_undoing_it_keep_the_latest_preset() {
    let mut project = bass();
    project.tracks.push(Track::default());
    let (mut studio, _, rack) = studio(project);
    studio.act(add(half()));
    studio.act(add(half()));
    let numbers = rack.wanted();
    let number = numbers[0];
    rack.start(number, 0);
    rack.start(numbers[1], 0);
    let first = Memory::of(&[1, 2, 3]);
    rack.inside().remembers.insert(number, first.clone());
    rack.inside().silent.push(numbers[1]);
    studio.act(key(studio.project(), 0));
    let patch = Patch {
        inputs: vec![bus()],
        outputs: vec![],
    };
    assert_eq!(studio.undo_name(), Some("Plugin sidechain"));
    assert_eq!(rack.inside().wanted[0].patch, patch);
    assert_eq!(rack.inside().wanted[0].memory, Some(first));
    assert_eq!(rack.wanted(), numbers);
    let next = Memory::of(&[7, 8, 9]);
    rack.inside().remembers.insert(number, next.clone());
    studio.act(Command::Undo);
    assert_eq!(rack.inside().wanted[0].patch, Patch::default());
    assert_eq!(rack.inside().wanted[0].memory, Some(next.clone()));
    studio.act(Command::Redo);
    assert_eq!(rack.inside().wanted[0].patch, patch);
    assert_eq!(rack.inside().wanted[0].memory, Some(next));
    assert_eq!(rack.wanted(), numbers);
    // A change of source should not ask the plugin to restart.
    rack.inside().silent.push(number);
    studio.act(key(studio.project(), 2));
    let source = studio.project().tracks[1].devices[1]
        .inputs
        .routes()
        .next()
        .unwrap();
    assert_eq!(source.part, studio.project().tracks[2].id);
    assert_eq!(rack.inside().wanted[0].patch, patch);
}

#[test]
fn a_refused_preset_leaves_the_assignment_and_undo_intact() {
    let (mut studio, _, rack) = studio(bass());
    studio.act(add(half()));
    let number = rack.wanted()[0];
    rack.start(number, 0);
    rack.inside().silent.push(number);
    let old = studio.project().clone();
    let undo = studio.undo_step();
    studio.act(key(&old, 0));
    assert_eq!(studio.project(), &old);
    assert_eq!(studio.undo_step(), undo);
    assert_eq!(
        studio.problem(),
        Some("Half did not return its settings. The connections are unchanged.")
    );
    rack.inside().silent.clear();
    rack.inside().remembers.insert(number, Memory::of(&[1]));
    studio.act(key(&old, 0));
    assert_ne!(studio.undo_step(), undo);
    assert_eq!(
        studio.problem(),
        Some("Missing Detector input of Half on Bass")
    );
    rack.inside().silent.push(number);
    let before = studio.undo_step();
    studio.act(Command::Undo);
    assert_eq!(studio.undo_step(), before);
    assert_eq!(studio.redo_step(), None);
    rack.inside().silent.clear();
    studio.act(Command::Undo);
    assert_eq!(studio.undo_step(), undo);
    assert_eq!(studio.problem(), None);
}

#[test]
fn an_output_assignment_is_one_edit_even_if_the_worker_changes_its_mind() {
    let mut song = bass();
    song.tracks.push(Track::default());
    let (mut studio, _, rack) = studio(song);
    studio.act(add(half()));
    let number = rack.wanted()[0];
    rack.start(number, 0);
    let song = studio.project();
    let track = song.tracks[2].id;
    let device = song.tracks[1].devices[1].id;
    let change = Command::Edit(Edit::Connect(PortEdit::Receive {
        device,
        track,
        output: bus(),
        on: true,
    }));
    let before = studio.undo_step();
    // Running when selected, gone before the rack actually asked.
    studio.act(change.clone());
    assert_eq!(studio.undo_step(), before);
    assert_eq!(
        studio.problem(),
        Some("Half did not return its settings. The connections are unchanged.")
    );
    rack.inside().remembers.insert(number, Memory::of(&[9]));
    studio.act(change.clone());
    let on = studio.undo_step();
    assert_ne!(on, before);
    assert_eq!(rack.inside().wanted[0].patch.outputs, [bus()]);
    assert_eq!(studio.undo_name(), Some("Plugin output"));
    studio.act(change);
    assert_eq!(studio.undo_step(), on);
    studio.act(Command::Undo);
    assert_eq!(studio.undo_step(), before);
    assert_eq!(rack.inside().wanted[0].patch, Patch::default());
    studio.act(Command::Redo);
    assert_eq!(studio.undo_step(), on);
    assert_eq!(rack.inside().wanted[0].patch.outputs, [bus()]);
}

#[test]
fn refusing_feedback_reports_the_reason_without_observing_or_replacing_the_worker() {
    let (mut studio, _, rack) = studio(bass());
    studio.act(add(half()));
    rack.start(rack.wanted()[0], 0);
    let step = studio.undo_step();
    studio.act(key(studio.project(), 1));
    assert_eq!(studio.undo_step(), step);
    assert_eq!(
        studio.problem(),
        Some("The audio would go round in a circle")
    );
    assert_eq!(rack.inside().wanted[0].patch, Patch::default());
}

#[test]
fn a_rack_returns_only_the_requested_presets_and_refusals() {
    let mut rack = Pretend::default();
    let memory = Memory::of(&[7]);
    rack.inside()
        .remembers
        .extend([(1, memory.clone()), (2, Memory::of(&[8]))]);
    rack.inside().silent = vec![3, 4];
    let (saved, silent) = rack.before_rewiring(&[1, 3], Duration::ZERO);
    assert_eq!(saved, [(1, memory)]);
    assert_eq!(silent, [3]);
}
