//! What a plugin can ask of us.

use std::{
    cell::RefCell,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::{self, ThreadId},
    time::{Duration, Instant},
};

use clack_extensions::{
    audio_ports::{AudioPortRescanFlags, HostAudioPorts, HostAudioPortsImpl},
    gui::{GuiSize, HostGui, HostGuiImpl},
    latency::{HostLatency, HostLatencyImpl},
    log::{HostLog, HostLogImpl, LogSeverity},
    params::{
        HostParams, HostParamsImplMainThread, HostParamsImplShared, ParamClearFlags,
        ParamRescanFlags,
    },
    state::{HostState, HostStateImpl},
    thread_check::{HostThreadCheck, HostThreadCheckImpl},
    timer::{HostTimer, HostTimerImpl, TimerId},
};
use clack_host::prelude::*;

/// The shortest time between two calls of a timer.
const SOONEST: Duration = Duration::from_millis(10);

#[derive(Debug)]
pub(crate) struct Host;

/// What it has asked for from any thread, until the main one gets to it.
#[derive(Debug)]
pub(crate) struct Shared {
    /// The last usable CLAP note number was spent.
    pub(super) exhausted: AtomicBool,
    /// Stop it and start it again.
    pub(crate) restart: AtomicBool,
    /// Call it back on the main thread.
    pub(crate) callback: AtomicBool,
    /// It has something new to remember.
    pub(crate) changed: AtomicBool,
    pub(super) settings: AtomicBool,
    /// One more than the number of the setting that was last turned in it. 0 if none
    /// was.
    pub(crate) touched: AtomicU64,
    /// It has settings to pass from one of its threads to another.
    pub(crate) flush: AtomicBool,
    /// How large it wants its window to be, in 32 bits each. 0 if it doesn't.
    pub(crate) size: AtomicU64,
    main: ThreadId,
    pub(crate) sound: OnceLock<ThreadId>,
}

impl Shared {
    pub(crate) fn new() -> Self {
        Self {
            exhausted: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            callback: AtomicBool::new(false),
            changed: AtomicBool::new(false),
            settings: AtomicBool::new(false),
            touched: AtomicU64::new(0),
            flush: AtomicBool::new(false),
            size: AtomicU64::new(0),
            main: thread::current().id(),
            sound: OnceLock::new(),
        }
    }
}

#[derive(Debug)]
struct Timer {
    id: TimerId,
    every: Duration,
    due: Instant,
}

pub(crate) struct Main<'a> {
    shared: &'a Shared,
    timers: RefCell<(u32, Vec<Timer>)>,
}

impl<'a> Main<'a> {
    pub(crate) const fn new(shared: &'a Shared) -> Self {
        let timers = RefCell::new((0, vec![]));
        Self { shared, timers }
    }

    /// The timers that have run out, which start over.
    pub(crate) fn due(&self) -> Vec<TimerId> {
        let now = Instant::now();
        let mut timers = self.timers.borrow_mut();
        let due = timers.1.iter_mut().filter(|timer| timer.due <= now);
        due.map(|timer| {
            timer.due = now + timer.every;
            timer.id
        })
        .collect()
    }
}

impl SharedHandler<'_> for Shared {
    fn request_restart(&self) {
        self.restart.store(true, Relaxed);
    }

    /// It is always given something to do while there is anything.
    fn request_process(&self) {}

    fn request_callback(&self) {
        self.callback.store(true, Relaxed);
    }
}

impl<'a> MainThreadHandler<'a> for Main<'a> {}

impl HostHandlers for Host {
    type Shared<'a> = Shared;
    type MainThread<'a> = Main<'a>;
    type AudioProcessor<'a> = ();

    /// The host's side of note ports is left out. In clack-extensions 0.2.0 it is
    /// a pointer to a pointer, and a plugin that used it would crash.
    fn declare_extensions(builder: &mut HostExtensions<Self>, _: &Shared) {
        builder
            .register::<HostAudioPorts>()
            .register::<HostGui>()
            .register::<HostLatency>()
            .register::<HostLog>()
            .register::<HostParams>()
            .register::<HostState>()
            .register::<HostThreadCheck>()
            .register::<HostTimer>();
    }
}

impl HostAudioPortsImpl for Main<'_> {
    fn is_rescan_flag_supported(&self, _: AudioPortRescanFlags) -> bool {
        false
    }

    fn rescan(&self, _: AudioPortRescanFlags) {}
}

impl HostGuiImpl for Shared {
    fn resize_hints_changed(&self) {}

    fn request_resize(&self, new_size: GuiSize) -> Result<(), HostError> {
        self.size.store(new_size.pack_to_u64(), Relaxed);
        Ok(())
    }

    /// Only a musician opens and closes windows.
    fn request_show(&self) -> Result<(), HostError> {
        Err(HostError::Message("it is shown when somebody asks for it"))
    }

    fn request_hide(&self) -> Result<(), HostError> {
        Err(HostError::Message("it is hidden when somebody asks for it"))
    }

    fn closed(&self, _: bool) {}
}

impl HostLatencyImpl for Main<'_> {
    /// It may only change while it starts, and it is asked again after that.
    fn changed(&self) {
        self.shared.restart.store(true, Relaxed);
    }
}

impl HostLogImpl for Shared {
    fn log(&self, _: LogSeverity, _: &str) {}
}

impl HostParamsImplShared for Shared {
    fn request_flush(&self) {
        self.flush.store(true, Relaxed);
    }
}

impl HostParamsImplMainThread for Main<'_> {
    fn rescan(&self, flags: ParamRescanFlags) {
        if flags.intersects(ParamRescanFlags::ALL | ParamRescanFlags::INFO | ParamRescanFlags::TEXT)
        {
            self.shared.settings.store(true, Relaxed);
        }
        if flags.contains(ParamRescanFlags::VALUES) {
            self.shared.changed.store(true, Relaxed);
        }
    }

    fn clear(&self, _: ClapId, _: ParamClearFlags) {}
}

impl HostStateImpl for Main<'_> {
    fn mark_dirty(&self) {
        self.shared.changed.store(true, Relaxed);
    }
}

impl HostThreadCheckImpl for Shared {
    fn is_main_thread(&self) -> bool {
        thread::current().id() == self.main
    }

    fn is_audio_thread(&self) -> bool {
        self.sound.get() == Some(&thread::current().id())
    }
}

impl HostTimerImpl for Main<'_> {
    fn register_timer(&self, period_ms: u32) -> Result<TimerId, HostError> {
        let mut timers = self.timers.borrow_mut();
        let id = TimerId(timers.0);
        timers.0 = timers.0.wrapping_add(1);
        let every = Duration::from_millis(period_ms.into()).max(SOONEST);
        let due = Instant::now() + every;
        timers.1.push(Timer { id, every, due });
        Ok(id)
    }

    fn unregister_timer(&self, id: TimerId) -> Result<(), HostError> {
        self.timers.borrow_mut().1.retain(|timer| timer.id != id);
        Ok(())
    }
}

#[test]
fn rescanning_descriptions_does_not_move_a_control() {
    let shared = Shared::new();
    let main = Main::new(&shared);
    for flags in [
        ParamRescanFlags::INFO,
        ParamRescanFlags::TEXT,
        ParamRescanFlags::ALL,
    ] {
        HostParamsImplMainThread::rescan(&main, flags);
        assert!(shared.settings.swap(false, Relaxed));
        assert!(!shared.changed.load(Relaxed));
    }
    HostParamsImplMainThread::rescan(&main, ParamRescanFlags::VALUES);
    assert!(shared.changed.load(Relaxed));
    assert!(!shared.settings.load(Relaxed));
}
