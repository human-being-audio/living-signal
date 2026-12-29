//! Beat anchors are a draft until Apply. The player hears the old
//! song throughout a gesture. Editing the file itself is never needed.

mod input;
mod panel;
mod pitch;
mod waveform;

use std::collections::{HashMap, HashSet};

use project::{Anchor, AnchorDraft};
use rune::Tx;
use studio::{Pitch, PitchSearch, Studio};
use timing::Quarters;

use crate::{Window, selection::Revision, sound_edits::Target};
use input::Fields;
pub(crate) use panel::{opener, view};

const BUTTON: &str = "beat-anchors";
const WAVE: &str = "anchor-frame";
const EMPTY: &str = "Choose a clip with a sound";
const RANGE: &str = "Choose two anchors farther apart";
const WIDTH: f32 = 528.0;

#[derive(Clone, Copy)]
struct Side {
    clip: usize,
    cut: usize,
    outgoing: bool,
    backwards: bool,
    microphones: usize,
}

struct Selection {
    target: Target,
    clips: Vec<usize>,
    sides: Vec<Side>,
    linkable: bool,
    revision: Revision,
}

impl Selection {
    fn new(window: &Window, target: Target) -> Result<Self, &'static str> {
        let project = window.studio.project();
        let clips = match target {
            Target::Clip => vec![window.open.as_ref().ok_or(EMPTY)?.clip],
            Target::Arrangement => {
                let mut seen = HashSet::new();
                window
                    .arranged
                    .selected
                    .iter()
                    .map(|(_, p)| p.clip as usize)
                    .filter(|i| seen.insert(*i))
                    .collect()
            }
        };
        let mut sides = Vec::new();
        let mut group = None;
        let mut linkable = false;
        let groups: HashMap<_, _> = project
            .comps
            .iter()
            .filter(|g| g.members.len() > 1)
            .flat_map(|g| {
                g.members
                    .iter()
                    .map(move |m| (m.clip, (g.id, g.members.len())))
            })
            .collect();
        for &clip in &clips {
            let c = project.clips.get(clip).ok_or(EMPTY)?;
            let linked = groups.get(&c.id);
            for (cut, source) in c.sounds.iter().enumerate() {
                for reading in source.readings() {
                    // The Take lanes editor links microphones. Don't
                    // offer to link all their passes a second time.
                    let key = reading
                        .map
                        .ok_or_else(|| linked.map_or((c.id, reading.sound), |&(id, _)| (id, id)));
                    linkable |= key != *group.get_or_insert(key);
                }
                let side = Side {
                    clip,
                    cut,
                    outgoing: false,
                    backwards: source.reading.backwards,
                    microphones: linked.map_or(1, |&(_, n)| n),
                };
                sides.push(side);
                if let Some(join) = &source.crossfade {
                    sides.push(Side {
                        outgoing: true,
                        backwards: join.reading.backwards,
                        ..side
                    });
                }
            }
        }
        Ok(Self {
            target,
            clips,
            sides,
            linkable,
            revision: window.revision(),
        })
    }

    fn anchor(&self) -> &'static str {
        match self.target {
            Target::Arrangement => "clip-actions",
            Target::Clip => BUTTON,
        }
    }

    fn current(&self, window: &Window) -> bool {
        self.revision == window.revision()
            && (self.target != Target::Clip
                || window
                    .open
                    .as_ref()
                    .is_some_and(|open| self.clips.first() == Some(&open.clip)))
    }
}

pub(crate) struct Preview {
    selection: Selection,
    side: usize,
    draft: AnchorDraft,
    active: usize,
    fields: Fields,
    tuner: pitch::Tuner,
    search: Option<PitchSearch>,
    original: Option<sound::Sound>,
    pending: Option<u64>,
    loading_error: Option<String>,
    error: Option<&'static str>,
    separate: bool,
    linked: bool,
    dirty: bool,
    zoom: u32,
    grab: Option<waveform::Grab>,
}

impl Preview {
    fn new(window: &mut Window, target: Target) -> Result<Self, &'static str> {
        let selection = Selection::new(window, target)?;
        let first = selection.sides.first().ok_or(EMPTY)?;
        let draft = window
            .studio
            .project()
            .beat_anchors(first.clip, first.cut)?;
        let fields = Fields::new(&draft.points()[0]);
        let mut p = Self {
            selection,
            tuner: pitch::Tuner::new(draft.tuning()),
            search: None,
            side: 0,
            draft,
            active: 0,
            fields,
            original: None,
            pending: None,
            loading_error: None,
            error: None,
            separate: false,
            linked: false,
            dirty: false,
            zoom: 0,
            grab: None,
        };
        p.prepare(&mut window.studio);
        Ok(p)
    }

    fn prepare(&mut self, studio: &mut Studio) {
        self.search = None;
        self.pending = None;
        self.loading_error = None;
        let ready = studio
            .prepare_originals(&self.draft.originals())
            .and_then(|ok| {
                if ok {
                    studio.prepare_original(self.draft.file().id)
                } else {
                    Ok(None)
                }
            });
        match ready {
            Ok(Some(file)) => {
                self.original = Some(file);
                match studio.prepare_pitch(&self.draft) {
                    Ok(Pitch::Ready) => {}
                    Ok(Pitch::Loading) => self.pending = Some(studio.news()),
                    Ok(Pitch::Measuring(job)) => self.search = Some(job),
                    Err(why) => self.loading_error = Some(why),
                }
            }
            Ok(None) => self.pending = Some(studio.news()),
            Err(why) => self.loading_error = Some(why),
        }
    }

    fn problem(&self) -> Option<&str> {
        if self.search.is_some() {
            return Some("Reading the recordings for Keep pitch…");
        }
        if self.pending.is_some() {
            return Some("Loading the original recording…");
        }
        self.loading_error
            .as_deref()
            .or(self.fields.invalid)
            .or(self.tuner.invalid)
            .or(self.error)
    }

    fn ready(&self) -> bool {
        self.problem().is_none() && self.grab.is_none() && (self.dirty || !self.draft.follows())
    }

    fn can_stop(&self) -> bool {
        self.draft.follows()
            && !self.dirty
            && self.fields.invalid.is_none()
            && self.tuner.invalid.is_none()
            && self.grab.is_none()
    }

    fn side(&self) -> Side {
        self.selection.sides[self.side]
    }

    fn point(&self) -> &Anchor {
        &self.draft.points()[self.active]
    }

    fn limits(&self) -> [u64; 2] {
        let points = self.draft.points();
        let low = self
            .active
            .checked_sub(1)
            .map_or(0, |i| points[i].frame + 1);
        let high = points
            .get(self.active + 1)
            .map_or(self.draft.file().frames, |p| p.frame - 1);
        [low, high]
    }

    fn select(&mut self, index: usize) {
        self.active = index.min(self.draft.points().len() - 1);
        self.fields = Fields::new(self.point());
        self.error = None;
    }

    fn reset(&mut self, studio: &mut Studio, index: usize) {
        let Some(side) = self.selection.sides.get(index) else {
            return;
        };
        match studio
            .project()
            .anchors_for(side.clip, side.cut, side.outgoing)
        {
            Err(why) => self.error = Some(why),
            Ok(draft) => {
                self.side = index;
                self.tuner = pitch::Tuner::new(draft.tuning());
                self.draft = draft;
                self.dirty = false;
                self.linked = false;
                self.separate = false;
                self.original = None;
                self.zoom = 0;
                self.grab = None;
                self.select(0);
                self.prepare(studio);
            }
        }
    }

    fn link(&mut self, studio: &mut Studio) {
        let clips = if self.linked {
            &[][..]
        } else {
            &self.selection.clips
        };
        if let Err(why) = self.draft.link(clips) {
            self.error = Some(why);
            return;
        }
        self.error = None;
        self.linked = !self.linked;
        self.dirty = self.draft.edited();
        self.prepare(studio);
    }

    fn separate(&mut self, studio: &mut Studio) {
        self.separate = !self.separate;
        self.draft.make_independent(self.separate);
        self.dirty = self.draft.edited();
        self.error = None;
        self.prepare(studio);
    }

    fn put(&mut self, beat: Quarters, frame: u64) {
        self.error = self.draft.set(self.active, beat, frame).err();
        if self.grab.is_none() {
            self.dirty = self.draft.edited();
        }
    }

    fn move_to(&mut self, frame: u64) {
        let [lo, hi] = self.limits();
        self.put(self.point().beat, frame.clamp(lo, hi));
        self.fields = Fields::new(self.point());
    }

    fn add(&mut self, at: Option<u64>) {
        match self
            .between(at)
            .and_then(|(beat, frame)| self.draft.insert(beat, frame))
        {
            Ok(i) => {
                self.select(i);
                self.dirty = self.draft.edited();
            }
            Err(why) => self.error = Some(why),
        }
    }

    /// The nearest simple beat between these neighbours. A player
    /// can type an exact destination for the new anchor immediately.
    fn between(&self, at: Option<u64>) -> Result<(Quarters, u64), &'static str> {
        let points = self.draft.points();
        let right = at.map_or((self.active + 1).min(points.len() - 1), |f| {
            points.partition_point(|p| p.frame < f)
        });
        let b = points.get(right).ok_or(RANGE)?;
        let a = points
            .get(right.checked_sub(1).ok_or(RANGE)?)
            .ok_or(RANGE)?;
        let frame = at.unwrap_or(a.frame.midpoint(b.frame));
        if !(a.frame + 1..b.frame).contains(&frame) {
            return Err(RANGE);
        }
        let span = b.beat.minus(a.beat).map_err(|_| RANGE)?;
        let (n, d) = span.ratio();
        let count = n.checked_mul((frame - a.frame).into()).ok_or(RANGE)?;
        let parts = d.checked_mul((b.frame - a.frame).into()).ok_or(RANGE)?;
        let offset = Quarters::from_ratio(count, parts).ok_or(RANGE)?;
        let beat = a.beat.plus(offset).map_err(|_| RANGE)?;
        // Prefer a nearby sixteenth when pressing on the waveform.
        if at.is_some() || beat.ratio().1 > 65_536 {
            let (top, bottom) = beat.ratio();
            for division in [4, 16, 256, 65_536] {
                let scaled = top
                    .checked_mul(division)
                    .and_then(|x| x.checked_add(bottom / 2))
                    .ok_or(RANGE)?;
                let point = Quarters::from_ratio(scaled / bottom, division).ok_or(RANGE)?;
                if a.beat < point && point < b.beat {
                    return Ok((point, frame));
                }
            }
        }
        Ok((beat, frame))
    }

    fn remove(&mut self) {
        if let Err(why) = self.draft.remove(self.active) {
            self.error = Some(why);
        } else {
            self.select(self.active);
            self.dirty = self.draft.edited();
        }
    }

    fn hit(&self, next: bool) -> Option<u64> {
        let frames = self.original.as_ref()?.attacks(false);
        let [first, last] = self.limits();
        let here = self.point().frame;
        let index = if next {
            frames.partition_point(|&f| f as u64 <= here)
        } else {
            frames
                .partition_point(|&f| (f as u64) < here)
                .checked_sub(1)?
        };
        let at = *frames.get(index)? as u64;
        (first <= at && at <= last).then_some(at)
    }
}

impl Window {
    /// Open a draft for the active source without using any audio hardware.
    pub fn show_beat_anchors(&mut self, index: usize) {
        if let Ok(mut p) = Preview::new(self, Target::Clip) {
            p.select(index);
            self.anchors = Some(Box::new(p));
        }
    }

    pub(crate) fn measuring_pitch(&self) -> bool {
        self.anchors.as_ref().is_some_and(|p| p.search.is_some())
    }

    pub(crate) fn tidy_anchors(&mut self) {
        if self
            .anchors
            .as_ref()
            .is_some_and(|p| !p.selection.current(self))
        {
            self.anchors = None;
        } else if let Some(p) = &mut self.anchors {
            p.read_fields();
            p.read_tuning();
            if let Some(search) = &mut p.search
                && let Some(result) = search.finish(&mut p.draft)
            {
                p.search = None;
                p.loading_error = result.err().map(str::to_owned);
            }
            if p.pending.is_some_and(|seen| seen != self.studio.news()) {
                p.prepare(&mut self.studio);
            }
        }
    }
}

pub(crate) fn open(window: &mut Window, target: Target, tx: &mut Tx) {
    match Preview::new(window, target) {
        Ok(p) => {
            window.anchors = Some(Box::new(p));
            tx.focus(WAVE, true);
        }
        Err(why) => window.studio.report(why.into()),
    }
}

pub(crate) fn close(window: &mut Window, tx: &mut Tx) {
    if let Some(p) = window.anchors.take() {
        tx.focus(p.selection.anchor(), true);
    }
}

fn apply(window: &mut Window, tx: &mut Tx) {
    finish(window, tx, false);
}

fn finish(window: &mut Window, tx: &mut Tx, stop: bool) {
    window.tidy_anchors();
    let Some(p) = &mut window.anchors else { return };
    let edit = if stop && p.can_stop() {
        p.draft.stop_following()
    } else if !stop && p.ready() {
        p.draft.edit()
    } else {
        return;
    };
    match edit {
        Err(why) => p.error = Some(why),
        Ok(edit) => {
            let target = p.selection.target;
            close(window, tx);
            target.commit(window, Ok(edit));
        }
    }
}
