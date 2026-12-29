//! Distinguish main, stereo, mono and unused ports on every frame
//! of an actual worker request, including after reusing a buffer.
#![cfg(unix)]

#[expect(
    dead_code,
    reason = "the same plugin is used by the other process tests"
)]
mod common;

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use engine::{Frame, Piece, Remote};
use plugins::{Patch, Plugin, Socket, Trouble, Wanted};

const LONG: Duration = Duration::from_secs(20);

// Two tests can load the same plugin in the same process at once.
// One must never unlink the script the other is about to start.
fn worker_path() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("routing-{}-{serial}", std::process::id()))
}

#[test]
fn each_start_owns_its_worker_script() {
    assert_ne!(worker_path(), worker_path());
}

fn open(mode: &str, vst: bool) -> Result<Plugin, Trouble> {
    let worker = worker_path();
    common::worker_that(&format!("export EXACT_ROUTES={mode}"), &worker);
    let (binary, id) = if vst {
        (common::exact_vst3(), common::VST3_ID)
    } else {
        (common::exact(), common::ID)
    };
    let wanted = Wanted {
        path: &binary,
        id,
        rate: 48_000,
        state: None,
        offline: false,
    };
    let mut mono = Socket {
        number: if vst { 3 } else { 10 },
        name: "Mono".into(),
        channels: 1,
        auxiliary: true,
    };
    let mut stereo = Socket {
        number: if vst { 1 } else { 30 },
        name: "Stereo".into(),
        channels: 2,
        auxiliary: true,
    };
    if !vst {
        mono.name = "Old name".into();
    }
    if mode == "off" {
        // Width and role always matter. Only a positional port also needs the same name.
        mono.channels = 2;
        if vst {
            stereo.name = "Another output".into();
        } else {
            stereo.auxiliary = false;
        }
    }
    let patch = Patch {
        inputs: vec![stereo.clone(), mono.clone()],
        outputs: vec![mono, stereo],
    };
    let result = Plugin::patched(&worker, &wanted, &patch, LONG);
    std::fs::remove_file(worker).map_err(|e| Trouble::Refused(e.to_string()))?;
    result
}

fn stereo(i: u16) -> Frame {
    [0.25 - f32::from(i) / 4096.0, 0.125 + f32::from(i) / 2048.0]
}

fn check(mode: &str, vst: bool) {
    let plugin = open(mode, vst).expect("the worker starts");
    let link = plugin.link();
    let ports = link.ports();
    let alone = mode == "alone";
    let off = mode == "off";
    assert_eq!(
        ports.extra(),
        if off {
            [0, 0]
        } else if alone {
            [1, 2]
        } else {
            [2, 2]
        }
    );
    for (i, side) in [ports.inputs(), ports.outputs()].into_iter().enumerate() {
        let expected: &[u32] = if alone && i == 0 {
            &[10]
        } else if vst {
            &[1, 2, 3]
        } else {
            &[10, 20, 30]
        };
        assert_eq!(side.iter().map(|p| p.number).collect::<Vec<_>>(), expected);
        for p in side {
            assert_eq!(p.connected, !off && p.name != "Spare");
            assert_eq!(p.stays_on, mode == "always" && p.name == "Spare");
        }
    }
    for frames in [1024_u16, 37, 1, 128, 1013] {
        let main = (0..frames)
            .map(|i| [-f32::from(i) / 1024.0, 0.125])
            .collect::<Vec<_>>();
        let one = (0..frames)
            .map(|i| [0.5, f32::from(i) / 1024.0])
            .collect::<Vec<_>>();
        let two = (0..frames).map(stereo).collect::<Vec<_>>();
        let pairs: &[&[Frame]] = if off {
            &[&main]
        } else if alone {
            &[&main, &one]
        } else if vst {
            &[&main, &two, &one]
        } else {
            &[&main, &one, &two]
        };
        let mut out = vec![[9.0; 2]; main.len()];
        let mut mono = out.clone();
        let mut other = out.clone();
        let ticket = link
            .ask_all(&Piece::default(), pairs, &[])
            .expect("it accepts every pair");
        assert!(link.answer(ticket, &mut out, LONG), "{mode} {frames}");
        if off {
            assert_eq!(out, main);
            assert!(!link.extra(ticket, 0, &mut other));
            continue;
        }
        assert!(link.extra(ticket, usize::from(vst), &mut mono));
        assert!(link.extra(ticket, usize::from(!vst), &mut other));
        for i in 0..main.len() {
            let [a, b] = if alone { [0.0; 2] } else { main[i] };
            let key = 0.125 * (0.5 + one[i][1]);
            let [c, d] = if alone { [0.0; 2] } else { two[i] };
            assert_eq!(
                out[i],
                [a + c / 2.0 + key, b + d / 2.0 + key],
                "{mode} main {i}"
            );
            assert_eq!(other[i], [b - key, a - key], "{mode} stereo {i}");
            assert_eq!(mono[i], [c - d / 4.0; 2], "{mode} mono {i}");
        }
    }
}

#[test]
fn clap_ids_follow_both_lists_and_never_borrow_the_main_input() {
    for mode in ["pairs", "swapped", "alone", "off", "always"] {
        check(mode, false);
    }
}

#[test]
fn a_plugin_refusing_activation_does_not_play_the_wrong_port() {
    assert!(matches!(open("refuse", false), Err(Trouble::Refused(_))));
}

#[cfg(target_os = "macos")]
#[test]
fn vst3_uses_the_returned_arrangements_and_checks_the_names() {
    for mode in ["pairs", "off"] {
        check(mode, true);
    }
    for mode in ["refuse", "many", "negative", "disagree"] {
        assert!(
            matches!(open(mode, true), Err(Trouble::Refused(_))),
            "{mode}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn restoring_a_different_vst3_bus_stops_the_old_connection() {
    for mode in ["pairs", "changed"] {
        let mut plugin = open(mode, true).unwrap();
        let link = plugin.link();
        let sample = [[0.125, 0.25]; 32];
        let ask = || link.ask_all(&Piece::default(), &[sample.as_slice(); 3], &[]);
        assert!(link.answer(ask().unwrap(), &mut [[9.0; 2]; 32], LONG));
        let state = common::vst3_state(&[(common::TROUBLE, 8.0)]);
        let result = plugin.restore(&state, LONG);
        assert!(
            matches!(result,Err(Trouble::Refused(ref why)) if why.contains("audio ports changed")),
            "{mode} {result:?}"
        );
        assert_eq!(ask(), None);
    }
}
