//! Which track has which color, and whether it is heard at all.

use project::{Project, Slot};

use crate::{
    Window,
    mixer::Which,
    theme::{Paint, Theme},
};

/// Which tracks can reach the mix under the current faders, mutes
/// and solos, even when no clip is playing. Follow each open route
/// backwards from the mix at most once.
fn heard(project: &Project) -> Vec<bool> {
    let mix = project.tracks.len();
    // First the tracks and the master, then the sends of each track.
    let gains = project.gains().into_iter();
    let mut open = gains.map(|gain| gain.iter().any(|&side| side > 0.0));
    let mut into = vec![vec![]; mix + 1];
    let mut lead = |from: usize, to: usize, is_open: Option<bool>| {
        if let Some(ways) = into.get_mut(to).filter(|_| is_open == Some(true)) {
            ways.push(from);
        }
    };
    for (at, track) in project.tracks.iter().enumerate() {
        lead(at, track.into.map_or(mix, |to| to as usize), open.next());
    }
    let is_mix_open = open.next() == Some(true);
    for (at, track) in project.tracks.iter().enumerate() {
        for send in &track.sends {
            lead(at, send.to as usize, open.next());
        }
    }
    let mut heard = vec![false; mix];
    let mut ready = if is_mix_open { vec![mix] } else { vec![] };
    while let Some(at) = ready.pop() {
        for &from in &into[at] {
            if !std::mem::replace(&mut heard[from], true) {
                ready.push(from);
            }
        }
    }
    heard
}

impl Window {
    /// Work out what every track looks like, before anything is drawn.
    pub(crate) fn mix_paints(&self, theme: &Theme) {
        let project = self.studio.project();
        let heard = heard(project);
        let paint = |track: usize| {
            if heard[track] {
                theme.paint(project.hue(track))
            } else {
                theme.hushed()
            }
        };
        *self.paints.borrow_mut() = (0..heard.len()).map(paint).collect();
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

    /// Drums and Bass, a return, a second return and a group with Drums in it.
    fn routed() -> Project {
        let mut song = jam();
        for _ in 0..2 {
            song.apply(&Edit::AddReturn);
        }
        song.apply(&Edit::AddTrack);
        song.tracks[0].into = Some(4);
        song
    }

    fn share(track: usize, to: usize, volume: f32, before_volume: bool) -> Edit {
        Edit::Send {
            track,
            to,
            volume: Some(volume),
            before_volume,
        }
    }

    /// The headless routing tests hear the same ways.
    #[test]
    fn a_track_is_colored_while_any_way_to_the_speakers_is_open() {
        let song = routed();
        let id = |track: usize| song.tracks[track].id;
        let mute = |part| Edit::set(part, What::MUTED, true);
        let drums = |edits: &[Edit]| colored(&song, edits)[0];
        let group = mute(id(4));
        assert!(!drums(std::slice::from_ref(&group)));
        let send = share(0, 2, 0.0, false);
        let both = [group.clone(), send.clone()];
        assert!(drums(&both));
        let and = |more: &[Edit]| drums(&[&both[..], more].concat());
        assert!(!and(&[mute(id(2))]), "the return is muted");
        assert!(!and(&[Edit::set(id(2), What::VOLUME, -60.0)]));
        assert!(!and(&[mute(id(0))]), "mute closes every share");
        assert!(!and(&[mute(song.master.id)]));
        assert!(!and(&[Edit::set(id(0), What::VOLUME, -60.0)]));
        // One closed way does not hide another.
        assert!(and(&[mute(id(2)), share(0, 3, -12.0, false)]));
        // A return can go on into another one.
        let onward = [
            Edit::set(id(2), What::VOLUME, -60.0),
            share(2, 3, 0.0, true),
        ];
        assert!(and(&onward));
        assert!(!and(&[&onward[..], &[mute(id(3))]].concat()));
        // Solo of the other track closes the share as well. Solo of the
        // return keeps what feeds it.
        assert!(!and(&[Edit::Solo { track: 1, on: true }]));
        assert!(and(&[Edit::Solo { track: 2, on: true }]));
    }

    #[test]
    fn a_share_from_before_the_volume_keeps_the_color_with_the_fader_down() {
        let song = routed();
        let down = Edit::set(song.tracks[1].id, What::VOLUME, -60.0);
        let bass = |edits: &[Edit]| colored(&song, edits)[1];
        assert!(!bass(std::slice::from_ref(&down)));
        assert!(!bass(&[down.clone(), share(1, 2, 0.0, false)]));
        assert!(bass(&[down.clone(), share(1, 2, 0.0, true)]));
        let mute = Edit::set(song.tracks[1].id, What::MUTED, true);
        assert!(!bass(&[down, share(1, 2, 0.0, true), mute]));
    }
}
