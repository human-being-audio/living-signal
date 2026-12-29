//! Files that stay open.

use std::{io::Cursor, time::SystemTime};

use sound::{Pages, Patience, Sound};

use super::*;

#[test]
fn a_long_file_stays_on_disk_and_has_its_original_there() {
    for (rate, count, is_long) in [
        (48_000, 1 << 20, false),
        (48_000, (1 << 20) + 1, true),
        (96_000, 1 << 20, false),
        (96_000, (1 << 20) + 1, true),
        (44_100, 963_379, false),
        (44_100, 963_380, true),
    ] {
        let f = Fixture::new(rate, count, 17);
        let mut library = Library::<()>::new(Checked::default());
        library.want_for(&f.project(), Some(&f.song), 48_000, [f.file.id].into());
        done(&mut library);
        let Some(Reading::Ready(sound)) = library.reading_file(&f.file) else {
            panic!("missing sound")
        };
        assert_eq!(sound.whole().is_none(), is_long, "{count} at {rate}");
        let wanted = library.preview(&f.file, Some(&f.song), 48_000);
        let original = wanted.unwrap().expect("it is in the same file");
        assert_eq!((original.rate(), original.length()), (rate, count));
        let mut some = vec![[9.0; 2]; 20_000];
        original.read(count - 20_000, &mut some, Patience::Endless);
        same(&some, &f.frames[count - 20_000..]);
    }
}

/// So many others that are open, from a file that is as short as can be.
fn others(count: usize, pages: &Pages) -> Vec<Sound> {
    let file = sound::write(48_000, &[[0.5; 2]; 8]);
    let another = |_| {
        let length = file.len() as u64;
        Sound::long(Box::new(Cursor::new(file.clone())), length, 48_000, pages)
    };
    let others: Result<_, _> = (0..count).map(another).collect();
    others.expect("there is room")
}

#[test]
fn a_sound_that_no_clip_plays_any_more_keeps_no_other_out() {
    let (old, new) = (
        Fixture::new(48_000, (1 << 20) + 1, 17),
        Fixture::new(48_000, (1 << 20) + 1, 18),
    );
    let mut library = Library::<()>::new(Checked::default());
    library.want(&old.project(), Some(&old.song), 48_000);
    done(&mut library);
    // As long as there is room it stays, so that Undo has it at once.
    library.want(&Project::default(), None, 48_000);
    assert!(library.reading_file(&old.file).is_some());

    let _others = others(Pages::FILES - 1, &library.disk.pages);
    assert!(library.disk.pages.is_full());
    library.want(&new.project(), Some(&new.song), 48_000);
    done(&mut library);
    assert!(library.reading_file(&old.file).is_none());
    let read = library.reading_file(&new.file);
    assert!(matches!(read, Some(Reading::Ready(_))), "{read:?}");
    // One that is played stays, whoever else wants to come in.
    library.want(&new.project(), Some(&new.song), 48_000);
    assert!(library.reading_file(&new.file).is_some());
}

#[test]
fn one_that_has_failed_unnoticed_is_read_again_when_the_song_starts() {
    let f = Fixture::new(48_000, (1 << 20) + 1, 17);
    let mut library = Library::<()>::new(Checked::default());
    let read = |library: &mut Library<()>| {
        library.look_again();
        library.want(&f.project(), Some(&f.song), 48_000);
        done(library);
        match library.reading_file(&f.file) {
            Some(Reading::Ready(sound)) => Some(sound.clone()),
            _ => None,
        }
    };
    let sound = read(&mut library).expect("it is there");
    // Somebody writes the same once more, which can't be told from a change.
    let bytes = sound::write(48_000, &f.frames);
    fs::write(&f.path, &bytes).expect("there is room");
    let file = fs::File::options()
        .write(true)
        .open(&f.path)
        .expect("a file");
    file.set_modified(SystemTime::now() + Duration::from_secs(60))
        .expect("its own file");
    sound.read(500_000, &mut [[0.0; 2]; 9], Patience::Endless);
    assert!(sound.trouble().is_some());

    // Nobody has looked since then.
    let again = read(&mut library).expect("it is there again");
    assert!(again.id() != sound.id() && again.trouble().is_none());
    let mut some = [[9.0; 2]; 9];
    again.read(500_000, &mut some, Patience::Endless);
    same(&some, &f.frames[500_000..500_009]);
}
