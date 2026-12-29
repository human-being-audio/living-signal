//! Drive the same lookup and wait as the worker, stopping before it opens a file.
use super::*;
use project::Format;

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
