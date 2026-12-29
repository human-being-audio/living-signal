use super::{Disk, Library, Reading, all_wanted};
use project::{Checked, Clip, Cut, Id, Project};
use sound::Frame;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod lanes;
mod long;
mod samples;

struct Fixture {
    folder: PathBuf,
    song: PathBuf,
    path: PathBuf,
    file: project::Sound,
    frames: Vec<Frame>,
}

impl Fixture {
    fn new(rate: u32, count: usize, offset: u16) -> Self {
        let folder = std::env::temp_dir().join(format!("originals-{}", Id::new()));
        fs::create_dir(&folder).expect("private test folder");
        fs::create_dir(folder.join("Sounds")).expect("test media folder");
        let song = folder.join("Test.song");
        let frames: Vec<_> = (0..count)
            .map(|k| {
                let i = u16::try_from(k % 65_536)
                    .expect("16 bit")
                    .wrapping_add(offset);
                let s = f32::from(i) / 131_072.0;
                [if k % 2 == 0 { 0.5 } else { -0.5 }, s]
            })
            .collect();
        let bytes = sound::write(rate, &frames);
        let file = project::Sound::new(
            Path::new("Source.wav"),
            sound::hash(&bytes),
            (rate, count as u64, 2),
        );
        let path = file.beside(&song).expect("a plain file name");
        fs::write(&path, &bytes).expect("test audio");
        Self {
            folder,
            song,
            path,
            file,
            frames,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.folder).expect("remove test folder");
    }
}

fn same(a: &[Frame], b: &[Frame]) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert_eq!(x.map(f32::to_bits), y.map(f32::to_bits));
    }
}

impl Fixture {
    fn project(&self) -> Project {
        let mut project = Project::default();
        let cut = Cut {
            reading: project::Reading::new(self.file.id, 0),
            ..Cut::default()
        };
        project.clips.push(Clip {
            sounds: vec![cut],
            ..Clip::default()
        });
        project.sounds.push(self.file.clone());
        project
    }
}

fn disk() -> Disk {
    Disk {
        checked: Checked::default(),
        pages: sound::Pages::new(1 << 20),
    }
}

fn done(library: &mut Library<()>) {
    let start = Instant::now();
    while library.on_their_way() > 0 {
        drop(library.news());
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
}

#[test]
fn a_sped_file_is_prepared_from_its_physical_frames() {
    let f = Fixture::new(96_000, 4096, 17);
    let project = f.project();
    let mut library = Library::<()>::new(Checked::default());
    library.want_for(&project, Some(&f.song), 48_000, [f.file.id].into());
    done(&mut library);
    let Some(Reading::Ready(sound)) = library.reading_file(&f.file) else {
        panic!("missing sound")
    };
    assert_eq!(sound.whole().unwrap().len(), 2048);
    let raw = sound.original(96_000).unwrap();
    same(raw.whole().unwrap(), &f.frames);
    assert!(sound.original(44_100).is_none());
}

/// 1,048,576 frames are the most that are kept in memory as a whole, in the file and at the
/// rate that it is played at. 963,379 frames at 44.1 kHz are 1,048,575.8 at 48 kHz.
#[test]
fn a_shape_claim_never_vouches_for_an_original() {
    for (rate, mismatch) in [(48_000, 0), (96_000, 0), (48_000, 1), (96_000, 2)] {
        let mut f = Fixture::new(96_000, 4096, 22);
        match mismatch {
            0 => f.file.channels = 1,
            1 => f.file.frames += 1,
            _ => f.file.rate = 48_000,
        }
        let mut library = Library::<()>::new(Checked::default());
        library.want_for(&f.project(), Some(&f.song), rate, [f.file.id].into());
        done(&mut library);
        assert!(matches!(
            library.reading_file(&f.file),
            Some(Reading::Missing(_))
        ));
        assert!(
            library
                .preview(&f.file, Some(&f.song), rate)
                .unwrap_err()
                .contains("channels")
        );
    }
}

#[test]
fn repeated_preview_keeps_the_playback_and_original_allocations() {
    let f = Fixture::new(96_000, 4096, 3);
    let p = f.project();
    let mut library = Library::<()>::new(Checked::default());
    library.want(&p, Some(&f.song), 48_000);
    done(&mut library);
    let view = library.finder(&p)(f.file.id.get()).unwrap();
    assert!(view.original(96_000).is_none());
    for _ in 0..10 {
        assert!(
            library
                .preview(&f.file, Some(&f.song), 48_000)
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(library.on_their_way(), 1);
    assert_eq!(library.finder(&p)(f.file.id.get()).unwrap().id(), view.id());
    done(&mut library);
    fs::remove_file(&f.path).unwrap();
    let prepared = library.finder(&p)(f.file.id.get()).unwrap();
    assert_eq!(prepared.id(), view.id());
    let original = prepared.original(96_000).unwrap();
    for _ in 0..1000 {
        let raw = library
            .preview(&f.file, Some(&f.song), 48_000)
            .unwrap()
            .unwrap();
        assert_eq!(raw.id(), original.id());
    }
    assert_eq!(library.on_their_way(), 0);
}

#[test]
fn offline_upgrades_a_ready_view_and_verifies_fallback_files() {
    let f = Fixture::new(96_000, 4096, 4);
    let p = f.project();
    let mut library = Library::<()>::new(Checked::default());
    library.want(&p, Some(&f.song), 48_000);
    done(&mut library);
    let before = library.finder(&p)(f.file.id.get()).unwrap();
    let offline = library.offline(&p, Some(&f.song));
    let sped = [f.file.id].into();
    let (map, missing) = all_wanted(&p, 48_000, &offline, &sped);
    assert_eq!(missing, Vec::<String>::new());
    let view = &map[&f.file.id.get()];
    assert_eq!(before.id(), view.id());
    same(view.original(96_000).unwrap().whole().unwrap(), &f.frames);
    fs::remove_file(&f.path).unwrap();
    let (map, missing) = all_wanted(&p, 44_100, &offline, &sped);
    assert!(map.is_empty());
    assert_eq!(missing.len(), 1);
}

#[test]
fn an_old_reply_cannot_install_after_two_rate_changes() {
    let f = Fixture::new(96_000, 4096, 5);
    let p = f.project();
    let mut library = Library::<()>::new(Checked::default());
    library.want_for(&p, Some(&f.song), 48_000, [f.file.id].into());
    let replies = &library.readers.as_ref().unwrap().1;
    let super::Answer::Known(ticket, old) = replies.recv_timeout(Duration::from_secs(10)).unwrap()
    else {
        panic!("the file should have been read");
    };
    assert!(old.is_ok());
    fs::remove_file(&f.path).unwrap();
    for rate in [44_100, 48_000] {
        library.want_for(&p, Some(&f.song), rate, [f.file.id].into());
    }
    assert!(!library.receive(&ticket, old));
    assert!(matches!(
        library.reading_file(&f.file),
        Some(Reading::Begun)
    ));
    done(&mut library);
    assert!(matches!(
        library.reading_file(&f.file),
        Some(Reading::Missing(_))
    ));
}

#[test]
fn a_new_read_authenticates_bytes_even_when_the_stamp_is_the_same() {
    let f = Fixture::new(96_000, 4096, 6);
    let p = f.project();
    let checked = Checked::default();
    let mut library = Library::<()>::new(checked.clone());
    library.want(&p, Some(&f.song), 48_000);
    done(&mut library);
    let view = library.finder(&p)(f.file.id.get()).unwrap();
    let stamp = fs::metadata(&f.path).unwrap().modified().unwrap();
    let mut replacement = f.frames.clone();
    replacement[17][1] += 0.25;
    fs::write(&f.path, sound::write(96_000, &replacement)).unwrap();
    fs::File::options()
        .write(true)
        .open(&f.path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert_eq!(checked.known(&f.path).as_ref(), Some(&f.file.hash));
    assert!(
        library
            .preview(&f.file, Some(&f.song), 48_000)
            .unwrap()
            .is_none()
    );
    done(&mut library);
    assert!(
        library
            .preview(&f.file, Some(&f.song), 48_000)
            .unwrap_err()
            .contains("something else")
    );
    assert_eq!(library.finder(&p)(f.file.id.get()).unwrap().id(), view.id());
    fs::write(&f.path, sound::write(96_000, &f.frames)).unwrap();
    library.look_again();
    library.want_for(&p, Some(&f.song), 48_000, [f.file.id].into());
    done(&mut library);
    let current = library
        .preview(&f.file, Some(&f.song), 48_000)
        .unwrap()
        .unwrap();
    same(current.whole().unwrap(), &f.frames);
}

#[test]
fn recovered_files_must_be_verified_again_before_reusing_a_pin() {
    let f = Fixture::new(96_000, 4096, 7);
    let p = f.project();
    let mut first = Library::<()>::new(Checked::default());
    first.want_for(&p, Some(&f.song), 48_000, [f.file.id].into());
    done(&mut first);
    let previous = first
        .preview(&f.file, Some(&f.song), 48_000)
        .unwrap()
        .unwrap();
    let private = f.folder.join("0000000000000001.wav");
    fs::rename(&f.path, &private).unwrap();
    let mut recovered = first.fresh();
    drop(first);
    recovered.want_for(&p, None, 48_000, [f.file.id].into());
    done(&mut recovered);
    assert!(
        recovered
            .preview(&f.file, None, 48_000)
            .unwrap_err()
            .contains("isn't there")
    );
    recovered.came_from([(f.file.hash.clone(), private.clone())].into());
    recovered.look_again();
    recovered.want_for(&p, None, 44_100, [f.file.id].into());
    done(&mut recovered);
    let current = recovered.preview(&f.file, None, 44_100).unwrap().unwrap();
    assert_eq!(previous.id(), current.id());
    let replacement = Fixture::new(96_000, 4096, 8);
    fs::write(&private, sound::write(96_000, &replacement.frames)).unwrap();
    recovered.want_for(&p, None, 48_000, [f.file.id].into());
    done(&mut recovered);
    assert!(
        recovered
            .preview(&f.file, None, 48_000)
            .unwrap_err()
            .contains("something else")
    );
    assert!(private.exists());
    same(previous.whole().unwrap(), &f.frames);
}

#[test]
fn the_export_and_the_retiring_original_stay_charged_across_open() {
    let a = Fixture::new(96_000, 2048, 11);
    let b = Fixture::new(96_000, 2048, 12);
    let p = a.project();
    let mut first = Library::<()>::with_pool(disk(), sound::Originals::new(32 * 1024, 1));
    first.want_for(&p, Some(&a.song), 48_000, [a.file.id].into());
    done(&mut first);
    let old = first
        .preview(&a.file, Some(&a.song), 48_000)
        .unwrap()
        .unwrap();
    let offline = first.offline(&p, Some(&a.song));
    fs::remove_file(&a.path).unwrap();
    let mut next = first.fresh();
    drop(first);
    next.want_for(&b.project(), Some(&b.song), 48_000, [b.file.id].into());
    done(&mut next);
    assert!(matches!(
        next.reading_file(&b.file),
        Some(Reading::Missing(why)) if why.contains("no room")
    ));
    let (map, missing) = all_wanted(&p, 48_000, &offline, &[a.file.id].into());
    assert_eq!(missing, Vec::<String>::new());
    let source = map[&a.file.id.get()].original(96_000).unwrap();
    assert_eq!(old.id(), source.id());
    drop(map);
    drop(offline);
    next.look_again();
    next.want_for(&b.project(), Some(&b.song), 48_000, [b.file.id].into());
    done(&mut next);
    assert!(
        next.preview(&b.file, Some(&b.song), 48_000)
            .unwrap_err()
            .contains("no room")
    );
    drop(old);
    next.look_again();
    next.want_for(&b.project(), Some(&b.song), 48_000, [b.file.id].into());
    done(&mut next);
    let accepted = next
        .preview(&b.file, Some(&b.song), 48_000)
        .unwrap()
        .unwrap();
    same(accepted.whole().unwrap(), &b.frames);
}

#[test]
fn a_matching_rate_needs_no_second_original_or_budget() {
    let f = Fixture::new(48_000, 512, 10);
    let mut library = Library::<()>::with_pool(disk(), sound::Originals::new(0, 0));
    library.want(&f.project(), Some(&f.song), 48_000);
    done(&mut library);
    fs::remove_file(&f.path).unwrap();
    let source = library
        .preview(&f.file, Some(&f.song), 48_000)
        .unwrap()
        .unwrap();
    let view = library.finder(&f.project())(f.file.id.get()).unwrap();
    assert_eq!(source.id(), view.id());
    assert_eq!(library.on_their_way(), 0);
}

#[test]
fn a_pending_drop_cannot_warm_another_generation_by_rate_alone() {
    let f = Fixture::new(96_000, 2048, 19);
    let mut library = Library::new(Checked::default());
    library.set_rate(48_000);
    library.read(f.path.clone(), ());
    library.set_rate(44_100);
    library.set_rate(48_000);
    done(&mut library);
    assert!(library.reading_file(&f.file).is_none());
}

#[test]
fn a_retry_can_evict_a_dormant_preview_but_never_an_active_original() {
    let a = Fixture::new(96_000, 2048, 31);
    let b = Fixture::new(96_000, 2048, 32);
    let mut library = Library::<()>::with_pool(disk(), sound::Originals::new(32 * 1024, 1));
    library.want(&a.project(), Some(&a.song), 48_000);
    done(&mut library);
    let id = library.finder(&a.project())(a.file.id.get()).unwrap().id();
    assert!(
        library
            .preview(&a.file, Some(&a.song), 48_000)
            .unwrap()
            .is_none()
    );
    done(&mut library);
    library.want_for(&b.project(), Some(&b.song), 48_000, [b.file.id].into());
    done(&mut library);
    assert!(
        library
            .preview(&b.file, Some(&b.song), 48_000)
            .unwrap_err()
            .contains("no room")
    );
    library.look_again();
    library.want_for(&b.project(), Some(&b.song), 48_000, [b.file.id].into());
    done(&mut library);
    let active = library
        .preview(&b.file, Some(&b.song), 48_000)
        .unwrap()
        .unwrap()
        .id();
    assert_eq!(
        library.finder(&a.project())(a.file.id.get()).unwrap().id(),
        id
    );
    assert!(
        library
            .preview(&a.file, Some(&a.song), 48_000)
            .unwrap()
            .is_none()
    );
    done(&mut library);
    assert!(
        library
            .preview(&a.file, Some(&a.song), 48_000)
            .unwrap_err()
            .contains("no room")
    );
    fs::remove_file(&b.path).unwrap();
    library.look_again();
    library.want_for(&b.project(), Some(&b.song), 48_000, [b.file.id].into());
    assert_eq!(
        library
            .preview(&b.file, Some(&b.song), 48_000)
            .unwrap()
            .unwrap()
            .id(),
        active
    );
}

#[test]
fn a_level_that_cannot_be_resampled_refuses_only_the_new_reading() {
    let mut f = Fixture::new(96_000, 512, 33);
    f.frames[35][1] = f32::MAX;
    let bytes = sound::write(96_000, &f.frames);
    f.file.hash = sound::hash(&bytes);
    fs::write(&f.path, bytes).unwrap();
    for rate in [48_000, 96_000] {
        let p = f.project();
        let mut library = Library::<()>::new(Checked::default());
        library.want_for(&p, Some(&f.song), rate, [f.file.id].into());
        done(&mut library);
        assert!(
            library
                .preview(&f.file, Some(&f.song), rate)
                .unwrap_err()
                .contains("too loud")
        );
        // The project itself has no speed change. It keeps ordinary playback.
        assert!(library.finder(&p)(f.file.id.get()).is_some());
        let offline = library.offline(&p, Some(&f.song));
        let (views, missing) = all_wanted(&p, rate, &offline, &[f.file.id].into());
        assert!(views.is_empty());
        assert_eq!(missing.len(), 1);
        assert!(missing[0].contains("too loud"));
    }
}

fn silent(n: usize) -> Fixture {
    let folder = std::env::temp_dir().join(format!("speed-review-{}", Id::new()));
    fs::create_dir(&folder).expect("a temporary folder");
    fs::create_dir(folder.join("Sounds")).expect("room for the sounds");
    let song = folder.join("Silent.song");
    let frames = vec![[0.0; 2]; n];
    let bytes = sound::write(96_000, &frames);
    let file = project::Sound::new(
        Path::new("Silent.wav"),
        sound::hash(&bytes),
        (96_000, n as u64, 2),
    );
    let path = file.beside(&song).expect("a local name");
    fs::write(&path, &bytes).expect("room for the WAV");
    Fixture {
        folder,
        song,
        path,
        file,
        frames,
    }
}
fn reserve_originals(library: &Library<()>, count: usize) -> Vec<sound::Sound> {
    (0..count)
        .map(|i| {
            let bytes = sound::write(96_000, &vec![[0.0; 2]; 32 + i]);
            library
                .originals
                .retain(
                    &sound::hash(&bytes),
                    sound::Recording::read(&bytes).expect("a stereo WAV"),
                )
                .expect("an original within the real budget")
        })
        .collect()
}
fn two_tracks(f: &Fixture, speed: bool) -> Project {
    use project::{Edit, Onto, SoundChange, SoundSettings, Track};
    let mut p = Project::default();
    for track in 0..2 {
        p.tracks.push(Track::default());
        p.apply(&Edit::AddSound {
            sound: Box::new(f.file.clone()),
            onto: Onto::At {
                track,
                at: timing::Quarters::ZERO,
            },
        });
    }
    if speed {
        let change = SoundChange::Set(SoundSettings {
            speed: model::Speed::new(1, 2),
            ..Default::default()
        });
        let edit = p
            .edit_sound(1, None, 48_000, change)
            .expect("an edit of the second clip");
        p.apply(&edit);
        assert!(p.sped_sounds().contains(&f.file.id));
    }
    p
}
#[test]
fn an_ordinary_cut_still_plays_when_its_sped_neighbor_has_no_room() {
    let f = silent(2048);
    let mut library = Library::<()>::new(Checked::default());
    let _owners = reserve_originals(&library, 256);
    let ordinary = two_tracks(&f, false);
    let mixed = two_tracks(&f, true);
    library.want(&mixed, Some(&f.song), 48_000);
    done(&mut library);
    assert!(matches!(
        library.reading_file(&f.file),
        Some(Reading::Missing(_))
    ));
    assert!(matches!(
        library.reading_for(&f.file, false),
        Some(Reading::Ready(_))
    ));
    let playback = library.finder(&ordinary)(f.file.id.get()).expect("ordinary playback available");
    assert_eq!(playback.whole().unwrap().len(), 1024);
    let combined = library.finder(&mixed)(f.file.id.get()).expect("ordinary reading");
    assert_eq!(combined.id(), playback.id());
    assert!(combined.is_playback_only());
    let offline = library.offline(&mixed, Some(&f.song));
    let (views, missing) = super::all_of(&mixed, 48_000, &offline);
    assert_eq!(missing.len(), 1);
    assert!(missing[0].contains("no room"));
    assert_eq!(views[&f.file.id.get()].id(), playback.id());
    assert!(views[&f.file.id.get()].is_playback_only());
}
#[test]
fn an_ordinary_rig_does_not_pin_a_preview_after_eviction() {
    let a = silent(2048);
    let b = silent(2049);
    let mut library = Library::<()>::new(Checked::default());
    let _owners = reserve_originals(&library, 255);
    let p = two_tracks(&a, false);
    let q = two_tracks(&b, true);
    library.want(&p, Some(&a.song), 48_000);
    done(&mut library);
    assert!(
        library
            .preview(&a.file, Some(&a.song), 48_000)
            .unwrap()
            .is_none()
    );
    done(&mut library);
    assert!(
        library
            .preview(&a.file, Some(&a.song), 48_000)
            .unwrap()
            .is_some()
    );
    let ordinary_rig =
        headless::build_for(&p, 48_000, None, (&|_, _| None, &library.finder(&p))).unwrap();
    library.want(&q, Some(&b.song), 48_000);
    done(&mut library);
    assert!(
        library
            .preview(&b.file, Some(&b.song), 48_000)
            .unwrap_err()
            .contains("no room")
    );
    library.look_again();
    library.want(&q, Some(&b.song), 48_000);
    done(&mut library);
    assert!(
        library.finder(&p)(a.file.id.get())
            .unwrap()
            .original(96_000)
            .is_none()
    );
    let prepared = library
        .preview(&b.file, Some(&b.song), 48_000)
        .unwrap()
        .unwrap();
    assert_eq!(prepared.whole().unwrap().len(), 2049);
    drop(ordinary_rig);
}

fn preview(library: &mut Library<()>, f: &Fixture) -> Result<Option<sound::Sound>, String> {
    library.preview(&f.file, Some(&f.song), 48_000)
}

#[test]
fn another_preview_does_not_retry_a_refused_original() {
    let large = silent(4096);
    let small = silent(512);
    let mut library = Library::<()>::new(Checked::default());
    let owners = reserve_originals(&library, 256);
    let p = large.project();
    library.want(&p, Some(&large.song), 48_000);
    done(&mut library);
    assert!(preview(&mut library, &large).unwrap().is_none());
    done(&mut library);
    let refused = preview(&mut library, &large).unwrap_err();
    assert!(refused.contains("no room"));
    drop(owners);
    assert!(preview(&mut library, &small).unwrap().is_none());
    done(&mut library);
    assert!(preview(&mut library, &small).unwrap().is_some());
    assert_eq!(preview(&mut library, &large).unwrap_err(), refused);
    assert_eq!(
        library.on_their_way(),
        0,
        "polling does not keep reading the file"
    );
    library.look_again();
    library.want(&p, Some(&large.song), 48_000);
    assert!(preview(&mut library, &large).unwrap().is_none());
    done(&mut library);
    assert!(preview(&mut library, &large).unwrap().is_some());
}

#[test]
fn a_late_failed_preview_cannot_hide_a_newly_verified_file() {
    let f = silent(2048);
    let mut library = Library::<()>::new(Checked::default());
    library.want(&f.project(), Some(&f.song), 48_000);
    done(&mut library);
    let replacement = f.folder.join("Verified.wav");
    fs::rename(&f.path, &replacement).unwrap();
    assert!(preview(&mut library, &f).unwrap().is_none());
    let replies = &library.readers.as_ref().unwrap().1;
    let super::Answer::Known(ticket, result) =
        replies.recv_timeout(Duration::from_secs(10)).unwrap()
    else {
        panic!("failed preview")
    };
    assert!(result.is_err());
    library.read(replacement, ());
    let began = Instant::now();
    loop {
        let news = library.news();
        if let Some((_, (), answer)) = news.added.first() {
            assert!(answer.is_ok());
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    library.receive(&ticket, result);
    assert!(preview(&mut library, &f).unwrap().is_none());
    done(&mut library);
    assert!(preview(&mut library, &f).unwrap().is_some());
}
