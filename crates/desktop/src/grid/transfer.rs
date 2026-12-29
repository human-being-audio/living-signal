//! In Edit, the arrow puts a clip or the clips of a scene at Start.

use rune::{Color, El, LineCap, Shape, Tx, canvas, row, text};
use studio::exact_point;

use super::{Theme, Window, small, theme};

pub(super) struct Places<'a> {
    pub(super) tracks: &'a [String],
    pub(super) scenes: &'a [String],
    start: String,
}

impl<'a> Places<'a> {
    pub(super) fn of(window: &'a Window) -> Self {
        let studio = &window.studio;
        Self {
            tracks: &window.labels.tracks,
            scenes: &window.labels.scenes,
            start: exact_point(studio.start(), studio.meters()),
        }
    }

    pub(super) fn header(&self, theme: &Theme) -> El {
        let at = format!("Start {}", self.start);
        row()
            .items_center()
            .gap(4.0)
            .shrink()
            .min_w(0.0)
            .child(arrow(theme.quiet))
            .child(
                text(at.as_str())
                    .font(theme::small())
                    .color(theme.quiet)
                    .truncate(),
            )
    }

    pub(super) fn scene(&self, window: &Window, scene: usize, theme: &Theme) -> Option<El> {
        let any = (0..self.tracks.len()).any(|track| window.studio.clip(track, scene).is_some());
        let label = || format!("Place clips from {} at {}", self.scenes[scene], self.start);
        any.then(|| place(window, scene, None, &label(), theme))
    }

    pub(super) fn clip(
        &self,
        window: &Window,
        scene: usize,
        track: usize,
        clip: &str,
        theme: &Theme,
    ) -> El {
        let label = format!(
            "Place {clip} from {} on {} at {}",
            self.scenes[scene], self.tracks[track], self.start
        );
        place(window, scene, Some(track), &label, theme)
    }
}

fn arrow(ink: Color) -> El {
    let path = "M1 6 H8 M5 3 L8 6 L5 9 M11 1.5 V10.5";
    canvas(Shape::new().stroke_svg(path, 1.4, LineCap::Round, ink))
        .size(12.0, 12.0)
        .a11y_hidden()
}

fn place(window: &Window, scene: usize, track: Option<usize>, name: &str, theme: &Theme) -> El {
    let row = window.scene_id(scene);
    let key = match track {
        Some(at) => format!("place-slot-{}-{row}", window.track_id(at)),
        None => format!("place-scene-{row}"),
    };
    let ink = track.map_or(theme.text, |at| window.paint(Some(at), theme).drawn);
    small(&key, name, arrow(ink), theme)
        .px(0.0)
        .justify_center()
        .press_on_return()
        .on_press(move |window: &mut Window, tx: &mut Tx| window.place_at_start(scene, track, tx))
}
