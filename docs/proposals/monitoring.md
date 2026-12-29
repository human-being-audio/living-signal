# Hearing an input through a track

Choose an input and turn on `Monitor` to play through the track's effects.
It joins the sound after the instrument. Clips keep playing, so a guitarist
can play over a take. The mix, sends, sidechains and meters hear both.
The input meter and the recording still get just what came in. Capture has
the timing of the playing, even when the player heard it late. An export
has no live input.

Monitoring starts off. It belongs to a track on this computer while the
project is open. A song can't ask for it. Choosing another input or losing
one turns it off. It works at rest too. Show it in both views, and show
how long the way through the computer and the track takes in milliseconds.
Name a device that accounts for much of it. The estimate depends on what
the hardware reports. Only a cable test could check that.

Undo of a deleted track restores its choice and opens the input again.
When the monitor is on, headphones show beside the input. The transport
shows the longest input delay. Its list gives all of them. A device counts
as a large part if it takes at least a quarter of that delay.

## Choosing a buffer

With the song stopped, open `Latency` or `Monitor` in the transport.
The first request is 256 frames. Try a smaller one on the busiest part of
the song. If the deadline or dropout counts rise, go up a step. They start
over with each output stream. A missed deadline means filling the output
took at least as long as playing it. A dropout here is a gap the output
driver reported. Some drivers report none even when a gap was audible.

Ask both sides for the same size. Use the nearest end of a device's range
when the choice lies outside it. With no known range, use the device default.
On macOS the size can apply to the whole device, including other programs.
`Output` shows the last callback, even when the driver varies it.
Its duration is only one part of the monitor delay.

Give the last recording time to finish after Stop. Fade out and reopen
the streams. Keep the tracks that were listening and begin measuring
their delay again. If the output fails before the first callback, tell the
musician and try the previous size once. On a normal quit remember the
last request that produced an output callback. Never store the input.

## Choosing an audio output

`Audio output` is in the same panel. `System output` is whatever the computer
has chosen, on its first two channels. If that changes while the song is
stopped, the next key or start goes there. During a song it stops, and says why.

Any other output is opened by its id, so a change in the settings of the
computer leaves it alone. Choose two of its channels. The others get silence.
A single last channel gets both sides in one.

A new output is opened the way a new buffer is. If it doesn't start, the one
before is tried once. An output with another sample rate gets a new engine at
that rate. If it disappears during a song, the song stops and the take is kept.
The next start uses the system output and says which one it couldn't find.
The choice stays, and is used by the first opening that finds it again.

It is remembered beside the buffer once it was heard itself. The system output
standing in for it doesn't count. The file is called `Output`.

**Tested** with simulated outputs. **Unknown** with real ones: opening them,
unplugging them, their channels beyond the first two, and a change in the
settings of the computer.

## Wait before the track

A long lookahead on one track used to hold up a guitar on another.
Keep the same moment at the speakers, but work backwards from there.
Let each device wait as long as it can before it plays. An input can now
join just in time. A slow return fed by the guitar still counts. Leave
export taps out of that walk. The compensation rule and its evidence
belong in [the contract](../timing.md).

## Two clocks

The input keeps about a second of samples by frame number, beside the
recorder. One writer and any number of readers share them through atomics.
The output tells the reader when the first frame of each stretch will be
heard. Match that against the arrival times of the input. Allow room for
the buffers and a short filter. Learn how much is needed as the callbacks
move past one another. Never try to win that room back during a performance.

Stay on whole frames when the clocks agree. Otherwise follow the difference
slowly, limiting how fast the pitch can change, and interpolate between
samples. A lost stretch of either clock calls for a fade to a new place.
A live source keeps the engine awake. During an edit the two engines share
it. There is no past to play to a new device. If the engine needs more
than real time, fade away and come back when it has caught up.

At 48 kHz the reader leaves 24 frames for the right half of a windowed
sinc filter and eight to spare. At 44.1 kHz it needs 42 for the filter to
fall away above 20 kHz. When reducing the rate, use a longer filter and
bring its cutoff down too. The coefficients are prepared off the audio
thread. Readers of one input can share them.

The clock follows the error in time and its integral, at about 0.1 Hz.
It stays on whole frames until the smoothed error exceeds one frame at
equal rates. That first frame of drift gives an initial estimate of the speed difference.
Leave room for a whole input callback to be late, even at 32 frames.
Correction and the growth of that reserve together can change the speed
by at most 1,000 parts in a million. If the reserve runs out, fade to a
new place. Neither this reader nor its clock feeds back into the tape.

## Feedback

Use headphones. A microphone near speakers can howl. When a loud, steady
tone lasts about a fifth of a second, briefly fade out the monitor. If the
input then drops by more than 6 dB, leave it off and say why. Otherwise
let it through and leave it alone until it dies away or gets 3 dB louder.
The test looks for at least −12 dBFS RMS with the peak within 4.5 dB.
Wait at least 100 ms, allowing for the path through the devices and
another 10 ms for the room. Measure the last 50 ms. Even a bad timestamp
cannot make the probe last longer than 1.25 seconds. This can mistake
a note that ends for feedback and can miss a howl. It never interrupts
the recording.

## Checking it

**Tested** with a stand-in sound card fed by hand and one that hears
itself. The tests cover whole samples, unequal rates, clock drift, jitter,
gaps, edits, changes of input and both views. With the same input and the
same start, the captured samples and exported mix and stem match with
monitoring off and on.
Real devices, their reported times and acoustic feedback remain untested.

### How much time a smaller buffer leaves

**Measured with simulated audio on an Apple M2 Pro.** Run these in a
release build. Neither opens a device.

```sh
cargo run --release -p desktop --example buffers
cargo run --release -p desktop --example buffers -- crowd
cargo run --release -p desktop --example buffers -- drive
```

Each run adds a monitored stereo track, plays five seconds at 48 kHz
and times the input and output callbacks together on one thread. The
clock advances by hand. Each input arrives just after the output for
the same moment. The monitor delay below includes the mix's soft
clipper. The counts are from five runs of the 64-track song with the
extra track. The smaller Jam song had no late calls at any size.

| Frames | Simulated monitor delay | Calls over budget | Calls timed |
| ---: | ---: | ---: | ---: |
| 32 | 1.98 ms | 7 | 37,500 |
| 64 | 2.65 ms | 0 | 18,750 |
| 128 | 3.98 ms | 0 | 9,375 |
| 256 | 6.65 ms | 0 | 4,690 |
| 512 | 11.98 ms | 0 | 2,345 |
| 1,024 | 22.65 ms | 0 | 1,175 |

The last command turns on oversampling in all eight Drive devices in
Crowd. See [live processors](../decisions/0007-live-processors.md) for
the cost of keeping them on one thread. The measurement leaves out
the window, the driver and the delays of the hardware. **Unknown**
which size will play without gaps on a given interface and project.
