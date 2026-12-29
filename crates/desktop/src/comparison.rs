//! Local review in the stills example. Keep the same window and the
//! same musical instant when changing the drawing. Each song owns its
//! own edits. No review setting is a studio command or a preference.

use std::{cell::Cell, rc::Rc};

use rune::{App, Cx, El, KeyEvent, Tx, col, el, row, text};

use crate::{
    Window,
    theme::{self, Study, Theme},
    transport::button,
};

const HEIGHT: f32 = 36.0;
const VIEWS: [&str; 4] = ["notes", "grid", "arrangement", "chain"];

struct Page {
    title: &'static str,
    window: Option<Window>,
    scroll: [Option<[f32; 2]>; VIEWS.len()],
}

impl Page {
    fn new((title, mut window): (&'static str, Window)) -> Self {
        // Frame the whole two-bar recording at the smallest window
        // width. Only the initial zoom is set, once for all views.
        if let Some(open) = &mut window.open
            && let Some(clip) = window.studio.project().clips.get(open.clip)
            && !clip.sounds.is_empty()
            && clip.length > timing::Quarters::ZERO
        {
            open.beat = ((1064. - crate::notes::KEYS - 4.) / crate::notes::beats(clip.length))
                .clamp(8., 4096.);
        }
        Self {
            title,
            window: Some(window),
            scroll: [None; VIEWS.len()],
        }
    }
}

pub(crate) struct Comparison {
    look: Study,
    dark: Option<bool>,
    contrast: Option<bool>,
    hidden: bool,
    current: Rc<Cell<usize>>,
    pages: Vec<Page>,
}

/// Prepare the local review. The example advances only the rehearsal
/// returned by the second function. Offscreen songs stand still.
///
/// # Panics
/// The caller must supply a page at `initial`.
pub fn compare(
    pages: Vec<(&'static str, Window)>,
    initial: usize,
    direction: &str,
    hidden: bool,
) -> (App<Window>, impl Fn() -> usize + use<>) {
    let mut pages: Vec<_> = pages.into_iter().map(Page::new).collect();
    let mut window = pages[initial].window.take().expect("initial rehearsal");
    let current = Rc::new(Cell::new(initial));
    let direction = if direction.eq_ignore_ascii_case("folio2") {
        "Folio II"
    } else {
        direction
    };
    let look = Study::ALL
        .into_iter()
        .find(|l| l.name().eq_ignore_ascii_case(direction))
        .unwrap_or(Study::DESKTOP);
    window.comparison = Some(Box::new(Comparison {
        look,
        dark: None,
        contrast: None,
        hidden,
        current: current.clone(),
        pages,
    }));
    let height = if hidden { 640.0 } else { 640.0 + HEIGHT };
    let app = crate::app::sized(move || window, "Silent rehearsal", (1100.0, height));
    (app, move || current.get())
}

impl Comparison {
    pub(crate) fn others(&mut self) -> impl Iterator<Item = &mut Window> {
        self.pages
            .iter_mut()
            .filter_map(|page| page.window.as_mut())
    }

    /// Snapshot the scroll viewports before Rune unmounts them. Keeping
    /// the song preserves a selection, but the scroll offsets live in Rune.
    fn recall(&self, old: usize, next: usize, tx: &mut Tx) {
        for (i, key) in VIEWS.into_iter().enumerate() {
            tx.read_scroll_offset(key, move |window: &mut Window, position, _| {
                if let Some(c) = &mut window.comparison {
                    c.pages[old].scroll[i] = position.map(|pos| pos.offset);
                }
            });
            if let Some([x, y]) = self.pages[next].scroll[i] {
                tx.scroll_to_instant(key, x, y);
            }
        }
    }
}

fn select(window: &mut Window, index: usize, tx: &mut Tx) {
    let Some(mut c) = window.comparison.take() else {
        return;
    };
    if let Some(next) = c.pages[index].window.take() {
        let old = c.current.replace(index);
        c.recall(old, index, tx);
        c.pages[old].window = Some(std::mem::replace(window, next));
        if window.writing_first_clip() {
            tx.focus("notes", true);
        } else {
            crate::notes::first::focus(window, tx);
        }
    }
    window.comparison = Some(c);
}

pub(crate) fn key(window: &mut Window, key: &KeyEvent) -> bool {
    let Some(c) = window.comparison.as_mut() else {
        return false;
    };
    if key.is_command('\\') {
        c.hidden = !c.hidden;
        return true;
    }
    if !key.is_command('[') && !key.is_command(']') {
        return false;
    }
    let looks = Study::ALL;
    let current = looks.iter().position(|&l| l == c.look).unwrap_or_default();
    let step = if key.is_command(']') {
        1
    } else {
        looks.len() - 1
    };
    c.look = looks[(current + step) % looks.len()];
    true
}

pub(crate) fn surface(window: &Window, cx: &Cx<Window>) -> (Theme, (f32, f32)) {
    let mut size = cx.window_size();
    let mut dark = cx.system_dark();
    let mut contrast = cx.system_increased_contrast();
    let mut look = Study::DESKTOP;
    if let Some(c) = &window.comparison {
        dark = c.dark.unwrap_or(dark);
        contrast = c.contrast.unwrap_or(contrast);
        look = c.look;
        if !c.hidden {
            size.1 -= HEIGHT;
        }
    }
    let theme = look.surface(dark);
    (if contrast { theme.stronger() } else { theme }, size)
}

fn choice(key: &str, name: &str, selected: bool, theme: &Theme) -> El {
    let ink = if selected { theme.well } else { theme.text };
    button(key, name, theme)
        .h(24.0)
        .px(8.0)
        .checked(selected)
        .fill(if selected { theme.text } else { theme.panel })
        .press_fill(if selected { theme.text } else { theme.on })
        .hover_fill(if selected {
            theme.over_key()
        } else {
            theme.control
        })
        .child(text(name).font(theme::label()).color(ink))
}

fn tools(c: &Comparison, theme: &Theme) -> El {
    // The comparison strip itself stays the same across all studies.
    let dark = theme.dark();
    let contrast = theme.high_contrast();
    let neutral = Theme::of(dark);
    let t = if contrast {
        neutral.stronger()
    } else {
        neutral
    };
    let looks = Study::ALL.map(|look| {
        let key = format!("review-{}", look.name());
        choice(&key, look.name(), c.look == look, &t).on_press(move |window: &mut Window| {
            if let Some(c) = &mut window.comparison {
                c.look = look;
            }
        })
    });
    let pages = c.pages.iter().enumerate().map(|(i, page)| {
        choice(
            &format!("review-page-{i}"),
            page.title,
            c.current.get() == i,
            &t,
        )
        .on_press(move |w: &mut Window, tx: &mut Tx| select(w, i, tx))
    });
    let lights = [("Light", false), ("Dark", true)].map(|(name, on)| {
        choice(&format!("review-{name}"), name, dark == on, &t).on_press(
            move |window: &mut Window| {
                if let Some(c) = &mut window.comparison {
                    c.dark = Some(on);
                }
            },
        )
    });
    let strong =
        choice("review-contrast", "Contrast", contrast, &t).on_press(move |window: &mut Window| {
            if let Some(c) = &mut window.comparison {
                c.contrast = Some(!contrast);
            }
        });
    let divider = || el().w(1.0).h(16.0).fill(t.line);
    row()
        .w_full()
        .h(HEIGHT)
        .key("comparison")
        .role("toolbar")
        .label("Silent rehearsal")
        .items_center()
        .px(12.0)
        .gap(3.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .fill(t.panel)
        .child(text("REHEARSAL").font(theme::legend()).color(t.quiet))
        .child(el().w(6.0))
        .children(looks)
        .child(el().grow(1.0))
        .child(divider())
        .children(pages)
        .child(divider())
        .child(el().grow(1.0))
        .children(lights)
        .child(strong)
}

pub(crate) fn frame(window: &Window, whole: El, height: f32, t: &Theme) -> El {
    let Some(c) = window.comparison.as_ref() else {
        return whole;
    };
    col()
        .instant_changes()
        .instant_entrances()
        .w_full()
        .h_full()
        .child(
            whole
                .key(format!("review-song-{}", c.current.get()))
                .h(height),
        )
        .children((!c.hidden).then(|| tools(c, t)))
}
