mod faders;

use faders::Bound;
pub(crate) use faders::{Movement, on_mixer};

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc::Sender},
    time::Instant,
};

use model::NoteEvent;
use project::{Does, Mapping, Trigger};
use touch::Tuning;

use crate::{Command, Gesture, Midi, show::Ask};

/// The way in for pads, keys and knobs. It works on any thread, and what it can
/// do to a song that is playing it does without waiting for the window.
#[derive(Clone, Default)]
pub struct Controller {
    shared: Arc<Mutex<Shared>>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Wakes whoever draws. It keeps nothing alive, or a show would keep the way to
/// itself.
pub(crate) struct Waker(Weak<Mutex<Shared>>);

impl Waker {
    pub(crate) fn wake(&self) {
        let shared = self.0.upgrade();
        let wake = shared.and_then(|shared| {
            let shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
            shared.wake.clone()
        });
        if let Some(wake) = wake {
            wake();
        }
    }
}

#[derive(Default)]
struct Shared {
    mappings: Vec<Bound>,
    /// What the next thing to be touched will do from then on.
    learning: Option<Does>,
    /// The way to whatever is on, while there is a sound card.
    asks: Option<Sender<Ask>>,
    /// The song plays, so it can do things by itself.
    rolls: bool,
    news: Vec<News>,
    wake: Option<Wake>,
    /// Buttons that send how far they are, and are past half way.
    down: HashSet<Trigger>,
    /// The id of the track that keys play, unless they are mapped to something.
    track: Option<u64>,
    /// Each held key has one track per MIDI channel.
    playing: HashMap<Trigger, u64>,
    /// Keys waiting for the studio to reopen the sound card, including any it
    /// has taken out of the queue but hasn't sent yet.
    waiting: usize,
}

/// What the studio has to do itself.
pub(crate) enum News {
    Learned(Mapping),
    Do(Does),
    /// A knob that turns something in the mix is here now, from 0 to 127.
    Turned(Does, Movement),
    /// A key went down or up while the sound card was being reopened.
    Key(u64, NoteEvent, Instant),
}

impl fmt::Debug for Controller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Controller").finish_non_exhaustive()
    }
}

impl Controller {
    /// Something was touched, turned or let go.
    pub fn say(&self, midi: Midi) {
        self.say_at(midi, Instant::now());
    }

    pub(crate) fn say_at(&self, midi: Midi, when: Instant) {
        let mut shared = self.lock();
        let trigger = midi.trigger();
        let pressed = match midi {
            Midi::NoteOn { .. } => true,
            Midi::NoteOff { key, velocity, .. } => {
                // It goes up where it went down, whatever has changed since.
                if let Some(track) = shared.playing.remove(&trigger) {
                    shared.key(track, NoteEvent::Off { key, velocity }, when);
                }
                return;
            }
            Midi::Control { value: 64.., .. } => shared.down.insert(trigger),
            Midi::Control { .. } => {
                shared.down.remove(&trigger);
                false
            }
        };
        if let Some(does) = shared.learning.take() {
            shared.tell(News::Learned(Mapping { trigger, does }));
            return;
        }
        let mut mappings = shared.mappings.iter_mut();
        let mapped = mappings.find(|bound| bound.mapping.trigger == trigger);
        let Some(bound) = mapped else {
            if let (Midi::NoteOn { key, velocity, .. }, Some(track)) = (midi, shared.track) {
                let tuning = Tuning::NONE;
                let on = NoteEvent::On {
                    key,
                    velocity,
                    tuning,
                };
                // An instrument retriggers its own key. If another one
                // takes it, let go of the first at the same instant.
                if let Some(old) = shared.playing.insert(trigger, track)
                    && old != track
                {
                    shared.key(old, NoteEvent::off(key), when);
                }
                shared.key(track, on, when);
            }
            return;
        };
        let does = bound.mapping.does;
        let lane = bound.lane;
        let (ask, news) = if let Midi::Control { value, .. } = midi
            && matches!(does, Does::Volume(_) | Does::Pan(_) | Does::Turn(_))
        {
            let movement = bound.move_to(value);
            let ask = if let Some(control) = lane {
                Some(Ask::Fader(control, matches!(does, Does::Pan(_)), movement))
            } else if let Does::Turn(control) = does {
                Some(Ask::Do(Gesture::Reach {
                    control: control as usize,
                    share: f64::from(value) / 127.0,
                }))
            } else {
                None
            };
            (ask, News::Turned(does, movement))
        } else {
            if !pressed {
                return;
            }
            let action = lane.map(Gesture::Switch).or_else(|| gesture(does));
            (action.map(Ask::Do), News::Do(does))
        };
        let asks = shared.asks.as_ref().filter(|_| shared.rolls);
        let sent = ask
            .zip(asks)
            .is_some_and(|(ask, asks)| asks.send(ask).is_ok());
        if !sent {
            shared.tell(news);
        }
    }

    /// Have `wake` called whenever the studio should look, on whatever thread
    /// that happens.
    pub fn when_touched(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.lock().wake = Some(wake);
    }

    pub(crate) fn learn(&self, does: Option<Does>) {
        self.lock().learning = does;
    }

    pub(crate) fn learning(&self) -> Option<Does> {
        self.lock().learning
    }

    /// The track is known by its id, so it stays the same one whatever comes and goes
    /// around it.
    pub(crate) fn play_on(&self, track: Option<u64>) {
        self.lock().track = track;
    }

    pub(crate) fn plays_on(&self) -> Option<u64> {
        self.lock().track
    }

    /// The song has changed, and what pads do can have another place in it, or none.
    /// The show hears of the edit in the same moment, so nobody can press a pad for one
    /// version of the song and have it done to the other.
    pub(crate) fn change(
        &self,
        project: &project::Project,
        edit: Option<Ask>,
        moved: impl Fn(Does) -> Option<Does>,
    ) {
        let mut bindings: Vec<_> = project
            .mappings
            .iter()
            .map(|&m| Bound::new(project, m))
            .collect();
        let mut shared = self.lock();
        let previous: HashMap<_, _> = shared
            .mappings
            .iter()
            .filter_map(|old| {
                let position = old.previous?;
                let does = moved(old.mapping.does)?;
                Some(((old.mapping.trigger, does), position))
            })
            .collect();
        for bound in &mut bindings {
            let Mapping { trigger, does } = bound.mapping;
            bound.previous = previous.get(&(trigger, does)).copied();
        }
        shared.mappings = bindings;
        shared.learning = shared.learning.and_then(&moved);
        // Nobody has looked at these yet.
        shared.news.retain_mut(|news| {
            let does = match news {
                News::Do(does) | News::Turned(does, _) => does,
                News::Learned(mapping) => &mut mapping.does,
                News::Key(..) => return true,
            };
            let now = moved(*does);
            *does = now.unwrap_or(*does);
            now.is_some()
        });
        if let (Some(asks), Some(edit)) = (&shared.asks, edit) {
            // It is over if nobody is listening, and `look` will notice.
            let _over = asks.send(edit);
        }
    }

    /// Keys go this way from now on, or nowhere.
    pub(crate) fn plays(&self, asks: Option<Sender<Ask>>) {
        self.lock().asks = asks;
    }

    /// Whether the song plays.
    pub(crate) fn rolls(&self, rolls: bool) {
        self.lock().rolls = rolls;
    }

    /// A way to have somebody look at the studio.
    pub(crate) fn waker(&self) -> Waker {
        Waker(Arc::downgrade(&self.shared))
    }

    pub(crate) fn news(&self) -> Vec<News> {
        std::mem::take(&mut self.lock().news)
    }

    /// The studio has handled one more key, even if no stream could take it.
    pub(crate) fn sent_key(&self) {
        self.lock().waiting -= 1;
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Shared {
    fn key(&mut self, track: u64, event: NoteEvent, when: Instant) {
        if self.waiting == 0 {
            let ask = Ask::Key(track, event, when);
            let sent = self
                .asks
                .as_ref()
                .is_some_and(|asks| asks.send(ask).is_ok());
            // If the old sound card is gone, its keys are up already.
            if sent || matches!(event, NoteEvent::Off { .. }) {
                return;
            }
        }
        // A release must never arrive ahead of its press, even if the new
        // sound card is already listening.
        self.waiting += 1;
        self.tell(News::Key(track, event, when));
    }

    fn tell(&mut self, news: News) {
        self.news.push(news);
        if let Some(wake) = &self.wake {
            wake();
        }
    }
}

impl From<Does> for Command {
    fn from(does: Does) -> Self {
        match (does, gesture(does)) {
            (_, Some(gesture)) => Self::Perform(gesture),
            (Does::Capture, None) => Self::Capture,
            (Does::PlayOrStop, None) => Self::PlayOrStop,
            (_, None) => Self::Press(does),
        }
    }
}

/// What a playing song can do by itself.
const fn gesture(does: Does) -> Option<Gesture> {
    Some(match does {
        Does::PlayOrStop
        | Does::Capture
        | Does::Volume(_)
        | Does::Pan(_)
        | Does::Mute(_)
        | Does::Solo(_) => return None,
        Does::Hit(id) => Gesture::Hit(id),
        Does::LaunchScene(row) => Gesture::LaunchScene(row as usize),
        Does::LaunchSlot { track, row } => Gesture::LaunchSlot {
            track: track as usize,
            row: row as usize,
        },
        Does::StopTrack(track) => Gesture::StopTrack(track as usize),
        Does::StopAll => Gesture::StopAll,
        Does::BackToArrangement(None) => Gesture::BackToArrangement(None),
        Does::BackToArrangement(Some(track)) => Gesture::BackToArrangement(Some(track as usize)),
        Does::Turn(control) => Gesture::Switch(control as usize),
    })
}

#[cfg(test)]
mod tests {
    use touch::Velocity;

    use super::{Controller, Midi, News, NoteEvent};

    #[test]
    fn the_release_between_two_tracks_waits_for_the_first_press() {
        let keys = Controller::default();
        let on = Midi::NoteOn {
            channel: 3,
            key: 40,
            velocity: Velocity::USUAL,
        };
        keys.play_on(Some(7));
        keys.say(on);
        let first = keys.news();
        assert!(matches!(first.as_slice(), [News::Key(7, _, _)]));

        // The card is ready, but the studio has yet to send that first press.
        let (asks, asked) = std::sync::mpsc::channel();
        keys.plays(Some(asks));
        keys.say(on);
        keys.play_on(Some(5));
        keys.say(on);
        assert!(asked.try_recv().is_err());
        let queued = keys.news();
        let [
            News::Key(7, again, _),
            News::Key(7, off, up),
            News::Key(5, next, down),
        ] = queued.as_slice()
        else {
            panic!("the keys are out of order");
        };
        assert_eq!(*again, NoteEvent::on(40));
        assert_eq!(
            *off,
            NoteEvent::Off {
                key: 40,
                velocity: Velocity::NONE
            }
        );
        assert_eq!(*next, NoteEvent::on(40));
        assert_eq!(up, down);
    }
}
