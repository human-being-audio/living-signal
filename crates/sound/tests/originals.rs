//! The conditional full-rate source must survive edits and sharing without
//! changing the ordinary playback identity or exceeding its admission budget.
use sound::{Originals, Recording, Sound};

fn recording(rate: u32, frames: usize, value: f32) -> Recording {
    Recording {
        rate,
        channels: 2,
        frames: vec![[value, -0.0]; frames],
    }
}

#[test]
fn a_view_keeps_its_playback_identity_and_exactly_one_source() {
    let base = Sound::new(48_000, vec![[0.25, -0.0]; 4]);
    let other = Sound::new(96_000, vec![[0.5, 1.0]; 8]);
    let nested = Sound::new(192_000, vec![[1.0, 0.0]; 16]);
    let view = base
        .clone()
        .with_original(other.clone().with_original(nested));
    assert_eq!(view.id(), base.id());
    assert!(std::ptr::eq(view.whole().unwrap(), base.whole().unwrap()));
    assert!(base.original(96_000).is_none());
    assert!(std::ptr::eq(
        view.original(48_000).unwrap(),
        &raw const view
    ));
    let original = view.original(96_000).expect("original attached to view");
    assert_eq!(original.id(), other.id());
    assert_eq!(original.peak(0, 8), [0.0, 1.0]);
    assert!(original.original(192_000).is_none());
    assert!(view.original(192_000).is_none());
}

#[test]
fn a_physical_clone_keeps_its_share_of_the_limit() {
    let pool = Originals::new(512 * 1024, 1);
    let a = sound::hash(b"a");
    let b = sound::hash(b"b");
    let input = recording(96_000, 4096, 0.25);
    let raw = input.frames.as_ptr();
    let (view, source) = input.at_retaining(48_000).unwrap();
    let original = pool.retain(&a, source.unwrap()).unwrap();
    assert_eq!(raw, original.whole().unwrap().as_ptr());
    let view = view.with_original(original);
    let clone = view.original(96_000).unwrap().clone();
    let repeated = pool
        .clone()
        .retain(&a, recording(96_000, 4096, 0.25))
        .unwrap();
    assert_eq!(clone.id(), repeated.id());
    drop(repeated);
    drop(view);
    assert!(pool.retain(&b, recording(96_000, 1, 0.0)).is_none());
    drop(clone);
    assert!(pool.retain(&b, recording(96_000, 1, 0.0)).is_some());
}

#[test]
fn a_byte_short_including_the_indexes_is_a_refusal() {
    // 256 stereo frames, one peak entry and at most one attack per direction.
    let bytes = 256 * 8 + 8 + 2 * size_of::<usize>();
    let key = sound::hash(b"one");
    let source = || recording(96_000, 256, 0.0);
    assert!(
        Originals::new(bytes - 1, 1)
            .retain(&key, source())
            .is_none()
    );
    assert!(Originals::new(bytes, 0).retain(&key, source()).is_none());
    assert!(Originals::new(bytes, 1).retain(&key, source()).is_some());
}

#[test]
fn at_a_matching_rate_there_is_only_one_buffer() {
    let original = recording(48_000, 4096, 0.25);
    let address = original.frames.as_ptr();
    let (view, spare) = original.at_retaining(48_000).unwrap();
    assert!(spare.is_none());
    assert_eq!(view.whole().unwrap().as_ptr(), address);
    assert_eq!(view.original(48_000).unwrap().id(), view.id());
}

#[test]
fn both_paths_keep_the_preexisting_conversion_bits() {
    // Captured from the unmodified conversion path before this change.
    const EXPECTED: &str = "f94f1003c9bf36ae6f03f46bee1f7020978dd3fc83ae80d403327fe90a6372c6";
    for retain in [false, true] {
        let mut bytes = Vec::new();
        for from in [8_000, 44_100, 48_000, 96_000, 192_000] {
            for to in [44_100, 48_000, 96_000] {
                let frames = (0..8192u16)
                    .map(|i| {
                        let x = f32::from(i.wrapping_mul(7919)) / 32768.0 - 1.0;
                        [x, if i % 5 == 0 { -0.0 } else { x * 0.75 }]
                    })
                    .collect();
                let input = Recording {
                    rate: from,
                    channels: 2,
                    frames,
                };
                let output = if retain {
                    input.at_retaining(to).unwrap().0
                } else {
                    input.at(to).unwrap()
                };
                for sample in output.whole().unwrap().iter().flatten() {
                    bytes.extend(sample.to_le_bytes());
                }
            }
        }
        assert_eq!(bytes.len(), 2_269_904);
        assert_eq!(sound::hash(&bytes), EXPECTED);
    }
}

#[test]
fn neither_a_too_long_recording_nor_a_short_digest_can_reserve_storage() {
    let pool = Originals::new(128 * 1024, 1);
    let hash = sound::hash(b"sample");
    assert!(pool.retain("x", recording(48_000, 64, 0.0)).is_none());
    assert!(pool.retain(&hash, recording(1, 1201, 0.0)).is_none());
    assert!(pool.retain(&hash, recording(0, 64, 0.0)).is_none());
    assert!(pool.retain(&hash, recording(48_000, 64, 0.0)).is_some());
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn simultaneous_live_and_export_requests_share_one_reservation() {
    let pool = Originals::new(128 * 1024, 1);
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let pool = pool.clone();
            std::thread::spawn(move || {
                pool.retain(&sound::hash(b"one"), recording(96_000, 8192, 0.5))
                    .unwrap()
            })
        })
        .collect();
    let originals: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    assert!(
        originals
            .iter()
            .all(|a| std::ptr::eq(a.whole().unwrap(), originals[0].whole().unwrap()))
    );
    assert!(
        pool.retain(&sound::hash(b"two"), recording(96_000, 16, 0.0))
            .is_none()
    );
}
