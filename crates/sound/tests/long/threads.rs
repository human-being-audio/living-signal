//! With threads, as the program has it.

use std::{
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use super::*;

fn until(what: &str, is_so: impl Fn() -> bool) {
    let begun = Instant::now();
    while !is_so() {
        assert!(begun.elapsed() < Duration::from_secs(20), "{what}");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_page_that_is_replaced_meanwhile_is_never_heard() {
    // Room for three pages, and everybody goes round six of them.
    let pages = Pages::new(3 * PAGE * size_of::<Frame>());
    let frames = numbered(6 * PAGE);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    let is_done = AtomicBool::new(false);
    let heard = AtomicUsize::new(0);
    thread::scope(|threads| {
        for reader in 0..2_usize {
            let (sound, frames) = (&sound, &frames);
            let (is_done, heard) = (&is_done, &heard);
            threads.spawn(move || {
                // A whole page at once, so that many are replaced while they are copied.
                let mut out = vec![[0.0; 2]; PAGE];
                let mut page = reader;
                while !is_done.load(Relaxed) {
                    page = (page + 5) % 6;
                    let from = page * PAGE;
                    sound.read(from, &mut out, Patience::None);
                    for (read, right) in out.iter().zip(&frames[from..]) {
                        assert!(is_right(*read, *right), "{read:?} at {right:?}");
                    }
                    heard.fetch_add(out.iter().filter(|out| out[0] > 0.0).count(), Relaxed);
                }
            });
        }
        let mut page = 0;
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_millis(700) {
            page = (page + 1) % 6;
            some(&sound, page * PAGE, 1, Patience::Endless);
        }
        is_done.store(true, Relaxed);
    });
    assert!(heard.load(Relaxed) > 10_000, "something was there");
    assert!(sound.missed() > 10_000, "and something wasn't");
}

#[test]
fn the_thread_brings_what_is_wanted_for_as_long_as_it_is_needed() {
    let pages = Pages::new(8 * MB);
    pages.start();
    pages.start();
    let frames = numbered(100 * PAGE);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    // Somebody plays all of it, twenty times as fast as anybody can hear.
    sound.want_now(0, false);
    until("it begins", || sound.has(0..PAGE));
    for (at, block) in frames.chunks(480).enumerate() {
        let from = at * 480;
        sound.want(from, false);
        thread::sleep(Duration::from_micros(500));
        // How soon it comes depends on what else this computer does.
        until("it goes on", || {
            some(&sound, from, block.len(), Patience::None) == block
        });
    }
    let missed = usize::try_from(sound.missed()).unwrap();
    assert!(missed < frames.len() / 2, "{missed} came too late");
}

/// A disk that doesn't answer before somebody lets it.
struct Stuck(Cursor<Vec<u8>>, Arc<Mutex<()>>);

impl Read for Stuck {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let _open = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        self.0.read(into)
    }
}

impl Seek for Stuck {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

#[test]
fn nobody_waits_long_for_a_disk_that_does_not_answer() {
    let pages = Pages::new(MB);
    pages.start();
    let frames = numbered(20 * PAGE);
    let file = write(RATE, &frames);
    let (length, gate) = (file.len() as u64, Arc::new(Mutex::new(())));
    let disk = Stuck(Cursor::new(file), Arc::clone(&gate));
    let sound = Sound::long(Box::new(disk), length, RATE, &pages).unwrap();
    let closed = gate.lock().unwrap();
    let begun = Instant::now();
    for page in 10..20 {
        assert_eq!(some(&sound, page * PAGE, 5, Patience::Brief), [[0.0; 2]; 5]);
    }
    let took = begun.elapsed();
    assert!(took >= Duration::from_millis(20), "it has tried: {took:?}");
    assert!(
        took < Duration::from_millis(200),
        "ten would take 250 ms: {took:?}"
    );
    // What is heard never waits.
    let begun = Instant::now();
    let heard = some(&sound, 15 * PAGE, 5, Patience::None);
    assert!(begun.elapsed() < Duration::from_millis(20));
    assert_eq!(heard, [[0.0; 2]; 5]);
    assert_eq!(sound.missed(), 5);

    drop(closed);
    // A timeout doesn't cancel the requests. Look without asking again.
    until("the ten pages arrive", || {
        (10..20).all(|page| {
            let at = page * PAGE;
            some(&sound, at, 5, Patience::Glance) == frames[at..][..5]
        })
    });
    let there = some(&sound, 10 * PAGE, 5, Patience::Brief);
    assert_eq!(there, frames[10 * PAGE..][..5]);
    assert_eq!(
        some(&sound, 18 * PAGE, 5, Patience::Brief),
        frames[18 * PAGE..][..5]
    );

    // The reader is running now. It must fetch a page that is still missing
    // within one brief wait, without charging thread startup to that wait.
    assert_eq!(some(&sound, 7, 5, Patience::Glance), [[0.0; 2]; 5]);
    assert_eq!(some(&sound, 7, 5, Patience::Brief), frames[7..12]);
}
