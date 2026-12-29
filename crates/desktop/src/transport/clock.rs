//! Reading the time and controlling playback.

use rune::{Cx, El, Tx, col, el, row, text};
use studio::{latency, point};

use super::{button, switch};
use crate::{
    Window, glyph,
    mixer::{Knob, fader},
    signature,
    theme::{self, Look, Theme},
};

/// How wide the scope of the mix is.
const SCOPE: f32 = 168.0;

/// Play, where it is, how fast it goes and how late it is heard.
pub(super) fn place(window: &Window, cx: &Cx<Window>, theme: &Theme) -> [El; 5] {
    let studio = &window.studio;
    let play = super::keys::play(window, theme);
    let place = text("1.1.1")
        .key("place")
        .role("timer")
        .label("Position")
        .a11y_value(point(window.bar(), studio.meters()).as_str())
        .w(90.0)
        .font(theme.clock())
        .color(theme.text)
        .live_text(&window.place);
    let (kind, whole) = match window.inputs.longest() {
        Some(delay) => ("Monitor", delay.time()),
        None => ("Latency", latency(studio.latency(), studio.sample_rate())),
    };
    let slow = button("latency", &format!("{kind} {whole}"), theme)
        .px(6.0)
        .h(36.0)
        .radius(theme.edge(5.0))
        .fill(theme.panel)
        .press_fill(theme.on)
        .press_on_return()
        .expanded(window.buffers.is_some())
        .description("Buffer size and latency")
        .child(
            col()
                .items_center()
                .child(text(kind).font(theme::small()).color(theme.quiet))
                .child(text(whole.as_str()).font(theme.number()).color(theme.text)),
        )
        .on_press(|window: &mut Window, tx: &mut Tx| {
            window.show_latency(window.buffers.is_none());
            if let Some(buffers) = window.buffers {
                buffers.focus(tx);
            }
        });
    let tempo = fader(window, None, Knob::Tempo, 82.0, theme);
    let on = studio.project().region.on;
    let repeat = switch("loop", "Loop", on, theme)
        .child(glyph::repeat(if on { theme.well } else { theme.text }))
        .on_press(|window: &mut Window| window.switch_loop());
    let bars = signature::field(window, theme);
    let place = clock(window, cx, place, theme);
    let on = studio.has_metronome();
    let click = switch("metronome", "Metronome", on, theme)
        .child(glyph::metronome(if on { theme.well } else { theme.text }))
        .on_press(|window: &mut Window| window.switch_metronome());
    super::keys::cluster([play, repeat, click], place, tempo, bars, slow, theme)
}

/// The mix shows a whole bar or goes away. Cropping from the right
/// would cut away later beats and, worse, both meters. Only the empty
/// space is measured, so the picture cannot change its own width.
fn clock(window: &Window, cx: &Cx<Window>, time: El, theme: &Theme) -> El {
    const SPAN: &str = "mix-space";
    let width = cx.layout_with(SPAN, |r| r[2].floor()).unwrap_or_default();
    let paint = window.paint(None, theme);
    let scope = (width >= 16.0).then(|| {
        window
            .scopes
            .strip(None, window.beats(), paint, theme)
            .key("mix-picture")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
    });
    let time = super::keys::position(window, time, theme);
    let number = window.studio.project().tracks.len();
    let loud = window.meters.view(number, (4.0, 28.0), paint, theme);
    let paper = theme.look == Look::Folio;
    row()
        .key("mix-clock")
        .h(if theme.look == Look::Relay {
            40.0
        } else {
            36.0
        })
        .min_w(116.0)
        .pl(8.0)
        .pr(5.0)
        .fill(if paper { theme.panel } else { theme.well })
        .clip_rounded(theme.edge(6.0))
        .shrink_by(1_000_000.0)
        .items_center()
        .child(time.shrink_by(0.0))
        .child(
            el().key(SPAN)
                .size(SCOPE, 28.0)
                .min_w(0.0)
                .shrink()
                .children(scope),
        )
        .child(el().w(4.0).shrink_by(0.0))
        .child(loud.key("mix-stereo").shrink_by(0.0))
}
