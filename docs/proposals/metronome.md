# A metronome

**Status: built on 26 December 2026,** without a count-in. It belongs to the first step of the [order of work](../GOALS.md#order-of-work).

Somebody who records an input into an empty song has nothing to play to. `Metronome` in the transport, or `M`, clicks on every beat while a song plays. The first beat of a bar is an octave higher than the others and just as loud. A beat is that of the time signature, so 7/8 has seven eighths.

## Where the click joins

A beat has a frame in the song, and it is heard later: after the wait of the slowest route to the speakers, and after the time that a track nudged early needs. Both can change while the song plays. The contract says when anything is [heard](../timing.md#compensation), so the click goes by the same rule as the last thing that hears the song, the speakers.

The audio thread adds it to the finished sound, after the last device and after the fade from one set of devices to the next.

- **After the graph,** because everything in there is music. Capture, exports, stems, meters, scopes and the devices of the mix are all earlier. None of them has to be told to leave the click out.
- **After the fade,** because the old and the new devices agree on which moment is heard. The click needs only one of them and doesn't change when they do.
- **From the playhead that the devices follow,** because a second one could disagree with it after a loop, a tempo change or a stop.

An export has none of this. It never makes the part that clicks.

We rejected a track or a device that clicks. It would be one more source that every tap, solo and take has to know about, and turning it on would make a new set of devices.

## What a player notices

- **Turning it on** waits for the next beat. Turning it off lets a click that has begun ring out, which takes 25 ms. The song and its devices go on.
- **A start part way** clicks from the first beat at or after the start. What the speakers wait for before that is silent.
- **After Stop** it clicks until the end of the song is heard, like everything else.
- **In a loop shorter than a click,** a new click takes over from the last in 64 frames, so they never pile up.

## Whose setting it is

It is for whoever plays, on this computer, now. It isn't in the song, is no step to undo and doesn't make a song unsaved. It stays on through Stop, another song and another buffer size.

The program starts with it off. Nobody should be surprised by a click through the speakers of a stage. The program could remember it as it remembers the buffer size, if players ask for that.

A pad can't switch it yet. What a pad does is stored in the song, so that would change the format.

## How loud

It peaks 12 dB below full scale, and two at once would be 6 dB below. It can't reach full scale by itself. The level is fixed for now.

Together with a loud mix it can go over. Then the [last step before the sound card](../SECURITY.md#5-protect-ears-and-speakers) limits it, like any other sound, and the output counts it as over. The meter of the mix doesn't show that, because it measures the mix. The song and its export are unchanged.

**A microphone hears it.** If it comes out of speakers in the same room, it is on the recording, like the rest of the song. Use headphones.

## What is tested

Every expected frame is worked out by hand from the tempo, or by a playhead that the test moves one frame at a time.

- The frames of all beats at 174 BPM, in a ramp from 120 to 240, through 3/4, 7/8 and 2/2, in a loop that ends between two frames, with latency, with a nudged track and from the middle of a beat. Each at buffers of 32 to 1,024 frames, at 37 and at 2,500.
- Changes of tempo, time signature and loop on the way, and every small loop, in the timing package.
- The song with the click is the song without it plus the click alone, bit for bit.
- Clicks stay as they are, bit for bit, through 120 changes of devices that add latency, remove it or keep it. Some begin or ring during the fade.
- With it on and off, the levels, the scope of the mix, the captured song, the mix and every stem are the same.
- The audio thread doesn't touch the heap while it clicks, is turned on or off, or gets new devices.

**Unknown:** how it sounds through speakers. Nobody has listened to it yet, and its pitch and level are a guess. How far a player lands from the click depends on what the hardware [says about its delay](../timing.md#recording-an-input).

**A limit that was there before.** After an edit to the time signature, new devices are ready a moment before the edit counts. In that moment the clicks can already be those of the new bars.

## A count-in

It isn't part of this. It needs a stretch before the first frame of a run in which the song doesn't roll but beats count, at the tempo and time signature of the start. Still to be decided:

- What is heard and recorded in it. A recording already [begins a second early](../timing.md#recording-an-input), and Capture must not take the count for music.
- What the position shows, and what Stop, a launch or a jump does in it.
- What a plugin is told. Devices should not notice it at all.
