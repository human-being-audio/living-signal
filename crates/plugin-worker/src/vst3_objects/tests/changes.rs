use std::{ptr, thread};

use vst3::{
    ComPtr, ComRef, ComWrapper,
    Steinberg::{
        Vst::{IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait},
        kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
};

use super::{Changes, heap, holders, leaves_nothing};

fn changes(queues: usize, points: usize) -> (ComWrapper<Changes>, ComPtr<IParameterChanges>) {
    let ours = Changes::new(queues, points);
    let theirs = ours.to_com_ptr().unwrap();
    (ours, theirs)
}

/// Everything in it, as we see it.
fn seen(ours: &Changes) -> Vec<(u32, i32, f64)> {
    let mut all = vec![];
    ours.each(&mut |id, offset, value| all.push((id, offset, value)));
    all
}

/// Everything in it, as a plugin sees it.
fn read(theirs: &ComPtr<IParameterChanges>) -> Vec<(u32, i32, f64)> {
    let mut all = vec![];
    // SAFETY: the queues are there as long as the list is, and there is room for
    // every answer.
    unsafe {
        for index in 0..theirs.getParameterCount() {
            let queue = ComRef::from_raw(theirs.getParameterData(index)).unwrap();
            for index in 0..queue.getPointCount() {
                let (mut offset, mut value) = (-1, -1.0);
                let went = queue.getPoint(index, &raw mut offset, &raw mut value);
                assert_eq!(went, kResultOk);
                all.push((queue.getParameterId(), offset, value));
            }
        }
    }
    all
}

/// The queue that a plugin gets for a setting, and where that is.
fn queue(
    theirs: &ComPtr<IParameterChanges>,
    id: u32,
) -> Option<(i32, ComRef<'_, IParamValueQueue>)> {
    let mut index = -1;
    // SAFETY: the queue is there as long as the list is.
    let queue = unsafe {
        let queue = theirs.addParameterData(&raw const id, &raw mut index);
        ComRef::from_raw(queue)
    };
    queue.map(|queue| (index, queue))
}

fn add(queue: &ComRef<'_, IParamValueQueue>, offset: i32, value: f64) -> (tresult, i32) {
    let mut index = -1;
    // SAFETY: there is room for the answer.
    let went = unsafe { queue.addPoint(offset, value, &raw mut index) };
    (went, index)
}

#[test]
fn a_plugin_reads_what_we_put_in() {
    let (ours, theirs) = changes(3, 4);
    assert_eq!(read(&theirs), []);
    assert!(ours.add(70, 5, 0.5));
    assert!(ours.add(u32::MAX, 0, 1.0));
    assert!(ours.add(70, 9, 0.9));
    assert!(ours.add(70, 0, 0.0), "in any order");
    assert!(ours.add(70, 7, 0.7));
    assert!(ours.add(70, 5, 0.6), "in its place");
    let expected = [
        (70, 0, 0.0),
        (70, 5, 0.6),
        (70, 7, 0.7),
        (70, 9, 0.9),
        (u32::MAX, 0, 1.0),
    ];
    assert_eq!(read(&theirs), expected);
    assert_eq!(seen(&ours), expected);
}

#[test]
fn we_read_what_a_plugin_puts_in() {
    let (ours, theirs) = changes(2, 3);
    let (index, first) = queue(&theirs, 8).unwrap();
    assert_eq!(index, 0);
    assert_eq!(seen(&ours), [], "there is no point yet");
    assert_eq!(add(&first, 10, 0.1), (kResultOk, 0));
    assert_eq!(add(&first, 30, 0.3), (kResultOk, 1));
    assert_eq!(add(&first, 20, 0.2), (kResultOk, 1), "between them");
    let (index, second) = queue(&theirs, 9).unwrap();
    assert_eq!(index, 1);
    assert_eq!(add(&second, i32::MIN, f64::MAX), (kResultOk, 0));
    let (index, again) = queue(&theirs, 8).unwrap();
    assert_eq!((index, again.as_ptr()), (0, first.as_ptr()));
    assert_eq!(add(&again, 30, 0.4), (kResultOk, 2), "in its place");

    let expected = [
        (8, 10, 0.1),
        (8, 20, 0.2),
        (8, 30, 0.4),
        (9, i32::MIN, f64::MAX),
    ];
    assert_eq!(seen(&ours), expected);
    assert_eq!(read(&theirs), expected);
}

#[test]
fn there_is_only_the_room_that_was_made() {
    let (ours, theirs) = changes(2, 2);
    for id in [1, 2] {
        assert!(ours.add(id, 4, 0.4) && ours.add(id, 6, 0.6));
        assert!(!ours.add(id, 5, 0.5));
        assert!(ours.add(id, 6, 0.7), "one that is there can change");
    }
    assert!(!ours.add(3, 0, 0.0));
    assert!(queue(&theirs, 3).is_none());
    let (_, full) = queue(&theirs, 1).unwrap();
    assert_eq!(add(&full, 0, 0.0), (kResultFalse, -1));
    let expected = [(1, 4, 0.4), (1, 6, 0.7), (2, 4, 0.4), (2, 6, 0.7)];
    assert_eq!(seen(&ours), expected);

    let (ours, theirs) = changes(0, 2);
    assert!(!ours.add(1, 0, 0.0));
    assert!(queue(&theirs, 1).is_none());
    let (ours, theirs) = changes(1, 0);
    assert!(!ours.add(1, 0, 0.0));
    let (_, full) = queue(&theirs, 1).unwrap();
    assert_eq!(add(&full, 0, 0.0), (kResultFalse, -1));
}

#[test]
fn it_starts_over_when_cleared() {
    let (ours, theirs) = changes(2, 2);
    assert!(ours.add(1, 0, 0.1) && ours.add(1, 1, 0.2) && ours.add(2, 0, 0.3));
    ours.clear();
    assert_eq!((seen(&ours), read(&theirs)), (vec![], vec![]));
    // SAFETY: it may be asked for any place.
    assert!(unsafe { theirs.getParameterData(0) }.is_null());
    assert!(ours.add(5, 3, 0.5) && ours.add(1, 2, 0.4));
    assert_eq!(read(&theirs), [(5, 3, 0.5), (1, 2, 0.4)]);
}

#[test]
fn a_plugin_that_asks_for_nonsense_gets_nothing() {
    let (ours, theirs) = changes(3, 3);
    assert!(ours.add(1, 0, 0.1) && ours.add(1, 1, 0.2));
    let (_, queue) = queue(&theirs, 1).unwrap();
    let (mut offset, mut value) = (-7, -7.0);
    // SAFETY: there is room for each answer, or it is null.
    unsafe {
        for index in [-1, 1, 2, i32::MAX, i32::MIN] {
            assert!(theirs.getParameterData(index).is_null(), "{index}");
        }
        for index in [-1, 2, 3, i32::MAX, i32::MIN] {
            let went = queue.getPoint(index, &raw mut offset, &raw mut value);
            assert_eq!((went, offset, value), (kResultFalse, -7, -7.0), "{index}");
        }
        let (no_offset, no_value) = (ptr::null_mut(), ptr::null_mut());
        for went in [
            queue.getPoint(0, no_offset, &raw mut value),
            queue.getPoint(0, &raw mut offset, no_value),
        ] {
            assert_eq!((went, offset, value), (kInvalidArgument, -7, -7.0));
        }
        assert!(
            theirs
                .addParameterData(ptr::null(), &raw mut offset)
                .is_null()
        );
        // Not everyone wants to know where it went.
        let new = theirs.addParameterData(&raw const *Box::new(2), ptr::null_mut());
        let new = ComRef::from_raw(new).unwrap();
        assert_eq!(new.addPoint(4, 0.4, ptr::null_mut()), kResultOk);
    }
    assert_eq!(seen(&ours), [(1, 0, 0.1), (1, 1, 0.2), (2, 4, 0.4)]);
}

/// Every order of the same points comes to the same thing.
#[test]
fn points_are_in_order_however_they_come() {
    let value = |offset: i32| f64::from(offset) / 8.0;
    let mut orders = vec![vec![]];
    for point in 0..5 {
        let with = |order: &Vec<i32>| {
            let places = 0..=order.len();
            let order = order.clone();
            places.map(move |at| {
                let mut order = order.clone();
                order.insert(at, point);
                order
            })
        };
        orders = orders.iter().flat_map(with).collect();
    }
    assert_eq!(orders.len(), 120);
    let (ours, _theirs) = changes(1, 5);
    for order in orders {
        ours.clear();
        for &offset in &order {
            assert!(ours.add(1, offset, 9.0) && ours.add(1, offset, value(offset)));
        }
        let expected: Vec<_> = (0..5).map(|offset| (1, offset, value(offset))).collect();
        assert_eq!(seen(&ours), expected, "{order:?}");
    }
}

#[test]
fn a_plugin_may_count_and_even_keep_a_queue() {
    leaves_nothing(|| {
        let (ours, theirs) = changes(2, 2);
        let (_, lent) = queue(&theirs, 1).unwrap();
        assert_eq!(holders(lent.as_ptr()), 1, "it is lent");
        for _ in 0..3 {
            drop(lent.to_com_ptr());
            drop(lent.cast::<IParamValueQueue>());
        }
        assert_eq!(holders(lent.as_ptr()), 1);
        assert_eq!(add(&lent, 0, 0.5), (kResultOk, 0));
        assert!(lent.cast::<IParameterChanges>().is_none());

        let kept = lent.to_com_ptr();
        assert_eq!(holders(theirs.as_ptr()), 2);
        drop(ours);
        assert_eq!(holders(theirs.as_ptr()), 1);
        drop(theirs);
        assert_eq!(holders(kept.as_ptr()), 1);
        assert_eq!(add(&kept.as_com_ref(), 1, 0.6), (kResultOk, 1));
    });
}

#[test]
fn nothing_touches_the_heap_after_it_is_made() {
    let (ours, theirs) = changes(8, 16);
    let mut sum = 0.0;
    let touched = heap(|| {
        for _ in 0..3 {
            ours.clear();
            for n in 0..200 {
                // Some find no room.
                ours.add(n % 5, i32::try_from(n * 7 % 40).unwrap(), 0.5);
                if let Some((_, queue)) = queue(&theirs, n % 11) {
                    add(&queue, i32::try_from(n * 3 % 50).unwrap(), 0.25);
                    drop(queue.to_com_ptr());
                }
            }
            ours.each(&mut |_, _, value| sum += value);
        }
        drop(theirs.clone());
    });
    assert_eq!(touched, (0, 0));
    assert!(sum > 0.0);
}

#[test]
fn it_is_made_on_one_thread_and_used_on_another() {
    let (ours, theirs) = changes(2, 2);
    assert!(ours.add(1, 0, 0.1));
    let ours = thread::spawn(move || {
        assert_eq!(read(&theirs), [(1, 0, 0.1)]);
        ours.clear();
        assert!(ours.add(2, 1, 0.2));
        ours
    });
    assert_eq!(seen(&ours.join().unwrap()), [(2, 1, 0.2)]);
}
