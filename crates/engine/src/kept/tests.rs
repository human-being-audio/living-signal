use std::sync::Arc;

use super::{Inputs, Kept, Now, Outputs, Processor};

struct NoOp;

impl Processor for NoOp {
    fn process(&mut self, _: &Now, _: &Inputs<'_>, _: &mut Outputs<'_>) {}
}

#[test]
fn cleanup_defers_when_the_history_is_changing() {
    let kept = Kept::new(Box::new(NoOp), 0);
    let (_, share) = kept.share(0, None, &Arc::default());
    // Pause the exchange. Re-enter on the same thread so this test needs
    // no worker, timer or assumption about how often a worker runs.
    kept.next.visit(|_| assert!(!share.tidy())).unwrap();
    assert!(share.tidy());
}

#[test]
fn a_stalled_editor_cannot_take_the_current_history_or_delay_a_callback() {
    let kept = Kept::new(Box::new(NoOp), 0);
    let (mut old, _) = kept.place(0);
    let (_, share) = kept.share(0, None, &Arc::default());
    let first = Arc::downgrade(old.said.as_ref().unwrap());
    share.begin(1_024, 256);
    kept.next
        .visit(|_| {
            kept.pick_up(&mut old.said);
            assert!(first.ptr_eq(&Arc::downgrade(old.said.as_ref().unwrap())));
            assert!(!share.tidy());
        })
        .unwrap();
    assert!(!share.tidy());
    kept.pick_up(&mut old.said);
    assert!(Arc::ptr_eq(old.said.as_ref().unwrap(), &share.said));
    assert!(
        first.upgrade().is_some(),
        "the player cannot free the old history"
    );
    assert!(share.tidy());
    assert!(
        first.upgrade().is_none(),
        "the editor freed the old history"
    );
}

#[test]
fn only_the_latest_request_is_heard_and_only_once() {
    let kept = Kept::new(Box::new(NoOp), 0);
    let (mut old, _) = kept.place(0);
    let (_, canceled) = kept.share(0, None, &Arc::default());
    let (_, other) = kept.share(0, None, &Arc::default());
    canceled.begin(32, 0);
    canceled.end();
    other.begin(64, 0);
    assert!(!canceled.tidy());
    kept.pick_up(&mut old.said);
    kept.pick_up(&mut old.said);
    assert!(Arc::ptr_eq(old.said.as_ref().unwrap(), &other.said));
    other.end();
    assert!(!other.tidy());
    kept.pick_up(&mut old.said);
    kept.pick_up(&mut old.said);
    assert!(old.said.is_none());
    assert!(other.tidy());
}

#[test]
fn a_second_engine_cannot_reach_the_processor_while_the_first_has_it() {
    let kept = Kept::new(Box::new(NoOp), 0);
    let try_it = || kept.device.visit(|device| device.remembers());
    kept.device.visit(|_| assert!(try_it().is_none())).unwrap();
    assert_eq!(try_it(), Some(Some(0)));
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn two_threads_can_skip_superseded_histories_but_never_go_backwards() {
    use std::thread;

    let kept = Kept::new(Box::new(NoOp), 0);
    let (_, share) = kept.share(0, None, &Arc::default());
    let sent: Vec<_> = (0..4_096).map(|_| Arc::new(super::Said::later())).collect();
    let mut current = None;
    thread::scope(|scope| {
        scope.spawn(|| {
            for history in &sent {
                kept.write_in(Some(Arc::clone(history)));
                if !share.tidy() {
                    thread::yield_now();
                }
            }
        });
        let mut first = 0;
        for _ in 0..8_192 {
            kept.pick_up(&mut current);
            if let Some(history) = &current {
                first += sent[first..]
                    .iter()
                    .position(|s| Arc::ptr_eq(s, history))
                    .expect("a history may only be replaced by a later one");
            }
        }
    });
    kept.pick_up(&mut current);
    assert!(Arc::ptr_eq(current.as_ref().unwrap(), sent.last().unwrap()));
    assert!(share.tidy());
}

#[test]
fn a_shared_reel_recovers_both_ages_from_one_event() {
    use super::{Cue, Event, Payload};
    use timing::{Block, Occurrence, RenderFrame};

    // Neither the event queue nor the handover uses an extra event.
    const {
        assert!(size_of::<Payload>() <= 24);
    }
    let mut cue = Cue::default();
    let mut event = Event {
        occurrence: Occurrence::new(-119),
        at: Block::new(RenderFrame::new(0), 256)
            .unwrap()
            .offset(25)
            .unwrap(),
        payload: Payload::Crossfade {
            pair: 3,
            at: 5,
            other: 8_200,
        },
    };
    assert!(cue.hear(event));
    assert_eq!(
        cue.put_right(Occurrence::new(137)),
        Payload::Crossfade {
            pair: 3,
            at: 261,
            other: 8_456
        }
    );
    event.payload = Payload::Silence;
    assert!(cue.hear(event));
    assert_eq!(cue.put_right(Occurrence::new(138)), Payload::Silence);
}
