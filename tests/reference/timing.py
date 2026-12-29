"""Independent arithmetic checks for the timing example."""

import sys
from fractions import Fraction
from random import Random

if not __debug__:
    sys.exit("run without -O: optimised Python skips every check")

RATE, BPM, LOOP = 48_000, 174, 48_000
Q = 48_013  # occurrence, 13 frames after wrap
# Manually derived from the diagram in the table. No graph compiler here.
want = {"source": 48013, "join": 48270, "control": 54157, "sink": 54188}
assert want["join"] == Q + 257
assert want["join"] + 5887 == want["control"] == Q + 6144
assert want["control"] + 31 == want["sink"]
assert (48010 - 257) % LOOP == 47753
assert (48257 - 257) % LOOP == 0


def beat(q: int) -> Fraction:
    return Fraction((q % LOOP) * BPM, RATE * 60)


phase = beat(Q) % 1
assert phase != beat(want["control"]) % 1
assert Fraction(6144 * 1000, RATE) == 128
assert Fraction(6144 * BPM * 4, RATE * 60) == Fraction(928, 625)


# One output frame for each tagged input impulse. The two branches carry
# +1 and -1. A separate positive tap catches the "both missing" false pass.
def impulses(a: int, b: int) -> dict[int, int]:
    out = {}
    for pos, value in ((a, 1), (b, -1)):
        out[pos] = out.get(pos, 0) + value
    return {k: v for k, v in out.items() if v}


assert not impulses(Q + 257, Q + 257)
assert impulses(Q + 257, Q + 258) == {48270: 1, 48271: -1}


def check_blocks(width: int | None) -> None:
    rng = Random(174)
    found = []
    start = 0
    while start <= want["sink"]:
        n = width or rng.randint(1, 1024)
        for name, target in want.items():
            if start <= target < start + n:
                found.append((name, start, target - start))
        start += n
    assert [(name, b + k) for name, b, k in found] == list(want.items())
    if width == 128:
        assert [k for _, _, k in found] == [13, 14, 13, 44]


for size in (1, 16, 32, 64, 127, 128, 256, 512, 1024, None):
    check_blocks(size)

# Separate launch example. Times use one common presentation-frame origin.
bar = 96_000  # 4/4, 120 BPM, 48 kHz
first_editable = bar - 200
leads = (257, 0)
earliest = max(first_editable + lead for lead in leads)
committed = ((earliest + bar - 1) // bar) * bar
assert earliest == 96057 and committed == 192000
print(want, "quarter-note phase", phase, "scene", committed)
