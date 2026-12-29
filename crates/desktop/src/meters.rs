//! How loud each track is, and the mix, with the fader of its volume inside it.

mod scale;

use project::{Does, Mix};
use rune::{Cursor, Drag, El, Live, el, text};

use crate::{
    Window,
    mixer::{Knob, Which, target},
    theme::{self, Paint, Theme},
    window::Stage,
};

/// How fast a meter falls, in decibels a second.
const FALL: f32 = 30.0;

/// How many seconds the loudest stays marked before that falls too.
const HOLD: f32 = 1.2;

/// How wide the meter of one side is, and where the first begins.
const SIDE: f32 = 13.0;
const LEFT: f32 = 8.0;

/// What is left free above and below a meter.
const EDGE: f32 = 7.0;

/// The places on the scale that are marked.
const MARKS: [i8; 5] = [0, -12, -24, -36, -48];

/// The meters, which fall slowly enough to be read.
#[derive(Default)]
pub(crate) struct Meters {
    all: Vec<Meter>,
    /// The whole mix has been louder than full scale.
    pub(crate) over: bool,
}

struct Meter {
    /// In decibels.
    levels: [f32; 2],
    /// How far each reaches up to full scale, and beyond that.
    shown: [Live<f32>; 2],
    beyond: [Live<f32>; 2],
    /// The loudest lately, and for how many seconds it has been.
    peak: f32,
    age: f32,
    /// How far up the meter that is, whatever its height.
    marked: Live<f32>,
}

impl Default for Meter {
    fn default() -> Self {
        let none = || [Live::new(0.0), Live::new(0.0)];
        Self {
            levels: [Mix::QUIETEST; 2],
            shown: none(),
            beyond: none(),
            peak: Mix::QUIETEST,
            age: 0.0,
            marked: Live::new(0.0),
        }
    }
}

impl Meter {
    fn see(&mut self, levels: [f32; 2], seconds: f32) {
        let full = Knob::Volume.share(0.0);
        for (side, level) in levels.into_iter().enumerate() {
            let level = 20.0 * libm::log10f(level.max(1e-6));
            let held = &mut self.levels[side];
            *held = level.max(*held - FALL * seconds).max(Mix::QUIETEST);
            let share = Knob::Volume.share(*held);
            self.shown[side].set((share / full).min(1.0));
            self.beyond[side].set(((share - full) / (1.0 - full)).max(0.0));
        }
        let level = self.levels[0].max(self.levels[1]);
        self.age += seconds;
        if level >= self.peak {
            (self.peak, self.age) = (level, 0.0);
        } else if self.age > HOLD {
            self.peak = (self.peak - FALL * seconds).max(level);
        }
        self.marked.set(Knob::Volume.share(self.peak));
    }

    fn is_falling(&self) -> bool {
        // The peak follows the louder side and falls last.
        self.peak > Mix::QUIETEST
    }

    fn mark(&self, (width, height): (f32, f32), theme: &Theme) -> El {
        el().absolute(0.0, 0.0)
            .size(width, height)
            .origin(0.5, 1.0)
            .live_h_frac(&self.marked)
            .border_sides([2.0, 0.0, 0.0, 0.0], theme.text)
    }
}

impl Meters {
    /// Take in how loud everything was, some seconds after the last time.
    pub(crate) fn see(&mut self, levels: &[[f32; 2]], seconds: f32) {
        self.all.resize_with(levels.len(), Meter::default);
        for (meter, &levels) in self.all.iter_mut().zip(levels) {
            meter.see(levels, seconds);
        }
        if let Some([left, right]) = levels.last() {
            self.over |= left.max(*right) > 1.0;
        }
    }

    /// Tracks have come, gone or changed places. Every meter goes with its own, from
    /// where it was.
    pub(crate) fn follow(&mut self, was: impl Iterator<Item = Option<usize>>) {
        let all = std::mem::take(&mut self.all).into_iter();
        let mut all: Vec<_> = all.map(Some).collect();
        let own = was.map(|was| was.and_then(|was| all.get_mut(was)?.take()));
        self.all = own.map(Option::unwrap_or_default).collect();
    }

    /// Whether any of them is on its way down.
    pub(crate) fn are_falling(&self) -> bool {
        self.all.iter().any(Meter::is_falling)
    }

    /// How loud something is, in decibels.
    #[cfg(test)]
    pub(crate) fn level(&self, number: usize) -> Option<[f32; 2]> {
        self.all.get(number).map(|meter| meter.levels)
    }

    /// Both sides of a meter, one beside the other.
    pub(crate) fn view(
        &self,
        number: usize,
        (side, height): (f32, f32),
        paint: Paint,
        theme: &Theme,
    ) -> El {
        let whole = el()
            .size(side * 2.0 + 1.0, height)
            .fill(theme.well)
            .clip_rounded(0.0)
            .a11y_hidden();
        let Some(meter) = self.all.get(number) else {
            return whole;
        };
        let full = (Knob::Volume.share(0.0) * height).round();
        let bar = |place: usize, live: &Live<f32>, (top, height), color| {
            let left = if place == 0 { 0.0 } else { side + 1.0 };
            el().absolute(left, top)
                .size(side, height)
                .origin(0.5, 1.0)
                .live_h_frac(live)
                .fill(color)
        };
        let mark = meter.mark((side * 2.0 + 1.0, height), theme);
        let shown = meter.shown.iter().enumerate();
        let shown =
            shown.map(|(place, live)| bar(place, live, (height - full, full), paint.signal));
        let beyond = meter.beyond.iter().enumerate();
        let beyond = beyond.map(|(place, live)| bar(place, live, (0.0, height - full), theme.red));
        whole.children(shown).children(beyond).child(mark)
    }
}

/// Keep zero and every tick. Halve the labels until each has its own line.
fn labels(inside: f32) -> impl Iterator<Item = i8> {
    let distance = |db| (Knob::Volume.share(0.0) - Knob::Volume.share(db)) * inside;
    let step = [1, 2, 4]
        .into_iter()
        .find(|&step| distance(f32::from(MARKS[step])) >= 14.0)
        .unwrap_or(MARKS.len());
    MARKS.into_iter().step_by(step)
}

/// The volume of a track, or of the mix: a meter with a scale, and across both of them the
/// fader. It is pulled up and down.
pub(crate) fn strip(
    window: &Window,
    which: Which,
    (width, height): (f32, f32),
    theme: &Theme,
) -> El {
    let project = window.studio.project();
    let whose = which.map_or("Mix", |track| &window.labels.tracks[track]);
    let knob = Knob::Volume;
    let (value, typed) = (window.value(which, knob), window.typed(which, knob));
    let words = typed.map_or_else(|| window.words_of(which, knob), str::to_owned);
    let number = which.unwrap_or(project.tracks.len());
    let key = format!("volume-{}", window.track_id(number));
    let lane = window.on_fader(which, knob);
    let automated = lane.is_some();
    let held = lane.is_some_and(|at| window.studio.is_held(at));
    let mark = if automated { ", automated" } else { "" };
    let name = format!("{whose} volume{mark}");
    if window.stage == Stage::Map {
        let short = which.map(|track| u32::try_from(track).unwrap_or(u32::MAX));
        let does = Does::Volume(short);
        return target(window, does, &key, &name, &words, width, theme).h(height);
    }
    let inside = height - 2.0 * EDGE;
    let paint = window.paint(which, theme);
    let slider = el()
        .key(key)
        .role("slider")
        .label(name)
        .a11y_value(words.as_str())
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .size(width, height)
        .fill(theme.panel)
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.ground)
        .cursor(Cursor::ResizeNs);
    let slider = if theme.look == theme::Look::Original {
        original(
            slider,
            &window.meters,
            number,
            inside,
            value,
            &words,
            (paint, theme),
        )
    } else {
        let scale = scale::Scale::new(width, theme);
        let meter = window
            .meters
            .view(number, (scale.side, inside), paint, theme);
        slider.child(scale.face(meter, inside, value, &words, theme))
    };
    let slider = slider.children(automated.then(|| {
        let mark = text(if held { "H" } else { "A" })
            .font(theme::tiny())
            .color(theme.text);
        if theme.indexed {
            mark.absolute(40., (inside * 0.5).round())
        } else {
            mark.pin(None, Some(6.0), Some(8.0), None)
        }
    }));
    let slider = crate::automation::held(slider, held);
    crate::mixer::accessible(slider, which, knob, value)
        .on_drag(move |window: &mut Window, drag: &mut Drag, _| {
            window.turn(which, knob, drag, -drag.dy, inside);
        })
        .on_key(move |window: &mut Window, key, _| window.key_on_fader(which, knob, key))
}

fn original(
    slider: El,
    meters: &Meters,
    number: usize,
    inside: f32,
    value: f32,
    words: &str,
    (paint, theme): (Paint, &Theme),
) -> El {
    let knob = Knob::Volume;
    let place = |value: f32| EDGE + (1.0 - knob.share(value)) * inside;
    let scale = labels(inside).map(|mark| {
        let words = text(mark.unsigned_abs().to_string())
            .font(theme::tiny())
            .color(theme.quiet);
        el().absolute(LEFT + 2.0 * SIDE + 12.0, place(mark.into()) - 7.0)
            .h(14.0)
            .child(words)
    });
    let ticks = MARKS.into_iter().map(|mark| {
        el().absolute(LEFT + 2.0 * SIDE + 4.0, place(mark.into()).round())
            .size(5.0, 1.0)
            .fill(theme.line)
    });
    let meter = meters.view(number, (SIDE, inside), paint, theme);
    // It reaches over both sides, so that it can be seen in front of a full meter.
    let cap = el()
        .absolute(LEFT - 4.0, (place(value) - 2.5).round())
        .size(2.0 * SIDE + 9.0, 5.0)
        .radius(1.5)
        .fill(theme.text)
        .border(1.0, theme.ground);
    let shown =
        text(words)
            .font(theme::small())
            .color(theme.text)
            .pin(None, None, Some(8.0), Some(5.0));
    slider
        .child(el().absolute(LEFT, EDGE).child(meter))
        .children(ticks)
        .children(scale)
        .child(cap)
        .child(shown)
}
#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;

    #[test]
    fn scale_labels_have_room_even_on_a_short_strip() {
        let shown = |inside| labels(inside).collect::<Vec<_>>();
        assert_eq!(shown(12.0), [0]);
        assert_eq!(shown(26.0), [0, -48]);
        assert_eq!(shown(52.0), [0, -24, -48]);
        assert_eq!(shown(95.0), [0, -12, -24, -36, -48]);
    }

    #[test]
    fn the_peak_is_at_the_same_level_on_every_size_of_meter() {
        let mut meters = Meters::default();
        meters.see(&[[0.0; 2]], 0.0);
        let mut screen = Runtime::new(
            meters,
            |meters, _| {
                let theme = Theme::of(true);
                let mark = |height| meters.all[0].mark((11.0, height), &theme);
                el().size(11.0, 132.0)
                    .child(mark(34.0).key("transport"))
                    .child(mark(47.0).key("arrangement"))
                    .child(mark(132.0).key("launcher"))
            },
            (11.0, 132.0),
            Env::new(true, 2.0),
        );
        screen.frame(0.0);
        // Halfway between -60 and +6 dB, after the meters have been drawn.
        let level = libm::powf(10.0, -27.0 / 20.0);
        screen.state.see(&[[level, 0.0]], 0.1);
        screen.frame(0.1);
        for (key, y) in [
            ("transport", 17.0_f32),
            ("arrangement", 23.5),
            ("launcher", 66.0),
        ] {
            let (bounds, _) = screen.presented(key).unwrap();
            assert_eq!(bounds[1].to_bits(), y.to_bits(), "{key}: {bounds:?}");
        }
    }

    #[test]
    fn the_window_keeps_waking_until_the_peak_has_fallen_too() {
        let mut meters = Meters::default();
        meters.see(&[[1.0, 0.0]], 0.0);
        for _ in 0..20 {
            meters.see(&[[0.0; 2]], 0.1);
        }
        assert_eq!(meters.level(0), Some([-60.0; 2]));
        assert!(meters.are_falling());
        for _ in 0..20 {
            meters.see(&[[0.0; 2]], 0.1);
        }
        assert!(!meters.are_falling());
    }
}
