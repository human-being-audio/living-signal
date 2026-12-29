//! A place in a reading is an exact fraction of a frame of its file, and what lasts is a
//! fraction of a second. What is played is worked out here from those fractions alone, in
//! whole numbers and by the rules in the documents.

use project::{Cut, Reading};
use timing::Quarters;

use super::song;

const FILES: [u32; 7] = [8_000, 22_050, 44_099, 44_100, 48_000, 96_000, 192_000];
const EDITS: [u32; 6] = [11_025, 44_100, 47_999, 48_000, 88_200, 96_000];
const PLAYED: [u32; 6] = [8_000, 44_100, 48_000, 88_200, 96_000, 192_000];

/// A fraction in lowest terms, so that nothing is left of the rates that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Exact(u128, u128);

impl Exact {
    fn new(n: u128, d: u128) -> Self {
        let (mut a, mut b) = (n, d);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self(n / a, d / a)
    }

    /// The same place in a file of one rate, at another.
    fn at(self, rate: u32, file: u32) -> Self {
        Self::new(self.0 * u128::from(rate), self.1 * u128::from(file))
    }

    /// Half a frame counts as a whole one.
    fn nearest(self) -> u128 {
        (2 * self.0 + self.1) / (2 * self.1)
    }

    fn up(self) -> u128 {
        self.0.div_ceil(self.1)
    }
}

/// A reading that has an end or is changed in some way.
#[derive(Debug)]
struct Place {
    from: Exact,
    to: Option<Exact>,
    backwards: bool,
    speed: (u32, u32),
    fade_in: Exact,
    fade_out: Exact,
    advance: Exact,
}

/// The first and last frame that are played and the two fades.
type Heard = [u128; 4];

impl Place {
    fn edges(&self, (file, frames): (u32, u64), rate: u32) -> [u128; 2] {
        let whole = Exact::new(frames.into(), 1);
        let edges = |grid| {
            let end = whole.at(grid, file).up();
            let edge = |place: Exact| place.at(grid, file).nearest().min(end);
            // The end of the file is its last frame at every rate.
            let to = self.to.filter(|to| to.0 < whole.0 * to.1);
            [edge(self.from), to.map_or(end, edge)]
        };
        if self.speed == (1, 1) {
            return edges(rate);
        }
        // At another speed the edges are frames of the file. It is over when the next
        // frame to be played would be past the last of them.
        let [first, end] = edges(file);
        let (n, d) = self.speed;
        let step = Exact::new(
            u128::from(rate) * u128::from(d),
            u128::from(file) * u128::from(n),
        );
        [0, Exact::new((end - first) * step.0, step.1).up()]
    }

    /// Without what is over, by the frames that it has at a rate.
    fn left(&self, file: (u32, u64), rate: u32) -> [u128; 2] {
        let [first, end] = self.edges(file, rate);
        let gone = self.advance.at(rate, 1).nearest().min(end - first);
        if self.backwards && self.speed == (1, 1) {
            [first, end - gone]
        } else {
            [first + gone, end]
        }
    }

    /// `None` if nothing of the file is in it, whatever the rate is. At its own speed a
    /// window that is shorter than a frame of a low rate is only silent there.
    fn heard(&self, file: (u32, u64), rate: u32) -> Option<Heard> {
        let whole = Exact::new(file.1.into(), 1);
        let to = self.to.unwrap_or(whole);
        let is_before = |a: Exact, b: Exact| a.0 * b.1 < b.0 * a.1;
        if !is_before(self.from, to) || !is_before(self.from, whole) {
            return None;
        }
        // There has to be something of it at the file's own rate, which is where another
        // speed counts.
        let [first, end] = self.left(file, file.0);
        if first == end && (self.advance.0 > 0 || self.speed != (1, 1)) {
            return None;
        }
        let [first, end] = self.left(file, rate);
        let lasts = |fade: Exact, most: u128| fade.at(rate, 1).nearest().min(most);
        let fade_in = lasts(self.fade_in, end - first);
        let fade_out = lasts(self.fade_out, end - first - fade_in);
        Some([first, end, fade_in, fade_out])
    }

    /// In the words of a file.
    fn written(&self) -> serde_json::Value {
        let text = |place: Exact| format!("{}/{}", place.0, place.1);
        let mut reading = serde_json::json!({
            "from": text(self.from), "backwards": self.backwards,
            "speed": format!("{}/{}", self.speed.0, self.speed.1),
            "fade_in": text(self.fade_in), "fade_out": text(self.fade_out),
            "advance": text(self.advance),
        });
        if let Some(to) = self.to {
            reading["to"] = text(to).into();
        }
        reading
    }
}

/// The same numbers on every run and every computer.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit.max(1)
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[usize::try_from(self.below(of.len() as u64)).expect("a place in the list")]
    }

    /// Often a small one, where one frame matters, and sometimes hours.
    fn length(&mut self) -> u64 {
        let limit = self.one(&[9, 60, 60, 5_000, 1 << 24, 1 << 40]);
        1 + self.below(limit)
    }

    /// Something that lasts so many frames of some rate, often of the file's own.
    fn time(&mut self, file: u32, most: u64) -> Exact {
        let some = self.below(most + 2);
        let frames = self.one(&[0, 0, 1, some, some, most / 2, most]);
        let rate = self.one(&[file, 44_100, 48_000, 96_000]);
        Exact::new(frames.into(), rate.into())
    }

    /// On a frame of the rate of an edit, anywhere from just before a place to just behind
    /// the end of the file.
    fn place(&mut self, (file, frames): (u32, u64), after: Exact) -> Exact {
        let rate = u128::from(self.one(&EDITS));
        let count = |place: Exact| place.0 * rate / (place.1 * u128::from(file));
        let first = count(after);
        let room = count(Exact::new(frames.into(), 1)).saturating_sub(first);
        let room = u64::try_from(room + 2).expect("not so long");
        let at = first + u128::from(self.below(room));
        Exact::new(at * u128::from(file), rate)
    }

    fn reading(&mut self, file: (u32, u64)) -> Place {
        let start = Exact::new(0, 1);
        let from = if self.below(3) == 0 {
            Exact::new(self.below(file.1).into(), 1)
        } else {
            self.place(file, start)
        };
        let to = (self.below(3) > 0).then(|| self.place(file, from));
        let speed = self.one(&[(1, 1), (1, 1), (1, 2), (3, 2), (8_751, 10_000), (2, 1)]);
        let some = self.below(file.1);
        let advance = self.one(&[0, 0, 1, some]);
        Place {
            from,
            to,
            // One that only has a beginning is no window.
            backwards: to.is_none() || self.below(2) == 0,
            speed,
            fade_in: self.time(file.0, file.1),
            fade_out: self.time(file.0, file.1),
            advance: Exact::new(advance.into(), 48_000),
        }
    }
}

#[test]
fn what_a_reading_says_is_what_is_played() {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    // By itself and at another speed, and in each of them nothing or something.
    let mut seen = [[0; 2]; 2];
    for _ in 0..60_000 {
        let file = (dice.one(&FILES), dice.length());
        let place = dice.reading(file);
        let project = song(file);
        let mut written = place.written();
        written["sound"] = serde_json::json!(project.sounds[0].id);
        let reading: Reading = serde_json::from_value(written).expect("a reading");
        let cut = Cut {
            reading,
            offset: Quarters::ZERO,
            ..Cut::default()
        };
        for rate in PLAYED {
            let heard = project.cut(&cut, rate).map(|cut| {
                let window = cut.window().unwrap();
                let frames = [window.first, window.end, window.fade_in, window.fade_out];
                frames.map(|frame| u128::try_from(frame).unwrap())
            });
            let expected = place.heard(file, rate);
            assert_eq!(heard, expected, "{place:?} of {file:?} at {rate}");
            seen[usize::from(place.speed == (1, 1))][usize::from(heard.is_some())] += 1;
        }
    }
    assert!(seen.iter().flatten().all(|&n| n > 10_000), "{seen:?}");
}
