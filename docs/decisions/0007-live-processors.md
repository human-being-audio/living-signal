# 0007. Who can keep a live processor

**Implemented on 26 December 2026.** The audio thread runs each local
processor. Only offline rendering can lend the processor to another
thread. Independent plugins still work in parallel in their own processes.
Their time budget stays as in [Playing live](../timing.md#playing-live).

## Why the owner matters

An instrument has one history. Once a helper has started to change it,
the player cannot finish its work for it. A timeout loses either the
current block or the instrument's history. Waiting loses the whole mix
if the system pauses the helper.

**Measured in a simulation.** With four helpers and the desktop threshold
of 15%, a test instrument paused for 75 ms if a helper took it. Another
voice spent 0.5 ms doing its own work. The longest of 32 calls went from
77.27 ms to 0.54 ms. A buffer of 64 frames at 48 kHz lasts 1.33 ms. The
new test in `engine/src/live/tests.rs` checks ownership and event delivery
directly. It has no wall-clock threshold.

We revisited [the graph decision](0001-audio-graph.md). The job table is
ours. Leyline needs no change. At setup we give each local device one
node in the live graph. Only offline can we give it two nodes, one to
offer the work and one to collect the result. The same choice governs
ordering, wiring and the address that receives events. It holds for
both engines during an edit.

## What it costs

**Measured on an M2 Pro, release build, 48 kHz.** We timed five seconds
of stereo input and output twice in opposite orders. The clock advanced
by hand. Each song had one more track for monitoring. We kept the same
lead, warm-up and devices. For the last column we also changed Drive to
sum the four interpolation phases side by side and process identical
channels once until they differ. Each column shows the median share
of the interval between callbacks. Lower is better.

| Song | Frames | Four helpers | Audio thread alone | With faster Drive |
| --- | ---: | ---: | ---: | ---: |
| Crowd | 32 | 21.3% | 19.1% | 18.0% |
| Crowd | 64 | 11.6% | 13.8% | 12.9% |
| Crowd | 256 | 5.1% | 9.8% | 8.8% |
| Crowd, eight drives oversampling | 32 | 21.0% | 38.7% | 24.4% |
| Crowd, eight drives oversampling | 64 | 13.0% | 33.4% | 19.3% |
| Crowd, eight drives oversampling | 256 | 8.9% | 29.4% | 16.1% |

**Tested.** Each of 256 captures matched the others of the same song
and buffer size byte for byte. This included the old table with no
helpers, the small Jam and a doubled Crowd. The host became very busy.
Every version missed deadlines on the doubled song. These results
establish neither a safe buffer size nor a track limit.

The [buffers example](../proposals/monitoring.md) times the current
callback including the final output guard. For a separate check we
alternated `crowd` and `drive` five times on the same machine. The
table counts calls that took longer than their interval. A driver can
buffer work or cause a gap of its own. No audio device was open.

| Frames | Calls per song | Late in Crowd | Late with eight drives |
| ---: | ---: | ---: | ---: |
| 32 | 37,500 | 0 | 6 |
| 64 | 18,750 | 0 | 29 |
| 128 | 9,375 | 0 | 11 |
| 256 | 4,690 | 0 | 3 |
| 512 | 2,345 | 0 | 0 |
| 1,024 | 1,175 | 0 | 0 |

## When to share live work again

A helper may be late. The player would need its own copy of the state
and enough time to finish without that helper. The winner must publish
each event, meter and change of state just once. Test by stopping the
helper before and after it takes the work. Compare the cost of copying
and running the spare calculation with doing the work here in the first
place. Keep sharing work offline in the meantime.
