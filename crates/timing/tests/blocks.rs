use timing::{Block, Latency, Nudge, Occurrence, OutOfRange, RenderFrame};

fn block(start: i64, len: u32) -> Block {
    Block::new(RenderFrame::new(start), len).expect("valid in these tests")
}

fn offset(block: Block, occurrence: i64, behind: u32) -> Option<u32> {
    block
        .deliver(Occurrence::new(occurrence), Latency::new(behind))
        .expect("valid in these tests")
        .map(timing::BlockOffset::get)
}

#[test]
fn an_event_lands_at_its_occurrence_plus_the_input_latency() {
    assert_eq!(offset(block(54_144, 128), 48_013, 6_144), Some(13));
    assert_eq!(offset(block(48_256, 128), 48_013, 257), Some(14));
}

#[test]
fn an_event_on_the_end_of_a_block_belongs_to_the_next_one() {
    assert_eq!(offset(block(0, 128), 127, 0), Some(127));
    assert_eq!(offset(block(0, 128), 128, 0), None);
    assert_eq!(offset(block(128, 128), 128, 0), Some(0));
    assert_eq!(offset(block(128, 128), 127, 0), None);
}

#[test]
fn splitting_a_block_never_moves_drops_or_repeats_an_event() {
    for start in -4..=4 {
        for (n, m) in (1..=6).flat_map(|n| (1..=6).map(move |m| (n, m))) {
            let whole = block(start, n + m);
            let (first, second) = whole.split(n).unwrap();
            for (q, behind) in (-12..=12).flat_map(|q| (0..=5).map(move |a| (q, a))) {
                let frames =
                    |b: Block| offset(b, q, behind).map(|o| b.start().get() + i64::from(o));
                let split: Vec<i64> = [first, second].into_iter().filter_map(frames).collect();
                assert_eq!(split, Vec::from_iter(frames(whole)));
                assert!(split.iter().all(|&frame| frame == q + i64::from(behind)));
            }
        }
    }
}

#[test]
fn a_block_splits_only_inside_itself() {
    assert_eq!(block(0, 8).split(0), None);
    assert_eq!(block(0, 8).split(8), None);
    assert_eq!(block(0, 8).split(3), Some((block(0, 3), block(3, 5))));
}

#[test]
fn a_block_is_never_empty_and_never_leaves_the_frame_range() {
    assert_eq!(Block::new(RenderFrame::new(0), 0), Err(OutOfRange));
    assert_eq!(Block::new(RenderFrame::new(i64::MAX), 1), Err(OutOfRange));
    assert_eq!(block(i64::MAX - 1, 1).end(), RenderFrame::new(i64::MAX));
}

#[test]
fn offsets_exist_only_inside_the_block() {
    let block = block(100, 8);
    assert_eq!(block.offset(8), None);
    let last = block.offset(7).unwrap();
    assert_eq!(block.frame_at(last), Ok(RenderFrame::new(107)));
    assert_eq!(last.since(block.offset(5).unwrap()), block.offset(2));
    assert_eq!(block.offset(5).unwrap().since(last), None);
}

#[test]
fn the_source_occurrence_is_recovered_from_the_render_frame() {
    let behind = Latency::new(257);
    let frame = Occurrence::new(48_013).arrives(behind).unwrap();
    assert_eq!(frame, RenderFrame::new(48_270));
    assert_eq!(frame.occurrence(behind), Ok(Occurrence::new(48_013)));
}

#[test]
fn arithmetic_that_leaves_the_range_is_an_error() {
    let one = Latency::new(1);
    assert_eq!(Occurrence::new(i64::MAX).arrives(one), Err(OutOfRange));
    assert_eq!(RenderFrame::new(i64::MIN).occurrence(one), Err(OutOfRange));
    assert_eq!(Latency::new(u32::MAX).plus(one), Err(OutOfRange));
    assert_eq!(Latency::ZERO.minus(one), None);
    assert_eq!(Latency::new(257).minus(one), Some(Latency::new(256)));
}

#[test]
fn a_block_knows_its_length() {
    assert_eq!(block(-5, 128).len(), 128);
}

#[test]
fn a_nudge_moves_a_track_one_way_or_the_other() {
    let sides = |frames| {
        let nudge = Nudge::new(frames);
        (nudge.early().get(), nudge.late().get())
    };
    assert_eq!([-480, 0, 1_440].map(sides), [(480, 0), (0, 0), (0, 1_440)]);
    assert_eq!(sides(i32::MIN), (1 << 31, 0));
    let here = Occurrence::new(1_000);
    assert_eq!(here.nudged(Nudge::new(-480)), Ok(Occurrence::new(520)));
    assert_eq!(here.in_song(Nudge::new(-480)), Ok(Occurrence::new(1_480)));
    assert_eq!(
        Occurrence::new(i64::MAX).nudged(Nudge::new(1)),
        Err(OutOfRange)
    );
    assert_eq!(
        Occurrence::new(i64::MIN).in_song(Nudge::new(1)),
        Err(OutOfRange)
    );
}
