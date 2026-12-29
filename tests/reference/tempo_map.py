"""Walk through songs whose tempo changes, and note where every frame is.

A playhead moves along the tempo as it was written, in exact fractions of a
frame. It knows nothing of how the engine finds its way, and shares no formula
with it: it goes from one change to the next and adds up what it passed. The one
number that has no exact fraction is when a ramp gets to a loop's end, or how
fast it is at a loop's start. Those are good to 200 bits.

tempo_map.json holds what it finds, and a Rust test compares. Neither may ever
import the engine.

Usage: python3 tests/reference/tempo_map.py [--write]
"""

import json
import pathlib
import sys
from collections.abc import Iterable, Iterator, Sequence
from copy import copy
from fractions import Fraction
from math import ceil, floor, isqrt
from random import Random
from typing import Self, TypedDict

if not __debug__:
    sys.exit("run without -O: optimised Python skips every check")

KEPT = pathlib.Path(__file__).with_name("tempo_map.json")
# What docs/timing.md lays down: a speed is a whole number of these to the BPM,
# and a frame's beat is rounded down to what the slowest of them covers in one.
SPEEDS = 1_008_000
HOLD, RAMP = 0, 1


Number = int | Fraction
Points = Sequence[tuple[Number, Number, int]]
Exact = list[tuple[Fraction, Fraction, int]]
Loop = tuple[Number, Number]
Span = tuple[Fraction, Fraction]
Rows = list[list[int]]


class Example(TypedDict):
    name: str
    rate: int
    loop: list[int]
    points: Rows
    places: Rows
    frames: Rows


def root(square: Fraction) -> Fraction:
    """The square root, rounded down to 200 bits after the point."""
    top, bottom = square.numerator, square.denominator
    return Fraction(isqrt(top * bottom << 400), bottom << 200)


class Playhead:
    def __init__(self, rate: int, points: Exact, loop: Span | None = None) -> None:
        self.grain = Fraction(1, 60 * SPEEDS * rate)
        self.points: list[tuple[Fraction, Fraction, bool]] = []
        for index, (beat, bpm, shape) in enumerate(points):
            speed = Fraction(bpm) / (60 * rate)
            after = points[index + 1] if index + 1 < len(points) else None
            ramps = shape == RAMP and after is not None and after[1] != points[index][1]
            # A point that changes nothing is not there.
            held = self.points and not self.points[-1][2] and self.points[-1][1] == speed
            if ramps or not held:
                self.points.append((Fraction(beat), speed, ramps))
        self.loop, self.passes = loop, 0
        # How early the engine may be by now, in frames. It only sets the slack.
        self.early = 0.0
        self.jump(Fraction(0))

    def jump(self, place: Fraction) -> None:
        """Go to a place in the song. Of several points there, the last holds."""
        self.place = self.since = place
        self.at = max(i for i, point in enumerate(self.points) if point[0] <= place)
        beat, self.speed, ramps = self.points[self.at]
        self.bend = Fraction(0)
        if ramps:
            then, arrives, _ = self.points[self.at + 1]
            if then > beat:
                self.bend = (arrives**2 - self.speed**2) / (2 * (then - beat))
                if place > beat:
                    self.speed = root(self.speed**2 + 2 * self.bend * (place - beat))

    def edge(self) -> tuple[Fraction | None, bool]:
        """The next beat where something changes, if any."""
        after = self.points[self.at + 1][0] if self.at + 1 < len(self.points) else None
        if self.loop is not None and (after is None or self.loop[1] <= after):
            return self.loop[1], True
        return after, False

    def until(self, beat: Fraction) -> Fraction:
        """How many frames away a beat is, at the tempo that holds here."""
        if not self.bend:
            return (beat - self.place) / self.speed
        return (root(self.speed**2 + 2 * self.bend * (beat - self.place)) - self.speed) / self.bend

    def to_edge(self) -> Fraction | None:
        """How many frames away the next change is, or None if none is left."""
        beat, wraps = self.edge()
        if beat is None:
            return None
        if self.bend and not wraps:
            return (self.points[self.at + 1][1] - self.speed) / self.bend
        return self.until(beat)

    def cross(self) -> Fraction:
        """Go right to the next change, and past it."""
        needs, (beat, wraps) = self.to_edge(), self.edge()
        assert needs is not None and beat is not None, "no edge left to cross"
        self.early += 2.0**-64
        if self.bend:
            arrives = self.speed + self.bend * needs
            self.early += float(needs + 2) ** 2 * 2.0**-64 * float(self.grain / arrives)
        self.passes += wraps
        if wraps:
            assert self.loop is not None
            beat = self.loop[0]
        self.jump(beat)
        return needs

    def move(self, frames: Number) -> Self:
        frames = Fraction(frames)
        while (needs := self.to_edge()) is not None and needs <= frames:
            frames -= self.cross()
        self.place += self.speed * frames + self.bend * frames**2 / 2
        self.speed += self.bend * frames
        return self

    def rounded(self) -> Fraction:
        """The beat of this frame, down to a whole grain since the last change."""
        return self.since + floor((self.place - self.since) / self.grain) * self.grain

    def slack(self, frames: int) -> int:
        """How many grains further the engine may say it is after `frames`."""
        ahead = float(self.speed / self.grain) * self.early
        if self.bend:
            ahead += float(frames + 2) ** 2 * 2.0**-64
        # Below this, a difference would take a coincidence of one in a million.
        return 0 if ahead < 1e-6 else ceil(ahead)


def frames_of(rate: int, points: Exact, beats: Iterable[Number]) -> Rows:
    """The first frame whose beat is each of these or later, in order."""
    head, time = Playhead(rate, points), Fraction(0)
    found: Rows = []
    for beat in sorted(Fraction(n) for n in beats):
        if beat < 0:
            found.append([*pair(beat), ceil(beat * 60 * rate / points[0][1])])
            continue
        while (edge := head.edge()[0]) is not None and edge <= beat:
            time += head.cross()
        # A frame before this moment has not got there. What this one says is
        # rounded down, so it can still be a hair short.
        frame = ceil(time + head.until(beat))
        while copy(head).move(frame - time).rounded() < beat:
            frame += 1
        found.append([*pair(beat), frame])
    return found


def pair(number: Fraction) -> list[int]:
    return [number.numerator, number.denominator]


def exact(points: Points) -> Exact:
    return [(Fraction(beat), Fraction(speed), shape) for beat, speed, shape in points]


def song(
    name: str, rate: int, points: Points, frames: Iterable[int], beats: Iterable[Number] = ()
) -> Example:
    """Some frames far apart, with the speed there, and the frames of some beats."""
    points = exact(points)
    head, at = Playhead(rate, points), 0
    places: Rows = []
    for frame in sorted(set(frames)):
        if frame < 0:
            # What comes before the song goes at the speed it begins with.
            place, speed, slack = points[0][1] * frame / (60 * rate), points[0][1], 0
        else:
            head.move(frame - at)
            at = frame
            speed = Fraction(floor(head.speed * 60 * rate * SPEEDS + Fraction(1, 2)), SPEEDS)
            place, slack = head.rounded(), head.slack(frame)
        places.append([frame, *pair(place), *pair(speed), slack])
    example = kept(name, rate, points, None, places)
    example["frames"] = frames_of(rate, points, beats)
    return example


def walk(name: str, rate: int, points: Points, frames: int, loop: Loop | None = None) -> Example:
    """Every frame in turn, and nothing but steps of one frame."""
    points = exact(points)
    if loop is not None:
        loop = (Fraction(loop[0]), Fraction(loop[1]))
    head = Playhead(rate, points, loop)
    places: Rows = []
    for frame in range(frames):
        places.append([frame, *pair(head.rounded()), head.passes, head.slack(frame)])
        before = (head.passes, head.place)
        head.move(1)
        assert (head.passes, head.place) > before, "the song never stands still"
    return kept(name, rate, points, loop, places)


def passes(name: str, rate: int, points: Points, loop: Loop, numbers: Iterable[int]) -> Example:
    """The last frame before some passes and the first of them, however far apart."""
    points, loop = exact(points), (Fraction(loop[0]), Fraction(loop[1]))
    head = Playhead(rate, points, loop)
    places: Rows = []
    # Where the playhead is: a whole frame, and a part of one after a change.
    time = Fraction(0)
    for number in numbers:
        while head.passes < number:
            time += head.cross()
        first = ceil(time)
        # Back to the frame before, with a playhead that only just gets there.
        for frame in (first - 1, first):
            there = Playhead(rate, points, loop)
            before = Fraction(0)
            while there.passes < number - 1:
                before += there.cross()
            there.move(frame - before)
            assert there.passes == number - (frame < first)
            places.append([frame, *pair(there.rounded()), there.passes, there.slack(0)])
    return kept(name, rate, points, loop, places)


def kept(name: str, rate: int, points: Exact, loop: Span | None, places: Rows) -> Example:
    return {
        "name": name,
        "rate": rate,
        "loop": [*pair(loop[0]), *pair(loop[1])] if loop is not None else [],
        "points": [[*pair(beat), *pair(speed), shape] for beat, speed, shape in points],
        "places": places,
        "frames": [],
    }


def around(*frames: int) -> list[int]:
    return [frame + by for frame in frames for by in (-1, 0, 1)]


def crowd(rng: Random, count: int) -> Exact:
    """Points from a sixteenth to two bars apart, with ramps between a third."""
    beat = Fraction(0)
    points: Exact = []
    for _ in range(count):
        speed = Fraction(rng.randint(60_000, 180_000), 1_000)
        points.append((beat, speed, RAMP if rng.random() < 0.3 else HOLD))
        beat += Fraction(rng.randint(1, 96), 12)
    return points


def cases() -> Iterator[Example]:
    third, odd = Fraction(400, 3), Fraction(4, 7)
    sudden = [(0, 120, HOLD), (4, 174, HOLD), (Fraction(19, 2), Fraction(175, 2), HOLD)]
    up = [(0, 120, HOLD), (4, 120, RAMP), (20, 140, HOLD)]
    down = [(0, 174, RAMP), (12, 60, RAMP), (13, 999, RAMP), (40, 1, HOLD)]
    flat = [(0, 120, RAMP), (64, Fraction(120_001, 1_000), RAMP), (128, 120, HOLD)]
    sevenths = [(0, third, HOLD), (odd, 100, RAMP), (Fraction(37, 13), third, HOLD), (5, 90, HOLD)]
    near = Fraction(1, 65_536)
    crowded = [(0, 120, HOLD), (1, 60, RAMP), (1 + near, 999, HOLD), (1 + 2 * near, 1, RAMP)]
    crowded += [(1 + 3 * near, 300, RAMP), (1 + 40 * near, 20, HOLD), (1 + 41 * near, 120, HOLD)]
    twice = [(0, 100, RAMP), (8, 200, HOLD), (8, 50, HOLD), (12, 50, HOLD), (16, 80, HOLD)]
    ends = [(0, 1, RAMP), (300_000, 999, RAMP), (599_000, 1, HOLD)]
    lone = [(0, 174, HOLD)]
    loops = [(0, 120, HOLD), (4, 140, RAMP), (8, 90, HOLD), (12, 120, HOLD)]
    rng = Random(174)
    many = crowd(rng, 1_000)
    beats = [Fraction(rng.randint(0, 4_000 * 96), 96) for _ in range(40)]
    yield song(
        "one tempo",
        48_000,
        lone,
        [-48_000, 0, 13, 66_207, 1_920_000, 1_728_000_000],
        [-1, 0, 1, 4, 116, odd],
    )
    yield song(
        "sudden changes",
        48_000,
        sudden,
        around(0, 96_000, 187_034, 400_000),
        [4, 5, Fraction(19, 2), 10, 100],
    )
    yield song(
        "a ramp up",
        48_000,
        up,
        [*around(96_000, 450_461), 100_000, 200_000, 300_000],
        [4, 12, 20, 24, odd + 7],
    )
    yield song(
        "ramps down",
        44_100,
        down,
        [*around(0, 271_385), 100_000, 280_000, 5_000_000],
        [1, 6, 12, 13, 20, 40, 41],
    )
    yield song(
        "hardly a ramp",
        96_000,
        flat,
        [1, 1_000, 3_071_987, 3_072_000, 6_143_974, 9_000_000],
        [1, 63, 64, 65, 128],
    )
    yield song(
        "odd fractions",
        48_000,
        sevenths,
        [*around(12_342, 80_000), 200_000],
        [odd, 1, Fraction(37, 13), 5, 6],
    )
    yield song(
        "points between two frames",
        48_000,
        crowded,
        range(23_998, 24_030),
        [1 + near * n for n in range(43)],
    )
    yield song(
        "two points at once",
        48_000,
        twice,
        around(153_600, 384_000, 614_400),
        [7, 8, 9, 12, 16, 17],
    )
    yield song(
        "ten hours",
        192_000,
        ends,
        [10**9, 6_911_000_000, 6_912_000_000, 7 * 10**9, 13 * 10**9],
        [100_000, 300_000, 598_000, 599_000, 599_001],
    )
    yield song(
        "a thousand points", 96_000, many, [rng.randint(0, 180_000_000) for _ in range(60)], beats
    )
    yield walk("every frame of ramps", 50, down, 400)
    yield walk("every frame of a loop in one tempo", 40, lone, 200, (1, 4))
    yield walk("every frame of a loop with changes", 40, loops, 300, (2, 10))
    yield walk(
        "a loop from ramp to ramp", 40, [(0, 60, RAMP), (4, 240, RAMP), (8, 60, HOLD)], 200, (1, 6)
    )
    yield walk(
        "a loop inside a ramp", 40, [(0, 60, RAMP), (16, 240, HOLD)], 300, (Fraction(5, 2), 7)
    )
    yield walk(
        "a loop shorter than its changes",
        48,
        [(0, 240, RAMP), (2, 480, HOLD), (Fraction(9, 4), 60, HOLD)],
        200,
        (Fraction(1, 2), Fraction(17, 8)),
    )
    far = (1, 2, 3, 29, 1_000, 3_000)
    yield passes("three thousand passes in one tempo", 48_000, lone, (8, 12), far)
    yield passes("three thousand passes with changes", 48_000, loops, (2, 10), far)
    yield passes("three thousand passes that end as they began", 48_000, loops, (2, 14), far)
    there_and_back = [(0, 60, RAMP), (4, 240, RAMP), (8, 60, HOLD)]
    yield passes("three thousand passes from ramp to ramp", 44_100, there_and_back, (1, 6), far)
    yield passes(
        "three thousand passes between odd beats",
        44_100,
        there_and_back,
        (Fraction(16, 11), Fraction(75, 13)),
        far,
    )


def text(found: Sequence[Example]) -> str:
    """One line for each list of numbers, so that a change can be read."""
    lines = []
    for case in found:
        fields = [f'"{key}": {json.dumps(case[key])}' for key in ("name", "rate", "loop")]
        for key in ("points", "places", "frames"):
            rows = ",\n   ".join(json.dumps(row) for row in case[key])
            fields.append(f'"{key}": [\n   {rows}\n  ]' if rows else f'"{key}": []')
        lines.append(" {" + ",\n  ".join(fields) + "}")
    return "[\n" + ",\n".join(lines) + "\n]\n"


found = list(cases())
if "--write" in sys.argv:
    KEPT.write_text(text(found), encoding="utf-8")
assert KEPT.read_text(encoding="utf-8") == text(found), (
    "tempo_map.json is not what a playhead finds"
)
seen = sum(len(case["places"]) + len(case["frames"]) for case in found)
print(f"tempo-map: {len(found)} songs walked, {seen} places and frames agree")
