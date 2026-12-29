//! The tempo and the bars of a song that loops, written out pass after pass.

use timing::{
    Curve, MeterChange, MeterMap, OutOfRange, Pulse, Quarters, Route, TempoMap, TempoPoint,
};

use crate::SongError;

/// Which part of the song each pass plays, and how much has been repeated by then.
/// `None` is where the song never comes back.
struct Passage<'a> {
    from: Quarters,
    to: Option<Quarters>,
    repeated: Quarters,
    tempo: &'a TempoMap,
}

fn passage(route: &Route, number: i64) -> Result<Passage<'_>, OutOfRange> {
    let (pass, tempo) = route.pass_with_tempo(number)?;
    let place = |beat: Quarters| beat.minus(pass.repeated);
    Ok(Passage {
        from: pass.from.map(place).transpose()?.unwrap_or_default(),
        to: pass.to.map(place).transpose()?,
        repeated: pass.repeated,
        tempo,
    })
}

/// The tempos and the bars of the whole performance as one long song.
pub(crate) fn pulse(route: &Route, pulse: &Pulse, until: Quarters) -> Result<Pulse, SongError> {
    Ok(Pulse {
        tempo: tempo(route, until)?,
        meters: meters(route, &pulse.meters, until)?,
    })
}

fn tempo(route: &Route, until: Quarters) -> Result<TempoMap, SongError> {
    let tempo = route.tempo();
    let steady = || {
        tempo.points().len() == 1
            && route.first_tempo() == tempo
            && route.turns().all(|(_, _, map)| map == tempo)
    };
    if route.is_straight() || steady() {
        return Ok(tempo.clone());
    }
    let mut written: Vec<TempoPoint> = vec![];
    for number in 0..=route.pass_at(until)? {
        let Passage {
            from,
            to,
            repeated,
            tempo,
        } = passage(route, number)?;
        let points = tempo.points();
        let later = |point: TempoPoint| {
            let at = point.at.plus(repeated)?;
            Ok::<_, OutOfRange>(TempoPoint { at, ..point })
        };
        let is_over = |at: Quarters| to.is_some_and(|to| at >= to);
        if repeated > Quarters::ZERO {
            // It comes back to the tempo that holds where the loop starts.
            let point = under_way(points, from).ok_or(OutOfRange)?;
            written.push(later(TempoPoint { at: from, ..point? })?);
        }
        let inside = |point: &&TempoPoint| {
            let begun = point.at > from || repeated == Quarters::ZERO;
            begun && !is_over(point.at)
        };
        for point in points.iter().filter(inside) {
            written.push(later(*point)?);
        }
        if let Some(to) = to {
            under_way(points, to).ok_or(OutOfRange)??;
            if let Some(target) = points.iter().find(|point| point.at == to) {
                // A ramp up to here still has to know where it was going.
                written.push(later(*target)?);
            }
        }
        // Never give a ramp with no target in this pass a new one
        // at the beginning of the next.
        if let Some(last) = written.last_mut() {
            last.curve = Curve::Hold;
        }
    }
    TempoMap::new(tempo.sample_rate(), written).map_err(SongError::Tempo)
}

/// The point that holds at a place, or why that place has no speed that can be written
/// down.
fn under_way(points: &[TempoPoint], place: Quarters) -> Option<Result<TempoPoint, SongError>> {
    let last = points.partition_point(|point| point.at <= place);
    let point = *points.get(last.checked_sub(1)?)?;
    let next = points.get(last);
    let is_changing = point.curve == Curve::Ramp
        && point.at < place
        && next.is_some_and(|next| next.speed != point.speed);
    Some(if is_changing {
        Err(SongError::LoopInRamp)
    } else {
        Ok(point)
    })
}

/// Where the bars of the whole performance are. If a pass begins or ends inside a bar,
/// they can't be those of the song, and are counted from the first beat instead.
pub(crate) fn meters(
    route: &Route,
    meters: &MeterMap,
    until: Quarters,
) -> Result<MeterMap, OutOfRange> {
    if route.is_straight() || meters.changes().len() == 1 {
        return Ok(meters.clone());
    }
    // The number of the bar that begins at a place.
    let line = |place: Quarters| {
        let bar = meters.bar_at(place)?;
        Ok::<_, OutOfRange>((meters.bar_start(bar)? == place).then_some(bar))
    };
    let (mut written, mut next): (Vec<MeterChange>, i64) = (vec![], 0);
    for number in 0..=route.pass_at(until)? {
        let Passage { from, to, .. } = passage(route, number)?;
        let to = to.map(line).transpose()?;
        let (Some(from), Some(to)) = (line(from)?, to.unwrap_or(Some(i64::MAX))) else {
            return Ok(meters.clone());
        };
        let changes = meters.changes().iter().map(|change| i64::from(change.bar));
        let changes = changes.filter(|bar| (from.saturating_add(1)..to).contains(bar));
        for bar in [from].into_iter().chain(changes) {
            let meter = meters.meter_in(bar);
            let bar = bar
                .checked_sub(from)
                .and_then(|bars| next.checked_add(bars));
            let bar = u32::try_from(bar.ok_or(OutOfRange)?).map_err(|_| OutOfRange)?;
            if written.last().is_none_or(|last| last.meter != meter) {
                written.push(MeterChange { bar, meter });
            }
        }
        next = next.saturating_add(to.saturating_sub(from));
    }
    MeterMap::new(written).map_err(|_| OutOfRange)
}
