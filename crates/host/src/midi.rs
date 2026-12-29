use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc,
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

use midir::{Ignore, MidiInput, MidiInputConnection};

/// What other programs see us called.
const NAME: &str = "Studio";

/// How often we look for controllers that were plugged in or taken away.
const LOOK: Duration = Duration::from_secs(1);

/// Every MIDI input of the computer, including those plugged in later. Dropping
/// it stops listening.
pub struct Inputs {
    /// The thread ends when this goes.
    _going: Sender<()>,
}

impl fmt::Debug for Inputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inputs").finish_non_exhaustive()
    }
}

impl Inputs {
    /// Pass on every message, one at a time, without timing, sync and system
    /// exclusive messages. `heard` is called on threads of the system.
    #[must_use]
    pub fn listen(heard: impl Fn(&[u8]) + Send + Sync + 'static) -> Self {
        let (going, gone) = channel();
        let heard: Heard = Arc::new(heard);
        thread::spawn(move || {
            let (mut list, mut open) = (None, HashMap::new());
            loop {
                look(&mut list, &mut open, &heard);
                settle();
                match gone.recv_timeout(LOOK) {
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Self { _going: going }
    }
}

type Heard = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// Let macOS tell us what was plugged in or taken away. It says so only to a
/// thread that asks, and only to the one that used MIDI first.
#[cfg(target_os = "macos")]
fn settle() {
    use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
    #[expect(unsafe_code, reason = "a constant of the system")]
    // SAFETY: it is set before the program starts, and never changes.
    let mode = unsafe { kCFRunLoopDefaultMode };
    CFRunLoop::run_in_mode(mode, Duration::from_millis(1), false);
}

#[cfg(not(target_os = "macos"))]
const fn settle() {}

/// Connect to what is new, and let go of what is no longer there. An input that
/// doesn't open is tried again the next time.
fn look(
    list: &mut Option<MidiInput>,
    open: &mut HashMap<String, MidiInputConnection<()>>,
    heard: &Heard,
) {
    if list.is_none() {
        *list = MidiInput::new(NAME).ok();
    }
    let Some(list) = list else { return };
    let ports = list.ports();
    let ids: Vec<_> = ports.iter().map(midir::MidiInputPort::id).collect();
    open.retain(|id, _| ids.contains(id));
    for (port, id) in ports.iter().zip(ids) {
        if open.contains_key(&id) {
            continue;
        }
        let Ok(mut input) = MidiInput::new(NAME) else {
            continue;
        };
        input.ignore(Ignore::All);
        let heard = Arc::clone(heard);
        let connected = input.connect(port, NAME, move |_, message, ()| heard(message), ());
        if let Ok(connected) = connected {
            open.insert(id, connected);
        }
    }
}
