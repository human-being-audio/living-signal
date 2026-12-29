#!/usr/bin/env python3
"""Summarises evidence/*.frames, which the recorder reads off the display.
Columns: display time, green bar (host's own), red bar (plugin's), whether any pixel changed."""

import statistics as st
import sys
from itertools import pairwise
from pathlib import Path

for path in sys.argv[1:]:
    with Path(path).open(encoding="utf-8") as source:
        rows = [tuple(map(float, line.split())) for line in source if len(line.split()) == 4]
    name = Path(path).name
    if len(rows) < 3:
        print(f"{name:44s} picture stood still: {len(rows)} frames shown")
        continue
    gaps = [b[0] - a[0] for a, b in pairwise(rows)]
    refresh = st.median(gaps)
    # Only frames in the middle of the drag, where something should move on every frame.
    moving = [i for i, r in enumerate(rows) if r[3] and i]
    # The drag is the long stretch: start after the last pause of a quarter second.
    if len(moving) < 60:
        print(
            f"{name:44s} picture stood still: {len(rows)} frames shown, {len(moving)} of them new"
        )
        continue
    start = max(
        [b for a, b in pairwise(moving) if b - a > 15 and b < len(rows) * 0.5] or moving[:1]
    )
    lo, hi = start + 30, moving[-1] - 30
    part = rows[lo:hi]
    if len(moving) < 60 or len(part) < 60:
        print(
            f"{name:44s} picture stood still: {len(rows)} frames shown, {len(moving)} of them new"
        )
        continue
    span = part[-1][0] - part[0][0]
    changed = sum(r[3] for r in part) / span
    still = run = 0
    for r in part:
        run = 0 if r[3] else run + 1
        still = max(still, run)
    line = (
        f"{name:44s} {1 / refresh:.0f} Hz display, "
        f"{changed:.1f} new pictures a second, longest freeze {still} frames"
    )
    lag = []
    for a, b in pairwise(part):
        v = (b[1] - a[1]) / (b[0] - a[0])  # green bar's speed, points a second
        if (
            min(a[1], a[2], b[1], b[2]) > 20
            and max(a[1], a[2], b[1], b[2]) < 440
            and 200 < abs(v) < 700
        ):
            lag.append((b[1] - b[2]) / v)
    if lag:
        lag.sort()
        line += f"; plugin behind host by median {st.median(lag) * 1000:.1f} ms, "
        line += f"95th percentile {lag[int(len(lag) * 0.95)] * 1000:.1f} ms ({len(lag)} frames)"
    print(line)
