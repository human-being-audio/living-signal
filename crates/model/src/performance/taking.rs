//! What was played, written down as a song.

mod age;
mod chance;

use age::Ages;
use timing::{MeterMap, OutOfRange, Pass, Quarters};

use super::{Performance, Source, recording::Target};
use crate::{Clip, Placement, Song, SongError, keys, segment::Segment, written};

/// What one pass of the loop would leave in the Arrangement.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub pass: i64,
    pub song: Song,
}

impl Performance {
    /// The song with this performance written into its Arrangement up to
    /// `until`. The Arrangement carries on from there. A song that loops is
    /// written out pass after pass instead, with its tempo and its bars, and ends at
    /// `until`.
    ///
    /// # Errors
    /// A position does not fit, or the loop starts or ends inside a ramp.
    pub fn capture(&self, song: &Song, until: Quarters) -> Result<Song, SongError> {
        let pulse = written::pulse(&self.route, song.pulse(), until)?;
        let straight = self.route.is_straight();
        let mut score = self.score(song, until, straight)?;
        let clips = &mut score.clips;
        let mut ages = Ages::new(self, &pulse.tempo, Quarters::ZERO, clips.all.len());
        let mut tracks = vec![];
        for (track, mut written) in score.tracks.drain(..).enumerate() {
            if !straight {
                let mut corrected = vec![];
                for placed in written {
                    // The source can come from a launch removed during
                    // this run. Its notes and cuts are shared.
                    let clip = clips
                        .all
                        .get(placed.clip.index())
                        .ok_or(OutOfRange)?
                        .clone();
                    let part = Segment::of(&clip, &placed)?;
                    ages.write(track, part, &mut clips.all, &mut corrected)?;
                }
                written = corrected;
            }
            self.write_sound(song, track, until, clips, &mut written, Target::Arrangement)?;
            self.write_keys(song, track, until, clips, &mut written)?;
            tracks.push(written);
        }
        let controls = (0..self.hands.len())
            .map(|control| self.written_control(song, control, until, !straight));
        let controls = controls.collect::<Result<_, OutOfRange>>()?;
        let near_limit = score.near_limit();
        let mut written = Song::new(pulse, score.clips.all, tracks)?.with_controls(controls)?;
        if !straight {
            written.mark_unrolled(song.pulse());
        }
        Ok(written.starting_like(song, near_limit))
    }

    /// Each pass of the loop up to `until`, as its own version of the song.
    /// Without a loop there is only one.
    ///
    /// # Errors
    /// A position does not fit.
    pub fn takes(&self, song: &Song, until: Quarters) -> Result<Vec<Take>, SongError> {
        if self.route.is_straight() {
            let song = self.capture(song, until)?;
            return Ok(vec![Take { pass: 0, song }]);
        }
        self.passes(song, until)?.collect()
    }

    /// The passes of a loop one after another, from either end, so that nobody has to hold
    /// them all. Each is as large as the song.
    ///
    /// # Errors
    /// A position does not fit.
    pub fn passes<'a>(
        &'a self,
        song: &'a Song,
        until: Quarters,
    ) -> Result<impl DoubleEndedIterator<Item = Result<Take, SongError>> + 'a, SongError> {
        let lines = self.lines(song, until)?;
        let all = 0..=self.route.pass_at(until)?;
        Ok(all.filter_map(move |pass| {
            let cut = self.cut(song, &lines, pass, until).transpose()?;
            Some(cut.map(|song| Take { pass, song }))
        }))
    }

    /// What someone who asks to keep this gets, who has heard it up to `until`.
    /// Without a loop that is all of it. With one it is the last whole pass that
    /// differs from the song, or the one under way if none does.
    ///
    /// # Errors
    /// A position does not fit.
    pub fn take(&self, song: &Song, until: Quarters) -> Result<Song, SongError> {
        if self.route.is_straight() {
            return self.capture(song, until);
        }
        let lines = self.lines(song, until)?;
        let pass = self.route.pass_at(until)?;
        for pass in (0..pass).rev() {
            let take = self.cut(song, &lines, pass, until)?;
            if let Some(take) = take.filter(|take| take != song) {
                return Ok(take);
            }
        }
        let take = self.cut(song, &lines, pass, until)?;
        Ok(take.unwrap_or_else(|| song.clone()))
    }

    /// Everything up to a moment, pass after pass. It is written down once and
    /// then cut, because a key can be held from one pass into the next.
    fn lines(&self, song: &Song, until: Quarters) -> Result<Lines, SongError> {
        let mut lines = self.score(song, until, false)?;
        for (track, line) in lines.tracks.iter_mut().enumerate() {
            self.write_sound(song, track, until, &mut lines.clips, line, Target::Passes)?;
            self.write_keys(song, track, until, &mut lines.clips, line)?;
        }
        Ok(lines)
    }

    /// Sources first, before overlays or clock corrections can add
    /// their own clips. Include what the current song no longer has.
    fn score(&self, song: &Song, until: Quarters, whole: bool) -> Result<Lines, OutOfRange> {
        let (mut clips, mut tracks) = (song.clips().to_vec(), vec![]);
        let mut draws = chance::Draws::new(&self.route, self.start, until);
        for (track, playing) in self.tracks.iter().enumerate() {
            // A temporary cut at the capture beat can need finer
            // fractions than either end of the unchanged placement.
            let mut line = if whole && playing.switches.is_empty() {
                song.track(track).to_vec()
            } else {
                self.written(song, track, until, &mut clips)?
            };
            if whole && !playing.switches.is_empty() {
                join(song, track, until, &mut line)?;
            }
            draws.keep(&mut line, &mut clips, playing, song.track(track))?;
            tracks.push(line);
        }
        Ok(Lines {
            many_draws: draws.budget.many_draws(),
            clips: keys::Clips {
                all: clips,
                remaining: draws.budget.remaining,
            },
            tracks,
        })
    }

    /// One pass of the loop as a version of the song. `None` if it has not begun.
    fn cut(
        &self,
        song: &Song,
        lines: &Lines,
        pass: i64,
        until: Quarters,
    ) -> Result<Option<Song>, SongError> {
        let turn = self.route.pass(pass)?;
        let Pass { from, to, repeated } = turn;
        // Where in the song it begins, unless that is the start of it.
        let begins = from.map(|from| from.minus(repeated)).transpose()?;
        if from.is_some_and(|from| from >= until) {
            return Ok(None);
        }
        let until = to.map_or(until, |to| to.min(until));
        let (mut clips, mut tracks) = (song.clips().to_vec(), vec![]);
        let mut ages = Ages::new(self, song.tempo(), repeated, song.clips().len());
        for (track, line) in lines.tracks.iter().enumerate() {
            let mut take = vec![];
            if begins.is_some() {
                for placed in song.track(track) {
                    let before = segment(song, placed)?.between(None, begins)?;
                    take.extend(before.map(placement).transpose()?);
                }
            }
            let seam = take.len();
            // They are in time order and never overlap.
            let begun = |placed: &Placement| placed.end() <= from;
            let first = from.map_or(0, |_| line.partition_point(begun));
            for placed in &line[first..] {
                if placed.at >= until {
                    break;
                }
                let clip = lines.clips.all.get(placed.clip.index()).ok_or(OutOfRange)?;
                if let Some(part) = Segment::of(clip, placed)?.between(from, Some(until))? {
                    ages.write(track, part, &mut clips, &mut take)?;
                }
            }
            if let Some(begins) = begins {
                mend(song, track, &mut take, seam, begins)?;
            }
            join(song, track, until.minus(repeated)?, &mut take)?;
            tracks.push(take);
        }
        let controls =
            (0..self.hands.len()).map(|control| self.control_take(song, control, &turn, until));
        let controls = controls.collect::<Result<_, OutOfRange>>()?;
        let written = Song::new(song.pulse().clone(), clips, tracks)?;
        Ok(Some(
            written
                .with_controls(controls)?
                .starting_like(song, lines.near_limit()),
        ))
    }

    /// Add what was played by hand to what a track played.
    fn write_keys(
        &self,
        song: &Song,
        track: usize,
        until: Quarters,
        clips: &mut keys::Clips,
        line: &mut Vec<Placement>,
    ) -> Result<(), SongError> {
        let playing = &self.tracks[track];
        let joined;
        let hands = if playing.closed.is_empty() {
            &playing.presses
        } else {
            joined = [&playing.closed[..], &playing.presses[..]].concat();
            &joined
        };
        let notes = keys::played(hands, &self.route, until)?;
        if notes.is_empty() {
            return Ok(());
        }
        let bars: MeterMap = written::meters(&self.route, song.meters(), until)?;
        keys::write(clips, line, (&self.route, &bars), &notes)
    }

    /// What a track plays up to a moment, with every end written down.
    fn written(
        &self,
        song: &Song,
        track: usize,
        until: Quarters,
        clips: &mut Vec<Clip>,
    ) -> Result<Vec<Placement>, OutOfRange> {
        let mut written = vec![];
        for segment in self.segments(song, track, Quarters::ZERO, until, None)? {
            if let Some(part) = segment.between(None, Some(until))? {
                written.push(placement(part)?);
            }
        }
        self.tracks[track].recall(until, clips, &mut written)?;
        written.sort_by_key(|placed| placed.at);
        Ok(written)
    }

    /// Where in the song a beat is that was played. They differ once the song
    /// has come back to the start of its loop.
    ///
    /// # Errors
    /// It does not fit.
    pub fn place(&self, beat: Quarters) -> Result<Quarters, OutOfRange> {
        self.route.place(beat)
    }

    /// Everything a track plays around a stretch of time, as clips.
    pub(super) fn segments<'a>(
        &self,
        song: &'a Song,
        track: usize,
        from: Quarters,
        until: Quarters,
        window: Option<&super::Window>,
    ) -> Result<Vec<Segment<'a>>, OutOfRange> {
        let switches = &self.tracks[track].switches;
        // Only the last switch before the window can still be playing. Use
        // the window's two-frame margin so a release at its edge is heard.
        // Capture needs the whole history, even before the first beat.
        let first = window.map_or(0, |window| {
            switches.partition_point(|switch| switch.at <= window.from)
        });
        let (earlier, switches) = switches.split_at(first);
        let start = |switch: &super::Switch| (Some(switch.at), switch.to);
        let current = earlier.last().map_or((None, Source::Arrangement), start);
        let started = switches.iter().map(start);
        let ends = switches.iter().map(|switch| Some(switch.at)).chain([None]);
        let turns = [current].into_iter().chain(started).zip(ends);
        let mut segments = vec![];
        for ((begins, source), ends) in turns {
            if begins.is_some_and(|at| at > until) {
                break;
            }
            match (source, begins) {
                (Source::Arrangement, _) => {
                    for number in self.first_pass(from)?.. {
                        let Pass { from, to, repeated } = self.route.pass(number)?;
                        for placed in song.track(track) {
                            let placed = Placement {
                                at: placed.at.plus(repeated)?,
                                ..*placed
                            };
                            let part = segment(song, &placed)?.between(from, to)?;
                            let part = part.map(|part| part.between(begins, ends)).transpose()?;
                            segments.extend(part.flatten());
                        }
                        if to.is_none_or(|to| to > until) {
                            break;
                        }
                    }
                }
                (Source::Launcher(id), Some(from)) => {
                    let clip = song.clip(id).ok_or(OutOfRange)?;
                    segments.push(Segment {
                        rolls: clip.launch(id, from),
                        id,
                        clip,
                        from,
                        to: ends,
                        offset: Quarters::ZERO,
                    });
                }
                (Source::Launcher(_), None) | (Source::Stopped, _) => {}
            }
        }
        Ok(segments)
    }

    /// The pass before the one playing at `beat`, whose last notes can end on it.
    pub(crate) fn first_pass(&self, beat: Quarters) -> Result<i64, OutOfRange> {
        Ok(self.route.pass_at(beat)?.saturating_sub(1).max(0))
    }
}

/// A performance written out, and the clips it is written with.
struct Lines {
    many_draws: bool,
    clips: keys::Clips,
    tracks: Vec<Vec<Placement>>,
}

impl Lines {
    /// Completing a bar of keys or tape can use more of the allowance.
    const fn near_limit(&self) -> bool {
        self.many_draws || self.clips.remaining <= crate::segment::MOST / 4
    }
}

pub(super) fn segment<'a>(song: &'a Song, placed: &Placement) -> Result<Segment<'a>, OutOfRange> {
    Segment::of(song.clip(placed.clip).ok_or(OutOfRange)?, placed)
}

pub(crate) fn placement(part: Segment<'_>) -> Result<Placement, OutOfRange> {
    let length = crate::cycle::subtract(part.to.ok_or(OutOfRange)?, part.from)?;
    Ok(Placement {
        clip: part.id,
        rolls: part.rolls,
        at: part.from,
        length,
        offset: part.offset,
    })
}

/// Let the Arrangement carry on from `from`.
fn join(
    song: &Song,
    track: usize,
    from: Quarters,
    written: &mut Vec<Placement>,
) -> Result<(), OutOfRange> {
    let seam = written.len();
    for placed in song.track(track) {
        if let Some(rest) = segment(song, placed)?.between(Some(from), None)? {
            written.push(placement(rest)?);
        }
    }
    mend(song, track, written, seam, from)
}

/// Put back together a clip that was cut in two at `at` with nothing changed.
fn mend(
    song: &Song,
    track: usize,
    written: &mut Vec<Placement>,
    seam: usize,
    at: Quarters,
) -> Result<(), OutOfRange> {
    let whole = song
        .track(track)
        .iter()
        .find(|placed| placed.at < at && placed.end() > Some(at));
    let (Some(whole), Some(left)) = (whole, seam.checked_sub(1)) else {
        return Ok(());
    };
    let (Some(&before), Some(&after)) = (written.get(left), written.get(seam)) else {
        return Ok(());
    };
    // Both sides have to be the original clip, at the point it had reached.
    let same = |part: &Placement| -> Result<bool, OutOfRange> {
        let here = segment(song, whole)?.between(Some(part.at), None)?;
        let here = here.map(placement).transpose()?;
        Ok(here.is_some_and(|here| {
            (here.clip, here.offset, here.rolls) == (part.clip, part.offset, part.rolls)
        }))
    };
    if before.end() == Some(at) && after.at == at && same(&before)? && same(&after)? {
        let length = before.length.plus(after.length)?;
        written[left] = Placement { length, ..before };
        written.remove(seam);
    }
    Ok(())
}
