//! Where somebody can be in the list with the keyboard, line by line.

use project::Id;
use rune::{Key, LiveRegion, Tx};

use super::{ALL, Do, List, OPENER, passes};
use crate::Window;

/// Something that can have focus. There is one line for each take, one for its passes, and
/// one for each of those while they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    Take(Id, Do),
    Passes(Id),
    Pass(Id, u64),
}

impl Stop {
    pub(super) fn key(self) -> String {
        match self {
            Self::Take(take, on) => on.key(take),
            Self::Passes(take) => format!("passes-{}", take.get()),
            Self::Pass(take, number) => format!("Capture-{}", passes::key(take, number)),
        }
    }

    const fn take(self) -> Id {
        match self {
            Self::Take(take, _) | Self::Passes(take) | Self::Pass(take, _) => take,
        }
    }

    /// The first thing on the same line.
    const fn line(self) -> Self {
        match self {
            Self::Take(take, _) => Self::Take(take, Do::Capture),
            other => other,
        }
    }

    /// What has this key on the line that begins with this.
    fn called(self, key: &str) -> Option<Self> {
        let all = match self {
            Self::Take(take, _) => Do::BOTH.map(|on| Self::Take(take, on)),
            other => [other; 2],
        };
        all.into_iter().find(|stop| stop.key() == key)
    }

    /// The ring is only for somebody who has used the keyboard.
    pub(super) fn seek(self, tx: &mut Tx) {
        let ring = tx.focus_visible();
        if let Self::Pass(take, number) = self {
            // Its row is only there near what can be seen, and the place that it is in can be
            // out of sight as well.
            tx.scroll_into_view(passes::place(take));
            tx.scroll_into_view(passes::key(take, number));
            tx.focus_when_shown(self.key(), ring);
        } else {
            tx.focus(self.key(), ring);
            // Reveal the reason as well as the button, without scrolling
            // past the button to the bottom of a long list of passes.
            match self {
                Self::Take(id, _) => tx.scroll_into_view(super::header_key(id)),
                _ => tx.scroll_into_view(self.key()),
            }
        }
    }
}

impl List {
    /// From top to bottom.
    pub(super) fn lines(&self) -> Vec<Stop> {
        let mut lines = vec![];
        for take in self.rows() {
            lines.push(Stop::Take(take.id, Do::Capture));
            if !take.passes.is_empty() {
                lines.push(Stop::Passes(take.id));
            }
            if self.is_unfolded(take.id) {
                let passes = take.passes.iter();
                lines.extend(passes.map(|pass| Stop::Pass(take.id, pass.number)));
            }
        }
        lines
    }

    /// Whoever was on a take that is gone goes on with the next one.
    pub(crate) fn keep_focus(&mut self, tx: &mut Tx) {
        let now = self.lines();
        let Some(shown) = &mut self.shown else {
            return;
        };
        if let Some(row) = shown.told.take() {
            // A reason already on screen won't announce itself again.
            if let Some(asked) = &self.asked
                && asked.pass.is_none()
                && let Some(why) = asked.why.as_deref()
                && shown
                    .takes
                    .list
                    .iter()
                    .any(|take| take.id == asked.take && take.refusal.as_deref() == Some(why))
            {
                tx.announce(why, LiveRegion::Polite);
            }
            tx.scroll_into_view(row);
        }
        if shown.lines == now {
            return;
        }
        let before = std::mem::replace(&mut shown.lines, now);
        let now = &shown.lines;
        let Some(focused) = tx.focused().map(str::to_owned) else {
            return;
        };
        let was = before.iter().find_map(|line| line.called(&focused));
        let Some(was) = was else {
            if now.is_empty() && focused == ALL {
                tx.focus(OPENER, tx.focus_visible());
            }
            return;
        };
        if now.contains(&was.line()) {
            return;
        }
        let takes = |lines: &[Stop]| -> Vec<Id> {
            let takes = lines.iter().filter(|line| matches!(line, Stop::Take(..)));
            takes.map(|line| line.take()).collect()
        };
        let (gone, left) = (takes(&before), takes(now));
        if left.contains(&was.take()) {
            // It was folded.
            return Stop::Passes(was.take()).seek(tx);
        }
        let row = gone.iter().position(|take| *take == was.take());
        let next = row.and_then(|row| left.get(row).or_else(|| left.last()));
        let on = match was {
            Stop::Take(_, on) => on,
            _ => Do::Capture,
        };
        match next {
            Some(next) => Stop::Take(*next, on).seek(tx),
            None => tx.focus(OPENER, tx.focus_visible()),
        }
    }
}

/// Up and down go from line to line. Left and right go between the two buttons of a take,
/// and unfold and fold its passes.
pub(super) fn go(window: &mut Window, stop: Stop, key: &Key, tx: &mut Tx) -> bool {
    let lines = window.takes.lines();
    let Some(at) = lines.iter().position(|line| *line == stop.line()) else {
        return false;
    };
    // The first and the last of the passes, or of the takes.
    let is_alike = |line: &&Stop| match (stop, line) {
        (Stop::Pass(take, _), Stop::Pass(its, _)) => take == *its,
        (Stop::Pass(..), _) => false,
        (_, line) => matches!(line, Stop::Take(..)),
    };
    let to = match key {
        Key::Up => lines.get(at.saturating_sub(1)),
        Key::Down => lines.get(at + 1).or(lines.last()),
        Key::Home => lines.iter().find(is_alike),
        Key::End => lines.iter().rfind(is_alike),
        Key::Left | Key::Right => return aside(window, stop, *key == Key::Right, tx),
        _ => return false,
    };
    let to = match (to, stop) {
        (Some(Stop::Take(take, _)), Stop::Take(_, on)) => Stop::Take(*take, on),
        (Some(to), _) => *to,
        (None, _) => return false,
    };
    to.seek(tx);
    true
}

fn aside(window: &mut Window, stop: Stop, right: bool, tx: &mut Tx) -> bool {
    match stop {
        Stop::Take(take, _) => {
            let on = if right { Do::Discard } else { Do::Capture };
            Stop::Take(take, on).seek(tx);
        }
        Stop::Passes(take) if right && window.takes.is_unfolded(take) => {
            let mut passes = window.takes.lines().into_iter();
            let first = passes.find(|line| matches!(line, Stop::Pass(..)));
            if let Some(first) = first {
                first.seek(tx);
            }
        }
        Stop::Passes(take) => window.switch_passes(take, right, tx),
        Stop::Pass(take, _) if !right => Stop::Passes(take).seek(tx),
        Stop::Pass(..) => return false,
    }
    true
}
