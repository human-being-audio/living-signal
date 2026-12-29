//! Drive the same lookup and wait as the worker, stopping before it opens a file.
use super::*;
use project::Format;
use studio::Rack;

const LIMIT: Duration = Duration::from_secs(10);

fn pair(library: &Library) -> (Minder, Mind, Receiver<Notice>) {
    let (tell, heard) = channel();
    let wanted = Wanted {
        number: 7,
        format: Format::Clap,
        id: "one".into(),
        memory: Some(Memory::of(&[3, 7, 5])),
        patch: project::Patch::default(),
        rate: 48_000,
    };
    let (minder, mind) = Minder::pair(wanted, library.clone(), false, tell);
    (minder, mind, heard)
}

fn await_lookup(library: &Library) {
    let began = Instant::now();
    while !library.looked_up() {
        assert!(began.elapsed() < LIMIT, "the catalog was never read");
        thread::yield_now();
    }
}

#[test]
fn one_scan_between_lookup_and_missing_is_enough() {
    let library = Library::unlisted();
    let (minder, mind, heard) = pair(&library);
    // The lookup can finish but it cannot report Missing yet.
    let held = lock(&minder.state);
    let (send, received) = channel();
    let worker = thread::spawn(move || {
        let path = mind.find();
        send.send((path, mind.wanted, mind.memory)).is_ok()
    });
    await_lookup(&library);
    library.begin_scan();
    library.finish_with("/all/One.clap");
    drop(held);
    assert_eq!(
        heard.recv_timeout(LIMIT).unwrap().read(),
        Some(Heard::Changed(7))
    );
    let looked = received.recv_timeout(LIMIT);
    // Release a broken wait before joining, even if the update was lost.
    minder.let_go();
    assert!(worker.join().unwrap());
    let (path, wanted, memory) = looked.expect("the first rescan did not wake the device");
    assert_eq!(path, Some(PathBuf::from("/all/One.clap")));
    assert_eq!(minder.condition(), Condition::Starting);
    assert_eq!(heard.try_recv().unwrap().read(), Some(Heard::Changed(7)));
    assert_eq!(wanted, minder.wanted);
    assert_eq!(memory.and_then(|m| m.bytes()), Some(vec![3, 7, 5]));
}

#[test]
fn a_found_device_says_starting_before_the_worker_opens_it() {
    let library = Library::unlisted();
    let (minder, mind, heard) = pair(&library);
    mind.become_(Condition::Missing, None);
    assert_eq!(
        heard.recv_timeout(LIMIT).unwrap().read(),
        Some(Heard::Changed(7))
    );
    library.begin_scan();
    library.finish_with("/all/One.clap");
    assert_eq!(mind.find(), Some(PathBuf::from("/all/One.clap")));
    assert_eq!(minder.condition(), Condition::Starting);
    assert_eq!(heard.try_recv().unwrap().read(), Some(Heard::Changed(7)));
}

#[test]
fn a_file_with_the_same_id_in_another_format_cannot_start_the_device() {
    let library = Library::unlisted();
    library.begin_scan();
    let (minder, mind, heard) = pair(&library);
    let worker = thread::spawn(move || mind.find());
    await_lookup(&library);
    assert_eq!(minder.condition(), Condition::Starting);
    library.finish_with("/all/One.vst3");
    assert_eq!(
        heard.recv_timeout(LIMIT).unwrap().read(),
        Some(Heard::Changed(7))
    );
    assert_eq!(minder.condition(), Condition::Missing);
    minder.let_go();
    assert_eq!(worker.join().unwrap(), None);
}

#[test]
fn an_unchanged_catalog_waits_and_a_manual_retry_still_works() {
    let library = Library::unlisted();
    let (minder, mind, heard) = pair(&library);
    let worker = thread::spawn(move || mind.find());
    for attempt in 0..2 {
        if attempt == 1 {
            minder.start_again();
        }
        assert_eq!(
            heard.recv_timeout(LIMIT).unwrap().read(),
            Some(Heard::Changed(7))
        );
        assert_eq!(minder.condition(), Condition::Missing);
        assert_eq!(library.news(), 0);
        assert_eq!(library.place(Format::Clap, "one"), Place::Nowhere(0));
    }
    library.begin_scan();
    library.finish_with("/all/One.clap");
    let next = heard.recv_timeout(LIMIT);
    minder.let_go();
    let path = worker.join().unwrap();
    assert_eq!(next.unwrap().read(), Some(Heard::Changed(7)));
    assert_eq!(path, Some(PathBuf::from("/all/One.clap")));
    assert_eq!(minder.condition(), Condition::Starting);
    assert!(heard.try_recv().is_err());
}

fn with_device(minder: Minder, library: Library) -> crate::Plugins {
    let mut rack = crate::Plugins::new(library);
    rack.insert_for_test(minder);
    rack
}

fn await_change(rack: &mut crate::Plugins) {
    let began = Instant::now();
    loop {
        if rack.news().contains(&Heard::Changed(7)) {
            return;
        }
        assert!(began.elapsed() < LIMIT, "the new worker never answered");
        thread::yield_now();
    }
}

#[test]
fn undo_after_a_worker_decides_to_leave_starts_one_live_replacement() {
    let library = Library::unlisted();
    let (minder, mind, _) = pair(&library);
    let wanted = minder.wanted.clone();
    let mut rack = with_device(minder, library);
    rack.run(vec![]);
    // Stop between leaving the wait and the outer thread's final cleanup.
    assert!(!mind.wait(|| true));
    rack.run(vec![wanted.clone()]);
    assert!(
        !mind.source.current(),
        "Undo revived a worker that has left"
    );
    await_change(&mut rack);
    assert_eq!(rack.condition(7), Condition::Missing);
    rack.run(vec![wanted]);
    rack.start_again(7);
    await_change(&mut rack);
    assert_eq!(rack.condition(7), Condition::Missing);
}

#[test]
fn undo_before_the_decision_keeps_the_same_waiting_worker() {
    let library = Library::unlisted();
    let (minder, mind, _) = pair(&library);
    let wanted = minder.wanted.clone();
    let mut rack = with_device(minder, library);
    rack.run(vec![]);
    rack.run(vec![wanted.clone()]);
    assert!(mind.source.current());
    assert!(!mind.retire_if_unused());
    rack.start_again(7);
    assert!(matches!(
        mind.asked.recv_timeout(LIMIT),
        Ok(Ask::StartAgain)
    ));
    assert_eq!(mind.wanted, wanted);
    assert_eq!(
        mind.memory.and_then(|memory| memory.bytes()),
        Some(vec![3, 7, 5])
    );
}

#[derive(Debug)]
struct Silent;

impl engine::Remote for Silent {
    fn latency(&self) -> timing::Latency {
        timing::Latency::ZERO
    }

    fn ask(&self, _: &engine::Piece, _: &[engine::Frame], _: &[engine::Told]) -> Option<u32> {
        None
    }

    fn answer(&self, _: u32, _: &mut [engine::Frame], _: Duration) -> bool {
        false
    }
}

#[test]
fn a_retiring_engine_can_still_hold_the_running_device_across_undo() {
    let library = Library::unlisted();
    let (minder, mind, _) = pair(&library);
    let outside = Arc::new(Outside::new(Arc::new(Silent), 48_000));
    let original = Arc::downgrade(&outside);
    mind.become_(Condition::Running, Some(outside));
    let engine = minder.outside().unwrap();
    minder.let_go();
    assert!(!mind.retire_if_unused());
    drop(engine);
    assert!(lock(&mind.state).unused());
    // Undo during the last request for settings wins the decision.
    assert!(minder.take_back());
    assert!(!mind.retire_if_unused());
    assert!(Arc::ptr_eq(
        &original.upgrade().unwrap(),
        &minder.outside().unwrap()
    ));
    // Removing it again with no remaining engine makes retirement final.
    minder.let_go();
    assert!(mind.retire_if_unused());
    assert!(!minder.take_back());
}
