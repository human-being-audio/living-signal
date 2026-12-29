use std::{sync::Arc, thread};

use super::*;

const LONG: Duration = Duration::from_secs(20);

fn both() -> (Arc<Link>, Work) {
    let mut link = Link::new().expect("there is memory");
    let work = Work::open(link.name().expect("nobody has opened it"));
    let work = work.expect("it is there");
    link.settle(Latency::new(7));
    (Arc::new(link), work)
}

#[test]
fn everything_arrives_as_it_was_sent() {
    let (link, mut work) = both();
    let place = Place {
        beat: 5.25,
        bar: 4.0,
        bars: -1,
        seconds: 2.125,
    };
    let piece = Piece {
        steady: 1 << 40,
        starts_over: true,
        place: Some(place),
        speed: 174.5,
        speed_change: -0.001,
        meter: Meter::new(99, 32).unwrap(),
    };
    let told = [
        (0, What::on(127)),
        (2, What::off(0)),
        (
            2,
            What::Set {
                setting: u32::MAX,
                value: -0.1,
            },
        ),
    ];
    let told = told.map(|(at, what)| Told { at, what });
    let heard = [[0.5, -0.5], [f32::MIN_POSITIVE, 1.0], [-0.0, 0.25]];
    let ticket = link.ask(&piece, &heard, &told).unwrap();

    let mut block = Block::default();
    let job = work.next(&mut block, LONG).unwrap();
    assert_eq!((job.frames, job.piece), (3, piece));
    assert_eq!(block.told, told);
    for side in 0..2 {
        let sent = heard.map(|frame| frame[side].to_bits());
        let came: Vec<_> = block.heard[side][..3].iter().map(|s| s.to_bits()).collect();
        assert_eq!(came, sent);
        block.said[side][..3].copy_from_slice(&[1.0, 2.0, 3.0]);
    }
    block.said[1][0] = -4.0;
    work.done(job, &block);
    let mut out = [[0.0; 2]; 3];
    assert!(link.answer(ticket, &mut out, LONG));
    assert_eq!(out, [[1.0, -4.0], [2.0, 2.0], [3.0, 3.0]]);
    assert_eq!(link.latency(), Latency::new(7));
    Work::open("/nothing-is-called-this").unwrap_err();
}

#[test]
fn a_full_repair_and_request_fit_and_an_extra_message_refuses_the_whole_piece() {
    let (link, mut work) = both();
    let piece = Piece::default();
    let heard = [[0.0; 2]; 256];
    let mut told = vec![
        Told {
            at: 0,
            what: What::on(60)
        };
        4_096 + 128 + 256
    ];
    told.push(Told {
        at: 255,
        what: What::off(60),
    });
    assert_eq!(link.ask(&piece, &heard, &told), None);
    told.remove(0);
    let mut block = Block::default();
    for _ in 0..SLOTS {
        let ticket = link.ask(&piece, &heard, &told).unwrap();
        let job = work.next(&mut block, LONG).unwrap();
        assert_eq!(block.told, told);
        work.done(job, &block);
        assert!(link.answer(ticket, &mut [[0.0; 2]; 256], LONG));
    }
}

#[test]
fn it_only_rests_if_the_last_answer_said_so() {
    let (link, mut work) = both();
    assert!(!link.rests(), "it has said nothing yet");
    let (piece, heard) = (Piece::default(), [[0.0; 2]; 4]);
    let (mut block, mut out) = (Block::default(), heard);
    for rests in [true, false, true] {
        let ticket = link.ask(&piece, &heard, &[]).unwrap();
        let job = work.next(&mut block, LONG).unwrap();
        block.rests = rests;
        work.done(job, &block);
        assert!(link.answer(ticket, &mut out, LONG));
        assert_eq!(link.rests(), rests);
    }
    let ticket = link.ask(&piece, &heard, &[]).unwrap();
    assert!(!link.answer(ticket, &mut out, Duration::from_millis(1)));
    assert!(!link.rests(), "nobody knows");
}

#[test]
fn a_piece_that_failed_is_no_answer_but_not_late_either() {
    let (link, mut work) = both();
    let (piece, heard) = (Piece::default(), [[1.0; 2]; 4]);
    let mut block = Block::default();
    for fails in [true, true, false] {
        let ticket = link.ask(&piece, &heard, &[]).expect("it is not behind");
        let job = work.next(&mut block, LONG).unwrap();
        assert!(!block.failed, "every piece is a new try");
        (block.rests, block.failed) = (true, fails);
        work.done(job, &block);
        let mut out = [[9.0; 2]; 4];
        assert_eq!(link.answer(ticket, &mut out, LONG), !fails);
        let expected = if fails { 9.0 } else { 0.0 };
        assert_eq!(out, [[expected; 2]; 4]);
        assert_eq!(link.rests(), !fails);
        assert_eq!((link.missed(), link.is_stuck()), (0, false));
    }
}

#[test]
fn a_note_arrives_exactly_as_it_was_played() {
    let (link, mut work) = both();
    let on = |key, velocity, tuning| What::NoteOn {
        key,
        velocity: Velocity::new(velocity),
        tuning: Tuning::new(tuning),
    };
    let off = |key, velocity| What::NoteOff {
        key,
        velocity: Velocity::new(velocity),
    };
    let played = [
        on(0, 0, 0),
        on(127, u16::MAX, i32::MIN),
        on(1, 1, i32::MAX),
        on(2, 52_428, -1),
        off(0, 0),
        off(127, u16::MAX),
        off(1, 513),
    ];
    let told: Vec<_> = (0..).zip(played).collect();
    let told = told.into_iter().map(|(at, what)| Told { at, what });
    let told: Vec<_> = told.collect();
    // The place of a note has held something else before.
    let set = What::Set {
        setting: u32::MAX,
        value: -1.5,
    };
    let mut block = Block::default();
    for told in [vec![Told { at: 0, what: set }; 7], told] {
        for _ in 0..SLOTS {
            link.ask(&Piece::default(), &[[0.0; 2]; 8], &told).unwrap();
            let job = work.next(&mut block, LONG).unwrap();
            assert_eq!(block.told, told);
            work.done(job, &block);
        }
    }
}

/// A plugin may do anything with a key that there isn't.
#[test]
fn a_note_that_nobody_can_play_is_left_out() {
    let (link, work) = both();
    let told = (0..8).map(|key| Told {
        at: 0,
        what: What::on(key),
    });
    let told: Vec<_> = told.collect();
    link.ask(&Piece::default(), &[[0.0; 2]; 4], &told).unwrap();
    let entries = &link.wire.slots[0].told;
    entries[0].number.store(128, Relaxed);
    entries[1].velocity.store(65_536, Relaxed);
    entries[2].velocity.store(u32::MAX, Relaxed);
    entries[3].value.store(1 << 31, Relaxed);
    entries[4].value.store(u64::MAX << 32, Relaxed);
    entries[5].value.store(f64::NAN.to_bits(), Relaxed);
    entries[6].kind.store(1, Relaxed);
    entries[6].velocity.store(70_000, Relaxed);
    let mut block = Block::default();
    work.next(&mut block, LONG).unwrap();
    assert_eq!(block.told, told[7..]);
}

#[test]
fn two_threads_never_mix_anything_up() {
    let (link, mut work) = both();
    let other = thread::spawn(move || {
        let mut block = Block::default();
        while let Some(job) = work.next(&mut block, LONG) {
            if job.frames == 0 {
                break;
            }
            for (heard, said) in block.heard.iter().zip(&mut block.said) {
                for (heard, said) in heard[..job.frames].iter().zip(said) {
                    *said = heard * 2.0;
                }
            }
            work.done(job, &block);
        }
    });
    // Up to three at a time are on their way.
    for round in 0..20_000_u16 {
        let pieces: Vec<_> = (0..=round % 3)
            .map(|n| vec![[f32::from(round), f32::from(n)]; 1 + usize::from(round % 64)])
            .collect();
        let tickets: Vec<_> = pieces
            .iter()
            .map(|heard| link.ask(&Piece::default(), heard, &[]).unwrap())
            .collect();
        for (heard, ticket) in pieces.iter().zip(tickets) {
            let mut out = vec![[0.0; 2]; heard.len()];
            assert!(link.answer(ticket, &mut out, LONG));
            let expected = heard.iter().map(|frame| frame.map(|side| side * 2.0));
            assert!(out.into_iter().eq(expected), "round {round}");
        }
    }
    assert_eq!(link.missed(), 0);
    link.ask(&Piece::default(), &[], &[]).unwrap();
    other.join().unwrap();
}

#[test]
fn one_that_is_too_late_is_not_waited_for_until_it_has_caught_up() {
    let (link, mut work) = both();
    let (piece, heard) = (Piece::default(), [[1.0; 2]; 4]);
    let first = link.ask(&piece, &heard, &[]).unwrap();
    let second = link.ask(&piece, &heard, &[]).unwrap();
    let mut out = [[9.0; 2]; 4];
    let began = Instant::now();
    assert!(!link.answer(first, &mut out, Duration::from_millis(5)));
    assert!(began.elapsed() >= Duration::from_millis(5));
    assert_eq!(out, [[9.0; 2]; 4], "nothing was made up");
    assert_eq!(link.ask(&piece, &heard, &[]), None);
    assert_eq!(link.missed(), 1);

    let mut block = Block::default();
    let job = work.next(&mut block, LONG).unwrap();
    work.done(job, &block);
    assert_eq!(link.ask(&piece, &heard, &[]), None, "there is one more");
    let job = work.next(&mut block, LONG).unwrap();
    work.done(job, &block);
    assert!(
        link.answer(second, &mut out, Duration::ZERO),
        "it came after all"
    );
    assert!(link.ask(&piece, &heard, &[]).is_some());
}

#[test]
fn nobody_waits_for_one_that_is_over() {
    let (link, mut work) = both();
    let (piece, heard) = (Piece::default(), [[1.0; 2]; 4]);
    let (first, second) = (
        link.ask(&piece, &heard, &[]).unwrap(),
        link.ask(&piece, &heard, &[]).unwrap(),
    );
    let mut block = Block::default();
    let job = work.next(&mut block, LONG).unwrap();
    work.done(job, &block);
    let (other, began) = (Arc::clone(&link), Instant::now());
    let ends = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        other.give_up();
    });
    let mut out = [[9.0; 2]; 4];
    assert!(!link.answer(second, &mut out, LONG));
    assert!(began.elapsed() < LONG / 4, "it was waited for");
    ends.join().unwrap();
    assert!(link.answer(first, &mut out, LONG), "that was there before");
    link.resume();
    assert_eq!(link.ask(&piece, &heard, &[]), None);
}

#[test]
fn there_is_only_room_for_so_much() {
    let (link, _work) = both();
    let ask = |frames| link.ask(&Piece::default(), &vec![[0.0; 2]; frames], &[]);
    assert_eq!(ask(LONGEST + 1), None);
    for _ in 0..SLOTS {
        ask(LONGEST).unwrap();
    }
    assert_eq!(ask(1), None);
}

/// The process on the other end can write whatever it likes.
#[test]
fn nonsense_from_the_other_side_stays_harmless() {
    let (link, work) = both();
    let ticket = link.ask(&Piece::default(), &[[1.0; 2]; 4], &[]).unwrap();
    let mut out = [[0.0; 2]; 4];
    for answered in [u32::MAX, 1_000, 1 << 31, 9] {
        work.wire.answered.store(answered, Release);
        assert!(!link.answer(ticket, &mut out, Duration::ZERO), "{answered}");
        assert_eq!(link.ask(&Piece::default(), &[[1.0; 2]; 4], &[]), None);
    }
    // And so can we, as far as the plugin's end knows.
    let slot = &link.wire.slots[0];
    slot.frames.store(u32::MAX, Relaxed);
    slot.events.store(u32::MAX, Relaxed);
    for (entry, at) in slot.told.iter().zip([5, 3, 4, 9_999, 2]) {
        entry.at.store(at, Relaxed);
    }
    slot.told[1].kind.store(77, Relaxed);
    slot.told[2].number.store(300, Relaxed);
    let mut block = Block::default();
    let job = work.next(&mut block, LONG).unwrap();
    assert_eq!(job.frames, LONGEST);
    // Memory that nobody has written to is a key that hardly goes down.
    let key = What::NoteOn {
        key: 0,
        velocity: Velocity::NONE,
        tuning: Tuning::NONE,
    };
    assert_eq!(block.told, [Told { at: 5, what: key }]);
}

#[test]
fn a_restore_and_a_new_piece_compete_for_one_ticket_even_across_wrap() {
    use std::sync::Barrier;
    let (link, mut work) = both();
    let mut block = Block::default();
    let first = u32::MAX - 16;
    link.asked.store(u64::from(first), Relaxed);
    link.wire.asked.store(first, Relaxed);
    link.wire.answered.store(first, Relaxed);
    work.done = first;
    let notes = [Told {
        at: 12,
        what: What::off(64),
    }];
    for i in 0..96 {
        let ticket = first.wrapping_add(i);
        let frames = 32 << (i % 6);
        let send = || link.ask(&Piece::default(), &[[0.0; 2]; 1_024][..frames], &notes);
        let start = Barrier::new(2);
        let (paused, posted) = thread::scope(|scope| {
            let control = scope.spawn(|| {
                start.wait();
                link.pause()
            });
            start.wait();
            let posted = send();
            (control.join().unwrap(), posted)
        });
        assert_eq!(paused, posted.is_none());
        if paused {
            assert!(work.next(&mut block, Duration::ZERO).is_none());
            link.resume();
            assert_eq!(send(), Some(ticket));
        } else {
            assert_eq!(posted, Some(ticket));
        }
        assert!(!link.pause());
        let job = work.next(&mut block, LONG).unwrap();
        assert_eq!(block.told, notes);
        assert_eq!(job.frames, frames);
        work.done(job, &block);
        assert!(link.answer(ticket, &mut [[1.0; 2]; 1_024][..frames], LONG));
    }
}

fn reported(setting: u32, origin: engine::Origin, movement: engine::Movement) -> engine::Gesture {
    engine::Gesture {
        at: 0,
        setting,
        origin,
        movement,
    }
}

#[test]
fn a_repeated_turn_survives_the_trip_and_even_pieces_already_sent_yield_the_knob() {
    use engine::{
        Movement::{Begin, End, Value},
        Origin::{Controller, Flush, Process},
    };
    let (link, mut work) = both();
    let mut block = Block::default();
    let mut reply = Feedback::default();
    let id = u32::MAX - 1;
    let lane = Told {
        at: 2,
        what: What::Set {
            setting: id,
            value: 0.5,
        },
    };
    let key = Told {
        at: 2,
        what: What::on(7),
    };
    let other = Told {
        at: 3,
        what: What::Set {
            setting: 1,
            value: 0.25,
        },
    };
    let piece = Piece::default();
    let heard = [[0.0; 2]; 16];
    let mut out = heard;
    let send = || link.ask(&piece, &heard, &[lane, key, other]).expect("room");
    let first = link.ask(&piece, &heard, &[]).unwrap();
    let second = send();
    let third = send();
    let job = work.next(&mut block, LONG).unwrap();
    let mut events = [
        reported(id, Flush, Begin),
        reported(id, Flush, Value(-0.0)),
        reported(id, Flush, End),
        reported(id, Controller, Begin),
        reported(id, Controller, Value(0.75)),
        reported(id, Controller, End),
        reported(id, Process, Begin),
        reported(id, Process, Value(f64::from_bits(0x3fdb_0000_0000_0001))),
        reported(id, Process, End),
    ];
    events[7].at = 14;
    events[8].at = 15;
    for event in events {
        block.edits.push(event);
    }
    work.done(job, &block);
    assert!(link.answer(first, &mut out, LONG));
    link.gestures(first, &mut reply);
    assert_eq!(reply.events(), Some(events.as_slice()));
    assert!(matches!(reply.events().unwrap()[1].movement, Value(v) if v.is_sign_negative()));
    let fourth = send();
    for ticket in [second, third, fourth] {
        let job = work.next(&mut block, LONG).unwrap();
        if ticket == fourth {
            assert_eq!(block.told, [lane, key, other]);
        } else {
            assert_eq!(block.told, [key, other]);
        }
        work.done(job, &block);
        assert!(link.answer(ticket, &mut out, LONG));
        reply.clear();
        link.gestures(ticket, &mut reply);
        assert_eq!(reply.events().unwrap(), []);
    }
}

#[test]
fn the_worker_cannot_report_an_extra_event_an_invalid_value_or_an_impossible_time() {
    use engine::{
        Movement::Value,
        Origin::{Controller, Process},
    };
    let (link, mut work) = both();
    let mut block = Block::default();
    let mut reply = Feedback::default();
    for bad in [
        reported(u32::MAX, Process, Value(0.25)),
        reported(0, Process, Value(f64::NAN)),
        engine::Gesture {
            at: 1,
            ..reported(1, Controller, Value(1.0))
        },
        engine::Gesture {
            at: 2,
            ..reported(2, Process, Value(1.0))
        },
    ] {
        let mut out = [[0.0; 2]; 2];
        let ticket = link.ask(&Piece::default(), &out, &[]).unwrap();
        let job = work.next(&mut block, LONG).unwrap();
        block.edits.push(reported(2, Process, Value(0.25)));
        block.edits.push(bad);
        work.done(job, &block);
        assert!(link.answer(ticket, &mut out, LONG));
        reply.clear();
        link.gestures(ticket, &mut reply);
        assert_eq!(reply.events(), None);
    }
    // A thread that does not follow the protocol has the whole wire.
    let mut out = [[0.0; 2]; 2];
    let ticket = link.ask(&Piece::default(), &out, &[]).unwrap();
    let job = work.next(&mut block, LONG).unwrap();
    for _ in 0..=engine::EDITS {
        block.edits.push(reported(3, Process, Value(0.25)));
    }
    work.done(job, &block);
    assert!(link.answer(ticket, &mut out, LONG));
    reply.clear();
    link.gestures(ticket, &mut reply);
    assert_eq!(reply.events(), None);
}

#[test]
fn all_pairs_use_one_ticket_and_only_whole_pieces_travel() {
    let mut link = Link::new().unwrap();
    let mut work = Work::open(link.name().unwrap()).unwrap();
    let side = || {
        (0..8)
            .map(|i| engine::AudioPort {
                number: i * 3,
                name: String::new(),
                channels: 2,
                auxiliary: true,
                connected: true,
                stays_on: false,
            })
            .collect()
    };
    let ports = AudioPorts::new(side(), side()).unwrap();
    let mut block = Block::for_ports(&ports);
    link.connect(ports);
    link.settle(Latency::ZERO);
    let piece = Piece::default();
    let keys: Vec<_> = (0_u8..=8)
        .map(|i| {
            let n = f32::from(i);
            vec![[n, -n]; LONGEST]
        })
        .collect();
    let mut pairs: Vec<_> = keys.iter().map(Vec::as_slice).collect();
    assert_eq!(link.ask(&piece, pairs[0], &[]), None);
    assert_eq!(link.ask_all(&piece, &pairs[..8], &[]), None);
    pairs[8] = &keys[8][..LONGEST - 1];
    assert_eq!(link.ask_all(&piece, &pairs, &[]), None);
    assert!(work.next(&mut block, Duration::ZERO).is_none());
    for n in 0..=SLOTS {
        let count = if n % 2 == 0 { 1_024 } else { 37 };
        for (pair, key) in pairs.iter_mut().zip(&keys) {
            *pair = &key[..count];
        }
        let ticket = link.ask_all(&piece, &pairs, &[]).unwrap();
        assert_eq!(ticket, n);
        let job = work.next(&mut block, LONG).unwrap();
        assert_eq!(job.frames, count);
        let ins = std::iter::once(&block.heard).chain(&block.keys);
        let outs = std::iter::once(&mut block.said).chain(&mut block.outputs);
        for (i, (input, output)) in (0_u8..).zip(ins.zip(outs)) {
            for side in 0..2 {
                let sign = [1.0, -1.0][side];
                let expected = sign * f32::from(i);
                assert_eq!(input[side][..count], vec![expected; count]);
                output[side][..count].fill(expected + 0.5);
            }
        }
        work.done(job, &block);
        let mut out = vec![[0.0; 2]; count];
        assert!(link.answer(ticket, &mut out, LONG));
        assert_eq!(out, vec![[0.5; 2]; count]);
        assert!(!link.extra(ticket, 8, &mut out));
        assert!(!link.extra(ticket.wrapping_sub(1), 0, &mut out));
        // Two pieces ago the reply had exactly this length.
        assert!(!link.extra(ticket.wrapping_sub(2), 0, &mut out));
        // This one is in the same slot.
        assert!(!link.extra(ticket.wrapping_sub(SLOTS), 0, &mut out));
        for i in 1_u8..=8 {
            assert!(link.extra(ticket, usize::from(i - 1), &mut out));
            let n = f32::from(i);
            assert_eq!(out, vec![[n + 0.5, 0.5 - n]; count]);
        }
    }
}
