//! A launch keeps its original source and the reason it was moved.
use super::{Command, Edit, Gesture, Mark, Source, jam, q, studio, studio_on, wait};
use project::{Device, Slot};

#[test]
fn a_replacement_is_ready_while_the_queued_source_still_plays() {
    for delay in [480, 96_000] {
        let (mut studio, room) = studio();
        studio.act(Command::Play);
        wait(&mut studio, &room, 48_000);
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        wait(&mut studio, &room, delay);
        studio.act(Command::Edit(Edit::Slot {
            track: 1,
            row: 0,
            slot: Slot::Clip(1),
        }));
        wait(&mut studio, &room, 960);
        assert_eq!(studio.problem(), None);
        assert_eq!(studio.slot(1, 0), Slot::Clip(1));
        assert_eq!(studio.mark(1, 0), Mark::Ready);
        if delay == 480 {
            assert_eq!(
                studio.mark(0, 0),
                Mark::Queued {
                    at: q(4, 1),
                    held: false
                }
            );
            assert_eq!(
                studio.now().unwrap().tracks[1].next.unwrap().to,
                Source::Launcher(model::ClipId::new(3))
            );
            wait(&mut studio, &room, 96_000);
        }
        assert_eq!(
            studio.now().unwrap().tracks[1].source,
            Source::Launcher(model::ClipId::new(3))
        );
        assert_eq!(studio.mark(1, 0), Mark::Ready);
        assert_eq!(studio.mark(0, 0), Mark::Playing);
        studio.act(Command::Undo);
        wait(&mut studio, &room, 960);
        assert_eq!(studio.slot(1, 0), Slot::Clip(3));
        assert_eq!(studio.mark(1, 0), Mark::Playing);
    }
}

#[test]
fn a_late_slot_blames_the_track_it_will_change() {
    let mut song = jam();
    let mut delay = Device::new("lookahead", project::Settings::new());
    delay.settings.insert("frames".into(), 3072.into());
    song.tracks[0].devices.push(delay);
    let (mut studio, room) = studio_on(song);
    studio.act(Command::Play);
    while studio.now().is_none_or(|now| now.position < q(39, 10)) {
        wait(&mut studio, &room, 480);
    }
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
    wait(&mut studio, &room, 480);
    assert_eq!(
        studio.mark(0, 0),
        Mark::Queued {
            at: q(8, 1),
            held: true
        }
    );
    assert_eq!(studio.held().as_deref(), Some("3 · Lookahead 64 ms"));
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 1, row: 0 }));
    wait(&mut studio, &room, 480);
    let check = |studio: &super::Studio| {
        assert_eq!(studio.launch_point(0, q(8, 1), true), "3 · Lookahead 64 ms");
        assert_eq!(
            studio.launch_point(1, q(8, 1), true),
            "3 · Lookahead 128 ms"
        );
    };
    check(&studio);
    studio.act(Command::Edit(Edit::Chain {
        track: 0,
        change: project::Chain::Remove(1),
    }));
    super::settle(&mut studio, &room);
    assert_eq!(studio.latencies()[0], []);
    check(&studio);
}
