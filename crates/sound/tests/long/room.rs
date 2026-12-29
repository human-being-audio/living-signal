//! Who gets a place when there isn't one for everybody.

use std::{
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant},
};

use super::*;

/// Longer than a page counts as in use after somebody has asked for it.
const A_WHILE: Duration = Duration::from_millis(600);

fn room(places: usize) -> Pages {
    Pages::new(places * PAGE * size_of::<Frame>())
}

/// Which pages are in memory, without asking for any.
fn there(sound: &Sound, count: usize) -> Vec<usize> {
    let is_there = |page: &usize| {
        let before = sound.missed();
        some(sound, page * PAGE, 1, Patience::None);
        sound.missed() == before
    };
    (0..count).filter(is_there).collect()
}

#[test]
fn where_cuts_begin_stays_in_memory() {
    let pages = Pages::new(16 * PAGE * size_of::<Frame>());
    let frames = numbered(64 * PAGE);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    let begins = [
        (sound.clone(), 50 * PAGE + 7, false),
        (sound.clone(), 41 * PAGE + 7, true),
        // The end and the beginning have nothing after them.
        (sound.clone(), 64 * PAGE - 1, false),
        (sound.clone(), 0, true),
    ];
    pages.keep(begins);
    assert!(pages.work());
    let kept = [
        50 * PAGE + 7..52 * PAGE,
        40 * PAGE..41 * PAGE + 8,
        63 * PAGE..64 * PAGE,
        0..PAGE,
    ];
    let are_there = |when: &str| {
        for place in kept.clone() {
            assert!(sound.has(place.clone()), "{place:?} {when}");
        }
    };
    are_there("at first");
    // Somebody reads all of it several times over, long after anybody has asked for them.
    sleep(A_WHILE);
    for _ in 0..3 {
        for page in 0..64 {
            some(&sound, page * PAGE, 1, Patience::Endless);
        }
    }
    are_there("after all that");
    // All of them together get half of the room. Those from before can go after half a
    // second, because somebody could still be hearing them.
    pages.keep((10..40).map(|page| (sound.clone(), page * PAGE, false)));
    sleep(A_WHILE);
    pages.work();
    for page in 0..64 {
        some(&sound, page * PAGE, 1, Patience::Endless);
    }
    let there = |page: &usize| sound.has(page * PAGE..page * PAGE + 1);
    let there: Vec<_> = (0..64).filter(there).collect();
    assert_eq!(there[..8], [10, 11, 12, 13, 14, 15, 16, 17]);
    assert_eq!(there.len(), 16, "the rest is for whoever came last");
}

/// A song goes on for longer than any page counts as in use, and somebody looks at all of
/// the file meanwhile.
#[test]
fn a_look_takes_no_place_from_what_is_heard_or_from_a_beginning() {
    let pages = room(16);
    let frames = numbered(64 * PAGE);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    pages.keep([(sound.clone(), 50 * PAGE, false)]);
    pages.work();
    sleep(A_WHILE);
    // What is heard, and a second and a half after that.
    sound.want(20 * PAGE, false);
    pages.work();
    let needed: Vec<_> = (20..30).chain([50, 51]).collect();
    assert_eq!(there(&sound, 64), needed);
    for _ in 0..3 {
        // It goes on being heard, however slow this computer is.
        sound.want(20 * PAGE, false);
        assert!(!sound.has(0..64 * PAGE));
        pages.work();
        let there = there(&sound, 64);
        assert!(needed.iter().all(|page| there.contains(page)), "{there:?}");
        assert_eq!(there.len(), 16, "the rest is for whoever looks");
    }
    // The next to be heard don't wait until nobody looks any more.
    sound.want(24 * PAGE, false);
    pages.work();
    let there = there(&sound, 64);
    assert_eq!(there, (20..34).chain([50, 51]).collect::<Vec<_>>());
}

/// A file that notes which pages are read.
struct Noted(Cursor<Vec<u8>>, Arc<Mutex<Vec<usize>>>);

impl Read for Noted {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.0.read(into)
    }
}

impl Seek for Noted {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = self.0.seek(to)?;
        let frame = usize::try_from(at).map_err(io::Error::other)? / size_of::<Frame>();
        let mut read = self.1.lock().map_err(|_| io::ErrorKind::Other)?;
        read.push(frame / PAGE);
        Ok(at)
    }
}

#[test]
fn whatever_is_heard_now_comes_before_anything_that_has_time() {
    let read = Arc::<Mutex<Vec<usize>>>::default();
    let pages = room(100);
    let frames = numbered(100 * PAGE);
    let sounds = [(); 2].map(|()| {
        let file = write(RATE, &frames);
        let length = file.len() as u64;
        let file = Noted(Cursor::new(file), Arc::clone(&read));
        Sound::long(Box::new(file), length, RATE, &pages).unwrap()
    });
    read.lock().unwrap().clear();
    // Eight tracks play from two files, and all of them jump at once.
    for sound in &sounds {
        for from in [10, 30, 50, 70] {
            sound.want(from * PAGE, false);
        }
    }
    pages.work();
    let read = read.lock().unwrap();
    assert_eq!(read.len(), 2 * 4 * 10);
    let (mut now, later) = (read[..16].to_vec(), &read[16..]);
    now.sort_unstable();
    let due = [10, 11, 30, 31, 50, 51, 70, 71].map(|page| [page; 2]);
    assert_eq!(now, due.as_flattened());
    assert!(later.iter().all(|page| page % 10 > 1), "{later:?}");
}

#[test]
fn somebody_without_a_place_costs_nobody_else_theirs() {
    let pages = room(10);
    let frames = numbered(64 * PAGE);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    sound.want(20 * PAGE, false);
    pages.work();
    let started = Instant::now();
    // Longer than a page counts as in use without anybody asking for it.
    while started.elapsed() < 2 * A_WHILE {
        // This one has come second, and is looked for first.
        sound.want(0, false);
        sound.want(20 * PAGE, false);
        pages.work();
        assert_eq!(there(&sound, 64), (20..30).collect::<Vec<_>>());
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_beginning_that_had_to_go_comes_back() {
    let pages = room(10);
    let frames = numbered(64 * PAGE);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    pages.keep([(sound.clone(), 50 * PAGE, false)]);
    pages.work();
    sleep(A_WHILE);
    // All of the room is for what is heard, and that comes first.
    sound.want(20 * PAGE, false);
    pages.work();
    assert_eq!(there(&sound, 64), (20..30).collect::<Vec<_>>());
    assert!(!pages.work(), "nobody tries it again and again");
    sleep(A_WHILE);
    // Nobody asks for it.
    pages.work();
    let there = there(&sound, 64);
    assert!(there.contains(&50) && there.contains(&51), "{there:?}");
}

#[test]
fn a_page_without_a_place_is_not_read() {
    let (is_broken, reads) = (Arc::default(), Arc::default());
    let frames = numbered(64 * PAGE);
    let file = write(RATE, &frames);
    let length = file.len() as u64;
    let disk = Disk {
        file: Cursor::new(file),
        is_broken,
        reads: Arc::clone(&reads),
    };
    let pages = room(10);
    let sound = Sound::long(Box::new(disk), length, RATE, &pages).unwrap();
    sound.want(0, false);
    assert!(pages.work());
    let before = reads.load(Relaxed);
    assert!(before > 0);
    // All ten are in use. So it is no use to read others over and over.
    for page in 20..30 {
        sound.want(page * PAGE, false);
        assert!(!sound.has(40 * PAGE..50 * PAGE));
        assert!(!pages.work());
    }
    assert_eq!(reads.load(Relaxed), before);
    assert_eq!(there(&sound, 64), (0..10).collect::<Vec<_>>());
}

#[test]
fn what_is_only_looked_at_is_not_missed() {
    let pages = room(4);
    let frames = numbered(4 * PAGE);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    assert_eq!(some(&sound, 7, 5, Patience::Glance), [[0.0; 2]; 5]);
    assert_eq!(sound.missed(), 0);
    assert!(!sound.has(7..12));
    pages.work();
    assert_eq!(some(&sound, 7, 5, Patience::Glance), frames[7..12]);
}
