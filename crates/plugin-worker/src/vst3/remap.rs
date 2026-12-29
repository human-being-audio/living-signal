//! A controller finds old state. The plugin kept its class id, but gain is now
//! 17 and 7 turns a different setting. Both numbers still exist.

use std::{
    cell::Cell,
    sync::mpsc::{TryRecvError, sync_channel},
};

use ::vst3::{
    Class, ComPtr, ComRef, ComWrapper,
    Steinberg::{
        TBool,
        Vst::{
            BusDirection, IAudioProcessor, IAudioProcessorTrait, IComponentHandler,
            IComponentHandlerTrait, IParamValueQueueTrait, IParameterChangesTrait, ProcessData,
            ProcessSetup,
            RestartFlags_::{
                kLatencyChanged, kParamIDMappingChanged, kParamTitlesChanged, kParamValuesChanged,
            },
            SpeakerArrangement,
        },
        kResultFalse, kResultOk, tresult,
    },
};
use engine::{Piece, Told, What};
use plugins::{Block, Job};

use super::{Handler, Known, Line, Playing};
use crate::plugin::Sound;

struct Controller(ComPtr<IComponentHandler>);

impl Controller {
    fn restart(&self, flags: i32) -> tresult {
        // SAFETY: the controller has a live handler and only passes flags.
        unsafe { self.0.restartComponent(flags) }
    }

    fn restore_old_state(&self) {
        let flags = kParamIDMappingChanged | kParamValuesChanged;
        assert_eq!(self.restart(flags), kResultFalse);
    }
}

#[test]
fn titles_can_change_permissions_without_moving_any_numbers_or_values() {
    let handler = ComWrapper::new(Handler::new(sync_channel(1).0));
    let controller = Controller(handler.to_com_ptr().unwrap());
    assert_eq!(controller.restart(kParamTitlesChanged), kResultOk);
    let notice = handler.take().unwrap();
    assert!(notice.settings);
    assert!(!notice.restart && !notice.changed && !notice.values);
    assert!(!handler.take().unwrap().settings);
}

#[test]
fn only_a_change_of_numbers_survives_a_restart() {
    let handler = ComWrapper::new(Handler::new(sync_channel(1).0));
    let controller = Controller(handler.to_com_ptr().unwrap());
    assert_eq!(
        controller.restart(kLatencyChanged | kParamValuesChanged),
        kResultOk
    );
    let news = handler.take().unwrap();
    assert!(news.restart && news.values && news.changed);
    let empty = handler.take().unwrap();
    assert!(!empty.restart && !empty.values && !empty.changed);

    assert_eq!(controller.restart(kParamIDMappingChanged), kResultFalse);
    assert_eq!(handler.take().unwrap_err(), "its setting numbers changed");
    handler.start_again();
    assert_eq!(handler.take().unwrap_err(), "its setting numbers changed");
}

/// Records the first number the host tried to turn.
#[derive(Default)]
pub(super) struct Processor(Cell<Option<u32>>);

impl Class for Processor {
    type Interfaces = (IAudioProcessor,);
}

impl IAudioProcessorTrait for Processor {
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        // SAFETY: the worker lends the block, changes and queues until this returns.
        unsafe {
            if let Some(list) = ComRef::from_raw((*data).inputParameterChanges)
                && let Some(queue) = ComRef::from_raw(list.getParameterData(0))
            {
                self.0.set(Some(queue.getParameterId()));
            }
        }
        kResultOk
    }

    unsafe fn setBusArrangements(
        &self,
        _: *mut SpeakerArrangement,
        _: i32,
        _: *mut SpeakerArrangement,
        _: i32,
    ) -> tresult {
        kResultFalse
    }

    unsafe fn getBusArrangement(
        &self,
        _: BusDirection,
        _: i32,
        _: *mut SpeakerArrangement,
    ) -> tresult {
        kResultFalse
    }

    unsafe fn canProcessSampleSize(&self, _: i32) -> tresult {
        kResultOk
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        0
    }

    unsafe fn setupProcessing(&self, _: *mut ProcessSetup) -> tresult {
        kResultOk
    }

    unsafe fn setProcessing(&self, _: TBool) -> tresult {
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> u32 {
        0
    }
}

#[test]
fn a_reused_number_never_turns_the_wrong_setting() {
    let (to_sound, from_window) = sync_channel(1);
    let handler = ComWrapper::new(Handler::new(to_sound));
    let controller = Controller(handler.to_com_ptr().unwrap());
    let processor = ComWrapper::new(Processor::default());
    let (to_window, shown) = sync_channel(1);
    let line = Line {
        handler: handler.clone(),
        known: Known::new([(7, 0.0), (17, 0.0)]),
        from_window,
        to_window,
    };
    let mut playing = Playing::new(
        processor.to_com_ptr().unwrap(),
        line,
        (48_000, 0),
        crate::ports::Layout::default(),
        (2, None),
        Box::default(),
    );
    playing.arrive();
    let mut block = Block::default();
    block.told.push(Told {
        at: 0,
        what: What::Set {
            setting: 7,
            value: 0.5,
        },
    });
    let job = Job {
        frames: 64,
        piece: Piece::default(),
    };
    playing.play(job, &mut block);
    assert_eq!(processor.0.take(), Some(7));
    assert_eq!(shown.try_recv(), Ok((0, (7, 0.5))));

    // The window already has a turn waiting when the numbering changes.
    // SAFETY: a live handler, a setting number and a normalized value.
    assert_eq!(unsafe { controller.0.performEdit(7, 0.75) }, kResultOk);
    controller.restore_old_state();
    // Even before the main thread has polled, a flush must not send it.
    playing.idle();
    assert_eq!(processor.0.take(), None);
    // The worker collects requests both on restore and on starting.
    assert_eq!(handler.take().unwrap_err(), "its setting numbers changed");
    assert_eq!(handler.take().unwrap_err(), "its setting numbers changed");
    playing.play(job, &mut block);
    assert_eq!(processor.0.take(), None);
    assert!(block.failed);
    assert_eq!(shown.try_recv(), Err(TryRecvError::Empty));
    playing.rest();
}

#[test]
fn closing_between_two_blocks_keeps_the_last_controller_value_and_lifts_it() {
    use engine::{
        Movement::{Begin, End, Value},
        Origin,
    };
    let (to_sound, from_window) = sync_channel(8);
    let handler = ComWrapper::new(Handler::new(to_sound));
    let controller = Controller(handler.to_com_ptr().unwrap());
    let processor = ComWrapper::new(Processor::default());
    let (to_window, shown) = sync_channel(8);
    let line = Line {
        handler: handler.clone(),
        known: Known::new([(7, 0.5), (17, 0.0)]),
        from_window,
        to_window,
    };
    let mut playing = Playing::new(
        processor.to_com_ptr().unwrap(),
        line,
        (48_000, 0),
        crate::ports::Layout::default(),
        (2, None),
        Box::default(),
    );
    playing.arrive();
    let mut block = Block::default();
    let job = Job {
        frames: 64,
        piece: Piece::default(),
    };
    let scheduled = |setting| Told {
        at: 0,
        what: What::Set {
            setting,
            value: 0.125,
        },
    };
    block.told.extend([scheduled(7), scheduled(17)]);
    playing.play(job, &mut block);
    let first = shown.try_recv().unwrap();
    let second = shown.try_recv().unwrap();
    // SAFETY: a live controller asks for a change to an existing setting.
    unsafe {
        controller.0.beginEdit(7);
        controller.0.performEdit(7, 0.875);
    }
    assert!(
        !handler.current(first.0, 7),
        "the previous lane update is stale"
    );
    assert!(handler.current(second.0, 17));
    playing.close_editor();
    block.told.truncate(1);
    playing.play(job, &mut block);
    assert_eq!(processor.0.take(), Some(7));
    assert_eq!(shown.try_recv(), Err(TryRecvError::Empty));
    let edits = block.edits.events().unwrap();
    assert!(
        edits
            .iter()
            .all(|e| e.setting == 7 && e.at == 0 && e.origin == Origin::Controller)
    );
    assert_eq!(
        edits.iter().map(|e| e.movement).collect::<Vec<_>>(),
        [Begin, Value(0.875), End]
    );
    assert_eq!(playing.line.known.set((7, 0.5)), Some(0.875));
    playing.rest();
}

#[test]
fn an_overflow_never_sends_a_partial_gesture_and_restoring_rejects_waiting_changes() {
    let (to_sound, from_window) = sync_channel(2);
    let handler = ComWrapper::new(Handler::new(to_sound));
    let controller = Controller(handler.to_com_ptr().unwrap());
    let processor = ComWrapper::new(Processor::default());
    let line = Line {
        handler: handler.clone(),
        known: Known::new([(7, 0.5)]),
        from_window,
        to_window: sync_channel(8).0,
    };
    let mut playing = Playing::new(
        processor.to_com_ptr().unwrap(),
        line,
        (48_000, 0),
        crate::ports::Layout::default(),
        (1, None),
        Box::default(),
    );
    playing.arrive();
    let mut block = Block::default();
    let job = Job {
        frames: 64,
        piece: Piece::default(),
    };
    // SAFETY: the host is alive for all these callbacks.
    unsafe {
        assert_eq!(controller.0.beginEdit(7), kResultOk);
        assert_eq!(controller.0.performEdit(7, 0.25), kResultOk);
        assert_eq!(controller.0.endEdit(7), kResultFalse);
    }
    playing.play(job, &mut block);
    assert_eq!(block.edits.events(), None);
    assert_eq!(processor.0.take(), Some(7));
    // SAFETY: same handler and an existing setting.
    unsafe {
        controller.0.beginEdit(7);
        controller.0.performEdit(7, 0.375);
        let _restore = handler.restoring();
        controller.0.performEdit(7, 0.875);
        controller.0.endEdit(7);
    }
    playing.play(job, &mut block);
    assert_eq!(block.edits.events(), Some([].as_slice()));
    assert_eq!(processor.0.take(), None);
    playing.rest();
}

#[test]
fn taking_a_bus_change_does_not_make_the_old_pointers_usable() {
    use ::vst3::Steinberg::Vst::RestartFlags_::{kIoChanged, kIoTitlesChanged};

    let (to_sound, _) = sync_channel(1);
    let handler = ComWrapper::new(Handler::new(to_sound));
    let controller = Controller(handler.to_com_ptr().unwrap());
    for flag in [kIoChanged, kIoTitlesChanged] {
        assert!(handler.can_play());
        assert_eq!(controller.restart(flag), kResultOk);
        assert!(!handler.can_play());
        assert!(handler.take().unwrap().restart);
        assert!(!handler.can_play());
        handler.read_ports();
        assert!(handler.can_play());
    }
}
