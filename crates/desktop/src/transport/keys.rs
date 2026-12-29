//! The same transport actions under the hand in each study.

use project::Does;
use rune::{Color, El, LineCap, Shape, canvas, col, el, row, text};
use timing::Quarters;

use super::button;
use crate::{
    Window, glyph,
    theme::{Look, Theme},
    window::Stage,
};

fn mark(playing: bool, ink: Color, look: Look) -> El {
    let shape = match (look, playing) {
        (Look::Folio, true) => Shape::new().rect([4., 4., 14., 14.], ink),
        (Look::Folio, false) => Shape::new().fill([[4., 1.], [21., 11.], [4., 21.]], ink),
        (Look::Relay, true) => Shape::new().rect([5., 5., 12., 12.], ink),
        (Look::Relay, false) => Shape::new().fill([[6., 3.], [19., 11.], [6., 19.]], ink),
        (_, true) => return glyph::stop(ink),
        (_, false) => return glyph::play(ink),
    };
    canvas(shape).size(22., 22.).a11y_hidden()
}

impl Window {
    /// Use the same heard position as the clock. Both indicators move
    /// without rebuilding the view or running a second clock.
    pub(crate) fn follow_bar(&self, position: Quarters, start: Quarters) {
        use crate::notes::beats;
        let bar = self
            .studio
            .meters()
            .meter_at(position)
            .unwrap_or_default()
            .bar();
        let at = beats(position.minus(start).unwrap_or_default()) / beats(bar);
        self.bar_phase.set(at.clamp(0., 1.));
        let angle = at * std::f32::consts::TAU;
        self.bar_hand
            .set([18. * libm::sinf(angle), -18. * libm::cosf(angle)]);
    }
}

/// Each mark starts a beat. The moving point makes one turn per bar.
fn orbit(window: &Window, theme: &Theme) -> El {
    let beats = window.beats().max(1);
    let mut ring = Shape::new()
        .rounded_rect([2., 2., 36., 36.], 18., theme.on)
        .rounded_rect([3., 3., 34., 34.], 17., theme.panel);
    for i in 0..beats {
        let angle = std::f32::consts::TAU * f32::from(i) / f32::from(beats);
        let point = |r| [20. + r * libm::sinf(angle), 20. - r * libm::cosf(angle)];
        ring = ring.segment(point(16.5), point(19.5), 1.5, LineCap::Round, theme.quiet);
    }
    let hand = el()
        .absolute(17.5, 17.5)
        .size(5., 5.)
        .radius(2.5)
        .fill(theme.text)
        .live_offset(&window.bar_hand);
    el().size(40., 40.)
        .absolute(0., 0.)
        .child(canvas(ring).size(40., 40.))
        .child(hand)
        .a11y_hidden()
}

pub(super) fn play(window: &Window, theme: &Theme) -> El {
    let studio = &window.studio;
    let playing = studio.is_playing();
    let name = if playing { "Stop" } else { "Play" };
    let learning = window.stage == Stage::Map;
    let (width, height, radius) = match theme.look {
        Look::Original => (36., 36., 18.),
        Look::Relay => (44., 34., 1.),
        Look::Folio => (36., 36., 2.),
        Look::Orbit => (40., 40., 20.),
    };
    let play = button("play", name, theme)
        .h(height)
        .radius(radius)
        .focus_ring_radius(radius)
        .px(0.)
        .fill(theme.text)
        .hover_fill(theme.over_key())
        .press_fill(theme.quiet)
        .help(format!("{name} (Space)"));
    let face = match (theme.look, learning) {
        (Look::Orbit, false) => play
            .fill(theme.panel)
            .hover_fill(theme.control)
            .press_fill(theme.on)
            .child(orbit(window, theme))
            .child(
                row()
                    .size(28., 28.)
                    .radius(14.)
                    .fill(theme.text)
                    .items_center()
                    .justify_center()
                    .child(mark(playing, theme.well, theme.look)),
            ),
        (Look::Folio, false) => play
            .fill(theme.panel)
            .hover_fill(theme.control)
            .press_fill(theme.on)
            .child(mark(playing, theme.text, theme.look)),
        _ => play.child(mark(playing, theme.well, theme.look)),
    };
    let face = window.on_stage(face, Does::PlayOrStop, theme);
    if !learning {
        return face.w(width);
    }
    let face = if studio.learning() == Some(Does::PlayOrStop) {
        face.border(2., theme.well).focus_ring(1.5, 2., theme.text)
    } else {
        face
    };
    let mapped = window.mapped(Does::PlayOrStop);
    let mapped = text(mapped.as_str())
        .font(crate::theme::small())
        .color(theme.well);
    face.gap(5.).px(10.).child(mapped)
}

pub(super) fn position(window: &Window, time: El, theme: &Theme) -> El {
    if theme.look != Look::Relay && !theme.indexed {
        return time;
    }
    let line = el()
        .absolute(0., 32.)
        .size(78., 1.)
        .fill(theme.on)
        .child(
            el().size(78., 1.)
                .origin(0., 0.5)
                .live_w_frac(&window.bar_phase)
                .fill(theme.progress),
        )
        .a11y_hidden();
    if theme.indexed {
        return col().w(90.).h(36.).justify_center().child(time).child(line);
    }
    col()
        .w(90.)
        .h(36.)
        .justify_center()
        .child(
            text("POSITION")
                .font(theme.legend())
                .color(theme.quiet)
                .a11y_hidden(),
        )
        .child(time)
        .child(line)
}

pub(super) fn cluster(
    [play, repeat, click]: [El; 3],
    place: El,
    tempo: El,
    bars: El,
    slow: El,
    t: &Theme,
) -> [El; 5] {
    let pairs = row().key("play-keys").items_center().gap(2.);
    if t.look == Look::Folio {
        let pulse = pairs.key("pulse-controls").child(tempo).child(bars);
        return [
            pulse,
            play,
            place,
            row()
                .key("play-keys")
                .items_center()
                .child(repeat)
                .child(click),
            slow,
        ];
    }
    if t.look == Look::Orbit {
        let pair = pairs.child(repeat).child(click).fill(t.ground).radius(16.);
        return [
            play,
            pair,
            place,
            row()
                .key("pulse-controls")
                .items_center()
                .fill(t.well)
                .radius(13.)
                .child(tempo)
                .child(bars),
            slow,
        ];
    }
    let transport = pairs.children([play, repeat, click]);
    [transport, place, tempo, bars, slow]
}

#[test]
fn orbit_follows_the_start_position_across_a_bar_line_in_the_ordinary_window() {
    use studio::{Command, Rehearsal, Studio};
    let song = project::Project {
        meters: vec![project::MeterChange {
            bar: 2,
            beats: 2,
            unit: 4,
        }],
        ..project::Project::default()
    };
    let mut window = Window::new(Studio::new(song, Box::new(Rehearsal::default())));
    for (quarter, point) in [
        (3, [-18., 0.]),
        (4, [0., -18.]),
        (5, [18., 0.]),
        (6, [0., 18.]),
        // The third bar is in 2/4. Its second beat is already halfway round.
        (8, [0., -18.]),
        (9, [0., 18.]),
        (10, [0., -18.]),
    ] {
        window.act(Command::StartAt(Quarters::whole(quarter)));
        window.look();
        assert_eq!(window.bar_hand.get().map(f32::round), point);
    }
}
