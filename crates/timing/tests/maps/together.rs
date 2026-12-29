//! What a device and a launch need, put together the way an engine would.

use timing::{
    Block, Lap, Latency, Meter, MeterChange, MeterMap, Nudge, Occurrence, ProjectFrame, Quarters,
    RenderFrame, Repeat, TempoMap,
};

use crate::support::{Dice, at, cycle, hold, map, on, q, ramp};

fn song() -> (TempoMap, Repeat) {
    let points = [
        hold(q(0, 1), q(174, 1)),
        ramp(q(4, 1), q(174, 1)),
        ramp(q(6, 1), q(120, 1)),
        hold(q(13, 2), q(150, 1)),
        hold(q(7, 1), q(174, 1)),
    ];
    let map = map(48_000, &points);
    let repeat = map.repeat(cycle(q(5, 1), q(15, 2)));
    (map, repeat.expect("a loop of many frames"))
}

/// A device that is late, on a track that is nudged, is told the beat and the
/// speed of what it hears, however its blocks are cut.
#[test]
fn a_late_device_hears_its_own_beat_in_any_block() {
    let (map, repeat) = song();
    let start = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
    let mut dice = Dice(5);
    let (mut cut_by_loops, mut cut_by_tempo) = (0, 0);
    for (behind, nudge) in [(0, 0), (257, 0), (6_144, -1_440), (31, 4_800)] {
        let (behind, nudge) = (Latency::new(behind), Nudge::new(nudge));
        let occurrence =
            |frame: RenderFrame| frame.occurrence(behind).unwrap().in_song(nudge).unwrap();
        let mut lap = start;
        let mut next = lap.next(&map, &repeat).unwrap();
        let mut frame = RenderFrame::new(12_000);
        while frame.get() < 400_000 {
            let block = Block::new(frame, 1 + dice.below(1_024)).unwrap();
            let mut done = 0;
            while done < block.len() {
                let first = occurrence(block.frame_at(block.offset(done).unwrap()).unwrap());
                while next.first() <= first {
                    lap = next;
                    next = lap.next(&map, &repeat).unwrap();
                }
                // One stretch is good until the tempo or the song jumps.
                let stretch = lap.stretch_at(&map, first).unwrap();
                let changes = stretch.end().map_or(i64::MAX, ProjectFrame::get);
                let left = changes.min(next.first().get()) - first.get();
                let len = u32::try_from(left)
                    .map_or(block.len() - done, |left| left.min(block.len() - done));
                cut_by_loops += u32::from(first.get() + i64::from(len) == next.first().get());
                cut_by_tempo += u32::from(first.get() + i64::from(len) == changes);
                let part = stretch.counted_from(at(first.get())).unwrap();
                for into in (0..len).step_by(61).chain([len - 1]) {
                    let heard = Occurrence::new(first.get() + i64::from(into));
                    let pass = start.under_way(&map, &repeat, heard).unwrap();
                    let into = at(into.into());
                    assert_eq!(part.quarters_at(into), pass.place_at(&map, heard));
                    let there = pass.stretch_at(&map, heard).unwrap();
                    assert_eq!(part.speed_at(into), there.speed_at(at(heard.get())));
                }
                done += len;
            }
            frame = block.end();
        }
    }
    assert!(
        cut_by_loops > 20 && cut_by_tempo > 60,
        "{cut_by_loops}, {cut_by_tempo}"
    );
}

/// The first bar line that can still be reached is the first frame at which a
/// playhead that looks at every frame would see a new bar.
#[test]
fn a_launch_lands_on_the_next_bar_line_of_the_song() {
    let (map, _) = song();
    let change = |bar, beats, unit| MeterChange {
        bar,
        meter: Meter::new(beats, unit).unwrap(),
    };
    let meters = MeterMap::new(vec![change(0, 4, 4), change(1, 7, 8), change(3, 3, 16)]);
    let meters = meters.unwrap();
    let bar = |frame| meters.bar_at(map.quarters_at(at(frame))).unwrap();
    // Every frame on which a bar begins, by looking at all of them.
    let lines: Vec<_> = (0..300_000).filter(|&f| bar(f) > bar(f - 1)).collect();
    assert!(lines.len() > 10);
    let mut dice = Dice(9);
    for _ in 0..2_000 {
        let earliest = dice.below_long(*lines.last().unwrap());
        // Beats that fall between the last frame and this one land here.
        let before = map.quarters_at(at(earliest - 1));
        let (number, line) = meters.bar_after(before).unwrap();
        let lands = map.frame_at(line).unwrap().get();
        let expected = lines.iter().copied().find(|&line| line >= earliest);
        assert_eq!(Some(lands), expected, "asked for at {earliest}");
        assert_eq!(bar(lands), number);
    }
}
