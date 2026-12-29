//! Pan, mute, solo, and everything else that is turned.

mod drag;
mod lanes;
pub(crate) use lanes::{Faders, accessible};

use project::{Does, Edit, Mix, What};
use rune::{Cursor, El, Key, KeyEvent, el, row, text};
use studio::{Command, decibels, pan, tempo};
use timing::Quarters;

use crate::{
    Window,
    lane::{is_number, keyed},
    notes::beats,
    theme::{self, Theme},
    window::Stage,
};

pub(crate) const HEIGHT: f32 = 24.0;

/// Beats per minute, to a hundredth.
#[expect(clippy::cast_possible_truncation, reason = "it is at most 999")]
pub(crate) fn speed(value: f32) -> Quarters {
    let hundredths = (value * 100.0).round() as i64;
    Quarters::new(hundredths, 100).unwrap_or_default()
}

/// A track, or the whole mix.
pub(crate) type Which = Option<usize>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Knob {
    Volume,
    Pan,
    /// How much of a track another one is given.
    Send(usize),
    /// Not in the mix, and turned in the same way.
    Tempo,
    /// Something on a plugin, as a share of how far it goes.
    Control(usize),
}

impl Knob {
    /// The lowest and the highest it goes, in what it is shown in.
    const fn range(self) -> (f32, f32) {
        match self {
            Self::Volume | Self::Send(_) => (Mix::QUIETEST, Mix::LOUDEST),
            Self::Pan => (-100.0, 100.0),
            Self::Tempo => (20.0, 999.0),
            Self::Control(_) => (0.0, 1.0),
        }
    }

    /// Where pressing twice puts it.
    const fn usual(self) -> f32 {
        match self {
            Self::Volume | Self::Pan | Self::Control(_) => 0.0,
            // Nothing.
            Self::Send(_) => Mix::QUIETEST,
            Self::Tempo => 120.0,
        }
    }

    /// How far one point of pulling turns it.
    fn per_point(self, width: f32) -> f32 {
        let (low, high) = self.range();
        match self {
            Self::Volume | Self::Send(_) | Self::Pan | Self::Control(_) => (high - low) / width,
            Self::Tempo => 0.5,
        }
    }

    /// The nearest that pulling leaves it. Typing can put it between.
    fn settled(self, value: f32, fine: bool) -> f32 {
        match self {
            Self::Volume | Self::Send(_) | Self::Pan | Self::Control(_) => value,
            Self::Tempo if fine => (value * 10.0).round() / 10.0,
            Self::Tempo => value.round(),
        }
    }

    /// A speed that has been pulled this many points from where it was.
    pub(crate) fn pulled(self, before: Quarters, points: f32, fine: bool) -> Quarters {
        let by = points * self.per_point(1.0) * if fine { 0.1 } else { 1.0 };
        if by == 0.0 {
            return before;
        }
        self.within(self.settled(beats(before) + by, fine))
    }

    /// The nearest speed that can be set.
    pub(crate) fn within(self, value: f32) -> Quarters {
        let (low, high) = self.range();
        speed(value.clamp(low, high))
    }

    /// Keep ordinary shortcuts available until the player starts typing a value.
    fn accepts(self, text: &str, typed: &str) -> bool {
        is_number(text)
            || text == "−"
            || text == "+"
            || (self == Self::Pan && text.eq_ignore_ascii_case("c"))
            || (self != Self::Tempo
                && !typed.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || matches!(c, ' ' | '%' | '∞' | '×')))
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the fader is single precision"
    )]
    fn entered(self, typed: &str) -> Option<f32> {
        match self {
            Self::Volume | Self::Send(_) => {
                studio::parse_parameter(project::parameter::VOLUME, typed).map(|v| v as f32)
            }
            Self::Pan => {
                studio::parse_parameter(project::parameter::PAN, typed).map(|v| (v * 100.0) as f32)
            }
            Self::Tempo => typed.parse::<f32>().ok().filter(|v| v.is_finite()),
            Self::Control(_) => None,
        }
    }

    pub(crate) fn words(self, value: f32) -> String {
        match self {
            // Most tracks give nothing to most returns, and that needs no words.
            Self::Send(_) if value <= Mix::QUIETEST => String::new(),
            Self::Volume | Self::Send(_) => decibels(value),
            Self::Pan => pan(value / 100.0),
            Self::Tempo => tempo(speed(value)),
            // Only its plugin knows.
            Self::Control(_) => String::new(),
        }
    }

    /// How far along a value is, from 0 to 1.
    pub(crate) fn share(self, value: f32) -> f32 {
        let (low, high) = self.range();
        ((value - low) / (high - low)).clamp(0.0, 1.0)
    }
}

/// What is being turned or typed. The song has not changed yet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Turning {
    which: Which,
    knob: Knob,
    from: f32,
    value: f32,
    /// Where a control was, as its plugin counts it.
    before: Option<f64>,
    hand: Option<studio::Touch>,
    typed: String,
}

impl Window {
    /// Where something is, whatever is being done to it.
    fn set_to(&self, which: Which, knob: Knob) -> f32 {
        match knob {
            Knob::Volume => self.mix(which).volume,
            Knob::Pan => self.mix(which).pan * 100.0,
            Knob::Send(to) => self.share_to(which, to),
            // What is set is the point that is in force there, also in a ramp.
            Knob::Tempo => {
                let project = self.studio.project();
                let point = project.tempo_point_at(self.studio.position());
                beats(project.tempo_points()[point].speed)
            }
            Knob::Control(control) => {
                let value = self.studio.control_value(control);
                value.map_or(0.0, |value| self.share_of(control, value))
            }
        }
    }

    #[expect(clippy::cast_possible_truncation, reason = "it is only shown")]
    fn share_of(&self, control: usize, value: f64) -> f32 {
        self.knob(control).share(value) as f32
    }

    /// What a fader says.
    pub(crate) fn words_of(&self, which: Which, knob: Knob) -> String {
        let Knob::Control(control) = knob else {
            return knob.words(self.value(which, knob));
        };
        let turning = self.turning.as_ref();
        let turning = turning.filter(|turning| turning.knob == knob);
        let turned = turning.filter(|turning| turning.value.to_bits() != turning.from.to_bits());
        let value = match turned {
            Some(turning) => Some(self.knob(control).at(turning.value.into())),
            None => self.studio.control_value(control),
        };
        value.map_or_default(|value| self.studio.control_words(control, value))
    }

    /// Turn a control. While the song plays that is heard at once, and at rest it is an
    /// edit once it is let go.
    fn turn_control(&mut self, control: usize, value: f64, trying: bool) {
        let now = self.studio.control_value(control).map(f64::to_bits);
        if now != Some(value.to_bits()) && (!trying || self.studio.is_playing()) {
            self.act(Command::Turn { control, value });
        }
    }

    /// Arrows and typing for a control that has the focus.
    fn key_on_control(&mut self, which: Which, control: usize, key: &KeyEvent) -> bool {
        let knob = self.knob(control);
        let now = self.studio.control_value(control);
        let step = keyed(&knob, key.mods.shift);
        let share = now.map_or(0.0, |now| knob.share(now));
        let on = Knob::Control(control);
        let mut typed = self.typed(which, on).unwrap_or_default().to_owned();
        match &key.key {
            Key::Up => self.turn_control(control, knob.at(share + step), false),
            Key::Down => self.turn_control(control, knob.at(share - step), false),
            Key::Text(text) if !key.mods.cmd && on.accepts(text, &typed) => {
                typed.push_str(text);
                self.type_on(which, on, self.set_to(which, on), typed);
            }
            Key::Backspace if typed.pop().is_some() => {
                self.type_on(which, on, self.set_to(which, on), typed);
            }
            Key::Enter if !typed.is_empty() => {
                self.turning = None;
                if let Some(value) = self.studio.understand(control, &typed) {
                    self.turn_control(control, value, false);
                }
            }
            Key::Escape if !typed.is_empty() => self.turning = None,
            _ => return false,
        }
        true
    }

    pub(crate) fn value(&self, which: Which, knob: Knob) -> f32 {
        match &self.turning {
            Some(turning) if (turning.which, turning.knob) == (which, knob) => turning.value,
            _ if knob == Knob::Tempo => self.tempo_now(),
            _ => self.set_to(which, knob),
        }
    }

    /// How fast the song goes where it is. Inside a ramp it is a tenth at a time, or
    /// nobody could read it.
    fn tempo_now(&self) -> f32 {
        let (project, at) = (self.studio.project(), self.studio.position());
        let (points, now) = (project.tempo_points(), beats(self.studio.speed()));
        let point = project.tempo_point_at(at);
        if points[point].ramp && points[point].at < at && point + 1 < points.len() {
            (now * 10.0).round() / 10.0
        } else {
            now
        }
    }

    /// The same, to show while nobody turns it.
    pub(crate) fn tempo_words(&self) -> String {
        Knob::Tempo.words(self.tempo_now())
    }

    /// What is being typed for something.
    pub(crate) fn typed(&self, which: Which, knob: Knob) -> Option<&str> {
        let turning = self.turning.as_ref();
        let turning = turning.filter(|turning| (turning.which, turning.knob) == (which, knob));
        let typed = turning.map(|turning| turning.typed.as_str());
        typed.filter(|typed| !typed.is_empty())
    }

    /// Set something for good, or only for as long as it is being turned.
    fn put(&mut self, which: Which, knob: Knob, value: f32, trying: bool) {
        let (low, high) = knob.range();
        let value = value.clamp(low, high);
        if let Some(control) = self.on_fader(which, knob) {
            let value = self.on_scale(knob, value);
            return self.turn_control(control, value, trying);
        }
        let (what, value) = match knob {
            Knob::Volume => (What::VOLUME, value),
            Knob::Pan => (What::PAN, value / 100.0),
            Knob::Send(to) => return self.give(which, to, value, trying),
            // The tempo can't be tried.
            Knob::Tempo => {
                if !trying && speed(self.set_to(which, knob)) != speed(value) {
                    self.act(Command::Tempo(speed(value)));
                }
                return;
            }
            Knob::Control(_) => return,
        };
        let Some(strip) = self.studio.project().track_or_master(which) else {
            return;
        };
        let edit = Edit::set(strip.id, what, f64::from(value));
        self.act(if trying {
            Command::Try(edit)
        } else {
            Command::Edit(edit)
        });
    }

    /// Give a track a share of another one, or none at the bottom.
    fn give(&mut self, which: Which, to: usize, volume: f32, trying: bool) {
        let Some(track) = which else { return };
        let before = self.studio.project().send(track, to);
        // Deleting by destination would also delete a second send and its lane.
        let repeated = before.is_some_and(|first| {
            self.studio.project().tracks[track]
                .sends
                .iter()
                .any(|other| other.id != first.id && other.to == first.to)
        });
        let volume = Some(volume).filter(|&volume| volume > Mix::QUIETEST || repeated);
        let edit = match (before, volume) {
            (Some(send), Some(volume)) => Edit::set(send.id, What::VOLUME, f64::from(volume)),
            // Only both ends say which one to make or delete.
            _ => Edit::Send {
                track,
                to,
                volume,
                before_volume: before.is_some_and(|send| send.before_volume),
            },
        };
        // One that isn't there yet can't be tried. It is heard once it is let go.
        match (trying, before) {
            (false, _) => self.act(Command::Edit(edit)),
            (true, Some(_)) => self.act(Command::Try(edit)),
            (true, None) => {}
        }
    }

    /// Arrows and typing a number, for the fader that has the focus.
    pub(crate) fn key_on_fader(&mut self, which: Which, knob: Knob, key: &KeyEvent) -> bool {
        if self
            .turning
            .as_ref()
            .is_some_and(|turn| turn.typed.is_empty())
        {
            return key.key != Key::Escape;
        }
        if let Knob::Control(control) = knob {
            return self.key_on_control(which, control, key);
        }
        let step = if key.mods.shift { 0.1 } else { 1.0 };
        let now = self.set_to(which, knob);
        let mut typed = self.typed(which, knob).unwrap_or_default().to_owned();
        match &key.key {
            Key::Up => self.put(which, knob, now + step, false),
            Key::Down => self.put(which, knob, now - step, false),
            Key::Text(text) if !key.mods.cmd && knob.accepts(text, &typed) => {
                typed.push_str(text);
                self.type_on(which, knob, now, typed);
            }
            Key::Backspace if typed.pop().is_some() => self.type_on(which, knob, now, typed),
            Key::Enter if !typed.is_empty() => {
                self.turning = None;
                if let Some(value) = knob.entered(&typed) {
                    self.put(which, knob, value, false);
                }
            }
            Key::Escape if !typed.is_empty() => self.turning = None,
            _ => return false,
        }
        true
    }

    fn before(&self, which: Which, knob: Knob) -> Option<f64> {
        self.studio.control_value(self.on_fader(which, knob)?)
    }

    fn type_on(&mut self, which: Which, knob: Knob, value: f32, typed: String) {
        let before = self.before(which, knob);
        self.turning = Some(Turning {
            which,
            knob,
            from: value,
            value,
            before,
            hand: None,
            typed,
        });
    }
}

fn fader_name(window: &Window, which: Which, knob: Knob) -> (&'static str, String) {
    let whose = which.map_or("Mix", |track| &window.labels.tracks[track]);
    match knob {
        Knob::Volume => ("volume", format!("{whose} volume")),
        Knob::Pan => ("pan", format!("{whose} pan")),
        Knob::Send(to) => {
            let name = which.map_or_else(
                || format!("{whose} to {}", window.labels.tracks[to]),
                |from| window.labels.send(from, to),
            );
            ("send", name)
        }
        Knob::Tempo => ("tempo", "Tempo".into()),
        Knob::Control(control) => ("control", window.control_name(control)),
    }
}

/// A fader that is pulled sideways.
pub(crate) fn fader(window: &Window, which: Which, knob: Knob, width: f32, theme: &Theme) -> El {
    let project = window.studio.project();
    let value = window.value(which, knob);
    let typed = window.typed(which, knob);
    let words = typed.map_or_else(|| window.words_of(which, knob), str::to_owned);
    let (what, name) = fader_name(window, which, knob);
    let lane = window.on_fader(which, knob);
    let automated = lane.is_some() && !matches!(knob, Knob::Control(_));
    let name = if automated {
        format!("{name}, automated")
    } else {
        name
    };
    let number = which.unwrap_or(project.tracks.len());
    let key = format!("{what}-{}", window.track_id(number));
    let key = match knob {
        Knob::Send(to) => format!("{key}-{}", window.track_id(to)),
        Knob::Control(control) => format!("control-{}", window.control_id(control)),
        _ => key,
    };
    let inside = width - 2.0;
    // Volume fills up from the left, and pan reaches out from the middle.
    let at = knob.share(value) * inside;
    let (from, to) = match knob {
        Knob::Volume | Knob::Send(_) | Knob::Control(_) => (0.0, at),
        Knob::Pan => (at.min(inside / 2.0), at.max(inside / 2.0)),
        Knob::Tempo => (0.0, 0.0),
    };
    let short = which.map(|track| u32::try_from(track).unwrap_or(u32::MAX));
    let does = match knob {
        Knob::Volume => Some(Does::Volume(short)),
        Knob::Pan => Some(Does::Pan(short)),
        Knob::Control(_) | Knob::Send(_) => lane
            .and_then(|index| u32::try_from(index).ok())
            .map(Does::Turn),
        Knob::Tempo => None,
    };
    if let Some(does) = does.filter(|_| window.stage == Stage::Map) {
        return target(window, does, &key, &name, &words, width, theme);
    }
    let fill = el()
        .absolute(from, 0.0)
        .size((to - from).max(1.0), HEIGHT - 2.0)
        .fill(match knob {
            // It is the sound of this track that goes there.
            Knob::Send(_) => window.paint(which, theme).over_idle,
            _ => theme.on,
        });
    let fader = row()
        .key(key)
        .role("slider")
        .label(name)
        .a11y_value(if words.is_empty() { "Nothing" } else { &words })
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .w(width)
        .h(HEIGHT)
        .px(7.0)
        .items_center()
        .fill(theme.control)
        .border(1.0, theme.ground)
        .clip_rounded(0.0)
        .cursor(Cursor::ResizeEw)
        .children((knob != Knob::Tempo).then_some(fill));
    let (mark, shown) = short_value(window, knob, &words, typed.is_some(), theme);
    let (fader, words) = if knob == Knob::Tempo {
        (tempo_field(fader, theme), text(shown).font(theme::number()))
    } else {
        (fader, text(shown).font(theme::small()))
    };
    let words = words.color(theme.text);
    let turned = window.turning.as_ref();
    let is_free = turned.is_none_or(|turned| (turned.which, turned.knob) != (which, knob));
    let words = if knob == Knob::Tempo && typed.is_none() && is_free {
        words.live_text(&window.tempo)
    } else {
        words
    };
    // Under a track there is nothing else that says what it is.
    let called = match knob {
        Knob::Control(control) => {
            let called = project.controls[control].name.as_str();
            let called = text(called).font(theme::small()).color(theme.quiet);
            Some(called.truncate().shrink())
        }
        _ => None,
    };
    let gap = called.is_some().then(|| el().grow(1.0).min_w(6.0));
    let held = lane.is_some_and(|at| window.studio.is_held(at));
    let fader = crate::automation::held(fader, held);
    let letter = if held { "H" } else { "A" };
    accessible(fader, which, knob, value)
        .children(
            (automated || held).then(|| text(letter).w(11.0).font(theme::tiny()).color(theme.text)),
        )
        .children(mark)
        .children(called)
        .children(gap)
        .child(words)
        .on_drag(move |window: &mut Window, drag, _| window.turn(which, knob, drag, drag.dx, width))
        .on_key(move |window: &mut Window, key, _| window.key_on_fader(which, knob, key))
}

fn tempo_field(fader: El, theme: &Theme) -> El {
    fader
        .h(36.0)
        .px(3.0)
        .gap(2.0)
        .justify_center()
        .fill(theme.well)
        .hover_fill(theme.control)
        .press_fill(theme.over_control)
        .border(0.0, theme.well)
        .clip_rounded(6.0)
}

/// The full value is spoken. Leave room for the name on a narrow strip.
fn short_value<'a>(
    window: &Window,
    knob: Knob,
    words: &'a str,
    typed: bool,
    theme: &Theme,
) -> (Option<El>, &'a str) {
    if let Knob::Control(control) = knob
        && window.studio.is_inactive(control)
    {
        let number = if typed {
            words
        } else {
            words.strip_suffix(" inactive").unwrap_or(words)
        };
        (Some(crate::shape::unlinked(theme.text)), number)
    } else {
        (None, words)
    }
}

/// Something in the mix that a knob or a pad can be given.
pub(crate) fn target(
    window: &Window,
    does: Does,
    key: &str,
    name: &str,
    words: &str,
    width: f32,
    theme: &Theme,
) -> El {
    let mapped = window.mapped(does);
    let is_mapped = !mapped.is_empty();
    // There is only room for the pad's name where there is room for more than a
    // letter.
    let shown = if is_mapped && width > 30.0 {
        mapped.as_str()
    } else {
        words
    };
    let color = if is_mapped { theme.text } else { theme.quiet };
    let cell = row()
        .key(key.to_owned())
        .role("button")
        .label(name)
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .w(width)
        .h(HEIGHT)
        .px(7.0)
        .items_center()
        .fill(if is_mapped { theme.on } else { theme.control })
        .hover_fill(theme.over_control)
        .border(1.0, theme.ground)
        .child(text(shown).font(theme::small()).color(color).truncate());
    window.on_stage(cell, does, theme)
}

/// Mute or solo.
pub(crate) fn switch(window: &Window, which: Which, solo: bool, width: f32, theme: &Theme) -> El {
    let project = window.studio.project();
    let whose = which.map_or("Mix", |track| &window.labels.tracks[track]);
    let mix = window.mix(which);
    let (what, letter, on) = if solo {
        ("Solo", "S", mix.soloed)
    } else {
        ("Mute", "M", mix.muted)
    };
    let id = window.track_id(which.unwrap_or(project.tracks.len()));
    let lane = window.labels.faders.lane(id, What::MUTED);
    let automated = !solo && lane.is_some();
    let held = !solo && lane.is_some_and(|at| window.studio.is_held(at));
    let mark = if automated { ", automated" } else { "" };
    let (key, name) = (format!("{what}-{id}"), format!("{what} {whose}{mark}"));
    if window.stage == Stage::Map {
        let short = which.map(|track| u32::try_from(track).unwrap_or(u32::MAX));
        let does = match short {
            Some(track) if solo => Does::Solo(track),
            _ => Does::Mute(short),
        };
        return target(window, does, &key, &name, letter, width, theme);
    }
    crate::automation::held(row(), held)
        .key(key)
        .role("button")
        .label(name)
        .checked(on)
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .w(width)
        .h(HEIGHT)
        .items_center()
        .justify_center()
        .fill(if on { theme.text } else { theme.control })
        .hover_fill(if on { theme.quiet } else { theme.over_control })
        .border(1.0, theme.ground)
        .child(
            text(letter)
                .font(theme::label())
                .color(if on { theme.ground } else { theme.quiet }),
        )
        .children(automated.then(|| {
            text(if held { "H" } else { "A" })
                .font(theme::tiny())
                .pin(None, Some(0.0), Some(1.0), None)
                .color(if on { theme.ground } else { theme.text })
        }))
        .on_press(move |window: &mut Window| {
            if let Some(track) = which
                && solo
            {
                window.act(Command::Edit(Edit::Solo { track, on: !on }));
            } else {
                let short = which.map(|track| u32::try_from(track).unwrap_or(u32::MAX));
                window.act(Command::Press(Does::Mute(short)));
            }
        })
}

/// Says that the whole mix was louder than full scale, until it is pressed.
pub(crate) fn over(window: &Window, width: f32, theme: &Theme) -> El {
    let place = row()
        .w(width)
        .h(HEIGHT)
        .items_center()
        .justify_center()
        .border(1.0, theme.ground);
    if !window.meters.over {
        return place;
    }
    place
        .key("over")
        .role("button")
        .label("Over")
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .fill(theme.control)
        .hover_fill(theme.over_control)
        .child(text("Over").font(theme::label()).color(theme.red))
        .on_press(|window: &mut Window| window.meters.over = false)
}
