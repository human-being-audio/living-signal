//! How a lane looks.

use std::collections::HashMap;
use std::fmt::Write as _;

use project::{Edit, Placement};
use rune::{Cursor, El, Key, LineCap, Phase, Shape, canvas, col, el, row, text};
use studio::{Command, Setting, exact_point};

use super::{Change, Dot, Lane, pulled::GRIP, small};
use crate::{
    Window,
    arrangement::HEADER,
    notes::beats,
    shape,
    theme::{self, Theme},
    transport::{button, word},
};

/// How high the lane of the tempo is with only one, and any with more to draw.
const FLAT: f32 = 18.0;
pub(crate) const DRAWN: f32 = 40.0;

/// Where the fastest and the slowest tempo are drawn, under their numbers.
const TOP: f32 = 19.0;
const BOTTOM: f32 = 36.0;

/// Room above and below a control that is turned all the way.
pub(super) const EDGE: f32 = 4.0;

const BEFORE: f32 = 4.0;
const RAMP: f32 = 16.0;

/// Pieces that a ramp is drawn in. It is slightly bent.
const PIECES: u8 = 16;

/// How high the lane of the tempo is. With nothing to draw it only says how fast the
/// song goes.
pub(crate) fn height(window: &Window) -> f32 {
    if window.studio.project().tempo_points().len() > 1 {
        DRAWN
    } else {
        FLAT
    }
}

/// Where each speed is drawn: the fastest at the top, and the slowest at the bottom.
fn scale(dots: &[Dot]) -> impl Fn(f64) -> f32 + use<> {
    let speeds = dots.iter().map(|dot| small(dot.value));
    let (low, high) = speeds.fold((f32::MAX, 0.0_f32), |(low, high), speed| {
        (low.min(speed), high.max(speed))
    });
    // What differs by next to nothing should not look like more.
    let least = high * 0.1;
    let middle = f32::midpoint(low, high);
    let reach = (high - low).max(least) / 2.0;
    move |speed| {
        let share = (small(speed) - middle) / reach.max(0.1);
        f32::midpoint(TOP, BOTTOM) - share * (BOTTOM - TOP) / 2.0
    }
}

/// Where each value of a control is drawn: as far up as it is turned.
fn turned(knob: &Setting, value: f64) -> f32 {
    let share = small(knob.share(value));
    (DRAWN - EDGE) - share * 2.0_f32.mul_add(-EDGE, DRAWN)
}

/// The points as a line. In the lane of the tempo it is bent: a ramp is even in time,
/// so the square of the speed grows evenly with the beat.
pub(super) fn line(
    dots: &[Dot],
    y: &dyn Fn(f64) -> f32,
    (is_bent, width, beat): (bool, f32, f32),
) -> String {
    let mut line = String::new();
    let ends = dots.iter().skip(1).map(Some).chain([None]);
    for (index, (dot, next)) in dots.iter().zip(ends).enumerate() {
        let (x, from) = (beats(dot.at) * beat, dot.value);
        // Writing to text can't fail.
        let to = if index == 0 { "M" } else { "L" };
        let _always = write!(line, "{to}{x} {} ", y(from));
        let Some(next) = next else {
            let _always = write!(line, "H{} ", width.max(x));
            break;
        };
        let (end, then) = (beats(next.at) * beat, next.value);
        if !dot.goes {
            let _always = write!(line, "H{end} ");
        } else if is_bent {
            for piece in 1..=PIECES {
                let share = f32::from(piece) / f32::from(PIECES);
                let squares = [from * from, then * then];
                let square = (squares[1] - squares[0]).mul_add(share.into(), squares[0]);
                let x = (end - x).mul_add(share, x);
                let _always = write!(line, "L{x} {} ", y(square.max(0.0).sqrt()));
            }
        }
    }
    line
}

/// How much room some words need.
fn room(words: &str) -> f32 {
    let letters = u8::try_from(words.chars().count()).unwrap_or(u8::MAX);
    f32::from(letters).mul_add(7.0, BEFORE + 6.0)
}

/// The ruler and the tempo under it, which stay in sight.
pub(crate) fn under(ruler: El, window: &Window, width: f32, theme: &Theme) -> El {
    let height = height(window);
    // The points say what they are about.
    let name = word("Tempo", theme).a11y_hidden();
    let tempo = row()
        .h(height)
        .fill(theme.ground)
        .border_sides([1.0, 0.0, 1.0, 0.0], theme.line)
        .child(corner(height, theme).child(name))
        .child(lane(window, Lane::Tempo, (width, height), theme));
    col().sticky_top(0.0).child(ruler).child(tempo)
}

fn corner(height: f32, theme: &Theme) -> El {
    row()
        .w(HEADER)
        .h(height)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .sticky_left(0.0)
        .fill(theme.ground)
}

/// The lane of a control, with its name and where it is in front.
/// Brackets line up with the clip edges above. A single drawing holds
/// every selected interval. The line and points stay where they play
/// until the gesture is committed.
fn brackets(clips: &[(usize, Placement)], beat: f32, width: f32, theme: &Theme) -> El {
    let mut path = String::new();
    let low = DRAWN - 2.5;
    for (_, p) in clips {
        let left = beats(p.at) * beat;
        let right = beats(p.length).mul_add(beat, left);
        let end = (right - left).min(3.0);
        let _always = write!(
            path,
            "M{left} 7 V1 H{right} V7 M{left} {low} h{end} M{right} {low} h-{end} "
        );
    }
    let outline = Shape::new().stroke_svg(&path, 1.5, LineCap::Butt, theme.quiet);
    canvas(outline)
        .absolute(0.0, 0.0)
        .size(width, DRAWN)
        .a11y_hidden()
}

pub(crate) fn control(
    window: &Window,
    control: usize,
    width: f32,
    clips: &[(usize, Placement)],
    theme: &Theme,
) -> El {
    let studio = &window.studio;
    let project = studio.project();
    let on = &project.controls[control];
    let id = on.id;
    let called = window.control_name(control);
    // Those of the mix are under no track that says whose they are.
    let place = project.part_at(on.turns.part);
    let shown = if place.is_some_and(|(track, _)| track < project.tracks.len()) {
        &on.name
    } else {
        &called
    };
    let value = studio.control_value(control);
    let value = value.map_or_default(|value| studio.control_words(control, value));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(shown.as_str())
                .font(theme::label())
                .color(theme.text)
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .items_center()
                .gap(3.0)
                .child(
                    text(value.as_str())
                        .grow(1.0)
                        .min_w(0.0)
                        .font(theme::small())
                        .color(theme.quiet)
                        .truncate(),
                )
                .child(crate::automation::mode(window, control, theme)),
        );
    let delete = button(
        &format!("delete-lane-{}", window.control_id(control)),
        &format!("Delete lane of {called}"),
        theme,
    )
    .px(6.0)
    .h(20.0)
    .child(shape::close(theme.quiet))
    .on_press(move |window: &mut Window| {
        window.act(Command::Edit(Edit::RemoveControl(id)));
    });
    let mut points = lane(window, Lane::Control(control), (width, DRAWN), theme);
    if window.arranged.follows_clips && !clips.is_empty() && !on.steps.is_empty() {
        let n = clips.len();
        let noun = if n == 1 { "clip" } else { "clips" };
        points = points
            .description(format!("Automation follows {n} selected {noun}"))
            .child(brackets(clips, window.arranged.beat(), width, theme));
    }
    row()
        .key(format!("row-{}", window.control_id(control)))
        .h(DRAWN)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
        .child(corner(DRAWN, theme).gap(4.0).child(words).child(delete))
        .child(points)
}

pub(super) fn lane(window: &Window, whose: Lane, (width, height): (f32, f32), theme: &Theme) -> El {
    let (dots, beat) = (window.dots(whose), window.arranged.beat());
    let (name, knob) = match whose {
        Lane::Tempo => ("Tempo".to_owned(), None),
        Lane::Control(control) => {
            let knob = window.knob(control);
            (window.control_name(control), Some(knob))
        }
    };
    let mut lane = el()
        .key(whose.key(window))
        .role("group")
        .label(format!("{name} points"))
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .size(width, height)
        .hit()
        .on_drag(move |window: &mut Window, drag, tx| {
            if drag.phase == Phase::Down && drag.clicks == 2 {
                let (snap, meters) = (
                    window.pointer_snap(drag.press_mods.alt),
                    window.studio.meters(),
                );
                let at = snap.nearest(meters, drag.x / beat);
                let value = match whose {
                    // It is at the speed that the song has there.
                    Lane::Tempo => None,
                    Lane::Control(control) => {
                        let up = (height - EDGE - drag.y) / 2.0_f32.mul_add(-EDGE, height);
                        Some(window.knob(control).at(up.into()))
                    }
                };
                window.add_point(whose, at, value, tx);
            }
        })
        .on_key(move |window: &mut Window, key, tx| {
            let is_done = key.key == Key::Enter;
            if is_done {
                window.add_point(whose, window.studio.start(), None, tx);
            }
            is_done
        });
    let speeds = scale(&dots);
    let y = |value: f64| match &knob {
        Some(knob) => turned(knob, value),
        None => speeds(value),
    };
    if dots.len() > 1 || (knob.is_some() && !dots.is_empty()) {
        let along = line(&dots, &y, (knob.is_none(), width, beat));
        // A control that has no lane before its first point is up to its plugin.
        let from = dots.first().map_or(0.0, |first| beats(first.at) * beat);
        let under = format!("{along}V{height} H{from} Z");
        let track = match whose {
            Lane::Tempo => None,
            Lane::Control(control) => {
                let project = window.studio.project();
                let place = project.part_at(project.controls[control].turns.part);
                place.map(|(track, _)| track)
            }
        };
        let paint = window.paint(track, theme);
        let drawn = Shape::new().fill_svg(&under, paint.idle).stroke_svg(
            &along,
            1.5,
            LineCap::Butt,
            paint.drawn,
        );
        let drawn = canvas(drawn).absolute(0.0, 0.0);
        lane = lane.child(drawn.size(width, height).a11y_hidden());
    }
    let mut called = HashMap::new();
    for (index, one) in dots.iter().enumerate() {
        let next = dots.get(index + 1);
        let mut place = exact_point(one.at, window.studio.meters());
        let count: &mut u32 = called.entry(place.clone()).or_default();
        *count += 1;
        if *count > 1 {
            let _always = write!(place, ", {count}");
        }
        let is_drawn = knob.is_some() || dots.len() > 1;
        let shown = Shown {
            lane: whose,
            name: &name,
            index,
            place,
            x: beats(one.at) * beat,
            next: next.map(|next| beats(next.at) * beat),
            dot: is_drawn.then(|| y(one.value)),
            height,
        };
        lane = lane.children(shown.view(window, one, theme));
    }
    lane
}

/// A point as it is drawn.
struct Shown<'a> {
    lane: Lane,
    /// What it is a point of.
    name: &'a str,
    index: usize,
    /// Where it is, in words that no other has.
    place: String,
    x: f32,
    next: Option<f32>,
    /// How high its value is, if there is anything to compare it with.
    dot: Option<f32>,
    height: f32,
}

impl Shown<'_> {
    /// The mark, and the button that says what happens up to the next one, if there is
    /// room for that.
    fn view(&self, window: &Window, one: &Dot, theme: &Theme) -> Vec<El> {
        let Self {
            lane,
            name,
            index,
            place,
            x,
            next,
            dot,
            height,
        } = self;
        let (lane, index, x) = (*lane, *index, *x);
        let pulled = window.pulled(lane);
        let pulled = pulled.filter(|pulled| pulled.point == index);
        let typed = pulled.map(|pulled| pulled.typed.as_str());
        let typed = typed.filter(|typed| !typed.is_empty());
        let words = typed.map_or_else(|| window.read(lane, one.value), str::to_owned);
        let free = next.map_or(f32::MAX, |next| next - x);
        let button = if next.is_some() { RAMP } else { 0.0 };
        // Where it is narrow the number of a tempo is enough to look at.
        let drawn = if lane != Lane::Tempo || room(&words) + button <= free {
            words.as_str()
        } else {
            words.trim_end_matches(" BPM")
        };
        // The line of a control goes where its words would be, so only the one that is
        // being changed says what it is. It does so even where that covers others.
        let is_said = pulled.is_some() || (lane == Lane::Tempo && room(drawn) <= free);
        let wide = if is_said { room(drawn) } else { GRIP };
        let stem = el()
            .absolute(BEFORE, 0.0)
            .size(1.0, dot.unwrap_or(*height))
            .fill(theme.quiet);
        let stem = (lane == Lane::Tempo).then_some(stem);
        let size = if lane == Lane::Tempo { 5.0 } else { 6.0 };
        let dot = dot.map(|y| {
            el().absolute(BEFORE + 0.5 - size / 2.0, y - size / 2.0)
                .size(size, size)
                .fill(theme.text)
        });
        let said = is_said.then(|| {
            text(drawn)
                .absolute(BEFORE + 4.0, 1.0)
                .font(theme::small())
                .color(theme.text)
        });
        // A name in front, as for everything else that a track has.
        let mark = el()
            .key(lane.mark(index, window))
            .role("slider")
            .label(format!("{name} at {place}"))
            .a11y_value(words.as_str())
            .focusable(true)
            .focus_ring(1.5, -1.0, theme.text)
            .absolute(x - BEFORE, 0.0)
            .size(wide.min(free.max(GRIP)), *height)
            .cursor(Cursor::Move)
            .children(stem)
            .children(dot)
            .children(said)
            .on_drag(move |window: &mut Window, drag, tx| {
                window.pull_point(lane, index, drag, tx);
            })
            .on_key(move |window: &mut Window, key, tx| window.key_on_point(lane, index, key, tx));
        let has_room = next.is_some() && wide + RAMP <= free && (is_said || lane != Lane::Tempo);
        let ramp = has_room.then(|| {
            let called = match lane {
                Lane::Tempo => format!("Ramp from {place}"),
                Lane::Control(_) => format!("{name} line from {place}"),
            };
            // It stays out of the way of a line that is high up.
            let is_high = lane != Lane::Tempo && self.dot.is_some_and(|y| y < DRAWN / 2.0);
            let y = if is_high { DRAWN - FLAT + 2.0 } else { 1.0 };
            let at = (x - BEFORE + wide, y);
            ramp((lane, index), &called, one.goes, at, theme).key(lane.ramp(index, window))
        });
        [Some(mark), ramp].into_iter().flatten().collect()
    }
}

/// Whether it goes evenly to the next point, or holds.
pub(super) fn ramp(
    (lane, point): (Lane, usize),
    called: &str,
    goes: bool,
    (x, y): (f32, f32),
    theme: &Theme,
) -> El {
    let mark = if goes {
        shape::ramp(theme.text)
    } else {
        shape::hold(theme.quiet)
    };
    row()
        .role("button")
        .label(called)
        .checked(goes)
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .absolute(x, y)
        .size(RAMP, FLAT - 3.0)
        .items_center()
        .justify_center()
        .radius(2.0)
        .fill(if goes { theme.on } else { theme.control })
        .hover_fill(theme.over_control)
        .child(mark)
        .on_press(move |window: &mut Window| {
            window.change_lane(lane, Change::Go { point, goes: !goes });
        })
}

#[cfg(test)]
mod tests {
    use timing::Quarters;

    use super::*;

    fn q(top: i64, bottom: u32) -> Quarters {
        Quarters::new(top, bottom).unwrap()
    }

    /// The numbers of a drawn line, two for each place after the first.
    fn drawn(line: &str) -> Vec<f32> {
        line.split([' ', 'M', 'L', 'H'])
            .filter_map(|number| number.parse().ok())
            .collect()
    }

    /// A ramp is even over time, and time goes by faster where it is slow.
    #[test]
    fn a_ramp_is_bent_the_way_it_is_played() {
        let dot = |beat, value, goes| Dot {
            at: q(beat, 1),
            value,
            goes,
        };
        let dots = [dot(0, 60.0, true), dot(8, 180.0, false)];
        let numbers = drawn(&line(&dots, &scale(&dots), (true, 100.0, 10.0)));
        let (first, rest) = numbers.split_at(2);
        assert_eq!(first, [0.0, BOTTOM]);
        // At 120, halfway up, it has played 3 of the 8 beats.
        let steps: Vec<_> = rest.chunks(2).filter(|step| step.len() == 2).collect();
        let half = steps.iter().find(|step| (step[0] - 30.0).abs() < 0.01);
        let half = half.unwrap();
        assert!(
            (half[1] - f32::midpoint(TOP, BOTTOM)).abs() < 0.01,
            "{half:?}"
        );
        assert_eq!(steps[15], [80.0, TOP]);
        assert_eq!(numbers.last(), Some(&100.0));
        let steps = steps.windows(2).map(|pair| pair[0][1] - pair[1][1]);
        let steps: Vec<_> = steps.collect();
        assert!(steps[..15].is_sorted_by(|a, b| a > b), "{steps:?}");
    }

    #[test]
    fn a_small_change_looks_small() {
        let dot = |beat, value| Dot {
            at: q(beat, 1),
            value,
            goes: false,
        };
        let y = scale(&[dot(0, 120.0), dot(4, 120.1)]);
        assert!(y(120.0) - y(120.1) < 0.2);
        let y = scale(&[dot(0, 120.0), dot(4, 60.0)]);
        assert_eq!([y(120.0), y(60.0)], [TOP, BOTTOM]);
    }

    /// The line of a control is straight, and goes up and down as far as it is turned.
    #[test]
    fn a_control_is_drawn_as_far_up_as_it_is_turned() {
        let knob = Setting {
            least: -2.0,
            most: 2.0,
            ..Setting::default()
        };
        let dot = |beat, value, goes| Dot {
            at: q(beat, 1),
            value,
            goes,
        };
        let dots = [dot(1, -2.0, true), dot(3, 2.0, false), dot(5, 0.0, true)];
        let y = |value| turned(&knob, value);
        let along = line(&dots, &y, (false, 90.0, 10.0));
        assert_eq!(along, "M10 36 L30 4 H50 L50 20 H90 ");
    }
}
