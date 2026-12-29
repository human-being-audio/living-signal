//! Sounds that stay in their files. A song has to sound the same to the bit as if all of
//! them were in memory, for as long as the disk keeps up.

use std::io::Cursor;

use super::{Band, Dice, Frame, RATE, Stand, Which, assert_same, bits, build_for, lasts, q};
use headless::{Quantize, export};
use model::Speed;
use project::{Crossfade, Cut, Exact, Project, Reading, Row, Slot};
use sound::{PAGE, Pages, Recording, Sound, write};

/// The files: one that needs no conversion, and two that do.
const FILES: [(u32, usize); 3] = [(RATE, 200_000), (96_000, 150_000), (44_100, 140_000)];

/// As many pages as this many bytes have room for.
const fn room(pages: usize) -> usize {
    pages * PAGE * size_of::<Frame>()
}

/// Room for all of the files. A page stays for half a second after somebody has asked for
/// it, and these play several seconds of a song in that time.
const ALL: usize = 100;

fn recorded() -> Vec<(u32, Vec<Frame>)> {
    let noise = |(at, (rate, count)): (u64, (u32, usize))| {
        let noise = Dice(700 + at).noise(count);
        (rate, noise.whole().expect("it is in memory").to_vec())
    };
    (0..).zip(FILES).map(noise).collect()
}

pub(super) fn in_memory(rate: u32, frames: &[Frame]) -> Sound {
    let file = Recording::read(&write(rate, frames)).expect("a real file");
    let sound = file.at(RATE).expect("it can be converted");
    sound.with_original(Sound::new(rate, frames.to_vec()))
}

pub(super) fn on_disk(rate: u32, frames: &[Frame], pages: &Pages) -> Sound {
    let file = write(rate, frames);
    let length = file.len() as u64;
    let sound = Sound::long(Box::new(Cursor::new(file)), length, RATE, pages);
    let sound = sound.expect("a real file");
    assert!(sound.whole().is_none());
    sound
}

/// One track that plays the files in every way there is, for twelve beats.
fn every_way(sounds: Vec<Sound>) -> Band {
    let mut band = Band::new(1, sounds);
    for (n, (file, (rate, frames))) in band.project.sounds.iter_mut().zip(FILES).enumerate() {
        file.rate = rate;
        file.frames = frames as u64;
        file.file = format!("Long{n}.wav");
        file.hash = format!("{:02x}", n + 1).repeat(32);
    }
    let ids = [0, 1, 2].map(|sound: usize| band.sounds[sound].0);
    let part = |sound: usize, from: u32, to: u32| Reading {
        to: Some(Exact::whole(to.into())),
        ..Reading::new(ids[sound], from.into())
    };
    let half = Reading {
        speed: Speed::new(1, 2).expect("half speed"),
        backwards: true,
        ..part(1, 20_001, 130_000)
    };
    let ways = [
        // As it is in the file, from the middle of a page on.
        (0, 2, part(0, 5_003, 90_000)),
        // Backwards, with both fades.
        (
            2,
            2,
            Reading {
                backwards: true,
                fade_in: lasts(700),
                fade_out: lasts(9_000),
                ..part(0, 60_007, 160_000)
            },
        ),
        // Converted, forwards and backwards.
        (4, 1, part(1, 9, 100_000)),
        (
            5,
            1,
            Reading {
                backwards: true,
                ..part(2, 1_001, 139_999)
            },
        ),
        // Half as fast and backwards, and then half as fast again as it was recorded.
        (6, 2, half.clone()),
    ];
    for (at, beats, reading) in ways {
        let sound = band.sounds.iter().position(|(id, _)| *id == reading.sound);
        let clip = band.clip(sound.expect("one of these"), beats);
        band.project.clips[clip as usize].sounds[0].reading = reading;
        band.place(0, clip, q(at, 1), q(beats, 1));
    }
    let clip = band.clip(1, 4);
    let cuts = &mut band.project.clips[clip as usize].sounds;
    cuts[0].reading = half.clone();
    cuts.push(Cut {
        reading: Reading {
            speed: Speed::new(3, 2).expect("one and a half"),
            advance: lasts(8_000),
            fade_in: lasts(12_001),
            fade_out: lasts(3_000),
            ..part(2, 7, 139_000)
        },
        at: q(1, 1),
        crossfade: Some(Box::new(Crossfade {
            reading: half,
            before: q(1, 1),
            unknown: serde_json::Map::new(),
        })),
        ..Cut::default()
    });
    band.place(0, clip, q(8, 1), q(4, 1));
    band.project = Project::from_text(&band.project.to_text()).expect("a saved song");
    band
}

fn whole() -> Band {
    let sounds = recorded().into_iter();
    every_way(
        sounds
            .map(|(rate, frames)| in_memory(rate, &frames))
            .collect(),
    )
}

fn long(pages: &Pages) -> Band {
    let sounds = recorded().into_iter();
    let mut band = every_way(
        sounds
            .map(|(rate, frames)| on_disk(rate, &frames, pages))
            .collect(),
    );
    // It is the same song, and only its files are read in another way.
    let whole = whole();
    let ids = band.sounds.iter().map(|(id, _)| *id);
    let ids: Vec<_> = ids.zip(whole.sounds.iter().map(|(id, _)| *id)).collect();
    let mut text = whole.project.to_text();
    for (new, old) in ids {
        text = text.replace(&old.to_string(), &new.to_string());
    }
    band.project = Project::from_text(&text).expect("the same song");
    band
}

const BEATS: usize = 12;
const SONG: usize = BEATS * super::BEAT;

/// What the files say, for the ways that can be read off them.
fn assert_read_off(song: &[Frame]) {
    let first = &recorded()[0].1;
    assert_same(&song[..48_000], &first[5_003..53_003]);
    // After the fade in and before anything ends, 160,000 is the frame that isn't heard.
    let backwards: Vec<_> = first[..160_000].iter().rev().copied().collect();
    assert_same(&song[48_700..94_000], &backwards[700..46_000]);
}

#[test]
fn a_song_sounds_the_same_from_the_disk_in_both_engines_and_in_every_file_of_it() {
    let expected = whole().heard(Which::Live, None, SONG);
    assert_read_off(&expected);
    // Far less than any of the files needs, so that pages come and go all the time.
    let pages = Pages::new(room(3));
    let band = long(&pages);
    for engine in [Which::Live, Which::Reference] {
        assert_same(&band.heard(engine, None, SONG), &expected);
    }
    let song = band.project.song(RATE).expect("it plays");
    let file = export(&song, band.rig(), q(12, 1)).expect("the mix and the stem");
    assert_same(&file.mix[..SONG], &expected);
    assert_same(&file.stems[0][..SONG], &expected);
    for (_, sound) in &band.sounds {
        assert_eq!((sound.missed(), sound.trouble()), (0, None));
    }
}

impl Stand {
    /// Play on while the disk brings what is asked for in time.
    fn play_with(&mut self, pages: &Pages, frames: usize) {
        while self.song().len() < frames {
            pages.work();
            self.play(1);
        }
    }
}

#[test]
fn nothing_is_missing_live_while_devices_change() {
    let expected = whole().heard(Which::Live, None, SONG);
    let pages = Pages::new(room(ALL));
    let mut band = long(&pages);
    let mut stand = Stand::new(&band);
    // In each way of playing, and in the crossfade.
    for (n, beat) in [1, 3, 5, 7, 9].into_iter().enumerate() {
        stand.play_with(&pages, beat * super::BEAT + 5_000);
        let gain = project::Device::new("gain", project::Settings::new());
        let chain = &mut band.project.tracks[0].devices;
        if n % 2 == 0 {
            chain.push(gain);
        } else {
            chain.clear();
        }
        let song = band.project.song(RATE).expect("it plays");
        stand.player.edit(song).expect("it can be followed");
        stand.player.change(band.rig()).expect("nothing else is");
        while stand.player.is_changing() {
            pages.work();
            stand.play(1);
        }
    }
    stand.play_with(&pages, SONG);
    assert_same(&stand.song()[..SONG], &expected);
    assert!(band.sounds.iter().all(|(_, sound)| sound.missed() == 0));
}

#[test]
fn a_disk_that_does_nothing_is_heard_as_silence_and_never_as_something_else() {
    let expected = whole().heard(Which::Live, None, SONG);
    let pages = Pages::new(room(ALL));
    let band = long(&pages);
    let mut stand = Stand::new(&band);
    // Only the song's own thread has brought where each cue begins.
    while stand.song().len() < 2 * super::BEAT {
        stand.play(1);
    }
    let heard = stand.song().to_vec();
    let missed = band.sounds[0].1.missed();
    assert!(missed > 0, "somebody has to be told");
    let first = PAGE - 5_003;
    assert_same(&heard[..first], &expected[..first]);
    let wrong = heard.iter().zip(&expected).position(|(heard, right)| {
        let [heard, right] = [heard, right].map(|frame| bits(&[*frame])[0]);
        heard != right && heard != [0; 2]
    });
    assert_eq!(wrong, None);
    // Once it works again, everything is there.
    let at = stand.song().len();
    stand.play_with(&pages, SONG);
    assert_same(&stand.song()[at..SONG], &expected[at..]);
}

#[test]
fn new_devices_wait_for_the_disk_while_they_catch_up_and_never_once_they_are_heard() {
    let takes = [800, 801].map(|seed| {
        let take = Dice(seed).noise(200_000);
        take.whole().expect("it is in memory").to_vec()
    });
    let pages = Pages::new(room(ALL));
    let sounds = takes.iter().map(|take| on_disk(RATE, take, &pages));
    let mut band = Band::new(1, sounds.collect());
    let [first, second] = [0, 1].map(|sound| band.clip(sound, 8));
    band.place(0, first, q(0, 1), q(8, 1));
    let mut stand = Stand::new(&band);
    stand.play_with(&pages, 3 * super::BEAT);
    // Another take in the same place, which nobody has read so far. Its engine begins
    // with what would have been heard until now.
    band.project.tracks[0].placements[0].clip = second;
    let song = band.project.song(RATE).expect("it plays");
    stand.player.edit(song).expect("it can be followed");
    stand.player.change(band.rig()).expect("nothing else is");
    while stand.player.is_changing() {
        stand.play(1);
        pages.work();
    }
    let changed = stand.song().len();
    assert!(changed < 5 * super::BEAT, "it was {changed}");
    assert_eq!(band.sounds[1].1.missed(), 0);
    stand.play_with(&pages, changed + 5_000);
    let end = stand.song().len();
    assert_same(&stand.song()[changed..end], &takes[1][changed..end]);
    // From here on nobody brings anything.
    while stand.song().len() < 8 * super::BEAT {
        stand.play(1);
    }
    assert!(band.sounds[1].1.missed() > 0);
    assert_same(
        &stand.song()[7 * super::BEAT..8 * super::BEAT],
        &vec![[0.0; 2]; super::BEAT],
    );
}

#[test]
fn a_launched_sound_begins_on_its_beat_from_the_disk() {
    let pages = Pages::new(room(ALL));
    let frames = &recorded()[0].1;
    let mut band = Band::new(1, vec![on_disk(RATE, frames, &pages)]);
    let clip = band.clip(0, 4);
    band.project.scenes = vec![Row {
        slots: vec![Slot::Clip(clip)],
        ..Row::default()
    }]
    .into();
    let mut stand = Stand::new(&band);
    pages.work();
    stand.play(3);
    let scene = band.project.scene(0).expect("the scene");
    let launch = stand.player.launch(&scene, Quantize::Beats(1));
    assert_eq!(launch.expect("the next beat").position, q(1, 1));
    stand.play_with(&pages, 4 * super::BEAT);
    let mut expected = vec![[0.0; 2]; super::BEAT];
    expected.extend(&frames[..3 * super::BEAT]);
    assert_same(&stand.song()[..4 * super::BEAT], &expected);
    assert_eq!(band.sounds[0].1.missed(), 0);
}

#[test]
fn a_rig_says_where_each_piece_begins_that_stays_on_disk() {
    let pages = Pages::new(room(ALL));
    let band = long(&pages);
    let rig = band.rig();
    let mut begins: Vec<_> = rig
        .begins()
        .map(|(sound, frame, backwards)| (sound.rate(), sound.length(), frame, backwards))
        .collect();
    begins.sort_unstable();
    begins.dedup();
    // 150,000 frames at 96,000 are 75,000. 140,000 at 44,100 are 152,380.95.
    let of = |sound: usize| begins.iter().filter(|begin| begin.1 == sound).count();
    let first = |from: usize, backwards| begins.contains(&(RATE, 200_000, from, backwards));
    assert!(first(5_003, false), "{begins:?}");
    assert!(first(159_999, true), "{begins:?}");
    assert_eq!(of(200_000), 2, "{begins:?}");
    // Half as fast and backwards from 130,000, which is the last that the filter needs.
    assert!(
        begins.contains(&(96_000, 150_000, 129_999, true)),
        "{begins:?}"
    );
    // The whole ones have nothing to say.
    assert_eq!(whole().rig().begins().count(), 0);
    let built = build_for(&band.project, RATE, None, (&|_, _| None, &|_| None));
    assert_eq!(built.expect("it is silent").rig.begins().count(), 0);
}
