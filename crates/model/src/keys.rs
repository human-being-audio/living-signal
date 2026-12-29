//! Notes played by hand while the song plays, and how they get into a take.

mod merge;

use std::{num::NonZeroU16, sync::Arc};

use timing::{Latency, MeterMap, Occurrence, OutOfRange, Quarters, Route};
use touch::{Tuning, Velocity};

use self::merge::{Position, merged};
use crate::{
    Clip, ClipId, Cut, NoteEvent, Placement, SongError,
    cycle::{add, subtract},
    performance::placement,
    segment::{MOST, Segment, following},
};

/// The first release from the score that cut a held note short.
/// Remember the order even if that score is edited before Capture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stop<T> {
    pub(crate) at: T,
    pub(crate) velocity: Velocity,
    pub(crate) order: Option<NonZeroU16>,
}

/// A key going down or up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Press {
    /// When its track plays it.
    pub(crate) frame: Occurrence,
    /// How much later that is than what was being heard when it was pressed.
    pub(crate) late: Latency,
    pub(crate) event: NoteEvent,
    /// A release from the song that silenced this finger while it was down.
    pub(crate) stopped: Option<Stop<Occurrence>>,
}

/// A note by the beats it starts and ends on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Played {
    from: Quarters,
    to: Quarters,
    key: u8,
    touch: Touch,
    release: Velocity,
    press_order: Position,
    release_order: Position,
    stopped: Option<Stop<Quarters>>,
}

/// What a key is told when it goes down.
type Touch = (Velocity, Tuning);

/// The frame on which a key can go down or up after everything before it. Even
/// the shortest tap lasts a frame, or the end of it would come first.
pub(crate) fn fitting(before: &[Press], frame: Occurrence, event: NoteEvent) -> Occurrence {
    let frame = before.last().map_or(frame, |last| frame.max(last.frame));
    let NoteEvent::Off { key: up, .. } = event else {
        return frame;
    };
    let mut downs = before.iter().rev();
    let down = downs.find(|press| matches!(press.event, NoteEvent::On { key, .. } if key == up));
    let after = down.and_then(|down| following(down.frame).ok());
    after.map_or(frame, |after| frame.max(after))
}

/// How the keys went down that are so on some frame, if everything before it has
/// happened.
pub(crate) fn down_at(presses: &[Press], frame: Occurrence) -> Vec<NoteEvent> {
    strikes(presses, frame)
        .into_iter()
        .map(|(_, event)| event)
        .collect()
}

/// Keep when the key went down. A later release in the song can
/// silence it even while the player's finger is still down.
pub(crate) fn strikes(presses: &[Press], frame: Occurrence) -> Vec<(Occurrence, NoteEvent)> {
    let mut down: Vec<(u8, Occurrence, NoteEvent)> = vec![];
    for press in presses.iter().take_while(|press| press.frame < frame) {
        let (NoteEvent::On { key, .. } | NoteEvent::Off { key, .. }) = press.event;
        let mut event = press.event;
        if let Some(i) = down.iter().position(|&(held, ..)| held == key) {
            let (_, at, previous) = down.remove(i);
            if at == press.frame {
                event = event.max(previous);
            }
        }
        if matches!(event, NoteEvent::On { .. }) {
            down.push((key, press.frame, event));
        }
    }
    down.into_iter().map(|(_, at, event)| (at, event)).collect()
}

/// The notes that were meant before some moment. One that is still down ends
/// there.
pub(crate) fn played(
    presses: &[Press],
    route: &Route,
    until: Quarters,
) -> Result<Vec<Played>, OutOfRange> {
    if presses.is_empty() {
        return Ok(Vec::new());
    }
    let end = route.frame_at(until)?.get();
    let beat = |frame| route.quarters_at(Occurrence::new(frame));
    let (mut notes, mut down) = (vec![], [None::<(i64, Touch, usize)>; 256]);
    let mut add =
        |(from_frame, touch, down): (i64, Touch, usize), to_beat: Quarters, key, release, up| {
            // A key still held at the cut ends there just as it would if
            // nobody had played anything else. Later releases have no say.
            let (to, release, up) = if to_beat > until {
                (until, Velocity::NONE, usize::MAX)
            } else {
                (to_beat, release, up)
            };
            let from = beat(from_frame)?;
            let stopped = presses[down]
                .stopped
                .filter(|stop| stop.at.get() > from_frame && stop.at.get() <= end)
                .map(|stop| {
                    route.quarters_at(stop.at).map(|at| Stop {
                        at,
                        velocity: stop.velocity,
                        order: stop.order,
                    })
                })
                .transpose()?
                .filter(|stop| from < stop.at && stop.at <= to);
            // A new press supplies a length but no release. If the
            // song actually lifted the key on that frame, keep its speed.
            let release = if let Some(Stop { at, velocity, .. }) = stopped
                && at == to
                && presses
                    .get(up)
                    .is_none_or(|p| matches!(p.event, NoteEvent::On { .. }))
            {
                velocity
            } else {
                release
            };
            let note = Played {
                from,
                stopped,
                to,
                key,
                touch,
                release,
                press_order: Position::Hand(down),
                release_order: Position::Hand(up),
            };
            if note.from < note.to {
                notes.push(note);
            }
            Ok::<_, OutOfRange>(())
        };
    let mut last = 0;
    for (i, press) in presses.iter().enumerate() {
        let meant = press.frame.get().checked_sub(press.late.get().into());
        // They stay in the order in which they were played, even if what was
        // heard jumped in between.
        let mut frame = meant.ok_or(OutOfRange)?.max(last);
        // The next press can never precede this one. Do not even
        // ask for a beat beyond the take. The end frame itself may
        // lie a fraction past the beat, so compare beats there too.
        if frame > end {
            break;
        }
        let (mut on, key, release) = match press.event {
            NoteEvent::On {
                key,
                velocity,
                tuning,
            } => (Some((velocity, tuning)), key, Velocity::NONE),
            NoteEvent::Off { key, velocity } => (None, key, velocity),
        };
        let since = &mut down[usize::from(key)];
        if let Some(since) = since.take() {
            if let Some(touch) = &mut on {
                // A second attack on this frame has the last place in
                // the chord, but it need not be the one that wins.
                if since.0 == frame {
                    *touch = (*touch).max(since.1);
                }
            } else {
                frame = frame.max(since.0.checked_add(1).ok_or(OutOfRange)?);
            }
            add(since, beat(frame)?, key, release, i)?;
        }
        last = frame;
        *since = on.map(|touch| (frame, touch, i));
    }
    for (key, since) in (0..=u8::MAX).zip(down) {
        if let Some(since) = since {
            add(since, until, key, Velocity::NONE, usize::MAX)?;
        }
    }
    Ok(notes)
}

/// The clips for a take and the work left for notes with chance.
/// Completing a recorded bar can reach past the last turn heard.
pub(crate) struct Clips {
    pub all: Vec<Clip>,
    pub remaining: usize,
}

/// Write played notes into a track. Wherever there are any, a new clip takes the
/// place of what was there, and holds that too.
pub(crate) fn write(
    clips: &mut Clips,
    track: &mut Vec<Placement>,
    (route, meters): (&Route, &MeterMap),
    notes: &[Played],
) -> Result<(), SongError> {
    let bars = notes
        .iter()
        .map(|n| whole_bars_around(meters, n.from, n.to))
        .collect::<Result<_, _>>()?;
    for part in regions(clips, track, (route, meters), bars)? {
        replace(clips, track, (route, meters), part, Adding::Keys(notes))?;
    }
    Ok(())
}

/// Write a span of recording in one go, including any changes of input.
/// Other sounds in that span give way. The notes stay.
pub(crate) fn write_sound(
    clips: &mut Clips,
    track: &mut Vec<Placement>,
    around: (&Route, &MeterMap),
    part: (Quarters, Quarters),
    sounds: Vec<Cut>,
) -> Result<(), SongError> {
    // One placement must hold every key that crosses either bar line.
    // Only the original recording span may cover existing audio.
    let bars = regions(clips, track, around, vec![part])?;
    let whole = bars.first().copied().ok_or(OutOfRange)?;
    let recording = Adding::Tape { part, cuts: sounds };
    replace(clips, track, around, whole, recording)
}

enum Adding<'a> {
    Keys(&'a [Played]),
    Tape {
        part: (Quarters, Quarters),
        cuts: Vec<Cut>,
    },
}

impl Adding<'_> {
    /// Which parts of an existing sound survive the overdub?
    fn keep<'a>(&self, span: Segment<'a>) -> Result<[Option<Segment<'a>>; 2], OutOfRange> {
        match self {
            Self::Keys(_) => Ok([Some(span), None]),
            Self::Tape {
                part: (first, end), ..
            } => Ok([
                span.between(None, Some(*first))?,
                span.between(Some(*end), None)?,
            ]),
        }
    }
}

/// Put a new clip in the place of what is on a stretch of a track. It has what was there,
/// and what is new.
fn replace(
    clips: &mut Clips,
    track: &mut Vec<Placement>,
    (route, meters): (&Route, &MeterMap),
    (from, to): (Quarters, Quarters),
    adding: Adding<'_>,
) -> Result<(), SongError> {
    let (mut around, mut inside, mut cuts) = (vec![], vec![], vec![]);
    for placed in &*track {
        let clip = clips.all.get(placed.clip.index()).ok_or(OutOfRange)?;
        let whole = Segment::of(clip, placed)?;
        for part in [
            whole.between(None, Some(from))?,
            whole.between(Some(to), None)?,
        ] {
            around.extend(part.map(placement).transpose()?);
        }
        if let Some(part) = whole.between(Some(from), Some(to))? {
            sounding(&part, route, &mut inside, &mut clips.remaining)?;
            for kept in adding.keep(part)?.into_iter().flatten() {
                let end = kept.to.ok_or(OutOfRange)?;
                kept.pieces(kept.from, end, |(index, cut), (on, off), base| {
                    if cuts.len() >= MOST {
                        return Err(OutOfRange);
                    }
                    let piece = Cut {
                        at: subtract(on, from)?,
                        length: Some(subtract(off, on)?),
                        offset: subtract(on, base)?,
                        ..cut.clone()
                    };
                    cuts.push((piece, kept.clip.file_source(index).cloned()));
                    Ok(())
                })?;
            }
        }
    }
    match adding {
        Adding::Keys(notes) => {
            for note in notes.iter().filter(|n| n.from < to && n.to > from) {
                inside.push(Sound::of(note, route)?);
            }
        }
        Adding::Tape {
            part: (first, end),
            cuts: mut tape,
        } => {
            let shift = subtract(first, from)?;
            for cut in &mut tape {
                cut.at = add(cut.at, shift)?;
            }
            // There may be no old file to turn the tape off after this
            // bar. Do not play into the extra space a held note needed.
            if end < to {
                let final_cut = tape.last_mut().ok_or(OutOfRange)?;
                final_cut.length = Some(subtract(subtract(end, from)?, final_cut.at)?);
            }
            cuts.extend(tape.into_iter().map(|cut| (cut, None)));
        }
    }
    let (written, fields) = merged(&inside, from, route)?;
    let clip = Clip::new(whole_bars(meters, from, to)?, written);
    let clip = clip.and_then(|clip| clip.with_note_fields(fields).with_sources(cuts));
    let clip = clip.map_err(|_| SongError::OutOfRange)?;
    let id = u32::try_from(clips.all.len()).map_err(|_| OutOfRange)?;
    clips.all.push(clip);
    around.push(Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(id),
        at: from,
        length: to.minus(from)?,
        offset: Quarters::ZERO,
    });
    around.sort_by_key(|placed| placed.at);
    *track = around;
    Ok(())
}

/// The whole bars that a stretch of a song is in.
pub(crate) fn whole_bars_around(
    meters: &MeterMap,
    from: Quarters,
    to: Quarters,
) -> Result<(Quarters, Quarters), OutOfRange> {
    Ok((bar_before(meters, from)?, bar_after(meters, to)?))
}

/// The start of the bar that a beat is in.
fn bar_before(meters: &MeterMap, beat: Quarters) -> Result<Quarters, OutOfRange> {
    meters.bar_start(meters.bar_at(beat)?)
}

/// The first bar that starts at or after a beat.
fn bar_after(meters: &MeterMap, beat: Quarters) -> Result<Quarters, OutOfRange> {
    Ok(meters.bar_at_or_after(beat)?.1)
}

/// How long something is in whole bars, as long as the one that it begins in.
fn whole_bars(meters: &MeterMap, from: Quarters, to: Quarters) -> Result<Quarters, OutOfRange> {
    let (length, bar) = (to.minus(from)?, meters.meter_at(from)?.bar());
    let bars = bar.times(length.whole_steps(bar)?)?;
    if bars == length {
        Ok(bars)
    } else {
        bars.plus(bar)
    }
}

/// The stretches of bars that hold played notes. They never begin or end in the
/// middle of a note that was there, because that would start it again.
fn regions(
    clips: &mut Clips,
    track: &[Placement],
    (route, meters): (&Route, &MeterMap),
    mut bars: Vec<(Quarters, Quarters)>,
) -> Result<Vec<(Quarters, Quarters)>, OutOfRange> {
    loop {
        bars.sort_unstable();
        let mut merged: Vec<(Quarters, Quarters)> = vec![];
        for &(from, to) in &bars {
            match merged.last_mut() {
                Some((_, end)) if from <= *end => *end = to.max(*end),
                _ => merged.push((from, to)),
            }
        }
        let mut grown = merged.clone();
        for (from, to) in &mut grown {
            for placed in track {
                let clip = clips.all.get(placed.clip.index()).ok_or(OutOfRange)?;
                let whole = Segment::of(clip, placed)?;
                if let Some((begins, _)) = whole.note_across(*from, route, &mut clips.remaining)? {
                    *from = bar_before(meters, begins)?.max(placed.at);
                }
                if let Some((_, ends)) = whole.note_across(*to, route, &mut clips.remaining)? {
                    *to = bar_after(meters, ends)?.min(whole.to.unwrap_or(ends));
                }
            }
        }
        if grown == merged {
            return Ok(merged);
        }
        bars = grown;
    }
}

/// A note with the frames that decide what comes first.
struct Sound {
    note: Played,
    fields: Option<Arc<str>>,
    on: Occurrence,
    off: Occurrence,
}

impl Sound {
    fn of(note: &Played, route: &Route) -> Result<Self, OutOfRange> {
        let on = route.frame_at(note.from)?;
        let off = route.frame_at(note.to)?.max(following(on)?);
        Ok(Self {
            note: *note,
            fields: None,
            on,
            off,
        })
    }
}

/// Every note of a clip, wherever it repeats.
fn sounding(
    part: &Segment<'_>,
    route: &Route,
    sounds: &mut Vec<Sound>,
    remaining: &mut usize,
) -> Result<(), OutOfRange> {
    let Some(to) = part.to else {
        return Err(OutOfRange);
    };
    if part.clip.notes().is_empty() {
        return Ok(());
    }
    let first = route.frame_at(part.from)?;
    let last = route.frame_at(to)?;
    let mut base = subtract(part.from, part.offset)?;
    let mut repeat = 0;
    while base < to {
        if part.clip.has_chance() {
            let cost = 1_usize
                .saturating_add(part.clip.cuts().len())
                .saturating_add(part.clip.notes().len());
            *remaining = remaining.checked_sub(cost).ok_or(OutOfRange)?;
        }
        let from = subtract(part.from, base)?;
        let until = subtract(to, base)?;
        for index in part.clip.indices(from, until)? {
            let note = &part.clip.notes()[index];
            let begins = add(base, note.at)?;
            if !part.sounds(route, index, repeat, begins)? {
                continue;
            }
            let played = Played {
                from: begins.max(part.from),
                to: add(begins, note.length)?.min(to),
                key: note.key,
                touch: (note.velocity, note.tuning),
                release: note.release,
                press_order: Position::Written(note.press_order),
                release_order: Position::Written(note.release_order),
                stopped: None,
            };
            let ended = route.frame_at(add(begins, note.length)?)? <= first;
            let begun = route.frame_at(begins)? < last;
            if played.from < played.to && begun && !ended {
                if sounds.len() >= MOST {
                    return Err(OutOfRange);
                }
                let mut sound = Sound::of(&played, route)?;
                sound.fields = part.clip.note_fields(note).cloned();
                sounds.push(sound);
            }
        }
        base = add(base, part.clip.length())?;
        repeat = repeat.checked_add(1).ok_or(OutOfRange)?;
    }
    Ok(())
}
