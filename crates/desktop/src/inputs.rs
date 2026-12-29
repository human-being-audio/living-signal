//! The inputs that tracks listen to: which one it is, how loud, and what is being recorded
//! of it. An input that is open can be seen in every view.

use std::{collections::HashMap, time::Instant};

use project::Mix;
use rune::{Cursor, El, Live, LiveText, Pixels, Tx, el, row, text};
use studio::{Choice, Studio, clock};
use timing::Quarters;

use crate::{
    Window,
    arrangement::ROW,
    grid::{name, small},
    mixer::Knob,
    notes::beats,
    shape,
    theme::{self, Theme},
    waves,
    window::{Menu, Stage},
};

/// So many columns stand for a beat, and so many beats are on one picture.
const FINE: usize = 16;
const LONG: usize = 16;
const COLUMNS: usize = FINE * LONG;
const ROWS: usize = 32;

/// How many decibels a level falls in a second.
const FALL: f32 = 30.0;

pub(crate) struct Ears {
    /// What there was to choose from when the list was opened.
    pub(crate) offered: Vec<Choice>,
    /// By the id of each track.
    levels: HashMap<u64, Level>,
    growing: HashMap<u64, Growing>,
    /// For how long it has been recording, in words.
    since: LiveText,
    /// Whether that is shown, or only that something listens.
    is_recording: bool,
    /// When all of that was last looked at.
    seen: Option<Instant>,
}

impl Default for Ears {
    fn default() -> Self {
        Self {
            offered: vec![],
            levels: HashMap::new(),
            growing: HashMap::new(),
            since: LiveText::new(""),
            is_recording: false,
            seen: None,
        }
    }
}

/// How loud an input is.
struct Level {
    decibels: f32,
    shown: Live<f32>,
    delay: Option<Delay>,
}

impl Default for Level {
    fn default() -> Self {
        Self {
            decibels: Mix::QUIETEST,
            shown: Live::new(0.0),
            delay: None,
        }
    }
}

/// The round trip to the speakers, rounded as it is shown. The clocks can
/// settle while everything else on screen stands still.
#[derive(PartialEq)]
pub(crate) struct Delay {
    pub(crate) ms: f64,
    pub(crate) device: Option<String>,
}

impl Delay {
    fn new((ms, device): (f64, Option<String>)) -> Self {
        let scale = if ms < 10.0 { 10.0 } else { 1.0 };
        Self {
            ms: (ms * scale).round() / scale,
            device,
        }
    }

    pub(crate) fn time(&self) -> String {
        if self.ms < 10.0 {
            format!("{:.1} ms", self.ms)
        } else {
            format!("{:.0} ms", self.ms)
        }
    }

    pub(crate) fn detail(&self) -> String {
        match &self.device {
            Some(name) => format!("{} · {name}", self.time()),
            None => self.time(),
        }
    }
}

/// What is being recorded, as it will be on the Arrangement.
struct Growing {
    from: Quarters,
    /// The column that is drawn now, counted from there.
    head: usize,
    /// How much of the last picture has gone by.
    gone: Live<f32>,
    pictures: Vec<Pixels>,
    /// What the last of them looks like.
    rgba: Vec<[u8; 4]>,
    /// The loudest in this column so far.
    loudest: f32,
}

impl Growing {
    fn new(from: Quarters) -> Self {
        Self {
            from,
            head: 0,
            gone: Live::new(0.0),
            pictures: vec![Pixels::new()],
            rgba: vec![waves::CLEAR; COLUMNS * ROWS],
            loudest: 0.0,
        }
    }

    /// Draw up to a beat, with what was the loudest since the last time. `true` if there
    /// is a new picture.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a place in a picture"
    )]
    fn grow(&mut self, to: Quarters, loudest: f32) -> bool {
        let column = (beats(to) - beats(self.from)).max(0.0) * FINE as f32;
        let whole = column as usize;
        let sheets = self.pictures.len();
        self.loudest = self.loudest.max(loudest);
        while self.head <= whole {
            let place = self.head % COLUMNS;
            if place == 0 && self.head / COLUMNS >= self.pictures.len() {
                self.pictures.push(Pixels::new());
                self.rgba.fill(waves::CLEAR);
            }
            for row in 0..ROWS {
                self.rgba[row * COLUMNS + place] = waves::CLEAR;
            }
            let up = libm::powf(self.loudest.min(1.0), 0.7);
            waves::stand(&mut self.rgba, (COLUMNS, ROWS), place, [-up, up], 1.0);
            if self.head == whole {
                break;
            }
            self.head += 1;
            self.loudest = loudest;
        }
        if let Some(last) = self.pictures.last() {
            let rgba = self.rgba.clone().into_flattened();
            last.set(COLUMNS as u32, ROWS as u32, rgba);
        }
        self.gone.set((column % COLUMNS as f32) / COLUMNS as f32);
        self.pictures.len() != sheets
    }
}

impl Ears {
    pub(crate) fn longest(&self) -> Option<&Delay> {
        self.levels
            .values()
            .filter_map(|level| level.delay.as_ref())
            .max_by(|a, b| a.ms.total_cmp(&b.ms))
    }

    /// Take in how loud every input has been. `true` if something has to be laid out again.
    pub(crate) fn see(&mut self, studio: &mut Studio) -> bool {
        let seconds = self.seen.replace(Instant::now());
        let seconds = seconds.map_or(0.0, |seen| seen.elapsed().as_secs_f32());
        let tracks = studio.project().tracks.iter().map(|track| track.id.get());
        let tracks: Vec<_> = tracks.collect();
        let place = studio.position();
        self.levels.retain(|track, _| tracks.contains(track));
        let recording = studio.recording();
        // The recorder says so a moment after it was told to begin, and by then nothing else
        // may change for a whole bar.
        let mut has_changed = recording.is_some() != self.is_recording;
        self.is_recording = recording.is_some();
        self.since.set(recording.map_or(String::new(), clock));
        for (index, id) in tracks.into_iter().enumerate() {
            let level = studio.take_input_level(index);
            if studio.listens_to(index).is_none() {
                has_changed |= self.levels.remove(&id).is_some();
                has_changed |= self.growing.remove(&id).is_some();
                continue;
            }
            let loudest = level.map_or(0.0, |[left, right]| left.max(right));
            let shown = self.levels.entry(id).or_default();
            let delay = studio.monitor_delay(index).map(Delay::new);
            if delay != shown.delay {
                shown.delay = delay;
                has_changed = true;
            }
            let now = 20.0 * libm::log10f(loudest.max(1e-6));
            shown.decibels = now.max(shown.decibels - FALL * seconds).max(Mix::QUIETEST);
            shown.shown.set(Knob::Volume.share(shown.decibels));
            if !studio.is_recorded(index) || studio.now().is_none() {
                has_changed |= self.growing.remove(&id).is_some();
                continue;
            }
            let growing = self.growing.get(&id);
            // Another pass of the loop begins again.
            if growing.is_none_or(|growing| place < growing.from || growing.is_past(place)) {
                self.growing.insert(id, Growing::new(place));
                has_changed = true;
            }
            if let Some(growing) = self.growing.get_mut(&id) {
                has_changed |= growing.grow(place, loudest);
            }
        }
        has_changed
    }
}

impl Growing {
    /// It has been further than that already.
    #[expect(clippy::cast_precision_loss, reason = "a place in a picture")]
    fn is_past(&self, place: Quarters) -> bool {
        let head = beats(self.from) + self.head as f32 / FINE as f32;
        beats(place) + 1.0 < head
    }
}

impl Window {
    /// Asking for all the inputs can take a moment, so do it only on opening.
    pub fn show_inputs(&mut self, track: usize) {
        self.inputs.offered = self.studio.choices();
        self.menu = Some(Menu::Input(track));
    }

    pub(crate) fn monitor_delay(&self, track: usize) -> Option<&Delay> {
        let id = self.studio.project().tracks.get(track)?.id.get();
        self.inputs.levels.get(&id)?.delay.as_ref()
    }

    pub(crate) fn monitors(&self) -> impl Iterator<Item = (&str, &Delay)> {
        let tracks = self.studio.project().tracks.iter().enumerate();
        tracks.filter_map(|(index, track)| Some((track.name.as_str(), self.monitor_delay(index)?)))
    }

    /// The menu and the strip report the same monitoring delay.
    pub(crate) fn monitor_state(&self, track: usize) -> String {
        let on = self.studio.is_monitoring(track);
        let mut state = String::from(if on { "On" } else { "Off" });
        if on && let Some(delay) = self.monitor_delay(track) {
            state.push_str(" · ");
            state.push_str(&delay.detail());
        }
        state
    }
}

/// What a track listens to. Pressing it lists what there is.
pub(crate) fn button(window: &Window, index: usize, width: f32, theme: &Theme) -> El {
    let track = &window.studio.project().tracks[index];
    let id = track.id.get();
    let choice = window.studio.listens_to(index);
    let is_recorded = window.studio.is_recorded(index);
    let icon = match (choice, is_recorded) {
        (Some(_), true) => shape::on(theme.red),
        (Some(_), false) => shape::input(theme.text),
        (None, _) => shape::input(theme.quiet),
    };
    let words = choice.map_or_else(|| "No input".to_owned(), Choice::name);
    let mut said = words.clone();
    if is_recorded {
        said.push_str(", recording");
    }
    let monitor = window.studio.is_monitoring(index).then(|| {
        said.push_str(", monitoring");
        if let Some(delay) = window.monitor_delay(index) {
            said.push_str(", ");
            said.push_str(&delay.detail());
        }
        // Muting takes away the color. Leave the headphones in sight.
        let paint = window.paint(Some(index), theme);
        shape::monitor(if paint == theme.hushed() {
            theme.quiet
        } else {
            paint.signal
        })
    });
    let level = window.inputs.levels.get(&id).map(|level| {
        el().absolute(0.0, 0.0)
            .size(width, 2.0)
            .origin(0.0, 0.5)
            .live_w_frac(&level.shown)
            .fill(window.paint(Some(index), theme).signal)
    });
    let is_wide = width > 60.0;
    // Keep the microphone beside the track while its wide selector is
    // open below. The two buttons have different keys and one menu.
    let twin = !is_wide && crate::grid::routing::shows(window, index);
    let key = format!("input-{}", window.track_id(index));
    let label = format!("{} input", window.labels.tracks[index]);
    let mut button = if twin {
        small(
            &format!("show-{key}"),
            &format!("Show {label}"),
            icon,
            theme,
        )
    } else {
        small(&key, &label, icon, theme)
    }
    .press_on_return()
    .gap(6.);
    if let Some(monitor) = monitor {
        button = if is_wide {
            button.px(5.0).gap(4.0)
        } else {
            button.px(2.0).gap(2.0)
        };
        button = button.hover_fill(theme.panel).child(monitor);
    }
    button
        .children(is_wide.then(|| name(&words, choice.is_some(), theme)))
        .w(width)
        .children(level)
        .a11y_value(said.as_str())
        .expanded(window.menu == Some(Menu::Input(index)))
        .on_press(move |window: &mut Window, tx: &mut Tx| {
            if twin {
                tx.scroll_into_view(key.clone());
            }
            window.show_inputs(index);
        })
}

/// Whether the inputs of the tracks have a row in the Launcher.
pub(crate) fn are_shown(window: &Window) -> bool {
    let is_editing = window.stage == Stage::Edit && window.open.is_none();
    is_editing || window.studio.is_listening()
}

/// That something listens, and for how long it has been recorded.
pub(crate) fn status(window: &Window, theme: &Theme) -> Option<El> {
    if !window.studio.is_listening() {
        return None;
    }
    let is_recording = window.studio.recording().is_some();
    let (icon, said) = if is_recording {
        (shape::on(theme.red), "Recording")
    } else {
        (shape::input(theme.text), "Listening")
    };
    let words = if is_recording {
        text("").live_text_reflow(&window.inputs.since)
    } else {
        text(said)
    };
    let status = row()
        .key("inputs")
        .role("status")
        .label(said)
        .gap(6.0)
        .items_center()
        .child(icon)
        .child(words.font(theme::label()).color(theme.text));
    Some(status)
}

/// What is being recorded for a track, on its way to become a clip.
pub(crate) fn growing(window: &Window, index: usize, beat: f32, theme: &Theme) -> Option<El> {
    let id = window.studio.project().tracks.get(index)?.id.get();
    let growing = window.inputs.growing.get(&id)?;
    // It has its color even if the track is muted, because it is heard by the input.
    let paint = theme.paint(window.studio.project().hue(index));
    #[expect(clippy::cast_precision_loss, reason = "there are a few")]
    let (wide, count) = (LONG as f32 * beat, growing.pictures.len() as f32);
    let height = ROW - 3.0;
    let sheet = |(number, picture): (usize, &Pixels)| {
        #[expect(clippy::cast_precision_loss, reason = "there are a few")]
        let left = number as f32 * wide;
        let ground = el().absolute(left, 0.0).size(wide, height).fill(paint.idle);
        let is_last = number + 1 == growing.pictures.len();
        let ground = if is_last {
            ground.origin(0.0, 0.5).live_w_frac(&growing.gone)
        } else {
            ground
        };
        let sound = el()
            .absolute(left, 0.0)
            .size(wide, height)
            .pixels(picture)
            .pixels_tint(paint.signal);
        [ground, sound]
    };
    let sheets = growing.pictures.iter().enumerate().flat_map(sheet);
    let line = el().absolute(0.0, 0.0).size(2.0, height).fill(theme.red);
    let whole = el()
        .key(format!("growing-{}", window.track_id(index)))
        .absolute(beats(growing.from) * beat, 1.0)
        .size(wide * count, height)
        .cursor(Cursor::Default)
        .a11y_hidden()
        .children(sheets)
        .child(line);
    Some(whole)
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use studio::{Command, Rehearsal};

    use super::*;

    /// How many columns of a picture have something in them, from the first on.
    fn drawn(growing: &Growing) -> usize {
        let middle = ROWS / 2 * COLUMNS;
        let row = &growing.rgba[middle..middle + COLUMNS];
        row.iter().take_while(|pixel| pixel[3] > 0).count()
    }

    #[test]
    fn a_recording_grows_with_the_song_and_goes_on_on_another_picture() {
        let beat = |beat: u32| Quarters::new(i64::from(beat), 4).unwrap();
        let mut growing = Growing::new(beat(16));
        assert!(!growing.grow(beat(16), 0.5));
        assert_eq!(drawn(&growing), 1);
        // A quarter of a beat is four columns.
        assert!(!growing.grow(beat(17), 0.5));
        assert_eq!((drawn(&growing), growing.head), (5, 4));
        assert!(growing.grow(beat(16 + 64), 0.5), "16 beats are full");
        assert_eq!((drawn(&growing), growing.pictures.len()), (1, 2));
        assert!(growing.is_past(beat(16)));
        assert!(!growing.is_past(beat(16 + 64)));
    }

    /// The recorder is a thread of its own. By the time that it says so nothing else may
    /// change for a whole bar, and the strip would go on saying `Listening`.
    #[test]
    fn a_recording_is_laid_out_as_soon_as_it_is_said() {
        let room = Rehearsal::default();
        let mut studio = Studio::new(crate::jam(), Box::new(room));
        let choice = studio.choices().first().cloned();
        assert!(choice.is_some());
        studio.act(Command::Listen { track: 0, choice });
        studio.look();
        let mut ears = Ears::default();
        ears.see(&mut studio);
        studio.act(Command::Play);
        // No sound passes, so there is nothing else to lay out.
        for _ in 0..4_000 {
            studio.look();
            let has_changed = ears.see(&mut studio);
            let is_said = studio.recording().is_some();
            assert_eq!(has_changed, is_said);
            if is_said {
                assert!(!ears.see(&mut studio), "once is enough");
                studio.act(Command::Stop);
                studio.look();
                assert!(ears.see(&mut studio), "it is over");
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("the recorder never said anything");
    }
}
