//! Measure a mixer edit with and without take lanes on the very same cuts.
//! Run with cargo run --release -p project --example faders. No audio.
#![expect(clippy::print_stdout, reason = "it is a report")]

use std::{hint::black_box, path::Path, time::Instant};

use project::{
    Clip, Comp, Cut, Edit, Exact, Id, List, Pick, Placement, Project, Reading, Sound, TakeLane,
    TakeLanes, Track, What,
};
use timing::Quarters;

const fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn make(n: u32, picks: u32) -> Project {
    let mut song = Project::default();
    for _ in 0..32 {
        song.tracks.push(Track::default());
    }
    let width = u64::from(picks) * 24_000;
    for i in 0..n {
        let mut sound = Sound::new(
            Path::new(&format!("{i}.wav")),
            format!("{i:064x}"),
            (48_000, 2 * width, 1),
        );
        sound.recorded = Some((Id::new(), 0));
        let mut clip = Clip {
            length: q(picks),
            ..Clip::default()
        };
        let mut group = Comp {
            length: q(picks),
            ..Comp::default()
        };
        group.members.push(TakeLanes {
            clip: clip.id,
            lanes: (0..2)
                .map(|pass| TakeLane {
                    pass,
                    sound: sound.id,
                    from: pass * width,
                    to: (pass + 1) * width,
                    at: q(0),
                    end: q(picks),
                    ..TakeLane::default()
                })
                .collect(),
            ..TakeLanes::default()
        });
        for j in 0..picks {
            let pass = u64::from(j % 2);
            let mut reading = Reading::new(sound.id, pass * width);
            reading.to = Some(Exact::whole((pass + 1) * width));
            group.picks.push(Pick::new(q(j), pass));
            clip.sounds.push(Cut {
                at: q(j),
                offset: q(j),
                reading,
                ..Cut::default()
            });
        }
        song.tracks[(i % 32) as usize].placements.push(Placement {
            at: q(i / 32 * picks),
            length: q(picks),
            clip: i,
            ..Placement::default()
        });
        song.sounds.push(sound);
        song.comps.push(group);
        song.clips.push(clip.numbered());
    }
    song
}

fn main() {
    for (groups, count) in [(32, 8), (128, 16), (512, 32)] {
        let mut song = make(groups, count);
        let lanes = song.comps.clone();
        let track = song.tracks[0].id;
        let moves = [-6.0_f32, -3.0].map(|db| Edit::set(track, What::VOLUME, db));
        let mut full = Vec::new();
        let mut plain = Vec::new();
        for round in 0..41 {
            for keep in [round % 2 == 0, round % 2 != 0] {
                song.comps = if keep { lanes.clone() } else { List::default() };
                let now = Instant::now();
                for i in 0..10 {
                    black_box(&mut song)
                        .try_apply(black_box(&moves[i % 2]))
                        .expect("mixer edit");
                }
                let elapsed = now.elapsed().as_nanos() / 10;
                assert_eq!(song.tracks[0].mix.volume.to_bits(), (-3.0_f32).to_bits());
                if keep {
                    assert_eq!(song.comps, lanes);
                    full.push(elapsed);
                } else {
                    plain.push(elapsed);
                }
            }
        }
        full.sort_unstable();
        plain.sort_unstable();
        println!(
            "{groups} comps of {count} phrases, ns per edit (median, p90) with lanes {} {} without {} {}",
            full[20], full[36], plain[20], plain[36]
        );
    }
}
