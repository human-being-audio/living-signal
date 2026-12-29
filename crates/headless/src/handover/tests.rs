use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
        mpsc::{TryRecvError, TrySendError},
    },
};

use super::channel;

#[test]
fn full_and_empty_give_the_callers_their_own_things_back() {
    let (mut tx, mut rx) = channel::<_, 1>();
    for i in 0..10_000 {
        assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
        tx.try_send(Cell::new(i)).unwrap();
        let next = Cell::new(i + 1);
        let failed = tx.try_send(next);
        assert_eq!(failed, Err(TrySendError::Full(Cell::new(i + 1))));
        assert_eq!(rx.try_recv().unwrap().into_inner(), i);
    }
}

#[test]
fn close_after_a_notice_keeps_every_notice_in_order() {
    let (mut tx, mut rx) = channel::<_, 2>();
    tx.try_send(0).unwrap();
    for i in 1..10_001 {
        tx.try_send(i).unwrap();
        assert_eq!(tx.try_send(i + 1), Err(TrySendError::Full(i + 1)));
        assert_eq!(rx.try_recv(), Ok(i - 1));
    }
    tx.try_send(10_001).unwrap();
    drop(tx);
    assert_eq!(rx.try_recv(), Ok(10_000));
    assert_eq!(rx.try_recv(), Ok(10_001));
    assert_eq!(rx.try_recv(), Err(TryRecvError::Disconnected));
}

#[derive(Debug)]
struct Notice(Arc<AtomicUsize>);

impl Drop for Notice {
    fn drop(&mut self) {
        self.0.fetch_add(1, Relaxed);
    }
}

#[test]
fn closing_the_listener_leaves_the_retired_work_for_the_owner() {
    let drops = Arc::new(AtomicUsize::new(0));
    let notice = || Notice(Arc::clone(&drops));
    let (mut tx, rx) = channel::<_, 2>();
    tx.try_send(notice()).unwrap();
    tx.try_send(notice()).unwrap();
    drop(rx);
    assert_eq!(drops.load(Relaxed), 0);
    let Err(TrySendError::Disconnected(rejected)) = tx.try_send(notice()) else {
        panic!("a disconnected owner must recover the payload");
    };
    assert_eq!(drops.load(Relaxed), 0);
    drop(tx);
    assert_eq!(drops.load(Relaxed), 2);
    drop(rejected);
    assert_eq!(drops.load(Relaxed), 3);
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn pressure_on_both_ends_never_reorders_a_return() {
    use std::thread;
    const TURNS: u32 = 100_000;
    let (mut tx, mut rx) = channel::<_, 2>();
    let owner = thread::spawn(move || {
        for i in 0..TURNS {
            let mut next = Cell::new(i);
            loop {
                match tx.try_send(next) {
                    Ok(()) => break,
                    Err(TrySendError::Full(retry)) => {
                        next = retry;
                        thread::yield_now();
                    }
                    Err(TrySendError::Disconnected(_)) => panic!("listener went away"),
                }
            }
        }
    });
    let mut next = 0;
    loop {
        match rx.try_recv() {
            Ok(n) => {
                assert_eq!(n.into_inner(), next);
                next += 1;
            }
            Err(TryRecvError::Empty) => thread::yield_now(),
            Err(TryRecvError::Disconnected) => break,
        }
    }
    owner.join().unwrap();
    assert_eq!(next, TURNS);
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn the_owner_drops_the_work_even_when_a_return_has_no_room() {
    use std::thread;
    #[derive(Debug)]
    struct Work {
        owner: thread::ThreadId,
        count: Arc<AtomicUsize>,
    }

    impl Drop for Work {
        fn drop(&mut self) {
            assert_eq!(thread::current().id(), self.owner);
            self.count.fetch_add(1, Relaxed);
        }
    }

    let count = Arc::new(AtomicUsize::new(0));
    let (mut send, mut accept) = channel::<_, 1>();
    let (mut retire, collect) = channel::<_, 2>();
    let work = || Work {
        owner: thread::current().id(),
        count: Arc::clone(&count),
    };
    retire.try_send(work()).unwrap();
    retire.try_send(work()).unwrap();
    send.try_send(work()).unwrap();
    let callback = thread::spawn(move || {
        let next = accept.try_recv().unwrap();
        let Err(TrySendError::Full(keep)) = retire.try_send(next) else {
            panic!("the last stage has to stay with the callback");
        };
        (keep, accept, retire)
    });
    let (keep, accept, retire) = callback.join().unwrap();
    assert_eq!(count.load(Relaxed), 0);
    drop((collect, send));
    assert_eq!(count.load(Relaxed), 0);
    drop((keep, accept, retire));
    assert_eq!(count.load(Relaxed), 3);
}

#[test]
fn a_paused_publisher_never_holds_the_reader_up() {
    let (mut tx, mut rx) = channel::<i32, 1>();
    // A writer has filled its slot, but is suspended before publishing.
    let mut write = tx.0.write_chunk(1).unwrap();
    write.as_mut_slices().0[0] = 7;
    assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
    write.commit_all();
    assert_eq!(rx.try_recv(), Ok(7));
    // A reader has seen the work and has yet to release the only slot.
    tx.try_send(9).unwrap();
    let read = rx.0.read_chunk(1).unwrap();
    assert_eq!(read.as_slices().0, &[9]);
    assert_eq!(tx.try_send(10), Err(TrySendError::Full(10)));
    read.commit_all();
    tx.try_send(10).unwrap();
    assert_eq!(rx.try_recv(), Ok(10));
}
