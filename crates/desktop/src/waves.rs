//! What the sounds in a clip look like.
//!
//! A stretch of a sound is drawn once, into a small picture, and is kept. Whoever shows it
//! only has to put it in its place, so it makes no difference how long a song is. Drawing
//! it as a shape took 15 ms for each long sound on every frame.

use std::{cell::RefCell, collections::HashMap};

use model::{Cut, SoundWindow};
use project::{Clip, Placement};
use rune::{Color, El, Pixels, Shape, canvas, el, row};
use studio::{Reading, Studio};
use timing::{OutOfRange, Quarters};

mod gaps;
mod join;
mod pad;
pub(crate) use pad::pad;
mod recording;
pub(crate) use recording::recording;
mod lacks;
mod source;
mod takes;
pub(crate) use gaps::lost;
use join::{Band, Pair};
use lacks::Lacks;
use source::Source;
pub(crate) use takes::lane_wave;

use crate::{
    Window,
    arrangement::seen::Seen,
    notes::{KEYS, Open, beats, head, ruled},
    shape,
    theme::Theme,
    window::{GLANCE, LOOK},
};

/// The most pieces of sound that are drawn for one clip.
const PIECES: usize = 500;

/// How often the tempo is looked up along a piece, if it changes in the song. In between
/// it hardly does.
const STEPS: u16 = 16;

/// How large a picture is. Each column is a few frames of the sound.
const COLUMNS: usize = 1_024;
const ROWS: usize = 64;

/// How thick silence is, in rows.
const THIN: f32 = 3.0;

/// How many pictures are kept that nobody looks at. Together they take 64 MiB.
const KEPT: usize = 256;

/// For how many views a picture counts as looked at.
const RECENT: u64 = 60;

/// A crop into the same window reuses its pictures. Changing either fade cannot.
#[derive(PartialEq, Eq, Hash)]
struct Key {
    file: u64,
    window: Option<SoundWindow>,
    outgoing: Option<source::Outgoing>,
    clock: Option<source::ClockKey>,
    step: usize,
    stretch: usize,
}

/// The pictures that there are.
#[derive(Default)]
pub(crate) struct Waves(RefCell<Drawn>);

#[derive(Default)]
struct Drawn {
    pictures: HashMap<Key, Picture>,
    views: u64,
}

struct Picture {
    pixels: Pixels,
    /// It is only a draft until this is there.
    lacks: Lacks,
    /// When it was drawn, and when it was last looked at.
    made: u64,
    last: u64,
}

impl Waves {
    /// The window is about to be drawn once more.
    pub(crate) fn turn(&self) {
        let Drawn { pictures, views } = &mut *self.0.borrow_mut();
        *views += 1;
        if pictures.len() > KEPT {
            pictures.retain(|_, picture| picture.last + RECENT >= *views);
        }
        // A draft keeps the file of its sound open. So it goes with whoever looked at it.
        pictures.retain(|_, picture| picture.lacks.is_empty() || picture.last + 1 >= *views);
    }

    /// How many seconds from now the window has to be drawn again, because a part of what it
    /// shows was not in memory. `None` if all of it was.
    pub(crate) fn again(&self) -> Option<f64> {
        let Drawn { pictures, views } = &*self.0.borrow();
        let shown = pictures.values().filter(|picture| picture.last == *views);
        let drafts = shown.filter(|picture| !picture.lacks.is_empty());
        // It takes a moment. If it takes longer, the disk is busy or asleep.
        let wait = |picture: &Picture| if picture.made == *views { LOOK } else { GLANCE };
        drafts.map(wait).min_by(f64::total_cmp)
    }

    fn picture(&self, source: Source<'_>, step: usize, stretch: usize) -> Pixels {
        let Drawn { pictures, views } = &mut *self.0.borrow_mut();
        let key = Key {
            file: source.identity(),
            window: source.window,
            outgoing: source.outgoing,
            clock: source.clock_key(),
            step,
            stretch,
        };
        let draw = || picture(source, step, stretch, *views);
        let picture = pictures.entry(key).or_insert_with(draw);
        if !picture.lacks.is_empty() && picture.lacks.are_over() {
            *picture = draw();
        }
        picture.last = *views;
        picture.pixels.clone()
    }
}

#[expect(clippy::cast_possible_truncation, reason = "it is small")]
fn picture(source: Source<'_>, step: usize, stretch: usize, now: u64) -> Picture {
    let mut lacks = Lacks::default();
    let rgba = pixels(source, step, stretch, &mut lacks);
    Picture {
        pixels: Pixels::from_rgba(COLUMNS as u32, ROWS as u32, rgba.into_flattened()),
        lacks,
        made: now,
        last: now,
    }
}

/// White, and as solid as the sound is there.
fn pixels(source: Source<'_>, step: usize, stretch: usize, lacks: &mut Lacks) -> Vec<[u8; 4]> {
    let mut rgba = vec![CLEAR; COLUMNS * ROWS];
    let frames = source.len();
    let lead = source.lead(step);
    let mut peak = source.peaks(step);
    for column in 0..COLUMNS {
        let start = (stretch * COLUMNS + column) * step;
        let from = start.saturating_sub(lead);
        if from >= frames {
            break;
        }
        let ends = peak(lacks, from, (start + step - lead).min(frames));
        stand(&mut rgba, (COLUMNS, ROWS), column, ends, 1.0);
    }
    rgba
}

/// White that nobody sees.
pub(crate) const CLEAR: [u8; 4] = [u8::MAX, u8::MAX, u8::MAX, 0];

/// Draw one column of a picture, from the lowest to the highest of a sound.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a place in a small picture"
)]
pub(crate) fn stand(
    rgba: &mut [[u8; 4]],
    (columns, rows): (usize, usize),
    column: usize,
    [low, high]: [f32; 2],
    strength: f32,
) {
    let middle = rows as f32 / 2.0;
    let top = middle - (high.min(1.0) * middle).max(THIN / 2.0);
    let bottom = middle - (low.max(-1.0) * middle).min(-THIN / 2.0);
    for row in top as usize..(bottom.ceil() as usize).min(rows) {
        let covered = bottom.min(row as f32 + 1.0) - top.max(row as f32);
        rgba[row * columns + column][3] = (covered * strength * 255.0).round() as u8;
    }
}

/// Whether something in a clip can't be played because its file isn't there.
pub(crate) fn is_missing(studio: &Studio, clip: &Clip) -> bool {
    clip.sounds
        .iter()
        .flat_map(project::Cut::readings)
        .any(|r| matches!(studio.reading_side(r), Some(Reading::Missing(_))))
}

/// A piece of a sound as it is on screen, in points, and which frames of it are there. It
/// runs at one speed.
struct Piece<'a> {
    x: [f32; 2],
    /// File frames for an ordinary cut. Age in playback frames for a window.
    frames: [i64; 2],
    source: Source<'a>,
    band: Band,
}

/// When a cut is heard in one turn of its clip, in the song.
struct Turn {
    /// Where its first frame would be.
    base: Quarters,
    from: Quarters,
    ends: Quarters,
}

impl Turn {
    /// `None` if it isn't heard in this turn.
    fn of(
        cut: &Cut,
        next: Option<&Cut>,
        [origin, over]: [Quarters; 2],
        [at, end]: [Quarters; 2],
    ) -> Result<Option<Self>, OutOfRange> {
        let begins = origin.plus(cut.at)?;
        let mut ends = over.min(end);
        if let Some(next) = next {
            ends = ends.min(origin.plus(next.at)?);
        }
        if let Some(length) = cut.length {
            ends = ends.min(begins.plus(length)?);
        }
        let from = begins.max(at);
        if from >= ends {
            return Ok(None);
        }
        let base = begins.minus(cut.offset)?;
        Ok(Some(Self { base, from, ends }))
    }
}

/// All that a clip plays where it is placed, over and over until that ends.
fn pieces<'a>(
    studio: &'a Studio,
    sounds: &'a [(Cut, Option<&'a Reading>)],
    clip: &Clip,
    placed: &Placement,
    beat: f32,
) -> Result<Vec<Piece<'a>>, OutOfRange> {
    let end = placed.at.plus(placed.length)?;
    let mut origin = placed.at.minus(placed.offset)?;
    let mut pieces = vec![];
    let steps = if studio.project().tempos.is_empty() {
        1
    } else {
        STEPS
    };
    while origin < end && !sounds.is_empty() {
        let before = pieces.len();
        let over = origin.plus(clip.length)?;
        for (index, (cut, reading)) in sounds.iter().enumerate() {
            if cut.at >= clip.length {
                break;
            }
            // Even a missing sound ends the one before it.
            if !matches!(reading, Some(Reading::Ready(_))) && cut.crossfade.is_none() {
                continue;
            }
            let next = sounds.get(index + 1).map(|(next, _)| next);
            let turn = Turn::of(cut, next, [origin, over], [placed.at, end])?;
            let Some(Turn { base, from, ends }) = turn else {
                continue;
            };
            let pair = Pair::at(studio, cut, *reading, base)?;
            let (top, bottom) = ends.minus(from)?.ratio();
            let bottom = bottom.checked_mul(steps.into()).ok_or(OutOfRange)?;
            let step = Quarters::from_ratio(top, bottom).ok_or(OutOfRange)?;
            let place = |steps: u16| {
                let at = from.plus(step.times(steps.into())?)?;
                let along = studio.frames_between(base, at)?;
                let x = beats(at.minus(placed.at)?) * beat;
                Ok::<_, OutOfRange>((x, cut.from.saturating_add(along)))
            };
            let mut last = place(0)?;
            for steps in 1..=steps {
                let next = place(steps)?;
                let drawn = pair.between(last, next, steps == 1);
                pieces.extend(drawn.take(PIECES - pieces.len()));
                if pieces.len() == PIECES {
                    return Ok(pieces);
                }
                last = next;
            }
        }
        // The first turn can start after the last sound in it.
        if origin >= placed.at && pieces.len() == before {
            break;
        }
        origin = over;
    }
    Ok(pieces)
}

struct Extent {
    width: f32,
    /// Playback frames per point.
    speed: f32,
    end: i64,
}

impl Piece<'_> {
    #[expect(clippy::cast_precision_loss, reason = "a place on screen")]
    fn extent(&self) -> Option<Extent> {
        let ([left, right], [from, to]) = (self.x, self.frames);
        let width = right - left;
        let end = to.min(i64::try_from(self.source.len()).unwrap_or(i64::MAX));
        let speed = to.checked_sub(from)? as f32 / width;
        if from >= end || width <= 0.0 || !speed.is_finite() || speed <= 0.0 {
            return None;
        }
        // Even the last, partial column stops at the exact window end. Do not
        // stretch the picture to fill the silence before the next turn.
        let width = if self.source.window.is_some() && end < to {
            (end - from) as f32 / speed
        } else {
            width
        };
        Some(Extent { width, speed, end })
    }

    /// Its pictures, each in its place. They can reach further than the piece does.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a place on screen"
    )]
    fn view(
        &self,
        (waves, seen): (&Waves, Seen),
        room: (f32, f32),
        (ground, color): (Color, Color),
    ) -> Option<El> {
        let Extent { width, speed, end } = self.extent()?;
        let (top, height) = self.band.room(room);
        let (left, from) = (self.x[0], self.frames[0]);
        // A column is at most half a point. A screen can have two pixels per point.
        let step = 1_usize << ((speed / 2.0).max(1.0) as u32).ilog2();
        let long = COLUMNS * step;
        let lead = self.source.lead(step);
        let stretch_at = |x: f32| {
            let along = f64::from(x - left) * f64::from(speed) + from as f64 + lead as f64;
            along.max(0.0) as usize / long
        };
        let (first, last) = (
            ((from.max(0) as usize + lead) / long).max(stretch_at(seen.left)),
            (((end - 1).max(0) as usize + lead) / long).min(stretch_at(seen.right)),
        );
        let pictures = (first..=last).map(|stretch| {
            let begins = (stretch * long) as f64 - from as f64 - lead as f64;
            el().absolute((begins / f64::from(speed)) as f32, 0.0)
                .size(long as f32 / speed, height)
                .pixels(&waves.picture(self.source, step, stretch))
                .pixels_tint(color)
        });
        let piece = el()
            .absolute(left, top)
            .size(width, height)
            .clip_rounded(0.0)
            .a11y_hidden()
            .children(pictures)
            .children(self.gaps(height, ground, color));
        Some(piece)
    }
}

/// A portion of one occurrence. The chosen frame stays on the pointer
/// as the window zooms. Keep the silence on either side of a trim.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "one short stretch across the preview"
)]
pub(crate) fn detail(
    window: &Window,
    hit: &studio::Transient<'_>,
    (width, height): (f32, f32),
    center: i64,
    scale: i64,
    (ground, color): (Color, Color),
) -> Option<El> {
    let source = Source::new(hit.sound, hit.window)
        .following(hit.beat, window.studio.news())
        .with(window.studio.project().sound(hit.file));
    let half = i64::from(width.round() as i32 / 2) * scale;
    let from = hit.ages[0].max(center - half);
    let to = hit.ages[1].min(center + half);
    let distance = |frame: i64| width / 2.0 + (frame - center) as f32 / scale as f32;
    let piece = Piece {
        x: [distance(from), distance(to)],
        frames: [from, to],
        source,
        band: Band::Full,
    };
    piece.view((&window.waves, Seen::ALL), (0.0, height), (ground, color))
}

/// A window on either file, including one kept only by a crossfade.
pub(crate) fn preview_file(
    window: &Window,
    id: project::Id,
    view: SoundWindow,
    follow: Option<(&model::Follow, Quarters)>,
    size: (f32, f32),
    colors: (Color, Color),
) -> Option<El> {
    let original = follow.is_some() || view.original.is_some();
    let Reading::Ready(sound) = window.studio.reading_for(id, original)? else {
        return None;
    };
    let beat = if let Some((f, base)) = follow {
        Some(
            f.playing(window.studio.tempo_map()?, base, view.reverse)
                .ok()?,
        )
    } else {
        None
    };
    let source = Source::new(sound, Some(view))
        .following(beat, window.studio.news())
        .with(window.studio.project().sound(id));
    let piece = Piece {
        x: [0.0, size.0],
        frames: [0, view.end - view.first],
        source,
        band: Band::Full,
    };
    piece.view((&window.waves, Seen::ALL), (0.0, size.1), colors)
}

/// The sounds of a clip where it is placed, in the color of what they are drawn on and in
/// their own.
pub(crate) fn view(
    window: &Window,
    clip: &Clip,
    placed: &Placement,
    beat: f32,
    room: (f32, f32),
    colors: (Color, Color),
) -> Vec<El> {
    if clip.sounds.is_empty() {
        return vec![];
    }
    let studio = &window.studio;
    let mut sounds = studio.sounds_in(clip);
    sounds.sort_by_key(|(cut, _)| cut.at);
    let pieces = pieces(studio, &sounds, clip, placed, beat).unwrap_or_default();
    let seen = window.arranged.seen.within(beats(placed.at) * beat);
    let waves = pieces
        .iter()
        .filter_map(|piece| piece.view((&window.waves, seen), room, colors));
    let marks = pieces
        .iter()
        .filter_map(|piece| piece.mark(room.0, colors.1));
    waves.chain(marks).collect()
}

/// How high the sounds of an open clip are, above its notes.
pub(crate) const LANE: f32 = 48.0;

fn label(project: &project::Project, clip: &Clip, missing: bool, lost: Option<&str>) -> String {
    let mut names = String::new();
    let mut before = None;
    for cut in &clip.sounds {
        let Some(file) = project.sound(cut.reading.sound) else {
            continue;
        };
        if !names.is_empty() {
            names.push_str(", ");
        }
        if let Some(old) = &cut.crossfade {
            if before != Some(old.reading.sound)
                && let Some(other) = project.sound(old.reading.sound)
            {
                names.push_str(&other.name);
                names.push_str(", ");
            }
            names.push_str("crossfade to ");
        }
        names.push_str(&file.name);
        before = Some(file.id);
    }
    if let Some(value) = crate::sound_edits::speed_label(clip) {
        if value == "Follows beat" {
            names.push_str(", follows the beat");
        } else {
            names.push_str(", speed ");
            names.push_str(&value);
        }
    }
    if let Some(value) = crate::sound_edits::gain_label(clip) {
        names.push_str(", gain ");
        names.push_str(&value);
    }
    if let Some(lost) = lost {
        names.push_str(", ");
        names.push_str(lost);
    }
    let state = if missing { ", missing" } else { "" };
    format!("Sound {names}{state}")
}

/// The sounds of the clip that is open, in time with its notes. `None` if it has none.
pub(crate) fn lane(window: &Window, open: &Open, clip: &Clip, theme: &Theme) -> Option<El> {
    if clip.sounds.is_empty() {
        return None;
    }
    // It isn't anywhere yet, so it goes as fast as the song does at first.
    let whole = Placement {
        length: clip.length,
        ..Placement::default()
    };
    let (width, meter) = (beats(clip.length) * open.beat, window.clip_meter());
    let lines = canvas(ruled(Shape::new(), (width, LANE), meter, open.beat, theme));
    let lines = lines.absolute(0.0, 0.0).size(width, LANE).a11y_hidden();
    let paint = window.paint_of(open.clip, theme);
    let wave = view(
        window,
        clip,
        &whole,
        open.beat,
        (2.0, LANE - 4.0),
        (theme.ground, paint.signal),
    );
    let lost = lost(&window.studio, clip, &whole);
    let project = window.studio.project();
    let is_missing = is_missing(&window.studio, clip);
    let missing = is_missing.then(|| shape::broken((width, LANE - 1.0), 1.0, theme.quiet));
    let paper = el()
        .key("sound-of-clip")
        .role("img")
        .label(label(project, clip, is_missing, lost.as_deref()))
        .size(width, LANE)
        .child(lines)
        .children(wave)
        .children(missing)
        .child(head(open, LANE, theme));
    let lane = row()
        .sticky_top(crate::notes::ruler::HEIGHT)
        .h(LANE)
        .fill(theme.ground)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
        .child(el().size(KEYS, LANE).sticky_left(0.0).fill(theme.ground))
        .child(paper);
    Some(lane)
}

#[cfg(test)]
mod tests {
    mod edits;
    mod gaps;
    mod joins;
    mod long;
    mod lost;

    use project::{Project, TempoPoint};
    use sound::Sound;
    use studio::Rehearsal;

    use super::*;

    fn studio(tempo_change: bool) -> Studio {
        let mut project = Project::default();
        if tempo_change {
            project.tempos.push(TempoPoint {
                at: Quarters::whole(2),
                speed: Quarters::whole(90),
                ramp: false,
            });
        }
        Studio::new(project, Box::new(Rehearsal::default()))
    }

    fn clip(length: Quarters) -> Clip {
        Clip {
            length,
            ..Clip::default()
        }
    }

    fn placed(length: Quarters, offset: u32) -> Placement {
        Placement {
            length,
            offset: Quarters::whole(offset),
            ..Placement::default()
        }
    }

    #[test]
    fn one_long_pass_stops_at_the_limit_even_part_way_through_a_cut() {
        let ready = Reading::Ready(Sound::new(48_000, vec![[0.0; 2]; 48_000]));
        let at = |beat| Cut {
            at: Quarters::whole(beat),
            ..Cut::default()
        };
        let sounds: Vec<_> = (0..600).map(|beat| (at(beat), Some(&ready))).collect();
        let length = Quarters::whole(600);
        for (change, end) in [(false, 500.0_f32), (true, 31.25)] {
            let studio = studio(change);
            let shown = pieces(&studio, &sounds, &clip(length), &placed(length, 0), 1.0).unwrap();
            assert_eq!(shown.len(), 500);
            assert_eq!(shown[499].x[1].to_bits(), end.to_bits());
        }
    }

    #[test]
    fn an_empty_repeat_ends_the_search() {
        let studio = studio(false);
        let ready = Reading::Ready(Sound::new(48_000, vec![[0.0; 2]; 48_000]));
        // A clip can keep a cut past its end. Here even adding the next
        // empty turn would overflow.
        let length = Quarters::from_ratio(i128::MAX / 2 + 1, 1).unwrap();
        let beyond = Cut {
            at: length,
            ..Cut::default()
        };
        let sounds = [(beyond, Some(&ready))];
        let clip = clip(length);
        let placed = placed(Quarters::from_ratio(i128::MAX, 1).unwrap(), 0);
        let shown = pieces(&studio, &sounds, &clip, &placed, 1.0).unwrap();
        assert!(shown.is_empty());
    }

    #[test]
    fn a_missing_cut_ends_the_wave_even_when_the_first_turn_is_silent() {
        let studio = studio(false);
        let ready = Reading::Ready(Sound::new(48_000, vec![[0.0; 2]; 48_000]));
        let missing = Reading::Missing("gone".into());
        let next = Cut {
            at: Quarters::whole(1),
            ..Cut::default()
        };
        let clip = clip(Quarters::whole(4));
        let placed = placed(Quarters::whole(8), 2);
        for reading in [Some(&missing), Some(&Reading::Begun), None] {
            let sounds = [(Cut::default(), Some(&ready)), (next.clone(), reading)];
            let shown = pieces(&studio, &sounds, &clip, &placed, 1.0).unwrap();
            assert_eq!(shown.len(), 2);
            for (piece, x) in shown.iter().zip([[2.0_f32, 3.0], [6.0, 7.0]]) {
                assert_eq!(piece.x.map(f32::to_bits), x.map(f32::to_bits));
                assert_eq!(piece.frames, [0, 24_000]);
            }
        }
    }

    /// How solid each row of a column is.
    fn column(sound: &Sound, step: usize, at: usize) -> Vec<u8> {
        let source = Source::new(sound, None);
        let rgba = pixels(source, step, at / COLUMNS, &mut Lacks::default());
        let rows = rgba.chunks(COLUMNS);
        rows.map(|row| row[at % COLUMNS][3]).collect()
    }

    #[test]
    fn a_picture_is_as_high_as_the_sound_is_loud() {
        // A quarter up and half down, then silence.
        let mut frames = vec![[0.25, -0.5]; 1_000];
        frames.extend([[0.0; 2]; 1_000]);
        let sound = Sound::new(48_000, frames);
        let solid = |rows: std::ops::Range<usize>| -> Vec<u8> {
            let is_in = |row| if rows.contains(&row) { u8::MAX } else { 0 };
            (0..ROWS).map(is_in).collect()
        };
        assert_eq!(column(&sound, 1, 10), solid(24..48));
        // At the end of the second picture, and past the end of the sound.
        let silent = column(&sound, 1, 1_999);
        assert_eq!((silent[31], silent[29], silent[34]), (255, 0, 0));
        assert_eq!(column(&sound, 1, 2_000), [0; ROWS]);
        // However few columns there are, nothing is left out.
        assert_eq!(column(&sound, 1_024, 0), solid(24..48));
    }

    #[test]
    fn pictures_that_nobody_looks_at_are_forgotten() {
        let sound = Sound::new(48_000, vec![[0.0; 2]; 100]);
        let source = Source::new(&sound, None);
        let waves = Waves::default();
        for step in 0..=KEPT {
            waves.picture(source, 1, step);
        }
        for _ in 0..RECENT {
            waves.turn();
            waves.picture(source, 1, 0);
        }
        assert_eq!(waves.0.borrow().pictures.len(), KEPT + 1);
        waves.turn();
        assert_eq!(waves.0.borrow().pictures.len(), 1);
    }
}
