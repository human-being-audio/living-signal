//! Which track has which color, and whether it is heard at all.

use project::{Slot, Strip};

use crate::{
    Window,
    mixer::Which,
    theme::{Paint, Theme},
};

impl Window {
    /// Work out what every track looks like, before anything is drawn.
    pub(crate) fn mix_paints(&self, theme: &Theme) {
        let project = self.studio.project();
        let count = project.tracks.len();
        let mixed = project.mixed();
        let is_open = |strip: Strip| {
            let mut gains = mixed.iter().filter(|(other, _)| *other == strip);
            gains.any(|(_, gains)| gains.iter().any(|&gain| gain > 0.0))
        };
        // One that goes into a group is only heard if that is.
        let is_heard = |track: usize| {
            let on = |&at: &usize| project.tracks.get(at)?.into.map(|into| into as usize);
            let mut way = std::iter::successors(Some(track), on).take(count);
            way.all(|at| is_open(Strip::Track(project.tracks[at].id))) && is_open(Strip::Mix)
        };
        let paint = |track: usize| {
            if is_heard(track) {
                theme.paint(project.hue(track))
            } else {
                theme.hushed()
            }
        };
        *self.paints.borrow_mut() = (0..count).map(paint).collect();
    }

    /// What a track looks like. The mix is all of them together, which is white.
    pub(crate) fn paint(&self, which: Which, theme: &Theme) -> Paint {
        let paints = self.paints.borrow();
        let own = which.and_then(|track| paints.get(track).copied());
        own.unwrap_or(Paint {
            signal: theme.progress,
            ink: theme.ground,
            ..theme.hushed()
        })
    }

    /// What a clip looks like, which is what its track does. If several have it, that is
    /// the first.
    pub(crate) fn paint_of(&self, clip: usize, theme: &Theme) -> Paint {
        let project = self.studio.project();
        let clip = u32::try_from(clip).unwrap_or(u32::MAX);
        let has_it = |track: &usize| {
            let mut placed = project.tracks[*track].placements.iter();
            let mut rows = project.scenes.iter();
            placed.any(|placed| placed.clip == clip)
                || rows.any(|row| row.slots.get(*track) == Some(&Slot::Clip(clip)))
        };
        let track = (0..project.tracks.len()).find(has_it);
        self.paint(track, theme)
    }
}

#[cfg(test)]
mod tests {
    use project::{Edit, Project, What};
    use studio::{Command, Rehearsal, Studio};

    use super::*;
    use crate::jam;

    /// Which tracks have their color.
    fn colored(project: &Project, edits: &[Edit]) -> Vec<bool> {
        let studio = Studio::new(project.clone(), Box::new(Rehearsal::default()));
        let mut window = Window::new(studio);
        for edit in edits {
            window.act(Command::Edit(edit.clone()));
        }
        let theme = Theme::of(true);
        window.mix_paints(&theme);
        let tracks = 0..project.tracks.len();
        let has = |track| window.paint(Some(track), &theme) != theme.hushed();
        tracks.map(has).collect()
    }

    #[test]
    fn a_track_that_nobody_hears_has_no_color() {
        let song = jam();
        let first = song.tracks[0].id;
        let mute = |part| Edit::set(part, What::MUTED, true);
        assert_eq!(colored(&song, &[]), [true, true]);
        assert_eq!(colored(&song, &[mute(first)]), [false, true]);
        let solo = Edit::Solo { track: 1, on: true };
        assert_eq!(colored(&song, &[solo]), [false, true]);
        let down = Edit::set(first, What::VOLUME, -60.0);
        assert_eq!(colored(&song, &[down]), [false, true]);
        assert_eq!(colored(&song, &[mute(song.master.id)]), [false, false]);
        // A group is before those that go into it.
        let mut grouped = song;
        grouped.apply(&Edit::Group(vec![1]));
        let group = grouped.tracks[1].id;
        assert_eq!(colored(&grouped, &[mute(group)]), [true, false, false]);
    }
}
