//! Sound edits stay in this window until Apply. A preview can show a
//! different piece without touching the song or creating an undo step.

mod controls;
pub(crate) mod gain;
mod panel;
mod slider;
pub(crate) mod speed;

use model::{ClipGain, SoundWindow, Speed};
use project::{Edit, SoundChange, SoundSelection, SoundSettings};
use rune::{El, Tx};
use studio::Command;

use crate::{Window, theme::Theme};

pub(crate) use controls::{duration, parse};
pub(crate) use gain::gain_label;
pub(crate) use panel::{opener, view};
pub(crate) use speed::speed_label;

const EDIT: &str = "edit-sound";
const FIRST: &str = "sound-fade-in";

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Target {
    Arrangement,
    Clip,
}

pub(crate) struct Preview {
    target: Target,
    sources: SoundSelection,
    index: usize,
    all: bool,
    settings: SoundSettings,
    typing: Option<(&'static str, String)>,
    invalid_speed: Option<String>,
    invalid_gain: Option<String>,
    gain_pull: Option<gain::Pull>,
    media: Media,
    pull: Option<speed::Pull>,
    invalid: [Option<String>; 2],
    frames: bool,
    values: Values,
    revision: crate::selection::Revision,
}

enum Media {
    Ready,
    Waiting(u64),
    Failed(String),
}

fn playing(view: SoundWindow) -> Speed {
    view.original.map_or(Speed::NORMAL, |o| o.speed)
}

struct Values {
    gain: Option<ClipGain>,
    speed: Option<Speed>,
    shown: SoundWindow,
    reverse: Option<bool>,
    fade_in: Option<u64>,
    fade_out: Option<u64>,
    changed: bool,
    problem: Option<&'static str>,
    shortest: u64,
}

fn frames(n: i64) -> u64 {
    u64::try_from(n).unwrap_or_default()
}

impl Values {
    fn new(shown: SoundWindow) -> Self {
        Self {
            gain: Some(shown.gain),
            speed: Some(playing(shown)),
            reverse: Some(shown.reverse),
            fade_in: Some(frames(shown.fade_in)),
            fade_out: Some(frames(shown.fade_out)),
            changed: false,
            problem: None,
            shortest: frames(shown.end - shown.first),
            shown,
        }
    }
}

impl Preview {
    fn piece(&self) -> &project::SoundPiece {
        &self.sources.pieces()[self.index]
    }

    fn one(&self) -> Option<usize> {
        (!self.all).then_some(self.index)
    }

    fn problem(&self) -> Option<&str> {
        self.values.problem.or(match &self.media {
            Media::Ready => None,
            Media::Waiting(_) => Some("Loading the original sound…"),
            Media::Failed(why) => Some(why),
        })
    }

    fn ready(&self) -> bool {
        self.problem().is_none() && self.values.changed
    }

    /// Ordinary clips use the converted view they already have. Ask once
    /// per file when a new speed needs its original samples.
    fn request(&mut self, studio: &mut studio::Studio) {
        self.media = Media::Ready;
        let Some(speed) = self.settings.speed.filter(|&s| s != Speed::NORMAL) else {
            return;
        };
        let ids = self
            .sources
            .pieces()
            .iter()
            .enumerate()
            .filter(|(i, p)| (self.all || self.index == *i) && playing(p.window) != speed)
            .map(|(_, p)| p.sound)
            .collect();
        self.media = match studio.prepare_originals(&ids) {
            Ok(true) => Media::Ready,
            Ok(false) => Media::Waiting(studio.news()),
            Err(why) => Media::Failed(format!("Cannot change speed. {why}")),
        };
    }

    fn refresh(&mut self) {
        let first = self.piece().window;
        let preview = self.sources.preview(self.index, self.settings);
        let mut state = Values::new(preview.unwrap_or(first));
        state.shortest = u64::MAX;
        for (i, p) in self.sources.pieces().iter().enumerate() {
            if !self.all && self.index != i {
                continue;
            }
            let next = match self.sources.preview(i, self.settings) {
                Ok(next) => next,
                Err(why) => {
                    let dry = SoundSettings {
                        fade_in: Some(0),
                        fade_out: Some(0),
                        ..self.settings
                    };
                    if let Ok(next) = self.sources.preview(i, dry) {
                        state
                            .problem
                            .get_or_insert("Keep both fades inside the sound, without overlap.");
                        state.shortest = state.shortest.min(frames(next.end - next.first));
                    } else {
                        state.problem = Some(why);
                        state.shortest = state.shortest.min(frames(p.window.end - p.window.first));
                    }
                    continue;
                }
            };
            state.shortest = state.shortest.min(frames(next.end - next.first));
            state.changed |= next != p.window;
            state.gain = state.gain.filter(|&v| v == next.gain);
            state.speed = state.speed.filter(|&v| v == playing(next));
            state.reverse = state.reverse.filter(|&v| v == next.reverse);
            state.fade_in = state.fade_in.filter(|&v| v == frames(next.fade_in));
            state.fade_out = state.fade_out.filter(|&v| v == frames(next.fade_out));
        }
        if self.invalid.iter().any(Option::is_some) {
            state.problem = Some("Enter whole frames or up to three decimals in ms.");
        }
        if self.invalid_speed.is_some() {
            state.problem = Some("Enter 50 to 200 percent or a ratio from 1/2 to 2/1.");
        }
        if self.invalid_gain.is_some() {
            state.problem = Some("Enter −60 to +6 dB with up to one decimal place.");
        }
        if state.problem.is_some() {
            state.gain = self.settings.gain.or(state.gain);
            state.fade_in = self.settings.fade_in.or(state.fade_in);
            state.fade_out = self.settings.fade_out.or(state.fade_out);
            state.speed = self.settings.speed.or(state.speed);
            state.reverse = self.settings.reverse.or(state.reverse);
        }
        self.values = state;
    }

    fn update(&mut self, change: impl FnOnce(&mut Self)) {
        self.typing = None;
        change(self);
        self.refresh();
    }

    fn current(&self, window: &Window) -> bool {
        self.revision == window.revision()
            && (self.target != Target::Clip
                || window
                    .open
                    .as_ref()
                    .is_some_and(|o| o.clip == self.piece().clip))
    }
}

impl Target {
    fn anchor(self) -> &'static str {
        match self {
            Self::Arrangement => "clip-actions",
            Self::Clip => EDIT,
        }
    }
    fn sounds(self, window: &Window) -> Result<SoundSelection, &'static str> {
        let studio = &window.studio;
        let project = studio.project();
        let rate = studio.sample_rate();
        match self {
            Self::Arrangement => project.selected_sounds(&window.arranged.selected, rate),
            Self::Clip => {
                project.clip_sounds(window.open.as_ref().ok_or("Open a clip")?.clip, rate)
            }
        }
    }
    pub(crate) fn commit(self, window: &mut Window, edit: Result<Edit, &'static str>) {
        match edit {
            Err(why) => window.studio.report(why.into()),
            Ok(edit) => match self {
                Self::Arrangement => window.edit_group(edit),
                Self::Clip => window.act(Command::Edit(edit)),
            },
        }
    }

    pub(crate) fn reverse(self, window: &mut Window) {
        let edit = self
            .sounds(window)
            .and_then(|sources| sources.edit(None, SoundChange::Reverse));
        self.commit(window, edit);
    }

    fn prepare(self, window: &Window) -> Result<Preview, &'static str> {
        let sources = self.sounds(window)?;
        let values = Values::new(sources.pieces()[0].window);
        let mut panel = Preview {
            sources,
            values,
            target: self,
            index: 0,
            all: true,
            settings: SoundSettings::default(),
            typing: None,
            invalid_speed: None,
            invalid_gain: None,
            gain_pull: None,
            media: Media::Ready,
            pull: None,
            invalid: [None, None],
            frames: false,
            revision: window.revision(),
        };
        panel.refresh();
        Ok(panel)
    }
    pub(crate) fn show(self, window: &mut Window, tx: &mut Tx) {
        match self.prepare(window) {
            Ok(preview) => {
                window.sound_edits = Some(preview);
                tx.focus(FIRST, true);
            }
            Err(why) => window.studio.report(why.into()),
        }
    }
}

impl Window {
    /// Preview edits in the open clip, leaving its sound unchanged.
    pub fn show_sound_edits(&mut self, settings: SoundSettings) {
        if let Ok(mut preview) = Target::Clip.prepare(self) {
            preview.update(|p| p.settings = settings);
            preview.request(&mut self.studio);
            self.sound_edits = Some(preview);
        }
    }

    pub(crate) fn tidy_sound_edits(&mut self) {
        if self.sound_edits.as_ref().is_some_and(|p| !p.current(self)) {
            self.sound_edits = None;
        } else if let Some(p) = &mut self.sound_edits
            && let Media::Waiting(seen) = p.media
            && seen != self.studio.news()
        {
            p.request(&mut self.studio);
        }
    }
}

pub(crate) fn close(window: &mut Window, tx: &mut Tx) {
    if let Some(preview) = window.sound_edits.take() {
        tx.focus(preview.target.anchor(), true);
    }
}

fn apply(window: &mut Window, tx: &mut Tx) {
    let Some(p) = window.sound_edits.as_ref() else {
        return;
    };
    if !p.ready() || !p.current(window) {
        return;
    }
    let edit = p.sources.edit(p.one(), SoundChange::Set(p.settings));
    let target = p.target;
    close(window, tx);
    target.commit(window, edit);
}
