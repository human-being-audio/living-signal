//! What it costs the audio thread to have plugins in processes of their own.
//!
//! The host's side runs in the real callback of the real sound card. Each
//! pretend plugin is a process that halves what it hears, and can also be made
//! to work for a while, hang or die. macOS only.

use std::{
    env,
    error::Error,
    fs::File,
    os::fd::AsRawFd,
    path::Path,
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::*},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const LONGEST: usize = 1_024;

/// Memory that both processes see.
#[repr(C)]
struct Shared {
    /// Counts what was asked for, and what was answered.
    asked: AtomicU32,
    answered: AtomicU32,
    frames: AtomicU32,
    work_micros: AtomicU32,
    spin_micros: AtomicU32,
    hang: AtomicU32,
    quit: AtomicU32,
    heard: [AtomicU32; LONGEST],
    said: [AtomicU32; LONGEST],
}

unsafe extern "C" {
    fn os_sync_wait_on_address_with_timeout(
        address: *const AtomicU32,
        value: u64,
        size: usize,
        flags: u32,
        clock: u32,
        nanos: u64,
    ) -> i32;
    fn os_sync_wake_by_address_any(address: *const AtomicU32, size: usize, flags: u32) -> i32;
    fn mach_thread_self() -> u32;
    fn thread_policy_set(thread: u32, flavor: u32, policy: *const u32, count: u32) -> i32;
    fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
}

const SHARED: u32 = 1;
const MACH_ABSOLUTE_TIME: u32 = 32;

/// Wait until `word` is no longer `old`. `false` if that took too long.
fn wait(word: &AtomicU32, old: u32, spin: Duration, limit: Duration) -> bool {
    let began = Instant::now();
    while began.elapsed() < spin {
        if word.load(Acquire) != old {
            return true;
        }
        std::hint::spin_loop();
    }
    loop {
        if word.load(Acquire) != old {
            return true;
        }
        let Some(left) = limit.checked_sub(began.elapsed()).filter(|left| !left.is_zero()) else {
            return false;
        };
        // SAFETY: the address is a live, aligned 4-byte word.
        unsafe {
            os_sync_wait_on_address_with_timeout(
                word,
                old.into(),
                4,
                SHARED,
                MACH_ABSOLUTE_TIME,
                left.as_nanos() as u64,
            );
        }
    }
}

fn wake(word: &AtomicU32) {
    // SAFETY: as above.
    unsafe { os_sync_wake_by_address_any(word, 4, SHARED) };
}

fn map(path: &Path) -> Result<&'static Shared, Box<dyn Error>> {
    let file = File::options().read(true).write(true).open(path)?;
    file.set_len(size_of::<Shared>() as u64)?;
    let flags = libc::PROT_READ | libc::PROT_WRITE;
    // SAFETY: a fresh mapping of a file that is long enough. Every field may be
    // any bits, and is atomic.
    let memory = unsafe {
        let size = size_of::<Shared>();
        libc::mmap(std::ptr::null_mut(), size, flags, libc::MAP_SHARED, file.as_raw_fd(), 0)
    };
    if memory == libc::MAP_FAILED {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: it stays mapped until the process ends.
    Ok(unsafe { &*memory.cast::<Shared>() })
}

/// Ask for the scheduling that audio threads get.
fn hurry(period: Duration) {
    let mut base = [0_u32; 2];
    // SAFETY: plain calls on our own thread, with a policy of four words.
    let failed = unsafe {
        mach_timebase_info(&mut base);
        let ticks = |time: Duration| {
            (time.as_nanos() * u128::from(base[1]) / u128::from(base[0])) as u32
        };
        let policy = [ticks(period), ticks(period / 4), ticks(period / 2), 1];
        thread_policy_set(mach_thread_self(), 2, policy.as_ptr(), 4)
    };
    assert_eq!(failed, 0, "no realtime scheduling");
}

fn work(time: Duration) {
    let began = Instant::now();
    while began.elapsed() < time {
        std::hint::spin_loop();
    }
}

fn plugin(path: &Path) -> Result<(), Box<dyn Error>> {
    let shared = map(path)?;
    hurry(Duration::from_micros(5_333));
    let mut seen = 0;
    let micros = |word: &AtomicU32| Duration::from_micros(word.load(Relaxed).into());
    while shared.quit.load(Relaxed) == 0 {
        // Nobody should outlive the host, however it ends.
        if !wait(&shared.asked, seen, micros(&shared.spin_micros), Duration::from_secs(2)) {
            break;
        }
        seen = shared.asked.load(Acquire);
        if shared.hang.load(Relaxed) != 0 {
            thread::sleep(Duration::from_secs(1));
        }
        work(micros(&shared.work_micros));
        for at in 0..shared.frames.load(Relaxed) as usize {
            let sample = f32::from_bits(shared.heard[at].load(Relaxed));
            shared.said[at].store((sample * 0.5).to_bits(), Relaxed);
        }
        shared.answered.store(seen, Release);
        wake(&shared.answered);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// No other process. The same work, one after the other.
    Inside,
    /// Each hears the one before, so nothing can overlap.
    Chain,
    /// They don't hear each other, so all can work at once.
    Side,
}

#[derive(Clone, Copy, PartialEq)]
enum Trouble {
    None,
    Kill,
    Hang,
}

struct Case {
    name: &'static str,
    plugins: usize,
    shape: Shape,
    work: u32,
    spin: u32,
    trouble: Trouble,
    /// How many ordinary threads keep the computer busy.
    busy: usize,
}

struct Link {
    shared: &'static Shared,
    gone: bool,
}

impl Link {
    fn ask(&self, sound: &[f32]) {
        for (word, sample) in self.shared.heard.iter().zip(sound) {
            word.store(sample.to_bits(), Relaxed);
        }
        self.shared.frames.store(sound.len() as u32, Relaxed);
        self.shared.asked.fetch_add(1, Release);
        wake(&self.shared.asked);
    }

    /// Take the answer. A plugin that is too late is not waited for again.
    fn answer(&mut self, sound: &mut [f32], spin: Duration, limit: Duration) {
        let asked = self.shared.asked.load(Relaxed);
        if !wait(&self.shared.answered, asked.wrapping_sub(1), spin, limit) {
            self.gone = true;
            sound.fill(0.0);
            return;
        }
        for (sample, word) in sound.iter_mut().zip(&self.shared.said) {
            *sample = f32::from_bits(word.load(Relaxed));
        }
    }
}

fn run(case: &Case, folder: &Path) -> Result<(), Box<dyn Error>> {
    let mut children: Vec<Child> = vec![];
    let mut links = vec![];
    if case.shape != Shape::Inside {
        for number in 0..case.plugins {
            let path = folder.join(format!("{number}.memory"));
            File::create(&path)?;
            let shared = map(&path)?;
            shared.work_micros.store(case.work, Relaxed);
            shared.spin_micros.store(case.spin, Relaxed);
            children.push(Command::new(env::current_exe()?).arg("plugin").arg(&path).spawn()?);
            links.push(Link { shared, gone: false });
        }
    }
    let all: Vec<_> = links.iter().map(|link| link.shared).collect();
    thread::sleep(Duration::from_millis(300));

    let idle = Arc::new(AtomicBool::new(false));
    let crowd: Vec<_> = (0..case.busy)
        .map(|_| {
            let idle = Arc::clone(&idle);
            thread::spawn(move || while !idle.load(Relaxed) {
                work(Duration::from_micros(200));
            })
        })
        .collect();

    let (tell, told) = mpsc::sync_channel::<(u32, bool)>(1 << 14);
    let (spin, limit) = (Duration::from_micros(case.spin.into()), Duration::from_millis(2));
    let (shape, plugins, busy_for) = (case.shape, case.plugins, Duration::from_micros(case.work.into()));
    let mut count = 0_u32;
    let output = host::Output::chosen()?;
    let playing = output.play(move |out| {
        count += 1;
        let sent = count as f32 / 1_048_576.0;
        let frames = out.len().min(LONGEST);
        let mut sound = [0.0_f32; LONGEST];
        let sound = &mut sound[..frames];
        sound.fill(sent);
        let began = Instant::now();
        let mut right = true;
        match shape {
            Shape::Inside => (0..plugins).for_each(|_| work(busy_for)),
            Shape::Chain => {
                let mut expected = sent;
                for link in links.iter_mut().filter(|link| !link.gone) {
                    link.ask(sound);
                    link.answer(sound, spin, limit);
                    expected = if link.gone { 0.0 } else { expected * 0.5 };
                    right &= sound.iter().all(|&sample| sample == expected);
                }
            }
            Shape::Side => {
                for link in links.iter().filter(|link| !link.gone) {
                    link.ask(sound);
                }
                for link in links.iter_mut().filter(|link| !link.gone) {
                    let mut heard = [0.0; LONGEST];
                    let heard = &mut heard[..frames];
                    link.answer(heard, spin, limit.saturating_sub(began.elapsed()));
                    right &= link.gone || heard.iter().all(|&sample| sample == sent * 0.5);
                }
            }
        }
        let spent = began.elapsed().as_nanos() as u32;
        out.fill([0.0; 2]);
        let _full = tell.try_send((spent, right));
    })?;
    thread::sleep(Duration::from_millis(1_500));
    match case.trouble {
        Trouble::None => {}
        Trouble::Kill => children[0].kill()?,
        Trouble::Hang => all[0].hang.store(1, Relaxed),
    }
    thread::sleep(Duration::from_millis(1_500));
    let report = playing.report();
    drop(playing);
    idle.store(true, Relaxed);
    crowd.into_iter().for_each(|busy| busy.join().expect("it only works"));
    for shared in all {
        shared.quit.store(1, Relaxed);
        shared.asked.fetch_add(1, Release);
        wake(&shared.asked);
    }
    for mut child in children {
        child.wait()?;
    }
    let spent: Vec<_> = told.try_iter().collect();
    let wrong = spent.iter().filter(|(_, right)| !right).count();
    let mut spent: Vec<_> = spent.into_iter().map(|(spent, _)| spent).collect();
    spent.sort_unstable();
    let at = |share: f64| spent[((spent.len() - 1) as f64 * share) as usize] as f32 / 1_000.0;
    println!(
        "{:<44} {:>7.0} {:>7.0} {:>7.0} {:>7} {:>6}",
        case.name,
        at(0.5),
        at(0.99),
        at(1.0),
        report.missed + report.dropouts,
        wrong
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    if args.next().as_deref() == Some("plugin") {
        return plugin(Path::new(&args.next().ok_or("where is the memory?")?));
    }
    let folder = env::temp_dir().join(format!("plugin-isolation-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let case = |name, plugins, shape, work, spin| Case {
        name,
        plugins,
        shape,
        work,
        spin,
        trouble: Trouble::None,
        busy: 0,
    };
    use Shape::{Chain, Inside, Side};
    println!("{:<44} {:>7} {:>7} {:>7} {:>7} {:>6}", "microseconds per callback", "middle", "99%", "worst", "missed", "wrong");
    let cases = [
        case("1 process", 1, Chain, 0, 0),
        case("1 process, spinning 50 us first", 1, Chain, 0, 50),
        case("8 in a chain", 8, Chain, 0, 0),
        case("8 side by side", 8, Side, 0, 0),
        case("32 side by side", 32, Side, 0, 0),
        case("16 working 100 us, inside", 16, Inside, 100, 0),
        case("16 working 100 us, side by side", 16, Side, 100, 0),
        Case { busy: 12, ..case("8 in a chain, computer busy", 8, Chain, 0, 0) },
        Case { busy: 12, ..case("16 working, side by side, computer busy", 16, Side, 100, 0) },
        Case { trouble: Trouble::Kill, ..case("8 side by side, one killed", 8, Side, 0, 0) },
        Case { trouble: Trouble::Hang, ..case("8 side by side, one hangs", 8, Side, 0, 0) },
    ];
    for case in &cases {
        run(case, &folder)?;
    }
    std::fs::remove_dir_all(folder)?;
    Ok(())
}
