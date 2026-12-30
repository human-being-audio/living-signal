use std::{
    error::Error,
    fmt, io,
    io::{Read, Write},
    path::Path,
    process::Child,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use timing::Latency;

use crate::{About, Found, Link, Order, Reading, Report, receive, send};

/// How long a plugin gets to put its things away before its process is ended.
const GOODBYE: Duration = Duration::from_secs(2);

/// What went wrong with a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Its process ended.
    Gone,
    /// It took too long.
    Hangs,
    /// It said no, or its process couldn't be started.
    Refused(String),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("it crashed"),
            Self::Hangs => f.write_str("it stopped responding"),
            Self::Refused(why) => f.write_str(why),
        }
    }
}

impl Error for Trouble {}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        Self::Refused(error.to_string())
    }
}

/// The process that a plugin runs in, and the line to it.
#[derive(Debug)]
struct Worker {
    process: Option<Child>,
    tell: Box<dyn Tell>,
    reports: Receiver<(Report, Vec<u8>)>,
    /// What it said without being asked.
    news: Vec<Report>,
    /// Answers that came too late are still to come. Nobody wants them now.
    owes: u32,
    /// It stopped listening halfway through something, so that it would take the rest
    /// of that for what comes next.
    is_deaf: bool,
}

trait Tell: Write + Send + fmt::Debug {
    /// Wait no longer than this for the other side to listen.
    fn hurry(&self, longest: Duration);
}

#[cfg(unix)]
impl Tell for std::os::unix::net::UnixStream {
    fn hurry(&self, longest: Duration) {
        // No time at all would mean for ever.
        let longest = longest.max(Duration::from_millis(1));
        let _as_before = self.set_write_timeout(Some(longest));
    }
}

/// A process, and both ends of the line to it.
type Started = (Child, Box<dyn Tell>, Box<dyn Read + Send>);

/// Start a program with a line to it as its input.
#[cfg(unix)]
fn start(program: &Path) -> io::Result<Started> {
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        process::{Command, Stdio},
    };
    let (ours, theirs) = UnixStream::pair()?;
    let process = Command::new(program)
        .stdin(Stdio::from(OwnedFd::from(theirs)))
        // Plugins print whatever they like.
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok((process, Box::new(ours.try_clone()?), Box::new(ours)))
}

#[cfg(not(unix))]
fn start(_: &Path) -> io::Result<Started> {
    use crate::system::NOT_YET;
    Err(io::Error::new(io::ErrorKind::Unsupported, NOT_YET))
}

impl Worker {
    fn new(program: &Path) -> io::Result<Self> {
        let (process, tell, mut from) = start(program)?;
        let (report, reports) = channel();
        thread::spawn(move || {
            // It ends when the process does, or when nobody wants to know.
            while let Ok(said) = receive(&mut from) {
                if report.send(said).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            process: Some(process),
            tell,
            reports,
            news: vec![],
            owes: 0,
            is_deaf: false,
        })
    }

    /// Tell it something, and wait for what comes of it.
    fn ask(
        &mut self,
        order: &Order,
        bytes: &[u8],
        longest: Duration,
    ) -> Result<(Report, Vec<u8>), Trouble> {
        if self.is_deaf {
            return Err(Trouble::Hangs);
        }
        let until = Instant::now() + longest;
        self.tell.hurry(longest);
        send(&mut self.tell, order, bytes).map_err(|error| match error.kind() {
            io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset => Trouble::Gone,
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
                self.is_deaf = true;
                Trouble::Hangs
            }
            _ => Trouble::from(error),
        })?;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.reports.recv_timeout(left) {
                Ok((news, _)) if news.is_news() => self.news.push(news),
                Ok((Report::Stopped { why }, _)) => {
                    self.is_deaf = true;
                    return Err(Trouble::Refused(why));
                }
                Ok(_) if self.owes > 0 => self.owes -= 1,
                Ok((Report::Failed { why }, _)) => return Err(Trouble::Refused(why)),
                Ok((report, _)) if !answers(order, &report) => {
                    return Err(Trouble::Refused("it answered something else".into()));
                }
                Ok(said) => return Ok(said),
                Err(RecvTimeoutError::Timeout) => {
                    self.owes += 1;
                    return Err(Trouble::Hangs);
                }
                Err(RecvTimeoutError::Disconnected) => return Err(Trouble::Gone),
            }
        }
    }
}

/// A delayed answer to a different request must never stand in for a saved state.
fn answers(order: &Order, report: &Report) -> bool {
    matches!(
        (order, report),
        (Order::Scan { .. }, Report::Found(_))
            | (Order::Load { .. }, Report::Ready(_))
            | (Order::Save, Report::Saved)
            | (Order::Restore, Report::Restored)
            | (Order::Show { .. }, Report::Shown)
            | (Order::Read(_), Report::Read(_))
            | (Order::Understand(..), Report::Understood(_))
    )
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.tell.hurry(Duration::ZERO);
        let _gone = send(&mut self.tell, &Order::Quit, &[]);
        let Some(mut process) = self.process.take() else {
            return;
        };
        // Whoever let go of it has better things to do than wait.
        thread::spawn(move || {
            let until = Instant::now() + GOODBYE;
            while Instant::now() < until {
                if !matches!(process.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _gone = process.kill();
            let _gone = process.wait();
        });
    }
}

/// The plugins in a file. A process of its own opens it, because even that can
/// go wrong.
///
/// # Errors
/// It crashed, hung or is no plugin.
pub fn scan(worker: &Path, path: &Path, longest: Duration) -> Result<Vec<Found>, Trouble> {
    let mut worker = Worker::new(worker)?;
    let path = path.to_owned();
    match worker.ask(&Order::Scan { path }, &[], longest)? {
        (Report::Found(found), _) => Ok(found),
        _ => Err(Trouble::Refused("it answered something else".into())),
    }
}

/// How a plugin is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted<'a> {
    /// The file that it is in, and which of the plugins in there it is.
    pub path: &'a Path,
    pub id: &'a str,
    /// Frames in a second.
    pub rate: u32,
    /// What it remembered of itself.
    pub state: Option<&'a [u8]>,
    /// Let it take its time, because nobody is listening.
    pub offline: bool,
}

/// A plugin that runs in a process of its own. Letting go of it ends that.
#[derive(Debug)]
pub struct Plugin {
    worker: Worker,
    link: Arc<Link>,
    about: About,
}

impl Plugin {
    /// Start one, which can take seconds.
    ///
    /// # Errors
    /// It crashed, hung or refused.
    pub fn start(worker: &Path, wanted: &Wanted<'_>, longest: Duration) -> Result<Self, Trouble> {
        Self::patched(worker, wanted, &crate::Patch::default(), longest)
    }

    /// Start one with the additional ports of the song.
    ///
    /// # Errors
    /// The request is invalid, the worker refused, or the reply
    /// would allow a connection the song never asked for.
    pub fn patched(
        worker: &Path,
        wanted: &Wanted<'_>,
        patch: &crate::Patch,
        longest: Duration,
    ) -> Result<Self, Trouble> {
        let positional = wanted.path.extension().is_some_and(|ext| ext == "vst3");
        let invalid = || Trouble::Refused("it cannot use those audio ports".into());
        if !patch.valid(positional) {
            return Err(invalid());
        }
        let mut link = Link::new()?;
        let mut worker = Worker::new(worker)?;
        let order = Order::Load {
            path: wanted.path.to_owned(),
            id: wanted.id.to_owned(),
            memory: link.name().unwrap_or_default().to_owned(),
            rate: wanted.rate,
            offline: wanted.offline,
            patch: patch.clone(),
        };
        let state = wanted.state.unwrap_or_default();
        let (Report::Ready(about), _) = worker.ask(&order, state, longest)? else {
            return Err(Trouble::Refused("it answered something else".into()));
        };
        link.connect(about.panel.checked(patch, positional).ok_or_else(invalid)?);
        link.settle(Latency::new(about.latency));
        Ok(Self {
            worker,
            link: Arc::new(link),
            about: *about,
        })
    }

    #[must_use]
    pub const fn about(&self) -> &About {
        &self.about
    }

    /// The way for its sound.
    #[must_use]
    pub fn link(&self) -> Arc<Link> {
        Arc::clone(&self.link)
    }

    /// A timed out restore can still be in progress. Only its reply
    /// or a later answer on the same line lets the plugin play again.
    fn resume(&self) {
        if self.worker.owes == 0 && !self.worker.is_deaf {
            self.link.resume();
        }
    }

    fn ask(
        &mut self,
        order: &Order,
        bytes: &[u8],
        longest: Duration,
    ) -> Result<(Report, Vec<u8>), Trouble> {
        let reply = self.worker.ask(order, bytes, longest);
        if self.worker.is_deaf || matches!(reply, Err(Trouble::Gone)) {
            self.link.give_up();
        } else {
            self.resume();
        }
        reply
    }

    /// Everything that it wants to remember.
    ///
    /// # Errors
    /// It crashed, hung or refused.
    pub fn save(&mut self, longest: Duration) -> Result<Vec<u8>, Trouble> {
        self.ask(&Order::Save, &[], longest).map(|(_, state)| state)
    }

    /// Go back to what it remembered.
    ///
    /// # Errors
    /// It crashed, hung, refused or has yet to finish a block.
    pub fn restore(&mut self, state: &[u8], longest: Duration) -> Result<(), Trouble> {
        if self.worker.owes != 0 {
            self.collect_replies()?;
        }
        if self.worker.owes != 0 || self.worker.is_deaf {
            return Err(Trouble::Hangs);
        }
        if !self.link.pause() {
            return Err(Trouble::Refused("it is still playing a block".into()));
        }
        self.ask(&Order::Restore, state, longest).map(|_| ())
    }

    /// Have it read some settings out: where each is now, or what a value would be.
    /// Returns as many, with `None` for one that it doesn't have.
    ///
    /// # Errors
    /// It crashed, hung or refused.
    pub fn read(
        &mut self,
        settings: &[(u32, Option<f64>)],
        longest: Duration,
    ) -> Result<Vec<Option<Reading>>, Trouble> {
        let order = Order::Read(settings.to_vec());
        match self.ask(&order, &[], longest)? {
            (Report::Read(mut said), _) => {
                said.resize(settings.len(), None);
                // On the way there these mean that nobody has said a value.
                let is_real = |value: Option<f64>| value.is_none_or(f64::is_finite);
                for (said, &(_, value)) in said.iter_mut().zip(settings) {
                    said.take_if(|_| !is_real(value));
                }
                Ok(said)
            }
            _ => Err(Trouble::Refused("it answered something else".into())),
        }
    }

    /// Which value of a setting somebody means who has typed this, such as `2.3 kHz`.
    ///
    /// # Errors
    /// It crashed, hung or refused.
    pub fn understand(
        &mut self,
        setting: u32,
        typed: &str,
        longest: Duration,
    ) -> Result<Option<f64>, Trouble> {
        let order = Order::Understand(setting, typed.to_owned());
        match self.ask(&order, &[], longest)? {
            (Report::Understood(value), _) => Ok(value.filter(|value| value.is_finite())),
            _ => Err(Trouble::Refused("it answered something else".into())),
        }
    }

    /// Show what it draws, in a window of this name.
    ///
    /// # Errors
    /// It crashed, hung or refused.
    pub fn show(&mut self, title: &str, longest: Duration) -> Result<(), Trouble> {
        let title = title.to_owned();
        let order = Order::Show { title };
        self.ask(&order, &[], longest).map(|_| ())
    }

    fn collect_replies(&mut self) -> Result<(), Trouble> {
        use std::sync::mpsc::TryRecvError::{Disconnected, Empty};
        loop {
            match self.worker.reports.try_recv() {
                Ok((said, _)) if said.is_news() => self.worker.news.push(said),
                Ok((Report::Stopped { why }, _)) => {
                    self.worker.is_deaf = true;
                    self.link.give_up();
                    return Err(Trouble::Refused(why));
                }
                // A late answer still belongs to a request that timed out. Otherwise
                // a failure here is the worker saying why it is stopping.
                Ok((Report::Failed { why }, _)) if self.worker.owes == 0 => {
                    return Err(Trouble::Refused(why));
                }
                Ok(_) => self.worker.owes = self.worker.owes.saturating_sub(1),
                Err(Empty) => break,
                Err(Disconnected) => {
                    self.link.give_up();
                    return Err(Trouble::Gone);
                }
            }
        }
        self.resume();
        Ok(())
    }

    /// What it has said without being asked since the last time.
    ///
    /// # Errors
    /// Its process ended, possibly with a reason.
    pub fn news(&mut self) -> Result<Vec<Report>, Trouble> {
        self.collect_replies()?;
        for said in &self.worker.news {
            match said {
                Report::Latency(frames) => self.link.delay(Latency::new(*frames)),
                Report::Settings(settings) => self.about.settings.clone_from(settings),
                _ => {}
            }
        }
        Ok(std::mem::take(&mut self.worker.news))
    }

    /// What to report after the audio deadline, on the thread watching
    /// this worker. Do not wait for the reader to notice the exit.
    pub fn stall_cause(&mut self) -> Trouble {
        let status = self.worker.process.as_mut().map(Child::try_wait);
        let cause = if matches!(status, Some(Ok(Some(_)))) {
            self.link.give_up();
            Trouble::Gone
        } else {
            Trouble::Hangs
        };
        // A last refusal can reach us before the operating system sees the exit.
        self.collect_replies().err().unwrap_or(cause)
    }

    /// The number of its process.
    #[must_use]
    pub fn process(&self) -> Option<u32> {
        self.worker.process.as_ref().map(Child::id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Tell for Vec<u8> {
        fn hurry(&self, _: Duration) {}
    }

    #[cfg(not(unix))]
    #[test]
    fn a_system_that_can_not_run_plugins_yet_says_so() {
        let (nobody, longest) = (Path::new("plugin-worker"), Duration::from_secs(1));
        let refused = Trouble::Refused("plugins can't be used on this system yet".into());
        let path = Path::new("Exact.clap");
        assert_eq!(scan(nobody, path, longest).unwrap_err(), refused);
        let wanted = Wanted {
            path,
            id: "test.exact",
            rate: 48_000,
            state: None,
            offline: false,
        };
        let started = Plugin::start(nobody, &wanted, longest);
        assert_eq!(started.unwrap_err(), refused);
    }

    #[cfg(unix)]
    fn fake(owes: u32) -> (std::sync::mpsc::Sender<(Report, Vec<u8>)>, Plugin) {
        let (tell, reports) = channel();
        let plugin = Plugin {
            worker: Worker {
                process: None,
                tell: Box::new(Vec::<u8>::new()),
                reports,
                news: vec![],
                owes,
                is_deaf: false,
            },
            link: Arc::new(Link::new().unwrap()),
            about: About {
                panel: crate::Panel::default(),
                found: Found {
                    id: String::new(),
                    name: String::new(),
                    vendor: String::new(),
                    version: String::new(),
                    is_instrument: false,
                },
                latency: 0,
                has_editor: false,
                settings: vec![],
            },
        };
        (tell, plugin)
    }

    #[cfg(unix)]
    #[test]
    fn a_restore_cannot_drop_notes_even_when_its_answer_is_late() {
        use engine::{Piece, Remote, Told, What};
        let (tell, mut plugin) = fake(0);
        let link = plugin.link();
        let notes = [Told {
            at: 63,
            what: What::off(60),
        }];
        let send = || link.ask(&Piece::default(), &[[0.0; 2]; 64], &notes);
        assert_eq!(plugin.restore(&[1], Duration::ZERO), Err(Trouble::Hangs));
        // Nothing can take the release until the processor returns.
        assert_eq!(send(), None);
        tell.send((Report::Changed, vec![])).unwrap();
        assert_eq!(plugin.news(), Ok(vec![Report::Changed]));
        assert_eq!(send(), None);
        tell.send((Report::Restored, vec![])).unwrap();
        assert_eq!(plugin.news(), Ok(vec![]));
        assert_eq!(send(), Some(0));
        // An accepted release now belongs to the processor.
        assert_eq!(
            plugin.restore(&[2], Duration::ZERO),
            Err(Trouble::Refused("it is still playing a block".into()))
        );
        assert_eq!(send(), Some(1));
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_report_supersedes_an_overdue_reply() {
        use engine::{Piece, Remote};
        for collect in [false, true] {
            let (tell, mut plugin) = fake(1);
            let link = plugin.link();
            tell.send((
                Report::Stopped {
                    why: "ports changed".into(),
                },
                vec![],
            ))
            .unwrap();
            let error = if collect {
                plugin.news().unwrap_err()
            } else {
                plugin.save(Duration::from_secs(1)).unwrap_err()
            };
            assert_eq!(error, Trouble::Refused("ports changed".into()));
            assert_eq!(link.ask(&Piece::default(), &[[0.0; 2]; 64], &[]), None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_late_restore_reply_can_be_collected_by_the_next_request() {
        use engine::{Piece, Remote};
        for another_restore in [false, true] {
            let (tell, mut plugin) = fake(0);
            let link = plugin.link();
            assert_eq!(plugin.restore(&[1], Duration::ZERO), Err(Trouble::Hangs));
            tell.send((Report::Changed, vec![])).unwrap();
            tell.send((Report::Restored, vec![])).unwrap();
            if another_restore {
                // A fresh Restore can time out too. Its own reply, and
                // only that reply, makes room for a new block.
                assert_eq!(plugin.restore(&[2], Duration::ZERO), Err(Trouble::Hangs));
                assert_eq!(plugin.worker.owes, 1);
                assert_eq!(plugin.news(), Ok(vec![Report::Changed]));
                assert_eq!(link.ask(&Piece::default(), &[[0.0; 2]; 64], &[]), None);
                tell.send((
                    Report::Failed {
                        why: "wrong settings".into(),
                    },
                    vec![],
                ))
                .unwrap();
                assert_eq!(plugin.news(), Ok(vec![]));
            } else {
                tell.send((Report::Saved, vec![1])).unwrap();
                assert_eq!(plugin.save(Duration::ZERO), Ok(vec![1]));
                assert_eq!(plugin.news(), Ok(vec![Report::Changed]));
            }
            assert_eq!(link.ask(&Piece::default(), &[[0.0; 2]; 64], &[]), Some(0));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_report_can_arrive_before_an_exit_is_visible() {
        let (reader, mut plugin) = fake(0);
        assert_eq!(plugin.stall_cause(), Trouble::Hangs);
        let why = "audio refused".to_owned();
        reader
            .send((Report::Stopped { why: why.clone() }, vec![]))
            .unwrap();
        assert_eq!(plugin.stall_cause(), Trouble::Refused(why));
    }

    #[cfg(unix)]
    #[test]
    fn an_open_channel_cannot_hide_an_exit_at_the_audio_deadline() {
        use std::process::{Command, Stdio};

        // The reader is still there, but the process has already left.
        for has_reason in [false, true] {
            let (reader, mut plugin) = fake(0);
            let mut child = Command::new(std::env::current_exe().unwrap())
                .arg("--list")
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            assert!(child.wait().unwrap().success());
            plugin.worker.process = Some(child);
            assert_eq!(plugin.news().unwrap(), []);
            let expected = if has_reason {
                let why = "settings changed".to_owned();
                reader
                    .send((Report::Stopped { why: why.clone() }, vec![]))
                    .unwrap();
                Trouble::Refused(why)
            } else {
                Trouble::Gone
            };
            assert_eq!(plugin.stall_cause(), expected);
            drop(reader);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_worker_that_stops_can_say_why() {
        let (tell, mut plugin) = fake(1);
        let failed = |why: &str| (Report::Failed { why: why.into() }, vec![]);
        // A late refusal belongs to the command that timed out.
        tell.send((Report::Changed, vec![])).unwrap();
        tell.send(failed("it has no window")).unwrap();
        assert_eq!(plugin.news(), Ok(vec![Report::Changed]));

        // The worker sends a last report before it closes the line.
        tell.send(failed("its setting numbers changed")).unwrap();
        drop(tell);
        let why = Trouble::Refused("its setting numbers changed".into());
        assert_eq!(plugin.news(), Err(why));
    }

    #[test]
    fn the_reply_must_belong_to_the_request() {
        let (tell, reports) = channel();
        let mut worker = Worker {
            process: None,
            tell: Box::new(Vec::<u8>::new()),
            reports,
            news: vec![],
            owes: 0,
            is_deaf: false,
        };
        for (order, reply) in [
            (Order::Save, Report::Restored),
            (Order::Restore, Report::Shown),
            (
                Order::Show {
                    title: String::new(),
                },
                Report::Saved,
            ),
        ] {
            tell.send((reply, vec![])).unwrap();
            let result = worker.ask(&order, &[], Duration::ZERO);
            assert!(matches!(result, Err(Trouble::Refused(_))));
        }
        tell.send((Report::Changed, vec![])).unwrap();
        tell.send((Report::Saved, vec![42])).unwrap();
        let saved = worker.ask(&Order::Save, &[], Duration::ZERO);
        assert_eq!(saved, Ok((Report::Saved, vec![42])));
        assert_eq!(worker.news, [Report::Changed]);
    }
}
