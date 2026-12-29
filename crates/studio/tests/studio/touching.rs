//! Pads, knobs and keys.

mod faders;

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use project::{Does, Edit};
use studio::{Command, Midi, Rehearsal, Studio};
use touch::Velocity;

use crate::{
    common::{jam, q},
    peak, studio, wait,
};

fn pad(key: u8) -> Midi {
    Midi::NoteOn {
        channel: 9,
        key,
        velocity: Velocity::from_7_bits(100),
    }
}

fn knob(value: u8) -> Midi {
    Midi::Control {
        channel: 0,
        number: 20,
        value,
    }
}

/// Tell the studio what a pad or knob does, by touching it.
pub(crate) fn map(studio: &mut Studio, does: Does, touch: Midi) {
    studio.act(Command::Learn(Some(does)));
    studio.controller().say(touch);
    studio.look();
}

#[test]
fn a_pad_learns_what_it_does_and_then_does_it() {
    let (mut studio, room) = studio();
    let pads = studio.controller();
    studio.act(Command::Learn(Some(Does::LaunchScene(0))));
    assert_eq!(studio.learning(), Some(Does::LaunchScene(0)));
    pads.say(Midi::NoteOff {
        channel: 9,
        key: 40,
        velocity: Velocity::NONE,
    });
    studio.look();
    assert!(studio.learning().is_some(), "letting go is not a touch");
    pads.say(pad(40));
    studio.look();
    assert_eq!(studio.learning(), None);
    assert!(!studio.is_playing(), "it learns without doing");
    assert_eq!(studio.undo_name(), Some("Map"));
    assert_eq!(
        studio.trigger(Does::LaunchScene(0)),
        Some(pad(40).trigger())
    );

    pads.say(pad(40));
    studio.look();
    assert!(studio.is_playing());
    wait(&mut studio, &room, 9_600);
    assert_eq!(studio.now().unwrap().tracks[0].row, Some(0));
    // A pad that is taken does the new thing instead, and is one step to undo.
    map(&mut studio, Does::StopAll, pad(40));
    assert_eq!(studio.trigger(Does::LaunchScene(0)), None);
    studio.act(Command::Undo);
    assert_eq!(studio.trigger(Does::StopAll), None);
    assert!(studio.trigger(Does::LaunchScene(0)).is_some());
    studio.act(Command::Unmap(Does::LaunchScene(0)));
    assert_eq!(studio.project().mappings, []);
}

/// The window sleeps while nothing moves.
#[test]
fn a_touch_wakes_whoever_has_to_act_on_it() {
    let (mut studio, room) = studio();
    map(&mut studio, Does::LaunchScene(0), pad(40));
    let (pads, woken) = (studio.controller(), Arc::new(AtomicU32::new(0)));
    let count = Arc::clone(&woken);
    pads.when_touched(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    pads.say(pad(41));
    assert_eq!(woken.load(Ordering::Relaxed), 0, "it does nothing");
    pads.say(pad(40));
    assert_eq!(woken.load(Ordering::Relaxed), 1);
    studio.look();
    wait(&mut studio, &room, 480);
    pads.say(pad(40));
    assert_eq!(woken.load(Ordering::Relaxed), 1, "the song does it itself");
}

/// Nothing on screen has to keep up for a pad to work.
#[test]
fn a_pad_works_while_the_window_is_stuck() {
    let (mut studio, room) = studio();
    map(&mut studio, Does::LaunchScene(0), pad(40));
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    studio.controller().say(pad(40));
    // The studio is not asked for anything until it is all over.
    room.wait(96_000);
    studio.look();
    let bass = studio.now().unwrap().tracks[1];
    assert_eq!((bass.row, bass.since), (Some(0), Some(q(4, 1))));
    assert!(studio.can_capture());
}

/// Trigger each action during a bar. A learned pad must hit the same
/// beat as the command, even if the window sleeps through the switch.
#[test]
fn a_pad_and_a_command_make_the_same_music_at_every_buffer_size() {
    use model::{ClipId, Source};
    use studio::{Buffer, Gesture, Venue};

    let arranged = (Source::Arrangement, None);
    let changed = Some(q(4, 1));
    let back = (Source::Arrangement, changed);
    let stopped = (Source::Stopped, changed);
    let drums = Source::Launcher(ClipId::new(2));
    let bass = Source::Launcher(ClipId::new(3));
    let first = Some(q(0, 1));
    let slot = Gesture::LaunchSlot { track: 1, row: 0 };
    let song = jam();
    for (action, gesture, launched, expected) in [
        (
            Does::LaunchScene(0),
            Gesture::LaunchScene(0),
            false,
            [(drums, changed), (bass, changed)],
        ),
        (
            Does::LaunchSlot { track: 1, row: 0 },
            slot,
            false,
            [arranged, (bass, changed)],
        ),
        (
            Does::StopTrack(1),
            Gesture::StopTrack(1),
            true,
            [(drums, first), stopped],
        ),
        (Does::StopAll, Gesture::StopAll, true, [stopped, stopped]),
        (
            Does::BackToArrangement(Some(0)),
            Gesture::BackToArrangement(Some(0)),
            true,
            [back, (bass, first)],
        ),
        (
            Does::BackToArrangement(None),
            Gesture::BackToArrangement(None),
            true,
            [back, back],
        ),
        (
            Does::Turn(0),
            Gesture::Switch(0),
            false,
            [arranged, arranged],
        ),
    ] {
        for buffer in Buffer::ALL {
            let play = |mapped: bool| {
                let mut room = Rehearsal::default();
                room.set_buffer(buffer);
                let mut studio = Studio::new(song.clone(), Box::new(room.clone()));
                map(&mut studio, action, pad(40));
                studio.act(if launched {
                    Command::Perform(Gesture::LaunchScene(0))
                } else {
                    Command::Play
                });
                wait(&mut studio, &room, 49_152);
                if mapped {
                    studio.controller().say(pad(40));
                } else {
                    studio.act(Command::Perform(gesture));
                }
                wait(&mut studio, &room, 65_536);
                assert_eq!(studio.problem(), None);
                assert_eq!(studio.audio_health().frames, buffer.frames());
                let now = studio.now().unwrap();
                assert_eq!(now.late, 0);
                let tracks = now.tracks.iter().map(|t| (t.source, t.since));
                assert_eq!(
                    tracks.collect::<Vec<_>>(),
                    expected,
                    "{gesture:?} {buffer:?}"
                );
                if matches!(gesture, Gesture::Switch(0)) {
                    assert_eq!(now.controls, [Some(1.0)]);
                }
                let samples = room
                    .heard()
                    .into_iter()
                    .map(|frame| frame.map(f32::to_bits));
                (now.clone(), samples.collect::<Vec<_>>())
            };
            let (panel, heard) = play(false);
            let (pad, mapped) = play(true);
            assert_eq!(panel, pad, "{gesture:?} {buffer:?}");
            assert!(heard == mapped, "{gesture:?} {buffer:?}");
        }
    }
}

#[test]
fn a_knob_turns_a_control_and_a_button_acts_once() {
    let (mut studio, room) = studio();
    map(&mut studio, Does::Turn(0), knob(3));
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let pads = studio.controller();
    pads.say(knob(127));
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.now().unwrap().controls, [Some(1.0)]);
    pads.say(knob(32));
    wait(&mut studio, &room, 48_000);
    assert_eq!(
        studio.now().unwrap().controls,
        [Some(32.0 / 127.0)],
        "part way"
    );
    pads.say(knob(127));
    wait(&mut studio, &room, 48_000);
    // A pad switches it.
    map(&mut studio, Does::Turn(0), pad(41));
    pads.say(pad(41));
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.now().unwrap().controls, [Some(0.0)]);

    // A button that sends 127 when pressed and 0 when let go is pressed once.
    map(&mut studio, Does::PlayOrStop, knob(127));
    assert!(studio.is_playing(), "it learns without doing");
    pads.say(knob(0));
    pads.say(knob(127));
    pads.say(knob(127));
    pads.say(knob(0));
    studio.look();
    assert!(!studio.is_playing());
}

/// Both tracks have instruments and nothing to play until we press a key.
fn silent() -> (Studio, Rehearsal) {
    let mut empty = jam();
    empty.tracks[0].placements.clear();
    empty.tracks[1].placements.clear();
    crate::studio_on(empty)
}

fn release(channel: u8, velocity: Velocity) -> Midi {
    Midi::NoteOff {
        channel,
        key: 40,
        velocity,
    }
}

#[test]
fn striking_the_same_key_on_another_track_leaves_neither_sounding() {
    let (mut studio, room) = silent();
    studio.look();
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(1)));
    keys.say(pad(40));
    wait(&mut studio, &room, 48_000);
    assert!(peak(&room) > 0.05, "the bass sounded");

    studio.act(Command::PlayOn(Some(0)));
    keys.say(pad(40));
    wait(&mut studio, &room, 24_000);
    keys.say(release(9, Velocity::NONE));
    keys.say(release(9, Velocity::NONE));
    wait(&mut studio, &room, 96_000);
    drop(room.heard());
    wait(&mut studio, &room, 48_000);
    assert!(peak(&room) < 1e-3, "both keys were let go");
    assert!(!studio.is_playing());
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_second_press_ends_the_first_only_on_the_same_channel() {
    let first = Velocity::from_7_bits(73);
    let last = Velocity::from_7_bits(52);
    for channel in [9, 8] {
        let (mut studio, room) = silent();
        let keys = studio.controller();
        studio.act(Command::Play);
        // Each press is one beat after the last. Both start in bar one.
        wait(&mut studio, &room, 24_000);
        studio.act(Command::PlayOn(Some(1)));
        keys.say(Midi::NoteOn {
            channel,
            key: 40,
            velocity: Velocity::USUAL,
        });
        wait(&mut studio, &room, 24_000);
        studio.act(Command::PlayOn(Some(0)));
        keys.say(pad(40));
        wait(&mut studio, &room, 24_000);
        keys.say(release(9, first));
        wait(&mut studio, &room, 24_000);
        keys.say(release(channel, last));
        wait(&mut studio, &room, 24_000);
        studio.act(Command::Capture);
        wait(&mut studio, &room, 480);
        assert_eq!(studio.problem(), None);
        let song = studio.project();
        let note = |track: usize| {
            let placed = &song.tracks[track].placements;
            assert_eq!(placed.len(), 1);
            let notes = &song.clips[placed[0].clip as usize].notes;
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].key, 40);
            &notes[0]
        };
        let (bass, drum) = (note(1), note(0));
        // At 120 BPM one beat takes 24,000 frames. The press can come
        // anywhere in the last 480, one fiftieth of a beat.
        let beat = q(49, 50)..=q(51, 50);
        assert!(beat.contains(&drum.length));
        assert_eq!(drum.release, first);
        let end = bass.at.plus(bass.length).unwrap();
        if channel == 9 {
            assert!(beat.contains(&bass.length));
            assert_eq!(end, drum.at, "one strike ends the previous one");
            assert_eq!(bass.release, Velocity::NONE);
        } else {
            assert!((q(149, 50)..=q(151, 50)).contains(&bass.length));
            assert_eq!(bass.release, last);
        }
    }
}

#[test]
fn keys_play_a_track_and_become_a_clip() {
    let (mut studio, room) = silent();
    let keys = studio.controller();
    let on = |key| Midi::NoteOn {
        channel: 0,
        key,
        velocity: Velocity::from_7_bits(90),
    };
    let off = |key| Midi::NoteOff {
        channel: 0,
        key,
        velocity: Velocity::NONE,
    };
    assert_eq!(studio.plays_on(), None);
    studio.act(Command::Play);
    keys.say(on(40));
    wait(&mut studio, &room, 48_000);
    assert_eq!(peak(&room), 0.0, "no track was chosen");
    studio.act(Command::PlayOn(Some(1)));
    assert_eq!(studio.plays_on(), Some(1));
    map(&mut studio, Does::StopAll, on(41));
    keys.say(on(40));
    keys.say(on(41));
    // Choosing another track leaves no key hanging.
    studio.act(Command::PlayOn(Some(0)));
    wait(&mut studio, &room, 48_000);
    assert!(peak(&room) > 0.05);
    keys.say(off(40));
    keys.say(off(41));
    wait(&mut studio, &room, 24_000);
    drop(room.heard());
    wait(&mut studio, &room, 24_000);
    assert!(peak(&room) < 1e-3);
    studio.act(Command::Capture);
    wait(&mut studio, &room, 480);
    let clip = &studio.project().clips[4];
    assert_eq!(clip.name, "Take 1");
    let played: Vec<_> = clip.notes.iter().map(|note| note.key).collect();
    assert_eq!(played, [40], "the pad was mapped to something else");
    assert_eq!(studio.project().tracks[1].placements[0].clip, 4);
    assert_eq!(studio.project().tracks[0].placements, []);
    assert_eq!(studio.problem(), None);
    // The song plays on with the new clip in it, and undoing takes it out.
    studio.act(Command::Undo);
    assert_eq!(studio.project().clips.len(), 4);
}

#[test]
fn a_knob_takes_hold_of_a_fader_when_it_passes_it() {
    let (mut studio, _room) = studio();
    map(&mut studio, Does::Volume(Some(1)), knob(3));
    let pads = studio.controller();
    let turn = |studio: &mut Studio, values: &[u8]| {
        for &value in values {
            pads.say(knob(value));
            studio.look();
        }
        studio.project().tracks[1].mix.volume
    };
    // 0 dB is at 115.45 of 127.
    assert_eq!(
        turn(&mut studio, &[3, 40, 100]),
        0.0,
        "it is still far away"
    );
    assert_eq!(studio.undo_name(), Some("Map"));
    let volume = turn(&mut studio, &[120]);
    assert!((volume - 2.362).abs() < 0.001, "{volume}");
    assert_eq!(turn(&mut studio, &[60, 0]), -60.0, "and never lets go");
    studio.act(Command::Undo);
    assert_eq!(studio.project().tracks[1].mix.volume, 0.0, "one step");
    // Undoing moved the fader away from the knob.
    assert_eq!(turn(&mut studio, &[1, 5]), 0.0);

    map(&mut studio, Does::Pan(None), knob(3));
    pads.say(knob(64));
    pads.say(knob(127));
    studio.look();
    assert_eq!(studio.project().master.mix.pan, 1.0);
    assert_eq!(
        studio.project().tracks[1].mix.volume,
        0.0,
        "one knob, one thing"
    );
    studio.act(Command::Undo);
    assert_eq!(studio.project().master.mix.pan, 0.0);
    assert_eq!(
        studio.undo_name(),
        Some("Map"),
        "pickup did not edit the mapping"
    );
    assert_eq!(studio.project().mappings[0].does, Does::Pan(None));
}

#[test]
fn a_pad_mutes_and_solos() {
    let (mut studio, _room) = studio();
    let pad = |key| Midi::NoteOn {
        channel: 9,
        key,
        velocity: Velocity::from_7_bits(100),
    };
    map(&mut studio, Does::Mute(Some(0)), pad(40));
    map(&mut studio, Does::Solo(1), pad(41));
    map(&mut studio, Does::Mute(None), pad(42));
    map(&mut studio, Does::Volume(None), pad(43));
    let pads = studio.controller();
    let hit = |studio: &mut Studio, key| {
        pads.say(pad(key));
        studio.look();
        let project = studio.project();
        let muted = (project.tracks[0].mix.muted, project.master.mix.muted);
        (muted, project.tracks[1].mix.soloed)
    };
    assert_eq!(hit(&mut studio, 40), ((true, false), false));
    assert_eq!(hit(&mut studio, 41), ((true, false), true));
    assert_eq!(hit(&mut studio, 42), ((true, true), true));
    assert_eq!(hit(&mut studio, 40), ((false, true), true));
    assert_eq!(
        hit(&mut studio, 43),
        ((false, true), true),
        "a pad is no knob"
    );
    assert_eq!(studio.undo_name(), Some("Mute"));
}

#[test]
fn a_knob_is_close_enough_within_one_of_its_steps() {
    // A step is 66 dB in 127 parts. 113 is 1.3 dB below, and 115 a quarter.
    for (value, holds) in [(113, false), (114, false), (115, true), (116, true)] {
        let (mut studio, _room) = studio();
        map(&mut studio, Does::Volume(None), knob(0));
        studio.controller().say(knob(value));
        studio.look();
        assert_eq!(studio.undo_name() == Some("Volume"), holds, "{value}");
    }
    // The middle of a knob is 64, and a step of pan is a 63rd.
    for (value, holds) in [(62, false), (63, true), (65, true), (66, false)] {
        let (mut studio, _room) = studio();
        map(&mut studio, Does::Pan(Some(0)), knob(0));
        studio.controller().say(knob(value));
        studio.look();
        assert_eq!(studio.undo_name() == Some("Pan"), holds, "{value}");
    }
}

#[test]
fn only_one_turn_of_one_knob_is_one_step() {
    let (mut studio, _room) = studio();
    let other = |value| Midi::Control {
        channel: 0,
        number: 21,
        value,
    };
    map(&mut studio, Does::Volume(Some(0)), knob(0));
    map(&mut studio, Does::Volume(Some(1)), other(0));
    let pads = studio.controller();
    let say = |studio: &mut Studio, midi| {
        pads.say(midi);
        studio.look();
    };
    let volumes = |studio: &Studio| {
        let tracks = studio.project().tracks.iter();
        tracks
            .map(|track| track.mix.volume < 0.0)
            .collect::<Vec<_>>()
    };
    say(&mut studio, knob(115));
    say(&mut studio, knob(100));
    say(&mut studio, other(115));
    say(&mut studio, other(90));
    assert_eq!(volumes(&studio), [true, true]);
    studio.act(Command::Undo);
    assert_eq!(
        volumes(&studio),
        [true, false],
        "another knob is another step"
    );

    // So is the same one after something else has been done.
    say(&mut studio, knob(99));
    studio.act(Command::Tempo(q(130, 1)));
    say(&mut studio, knob(50));
    studio.act(Command::Undo);
    assert_eq!(studio.undo_name(), Some("Tempo"));
    assert_eq!(volumes(&studio), [true, false]);
}

#[test]
fn keys_do_not_play_a_track_that_is_gone() {
    let (mut studio, _room) = studio();
    for (track, plays) in [(0, Some(0)), (1, None)] {
        studio.act(Command::PlayOn(Some(track)));
        studio.act(Command::Edit(Edit::RemoveTrack(1)));
        assert_eq!(studio.plays_on(), plays);
        studio.act(Command::Undo);
    }
}

#[test]
fn a_different_knob_has_to_pick_up_the_same_fader_for_itself() {
    let (mut studio, _room) = studio();
    let pan = Does::Pan(None);
    let other = |value| Midi::Control {
        channel: 0,
        number: 21,
        value,
    };
    let pads = studio.controller();
    map(&mut studio, pan, knob(0));
    pads.say(knob(64));
    studio.look();
    map(&mut studio, pan, other(0));
    pads.say(other(1));
    studio.look();
    assert_eq!(studio.project().master.mix.pan, 0.0);
    assert_eq!(studio.undo_name(), Some("Map"));
    pads.say(other(67));
    studio.look();
    assert_eq!(studio.project().master.mix.pan, 3.0 / 63.0);
    studio.act(Command::Undo);
    studio.act(Command::Undo);
    pads.say(knob(2));
    studio.look();
    assert_eq!(studio.project().master.mix.pan, 0.0);
    pads.say(knob(127));
    studio.look();
    assert_eq!(studio.project().master.mix.pan, 1.0);
}

#[test]
fn remapping_a_knob_leaves_unknown_fields_on_its_original_mapping() {
    let (mut first, _room) = studio();
    map(&mut first, Does::Pan(None), knob(64));
    let mut file: serde_json::Value = serde_json::from_str(&first.project().to_text()).unwrap();
    let mapping = file["mappings"].as_array_mut().unwrap().last_mut().unwrap();
    mapping["does"]["turn"]["future"] = true.into();
    mapping["sensitivity"] = 3.into();
    let project = project::Project::from_text(&file.to_string()).unwrap();
    let room = Rehearsal::default();
    let mut next = Studio::new(project, Box::new(room));
    map(&mut next, Does::Volume(None), knob(32));
    let changed = next.project().to_text();
    assert!(!changed.contains("future") && !changed.contains("sensitivity"));
    next.act(Command::Undo);
    let original: serde_json::Value = serde_json::from_str(&next.project().to_text()).unwrap();
    assert_eq!(original["mappings"], file["mappings"]);
}

fn automate_mix(studio: &mut Studio, key: &str, value: f64) -> usize {
    let part = studio.project().master.id;
    let at = project::Address::new(part, key);
    let slot = studio.project().controls.len();
    studio.act(Command::Edit(Edit::Automate {
        at,
        value,
        name: key.into(),
        line: false,
    }));
    assert_eq!(studio.project().controls.len(), slot + 1);
    slot
}

#[test]
fn a_mapped_fader_follows_its_lane_and_returns_to_its_base() {
    let (mut studio, _room) = studio();
    let does = Does::Pan(None);
    map(&mut studio, does, knob(41));
    let index = automate_mix(&mut studio, "pan", -0.5);
    assert_eq!(studio.control_words(index, -0.5), "50 L");
    assert_eq!(studio.understand(index, "35 R"), Some(0.35));
    assert_eq!(studio.understand(index, "C"), Some(0.0));
    let lane = Does::Turn(u32::try_from(index).unwrap());
    assert_eq!(studio.trigger(does), studio.trigger(lane));
    let pads = studio.controller();
    // Pickup is against the moving control, not the old centre.
    pads.say(knob(64));
    studio.look();
    assert_eq!(studio.control_value(index), Some(-0.5));
    pads.say(knob(0));
    studio.look();
    assert_eq!(studio.control_value(index), Some(-1.0));
    assert_eq!(studio.project().master.mix.pan, 0.0);
    studio.act(Command::Undo);
    assert_eq!(studio.control_value(index), Some(-0.5));
    map(&mut studio, lane, knob(50));
    assert_eq!(studio.project().mappings.last().unwrap().does, does);
    let reopened = project::Project::from_text(&studio.project().to_text()).unwrap();
    assert_eq!(reopened.mappings, studio.project().mappings);
    let id = studio.project().controls[index].id;
    studio.act(Command::Edit(Edit::RemoveControl(id)));
    pads.say(knob(64));
    pads.say(knob(127));
    studio.look();
    assert_eq!(studio.project().master.mix.pan, 1.0);
    studio.act(Command::Undo);
    assert_eq!(studio.project().master.mix.pan, 0.0);
}

#[test]
fn a_mapped_master_volume_and_mute_can_both_be_captured() {
    let (mut studio, room) = studio();
    let volume = automate_mix(&mut studio, "volume", 0.0);
    let mute = automate_mix(&mut studio, "muted", 0.0);
    assert!(studio.is_switch(mute));
    assert_eq!(studio.understand(volume, "−∞ dB"), Some(-60.0));
    assert_eq!(studio.control_words(volume, -5.0), "−5.0 dB");
    map(&mut studio, Does::Volume(None), knob(12));
    map(&mut studio, Does::Mute(None), pad(4));
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let controller = studio.controller();
    controller.say(knob(115));
    controller.say(knob(120));
    controller.say(knob(127));
    studio.look();
    wait(&mut studio, &room, 24_000);
    controller.say(pad(4));
    studio.look();
    wait(&mut studio, &room, 48_000);
    assert!(!studio.project().master.mix.muted);
    assert_eq!(studio.project().master.mix.volume, 0.0);
    studio.act(Command::Capture);
    wait(&mut studio, &room, 480);
    let controls = &studio.project().controls;
    assert!(
        controls[volume]
            .steps
            .iter()
            .any(|s| s.value.to_bits() == 6.0_f64.to_bits())
    );
    assert!(
        controls[mute]
            .steps
            .iter()
            .any(|s| s.value.to_bits() == 1.0_f64.to_bits())
    );
}
