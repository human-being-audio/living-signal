use std::ptr;

use vst3::{
    ComPtr,
    Steinberg::{
        IBStream, IBStreamTrait, ISizeableStream, ISizeableStreamTrait, kInvalidArgument,
        kOutOfMemory, kResultOk, tresult,
    },
};

use super::{super::stream::MOST, Stream, holders, leaves_nothing};

// From `IBStream::IStreamSeekMode`.
const SET: i32 = 0;
const CURRENT: i32 = 1;
const END: i32 = 2;

const LIMIT: i64 = 268_435_456;

/// What a plugin can do with a stream.
struct Plugin(ComPtr<IBStream>);

impl Plugin {
    /// Ask for some bytes, and return what came.
    fn read(&self, count: usize) -> Vec<u8> {
        let mut room = vec![0xEE; count];
        let mut done = -1;
        let asked = i32::try_from(count).unwrap();
        // SAFETY: there is room for as many.
        let went = unsafe { self.0.read(room.as_mut_ptr().cast(), asked, &raw mut done) };
        assert_eq!(went, kResultOk);
        let done = usize::try_from(done).unwrap();
        assert!(room[done..].iter().all(|&byte| byte == 0xEE), "untouched");
        room.truncate(done);
        room
    }

    fn write(&self, bytes: &[u8]) -> (tresult, i32) {
        let mut done = -1;
        let count = i32::try_from(bytes.len()).unwrap();
        let from = bytes.as_ptr().cast_mut().cast();
        // SAFETY: there are as many bytes, and it only reads them.
        let went = unsafe { self.0.write(from, count, &raw mut done) };
        (went, done)
    }

    /// Where it says it is after going there, unless it won't.
    fn seek(&self, by: i64, mode: i32) -> Result<i64, tresult> {
        let mut now = -1;
        // SAFETY: there is room for the answer.
        match unsafe { self.0.seek(by, mode, &raw mut now) } {
            went if went == kResultOk => {
                assert_eq!(now, self.tell());
                Ok(now)
            }
            why => Err(why),
        }
    }

    fn tell(&self) -> i64 {
        let mut at = -1;
        // SAFETY: there is room for the answer.
        assert_eq!(unsafe { self.0.tell(&raw mut at) }, kResultOk);
        at
    }

    fn sized(&self) -> ComPtr<ISizeableStream> {
        self.0.cast().unwrap()
    }

    fn size(&self) -> i64 {
        let mut size = -1;
        // SAFETY: there is room for the answer.
        let went = unsafe { self.sized().getStreamSize(&raw mut size) };
        assert_eq!(went, kResultOk);
        size
    }

    fn resize(&self, size: i64) -> tresult {
        // SAFETY: it takes any number.
        unsafe { self.sized().setStreamSize(size) }
    }
}

fn streams(bytes: &[u8]) -> (vst3::ComWrapper<Stream>, Plugin) {
    let ours = Stream::new(bytes.to_vec());
    let theirs = Plugin(ours.to_com_ptr().unwrap());
    (ours, theirs)
}

#[test]
fn it_is_read_from_the_start_until_there_is_nothing_left() {
    let (ours, theirs) = streams(b"abcdef");
    assert_eq!(theirs.tell(), 0);
    assert_eq!(theirs.read(4), b"abcd");
    assert_eq!(theirs.read(0), b"");
    assert_eq!(theirs.tell(), 4);
    assert_eq!(theirs.read(4), b"ef", "less than it asked for");
    assert_eq!(theirs.read(4), b"");
    assert_eq!(theirs.tell(), 6);
    assert_eq!(ours.take(), b"abcdef", "reading takes nothing away");
    assert_eq!((ours.take(), theirs.tell()), (vec![], 0));

    let (_ours, theirs) = streams(b"");
    assert_eq!(theirs.read(4), b"");
}

#[test]
fn it_is_written_over_and_grows() {
    let (ours, theirs) = streams(b"abcdef");
    assert_eq!(theirs.seek(2, SET), Ok(2));
    assert_eq!(theirs.write(b"XY"), (kResultOk, 2));
    assert_eq!((theirs.tell(), theirs.size()), (4, 6));
    assert_eq!(theirs.write(b"1234"), (kResultOk, 4), "over the end");
    assert_eq!((theirs.tell(), theirs.size()), (8, 8));
    assert_eq!(theirs.seek(3, END), Ok(11));
    assert_eq!(theirs.size(), 8, "going there does not make it longer");
    assert_eq!(theirs.write(b""), (kResultOk, 0));
    assert_eq!(theirs.size(), 8, "nor does writing nothing");
    assert_eq!(theirs.write(b"Z"), (kResultOk, 1));
    assert_eq!(ours.take(), b"abXY1234\0\0\0Z");
    assert_eq!(theirs.write(b"new"), (kResultOk, 3));
    assert_eq!(ours.take(), b"new", "it starts over after that");
}

#[test]
fn it_goes_wherever_that_makes_sense() {
    let (_ours, theirs) = streams(b"abcdef");
    assert_eq!(theirs.seek(4, SET), Ok(4));
    assert_eq!(theirs.seek(-3, CURRENT), Ok(1));
    assert_eq!(theirs.seek(2, CURRENT), Ok(3));
    assert_eq!(theirs.read(1), b"d");
    assert_eq!(theirs.seek(-1, END), Ok(5));
    assert_eq!(theirs.read(9), b"f");
    assert_eq!(theirs.seek(0, END), Ok(6));
    assert_eq!(theirs.seek(-6, END), Ok(0));

    assert_eq!(theirs.seek(3, SET), Ok(3));
    for (by, mode) in [
        (-1, SET),
        (-4, CURRENT),
        (-7, END),
        (i64::MIN, SET),
        (i64::MIN, CURRENT),
        (i64::MIN, END),
        (i64::MAX, CURRENT),
        (i64::MAX, END),
        (0, 3),
        (0, -1),
    ] {
        assert_eq!(theirs.seek(by, mode), Err(kInvalidArgument), "{by}, {mode}");
        assert_eq!(theirs.tell(), 3, "it stays");
    }

    assert_eq!(theirs.seek(100, SET), Ok(100));
    assert_eq!(theirs.read(1), b"");
    assert_eq!(theirs.tell(), 6, "reading goes back to the end");
    assert_eq!(theirs.seek(i64::MAX, SET), Ok(i64::MAX));
    assert_eq!(theirs.write(b"no"), (kOutOfMemory, 0));
    assert_eq!(theirs.read(1), b"");
}

#[test]
fn a_plugin_does_not_have_to_ask_how_it_went() {
    let (ours, Plugin(theirs)) = streams(b"abc");
    let (nowhere, mut room) = (ptr::null_mut(), [0_u8; 2]);
    let buffer = room.as_mut_ptr().cast();
    // SAFETY: there is room for two bytes, and the rest may be null.
    unsafe {
        assert_eq!(theirs.read(buffer, 2, nowhere), kResultOk);
        assert_eq!(theirs.write(buffer, 2, nowhere), kResultOk);
        assert_eq!(theirs.seek(1, SET, ptr::null_mut()), kResultOk);
        assert_eq!(theirs.read(buffer, 1, nowhere), kResultOk);
        assert_eq!(theirs.tell(ptr::null_mut()), kInvalidArgument);
        let sized = theirs.cast::<ISizeableStream>().unwrap();
        assert_eq!(sized.getStreamSize(ptr::null_mut()), kInvalidArgument);
    }
    assert_eq!((room, ours.take()), (*b"bb", b"abab".to_vec()));
}

#[test]
fn nonsense_changes_nothing() {
    let (ours, theirs) = streams(b"abc");
    let (mut room, nothing) = ([0_u8; 4], ptr::null_mut());
    let buffer = room.as_mut_ptr().cast();
    for (buffer, count, expected) in [
        (buffer, -1, kInvalidArgument),
        (buffer, i32::MIN, kInvalidArgument),
        (nothing, -1, kInvalidArgument),
        (nothing, 1, kInvalidArgument),
        // An empty list of bytes may well be null.
        (nothing, 0, kResultOk),
    ] {
        let mut done = [-1; 2];
        // SAFETY: none of these is anywhere to read or write.
        let went = unsafe {
            [
                theirs.0.read(buffer, count, &raw mut done[0]),
                theirs.0.write(buffer, count, &raw mut done[1]),
            ]
        };
        assert_eq!((went, done), ([expected; 2], [0; 2]), "{count}");
    }
    assert_eq!((theirs.tell(), ours.take()), (0, b"abc".to_vec()));
    assert_eq!(room, [0; 4]);
}

#[test]
fn it_can_be_made_longer_and_shorter() {
    let (ours, theirs) = streams(b"abcdef");
    assert_eq!(theirs.seek(4, SET), Ok(4));
    assert_eq!(theirs.resize(2), kResultOk);
    assert_eq!((theirs.size(), theirs.tell()), (2, 4));
    assert_eq!(theirs.resize(4), kResultOk);
    assert_eq!(theirs.resize(-1), kInvalidArgument);
    assert_eq!(theirs.resize(LIMIT + 1), kOutOfMemory);
    assert_eq!(theirs.resize(i64::MAX), kOutOfMemory);
    assert_eq!(ours.take(), b"ab\0\0");
}

#[test]
fn it_only_gets_so_long() {
    assert_eq!(i64::try_from(MOST), Ok(LIMIT));
    let (ours, theirs) = streams(b"abc");
    assert_eq!(theirs.seek(LIMIT - 1, SET), Ok(LIMIT - 1));
    assert_eq!(theirs.write(b"no"), (kOutOfMemory, 0));
    assert_eq!((theirs.tell(), theirs.size()), (LIMIT - 1, 3));
    assert_eq!(ours.take(), b"abc");
}

#[test]
#[cfg_attr(miri, ignore = "it is too long for that")]
fn it_can_be_as_long_as_it_gets() {
    let (ours, theirs) = streams(b"abc");
    assert_eq!(theirs.seek(LIMIT - 1, SET), Ok(LIMIT - 1));
    assert_eq!(theirs.write(b"y"), (kResultOk, 1));
    assert_eq!(theirs.write(b"n"), (kOutOfMemory, 0));
    assert_eq!(theirs.seek(0, SET), Ok(0));
    assert_eq!(
        theirs.write(b"A"),
        (kResultOk, 1),
        "there is still room inside"
    );
    let bytes = ours.take();
    assert_eq!((bytes.len(), bytes[0], bytes[MOST - 1]), (MOST, b'A', b'y'));
}

#[test]
fn it_is_there_until_nobody_holds_it() {
    leaves_nothing(|| {
        let (ours, Plugin(theirs)) = streams(b"abc");
        assert_eq!(holders(theirs.as_ptr()), 2);
        let sized = theirs.cast::<ISizeableStream>().unwrap();
        assert_eq!(holders(theirs.as_ptr()), 3);
        drop(ours);
        drop(theirs);
        assert_eq!(holders(sized.as_ptr()), 1);
        let theirs = Plugin(sized.cast().unwrap());
        assert_eq!(theirs.read(3), b"abc");
    });
}
