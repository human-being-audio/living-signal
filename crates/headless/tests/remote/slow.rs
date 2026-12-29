//! Several devices that work somewhere else and are too slow, all in the same buffer.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use engine::{Piece, Told};
use headless::{Frame, Outside, Player, Remote, Session, Setup, build_with};
use project::{Device, Project, Settings, Track};
use timing::Latency;

use crate::{RATE, effect};

/// Is never done, and remembers how long somebody would have waited for that.
#[derive(Debug, Default)]
struct Slow {
    waited: Waited,
}

impl Remote for Slow {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, _: &Piece, _: &[Frame], _: &[Told]) -> Option<u32> {
        Some(0)
    }

    fn answer(&self, _: u32, _: &mut [Frame], patience: Duration) -> bool {
        self.waited.lock().expect("nobody panics").push(patience);
        // By the clock, because in some places a sleep is over too soon. A render waits for as
        // long as it takes, which is too long for a test.
        let (began, longest) = (Instant::now(), Duration::from_millis(20));
        while began.elapsed() < patience.min(longest) {
            std::hint::spin_loop();
        }
        false
    }

    fn rests(&self) -> bool {
        false
    }
}

/// How long somebody would have waited, each time.
type Waited = Arc<Mutex<Vec<Duration>>>;

/// Each on a track of its own.
fn slow_ones(count: usize) -> (Project, Waited, Vec<Arc<Outside>>) {
    let waited = Waited::default();
    let outside = (0..count).map(|_| {
        let waited = Arc::clone(&waited);
        Arc::new(Outside::new(Arc::new(Slow { waited }), 1 << 16))
    });
    let track = |_| Track {
        devices: vec![Device::new("bass", Settings::new()), effect(1)],
        ..Track::default()
    };
    let project = Project {
        tracks: (0..count).map(track).collect(),
        ..Project::default()
    };
    (project, Arc::clone(&waited), outside.collect())
}

/// If each of them got its own share, two would take all the time there is.
#[test]
fn however_many_are_slow_a_buffer_still_gets_done() {
    let (project, waited, outside) = slow_ones(5);
    let find = |track: usize, _: usize| outside.get(track).map(Arc::clone);
    let rig = build_with(&project, RATE, &find)
        .expect("it can be built")
        .rig;
    let song = project.song(RATE).expect("it can be played");
    let setup = Setup {
        ahead: RATE / 20,
        ..Setup::default()
    };
    let (mut player, mut stage) = Player::live(song, rig, setup).expect("it fits");
    player.keep_up().expect("nothing goes wrong");
    // This many frames last 5.33 ms.
    let mut out = [[0.0; 2]; 256];
    for buffer in 0..3 {
        stage.play(&mut out);
        let waited = std::mem::take(&mut *waited.lock().unwrap());
        assert_eq!(waited.len(), 5, "all of them were asked");
        let half = Duration::from_micros(2_667);
        assert!(waited.iter().all(|&waited| waited <= half), "{waited:?}");
        let together: Duration = waited.iter().sum();
        assert!(
            together <= Duration::from_micros(4_001),
            "{buffer}: {waited:?}"
        );
    }
}

#[test]
fn a_render_waits_for_each_of_them_as_long_as_it_takes() {
    let (project, waited, outside) = slow_ones(1);
    let find = |track: usize, _: usize| outside.get(track).map(Arc::clone);
    let rig = build_with(&project, RATE, &find)
        .expect("it can be built")
        .rig;
    let song = project.song(RATE).expect("it can be played");
    let mut session = Session::new(song, rig, Setup::default()).expect("it fits");
    session.render(256).unwrap_err();
    assert_eq!(*waited.lock().unwrap(), [Duration::from_secs(60)]);
}
