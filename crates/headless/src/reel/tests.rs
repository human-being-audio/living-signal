use super::*;
use model::SoundWindow;

const SHORT: SoundWindow = SoundWindow {
    gain: model::ClipGain::UNITY,
    map_rate: None,
    original: None,
    first: 1,
    end: 9,
    reverse: true,
    fade_in: 3,
    fade_out: 5,
};

fn play(reel: &mut Reel, index: u64, at: i64, begins: bool) {
    reel.hear(Payload::Sound {
        sound: index,
        at,
        begins,
    });
}

fn bits(frames: &[Frame]) -> Vec<[u32; 2]> {
    frames.iter().map(|frame| frame.map(f32::to_bits)).collect()
}

#[test]
fn each_window_keeps_its_attack_and_even_negative_zero_at_unity() {
    let mut frames = vec![[99.0; 2]];
    for n in 1..=8_u8 {
        frames.push([f32::from(n), -0.0]);
    }
    frames.push([99.0; 2]);
    let file = Sound::new(48_000, frames);
    let (mut reel, _) = Reel::new(&[(9, Some(SHORT))], &|_| Some(file.clone())).unwrap();
    play(&mut reel, 0, 0, true);
    let mut heard = [[0.0; 2]; 10];
    reel.play(&mut heard[..3]);
    reel.play(&mut heard[3..]);
    let mut expected = [0.0, 3.5, 6.0, 5.0, 3.0, 1.5, 0.5, 0.0, 0.0, 0.0].map(|n| [n, -0.0]);
    expected[8..].fill([0.0; 2]);
    assert_eq!(bits(&heard), bits(&expected));
}

#[test]
fn a_tail_never_plays_a_frame_beyond_the_end_of_the_selection() {
    for reverse in [true, false] {
        let mut frames = vec![[1.0; 2]; 10];
        frames[0] = [99.0; 2];
        frames[9] = [99.0; 2];
        let file = Sound::new(48_000, frames);
        let window = SoundWindow {
            reverse,
            fade_in: 0,
            fade_out: 0,
            ..SHORT
        };
        let (mut reel, _) = Reel::new(&[(9, Some(window))], &|_| Some(file.clone())).unwrap();
        play(&mut reel, 0, 0, true);
        let mut heard = [[0.0; 2]; 96];
        reel.play(&mut heard[..7]);
        reel.hear(Payload::Silence);
        reel.play(&mut heard[7..]);
        let mut expected = [[0.0; 2]; 96];
        expected[..7].fill([1.0; 2]);
        expected[7] = [63.0 / 64.0; 2];
        assert_eq!(bits(&heard), bits(&expected));
    }
}

#[test]
fn a_tail_finishes_as_soon_as_it_reaches_the_boundary() {
    let file = Sound::new(48_000, vec![[1.0, -0.0]; 128]);
    let first = SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: None,
        first: 0,
        end: 2,
        reverse: false,
        fade_in: 0,
        fade_out: 0,
    };
    let (mut reel, _) = Reel::new(&[(9, None), (9, Some(first))], &|_| Some(file.clone())).unwrap();
    let mut heard = [[0.0; 2]; 4];
    play(&mut reel, 1, 0, true);
    reel.play(&mut heard[..1]);
    play(&mut reel, 0, 4, true);
    reel.play(&mut heard[1..]);
    // Only one remaining frame may be mixed into the next sound.
    assert_eq!(bits(&heard[2..]), bits(&[[1.0, -0.0]; 2]));
}

#[test]
fn missing_files_keep_their_place_and_unprepared_edits_are_silent() {
    let keys: Arc<[_]> = [(4, None), (9, None), (9, Some(SHORT))].into();
    let info = ReelInfo {
        node: NodeId::new(0),
        track: 1,
        table: Table {
            keys,
            pairs: Arc::default(),
        },
        grooves: Arc::default(),
        waits: Waits::default(),
    };
    let file = Sound::new(48_000, vec![[0.25; 2]; 10]);
    let (mut reel, with_one) =
        Reel::new(&info.table.keys, &|id| (id == 9).then(|| file.clone())).unwrap();
    let (_, both) = Reel::new(&info.table.keys, &|_| Some(file.clone())).unwrap();
    let (_, changed) = Reel::new(&[(4, None), (9, None)], &|_| Some(file.clone())).unwrap();
    assert_ne!(with_one, both);
    assert_ne!(both, changed);
    let mut heard = [[0.0; 2]; 3];
    for (at, sound) in [4, 9].into_iter().enumerate() {
        reel.hear(info.payload(Cue::Sound {
            sound,
            at: 0,
            begins: true,
        }));
        reel.play(&mut heard[at..=at]);
    }
    assert_eq!(bits(&heard[..2]), bits(&[[0.0; 2], [0.25; 2]]));
    let changed = SoundWindow {
        reverse: false,
        ..SHORT
    };
    let unknown = info.payload(Cue::Window {
        sound: 9,
        window: changed,
        at: 0,
        begins: true,
    });
    assert!(matches!(unknown, Payload::Silence));
    let known = info.payload(Cue::Window {
        sound: 9,
        window: SHORT,
        at: 55,
        begins: false,
    });
    assert!(matches!(
        known,
        Payload::Sound {
            sound: 2,
            at: 55,
            begins: false
        }
    ));
}

mod speed;
