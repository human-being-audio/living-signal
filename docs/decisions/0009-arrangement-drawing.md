# 0009. Drawing a dense Arrangement

**Implemented on 26 December 2026.** Send each visible note to Rune
as a straight line with two ends. The old drawing code wrote each
note out as text and read the path back on every move. The new
[thumbnail](../../crates/desktop/src/arrangement/thumbnail.rs)
keeps the pitch, thickness, clipped edges and 200-note limit.
A placement remains one accessible option, even when it contains
a chord on every beat.

## Playing while editing

Run `cargo run --release -p desktop --example flow`. The
[example](../../crates/desktop/examples/flow.rs) plays 64 tracks
at 174 BPM and 48 kHz. It prepares 36,864 placed notes and 192
audio placements from eight synthetic stereo files before Play.
Take 16 warm-up frames. Then spend 96 frames on each action, eight
simulated seconds in total. A 1,400 by 900 window uses double
resolution. Advance the song by 6,400 samples every eight pictures.

Time each event and the following frame through the preparation
of drawing data. Check the accessible tree and the song outside
the timer. Drag four clips across four tracks and cancel. Check
the positions of all four, the selection among 768 placements
and the Undo history. Alternate left and right edits. Check the
result on every track. Zoom in by a factor of two and back at the
pointer. Scroll vertically. Time the simulated audio separately
in 256-frame blocks. Check that it plays and stays finite.

## Measurements

**Measured on a 12-core M2 Pro with 32 GiB.** Three runs of each
build, with the order reversed for the middle pair, on a quiet
computer. Base revision `0d4a6a8`. All times are milliseconds.
Each entry shows the median, the 95th percentile and the maximum.
Take the median of the three runs for each of the first two numbers
and the largest individual time for the last.

| Action | Text paths | Direct lines | Direct lines over budget |
|---|---|---|---|
| Play | 1.11 / 1.57 / 27.28 | 1.12 / 1.69 / 19.54 | 5 of 288 |
| Drag | 26.52 / 31.79 / 50.97 | 17.19 / 20.78 / 33.41 | 215 of 288 |
| Edit | 27.80 / 32.40 / 56.63 | 18.05 / 22.29 / 30.85 | 288 of 288 |
| Zoom | 35.65 / 39.86 / 115.56 | 23.94 / 28.41 / 41.79 | 288 of 288 |
| Scroll | 2.32 / 3.07 / 34.09 | 2.37 / 3.17 / 21.47 | 9 of 288 |
| Audio | 0.70 / 1.07 / 2.67 | 0.70 / 1.06 / 2.07 | 0 of 4,500 |

The targets are 16.67 ms for a picture and 5.33 ms for audio.
The 60 Hz goal remains open. Timing just the thumbnails in a
separate diagnostic run gave 9.58 ms and 1.10 ms at the median.
Peak process memory in the three direct runs was 233 to 250 MiB.
It can still grow during a session.

**Tested.** In 45 comparisons Rune produced the same 538,621
drawing instances byte for byte. The Arrangement and Crowd stills
at 1,160 by 640 also matched byte for byte in dark and light.

**Limits.** An additional run on the working checkout during other
work took up to 171 ms for a drag frame. Two of its 1,500 audio
blocks took more than their budget. The simulation runs the work
in sequence. It cannot tell how often a real audio callback would
miss its deadline. The graphics hardware, display and physical
input to paint time remain unmeasured.

## One grid and fewer redraws

Prepare the lines of the Arrangement once per view. Every lane
still has its own key and hit target. Reuse the link sign and
identical counts inside that view. A placement still owns its
name, selection handles and description. Skip the empty note
drawing for audio clips. An upcoming scene launch can move to a
later bar without a visible change in the Arrangement. Only the
Launcher needs to redraw for that. Keep announcing every bar.

**Measured in five pairs on the same M2 Pro.** The baseline here
already draws note lines directly. The second column of measurements
adds the shared grid and captions. The numbers are milliseconds from
input through the headless frame, median and 95th percentile over
480 pictures per gesture. Count frames above 16.67 ms on the right.

| Action | Direct lines | Shared grid and captions | Over budget |
|---|---:|---:|---:|
| Play | 1.14 / 1.68 | 1.09 / 1.54 | 7 → 0 |
| Drag | 17.62 / 22.16 | 13.52 / 17.64 | 414 → 37 |
| Edit | 18.60 / 22.91 | 14.27 / 17.96 | 480 → 70 |
| Zoom | 24.07 / 28.45 | 19.78 / 24.49 | 480 → 480 |
| Scroll | 2.36 / 3.18 | 2.19 / 2.90 | 15 → 5 |

The example also reports CPU time for the UI thread where the
operating system supplies it. Drag, Edit and Zoom took 13.52,
14.27 and 19.78 ms of CPU at the median with sharing. The longest
zoom took 124.07 ms elapsed. CPU time peaked at 99.53 ms in a
separate run. Two
of 7,500 simulated audio blocks ran long. The cause of those
spikes is unknown.

**Measured in another five pairs.** Ignoring the hidden Launcher
change removed six of 299 view commits per 480 frames. It saved
63 to 76 ms of UI thread time in eight simulated seconds. It
changed the 95th percentiles of drag, edit and zoom by less
than 2% each. Three blocks ran long in one run. Zoom at this
density remains above budget in every run.

**Tested.** The changes to the grid and captions preserved the
drawing data and accessible tree at 111 checkpoints after replacing run-specific IDs. The Launcher
change matched at another 49, including switches between views.
Keyboard and pointer switches showed the upcoming bars 2, 3 and 4
while the reader reported the current bars 1, 2 and 3.

## Draw notes when the clip is visible

Keep every clip in the keyboard order. Ask Rune to build its note
lines when it paints the clip. Hold [one version](../../crates/project/src/list.rs)
of that clip until then. A later edit can change the list without
changing the notes under an earlier caption. A clip owns the resize
cursor at both edges. One area in the middle gives the move cursor.
Use the same width for drawing and dragging, even on a tiny clip.

**Measured.** The first picture built 228 sets of note lines.
It used to build 576. On the same M2 Pro we ran four rounds with
the shared grid, then the new changes with either a copy of the
list of clip handles or a reference per placed MIDI clip. Vary
the order and use three sweeps each time. Here are the medians
of the four run medians and 95th percentiles in ms. The last
column counts pictures above 16.67 ms out of 384.

| Action | Shared grid | Draw on demand with one reference | Over budget |
|---|---:|---:|---:|
| Play | 1.14 / 1.51 | 1.09 / 1.42 | 0 to 0 |
| Drag | 14.36 / 17.61 | 12.45 / 15.85 | 45 to 17 |
| Edit | 14.55 / 17.47 | 13.41 / 16.83 | 62 to 22 |
| Zoom | 19.43 / 22.63 | 17.33 / 20.44 | 384 to 315 |
| Scroll | 2.26 / 2.95 | 2.18 / 2.81 | 2 to 1 |

Copying the list took 12.88, 13.63 and 17.55 ms for Drag,
Edit and Zoom. A single reference also avoids holding unused
clips during the next edit. Peak resident memory with that
choice ranged from 223 to 228 MiB. None of its 6,000 simulated
audio blocks exceeded 5.33 ms. The slowest drag took 63.81 ms.
Zoom is still over budget for most pictures.

**Tested.** At 61 checkpoints all 728,469 drawing records matched
the earlier code byte for byte. All 73,017 accessibility nodes
matched after replacing generated IDs. The [window test](../../crates/desktop/tests/window/clips.rs)
checks pointer targets, cursors and focus on linked placements.
The [sharing test](../../crates/project/tests/sharing.rs) edits
two clips while the view holds one. Only the held clip needed
a copy. Its old notes survived removal of the whole song.

## Keep unchanged MIDI lanes

Keep all the placements in the window's keyboard order and
accessibility tree. A trial that built only nearby rows left 240
of 768 options. The last clip was missing. Instead,
[reuse a whole lane](../../crates/desktop/src/arrangement/reuse.rs)
if nothing in it has changed. Keep a reference to each source
the last picture used. Compare it with the current clip without
visiting the notes. A write while the view holds the reference
makes a new copy.

Rune keeps the handlers as well as the picture. Check the track
index and every field of each placement, even a slip that leaves
its label alone. Check the grid, paint, playback, names and links.
Build selected, moving, growing and audio lanes afresh. Skip
checking for reuse when the width or scale changes. Evict the
lane drawings when leaving the Arrangement, changing tracks or
opening another song.

**Tested.** In a [64-track window](../../crates/desktop/src/arrangement/reuse_checks.rs),
a forced redraw used to rebuild 768 untouched placements. It now
builds none. Changing a single note rebuilds its lane. Returning
from the Launcher rebuilds all 768 once. The tests include a slip,
track removal, new names and a change of meter. Compare a reused
picture and its accessible tree with a forced rebuild.

A screen reader could focus the last clip while it remained
outside the 1,400 by 900 window at (1,716, 3,171). Focusing it
now brings it into view without changing the selection.
Choosing it also selects it. Tested through Rune's accessibility
actions. A physical screen reader remains untested.

**Measured.** Compare `da7c950` and lane reuse with the focus fix on
the same M2 Pro. Run `flow 3` four times each, alternating which goes
first. Here are the medians of run medians and 95th percentiles,
then the slowest picture in ms. Count frames over 16.67 ms out of
384 and simulated sound blocks over 5.33 ms out of 6,000.

| Action | Before | Reuse | Over budget |
|---|---|---|---|
| Play | 1.14 / 1.60 / 13.92 | 1.10 / 1.51 / 7.12 | 0 to 0 |
| Drag | 12.59 / 15.78 / 47.25 | 6.23 / 8.10 / 13.27 | 21 to 0 |
| Edit | 13.32 / 15.85 / 25.54 | 7.13 / 9.11 / 15.05 | 14 to 0 |
| Zoom | 17.24 / 21.41 / 76.23 | 17.80 / 20.69 / 29.61 | 307 to 355 |
| Scroll | 2.17 / 2.69 / 17.19 | 2.20 / 2.79 / 9.27 | 1 to 0 |
| Audio | 0.71 / 1.08 / 4.22 | 0.70 / 1.05 / 2.42 | 0 to 0 |

Drag and Edit were faster in each pair. Zoom was slower at the
median in each pair. It still builds every row. Peak resident
memory was 224 to 229 MiB before and 224 to 230 MiB after. Actual
input to display time and hardware audio deadlines remain unknown.

**Tested.** The first 59 of 61 checkpoints matched before and
after, including all 704,231 drawing records and the accessible
trees with generated IDs normalized. The last two were focus and
Enter on the distant clip. It moved to (1,272, 855) as intended.
All 20 stills matched byte for byte in the two themes, including
four with increased contrast.

**Measured during development.** Before adding focus reveal,
three runs with a counting allocator compared against `011aa52`.
The 768-placement mixed song allocated 3.79 MiB per forced
unchanged view, down from 10.02 MiB. Without explicit eviction
it held 6.07 MiB extra in the Launcher after eight switches.
With eviction that fell to 0.07 MiB. A larger song with 3,072
MIDI placements still held 7.20 MiB extra in the Arrangement.
These are medians of requested Rust heap bytes. They exclude
the graphics driver and allocator overhead.
