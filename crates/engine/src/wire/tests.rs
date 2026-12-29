use super::{Block, Event, Fault, Frame, Latency, Occurrence, Payload, RenderFrame, Signal, Wire};

fn stereo(frame: u32) -> Frame {
    let n = f32::from(u16::try_from(frame).unwrap());
    [n + 0.25, -n]
}

#[test]
fn sound_and_notes_arrive_together_across_changes_of_block_size() {
    let notes = [
        (0, Payload::on(60)),
        (1, Payload::off(60)),
        (1, Payload::on(60)),
        (32, Payload::off(60)),
        (33, Payload::on(45)),
        (99, Payload::off(45)),
        (1_024, Payload::on(75)),
        (1_025, Payload::off(75)),
    ];
    for wait in [0, 1, 3, 31, 32, 33, 257, 1_024, 1_025] {
        let mut wire = Wire::new(Latency::new(wait), notes.len());
        let mut sent = Signal::new(1_024, notes.len());
        let mut heard = Signal::new(1_024, notes.len());
        let mut delivered = vec![];
        let mut start = 0;
        for len in [1, 32, 3, 64, 127, 1, 128, 256, 512, 1_024, 11] {
            let block = Block::new(RenderFrame::new(i64::from(start) - 7), len).unwrap();
            sent.clear(block);
            for i in 0..len {
                sent.audio[i as usize] = stereo(start + i);
            }
            for (frame, payload) in notes {
                if (start..start + len).contains(&frame) {
                    sent.send(Some(Event {
                        occurrence: Occurrence::new(i64::from(frame) - 19),
                        at: block.offset(frame - start).unwrap(),
                        payload,
                    }));
                }
            }
            heard.audio.fill([99.0; 2]);
            wire.carry(block, &sent, &mut heard).unwrap();
            assert_eq!(heard.fault, None);
            for i in 0..len {
                let frame = start + i;
                let expected = frame.checked_sub(wait).map_or([0.0; 2], stereo);
                assert_eq!(
                    heard.audio[i as usize].map(f32::to_bits),
                    expected.map(f32::to_bits),
                    "frame {frame}, wait {wait}"
                );
            }
            for event in &heard.events {
                assert!(event.at.get() < len);
                delivered.push((
                    start + event.at.get(),
                    event.occurrence.get(),
                    event.payload,
                ));
            }
            start += len;
        }
        let expected = notes.map(|(frame, payload)| (frame + wait, i64::from(frame) - 19, payload));
        assert_eq!(delivered, expected, "wait {wait}");
    }
}

#[test]
fn only_events_that_can_wait_need_a_queue() {
    let block = Block::new(RenderFrame::new(0), 2).unwrap();
    let mut sent = Signal::new(2, 2);
    for i in 0..2 {
        sent.send(Some(Event {
            occurrence: Occurrence::new(i64::from(i)),
            at: block.offset(i).unwrap(),
            payload: Payload::on(60),
        }));
    }
    let mut heard = Signal::new(2, 2);
    let mut direct = Wire::new(Latency::ZERO, 2);
    direct.carry(block, &sent, &mut heard).unwrap();
    assert_eq!(heard.events, sent.events);
    assert_eq!(heard.fault, None);
    assert!(direct.ring.is_empty());
    assert_eq!(direct.waiting.capacity(), 0);

    let mut delayed = Wire::new(Latency::new(4), 2);
    delayed.carry(block, &sent, &mut heard).unwrap();
    assert_eq!(heard.events, []);
    assert_eq!(heard.fault, None);
    let next = Block::new(block.end(), 2).unwrap();
    delayed.carry(next, &sent, &mut heard).unwrap();
    assert_eq!(heard.fault, Some(Fault::Full));
    assert_eq!(delayed.waiting.len(), 2);
}
