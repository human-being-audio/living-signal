//! The takes that wait, in a list under `Capture`.

mod lines;
mod passes;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use project::Id;
use rune::{Align, El, LocalTime, ScrollSpec, Side, Tx, col, el, row, text};
use studio::{Command, Studio, Takes, Uncaptured, clock};

use crate::{
    Window, shape,
    theme::{self, Theme},
    transport::{self, button, word},
};
use lines::Stop;

/// Seconds between two looks at the disk while the list is open. Somebody else writes
/// there, a moment after a run has ended.
pub(crate) const AGAIN: f64 = 1.0;

/// So many are drawn. The line after them says how many more there are.
const MOST: usize = 200;

/// How tall a row is, and how much is between two of them.
const ROW: f32 = 26.0;
const GAP: f32 = 2.0;

/// So many lines are seen at once at most, and half of another.
const SEEN: usize = 11;

/// What the window knows about the takes that wait.
#[derive(Debug, Default)]
pub(crate) struct List {
    /// What was read last, while the list is open.
    shown: Option<Shown>,
    /// What somebody wanted to capture last.
    asked: Option<Asked>,
}

/// A take, or one pass of it.
#[derive(Debug)]
struct Asked {
    take: Id,
    pass: Option<u64>,
    /// Why it couldn't be captured.
    why: Option<String>,
}

impl Asked {
    const fn of(take: Id, pass: Option<u64>) -> Self {
        let why = None;
        Self { take, pass, why }
    }
}

#[derive(Debug)]
struct Shown {
    takes: Takes,
    /// What the studio had told by then.
    news: u64,
    /// When the disk was last looked at again.
    seen: Option<f64>,
    /// What there was the last time that somebody looked where focus is.
    lines: Vec<Stop>,
    /// The one whose passes are shown too.
    unfolded: Option<Id>,
    /// The row that has just begun to say why.
    told: Option<String>,
}

/// What can be done with one take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Capture,
    Discard,
}

impl Do {
    const BOTH: [Self; 2] = [Self::Capture, Self::Discard];

    const fn name(self) -> &'static str {
        match self {
            Self::Capture => "Capture",
            Self::Discard => "Discard",
        }
    }

    const fn to(self, take: Id) -> Command {
        match self {
            Self::Capture => Command::CaptureTake(take),
            Self::Discard => Command::DiscardTake(take),
        }
    }

    fn key(self, take: Id) -> String {
        format!("{}-take-{}", self.name(), take.get())
    }
}

impl List {
    pub(crate) const fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    /// Somebody wants something. If that is to capture a take, its row says why it couldn't be.
    pub(crate) fn hear(&mut self, command: &Command, studio: &Studio) {
        self.asked = match command {
            Command::CaptureTake(take) => Some(Asked::of(*take, None)),
            Command::CapturePass { take, pass } => Some(Asked::of(*take, Some(*pass))),
            Command::Capture if !is_played(studio) => {
                let mut waiting = studio.waiting_takes();
                let newest = waiting.find(|(_, is_newest)| *is_newest);
                newest.map(|(take, _)| Asked::of(take, None))
            }
            Command::Capture => None,
            _ => return,
        };
    }

    /// See what has become of them.
    pub(crate) fn look(&mut self, studio: &Studio) {
        if let Some(asked) = &mut self.asked
            && !studio.is_capturing()
        {
            let now = studio.refused_capture();
            if asked.why.is_none() {
                asked.why = now.map(str::to_owned);
                if let Some(shown) = self.shown.as_mut().filter(|_| now.is_some()) {
                    let row = asked.pass.map(|pass| passes::key(asked.take, pass));
                    shown.told = Some(row.unwrap_or_else(|| header_key(asked.take)));
                }
            }
            // It worked, or somebody has read it, or it is about something else by now.
            if asked.why.is_none() || asked.why.as_deref() != now {
                self.asked = None;
            }
        }
        if let Some(shown) = &mut self.shown
            && shown.news != studio.news()
        {
            (shown.takes, shown.news) = (studio.takes(), studio.news());
        }
    }

    /// Ask the disk again, now and then. `true` if it says something else.
    pub(crate) fn look_again(&mut self, studio: &Studio, clock: f64) -> bool {
        let Some(shown) = &mut self.shown else {
            return false;
        };
        if clock - *shown.seen.get_or_insert(clock) < AGAIN {
            return false;
        }
        shown.seen = Some(clock);
        let takes = studio.takes();
        let has_changed = shown.takes != takes;
        shown.takes = takes;
        has_changed
    }

    fn rows(&self) -> impl Iterator<Item = &Uncaptured> {
        let takes = self.shown.iter().flat_map(|shown| &shown.takes.list);
        takes.take(MOST)
    }

    /// Why this one couldn't be captured.
    fn why(&self, take: Id, pass: Option<u64>) -> Option<&str> {
        let asked = self.asked.as_ref()?;
        let is_it = (asked.take, asked.pass) == (take, pass);
        asked.why.as_deref().filter(|_| is_it)
    }
}

const OPENER: &str = "takes";
const ALL: &str = "discard-takes";

/// The take and its explanation, without the scrollable passes.
fn header_key(take: Id) -> String {
    format!("take-head-{}", take.get())
}

/// Of its row.
fn key(take: Id) -> String {
    format!("take-{}", take.get())
}

/// Whether something was played by hand in the run that goes on. `Capture` means that.
fn is_played(studio: &Studio) -> bool {
    studio.now().is_some_and(|now| now.touched)
}

/// How many wait that `Capture` doesn't mean. Between Stop and the take of that run it
/// means nothing yet, and the ones before are older already.
fn older(studio: &Studio) -> usize {
    let means_newest = studio.can_capture() && !is_played(studio);
    let is_older = |&(take, is_newest): &(Id, bool)| {
        // It stays if only a pass of it is on its way.
        let is_coming = studio.take_on_its_way() == Some(take);
        if is_newest {
            !means_newest && !is_coming
        } else {
            !is_coming || studio.pass_on_its_way().is_some()
        }
    };
    studio.waiting_takes().filter(is_older).count()
}

impl Window {
    /// Show the takes that wait, or stop showing them.
    pub fn show_takes(&mut self, open: bool) {
        if open {
            // There is room for one thing at a time under the transport.
            self.show_latency(false);
        }
        self.takes.shown = open.then(|| {
            let takes = self.studio.takes();
            Shown {
                takes,
                news: self.studio.news(),
                seen: None,
                lines: vec![],
                unfolded: None,
                told: None,
            }
        });
    }

    /// The same for somebody who may be using the keyboard.
    pub(crate) fn switch_takes(&mut self, open: bool, tx: &mut Tx) {
        self.show_takes(open);
        let first = self.takes.rows().next().map(|take| take.id);
        if let Some(first) = first {
            Stop::Take(first, Do::Capture).seek(tx);
        } else {
            let there = if open || older(&self.studio) > 0 {
                OPENER
            } else if self.studio.can_capture() {
                "capture"
            } else {
                "project"
            };
            tx.focus(there, tx.focus_visible());
        }
    }
}

/// `Capture` as it always is. As soon as older takes wait, the way to them is under it,
/// where nothing has to make room.
pub(crate) fn beside(window: &Window, capture: El, theme: &Theme) -> El {
    let (older, is_open) = (older(&window.studio), window.takes.is_open());
    let words = match older {
        0 => String::new(),
        older => format!("{older} older"),
    };
    let opener = (older > 0 || is_open).then(|| {
        let shape = if is_open {
            shape::unfolded(theme.quiet)
        } else {
            shape::folded(theme.quiet)
        };
        let shown = if older > 0 { &words } else { "Takes" };
        button(OPENER, "Takes", theme)
            .a11y_value(words.as_str())
            .expanded(is_open)
            .press_on_return()
            .absolute(0.0, 37.0)
            .w_full()
            .h(12.0)
            .px(0.0)
            .gap(2.0)
            .fill(theme.panel)
            .child(text(shown).font(theme::tiny()).color(theme.quiet))
            .child(shape)
            .on_press(move |window: &mut Window, tx: &mut Tx| window.switch_takes(!is_open, tx))
    });
    col()
        .key("capture-place")
        .h(transport::HEIGHT)
        .justify_center()
        .child(capture)
        .children(opener)
}

/// The list itself, in a window of this height.
pub(crate) fn view(window: &Window, height: f32, theme: &Theme) -> Option<El> {
    let shown = window.takes.shown.as_ref()?;
    let count = shown.takes.list.len();
    let title = if count == 0 { "No takes" } else { "Takes" };
    let title = text(title).font(theme::title()).color(theme.text);
    // The button that opens this is called the same.
    let title = if count == 0 {
        title
    } else {
        title.a11y_hidden()
    };
    let kept = (shown.takes.bytes > 0)
        .then(|| word(&format!("{} on disk", size(shown.takes.bytes)), theme));
    let header = row()
        .w_full()
        .items_center()
        .child(title)
        .child(el().grow(1.0))
        .children(kept);
    let now = local(since_1970());
    let rows = window.takes.rows().enumerate();
    let rows = rows.map(|(at, take)| line(window, (at, height), take, now, theme));
    let more = count.checked_sub(MOST).filter(|more| *more > 0);
    let list = (count > 0).then(|| {
        col()
            .key("takes-list")
            .role("list")
            .label("Takes that wait")
            .focus_group()
            .w_full()
            .gap(GAP)
            .max_h(tall(height))
            .scroll(ScrollSpec::default())
            .children(rows)
            .children(more.map(|more| word(&format!("{more} more"), theme)))
    });
    let is_quiet = window.studio.take_on_its_way().is_some();
    let all = (count > 0).then(|| {
        pressed(
            button(ALL, "Discard all", theme),
            is_quiet,
            theme,
            "Discard all",
            |window, _| window.act(Command::DiscardTakes),
        )
    });
    let footer = (count > 0 || shown.takes.bytes > 0).then(|| {
        let stay = text("Discarded takes stay for Undo until the song is closed");
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .children(all)
            .child(el().grow(1.0))
            .child(stay.font(theme::small()).color(theme.quiet))
    });
    let whole = transport::list(
        "takes-popup",
        "capture-place",
        (Side::Bottom, Align::End),
        theme,
    )
    .gap(8.0)
    .child(header)
    .children(list)
    .children(footer);
    // There is little to say about none.
    Some(if count > 0 { whole.w(480.0) } else { whole })
}

/// How many whole lines can be seen in a window of this height. One that is cut in half
/// shows that there are more.
fn seen(height: f32) -> usize {
    // What is over them and under them needs as much.
    let room = height - transport::HEIGHT - 100.0;
    let fits = |lines: &usize| (count(*lines) + 0.5) * (ROW + GAP) <= room;
    (1..=SEEN).rev().find(fits).unwrap_or(1)
}

#[expect(clippy::cast_precision_loss, reason = "there is room for a few")]
const fn count(lines: usize) -> f32 {
    lines as f32
}

fn tall(height: f32) -> f32 {
    count(seen(height)) * (ROW + GAP) + ROW / 2.0
}

/// One of them, and under it why it couldn't be captured.
fn line(
    window: &Window,
    (at, height): (usize, f32),
    take: &Uncaptured,
    now: LocalTime,
    theme: &Theme,
) -> El {
    let studio = &window.studio;
    let number = at + 1;
    let when = when(local(take.played), now);
    // Not how much of the song it changes. Whoever looks for one remembers playing it.
    let ran = take.ran.map(|ran| clock(ran.as_secs_f64()));
    let tracks = take.tracks.join(", ");
    // One without a recording can be in the record of the song, which counts for nobody.
    let bytes = (take.bytes > 0).then(|| size(take.bytes));
    let lost = take.lost.as_ref();
    let lost = lost.map(|lost| studio::lost_at(lost, studio.meters()));
    let about = [
        Some(&when),
        ran.as_ref(),
        Some(&tracks),
        bytes.as_ref(),
        lost.as_ref(),
        take.refusal.as_ref(),
    ];
    let about: Vec<_> = about.into_iter().flatten().map(String::as_str).collect();
    let about = about.join(" · ");
    let id = take.id;
    let is_busy = studio.take_on_its_way() == Some(id);
    // A pass says so itself.
    let is_coming = is_busy && studio.pass_on_its_way().is_none();
    let act = |on: Do| {
        // One can be on its way at a time, and that one can't be discarded.
        let is_quiet = match on {
            Do::Capture => studio.is_capturing(),
            Do::Discard => is_busy,
        };
        let name = format!("{} (take {number})", on.name());
        let stop = Stop::Take(id, on);
        let button = button(&stop.key(), &name, theme)
            .description(about.as_str())
            .on_key(move |window: &mut Window, key, tx| lines::go(window, stop, &key.key, tx));
        pressed(button, is_quiet, theme, on.name(), move |window, _| {
            window.act(on.to(id));
        })
    };
    let number = word(&number.to_string(), theme).w(22.0);
    let who = text(tracks.as_str()).font(theme::label()).color(theme.text);
    let mut facts = row()
        .w_full()
        .h(ROW)
        .gap(8.0)
        .items_center()
        .child(number)
        .child(text(when.as_str()).font(theme::label()).color(theme.text))
        .children(ran.map(|ran| word(&ran, theme)))
        .child(who.grow(1.0).shrink().truncate());
    let beside = if is_coming {
        Some("Capturing")
    } else {
        bytes.as_deref()
    };
    facts = facts.children(beside.map(|beside| word(beside, theme)));
    let why = window
        .takes
        .why(id, None)
        .or(take.refusal.as_deref())
        .map(|why| reason(why, theme));
    // The lines of the take itself are seen as well.
    let own = 2 + usize::from(lost.is_some());
    let room = seen(height).saturating_sub(own);
    let lost = lost.map(|lost| {
        // It is in the description of the row.
        let words = word(&lost, theme).w_full().truncate().a11y_hidden();
        row().w_full().pl(30.0).pb(4.0).child(words)
    });
    let header = col()
        .key(header_key(id))
        .w_full()
        .gap(GAP)
        .child(facts.children(Do::BOTH.map(act)))
        .children(lost)
        .children(why);
    col()
        .key(key(id))
        .role("listitem")
        .label(format!("Take {}", at + 1))
        .description(about.as_str())
        .a11y_value(if is_coming { "Capturing" } else { "" })
        .w_full()
        .gap(GAP)
        .child(header)
        .children(passes::opener(window, at, take, theme))
        .children(passes::view(window, at, take, room, theme))
}

/// Why something couldn't be captured, under what it is about.
fn reason(why: &str, theme: &Theme) -> El {
    let words = text(why).font(theme::label()).color(theme.text);
    row()
        .w_full()
        .role("status")
        .label(why)
        .pl(30.0)
        .pb(4.0)
        .child(words.w_full().wrap())
}

/// Something to press that keeps focus while it can't be.
fn pressed(
    button: El,
    is_quiet: bool,
    theme: &Theme,
    name: &str,
    press: impl Fn(&mut Window, &mut Tx) + 'static,
) -> El {
    let color = if is_quiet { theme.quiet } else { theme.text };
    let button = button.child(text(name).font(theme::label()).color(color));
    if is_quiet {
        button.aria_disabled(true)
    } else {
        button.press_on_return().on_press(press)
    }
}

fn since_1970() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.unwrap_or(Duration::ZERO).as_millis();
    u64::try_from(since).unwrap_or(u64::MAX)
}

fn local(milliseconds: u64) -> LocalTime {
    LocalTime::at(i64::try_from(milliseconds).unwrap_or(i64::MAX))
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// When something was played, with no more than it takes to tell it from the others.
fn when(played: LocalTime, now: LocalTime) -> String {
    let LocalTime { year, day, .. } = played;
    let time = format!("{:02}:{:02}", played.hour, played.minute);
    let month = usize::try_from(played.month).unwrap_or(1);
    let month = MONTHS.get(month.wrapping_sub(1)).copied().unwrap_or("");
    if (year, played.month, day) == (now.year, now.month, now.day) {
        time
    } else if year == now.year {
        format!("{day} {month} {time}")
    } else {
        format!("{day} {month} {year}")
    }
}

/// How large something is on disk, counted in thousands as Finder does. It is never said
/// to be smaller than it is.
fn size(bytes: u64) -> String {
    let (unit, name) = match bytes {
        0..=999_000 => (1_000, "KB"),
        999_001..=999_000_000 => (1_000_000, "MB"),
        _ => (1_000_000_000, "GB"),
    };
    let tenths = bytes.div_ceil(unit / 10);
    if unit == 1_000 || tenths >= 100 {
        format!("{} {name}", bytes.div_ceil(unit))
    } else {
        format!("{}.{} {name}", tenths / 10, tenths % 10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-26, 14:32 in Paris.
    const PLAYED: i64 = 1_798_291_920_000;

    #[test]
    fn a_take_says_no_more_of_its_date_than_it_must() {
        let hour = 3_600_000;
        let in_paris = |ms| LocalTime::at_offset(ms, 3_600);
        let later = |ms| when(in_paris(PLAYED), in_paris(PLAYED + ms));
        assert_eq!(later(0), "14:32");
        assert_eq!(later(9 * hour), "14:32", "it is 23:32");
        assert_eq!(later(10 * hour), "26 Dec 14:32", "it is 00:32");
        assert_eq!(later(24 * hour), "26 Dec 14:32");
        assert_eq!(later(30 * 24 * hour), "26 Dec 2026");
        assert_eq!(later(-24 * hour), "26 Dec 14:32", "somebody set the clock");
        // The same day of another month is another day.
        assert_eq!(later(-30 * 24 * hour), "26 Dec 14:32");
        let early = LocalTime::at_offset(PLAYED - 330 * 60_000, 3_600);
        assert_eq!(when(early, early), "09:02");
    }

    #[test]
    fn a_size_is_as_exact_as_it_is_useful() {
        let sizes = [
            (0, "0 KB"),
            (1, "1 KB"),
            (1_000, "1 KB"),
            (1_001, "2 KB"),
            (999_000, "999 KB"),
            (999_001, "1.0 MB"),
            (1_000_000, "1.0 MB"),
            (1_000_001, "1.1 MB"),
            (9_900_000, "9.9 MB"),
            (9_900_001, "10 MB"),
            (10_000_001, "11 MB"),
            (999_000_000, "999 MB"),
            (999_000_001, "1.0 GB"),
            (4_250_000_000, "4.3 GB"),
            (120_000_000_000, "120 GB"),
        ];
        for (bytes, expected) in sizes {
            assert_eq!(size(bytes), expected, "{bytes}");
        }
        assert!(size(u64::MAX).ends_with(" GB"));
    }
}
