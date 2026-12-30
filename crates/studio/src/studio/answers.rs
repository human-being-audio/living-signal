//! What a window can ask about the song and about what is happening to it.

use std::{path::Path, sync::LazyLock};

use headless::{Frame, Traces};
use model::Source;
use project::{Clip, Does, Id, Project, Slot, Trigger};
use timing::{Latency, MeterMap, Quarters};

use super::{Mark, Studio};
use crate::{Controller, Now, export::Export, format, problems::About};

impl Studio {
    #[must_use]
    pub const fn project(&self) -> &Project {
        self.history.now()
    }

    /// The destination of a plain Save. Without one, ask for a name.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.revision.as_ref()?;
        self.path.as_deref()
    }

    /// We know the old name, but cannot safely replace that file.
    pub(super) const fn is_copy(&self) -> bool {
        self.path.is_some() && self.revision.is_none()
    }

    /// What the song is called: after its file, once it has one.
    #[must_use]
    pub fn name(&self) -> String {
        let file = self.path.as_ref().and_then(|path| path.file_stem());
        match (file, self.project().name.as_str()) {
            (Some(file), _) if self.is_copy() => {
                format!("{} (copy)", file.to_string_lossy())
            }
            (Some(file), _) => file.to_string_lossy().into_owned(),
            (None, "") => "Untitled".into(),
            (None, name) => name.into(),
        }
    }

    #[must_use]
    pub const fn is_playing(&self) -> bool {
        self.run != 0
    }

    /// Whether anything can be heard, as of the last [`Studio::look`]. A song that
    /// has stopped can still ring out, and somebody can play without one.
    #[must_use]
    pub const fn is_sounding(&self) -> bool {
        self.sounds || self.is_playing()
    }

    /// What is being heard, as of the last [`Studio::look`]. `None` when stopped.
    #[must_use]
    pub const fn now(&self) -> Option<&Now> {
        self.now.as_ref()
    }

    /// Where in the song it is, or where it would start.
    #[must_use]
    pub fn position(&self) -> Quarters {
        self.now.as_ref().map_or(self.start, |now| now.place)
    }

    /// The beat it starts from.
    #[must_use]
    pub const fn start(&self) -> Quarters {
        self.start
    }

    /// How fast it goes there, in quarter notes per minute.
    #[must_use]
    pub fn speed(&self) -> Quarters {
        let now = self.now.as_ref();
        now.map_or_else(|| self.speed_at(self.start), |now| now.speed)
    }

    /// How fast the song goes at a place in it.
    #[must_use]
    pub fn speed_at(&self, at: Quarters) -> Quarters {
        let point = self.project().tempo_point_at(at);
        let point = self.project().tempo_points()[point];
        if point.at == at || !point.ramp {
            return point.speed;
        }
        let tempo = self.pulse.as_ref().map(|pulse| &pulse.tempo);
        let speed = tempo.and_then(|tempo| Some(tempo.speed_at(tempo.frame_at(at).ok()?)));
        speed.unwrap_or(point.speed)
    }

    /// Where the bars of the song are.
    #[must_use]
    pub fn meters(&self) -> &MeterMap {
        static COMMON: LazyLock<MeterMap> = LazyLock::new(MeterMap::default);
        self.pulse.as_ref().map_or(&COMMON, |pulse| &pulse.meters)
    }

    /// What everything looks like that is heard now.
    #[must_use]
    pub const fn traces(&self) -> &Traces {
        &self.traces
    }

    /// The loudest that each track, and then the whole mix, has been since the
    /// last time this was asked.
    pub fn take_levels(&mut self) -> Vec<Frame> {
        let levels = std::mem::take(&mut self.levels);
        let tracks = self.project().tracks.iter();
        let strips = tracks.map(|track| Some(track.id.get())).chain([None]);
        let level = |strip| levels.get(&strip).copied().unwrap_or_default();
        strips.map(level).collect()
    }

    /// Goes up on changes other than [`Studio::now`]. Read returned keys
    /// with [`Studio::take_presses`] after every [`Studio::look`].
    #[must_use]
    pub const fn news(&self) -> u64 {
        self.news
    }

    /// Changes when a song is opened or recovered, even if its parts
    /// still have the same identities. Edits and saves leave it alone.
    #[must_use]
    pub const fn opened(&self) -> u64 {
        self.opened
    }

    /// The most serious of the things that went wrong.
    #[must_use]
    pub fn problem(&self) -> Option<&str> {
        self.problems().next()
    }

    /// Everything that went wrong, until it is dismissed or isn't so any more. The most
    /// serious comes first.
    pub fn problems(&self) -> impl ExactSizeIterator<Item = &str> {
        self.problems.words()
    }

    #[must_use]
    pub fn is_unsaved(&self) -> bool {
        self.history.is_unsaved() || self.is_turned || self.saving.is_some() || self.is_copy()
    }

    /// Which step an undo would take back.
    #[must_use]
    pub fn undo_step(&self) -> Option<Id> {
        self.history.undo_step()
    }

    /// Which step a redo would repeat.
    #[must_use]
    pub fn redo_step(&self) -> Option<Id> {
        self.history.redo_step()
    }

    #[must_use]
    pub fn undo_name(&self) -> Option<&str> {
        self.history.undo_name()
    }

    #[must_use]
    pub fn redo_name(&self) -> Option<&str> {
        self.history.redo_name()
    }

    /// Whether anything was played by hand that is not in the Arrangement yet.
    #[must_use]
    pub fn can_capture(&self) -> bool {
        self.is_touched()
            || (self.on.as_ref().is_none_or(|line| line.stopping.is_none())
                && self.takes.newest().is_some_and(|take| {
                    // It may already be on its way.
                    self.take_on_its_way() != Some(take.label.id)
                }))
    }

    /// The takes that wait, the newest first, and whether `Capture` means each. Unlike
    /// [`Studio::takes`] this doesn't ask the disk.
    pub fn waiting_takes(&self) -> impl Iterator<Item = (Id, bool)> {
        let newest = self.takes.newest().map(|take| take.label.id);
        let waiting = self.takes.waiting().map(|take| take.label.id);
        waiting.map(move |id| (id, newest == Some(id)))
    }

    /// The one of them that is being captured, or that a pass is being captured of.
    #[must_use]
    pub fn take_on_its_way(&self) -> Option<Id> {
        self.queued_capture()
            .or_else(|| Some(self.making.as_ref()?.of?.take))
    }

    /// The pass that is being captured by itself, by its take and its number.
    #[must_use]
    pub fn pass_on_its_way(&self) -> Option<(Id, u64)> {
        let of = self.making.as_ref()?.of?;
        Some((of.take, of.pass?))
    }

    /// Why the last Capture didn't work, until somebody dismisses that or another one does.
    #[must_use]
    pub fn refused_capture(&self) -> Option<&str> {
        self.problems.of(About::Recording, "capture")
    }

    pub(super) fn is_touched(&self) -> bool {
        self.now.as_ref().is_some_and(|now| now.touched)
    }

    /// How far an export is, in percent, while there is one.
    #[must_use]
    pub fn exporting(&self) -> Option<u32> {
        self.export.as_ref().map(Export::progress)
    }

    /// What an export is doing, while there is one: how far it is, or which plugins it
    /// waits for before it can begin.
    #[must_use]
    pub fn export_progress(&self) -> Option<String> {
        let export = self.export.as_ref()?;
        Some(match export.waits_for() {
            Some(plugins) => format!("Waiting for {plugins}"),
            None => format!("Exporting {}%", export.progress()),
        })
    }

    /// Where the last export went, until that is dismissed.
    #[must_use]
    pub fn exported(&self) -> Option<&Path> {
        Some(&self.exported.as_ref()?.folder)
    }

    /// Where an export went and how far in the first beat is.
    #[must_use]
    pub fn export_notice(&self) -> Option<&str> {
        Some(&self.exported.as_ref()?.notice)
    }

    /// The way in for pads and knobs.
    #[must_use]
    pub fn controller(&self) -> Controller {
        self.controller.clone()
    }

    /// What the next pad or knob to be touched will do.
    #[must_use]
    pub fn learning(&self) -> Option<Does> {
        self.controller.learning()
    }

    /// The track that keys play, unless something is mapped to them.
    #[must_use]
    pub fn plays_on(&self) -> Option<usize> {
        let id = self.controller.plays_on()?;
        let mut tracks = self.project().tracks.iter();
        tracks.position(|track| track.id.get() == id)
    }

    /// The pad or knob that does something.
    #[must_use]
    pub fn trigger(&self, does: Does) -> Option<Trigger> {
        let does = self.project().binding(does);
        let mut mappings = self.project().mappings.iter();
        let mapping = mappings.find(|mapping| mapping.does == does);
        mapping.map(|mapping| mapping.trigger)
    }

    /// The track and place of each device that this computer doesn't have.
    #[must_use]
    pub fn missing(&self) -> &[(usize, usize)] {
        &self.missing
    }

    /// What delays each track and by how much, longest first.
    #[must_use]
    pub fn latencies(&self) -> &[Vec<(String, Latency)>] {
        &self.latencies
    }

    /// What every device of each track is called, and how much it delays. There
    /// are none while some device can't be played.
    #[must_use]
    pub fn names(&self) -> &[Vec<(String, Latency)>] {
        &self.names
    }

    /// From a sound being made until it is heard, on the slowest track. The
    /// others are held back to match, so that they stay together.
    #[must_use]
    pub fn latency(&self) -> Latency {
        self.slowest().map_or(Latency::ZERO, |(_, latency)| latency)
    }

    /// The track that delays all of them, and by how much.
    pub(super) fn slowest(&self) -> Option<(&[(String, Latency)], Latency)> {
        let whole = |track: &'_ Vec<(String, Latency)>| {
            let frames = track.iter().map(|(_, latency)| latency.get());
            Latency::new(frames.fold(0, u32::saturating_add))
        };
        let tracks = self.latencies.iter();
        let tracks = tracks.map(|track| (track.as_slice(), whole(track)));
        tracks.max_by_key(|&(_, latency)| latency)
    }

    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.held_rate.unwrap_or_else(|| self.venue.sample_rate())
    }

    /// Where something will land, and what put it there if it came too late for
    /// the bar before.
    #[must_use]
    pub fn point(&self, at: Quarters, held: bool) -> String {
        if held
            && let Some(now) = &self.now
            && let Some(track) = now
                .tracks
                .iter()
                .position(|on| on.next.is_some_and(|n| n.at == at && n.held))
        {
            return self.launch_point(track, at, true);
        }
        let at = format::point(at, self.meters());
        let slowest = self.slowest().filter(|_| held);
        let Some((name, latency)) = slowest.and_then(|(track, _)| track.first()) else {
            return at;
        };
        let latency = format::latency(*latency, self.sample_rate());
        format!("{at} · {name} {latency}")
    }

    /// A queued slot may be one of several on the same bar, with
    /// different deadlines. Give it the cause kept at launch time.
    #[must_use]
    pub fn launch_point(&self, track: usize, at: Quarters, held: bool) -> String {
        let label = format::point(at, self.meters());
        if held
            && let Some(now) = &self.now
            && let Some(next) = now.tracks.get(track).and_then(|on| on.next)
            && next.held
            && next.at == at
            && let Some(on) = self.project().tracks.get(track)
            && let Some((name, delay)) = now.causes.get(&on.id.get())
        {
            let duration = format::latency(*delay, self.sample_rate());
            return format!("{label} · {name} {duration}");
        }
        label
    }

    #[must_use]
    pub fn slot(&self, track: usize, row: usize) -> Slot {
        let row = self.project().scenes.get(row);
        let slot = row.and_then(|row| row.slots.get(track));
        slot.copied().unwrap_or_default()
    }

    /// The clip in a slot.
    #[must_use]
    pub fn clip(&self, track: usize, row: usize) -> Option<&Clip> {
        match self.slot(track, row) {
            Slot::Clip(clip) => self.project().clips.get(clip as usize),
            Slot::Empty | Slot::Stop | Slot::BackToArrangement => None,
        }
    }

    /// How a slot looks now.
    #[must_use]
    pub fn mark(&self, track: usize, row: usize) -> Mark {
        let destination = match self.slot(track, row) {
            Slot::Empty => return Mark::Empty,
            Slot::Stop => Source::Stopped,
            Slot::BackToArrangement => Source::Arrangement,
            Slot::Clip(id) => Source::Launcher(model::ClipId::new(id)),
        };
        let Some(on) = self.now.as_ref().and_then(|now| now.tracks.get(track)) else {
            return Mark::Ready;
        };
        // The same clip can be in several rows, and only one was launched. A
        // stop or a hand-over is done as soon as it has happened.
        let plays = on.row == Some(row)
            && on.source == destination
            && matches!(on.source, Source::Launcher(_));
        match on.next {
            Some(next)
                if next.to == Source::Stopped
                    && (plays || (next.row == Some(row) && next.to == destination)) =>
            {
                Mark::Stopping {
                    at: next.at,
                    held: next.held,
                }
            }
            Some(next) if next.row == Some(row) && next.to == destination => Mark::Queued {
                at: next.at,
                held: next.held,
            },
            _ if plays => Mark::Playing,
            _ => Mark::Ready,
        }
    }

    /// Where a launch will land that latency moved, and the device that did it.
    /// `None` once it is heard.
    #[must_use]
    pub fn held(&self) -> Option<String> {
        let mut tracks = self.now.as_ref()?.tracks.iter().enumerate();
        let (track, next) = tracks
            .find_map(|(track, on)| on.next.filter(|next| next.held).map(|next| (track, next)))?;
        Some(self.launch_point(track, next.at, true))
    }

    /// How far a track is through the clip that was launched on it, up to 1.
    #[must_use]
    pub fn progress(&self, track: usize) -> Option<f32> {
        let now = self.now.as_ref()?;
        let on = now.tracks.get(track)?;
        let Source::Launcher(clip) = on.source else {
            return None;
        };
        let length = self.project().clips.get(clip.get() as usize)?.length;
        let into = now.position.minus(on.since?).ok()?;
        progress(into, length)
    }

    /// How far a clip is through itself on the first track that plays it, up to 1.
    #[must_use]
    pub fn inside(&self, clip: usize) -> Option<f32> {
        let now = self.now.as_ref()?;
        let length = self.project().clips.get(clip)?.length;
        let mut on = now.tracks.iter().zip(&self.project().tracks);
        let into = on.find_map(|(on, track)| match on.source {
            Source::Launcher(id) if id.get() as usize == clip => now.position.minus(on.since?).ok(),
            Source::Arrangement => track.placements.iter().find_map(|placed| {
                let into = now.place.minus(placed.at).ok()?;
                let here = into >= Quarters::ZERO && into < placed.length;
                let here = here && placed.clip as usize == clip;
                here.then(|| into.plus(placed.offset).ok()).flatten()
            }),
            Source::Launcher(_) | Source::Stopped => None,
        })?;
        progress(into, length)
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "it is drawn, and a pixel is far coarser"
)]
fn progress(into: Quarters, length: Quarters) -> Option<f32> {
    // Do all the wrapping in the player's exact unit before rounding
    // the result for the screen.
    let inside = model::Clip::wrap(into, length).ok()?;
    let share = |(top, bottom): (i128, i128)| top as f64 / bottom as f64;
    Some((share(inside.ratio()) / share(length.ratio())) as f32)
}
