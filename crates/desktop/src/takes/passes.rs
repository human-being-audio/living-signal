//! The passes of a take that went round a loop. They are under its row, in a place of their
//! own, because there can be thousands.

use std::{borrow::Cow, iter};

use project::Id;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use studio::{Command, Pass, Uncaptured, clock};

use super::{GAP, List, ROW, lines, lines::Stop, pressed, reason};
use crate::{
    Window, shape,
    theme::{self, Theme},
    transport::{button, word},
};

/// So many are seen at once at most.
const SEEN: usize = 6;

/// How far in they are, so that the numbers begin where the words do that opened them.
const INSET: f32 = 51.0;

/// What somebody calls it. The studio begins with 0.
const fn number(pass: &Pass) -> u64 {
    pass.number + 1
}

/// Of the row, however many of them are there at the moment.
pub(super) fn key(take: Id, number: u64) -> String {
    format!("pass-{}-{number}", take.get())
}

/// Of the place that they are all in.
pub(super) fn place(take: Id) -> String {
    format!("passes-of-{}", take.get())
}

impl List {
    pub(super) fn is_unfolded(&self, take: Id) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.unfolded == Some(take))
    }

    /// The one in some row of its take.
    fn pass(&self, take: Id, row: usize) -> Option<&Pass> {
        let mut takes = self.rows();
        takes.find(|its| its.id == take)?.passes.get(row)
    }

    /// Show the passes of this take and of no other, or of none.
    pub(super) fn unfold(&mut self, take: Id, open: bool) {
        if let Some(shown) = &mut self.shown {
            shown.unfolded = open.then_some(take);
        }
    }
}

impl Window {
    /// Show the passes of one of the takes in the list, if that is open.
    pub fn show_passes(&mut self, take: Id) {
        self.takes.unfold(take, true);
    }

    /// The same for somebody who does that by hand, or fold them again.
    pub(super) fn switch_passes(&mut self, take: Id, open: bool, tx: &mut Tx) {
        self.takes.unfold(take, open);
        if open {
            tx.scroll_into_view(place(take));
        }
    }
}

/// How many there are, which one `Capture` means, and which ones the song has already. That
/// opens them.
pub(super) fn opener(window: &Window, at: usize, take: &Uncaptured, theme: &Theme) -> Option<El> {
    let count = match take.passes.len() {
        0 => return None,
        1 => "1 pass".to_owned(),
        count => format!("{count} passes"),
    };
    let own = take.passes.iter().find(|pass| pass.is_own);
    let own = own.map(|pass| format!("Capture means pass {}", number(pass)));
    let mut in_song = take.passes.iter().filter(|pass| pass.is_in_song);
    let in_song = match (in_song.next(), in_song.count()) {
        (None, _) => None,
        (Some(pass), 0) => Some(format!("pass {} is in the song", number(pass))),
        (Some(_), more) => Some(format!("{} are in the song", more + 1)),
    };
    let about: Vec<_> = own.into_iter().chain(in_song).collect();
    let about = about.join(" · ");
    let is_open = window.takes.is_unfolded(take.id);
    let shape = if is_open {
        shape::unfolded(theme.quiet)
    } else {
        shape::folded(theme.quiet)
    };
    let id = take.id;
    let stop = Stop::Passes(id);
    let opener = button(&stop.key(), &format!("Passes (take {})", at + 1), theme)
        .a11y_value(count.as_str())
        .description(about.as_str())
        .expanded(is_open)
        .gap(4.0)
        .child(shape)
        .child(text(count).font(theme::label()).color(theme.text))
        .press_on_return()
        .on_press(move |window: &mut Window, tx: &mut Tx| window.switch_passes(id, !is_open, tx))
        .on_key(move |window: &mut Window, key, tx| lines::go(window, stop, &key.key, tx));
    Some(
        row()
            .w_full()
            .h(ROW)
            .pl(30.0)
            .gap(8.0)
            .items_center()
            .child(opener)
            .child(word(&about, theme).shrink().truncate()),
    )
}

/// All of them, the newest first, while there is room for so many lines.
pub(super) fn view(
    window: &Window,
    at: usize,
    take: &Uncaptured,
    lines: usize,
    theme: &Theme,
) -> Option<El> {
    let count = take.passes.len();
    if count == 0 || !window.takes.is_unfolded(take.id) {
        return None;
    }
    let (id, theme) = (take.id, *theme);
    let line = ROW + GAP;
    let lines = lines.clamp(1, SEEN);
    let place = col()
        .key(place(id))
        .role("list")
        .label(format!("Passes of take {}", at + 1))
        .w_full();
    if count <= lines {
        // A reason makes this place higher, so nothing in it goes out of sight.
        let rows = take.passes.iter().map(|pass| {
            let row = one(window, (at, id), pass, &theme);
            row.key(key(id, pass.number))
        });
        return Some(col().w_full().pl(INSET).child(place.children(rows)));
    }
    #[expect(clippy::cast_precision_loss, reason = "there is room for a few")]
    let some = (lines as f32 - 0.5) * line;
    let rows = col()
        .key("passes")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            line,
            move |window: &Window, row| {
                let pass = window.takes.pass(id, row);
                Cow::Owned(pass.map_or_else(String::new, |pass| key(id, pass.number)))
            },
            move |window: &Window, row| {
                let pass = window.takes.pass(id, row);
                pass.map_or_else(el, |pass| one(window, (at, id), pass, &theme))
            },
        )
        .virtual_row_set_pos(move |row| Some((row + 1, Some(count))));
    let place = place.h(some).scroll(ScrollSpec::default()).child(rows);
    // The half of a row that is missing is room below, so that whatever comes next is where
    // it would be under whole rows.
    let below = line / 2.0 - GAP;
    Some(col().w_full().pl(INSET).pb(below).child(place))
}

/// One of them, and under it why it couldn't be captured.
fn one(window: &Window, (at, take): (usize, Id), pass: &Pass, theme: &Theme) -> El {
    let studio = &window.studio;
    let number = number(pass);
    let ran = clock(pass.ran.as_secs_f64());
    let tracks = pass.tracks.join(", ");
    let is_coming = studio.pass_on_its_way() == Some((take, pass.number));
    let states = |lost: Option<String>| {
        let states = [
            (is_coming, "Capturing"),
            (!pass.is_whole, "Not whole"),
            (lost.is_some(), lost.as_deref().unwrap_or_default()),
            (pass.is_own, "Capture means this one"),
            (pass.is_in_song, "In the song"),
        ];
        let states = states.into_iter().filter(|(is_so, _)| *is_so);
        let states: Vec<_> = states.map(|(_, words)| words).collect();
        (!states.is_empty()).then(|| states.join(" · "))
    };
    let lost = pass.lost.as_ref();
    // There is only room for how much it is. Where that is has its place in the description.
    let long = lost.map(|lost| studio::lost(lost.microseconds, 1_000_000, lost.is_all));
    let whole = states(lost.map(|lost| studio::lost_at(lost, studio.meters())));
    let states = states(long);
    let about = [Some(&ran), Some(&tracks), whole.as_ref()];
    let about: Vec<_> = about.into_iter().flatten().map(String::as_str).collect();
    let about = about.join(" · ");
    let stop = Stop::Pass(take, pass.number);
    let name = format!("Capture (take {}, pass {number})", at + 1);
    let capture = button(&stop.key(), &name, theme)
        .description(about.as_str())
        .on_key(move |window: &mut Window, key, tx| lines::go(window, stop, &key.key, tx));
    let to = Command::CapturePass {
        take,
        pass: pass.number,
    };
    let is_quiet = studio.is_capturing() || pass.is_in_song;
    let capture = pressed(capture, is_quiet, theme, "Capture", move |window, _| {
        window.act(to.clone());
    });
    let who = text(tracks.as_str()).font(theme::label()).color(theme.text);
    let facts = row()
        .w_full()
        .h(ROW)
        .gap(8.0)
        .items_center()
        .child(word(&number.to_string(), theme).w(30.0))
        .child(word(&ran, theme))
        .child(who.grow(1.0).shrink().truncate())
        .children(states.map(|states| word(&states, theme)))
        .child(capture);
    let why = window.takes.why(take, Some(pass.number));
    col()
        .role("listitem")
        .label(format!("Pass {number}"))
        .description(about.as_str())
        .a11y_value(if is_coming { "Capturing" } else { "" })
        .w_full()
        .pb(GAP)
        .children(iter::once(facts).chain(why.map(|why| reason(why, theme))))
}
