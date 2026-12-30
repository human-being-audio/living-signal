# Timing Contract

This is what "in time" means in Living Signal, precisely enough to test. Read it before touching the engine, the event mapper, launching, capture, plugin adapters, or any fixture or proof.

**Status, December 2026:** version 1. The contract, a solver-checked core, two independent references and two Rust engines exist: a plain one that serves as the reference, and a live one that runs on [Leyline](decisions/0001-audio-graph.md). Plugins of other makers play, but how exactly has only been checked with our own test plugin. Playing through a real sound card has been [measured](#playing-live) on one computer. [Obligations](#obligations) lists what is proven, what is only tested, and what is open.

## The rule

> In every accepted plan, all aligned inputs of a processor at a given render frame carry the same moment of the source. Transport and scheduled controls refer to that same moment. Every accepted event reaches each destination exactly once, on its specified frame, or is explicitly cancelled for a recorded reason.

It holds the same way for clips, the Arrangement, agents, previews, freeze and export.

## Scope of version 1

| Covered | Not covered yet, so the engine must refuse it |
|---|---|
| Finite graphs with no cycles | Feedback |
| One sample rate, whole-frame latency | Oversampling residue and fractional latency |
| Latency that is constant within an epoch | Latency changes without a new epoch |
| Devices that report their latency correctly | Unverified third-party latency |
| Tempo that holds, changes and ramps, and time signatures, with loops over any of it | Following a tempo from outside |
| Scheduled playback and [controller gestures after receipt](#playing-by-hand) | Travel from the physical key to the studio, and independent voices at one pitch on one track |
| Recorded inputs and live inputs from their entry into the track | Exact physical delay through a sound card or between unsynchronised clocks |

Refusing is part of the contract. An unsupported case never falls back to an approximation. The scope grows only when the evidence does.

## Terms

| Term | Type | Meaning |
|---|---|---|
| Render frame, `r` | `RenderFrame` | Index of an output frame within an epoch. It only increases. |
| Source occurrence, `q` | `Occurrence` | A unique frame of the unrolled source. A looped bar has a new occurrence on each pass. A source with no wait or latency emits `q` at `r = q`. |
| Song position | `Quarters` | An exact beat. It repeats when the song loops. |
| Project frame | `ProjectFrame` | The first frame at or after a song position. |
| Latency | `Latency` | Technical lag in frames, never negative. |
| Block offset | `BlockOffset` | A position inside one callback, from 0 to `n − 1`. |
| Epoch | `PlanEpoch` | A stretch of rendering under one unchanged plan. |

Each term is its own type with no implicit conversion. Mixing up two of them should fail to compile. The handoff calls the latency type `Delay`; here "delay" always means the effect.

**Conventions.** Everything counts from zero. Spans are half-open: `[start, end)` includes `start` and excludes `end`. Frames are signed 64-bit integers so pre-roll can be negative.

**Arithmetic.** Overflow, an index out of range or a buffer over budget rejects the plan, or stops the render with an error if it only shows up there. Nothing wraps, saturates or truncates.

**Rounding.** An event at an exact musical position lands on the first frame at or after it. A frame's own musical position is worked out from the last tempo change before it, never by adding up rounded beats. With one tempo it is exact. After a change it is the exact beat rounded down once, to a grain, of which a frame at 1 BPM holds 1,008,000. An event is therefore never early, always less than one frame late, and agrees with a device that finds the beat for itself from the transport.

## Compensation

`d` is a processor's own latency and `t` is any non-musical transfer latency on a connection.

```text
arrival(e) = output_latency(source of e) + t(e)
A(group)   = max(waits, all arrival(e) in the group)
pad(e)     = A(group) − arrival(e)
output     = A(group) + d
```

`A(v)` is how far behind the source the material reaching processor `v` is. It excludes the processor's own latency. A group is a set of inputs that must represent the same moment, such as an audio input, its sidechain and the notes that control it.

The floor `waits` is zero unless set. It counts like one more input from a silent source with that much transfer latency. The checker requires every arrival to match after padding, and at least one input with no padding or an exact match to the floor. It rejects anything earlier than the floor.

**Why this is enough.** A source at `q + waits` produces material labelled `q`. If each predecessor delivers that label on time, it reaches the group at `q + arrival(e)`, and padding moves it to exactly `q + A`. Every input then agrees, and the processor passes the label on at `q + A + d`. Working through the graph in dependency order extends this to every sink. The largest arrival is also the least possible, because padding can't be negative.

**Wait where it helps.** In a song, let `L(v)` be the longest path from the input of `v` to the speakers, counting each output and transfer on that path. The speakers have length zero. Work backwards in reverse dependency order. Set the floor of each node that reaches them to `total − L(v)`, where `total` is the maximum of the original floor plus `L` over those nodes. Leave the rest alone. Export taps never count as speakers.

For an edge of length `d + t` from `u` to `v`, `L(u) ≥ d + t + L(v)`. Thus the new floor at `u` plus that length is at most the new floor at `v`. By induction every arrival fits and every floor is reached exactly. No later start could fit the longest remaining path. The total is unchanged because that longest path had to fit before as well. This is a paper argument. **Tested** against a separate walk of every route on 2,000 graphs of up to nine nodes.

For example, a guitar feeds both the mix and a return that needs 48 frames. An unrelated synth needs 6,192. The guitar used to wait all 6,192 frames after it entered. Now it enters 6,144 frames later and waits only 48. At 48 kHz that cuts the wait after entry from 129 ms to 1 ms. A scheduled note still reaches the mix on exactly the same frame.

## What time a device sees

At render frame `r`, processor `v` gets the musical context of occurrence `r − A(v)`, looked up in recorded transport history.

Subtracting from the current playhead is wrong at a loop. With a loop of `[0, 48000)` and an input 257 frames late, render frame 48,010 still belongs to the previous pass and reads project frame 47,753. The new pass reaches that device at render frame 48,257. History has to cover the longest latency in the plan, and a block is split wherever a device's own delayed view crosses a loop or jump.

**Loops are musical, not a number of frames.** Each pass begins on the first frame at or after its exact beat, counted from where the song started. A bar at 174 BPM is 66,206.9 frames, so some passes last a frame longer than others. Repeating a whole number of frames instead would leave the Arrangement 5.6 ms behind the tempo, and behind any launched clip, after an hour. The fixture below can't show this, because its loop happens to be exactly 48,000 frames.

- If the song goes on at the same steady tempo, nothing happens at the end of a pass. The beats that were repeated are taken away, exactly.
- Otherwise the pass ends at a moment, usually between two frames. The rest of that frame is already played at the tempo of the loop's start. The next pass is counted from that moment, so no part of a frame is ever lost.
- A loop can start and end anywhere, also inside a ramp. It comes back to the speed that the ramp has there.

Every pass takes exactly the same time, which is rounded down once, when the loop is set. A million passes of eight bars at 120 BPM and 192 kHz, with a ramp all the way, are less than a ten-millionth of a frame early.

What is shown of a sound goes by the same time. A scope draws each frame at the beat that it belongs to, and behind a device that is so many frames late it draws what went in that much earlier. So the scopes along a chain are in time with each other without anybody lining them up.

- That holds in a ramp, and where the tempo or the time signature changes or a loop ends. What is still in a device then is drawn where it was when it went in. A device remembers the last 64 such changes for that, and before the oldest of them its scope goes on backwards at one speed.
- While the song is stopped there is no beat, so a scope goes on at the speed that the song had.

**Tested.** One click is in the column of its beat and in no other: on its track, in the mix, and behind devices that are 480, 4,096 and 20,000 frames late in one chain. A column is 1/192 of a bar. The click was put on frames from 15,000 before a change to 3,000 after it, in twelve songs with jumps, ramps, other time signatures and loops, in buffers of 480 frames, and of 1,024 and 37 in turns. The beats come from a playhead in the test, which is moved a frame at a time and is itself held against frames that were worked out on paper.

## Tempo changes

A tempo is a list of points. Each is on an exact beat and has a speed in quarter notes per minute, whatever the time signature. The first is on beat 0. From a point on, the speed holds, or it ramps to the speed of the next point.

- **A ramp is even in time.** The speed changes by the same amount on every frame. So a ramp lasts as long as its beats would at the mean of its two speeds.
- **A change happens on its beat, even between two frames.** What is left of that frame already goes at the new speed. The first frame at or after the beat is the first to have it.
- Several points can be on one beat. The last holds from there, and the first is what a ramp before them goes to.
- A point that changes nothing makes no difference to any frame, to the last bit.
- Before beat 0 the song goes at its first speed. After the last point it holds that speed, even if the point says ramp.
- A point never changes a frame that comes before it, unless a ramp leads up to it.

Two things are rounded besides a frame's beat, and both when the tempo is made, so everyone who reads it gets the same numbers:

1. The moment of each point is rounded down to 2⁻⁶⁴ of a frame.
2. What a ramp gains on each frame is rounded up to 2⁻⁶³ of a grain.

Both can only make the song early, never late, so a beat that falls exactly on a frame stays there. After ten hours at 192 kHz that is less than three millionths of a frame, however many points there are.

**Limits.** A speed is from 1 to 1,000, in whole thousandths or in halves, thirds, quarters, sixths, sevenths, eighths or ninths of one. A point's beat is a fraction with at most 65,536 parts. A ramp lasts at most 2³³ frames, which is 12 hours at 192 kHz. The sample rate is at most 1,048,576. Anything else is refused by name.

Why a ramp is even in time and not in beats, and how these limits follow, is in [tempo-map.md](proposals/tempo-map.md).

## Time signatures

A time signature has from 1 to 99 beats of a whole, half, quarter, eighth, sixteenth or thirty-second note. It belongs to a bar, by its number, so it can only change on a bar line. If an earlier signature changes, later ones stay with their bars.

Bars count from 0, and a bar in 7/8 is exactly 7/2 quarter notes. Before the song the bars are those that it begins with: bar −1 ends on beat 0, and its beats count up like in any other.

## Events

An event for occurrence `q` reaches processor `v` at render frame `q + A(v)`. A callback covering `[b, b + n)` delivers it at offset `q + A(v) − b`, and only when that lies in `[0, n)`. An event on a block's end belongs to the next block.

- Changing the block size never changes an event's frame, value or order.
- When a plugin emits an event, first convert it to the absolute frame where it came out, then apply the remaining padding once. If the plugin already held its notes back, adding its audio latency again counts it twice.
- On the same frame, a note-off comes before the note-on that replaces it. Otherwise events keep the order their source gave them.
- A control result that arrives late makes the audio wait. Nothing is ever sent into the past.

### What a note says

A note says how hard its key is pressed, how fast it is let go, and how far it is from its key. All three are whole numbers from the controller to the plugin, so two notes are the same or they aren't, and nothing is rounded on the way through a take, a file or the engine.

| | Counts in | If it doesn't say |
|---|---|---|
| Velocity | 16 bits, as in MIDI 2.0 | 52,428 of 65,535, which is exactly 0.8, or 102 of 127 |
| Release | the same | 0 |
| Tuning | parts of a semitone, 2²⁵ to one, from −64 up to but excluding +64 | 0 |

- **Keys go from 0 to 127,** as they do in MIDI, in both kinds of plugin and in the window. No plugin would hear another one, nobody could see it, and nothing of ours can write it. So a clip refuses it, a hand can't play it, and a song that has one opens without that note and says so, like with any other note that can't be played.
- A file leaves out what goes without saying. Songs from before notes had any of this are written the way they were, and sound the same to the last bit.
- 2²⁵ is the finest that MIDI 2.0 has. A CLAP counts semitones in 64 bits, which hold every step. A VST3 counts cents in 32 bits, which don't, so it gets the nearest.
- A CLAP instrument gets tuning on the same frame as the attack, just after it, if the tuning is nonzero. Our [one-channel MIDI 1 fallback](reviews/2026-12-26g.md#what-to-decide-before-committing-a-song-to-it) sends presses and releases with seven velocity bits. It leaves out tuning and sends at least 1 for an attack.
- A note that comes in half way is played as it is written. One that is ended by an edit, or by the same key being pressed again, was let go by nobody, which is 0.

A fresh strike of a held key first releases it at zero on the
same frame, even if the plugin adapter got only a press. In
[native CLAP](decisions/0008-plugin-notes.md), each strike has
a new number. The tuning and release go to that number. A ringing
tail keeps its earlier tuning. VST3 gets the tuning of the strike
again on release. Only a reset of the plugin frees the CLAP
numbers. Neither format puts those numbers in the song.

**Tested.** A strike 50 cents sharp, a release, then one 50 cents
flat on the same frame. Both voices used to end up flat in a CLAP
receiver that matched all ringing voices. VST3 used to get zero
tuning at both limits on release. Tests cover a replacement,
a restart, a reset and a full block.

A placement marked `continues` can carry a note from the previous placement of the same clip. They must touch, and the second offset must equal the first offset plus the first length, modulo the clip length. Test this with exact beats before going to frames. The joined span has one origin, so a note already down stays down. A second start in an older song still retriggers. [Tested](../crates/project/tests/continuations.rs) through fractional cuts, repeats, edits, Capture and reopening.

### Note chance

An attack and its release go together. A missed attack does nothing,
even to a hand on the same key. Decide in beats while preparing events,
before rounding, ordering equal frames or applying a track offset.
Seeking into a note uses the decision at its attack. If a placement,
launch or loop brings in a note already under way, count its attack
at that entrance. Block size, tempo, groove within a turn and the
sound of other voices supply no randomness.

Give each note a chance from 0 to 1,000 in thousandths. Left out
means 1,000. Play it if the draw is **strictly less** than its
chance. Draw once using these numbers.

1. Begin with the placement's 64-bit seed, normally its id. For a
   launch begin with the source clip's id and fold in the exact beat
   where the launch began on the unrolled clock. Use the reduced
   numerator then the positive denominator, each in two 64-bit
   words, low first.
2. Fold in the note's number, or the shared number `rolls_as`.
   Notes with the same number for this purpose share the draw.
3. Fold in the signed turn. At the placement's start this is
   `rolls.turn`, normally zero. Add one each time the phase wraps
   past the end of the clip. A launch starts at zero. Cutting at
   9 in a four-beat clip that started at phase 1 leaves the right
   piece at turn 2, phase 2, with the original seed.
4. Fold in the count of earlier visits to the attack's place in
   the song. Count one for each return whose half-open interval
   contains that place. After two returns in [4,8), 4 has count
   two, and 8 and 9 have count zero when first reached. A change of
   tempo preserves the count. An export starts with no returns.

**Changing the cycle.** Keep each piece's own offset, wrapping it
into the new length. Keep its starting turn unless it was joined to
the piece before it and their phases still meet. Then count again
from the head of the join. After a split at 9, growing a cycle from
four beats to eight leaves the second piece at phase 1 on turn 1,
down from 2. The held note from 8 to 11 must have no attack at 9.
Shorten to two beats and phase 1 is on turn 4. Leave the edit undone
if even the last draw of a piece would go past the signed limit.
Check both lengths, an independent start and the bound in
[the editing tests](../crates/project/tests/chance/crop.rs).

**After Crop.** Each repeat written into the new cycle still
uses its old draw. Keep the old draw number and the count of whole
source turns before this attack in `from_roll` when its own numbers
would give a different result. Add that count to the turn at step 3.
Keep the starting turn and seed on **all** pieces of the new cycle.
A second crop adds the counts. Extending the new cycle still adds one
each time it wraps. Moving or retuning a note keeps its draw. Copying
notes or explicitly grouping them gives the copies or group fresh
numbers in the new cycle.

Slicing keeps turns on the Arrangement, even after the left slice
is deleted. When two clips become a crossfade, keep each placement's
seed and starting turn. The new clip keeps the earlier draw numbers
and full turns as in Crop. Resetting note identities at the end of
the 32-bit count uses the same rule. Neither edit may roll the
notes again. At 50%, draw 17 with seed 42 must still play on turn
zero (368) and with seed 1,618 must still miss (500). Check both in
`project/tests/crossfades.rs`, and the reset and slice in
`project/tests/chance/identity.rs` and `project/tests/slicing.rs`.
A fresh note skips numbers still used for draws in that clip.

For example crop three repeats of note 17 in a clip with seed 42.
The new notes have distinct identities but count as 17 at offsets
0, 1, 2. At 40% the first and third still sound (368, 455, 14).
If extended by a cycle the three draws are 455, 14, 331.
Bound the count by an unsigned 32-bit word. Even the last turn of
a placement plus the largest count in its source must fit a signed
64-bit word. Test a held note over a split, cropped repeats, extension,
a second crop, a save and a refusal at the bound in
`project/tests/chance.rs`.

To fold a word `w` into `x`, use these operations on unsigned 64-bit
words. Use two's complement for signed numbers. Discard high bits
after each addition and multiplication. Shifts bring in zeros.

```text
x = (x XOR w) + 0x9e3779b97f4a7c15
x = (x XOR (x >> 30)) * 0xbf58476d1ce4e5b9
x = (x XOR (x >> 27)) * 0x94d049bb133111eb
x = x XOR (x >> 31)
```

The draw is the high 64 bits of the **full** product of the last
`x` and 1,000. These numbers are part of the song format.

**Examples for tests.** For note 17, seed 42, turns −1 to 5 give
154, 368, 455, 14, 331, 773, 493. On the next visit they give
368, 766, 52, 178, 727, 21, 53. On turn zero, first visit, seed
2,200 gives 499 and seed 1,618 gives 500. Only the first sounds at
50%. Launch clip 42 at 3/2. Its seed is 11858390643702293359,
giving 88, 772, 436 on the first three turns.

**Bound.** One draw uses three folds and a wide multiplication,
plus four folds once per launch. Count returns by stretches of
unchanged loop and tempo, never by walking all the returns. A turn
and a visit must fit a signed 64-bit count. Fail on overflow.
The audio thread receives only the gestures that survived. A
[replacement](#which-keys-a-new-instrument-hears) must also count missed
notes against its limit.

**Capture.** Listening to the Arrangement alone makes no take.
When performing or recording, keep the actual notes of each turn
with chance, including a turn of silence. Remove the chance from
those copies. A silent launch still replaces the Arrangement for
its whole time. Keep sound, lanes, order and touch. Ordinary launches
stay linked.

A placement can start or stop part way through a turn. Retain
its phase and the sound under its notes. A turn of the Arrangement
that crosses Start or Stop while it continues unchanged is one
unit. Keep its draws together so a held note needs no new attack.
A played key or an input also writes the surrounding bars on
its own track. Include the notes in that extra space by the same
rule and extend a bar for a held note only if it actually sounds.
At 100 frames per second and 120 BPM, a note halfway through each
beat with seed 42, number 17 and chance 40% attacks on frames 25,
125 and 175 in the first bar. A take ending at 20 with a key or
tape still leaves frame 75 silent. Count these extra turns,
notes and cuts against the same limit below, even on a miss.
See `completing_a_bar_of_keys_or_tape_never_adds_a_missed_note`.
Leave whole turns outside those spans alone. A captured launch
keeps only notes that intersect its time.

**Long performances (LIV-72).** At 174 BPM a 20-minute set has
870 four-beat bars. Launch sixteen sixteenths per bar, the first at
50%, on 16 or 64 tracks. Capture must keep every bar, whether the
tracks share a source or each has its own. At 64 tracks this means
55,680 separate, editable clips. A later change to the first hit
must leave even an identical hit on the next turn alone.

Count a turn and every candidate note and sound cut, including a miss
or a silent turn. Inspect at most 65,536 units per track and 1,048,576
in all. Also keep the shared limit of 65,536 turns and newly realised
candidates. A turn always costs one here. Only within one placement
and one unchanged version may a complete turn
reuse its immutable notes and sound cuts. Decide every note
again with the same frame edges and visit count as playback. Use the
exact set of survivors, including the empty set. Charge all candidates
on the first occurrence of each result, even the notes that missed.
Partial turns, edits across a turn and changes of cycle pay in full.
The remaining shared allowance still covers the extra work for a
recorded bar. Never keep just a prefix when a limit is exceeded.

For example, 64 independent tracks with two outcomes each need at most
55,680 + 128 × 16 = 57,728 shared units and 946,560 inspections.
Previously bar 61 already needed 66,368 shared units. Report when a
checkpoint has used three quarters of any allowance while the player
can still stop and capture. A sudden edit or a large jump between
checkpoints can cross a bound in one step. Keep the previous verified
record and report the failure. The example
[`chance_take`](../crates/model/examples/chance_take.rs) exercises both
old boundaries and the full set. See the
[checkpoint measurements](proposals/takes.md#keeping-a-long-performance-with-chance).

A running show sends a performance to the current recovery folder
after four quarter notes of progress and every four thereafter. A
change of folder starts the count again from the start of this run.
If four beats have passed already, send at the next update. Do not
restart the transport or create a take for plain playback. For
example, attach recovery five beats into a performed scene. After
the next whole block and a completed write, the scene must be there
even before Stop. [Recovery tests](../crates/studio/tests/recovery/late.rs)
check the idle and running cases.

The warning belongs to the run whose checkpoint was verified. Include
the work of unpacking fields on notes and sound cuts, including both
sides of a crossfade. Count the fields that actually reach the captured
project, with one [expansion allowance](SECURITY.md) of 262,144. Also
count bytes in the complete private record, including the current song,
any alternative for Undo and the other take labels. Warn at or above
three quarters of either limit. Use the record that was actually kept.
A failed write must still report failure. Neither Stop nor a new run
inherits a warning from the previous one.

A failed earlier take can still be waiting for Undo. As soon as a
second performance has a checkpoint, keep it separately from the last
usable copy of the first. Continue reporting the earlier failure.
It must not hide the new warning. With the short turns in the recovery
tests, play three bars, exceed the field or byte limit at four and
stop. Launch again. A restart during bar four of this second run must
offer both three-bar checkpoints. Check the files before Stop.

When a finished take is too large to keep on its own, report that
refusal separately from a lost file. The keeper can name the last
checkpoint that it wrote and read back for that run, including a live
Capture. Record its own take number and, if known, the duration at
that checkpoint. Never treat three bars as four. Only the player's
explicit choice of an earlier performance can recover those bars.
A first failed write has no checkpoint to offer. If the finished take
later fits inside the song, the verified whole takes precedence over
any earlier checkpoint. For example, after removing a large device,
the last write at Stop can contain all 7.371 s in place of the first
6.001 s. Mark the whole only after that write succeeds. Never infer a
duration from the time between writes. The same limits apply
and the song, the recording and the transport stay where they were.
[Recovery tests](../crates/studio/tests/recovery/long.rs) use a 190 KiB
limit and two consecutive restarts.

For the 64-track example, give each of the fifteen certain notes an
extra field `{"x":true}`. Unpacking it costs three units for the encoded
text, the key and the value together. A bar costs 64 × 15 × 3 = 2,880.
Bar 68 costs 195,840, just below 196,608. Warn by 69. Bar 91 still
fits at 262,080. Refuse 92. The [recovery tests](../crates/studio/tests/recovery/long.rs)
reach the same limit with shorter turns, then stop, reopen and capture.
Count these costs on the keeper thread while the player performs.

**A sound on the same clip (LIV-150).** A draw changes notes only.
Share cuts together with their file positions. Count every cut on
every inspection and charge the first copy of each distinct result
for all its notes and cuts. Keep the placement and its phase separate.
Correct the start of each sound for a loop return afterwards, on its
own copy. The same applies to the other side of a crossfade. Extra
fields still cost their full amount on every written turn.

One cut per bar in the same 64-track set costs 55,680 × 18 =
1,002,240 inspections and at most 55,680 + 128 × 17 = 57,856 shared
units. At 16 tracks warn by bar 2,731 and refuse 3,641. At 64 tracks
warn by 683 and refuse 911. Four cuts instead need 21 inspections
per bar and track. Then 64 tracks fit 780 bars and refuse 781.
[Long takes](../crates/model/tests/long_takes.rs) checks both sides
of those boundaries and the notes and cuts of the 20-minute set.

**A dense phrase (LIV-151).** The number of notes never changes
the rule for sharing a complete turn. Number the attacks in clip
order from zero. Reserve one bit for each, even for two keys at the
same time. Keep the first 64 bits in the key. Each further word holds up
to 64 more notes and costs eight bytes. Charge the turn and all
its candidates before allocating anything for the result. Each
extra word requires at least 64 inspected notes in that turn.
A single turn fits at most 65,535 notes, or 1,023 extra words.
The stored keys and the current lookup together cost at most
8 KiB of extra words per placement, including misses. This bound
excludes the fixed part of the key, the table and the notes.

For example launch clip 41 at zero with 64 notes on key 60 and a
65th on key 61 together with the last one. Give the first and 65th
notes numbers 17 and 81, both at 50%. On the third turn their draws
are 748 and 217. On the sixth they are 916 and 826. Only the higher
key differs. Reusing the third result on the sixth turn adds a note.

With 65 notes and no cuts each turn costs 66 inspections. On 16
tracks warn by bar 745, keep 992 and refuse 993. On 64 tracks warn
by 187, keep 248 and refuse 249. The four possible results need at
most 64 × (248 + 4 × 65) = 32,512 shared units. These are work
bounds. The separate limits on files and extra fields still apply.
The private writer only abbreviates qualifying lists of up to 64
notes. See [turns](../crates/model/tests/long_takes.rs) and
[recovery](../crates/project/tests/recovery/dense.rs).

While a clip with chance is playing, a note edit or *Roll again*
starts at the first frame still to be handed over on that track.
Keep the former draw of each placement, separately from launches
and other placements of the same clip. If note 17 at 50% changes
from seed 2,200 to 1,618 after its first turn, that first attack
still plays. The second misses (925). Test that edit during and
between notes in [the playback tests](../crates/model/tests/touch/chance.rs).

Keep the earlier notes through every edit. A key already down keeps its original
attack and touch. If the new notes still hold the key, follow their
release. Otherwise let it go at zero at the edit. Never add an attack
in the past. At 50 frames to a beat, a note played at 50 and turned
down to 0% at 150 plays from 50 to 150 in the take. Count the earlier
versions used to decide that turn against the same limit. A change
of clip length still counts turns from the original start. Write
the turn across the edit up to the next boundary of the new cycle.
For example, shorten an eight-beat launch to four beats at frame
120 on the same clock. A key from beat 1 to beat 7, now ending at
beat 3, keeps its attack at 50 and releases at 150. The next turn
starts at 200.

An edit exactly on an old boundary belongs to this calculation
too. For the reverse change at frame 200, the note released at
150 stays released. Growing to eight beats must not add an attack
at 200 for the middle of the longer note. The same holds after a
miss. Check both in
[the test of growth at a boundary](../crates/model/tests/touch/chance.rs).
Count the versions and the notes on both sides against the same bound.

**Tested.** A launch of clip 42 at beat zero draws 217 for note 17.
Pick up the held note on an instrument after a four-beat loop
returns. At 23% the key stays down. Rerolling at pickup would give
243 and cut it short. The release is at frame 350 with velocity 7,
even after another edit at 270.

[Both engines](../crates/headless/tests/tempos/chance.rs) match an
independently written pattern through a ramp, opposite track offsets,
a sidechain and both stems. All 288,000 frames of three visits to
one bar also match the mix and stem after Capture and reopening.
[Listening alone](../crates/studio/tests/chance.rs) makes no take,
even in a loop. Tested recording with no other gesture, including
each pass against its own audio, and [recovering](../crates/studio/tests/recovery.rs)
after editing the original before Capture. The tests use simulated input.

### A groove in the notes

Use the edited beat before looking for notes in a block. At 48 kHz
and 120 BPM an attack at 119/480 quarter sounds on frame 5,950.
Looking in the schedule for 1/4 first could lose the note when
a block ends between 5,950 and 6,000.

[Copy and Apply](proposals/groove.md) work in exact beats. The pattern
repeats from beat zero in the clip. It lasts one source bar even if the
destination has another meter. An empty step leaves its notes alone.
An attack that starts together across clips moves by one amount.
Move the end by the same amount as the start.
The normal tempo map then gives each end its own frame.

**Tested.** [Four loops](../crates/headless/tests/touch/groove.rs)
keep their attacks on 5,950, 29,950, 53,950 and 77,950 after an overdub,
Capture, reopening and export at all six buffer sizes. No playback
transform or new song field is involved.

### Several keys on one frame

A file without positions plays as before. Releases come first, then
presses. Each group goes from low key to high. A numbered gesture
follows the unnumbered ones. Lower numbers come first. Ties use the
old order. A hand follows what the song already scheduled, in arrival
order. These rules are per track. On one pitch alone, release before
replacing it. Of two simultaneous starts the harder comes last, even
when both were played by hand. At equal velocity the higher tuning
comes last. Only exchange places belonging to that pitch. This holds
when the instrument receives the keys and again at their intended
frames in a take. Those two frames can differ by monitoring latency.

**Bound.** A hand can arrive after the song has been queued. Order
messages together only at the same occurrence and block offset, on
the same side of Stop. Keep one spare entry per incoming message.
Reorder these entries in place. Walk the chord once to put each key
back in its own places. Stop sees that order too. A block of 1,920
strikes and 128 releases touched no heap in the
[allocation test](../crates/engine/tests/engine/allocation.rs).

Capture resolves each pitch where a hand overlaps the written music
in beats or frames. Keep the position of the strike that survives,
including when another pitch came between two starts. The first
release ends it. If the minimum length pushed that release past the
beat it was written on, use the release frame to keep the survivor
at least one frame long. Preserve every untouched note at its exact
beats, with its own fields. A note ending just as another starts
does not overlap it.

If the frame would play differently without numbers, give the
remaining gestures positions from 1 up. A merged key can start once
and finish once on that frame. This bounds the merged part by 256.
Unchanged notes can add more when a tempo or sample rate brings
several of them onto one frame. Refuse a take that would need a
position above 65,535. The first and last frames of a note have
separate positions.

**Tested.** At 96 kHz and 120 BPM strike key 60 on frame 2,047.
Release and strike again on 2,048. Reopen at 48 kHz. Both starts
round to 1,024. Overdubbing key 61 used to remove both notes from
the new clip. [Both takes](../crates/headless/tests/touch/unison.rs)
now keep them. The first kick sample is 0.7 live, in both replay
engines and in the exported mix and stem, at all six buffer sizes.
[Two MIDI presses](../crates/studio/tests/touch.rs) of the same key
at velocities 100 and 50 keep 51,492 in the take. A
[simulated plugin](../crates/headless/tests/remote/order.rs) gets a
release before the queued replacement, with the other pitches in place.

**Tested.** Strike 60 at velocity 52,428 then 48 at 26,214 on frame
4,048. The first kick sample was 0.175 live and 0.7 after Capture.
It is now 0.175 both ways. Reverse the order and both give 0.7. This
covers save, reopen, both engines, the mix and the stem at 48 kHz,
with live blocks of 64, 256 and 1,024 frames. A simulated replacement
plugin received keys 76, 48, 64 in that order. Tests also cover all
36 orders of starting and ending three keys, and a second take over
128 releases interleaved with 128 presses.

**Measured.** On an M2 Pro with `cargo run --release -p model --example
chords`, take 64 chords of 16 notes, high to low. Against `6e57fb2`,
Capture went from 0.388 to 0.435 ms. Preparing the 750 blocks of
256 frames went from 1.390 to 1.408 ms in total. Each figure is the
median of five medians of 51 runs. Alternate which build runs first.
A note in the playback model still takes 80 bytes. These costs are
outside the audio callback.

### Sampler

A key starts a new voice on its frame at the first frame of a
[selection](proposals/sampler.md) of the original file. Use the
last included frame first for reverse. Nothing on either side can
colour the selection, including the neighbours of an interpolated
sample. A voice hears one immutable selection. It is silent past
its end. The instrument adds no latency.

#### From a cut to the keys

Take one piece of a cut, in clip time for a clip editor, or on its
first selected turn in the Arrangement. Intersect it with the part
the placement plays. If that turn starts after the cut, try the
next turn. Stop at the cut's end, the next cut, the end of that
turn or the end of the placement, whichever comes first. Do not
join turns. Use the earliest selected occurrence with an overlap.
Without a placement use one whole turn starting at beat zero.

Find the source interval as for [a pad](#slice-pads), including
the cut's own offset, any time already skipped, any earlier limit,
speed and reverse. With anchors, take both boundaries through the
map to the original file and use speed one. Round each boundary
to the nearest original frame, ties to the later one. An empty
result cannot be played. Keep direction, fixed speed and gain.
Fades, beat anchors, captured phase and pitch correction stay
with the clip. Nothing in the clip moves.

Example at 120 BPM and 48 kHz. One quarter into a forward cut
at 3/2 speed, a placement lasting half a quarter selects
[36,000,54,000). Backwards from frame 100,000 it selects
[46,000,64,000). A mapped boundary at frame 20,000½ becomes
20,001 in both directions. A longer selection than the
1,048,576-frame limit can be shown to choose a shorter one.
Do not shorten it or apply it unasked. Test the [source
intervals](../crates/project/tests/on_keys.rs) including a slice,
a return, tempo changes, an empty overlap and a fractional split.

#### Playing the selection

**Pitch.** Latch the three controls when the strike arrives, after
any changes due before it. The difference in semitones is the key
minus Root key, plus the note's tuning in semitones, plus Tune in
cents divided by 100. A rack has already transposed the key.
One step in original frames is the file rate divided by the playing
rate, times the reading's speed, times two to the power of that
difference divided by 12. Compute in this order in binary64 with
`libm::exp2` on the fraction of an octave. Take out the whole
octaves toward zero **before** dividing the remaining semitones
by 12. Apply their exact factor with `libm::ldexp`. At equal rates
and +203 semitones the step must be 531,354,000,359,732 units.
Dividing all 203 at once gave one unit more. Round once to the
nearest part in 2³² of a frame,
ties up. At age zero the position is zero. Advance by that integer
after each output and stop **before** the first position at or
beyond the length. Tempo, buffer ends and the time of a release
never change the step.

**Sound version 1.** Work in listening order. At every doubling
of the step use one more octave prepared from the preceding one.
Filter it at step 2 with the [speed converter](proposals/varispeed.md)
and take frames 0, 2, 4 and so on. Keep the last even frame of
an odd length. Each level has silence outside it. Choose the
largest octave whose stride does not exceed the step, or zero
for steps below one. Divide the position by the stride, keeping
32 fractional bits by rounding down. For an exact power of two
at or above unity use those samples directly. Otherwise choose
the filter by rounding the reduced step up to a multiple of 1/32,
at least one. This includes slower keys at whole positions.
Multiply by the reading's gain and the square of the velocity
relative to the usual velocity. Compute that ratio, its square,
then the product with the reading's level, in binary32. Multiply
the sample by that product before any release fade. Leave a
single voice at unity unchanged, even the sign of a zero.

**Release.** In Gate, a release fades the voice over 64 frames
including the release frame, with gains 63/64, 62/64, …, 0.
A release ends every gated voice on its key. A second press
of the key releases the first before it starts. A strike
released before its first frame contributes nothing.
In One shot the voice plays to the end even if released or struck
again. A later change of mode applies only to new strikes. Each
instrument keeps eight voices and at most eight fading tails.
Admit strikes in event order. When full, fade the oldest voice,
including in One shot. Make room among tails by dropping the one
that started fading first. Sum the tails in order of release,
then active voices in order of attack. Ending a voice frees its
place before the next frame. The [handover rule](#changing-latency)
keeps the same voices across unrelated edits. A different file,
selection, direction, reading speed or gain starts a replacement
instrument. It hears the [history of strikes](#which-keys-a-new-instrument-hears)
during warm-up. Replace a selection after 5,120 frames of a held
note that started at zero. With a ten second warm-up at 48 kHz
it has heard that strike from zero. Compare both sides of the
256 frame handover at the same note age, including the last
frame of a shorter replacement.

**A gap in a sample is part of the note.** At rest, advance every
sounding or fading voice through silence. Keep the engine awake
while any voice remains, then apply the usual quiet time. This takes
one indication per piece, even at the slowest step. At 48 kHz a key
with pulses only at 0 and 72,000 plays both there, even when
released at 1,024 in One shot. Neither pulse can reappear on waking.
A replacement can need the whole available warm-up, up to ten
seconds live, even when the rest of the rack stays. Older strikes
are subject to the [history limit](#which-keys-a-new-instrument-hears).
Reverse a 144,000 frame selection at age 76,800. Once the handover
has finished, frame 80,000 on the root key reads original frame
63,999, with or without a second instrument. Check both cases
and eventual sleep [at the stage](../crates/headless/tests/sampler/past.rs).

**Bounds and example.** Prepare up to 2²⁰ source frames per
selection, from any place in the file, on a worker or before an
offline render. A step fits 32 whole bits and 32 fractional
bits. Accept ratios between 1/4,096 and 16,384, inclusive.
The speed is between 1/2 and 2 and the combined pitch within
203 semitones. At most 31 halvings leave the step below two. Each voice
uses at most 262 stereo taps per output. A 96 kHz file on a
48 kHz output, 12 semitones below root at normal speed, advances
one original frame at a time. Play [8000, 8257) backwards. The
first frame is 8256, frame 256 is 8000 and frame 257 is silent.
Check those exact samples, put impulses just outside both ends,
and repeat from a long file. Strike nine keys and then steal on
each frame. Check the order, the bound, a release and a restrike
of different tuning on one frame, Capture, reopen and export on
both engines.

### What a sound says

A piece of a sound in a clip says which frame of its file comes first, and on which beat of the clip. It runs at its own speed unless it follows [beat anchors](#beat-anchors).

- A sound is *under way since* the frame on which its first one would have been heard. A device knows the prepared sound and how far into it to start. So two clips that go on with one sound are one sound to the device, and a clip that is cut in two sounds the same as before.
- It ends where its clip does, or its turn of the clip, and where the next piece begins. Where the sound is shorter there is silence.
- A clip that begins part way in is as far into its sound as those beats last there in the song. If the song comes back into the middle of a clip, the sound is as far along as if it had been played to there.
- A change of tempo moves nothing that is under way. It moves the beats, and with them where the next piece begins.
- One that comes in part way, or is ended before it is over, fades over 64 frames, so that it doesn't click. One that begins where it is meant to begins at once, with its attack as it is.
- When the song stops, so does every sound, on that frame. A sound that is started by an edit comes in where it is by then, and not from its beginning: other than a note, it has a middle that means something.
- At ordinary speed convert once between the file rate and the song rate before playback. At equal rates take the file samples bit for bit before any gain or fades. A [different speed](#playing-a-sound-at-another-speed) reads the original file in a single pass.

[Gain](proposals/gain.md) changes neither the file position nor the gate. Prepare a separate multiplier for each reading. Apply it to each sample before the written envelope. A setting of zero dB passes the sample unchanged. A setting of −60 dB gives silence. With no saved interval, the window used for gain runs from the first file frame of the cut to the file end. At 120 BPM, a one-beat cut has room for 24,000 frames at 48 kHz. At 60 BPM it has room for 48,000. Saving a 24,000-frame window with its gain would lose the second half. [Both engines](../crates/headless/tests/sounds/gain.rs) keep frame 47,999 in this test.

### Beat anchors

A reading with a map follows the song's beat. This is the exception to the rule
above about a sound under way. Changing tempo changes its speed from that
frame on. The pitch follows. [The review](proposals/beat-map.md) explains why
a mapped cut keeps its ends in beats.

An **anchor** puts a beat of the recording on a whole frame of its file.
There are at least two. Both numbers increase strictly. No point may lie
past the end of any file using that map. The sample rate belongs
to the map and must match the file. Between anchors M(b), the frame at beat b,
is linear. Continue the nearest line at either end. This also defines one
inverse, used by the editor and for a reading to the end of the file.

A reading names a map and an interval [F,T) in quarter notes of the recording.
Without T use the beat of the frame just past the file. The interval must
fit in the file. Let x be the unrolled song beat less the musical origin
of the cut. That origin already allows for the cut's offset and, on the
outgoing side of a join, for how much earlier it began. For 0 ≤ x < T − F
read the following file position, in the original samples.

| Direction | Position |
|---|---|
| Forwards | M(F + x) |
| Backwards | M(T − x) − 1 |

A beat marks a **boundary**. At the mirrored beat 3 of [2,4) the first sample
on the other side of it is M(3) − 1. The sample at M(3) was passed just
before. At one frame per frame this gives exactly the usual reversal. There
is silence outside the reading. Inside it the filter can see both sides of a
cut, with zeros beyond the file. Use the [speed filter](#playing-a-sound-at-another-speed)
at the local speed. At unit speed on whole frames copy the samples.

- **A split.** If two cuts touch, keep playing through the join when the file,
  map, direction and gain agree, no fade separates them and the two rules
  put the same recording beat on the same song beat. Forwards compare
  origin − F, backwards origin + T. A matching file frame alone is insufficient.
  An anchor or a tempo point changes the motion without restarting the voice.
- **A return.** A launch goes on counting beats across passes. The Arrangement
  comes back to the beat of the placement. Capture keeps those offsets in beats
  even when the two passes differ in length. A sound running at its own
  speed needs the [age correction](#a-sound-across-a-captured-return).
  A mapped sound can also need it for a fade, including a crossfade.
  In that case keep the recording beat and elapsed time separately.
- **Fades.** Count output frames from the origin to the first frame at or
  after origin + T − F on the route being played. Convert fade times in
  seconds and give the fade in first claim as for a window. The same limits
  apply on a seek. Earlier clip and gate ends still take precedence.
  The optional signed `fade_offset` of a mapped reading puts the origin
  of the envelope that many quarters **before** the musical origin.
  It is zero until Capture needs a different amount of elapsed time at
  a return. Count `join.before` between the two envelope origins.
  The end of the fade out stays on the musical end of the reading.
- **Messages.** Prepare a quadratic P + S k + B k² in file frames. The tempo
  is linear in time within a ramp, so its integral is quadratic. Take the
  line of the map at this beat, the current tempo stretch and the current
  pass. Start a fresh piece at a change of line, tempo, return or jump and
  every 65,536 frames from the start of that span. Enter an existing piece
  with its frame count k, even on a seek. A block boundary or an ordinary
  split has no influence. The audio thread receives numbers, never searches
  the map and never waits for a page in live playback.
- **Limit.** At most eight original frames per output frame, including rate
  conversion. Check the magnitude of the derivative at both ends of a piece
  in whole output frames. A piece that exceeds the limit is silent. Tell the
  player when this happens. An export must report it too.

**Example.** At 48 kHz and 120 BPM, put beats 0, 2 and 4 on file frames 0,
48,000 and 96,000. Split at 2 and move the middle anchor to 50,000. The two
steps become 25/24 and 23/24. Output 47,999 reads 49,998 + 23/24. Output
48,000 reads 50,000. A fixed file start of 48,000 would repeat 2,000 frames.
With the original map, drop to 60 BPM on beat 2. Output 72,000 is on beat
2½ and reads 60,000. On a ramp from 60 to 180 over one beat at the same
rate, the midpoint in time is beat 3/8, so output 12,000 reads 9,000.

**A fade over a return.** At 48 kHz play at 120 BPM, then at 60 from
beat 2. Loop [1,3) and launch at 2. At the return the mapped sound has
played one quarter, but 48,000 frames of its fade have passed. In a
single pass at beat 1 the musical origin is beat 0. Put the envelope
origin on beat −1, writing `fade_offset` of 1. The same beat now reads
the same sample at the same level. Writing the Arrangement straight
through can require the opposite sign. Check the inverse to the frame
as for a free reading and refuse an unrepresentable correction.

**Bound.** Relative to the [prepared tempo](#tempo-changes), keep fractional
grains when finding the initial beat. Two roundings down to 2⁻⁶⁴ of a
quarter and the fractional grain error together cost less than 2⁻³³ of
a file frame on a playable line. Indeed the steepest such line at the
slowest tempo and highest rate has at most 8 × 60 × 1,048,576 frames per
quarter, below 2²⁹. Round P, S and B to 2⁻²⁴, 2⁻⁵² and 2⁻⁵⁹ of a frame.
For 0 ≤ k < 65,536 the coefficient roundings cost at most
2⁻²⁵ + 2⁻⁵³ k + 2⁻⁶⁰ k². Even allowing one extra 2⁻⁶⁴ in each rate
before rounding, the total stays below 2⁻²⁴ of a frame. Evaluate in signed
128-bit integers before selecting the filter phase. This bounds the place,
not the filtering error or the cost of playing it.

**Tested.** [The clock tests](../crates/timing/tests/anchors.rs) check the
examples, unequal slopes in both directions, fractional cuts on a falling
ramp and both sides of the 65,536-frame reset. The bound above is an
arithmetic argument. These examples do not prove the implementation.
[The sound tests](../crates/headless/tests/sounds/anchors.rs) compare a
split to a whole reading, check seeks, a live anchor edit and a paged
original at another rate. For both sides of a join compare the live
performance with the reopened mix and stems bit for bit. Check the
first 128 samples of a captured pass against the two original samples
and the fade in frames. Check the speed limit and a missing page separately.
[The studio tests](../crates/studio/tests/sounds/anchors.rs) go through
recovery, Capture and writing the mix to disk.

### Keeping the pitch

A player can keep pitch on a [beat map](#beat-anchors). Version 1
(`periods`) separates the time of an attack from the rate at which
the recording moves under a grain. Use the same clock for both halves
of a split and for linked microphones. Choose the attacks and the
distances between grains from all of the original recordings before
volume, solo or stem selection. Keep these decisions in the song.
Each placement still has its own song time.

**Linking takes.** A file made by Capture begins on the output
frame returned by the tape writer, including its lead-in. Keep that
signed number beside a common identifier for this Capture. Compare
only files marked by the same Capture. A new link between its files
requires equal first frames as well as equal rates and lengths.
For example two 96,000-frame files at 48 kHz beginning at −480 and
−479 cannot be linked. One begins one frame later. Use equality
without subtraction, even at either end of the signed 64-bit range.
Test both orders, a third file and the saved starts after recording
two tracks with different offsets. For other files require the player
to identify recordings from one clock with a common first frame.
Nothing infers the hardware clock from a song.

**Where a grain starts.** Count original frames in listening order from
zero. In a file of N frames the boundary at distance A is frame A
forwards and N − A backwards. Ask the map for its beat. In the song
add that beat to recording zero forwards and subtract it backwards.
The first output frame on or after that beat is T. The first sample
is A or N − 1 − A respectively. Use a separate set of attacks in each
direction. The first interval always starts at distance zero.

Between this attack and the next, let x be the distance in original
frames from that first sample to the ordinary position on the map,
positive in the direction of travel. Keep the ordinary gate and fades.
At output t a grain has travelled

```text
r = original rate / output rate × 2^(cents/1200)
n = (t − T) × r
```

Use whole cents from −1,200 to 1,200. Calculate r once in units of
2⁻⁵². Octaves are exact before rate conversion. Use the ordinary
filter for that step. Both r and the mapping must fit the limit of
eight. Report a refusal in the same way as a map that goes too fast.

**The overlap.** Let S be the length of this interval in original
frames. L is the chosen shift, in whole frames. Protect the first G
frames against repetition. G is the least of 4 ms rounded up, 1,024
frames, L and a quarter of S rounded down. Require 2L + G ≤ S.
For a one-frame interval play its frame once, on T only. This
takes precedence over passing through an aligned motion. At 24 kHz
into 48 kHz a one-frame interval at recording zero followed by a
hit at frame one has silence at output frame one. The next hit is
on output frame two. Otherwise compute

```text
z = max(x, min(n, G + L))
z = min(z, n + 2 max(0, x − G), S − L)
a = n + L floor((z − n) / L)
b = a + L
w = (z − a) / L
g = w² (3 − 2w)
```

The two grains read a and b frames from the attack. Interpolate from
the first sample to the second by g in double precision and round
once to a sample. Keep identical samples exactly. A zero contribution
needs no read. When the entire motion is already the natural reading
from this attack, use it directly through the end. A missing neighbour
silences that output frame and counts as lost sound. A file change or
a later attack starts a new pair. A block boundary, a seek, a change
of slope and a split do not reset the clock.

**Capture.** Only the origin T of the current attack can be in a
different tempo history. When the pass is taken, find the beat giving
its heard age on replay and check the inverse to the frame, as for
an [elapsed reading](#a-sound-across-a-captured-return). Keep the
difference in beats for that attack alone. A positive difference
moves its grain origin earlier. The beat of the attack, the gate and
the fade never move. On another pass repeat the check. Refuse a
correction which cannot be represented.

**Examples.** At 48 kHz a 120 BPM recording has attacks 24,000
frames apart. At 174 BPM the second starts on frame 16,552. With
no tuning a second microphone seven frames later still has its
attack on frame 16,559. With a single attack at zero, L = 640 and
r = 1, frame 3,200 has x = 4,640. Read frames 4,480 and 5,120 with
g = 5/32. A tone repeating every 128 samples is identical on the two
heads. Test the same attacks at 90 BPM where the second begins on
32,000. Check the [return above](#beat-anchors) without a fade.
The grain has travelled 48,000 frames, even when the same one beat
on replay takes 24,000.

**Bound and tests.** At most 65,536 attacks per direction and a shift
of at most 4,096 frames. The grain positions surround z within L.
The lower clamp keeps the first grain on the original head while
n < G + L and x ≤ n. Later it can never repeat the protected prefix.
The upper clamp leaves the second below S whenever it contributes.
Allow G + 2L beyond the normal range on either side plus filter
neighbours. Do the age product and the remainder in signed 128 bits.
An age in signed 64 bits times a step of at most 2⁵⁵ fits. Prepare
the choices away from audio. Check the support bounds, both orders
of a split, the return, a seek, a changed tempo, a cold file, joined
microphones, and equal mixes and stems after reopening. This bounds
the reads. Quality on real recordings needs listening.

### A sound across a captured return

For a reading without a map, at a loop return count the frames since the file would have begun. For a launch use the actual launch, including an earlier pass. For the Arrangement use the position the loop comes back to. If writing out the passes or bringing one pass back to its place changes that count, find an origin on the destination clock with the same frame difference. Check the inverse by rounding back to the frame. Keep the file frame and its edit window. Refuse a result that cannot be represented. Only the turn that needs a correction gets an independent clip.

**Tested.** At 48 kHz, play 120 BPM until quarter 2 and 60 after it. Loop [1,3) and launch at 2. The first 128 frames after the return leave the file 48,128 frames in. A single captured pass used to read 24,128 there. The inverse error affected an Arrangement written out as several passes. See `headless/tests/sounds/ages.rs` for forward, reverse, fades, a crop, an overdub, a held note and a 96 kHz original. Check the live mix, both exports and the reopened files. The normal 64-frame fade still applies when a take starts in the middle of a sound.

**Limit.** This comparison is at the performance sample rate. Changing that rate afterwards can change a return by a frame in the [126 BPM example](proposals/sound-edits.md#saving-a-return). No bound for all later tempo or rate changes is established.

### A window on a sound

An [edited sound](proposals/sound-edits.md) can have a fixed source interval, a direction and two fades. At ordinary speed resolve its half-open interval [L, U) in the converted file. Count time from the cut's original musical start, including the offset saved at the edit. Crop by advancing the musical offset. The difference between the two offsets says how far to come in. The age is the difference of the two absolute occurrence frames. Recompute it on a seek. Carry it on an engine change.

At integer age i, read L + i forward or U − 1 − i in reverse. Both stop when i reaches U − L. Negative ages and positions outside the interval are silent, even during a safety transition. At age zero the written attack takes its own course. Between the first and last of N fade frames, the gain is i / (N − 1) going up and its reflection going down. Zero length leaves the signal alone. A ramp reduced to one frame by conversion is quiet there. The editor refuses overlapping fades. If two ramps of a song overlap all the same, the fade in keeps its length and the fade out gets what is left. Gain one copies a steady frame as it is.

**How long a fade is.** It is written in seconds. At a rate R, a fade of t seconds has round(t R) frames, ties up, at any speed and in both directions. For example 1,001/48,000 of a second is 1,001 frames at 48 kHz. At 44.1 kHz it is 919.67, so 920. An earlier program put both ends of the ramp on frames of the converted file first and took one from the other, which gave 919 or 920 depending on where the window began. At another speed it took a share of what was heard. Now there is one rule.

**Bound.** A length is off by at most half a frame at any rate. The rounding of two places could add up to a whole one. **Tested** by hand at three rates in `headless/tests/frozen/by_hand.rs`, and with 60,000 windows against a second description of the rule in `project/tests/readings/places.rs`.

**Why direction matters.** Play a file forward for 24,000 frames. Start a reversed interval [1, 24,001) on the next frame. Its first sample is exactly the one the old reader expected. Its second must be 23,999. Comparing only the file and the next sample would play 24,001. Compare the whole interval, direction, gain, fades and age. A prepared table index has meaning only in that table.

**Bound and tests.** For 0 ≤ i < U − L both addresses are in [L, U). The reverse address at age i is the forward one at age U − L − 1 − i. This is an integer argument about the addresses. The scheduler, table handover, interpolation of gain and drawing are tested. In `headless/tests/sounds/windows.rs`, 120,000 stereo frames across three splits and a tempo change match an independent reading bit for bit in both engines and the exported mix and stem. This is not a proof about every tempo map.

**When a window changes during playback.** A player that already
knows the reading can use it on the next unscheduled frame.
Otherwise it keeps its last prepared reading of the same cut until
the [engine handover](#editing-while-it-plays). That includes its
direction, envelope, other side of a crossfade and file clock. Use
the new placement and gate. Only match the same project clip, cut
index, incoming file, start and length. A removed cut falls silent.

**Bound and tests.** Keep shared cut lists and at most one different
choice per track and original cut in this engine. No list grows with
turns or the number of edits. If the cut begins at B and a window
changed the offset from A to C, the new origin is B − C. The old
reading still begins at (B − C) + C − A = B − A. The two engines
apply their own readings at the same song time.

On a 6,000-frame loop at 48 kHz, Reverse used to start losing
level at frame 7,680 while waiting for its reader. A constant signal
now stays identical through the change and its reversal. Another
edit keeps the last direction that actually played. Tested in
[the player](../crates/headless/tests/sounds/windows.rs) and
[the scheduler](../crates/model/tests/windows.rs), including a
changed offset, a removed cut and a changed gate.

### Playing a sound at another speed

For a [changed speed](proposals/varispeed.md) p/q, use the original
samples [L, L + N). Write n/d for the input rate times p divided
by the output rate times q. Keep the same integer age k as for
an ordinary window. Read L + k n/d forwards or L + N − 1 − k n/d
backwards. Stop at age ceil(N d/n). Negative ages are silent.
Every filter tap outside the selected interval reads zero.

For three frames at half speed with matching rates, the last
reverse position is L − 1/2. The filter can still hear L. It must
not read L − 1. At 96 kHz into 48 kHz, half speed means one
physical frame per output. Copy in either direction. Using the
old arbitrary-position filter in that case changed even the
first sample of a three-frame reversed selection.

**Bound.** For each admitted age, k n < N d. The quotient of
k n by d is in [0, N). It counts the whole steps from the first
sample in listening order. Take a remainder at a seek, then add
the same integer step with carry. Reducing the two rates first
gives n below 2^46 and d below 2^44. A 64-bit age times n fits
in 128 bits. Floating point is used for filtering after choosing
the source frame and phase cell.

**Tested.** The [reader tests](../crates/sound/src/rate/varispeed/cases.rs)
compare 230,400 positions, including ages above 2^53. Splitting
776,256 stereo frames into blocks from one to 1,024 left each
sample bit for bit the same. A [direct convolution](../crates/sound/src/rate/varispeed/oracle.rs)
checked 396 positions including the fractional tail. The largest
sample difference in that test was below 1.6 × 10^-7. These are
tests of the reader. A real-time deadline is unknown.

**Start after a slip.** For an incoming window at a join, let a
be its stored `advance` in seconds. Convert a once to the playback
rate, nearest frame with ties up. Call the result A. Keep the whole physical
window. Use k = A + i for the sample, where i is the age since
this reading entered. Use i for the new fade. End at the same
exclusive age ceil(N d/n) as before. A split or a crop that
advances i keeps both ages. The fades are [as long as they
say](#a-window-on-a-sound) here too, within what is left.

**Bound.** For 0 ≤ i < ceil(N d/n) − A the previous bound
applies unchanged. Converting a can cost at most half a playback
frame in rounding. At the rate of the edit it is exact. If A reaches
the end at a lower rate, the remaining interval plays silence. For a 44.1 kHz file
at 3/2 speed into 48 kHz, 12,000 frames of advance mean
16,537.5 file frames. Moving the physical start by a whole
number would shift every sample and lose earlier filter taps.

**Tested.** The [join test](../crates/headless/tests/sounds/speed.rs)
checks that fraction in both directions against an analytic
tone. It overlaps a 96 kHz half-speed recording for 8,193
frames. Absolute error stayed below 0.000001 for 35,850
frames before the far edge. The split, crop and stem tests
compare samples bit for bit. The [save tests](../crates/project/tests/windows/speed.rs)
check both directions after a rate change.

### A crossfade on one track

A [crossfade](proposals/crossfades.md) is one piece with two readings. The outgoing envelope starts a given number of quarters before the incoming one. A [mapped reading](#beat-anchors) can put its musical origin elsewhere. Find each origin separately with the same rule as for one cut. Keep both ages through a seek, a split or an engine change. Capture can change the distance between the origins at a loop return to preserve the two ages.

Use the incoming sound's fade in, converted once to N frames. At age i in [0, N), mix the outgoing reading at 1 − g with the incoming sample at g. Here g is the written ramp. Each sample already has the gain of its own cut. One converted frame gives the outgoing reading alone. Zero gives the incoming sound at once. After the ramp, play only the incoming window. A missing reading contributes zero. Both obey their file bounds. When the preceding sound continues at the expected frame, the crossfade replaces its 64-frame tail. A stop or a jump during a crossfade affects the whole pair.

**Bound.** The weights sum to one. For finite samples in real arithmetic the mix lies between the two inputs. Round the gain to sample precision, sum at double precision and round once on output. This argument covers the written transition alone. A separate safety tail or another track can still add to it.

**Tested.** At frame 24,000 an ordinary tail on 0.25 gave 0.24609375 instead of the full outgoing sample. With a 16,385-frame crossfade, the mix at frame 32,192 is [0.125, 0.125] for two takes at 0.25 on opposite sides. Both engines, the mix and a stem agree in `headless/tests/sounds/crossfades.rs`. The tests include reversed material at 96 kHz and 44.1 kHz, a missing file, a split during playback, a stop and Crop. The loop and Capture cases are in `headless/tests/sounds/ages.rs`.

### Picking phrases from a recording

Capture of a completed run keeps the pass it would have chosen before
there were lanes. A particular pass can still be captured on its own.
Where the other passes recorded the same part of a track, put them
under the chosen phrase as take lanes. Use the track id and the part
of the song that the recordings have in common. Never line up the
beginning of a count-in with the beginning of a loop. Take the track
offset off exactly once, when writing the pass. Every pass keeps its
own tape and first frame. Do not multiply a rounded loop length by a
pass number.

**Interval.** A pick owns [start, end) in the source clip's beats.
It begins at the first frame on or after start, just like a cut. A
pass that ended early can supply only what it recorded. Keep the
earlier choice on either side. Reject a pick across a gap in coverage.
Lost input inside a recording is different. Keep its silence and its
marks. A second choice of the same phrase from the same pass changes
nothing. A change to a join moves the boundary for both phrases.

**Source.** Anchor an untrimmed lane at its first available frame.
To enter it later, keep the elapsed beats as a cut offset. The clock
of the placement measures those beats. Preserve both the file origin
and the age of a piece resumed after a pick. A deliberate slip changes
the file position, never the boundary of the choice. Stay inside the
lane. A join uses [the usual crossfade](#a-crossfade-on-one-track)
starting at the change. It cannot extend beyond either source or the
next boundary. Choose a fade in seconds and convert once at the output
rate. Round an explicit position in a file only at that file's rate.
Beat anchors, direction and pitch have their ordinary meanings on
the selected cuts.

**Beat anchors on a pass.** Check both ends of the mapped interval
in original file frames, without rounding. Require
`lane.from ≤ M(F) < M(T) ≤ lane.to`, including the outgoing side of
a join and either direction of play. A monotone map then keeps the
whole interval on the pass. For a pass at [1,000, 97,000) in a file
of 100,000 frames, a four-beat line between its two ends fits.
Starting at 999 or ending at 97,001 does not, even in reverse.
Check this when editing and opening the song. An unreadable list of
picks cannot take the playable cuts with it.

Linked microphones share one map for corresponding phrases,
including the two copies at a fade. *Make independent* separates a
phrase from the other phrases, keeping all its microphones together.
A join continues only the audible cut immediately before it. Check
the meeting beat, file, origin and reading in playback order. For
A at 0, B at 1, and a return to A at 3, the outgoing A at beat 1
belongs to the first A even when the second has the same file origin.
For two linked microphones make the last A independent and only
two readings change. Starting from the outgoing A changes four.
The project comping test checks both selections.
Suggest points at pass boundaries when they lie exactly on the
initial line with a permitted denominator. If one of the files
stops first, end the initial line at that file's end. Offer the
common boundary of each pass whichever microphone the player edits.
A newly picked phrase starts like its dry pass audition. A piece
kept on either side keeps its existing map. Keep the ordinary bound
of 65,536 points per map. Check these cases in the project tests
for comping.

**Together.** Link only recordings with the same clock, start and
intervals. Keep one list of choices by pass for all of them. A
choice, slip, join or fade changes every member in one edit or
none. A microphone that lacks room for the whole transition rules
it out for the group. Hearing one choice temporarily leaves the
committed choices, undo history, saved files and exports alone.
A gesture that writes the choice follows the normal handover to
playback. The engines see ordinary cuts only.

**Audition.** Compare either the original pass or the committed
phrases without the rest of the song. Use the same tempo and source
origin on all linked microphones. Play the dry tracks together with
no notes, devices, sends, track offsets or mixer moves. Begin and
end on the selected frames. Use the ordinary audition level, soften
both edges, and stop after at most ten seconds or 1,920,000 frames.
A later request, closing the editor or accepting a new edit cancels
the earlier request. A missing file refuses the whole comparison.
At 120 BPM and 48 kHz the second quarter of the example takes 24,000
frames. Its first frame comes from 120,000 on pass one or 312,000
on pass three. Test a replacement before and during playback.

**Example and test.** At 48 kHz and 120 BPM loop quarters four to
eight. Pass one began at zero. At the beginning of the loop its
tape has reached frame 96,000. The next starts are 192,000, 288,000
and 384,000. Stop 38,400 frames into the fourth. Keep the third
sounding. Swipe pass one's second quarter into the third. In the
mix at frame 120,000 listen from 120,000 in the first recording,
then at 144,000 resume at 336,000 in the third. The fourth cannot
supply the third quarter. Check before, inside and after a join.
Ask for 64 frames with only 63 on one microphone. Neither moves.
Compare each channel with its own input, including a known relative
delay. Repeat through Undo, recovery, Save As, reopen and stems.
Test a reversed reading and a change of tempo. Leave a preview and
print the last committed choice.

**Bounds.** The recording budget still bounds the number of passes
kept. Bound the total number of lane entries and selected cuts per
edit by the ordinary expansion limit. No pass can create a request
on the audio thread. Only the current sound needs its opening pages.
Meet the same live, offline and missing-page rules as other clips.

## Latency and music

Compensation removes technical latency: lookahead, resampling, process boundaries. It never touches echo, groove, leading silence, deliberate sidechain anticipation or a manual track offset.

### Manual track offsets

An offset moves the whole track (owner's decision, 24 December 2026). Its clips, its automation and the musical time its devices see all move together. A beat-synced gate on a bass nudged 30 ms late still opens on the same part of the bass, and the result lands 30 ms late against the other tracks. With an offset of `s` frames, the track's occurrence `q` lines up with the song's occurrence `q + s` at the track's output. Sends and sidechains taken from the track carry the shift, which is what lets an early kick duck a bass ahead of the beat.

We rejected moving only the audio, which would leave the gate on the song's grid, cutting a different part of the bass. For a late offset, a delay device before the gate already gives that effect.

A track nudged early needs run-up, so rendering starts that much before the song does. It also has less time to follow a launch than the other tracks, and can be the one that holds a scene back. A live input always joins at the current moment of the track. Nudging the clips cannot bring sound in from the future.

## Launching

Each affected path `i` has a remaining lead `a(i)` and a first frame `f(i)` that can still be edited. A launch heard at frame `T` is possible only if `T − a(i) ≥ f(i)` for every path, so:

```text
earliest = max(f(i) + a(i))
commit   = first allowed grid point at or after earliest
```

All tracks commit there or none do. The app reports the bar it chose and the path that forced it. Capture records the committed frame. The requested frame is kept only for diagnosis.

- A committed launch belongs to its track. Removing or replacing a slot or its scene leaves both a running launch and a queued one alone. Deleting the clip itself stops it.
- A newer launch replaces whatever was still waiting on the same track for that moment or later. A scene that changes nothing has no deadline.
- **A note sounds exactly while its own length and its source's turn overlap.** So a launch or a stop releases held notes, and going back to the Arrangement in the middle of a long note brings that note back in.
- While the song loops, launch points follow its own bars around the loop, and the start of the loop is always one. A launched clip keeps its own time and doesn't restart with the loop.
- Each pass of the loop is a take of its own. The whole performance can also be written out as one long Arrangement.
- `Capture` keeps the last whole pass that differs from the song, or the pass under way if none does. Someone who has just played something good presses it a little into the next pass.
- A loop lasts at least a beat. It can change while it plays, also to nothing. Every track and every device is told of one frame from which it holds, no earlier than what has been handed over. If the song is behind the end of the new loop by then, it plays on. A loop that ends on that very frame comes back once more.
- A captured take is an ordinary Arrangement. Playing it without the Launcher gives the same notes on the same frames, and the same samples from the same devices. The Arrangement underneath is kept. Compare at the same playback rate. [A return in the middle of a sound](#a-sound-across-a-captured-return) can add a fade if the take starts there.

### Slice pads

Slice sound puts a boundary on the same Arrangement beat on every selected
track, before track offsets. Leave each turn playing as though it had never
been split. The pad for the interval [a,b) plays the selected **audio** as
a new attack, with its own clips. It has the same duration in beats, rests,
directions, gains and rates. A join supplies its incoming sound. Keep a drawn
attack if the sound starts there without a join. At a new end use a short
fade out (1/750 second) unless there is one already.

For each cut in that interval, take its surviving part [s,e).

- At fixed speed, count the frames from its original start to s and from
  s to e, at the rate and tempo when slicing. Add the first distance to
  the reading's advance. The new advance plus the second distance is the
  limit. Both are in seconds from the same origin. Respect an earlier end and keep the original filter
  interval. Moving the pad or slowing the song cannot reveal the next hit.
- Following the beat, let x and y be the recording ages at s and e, limited
  to T − F. Use [F+x,F+y) forwards or [T−y,T−x) backwards. Leave the map
  shared. Start the attack at age zero in both cases.

A pad lands on the first frame reachable by **all** tracks of its bank,
including both sides of a device change. It replaces what those tracks play
and stops them after b − a, including over a loop return. A track resting
for this pad stops at the start. No other track changes. A new hit replaces
the previous end if it gets there first. Commit the start and stop together
or neither. Capture both as usual. Back to Arrangement still hands back.

**Example.** At 120 BPM and 48 kHz a hit on the second quarter of a
two-quarter recording begins on frame 24,000. At 60 BPM the pad still
begins there. A fixed reading runs for at most 24,000 frames and a mapped
one for 48,000. In reverse with the same map the first frame is 23,999.
Hit a pad of one quarter at beat 0 and another at ½. The second plays
through beat 1 and stops at 1½.

**Bounds and test.** At most 128 pads per bank, each at least a 256th
note. Apply the clip expansion budget before copying. Exercise the above
positions, retrigger, a linked pair, a rest and a loop. Compare the split
with the original and the performance with Capture, reopen and export,
including sounds read from disk.

**Tested.** [At 174 BPM](../crates/headless/tests/sounds/slicing.rs) a hit
on frame 13,000 across a return stops at 29,552 in either engine with
blocks of 37, 128, 256, 480, 512 and 1,024 frames. The same tests cover
a fractional start on a ramp, two microphones and the first 200 ms from
disk. [Joining into a pad](../crates/project/tests/crossfades.rs) after
a skip leaves its far edge alone, forwards and backwards.

### The cause of a late launch

For a launch moved to a later bar, keep the track the scheduler
says held it back. Take the largest device delay on its path in
the engine furthest ahead on that track. Keep that name and frame
count with the launch. A later device edit cannot change the past.
One shared name per affected path and one reference per waiting
switch suffice. This does not change a deadline.

At 48 kHz and 120 BPM press a drum slot 50 ms before the bar. With
3,072 frames of lookahead on drums and 6,144 on bass, say 64 ms for
that slot. The whole scene waits for bass and says 128 ms. Check the
[slot](../crates/studio/tests/studio/launching.rs) and
[scene](../crates/studio/tests/studio/main.rs), including changing
the contents of an already queued slot.

### A launch without its scene

When devices change, the player includes the files and edited ranges
needed by the launches it remembers. Start at the earliest frame the new
devices might play to warm up. Include a late track's nudge. Include
every switch after that frame. Put the file after any instrument and
sends, before a live input. Check the finished graph as usual.

**Tested.** With a buffer of 256 frames at 48 kHz, launch a reversed file
on beat 1, counting from zero. Remove its scene after 64,000 frames.
Playback used to diverge at frame 64,768. The first 192,000 frames now
agree bit for bit with the source in reverse after one beat of silence.
So does the export after Capture, save and reopen. Other cases cover a
launch waiting for its beat, another file on the same track, a missing
file that returns and a queued stop.

### Edits while a take waits

A take remembers which placements and points it started from. Match the
track, clip and lane by identity. Leave an unchanged line alone. On a
changed line compare the interval from the first difference through the
last. Keep later edits on either side. A whole turn counts as one, even
when the editor shows its splits. At a shared beat keep the jump together.
A new turn can start exactly where the previous one ends.

If a later edit overlaps that interval, [keep both versions](proposals/recording.md#edits-after-stop).
Do not guess which the player meant. Writing out a whole loop changes
the timeline, so compare a changed line as a whole in that case.

If the original clip has gone, write the part used from the take.
As with an earlier recording whose Capture was undone, bring along
the missing files and beat maps from the version kept with the take.
Resolve both sides of a crossfade. Leave unrelated files behind.
A recording from this run can stand on its own tape until there is
a file. If even one source still cannot be identified, keep the take
and song apart. Offer Undo when it can restore the source. Never
write just the available cuts.

**Example and test.** At 48 kHz and 120 BPM, launch at quarter four,
stop at eight, then undo the import. With or without an overdub, a
reopened Capture after restoring the source must play the file from
frame 96,000. Repeat after closing with the take still waiting.
Check that removing just the outgoing file from both versions
also refuses the whole Capture. A launch whose clip still exists follows its current edits.

**Tested.** At 48 kHz, launch drums, stop and add a bass phrase on
quarter 260 and a point there. Both used to disappear on Capture.
Both survive Capture, Undo, Redo and reopening. The
[pending take tests](../crates/studio/tests/pending.rs) also put a
second phrase on the drums and an overlapping one on the bass.

### Exact lengths at Capture

On a straight run, keep the placements on an untouched track whole.
Write new notes and recordings over them. When measuring a piece between
two beats, cancel shared factors before refusing a fraction that would
otherwise overflow. The stored length and end still have to fit.

**Tested.** In `studio/tests/recording/refused.rs`, starting a clip at
32 + 1/2⁶⁴ quarters used to lose a four-quarter length to a product of
two denominators. The result is exactly 4. A different edit needs the
difference of 457/75 and 5 + 1/2¹²³. Its reduced denominator is
75 × 2¹²³, beyond a positive signed 128-bit integer. [Refuse that take
and keep the last complete copy](proposals/recording.md#when-capture-cannot-write-the-take).

### Tempo across repeated passes

Writing out a whole performance uses the last accepted tempo map of each pass. An edit has to agree on the part already played in that pass, including a ramp under way. The next pass can change its future again. Keep the first target at the outgoing end of a ramp, then hold there. A ramp with no target in this pass must never aim at a point on the next pass. If the loop cuts a changing ramp at a speed the map cannot store, refuse the whole performance. A single take keeps the song's tempo and bars.

**Tested.** At 48 kHz, loop four quarters at 120 BPM. On the second pass set 240 BPM from quarter 2. The last kick of the first pass used to move to frame 60,000. It stays at 72,000 through live playback, export and reopen in `a_tempo_edited_on_the_second_pass_leaves_the_first_intact_in_the_export`. The 300 cases in `random_performances_sound_like_their_definition_at_any_tempo` now check replay or refusal even after a tempo edit inside a loop. These are tests, without a proof for every map.

## Playing live

The live engine comes in two halves. One is told what to play, and may be busy. The other fills the sound card's buffer, and never allocates, locks or waits, except for the limited time offered to plugins below. They share one stretch of time, `ahead`: notes are handed over that long before they are needed, and a launch has to be made that much earlier.

- A note handed over too late is played at once and counted. Offline, it is an error.
- A plugin that is too slow is silent for that block, and isn't asked again before it has caught up. The [wait limit](#one-request-from-the-sound-card) counts the whole request. Offline there is no such limit.
- A [long sound](proposals/long-sounds.md) is read from the disk while it plays. Frames that haven't come in time are silent and counted, and what comes after them is still in time. No others are heard in their place. Offline, the engine waits for them. Prepare [the first frame of a launch](#the-first-frame-of-a-launch) before the launch is requested.
- A live engine keeps each local processor on the audio thread. A helper that holds the only copy can stop the whole mix if the system pauses it. Only offline rendering can [lend that work to another thread](decisions/0007-live-processors.md). This changes who does the work. All inputs, event times and alignment rules stay the same.
- A device that puts out something that is not a number goes quiet for good, and the rest plays on. Offline, it stops the render and is named.
- A plugin that says it failed to process a block is silent for that block, and is asked again for the next. Offline, it stops the render and is named as well.
- If the engine can't go on exactly, everything goes silent and it says why.
- The last step before the sound card limits everything to full scale and turns nonsense into silence. It never touches an export.

### One request from the sound card

One request has one start, one length and one time at the speakers.
A shorter piece of it, a transport split, an edit or a change of
engine does not start the clock again. Use the full length for
[controller timing](#playing-by-hand). Count the frames already done
once, even for an engine that first plays in the middle. At the
monitor, offset the first timestamp by those frames at the output
rate, rounding down to nanoseconds once. An unknown time stays
unknown through all the pieces.

Ask independent plugins as soon as their inputs are ready. In
a chain that can be after an earlier reply. In a whole request
offer each plugin at most half its duration or 3 ms, whichever
is less. Subtract time already spent collecting its answers.
Stop offering any wait to anyone at three quarters of the request,
including time spent on other work. Round each limit down to
nanoseconds. Always check for a reply that is ready. These limits
bound permission to wait. The system can wake us later.

At 96 kHz, 32 frames give one plugin at most 166,666 ns. At 48 kHz
a request for 2,400 frames takes 50 ms and is filled in 1,024,
1,024 and 352 frames. A turn at the start still has a margin
of 2,496 frames when the last piece begins. At 40 ms, even a
plugin first contacted then gets zero wait. Test with a set clock,
a recording remote and a change of stage across the split. Check
that a new request renews the budget and that export has no such
cutoff.

**Measured, 24 December 2026.** The jam ran for 30 seconds on a Mac mini's built-in output, 256 frames at a time at 48 kHz, with notes handed over 50 ms ahead. Of 5,683 callbacks none was missed. The slowest took 2.5% of its time, while the whole test suite compiled and ran beside it. What reached the sound card was, sample for sample, what the captured take replays. This says nothing about other computers, long sessions or the delay between a gesture and the sound. `just play` runs it, and `just play demo` performs by itself.

### The first frame of a launch

Keep the file pages for the first sound of a clip at its next possible
launch. Predict the bar with the same route and the same earliest editable
frame as the launch itself. A slot can reach an earlier bar than its whole
scene. Check both and keep a queued launch until it is heard. Reconsider
the bar as the handover moves and when the tempo, loop or song changes,
even when the devices stay the same. A queued launch belongs to the
performance. Removing its last slot leaves its place in that queue, even
when an earlier stop is still to come. Keep each such opening on the same
budget as the slots. A clip on its own asks for no space.

Use the normal cues for the first frame, on each side of a crossfade.
They include the age already played, direction, file rate, speed and
the position on a beat map. A slip in an Arrangement placement can put
the first frame of a clip inside a cut too. A reading which starts on
a fractional position needs the filter's neighbours in the original file.

**Example.** At 48 kHz and 120 BPM a cut with six quarters of offset and
no other edits needs frame 144,000 at a launch. From the other end of
a reversed 480,000-frame file it needs 335,999. At 60 BPM the forward
start is 288,000. If only the last two of the six quarters are at 60,
it is 192,000. A map of 24,000 file frames per beat still needs 144,000
at a whole-frame launch. Queue a launch at quarter four, remove the slot
and slow only quarters two to four to 60 BPM. The launch now lands at
frame 144,000. Test the next 9,600 frames from file frame 192,000, or
287,999 going backwards, with the reader stopped after the edit.

At 120 BPM another cut an eighth of a quarter later, with twelve quarters
of offset, jumps to frame 288,000 after only 3,000 output frames. Reading
on from 144,000 cannot reach it. Include new attacks and changes of file
in the first 200 ms from the first sound, in both directions. Give every
launch its nearest two pages before a later attack or continuation. A
change on the first frame outside that interval belongs to the usual
handover.

**Limit and test.** Ask off the audio thread. Bound the preview by the
ordinary scheduler's limits on turns and motions. If the longer window
cannot be scheduled, still ask for its first frame when possible. Test
the jump above with the disk stopped, and two slots with room only
for their first pages. Give the starts at most half of the page cache. A request guarantees neither space nor a deadline.
An edit or jump can leave no time for the read. Never delay the launch or
substitute the wrong frame. With room and time to fill the cache, stop
the disk before asking for the launch and compare the first 200 ms with
the original, including an edit that changes only tempo. Count lost frames
separately and check live playback without room too. [Tested with a stopped
reader](../crates/headless/tests/sounds/starts.rs) and [in rehearsal with
a real file](../crates/studio/tests/sounds/long.rs).

## Starting, stopping and resting

The sound card and an engine run for as long as a project is open. The song is something that rolls or doesn't inside them, and **an engine rolls at most once**. It begins at rest or with a run, and a run ends at rest. Why it is done this way, and what we rejected, is in [the proposal](proposals/always-on.md).

**A start is a new epoch with new devices.** Whatever still sounds fades out over 256 frames, and the next frame is the first of the run. If everything is asleep there is nothing to fade, and that is the first frame of the next buffer. The two never play side by side. So from its first frame on, a run is sample for sample what an export of it would be, whatever was played before. The price is that pressing play cuts a tail that is still ringing, and that a plugin starts over. A scene that starts the song is part of the start.

**A stop is the same engine going on.** The audio thread chooses the frame, at the start of its next buffer, because only it knows what has not been played yet. Every device stops at that same moment of the song, when that moment reaches it. Before asking, the player hands over the rest of what could fall before the stop, even to tracks that start late.

- What was handed over for that moment or later is dropped, apart from the mix. Every key that is down goes up there, whoever pressed it.
- From there on the transport reads as stopped, and a plugin is told so.
- What was played before is heard to its end, and rings out. So a stop is heard as late as everything else: after the latency of the slowest track.
- The performance ends when it is asked for, and its take is made from what had been heard by then.
- New devices that were on their way in are given up and made again, because they had already played past that moment.

**At rest there are hands and live inputs.** Keys, monitored inputs and changes of devices work as they do during a run, with the same latency and the same hand-over. What is played is no part of a take, because there is no beat to put it on. A beat-synced device has no beats either. Our gate stays open then, so that it can be played through. The song rests at the tempo of its place, and keeps it when that changes. Another one needs a new engine, which comes in the way a start does.

**What sleeps costs next to nothing.** An engine at rest falls asleep once nothing in it has been louder than −120 dB for a second, plus the longest that any device remembers, plus the latency of the graph. Nothing may have been sent to it either, no [sample](#sampler) can still be playing, every plugin has to say that it can rest, and no plugin's window may be open. It puts out exact zeros then, and its frames stand still. The next key wakes it, and is heard after the same time as any other. A plugin is told how long nobody asked it for anything.

A sound card that goes away at rest is opened again by the next key or start, at the rate that it has then. Say if that has to be another output or a change in rate cannot be made safely.

**Changing rate with a plugin.** Before replacing any worker at a
different rate, keep its latest settings. Ask on the editing thread,
after processing pending notifications. Allow the same 500 ms in
total as Save. A switch from 48 to 44.1 kHz after a gain change from
0.25 to 0.75 must give the new instance 0.75. A switch at the same
rate keeps the workers and needs no query.

If any running plugin cannot answer, restore the previous request
when possible. Never start a stream at a different rate from the
song or replace the workers with older settings. If the original
rate has gone, leave playback stopped until a player tries again.
While stopped the last accepted rate still applies to edits and
exports. A window update on its own never retries the switch.
A chord queued while the output is gone gets one settings deadline
per batch, including its releases. A release alone never reopens an
output. Drain every refused key so later keys can reach the new stream
directly. Stop input monitoring on failure. A different song starts
at the output's current rate.
[Rehearsals](../crates/studio/tests/on_disk/rates.rs) check both
directions, a missing output, a silent plugin and Save and Open.

A change of sound card buffer at rest ends the old stream with the usual fade. The new stream has a fresh clock. The size requested by the user has no part in compensation. Use the frames the device actually supplies. A change of audio output is the same change, and can bring another sample rate. **Tested** at 32, 64, 128, 256, 512 and 1,024 frames. After the fade the live song matches the reference engine bit for bit in [a rehearsal](../crates/studio/tests/resting.rs). A change of output is **tested** with [simulated ones](../crates/studio/tests/outputs.rs) at 48 and 44.1 kHz. So is what was recorded [before the change](../crates/studio/tests/recording/outputs.rs), also after a restart: a take is played at the rate that it was heard at for as long as it needs its tapes, and its file has that rate. With real ones it is unknown.

**Measured, 25 December 2026,** on a Mac mini's built-in output at 48 kHz and 256 frames, while other programs were being built, and many more of them for the numbers of now (`cargo run --release -p desktop --example ready`). Of the times below, 129.3 ms are the latency of the devices.

| | Before | Now |
|---|---:|---:|
| From a key to its sound, stopped | never | 136.6 ms, 20 times out of 20 |
| From play to the first beat | 170 ms | 135 ms |
| An open project that is silent, 2 tracks | 0.05% of a core | 0.17% |
| The same with 64 tracks | 0.05% | 0.20% |

For comparison, playing takes 1.8% with 2 tracks and 15% with 64. macOS itself spends about 2% of a core more on any program that has an output open. A plugin in a process of its own takes 0.25% while it rests.

## Starting part way

A song can start from any beat. Its frames and beats still count from the song's own first beat, so a bar, a loop and a take mean the same thing wherever playing began. Nothing before the start is played. Notes already under way there come in, and controls are set to where they are. A song that starts at the end of its loop or later never comes back to it.

If nothing sounds before the start, what is heard is, sample for sample, the rest of the whole song. Otherwise a tail from before it, such as an echo, is missing.

New devices are never warmed up from before the start, because then they would play what nobody heard.

## Exporting

An export uses the same graph, devices and scheduler as playback. Our own devices must give the same samples on each computer. [Selected songs](reviews/2026-12-29.md#an-entire-performance) matched their saved hashes on macOS, Linux, Windows and WebAssembly. Each file has its own technical wait removed, once, so beat 1 is the first sample. If a track is nudged early, every file starts early by the same amount and the export says how much. Tails ring out until everything has been silent for two seconds, and an export that gives up after thirty says so.

An export goes to disk as it is rendered, so its length and the number of tracks are not limited by memory. It always makes a new folder and never writes over anything. One that is stopped or fails leaves nothing behind.

It begins once every plugin of the song runs or has been given up. That can take minutes while plugins are still being looked for, so there is no limit of its own that could end a good export. Meanwhile it says which plugin it waits for, and it can be stopped at any moment. One that was given up by then is left out, as when the song is played, and the export says so. One that is given up later ends it.

Silence in a file is never a failure that nobody was told of. If a plugin that runs fails, gives no answer or puts out something that is not a number, the export stops and says which device that was and where in the song, to about 20 ms: `Exact on Bass failed at 17.3`. If the file of a long sound can't be read any more, or has changed since it was checked, the export stops and names that sound. Silence that is meant doesn't stop it, and neither does a plugin without an output, or a VST3 that says "false" where it means nothing by it. One that is started again in the middle is waited for. Tested with our own test plugin: failures, nonsense and silence as CLAP and as VST3, a crash and a new start as CLAP only.

Stems are taken where each track enters the master, after its volume, pan and mute, with sidechains intact. A group is one stem, and so is a return. They must add up to what the master was given, to the last bit. The [sum test](../crates/headless/tests/routing.rs) compares bits after treating both signs of zero alike. They add up to the finished mix too, unless a device, the volume, pan or mute on the master changes it. See [the moving master](../crates/headless/tests/mixer.rs).

## Bounce in place

Bounce prints the selected Arrangement sources once, up to and
including each instrument. Play the selected placements alone at
their original song positions with the song's tempo, groove,
instrument settings and lanes. Begin the render at song zero so an
instrument still sees the right musical time. A split that holds a
note across a cut has to be chosen as a whole. Do not restart the
held note at the split. A note on a track without an instrument
cannot be printed.

Make one ordinary stereo recording per selected track. For clips
without notes leave the instrument out of the render. Take the sound
before any effects, group inputs, sends, volume, pan, mute, solo or
master. These stay live. So does the track offset. The isolated
render uses zero offset and no live input or metronome. Remove the
technical latency of the render once as for export. In the file,
frame zero is the first frame at or after the first selected beat.
On playback put that frame on the same beat. Both engines then apply
the current offset and chain once. The file is in frames at the
output rate. A later tempo change moves the start with its beat
and leaves the samples at recorded speed.

Include rests between selected clips on a track. Never replace an
unselected clip or play over it. Stop the source at the end of the
last selected placement. Keep at least the selected length. Include
a sounding release up to the last frame above the export threshold,
counting up to two seconds of quiet and at most thirty seconds of
tail. Refuse a tail that was cut short, would reach into another
placement or has no exact end frame. Extra releases of live effects
belong to those effects. Isolation can change how an instrument
responds compared to playing it with other notes.

At 48 kHz and 120 BPM the phrase from beat 2 to beat 4 has 48,000
frames. An attack at beat 3 goes at frame 24,000 of the file. On a
track set 5 ms early it is heard at song frame 71,760. Changing the
offset to 5 ms late moves it to 72,240. A 1,440-frame release extends
the file to 49,440 frames. After a bounce the release counts towards
the end of the Arrangement. A track 240 frames early can leave 240
frames of silence between the end of its release and that last beat.
Test the saved frames and the resulting
mix and stems, including a grouped track with a send, in the
[bounce tests](../crates/studio/tests/bounce.rs).

## Changing latency

If a path's latency goes from `a` to `b` between two frames, the source moves by `1 + a − b` instead of 1. That is continuous only when `a = b`. Moving a delay tap while audio runs therefore always repeats or skips material, and a crossfade can hide the click but not the jump.

So a latency change either fits inside latency that was already reserved, or it ends the epoch and starts a new one that is primed first. Events from the old epoch are moved or cancelled, never lost or replayed.

**Reserve it where it changes.** A device that can switch between a fast and a slow mode always declares the slow one, and holds its fast mode back to match. Switching then changes no latency at all, so nothing after it has to hear a stretch of the song twice. Padding kept at the end of the chain can't do this, because every device in between would still jump. Oversampling works this way. After a 64-frame fade the sound is, sample for sample, what it would have been with oversampling on from the start.

**The first strike in Drive, sound version 2.** Until and including
the first frame of nonzero input after gain on either channel,
take the mode on that frame as an initial setting. There is no
earlier signal to fade out. Apply this choice at the same 32-frame
delay as the switch itself. The very next input frame and every
later one use the normal fade. Keep one bit for the pair. A rest,
another block, a loop or a handover that keeps the device cannot
bring the first strike back. The test for silence is exact.

At 48 kHz, putting 6,144 frames of compensated lookahead before
an oversampled bass must leave its first 64 output frames unchanged.
Set the mode directly, from a macro or by a point on the first
beat. Compare all 96,000 frames with [two ordinary tracks](../crates/headless/tests/macros.rs),
check [both channels](../crates/headless/src/drive/tests.rs) and
test switching [while playing](../crates/headless/tests/slice/oversampling.rs).
Version 1 starts plain and takes its first setting as a turn.
[Its saved song](../crates/headless/tests/frozen/controls.rs) keeps
the same samples at 44.1, 48 and 96 kHz.

**Anything else starts a new epoch, in a second engine.** That goes for adding or removing a device, or a latency nobody reserved. At one exact frame the sound fades from the old engine to the new one over 256 frames. Both know which moment of the song they are playing, so it doesn't jump, even when the total latency changes. If the new engine doesn't work, the old one plays on and nobody hears anything.

**A device that stays is never made again.** It has one state and hears one stream of time, so both engines share it, and it never notices the change. That goes for plugins and for our own devices alike. One of ours stays if it is the same part of the song with the same settings. What it says is written down by the frame of its track. The engine that is further along with it asks it for more, and the other reads what it said.

- What an edit has nothing to do with is the same to the bit, before, during and after it, however long the song has played.
- A device that hears something else from then on keeps what it remembers. An echo behind a track that was deleted rings out. What it hears slides over 256 frames from one chain to the next, because it can't hear both.
- While a device accepts its work, every note reaches it once. A key still down on both sides of a change keeps sounding. Editing its touch does not strike it a second time. An engine that takes over first puts right any key or setting that the device has wrong. Missing keys come back in strike order.
- One of our own that has put out something that isn't a number is made again.

**A device that is new hears what was before.** Start at an earlier point in the song. Allow as long as the new devices remember and a second more, up to 10 s. Start no earlier than the note history of every edited track allows. Notes under way there come in, and controls are set to where they are. If that takes more than 64 devices, the new device starts with silence behind it instead. An offline request for the whole past fails if the notes needed for it are gone. A change to the score does not record every previous sound or control value.

- While both engines exist, a launch has to be in time for both.
- The new engine catches up by itself only to where the words of the shared devices end. The rest happens on the audio thread, which plays the new engine faster than the old one until both are at the same moment. That is as much as the latency that was added, up to one second. With few devices it is twice as fast, and with very many only an eighth faster, so that there is time for it.
- If the plugins of one track get ahead and those of another fall behind by less than 8 frames, those few frames are missing from the sound that fades out.

### When a plugin cannot take a block

A refused block cannot sound later in its old place. A tap that
began and ended there is lost. Before the next block, release
keys that ended. If a key already down was struck again, release
the old strike too. Give the device the missing held keys, oldest
first. The surviving strikes in refused blocks come last, once,
with their actual velocity and tuning, even across an edit. A new
performance clears those strikes.

**Bound.** Each key has one place in a fixed list. A strike or
release changes at most two neighbours. To remember a refusal,
read at most 4,096 new events and 128 earlier strikes backwards.
Keep the last gesture per key. A release leaves no strike to
remember. Besides ordinary events, reserve room for 128 settings,
128 releases and 128 strikes. No device is asked for a prefix of
a request.

**Tested.** A [simulated instrument](../crates/engine/tests/engine/remote/recovery.rs)
that refused frames [256, 512) used to hear keys 48, 64, 76 at
512. It now hears 76, 48, 64 as played. Previously a repeated
60 was lost. The next request now has a release and the new
strike, even if the score changed in between. A full request
and all 384 repairs took no heap space in the callback.
[A separate check](../crates/engine/src/keys.rs) compares the
held keys with an ordered list after each of 4,610 gestures.

Restoring a VST3 state between blocks once stopped processing.
Some instruments reset their voices on that call. Hand the
processor back without stopping it. A [synthetic instrument](../crates/plugin-worker/tests/vst3.rs)
keeps the note on both sides of the restore and releases it on
frame 63 of the next block. The host [refuses work during the
restore](SECURITY.md#3-plugins-are-contained-for-reliability)
so the engine knows what to put right. A plugin may still reset
its own voices when it reads state.

### Which keys a new instrument hears

A device warming up on either track must hear the written notes
already handed over, even if someone has since drawn or deleted a
note. This includes which keys were silent. A second edit during
warm-up starts at the first frame not already sent on that track.
The old and new devices can have reached different frames.

**Bound.** Remember the last 65,536 written note messages per track
at most, in whole frames. At the left edge keep the last release
and any surviving strike for each of the 128 keys. An earlier
release cannot end a later strike. An earlier strike on the same
key has already been replaced or released. The live player can
forget older messages once outside its warm-up and the allowance
for both engines' latency. The song keeps the full duration of a
held note. This limit applies only to retracing the past.

An unedited score can still supply notes from before the retained
span. If a replacement begins there, remember how far the previous
instrument got. Keep its deadline for scene launches, loops and
tempo changes. Before accepting an edit, finish reading the old score
up to that deadline in a copy. A written release that ended a finger
still counts, even before the new instrument's first frame. If the
history needed for the change exceeds the limit, refuse the change.
Never go back to a changed score to reconstruct a missing interval.

**Tested.** At 120 BPM and 48 kHz, draw a three-beat note at beat
one after frame 32,768. Add Drive to a different track at 49,152.
Bass used to enter before frame 53,000. Now it stays silent until
the next turn. With a hand still down, delete a note that released
it at frame 10,000. Adding Drive at 524,288 used to bring it back.
The [live mix and export](../crates/headless/tests/touch/unison.rs)
stay quiet at all six block sizes. Both engines also play the
reopened take at 256 frames. A [window into the past](../crates/model/tests/touch/handed.rs)
checks the memory limit over 32,770 turns. The same tests compare
3,960 combinations of edit, touch and join against the events of
a single key worked out by hand.

**Tested beyond the limit.** At 48 kHz a [dense clip](../crates/headless/tests/touch/unison.rs)
plays 4,320 chords of eight notes. Replace the bass, erase the notes
that have finished and replace it again. With 256-frame callbacks,
a 2,400-frame lead and up to 480,000 frames of warm-up, the live
instrument used to strike a released key again. Now both playback
and export stay below the smallest positive normal sample at the
end. Other tests cover an edit while a release is still on its way
and a launch requested before the last scheduled frame.

**Jumping forwards.** On an unchanged score find the first written
release after each press still in question. Stop at the next gesture
on the key or at the entry frame, inclusive. A press at the same
frame follows that release. Keep its velocity and order by reading
just that frame. A later entry must still honour any deadline beyond
it. After an edit the same history limit applies as before.

**Bound.** Given the last release by a frame, the question of
whether there was one after the press can change only from no to
yes. A search between two signed 64-bit frames takes at most 64
halvings after the first lookup. This bounds the number of lookups
per press. It does not bound the work of each look back through
tempo changes, launches or passes.

**Tested.** An [entry after 39,999 turns](../crates/model/tests/touch/handed.rs)
used to fail or sound a released key. The other key stays down and
the take keeps the release at frame 168,000. The tests also cover
260 combinations of press, sent frames and edit order, a scene
stop, repeated presses and moving a replacement twice before it
plays.

**Capture.** Keep the frame, release speed and order of the first
written release that ended a finger's note. If an edit took that
release away, apply it to that note while writing the take. A later
physical release can still stop a new strike on the same key. A
repeated press on the release frame keeps its own attack. The
other notes of the song still follow the edited clip.

Keep the original frame, touch and order of each strike. A key still
held by a hand can already have been released by the song. The same
holds the other way round. Give the new device the surviving strikes
in order, once per pitch. A release or a new strike on the joining
frame takes the place of the old one. A written note whose attack
has gone quiet still owes its release to any new hand on that key.

**Bound.** Only the first block looks back. For notes certain to
sound, find the repeat containing the last possible attack and look
back one complete repeat. Each note lies inside one repeat. Any
earlier release has a later copy in the complete repeat, even if a
short tap needed one frame. A held key can require earlier passes
of the Arrangement. Stop at a release or at the strike. A pitch
absent from all clips on that track needs no search.

With chance, no such later copy is guaranteed. Search backwards
as far as the strike if needed. Only the question *has a release
occurred since the strike by this frame?* is monotone. Count at
most 1,048,576 turns and candidate notes, including misses, per
backward search through varying repeats. Refuse a jump beyond
that work before handing over the keys. Test a note that sounds
once and then misses thousands of times. Its release must still
cancel a hand after a jump. A second pitch survives, and both
survive if the note never played.

**Tested.** Hold key 60 over a bass note that ends on frame 10,000.
Replace the bass at 524,288. The release is outside the ten-second
history. The peak after the change used to be 1.406 before limiting.
It stays below the smallest normal single-precision value from
580,000 to 614,400 at 48 kHz, with blocks of 64, 256 and 1,024
[including export](../crates/headless/tests/touch/unison.rs).
[Bounded check](../crates/model/tests/touch/pickup.rs) against a
one-key instrument stepped by hand, 4,590 choices of attack,
release, velocity and join among three taps. Separate tests cover
a launch, a loop, a second strike and a chord from both sources.

**Measured.** On an M2 Pro, `cargo run --release -p model --example
joining` prepares the first 256 frames after joining a one-bar loop
at 174 BPM. One hand has been released by the song and one is on a
pitch absent from the clip. At 256 passes a first implementation
walked the repeats in every pass for 311 ms. After limiting the
search the median of five runs after a warm-up was 18.9 µs.
At 62,640 passes it was 19.0 µs. This measures one case in memory,
without a driver. It gives no upper bound on the time for other songs.

If the track stopped, or a new launch has none of the remaining
pitches, look back to the switch. The old source can still release
a note there. In the Arrangement keep the intro and the pass that
changed the loop or tempo. Skip later returns only if the repeated
beats cannot contain any of those pitches. Check both sides of a
clip that wraps. Work in beats. A tap missed on one pass can sound
on the next. If a calculation does not fit, search as before.

**Bounded check.** Step an eight-beat phrase by hand at 48 kHz and
120 BPM. The same test file covers 48,636 combinations of note,
slip, loop and strike with a quiet beat to join on.

**Measured.** With the same setup at 62,640 one-bar returns (24 hours)
a pitch heard only in an opening clip took 1.57 s to settle. Skipping
those returns took 13.7 µs. A replacement launch fell from 1.35 s
to 8.2 µs. The ordinary repeating bar took 18.4 and 26.3 µs in
these runs. No speedup is claimed for it. If the repeated part can
still release the pitch, the search can still go back many passes.

## Playing by hand

This holds whether or not the song plays. Only what is said about takes needs a song.

For a controller the clock starts when [the studio receives the message](../crates/studio/src/controller.rs). The [host](../crates/host/src/midi.rs) leaves out the driver's timestamp. The time from the physical key to receipt is unknown.

A key goes into its instrument ahead of the notes that are already waiting. The target is one buffer and 2 ms after receipt, wherever in a buffer that falls. After that it takes as long to be heard as everything else on its track.

- A take has the key where the song was *heard* when it was pressed, because that is what it was played to. So a take is earlier than what was monitored, by exactly the latency.
- Wherever there are played notes, a take has a new clip of whole bars. It also holds what the track was playing there, so nothing is lost or played twice. It never begins or ends in the middle of a note.
- A key that is pressed while the song holds the same one starts it again, and the first to let go ends it, as an instrument does. If both start it on the same frame, a take has the harder one.
- The controller remembers the MIDI channel and the track where the key started. On one track the show [shares a pitch across channels](reviews/2026-12-29.md#what-the-next-work-needs). A second press on that pitch ends the first strike and the first lift ends the new one. This limits independent expression. Changing tracks leaves it there. Playing the same key again on that channel on a different track releases the old note at the new press. The release has velocity zero. Tested with the simulated sound card, including a press while the output is reopening.
- A take has every key as hard as it was pressed and let go. The 7 bits of MIDI 1.0 become 16 by the rule of MIDI 2.0 (M2-115-U, 3.3), so 0 stays 0, 64 is still the middle and 127 is all there is. Where MIDI is read, and nowhere else, a key that is pressed with 0 is one that is let go, without saying how fast.
- End a held key at the chosen end of the take. A release exactly there keeps its speed and order. A later one contributes neither, even if both beats land on the same frame. [Tested](../crates/model/tests/touch.rs) with a cut on frame 2,048 and half a frame earlier, at 48 kHz and all six buffer sizes.
- The shortest tap lasts a frame. If there is no room to send a release, try again. Never send it before its attack.
- While new devices take over there are two engines, and a key goes to both or to neither. Both are asked for room before either is told, with room for letting go, and without it the key is refused: it isn't heard, and no take has it. This is tested with either of them full, with an instrument that both share and with one of each.

When comparing performances, [`Rehearsal::say`](../crates/studio/src/rehearsal.rs)
receives the message at the end of the last buffer. Use the first
nanosecond on or after that boundary. At 48 kHz this rounds up by
less than one frame. For example, 32 frames take 666,666⅔ ns, so
the press comes at 666,667 ns. The rehearsal test checks that instant
and the nanosecond before it for all six buffer sizes. Time spent
drawing the window does not move the press.

With a 480-frame buffer a key pressed there
reaches the instrument 480 + 96 = 576 frames later. The
[rack test](../crates/desktop/tests/window/racks/presets.rs) once heard
the same attack at frame 570 after loading the rack and at 576 before
saving it. Check both positions and compare all 9,600 stereo frames.
The same margin holds [while stopped](../crates/studio/tests/resting.rs).
The kick starts at full level on frame 576. The bass also goes through
its drive and lookahead.

A plugin request can hold 4,096 events before repairs. Let E be the
number of scheduled events one device can receive in a block. Allow
at most min(E, 4,096 − E − 257) hand events in flight per device, or
zero if that would be negative. The input can hold twice E. The last
257 places in the request cover the engine's stop messages. Of the
hand allowance, keep 128 places for releases. Count keys waiting to
go in with the song as well as those already sent. Give a place back
only when delivery succeeds or sending fails. A request beyond the
limit fails before its first event goes to the plugin.

**Tested.** With 128 lanes, E is 3,200. Five keys tapped 410 times in a
1,024-frame block used to give the plugin 4,096 of 4,100 accepted
messages. Four keys stayed down. [The live tests](../crates/headless/tests/remote/density.rs)
count each message the player accepts, check that the plugin gets it
and count notes in the take. They also exercise all 128 keys while
the lanes move, a stop and a full block of scheduled settings.
A replacement device picked up 128 held keys alongside 3,200
settings on frame 2,304. A song one setting over its own limit
reported the error and still delivered the accepted key's release.
[Both engines](../crates/engine/tests/engine/remote.rs) refuse a
4,097-event request when a caller uses larger buffers.

**Measured, 26 December 2026.** A release build on an M2 Pro ran
the simulated instrument with 128 idle lanes and eight keys pressed
or released each block at 48 kHz. Alternate the previous build
(`ab2e240`) and the guard, eight runs of each. Drop 256 blocks and
measure 2,048. At 32 frames the median of the eight callback medians
was 3.1 µs for both. In that comparison one callback with the guard
exceeded 667 µs, none without it. In an earlier comparison neither
missed. At 64, 128, 256, 512 and 1,024 frames neither exceeded the
budget. The simulated plugin and system scheduling count in these
times. The cause of the outlier is unknown. No driver was open.

**Measured, 24 December 2026.** On a Mac mini's built-in output, 200 presses at uneven moments were all captured, none late, and within ±0.06 ms of the clock (`cargo run --release -p desktop --example keys`). How long the sound card itself takes after that is not known to us, and neither is what a real controller and its cable add.

## Recording an input

What comes in belongs to what was heard at that moment. The tape keeps the number `q` of the frame heard when that sample arrived. With a [track offset](#manual-track-offsets) of `s` frames, Capture puts that sample at track frame `q − s`. Playback adds `s` once. Change the offset afterwards to `t` and the sample moves by `t − s`. Use the offset when the track first began recording in this run, at the rate of that performance. Never move the input clock or the monitor.

At 48 kHz and 120 BPM a voice on frame 24,000 came back on frame 24,480 with a 10 ms offset and 23,520 with −10 ms. It must come back on 24,000 in both cases. Setting the first track back to zero afterwards must put it on 23,520.

- Work in whole frames before finding beats. The cut at track frame `p` reads tape frame `p + s`. Switch inputs and leave gaps on that same clock. Keep the bars around the recording and make room for its shifted edges without replacing a whole extra bar. Never ask for a negative tape frame. Before track frame zero there is no placement. Keep that lead-in in the file, and play from the first representable sample. If the entire input would fall before zero or beyond the end of the recorded passes, [refuse Capture and keep the tape](proposals/recording.md#when-capture-cannot-write-the-take).
- Count loop returns on the track, as for keys. A pass that starts at unrolled track frame 192,000 with a 480-frame offset reads from tape frame 192,480. A gap is marked on that file. The take reports when it was heard, including the track offset.
- **Bound.** At the performance rate, for every frame inside the played span, `(q − s) + s = q` exactly. Refuse an unrepresentable position. The [existing one-frame limit for fractional loops](proposals/takes.md#passes-of-a-loop) still applies. This says nothing about the accuracy of a physical clock.

- **Heard** and **arrived** are when a frame was in the air. The sound card says when it was at the edge of the hardware, by the clock of the computer, and the way from there is what the device and its stream say of themselves.
- An input and an output that are two devices have two clocks. Each is followed by a line along its moments, ten in a second, taken to be steady for ten seconds to either side.
- If they run alike to half a frame over all of a clip and at the same rate, its file has what came in, to the bit. Otherwise every frame is worked out between those that came in, by the filter that brings any sound to another rate.
- If the sound card leaves something out, on either side, what comes after that is still in time. What never arrived is silent, and is said. So is what the disk has lost of a tape: if the moments go on after the end of the file, everything up to the last of them is missing.
- What was recorded begins a second before the song does, or before somebody chose the input. It counts from when the start was asked for, and not from when the thread that writes gets to it. That thread can be held up by a disk for ten seconds, and nothing goes missing. After that the queue is full, and what no longer fits is said. A thread that came more than a second late used to lose the beginning without a word. [Tested](../crates/tape/tests/world/late.rs) with a writer that waits until the test lets it go.
- A recording replaces the audio in its span of bars. Keep the entire note across either edge. If another note crosses an extended edge, keep that one whole too. The extra space retains the original audio with its original file age. At 48 kHz and 120 BPM, recording in the middle bar of a key held from quarter 3 to 9 used to trigger it again at frames 96,000 and 192,000. Tested in `headless/tests/sounds/held.rs` at all six buffer lengths after reopening. The key starts at 72,000 and ends at 216,000.
- [An input switch](proposals/recording.md#changing-the-input-during-a-take) on frame q leaves the old take up to but excluding q. The next cut starts at q and reads frame q of its own tape. Choose the passes that the recording reached before adding room to the bar lines. A change three quarters into one bar used to replace that whole bar. Tested on both sides of the boundary in `studio/tests/recording/switching.rs`.
- Removing a recording track ends its input on the frame heard at removal. Restoring the track starts another tape. Keep silence in between, even across a bar line. Tested at 120 BPM with a track gone from quarter 16/5 to 32/5. The second clip begins at quarter 4. Its input begins 12/5 quarters into it.

**Tested** in [simulated recordings](../crates/studio/tests/recording/nudged.rs) at 48 kHz with offsets of ±10 ms. Both engines replayed the reopened voice at all six buffer sizes. The tests compare samples in exported stems after a later offset edit and after recovering two loop passes. A 2.1 s offset kept the lead-in in the file. [Two tracks](../crates/studio/tests/recording/lost.rs) heard one 480-frame gap. The take counted it once and both files kept their marks. [Switching inputs across a tempo change](../crates/model/tests/tempos/changes.rs) checks positions in the model.

**Tested.** In a rehearsal, where a microphone hears the song itself, a captured recording is the song, bit for bit and on the same frames: while it plays on, once it has stopped, in the last whole pass of a loop, and after a program that stopped in the middle. With clocks that differ by up to 250 parts in a million and moments that are off by up to a third of a frame, tones that were played in time land within a tenth of a frame, also with an input at 44.1 kHz. Twelve deliberate mistakes in the code were each noticed by a test.

**Measured, 25 December 2026**, on a Mac mini: 85 moments of its output were each within 1 ns of where they were due. The way that the built-in output says it takes is 480 frames, and a USB microphone 74. **Unknown:** whether those are right. That takes a cable from the output to the input.

## Monitoring an input

`Monitor` adds a live source to a track, after the instrument and before the effects. Clips and keys still play. The moment the source joins the graph is the occurrence at that input, like a key played by hand. The normal compensation rule holds from there on. The time at which it was played belongs to the recording and is unchanged. An export never opens or mixes in a live input.

The delay shown is the difference between when a sample arrived and when the first frame it feeds would be heard without devices, plus the longest remaining route through the graph. This includes the buffers. A slow send or sidechain still counts. During an edit the device part can show the new route before the handover ends.

An input keeps the engine awake. It has no history to give a new device. Both engines share it during an edit. If a new chain asks for more than a callback, the monitor fades out and returns when it can keep up. If it asks for less, the reader finds the current moment again. A gap in either clock calls for a fade to a new place. See [the design](proposals/monitoring.md).

**Tested with simulated clocks.** At 48 kHz and equal rates on the same clock, whole frames pass to the chain bit for bit between fades. Tests cover two readers, a split callback, stops, edits and a 6,192-frame wait on another track. At 48 and 44.1 kHz into 48 kHz with up to 250 parts per million of drift and a third of a frame of jitter, a 997 Hz tone held its pitch and level within the bounds in [the tests](../crates/tape/tests/monitoring.rs). **Unknown** on real inputs. Devices can report their latency wrongly.

## The metronome

The metronome clicks on the beats of the time signature while the song rolls. Its destination is the speakers: a beat at occurrence `q` clicks on render frame `q + A(speakers)`, the frame on which a note there would be heard. So somebody who plays exactly along with it is recorded on the beat.

- It joins after the last device and after the fade between two engines. Nothing in the graph hears it, and neither does a meter, a scope, a take or an export.
- Beats come from the same playhead that the devices follow, through every loop, tempo change, time signature and stop. A beat lands on the first frame at or after it, by the rule for every event.
- One that falls after the last frame of a pass, but before the loop's end, lands on the first frame of the next pass. If the song comes to several beats within one frame, there is one click. It is that of the last.
- Starting part way, no beat before the start clicks. After a stop, beats end where the end of the song is heard.
- While a new engine takes over, both know which moment is heard. The clicks go on as if nothing had changed.

**Tested**, with frames worked out by hand, at eight buffer lengths; with latency that changes, in 120 changes; and against a playhead that the test moves a frame at a time through every small loop. The song under it is the same to the bit. Not proven. See [the proposal](proposals/metronome.md).

## Auditioning a sound

Audition plays a file once on the selected output. It has no beat,
transport position or track. The worker checks the file and prepares up
to ten seconds at output rate, with at most 1,920,000 stereo frames.
The first frame is the floor of the chosen thousandth of the converted
length. Start at zero unless the player moves it. Keep the attack at
zero. Fade in a start inside a file and fade out a cut short of its end,
over at most 64 frames apiece. Use a quarter of the level and lower both
channels together if either would exceed a quarter of full scale.

In the sampler, **Audition sample** plays the draft at its root
with no tuning, at full strike velocity. Use the [same selection
and filters](#sampler), direction, speed and gain, starting with
the attack, as in One shot. No track, envelope, macro or lane is
playing. Keep the same duration cap, level protection and end
taper as a file audition. A reversed selection [4,12) at the
playing rate and speed one starts with frame 11 at quarter
level. Frame 4 sounds at age seven. Age eight is silent.
[Check both channels](../crates/studio/tests/sounds/sampler/editor.rs)
after changing a boundary, on cancellation, and during playback.

**Audition cursor.** After hearing $n$ output frames show the
next source frame. Use the strike's 32.32 step and round the
position down to a whole frame in listening order. Add it to
From or subtract it from To minus one. Hide the cursor outside
the view and when the audition ends. Use the full strike for
the duration at root, with no tuning. The ten-second cap limits
what is heard, never the rate of the cursor. At 48 kHz, playing
[100,960100) backwards at half speed, after 240,000 frames the
cursor is at 840,099. It disappears after 480,000 output frames.
The complete strike takes 40 seconds. The [clock](../crates/sound/src/rate/varispeed/keyboard/tests.rs)
and [view](../crates/desktop/src/sampler/wave.rs) check these bounds.

One audition at a time joins the output after both sides of any change
of engine and before the fade on closing the output. A prepared sound
can start on the first callback that has it. The song, including a
queued launch, goes on at the same frames. Neither the graph, the
meters, Capture, the recovery record nor an export receives the
audition. An open microphone can of course hear the speakers.

At a callback boundary a cancelled request that hasn't started is
silent. Let one already playing go in at most 64 more frames, even in
several shorter callbacks. Never start a replacement before the other
has ended. The audio thread takes and returns prepared buffers without
waiting or freeing them.

For example at 48 kHz, halfway through a 30-second file begins at
frame 720,000 and ends just before 1,200,000. Stop after 128 frames of a
held sound. With callbacks of 17, 31 and 32 frames, the last 16 frames
of the third contain the song alone. Check those samples, rapid changes
of choice, a launch and the resulting take and export in
[the audition tests](../crates/studio/tests/finding.rs).

## Groups, returns and the master

There is one kind of track. Any track can go into another instead of the master, and give shares of itself to others. What a track is given comes in after its instrument and before its effects. So a group is a track that others go into, a return is a track that gets shares, and the master is the last of them, with devices like any other.

- Whatever meets is aligned, by the same rule as everything else. A return with a slow device on it doesn't smear the dry sound, because that waits for it.
- A mix that nobody touched must equal the plain sum of its tracks, bit for bit. The [test of the sum](../crates/headless/tests/routing.rs) accepts either sign of zero. Nothing rounds off peaks unless somebody puts a device there.
- A share is taken after the volume and pan of its track, or before them. Mute silences both.
- While any track is soloed, a way from one track to another is only open if it leads to a soloed one or comes from there. What is in a group is soloed with it. So a soloed return is heard alone, with what is sent to it.
- No track can reach itself. An edit that would make a circle changes
  nothing. Strict reading refuses a file with a circle. On Open,
  [repair ordinary outputs and sends](../crates/project/tests/mending.rs)
  first. Then consider built-in duckers in track and device order.
  For example, if A listens to B and B to A, keep B feeding A.
  Disconnect the key on B and say so. Keep that input with a null
  port so it cannot be heard by accident after a move, a second
  key or another Open. The master can listen to any track.
  A circle that needs a [plugin connection](proposals/ports.md)
  still refuses Open, even with the plugin missing. Never choose
  which port to reassign. Bound the repair to one decision per
  key, walking only tracks already joined. Check all one- and
  two-track paths and a longer path through a group and a send
  in [routing](../crates/project/tests/routing.rs).
- A ducker listens to one key. If that input names a port we cannot
  play, keep it, tell the player and leave the key silent. Never take
  a different sound. For example, port 3 of a track that has only its
  main pair gives the same samples as no key, for the whole song.
  Check the [first second in both engines](../crates/headless/tests/described.rs)
  with the studio's 50 ms lead at 48 kHz and a kick under a bass.
  Check the first key only, even if the song also contains a second one.
- A meter shows a track at the moment when it is heard, and not when it is made.

## Plugin inputs and outputs

Each plugin runs once for each piece. Give it all connected inputs,
notes, controls and its transport together, on the input clock.
Take all its outputs from that same call. Every output has the
one latency the plugin reports. A listening input adds no extra
lookahead. The main pair through the device chain stays implicit.

A plugin input can listen to one track after its devices, before
volume, pan and mute. The other choice is after all three. A track
can receive an additional output from a plugin. Add it after its
own instrument and before its effects, with the same alignment as
a group input. It leaves the source plugin before later devices or
the source fader. It stays separate from that track's main volume,
mute and sends. Solo affects what goes into the mix. Keep working
out what other devices need to hear. Reject a path back to the
same track, even through a group, a send or an inactive connection.

At zero track offsets a kick with 100 frames of processing and a
bass with 300 meet at a compressor with 256 frames of lookahead.
The kick at its side input and the bass at its main input both
represent source frame zero on render frame 300. The compressor
outputs and the direct kick all reach the mix on frame 556. Moving
200 frames of wait before the kick source leaves 256 frames on
its direct path. Never add 256 to the key at the compressor.
[Offsets](#manual-track-offsets) still move the music, including that
track's automation. Changing a receiving fader must not move a
note or change which input it drives.

If the bass alone is soloed, a kick used as its key stays on
the key input, even after the kick fader. The kick's direct path
to the mix closes. Muting the kick silences an after-volume key
and leaves a before-volume key alone. Take the after-volume
signal from an extra output of the same mixer strip on the same
sample. Its level follows exactly the same fader ramp.

A group used only as a key still hears the tracks that feed it.
A group that is also audible has just one sound. For example,
with one of its children soloed, its other children stay out of
both its audible output and its key signal. The same rule applies
to a return and its sends. Check Solo and Mute separately for
both taps and for a group with two children.

A mono input takes the midpoint of the left and right samples. A
mono output goes to both sides. An unwritten channel is zero. A
missing output contributes nothing and can never substitute the
main sound. A named side input whose track is missing stays active
and receives zeros. In particular, a compressor must not detect a
disconnection and start listening to its main input. Check a lost
first key with a second key that is still there. Report unsupported
and changed connections even on export. A missed or failed answer
applies to all the pairs in
that request. A nonfinite value on a connected output follows
the rule for any other output. In a handover each pair has its
own recent samples. The new engine can read them without asking
a second time. Smooth a change of source independently on each
input. A changed set of active ports requires a new agreement
with the worker before routing any sound to or from that set.

While a configuration starts or cannot be matched, use the rule
for a missing device. Its effect path passes through and an
instrument and its additional outputs are silent. A retiring
instance may finish its graph, never take the place of a newer
instance that happens to have the same assignment again. Check
a change followed by immediate Undo with both old instances
still on stage. On the editing thread only, allow the same
500 ms as Save to collect the settings of all affected running
plugins together. If that fails keep the current connections.

When Undo restores a removed plugin and its worker has already
finished, pick up its last unread settings before starting a new
worker for that exact assignment. For example, if an editor moved
from 0.25 to 0.75 just before removal, the replacement and the song
both receive 0.75. Take at most one saved state from that worker,
on the editing thread, without waiting for a worker or requesting
another save. Late messages cannot replace it. [Rack tests](../crates/rack/src/minder/tests.rs)
check Undo before and after retirement and a second replacement.

A Save, Export or Bounce immediately after Undo must include these
settings even if the replacement is still starting and the window
has not refreshed. Process outstanding notices on the editing thread
before asking the running workers. A fresher reply wins. A print
alone never marks a change as saved. [Check without a window
frame](../crates/studio/tests/on_disk/printing.rs) between commands.

**Bounds and checks.** At most eight extra inputs and eight extra
outputs on one device, one stereo pair apiece, 64 saved connections
in a song. One job carries up to 1,024 frames. No per-piece allocation
or extra wait. Test unequal latencies, silence on just one pair,
a device with only a key input, an edit at a block boundary and
inside a block, a late reply, a loop and a rejected circle. Compare
both engines, Capture, saved projects and exported mix and stems.
Use the test plugin in both formats to identify each side on each
frame, then remove a connection, change its name or move its port.

## Racks

A track has one clock and one performance. A rack splits what that
performance plays. It adds no delay of its own. Every path through it
is in the same graph as the rest of the song. The rule for a group
applies at each join, including one in another rack.

- An instrument rack gives a strike to every chain whose **three**
  ranges include the key, attack velocity and selector. Both ends
  count. Keys and selector positions run from 0 to 127 and velocity
  from 0 to 65,535, in the units of the song. A selector is set before
  a strike on the same frame. It is a stepped control, rounded to the
  nearest position, halfway up. Tuning goes with the strike.
- A release, with its own velocity, goes exactly where the strike went.
  Moving the selector never cuts off a note or starts one. Striking
  the same key again ends the old strike before the new one. A stop
  sends the song's releases through the same split. A change of the
  wiring is an [edit of the devices](#editing-while-it-plays). Each
  engine remembers its own destinations while it plays. Rebuilding
  a held key on the same rack id uses the selector at the **strike**.
  A hand pressed at 11,264 with selector 0 still belongs to 0 after a
  direct turn to 100 on 16,640 and a 3,000-frame latency change. Test
  this at rest with only the second plugin replaced. For each split
  keep the latest held strike of each of the 128 keys. Compare on
  the track clock, including a strike picked up part way. Use that
  choice **once**. If a pickup, a release and a new strike all fall
  on the edit at 16,640, the pickup uses 0 and the new strike 100. Changes to
  the ranges themselves take effect with the new wiring.
- A note rack uses the same rule. Its chains may transpose by whole
  semitones before their children. Omit a result outside the keyboard.
  Merge in chain order. If two strikes reach one key the later one
  ends the earlier one and owns the release. Capture keeps the original
  keys, once, and turns of the selector in its lane. The rack plays
  them again on replay.
- Bring clips of sound, monitored inputs and other tracks into the
  track **once**, after its instrument. An effect rack gives the same
  input to each chain. There is no key or velocity in a mix. Its
  selector chooses which outputs join. The others keep running, tails
  included. At the first frame use the selected gains immediately.
  From a change onward, move each gain towards 1 or 0 by 200 divided
  by the sample rate per frame, stopping at the target.
- Add the selected audio in saved order at unity, without averaging.
  A setting inside a chain follows that device's clock. At 48 kHz,
  put 128 ms of lookahead after the second of two instruments. For a
  strike on frame 63 and no other delay, a setting just before the
  lookahead moves on 63 and one just after on 6,207. Impulses of ¼
  and ½ together give ¾ on 6,207 and in an export on 63. With the
  selector at 63, let one layer admit 0 through 63 and another 64
  through 127. Turn to 64 before letting go. Only the first hears
  the release, even at velocity zero.

**Bound and checks.** At most eight racks deep, 16 chains at a split
and 32 instruments on a track. A note rack may give one strike at
most 16 paths to the next instrument split, counting nested and
successive splits. The existing graph, queued event and plugin request
limits still apply. Refuse an overfull render, never trim a list of
releases.

**Room for a chord.** Let P be the largest number of paths one
strike can take into any single instrument. Count the product through
successive note racks, and the maximum across instruments. For N
strikes that instrument receives at most NP attacks. Every release
ends one of those attacks or one of the 128 pitches already down.
This includes an extra release before a retrigger. Keep room for E
scheduled settings, as [for keys by hand](#playing-by-hand), and
require 2NP + 128 + E ≤ 4,096. Count over a sliding interval as
long as the block or the wait for the last instrument, whichever is
longer. Reserve at most half for live keys, rounding up. Count
future presses too. The score can use every unclaimed place, so
a captured performance still fits when played back or exported in
longer blocks. With E = 1,024 and P = 16 there is room for 92
strikes, including up to 46 by hand. Test a burst of 410 taps on three
consecutive blocks. The
chord that reaches the plugin has all 16 strikes and releases for
every tap accepted. Only those taps are in the take.

**Checks.** Check the two impulses, a selector move across a held key,
the order of controls and keys, a stop, and a delayed path in a loop
on both engines. Repeat with a rack inside another and compare the
captured performance, reopened song, mix and stems.

**Tested.** [Racks](../crates/headless/tests/remote/racks.rs) checks
the two impulses and four turns of a loop with a delay longer than
the loop. An edit at rest keeps one plugin, replaces one and adds
3,000 frames of delay. An early burst of 46 taps plus 46 in the
score gives 2,944 messages, including every release. Both engines
accept 92 strikes across a block boundary and refuse 93. Eight short
callbacks also replay in long blocks and export with the same count.
The plugins in these tests are stand-ins.

## Editing while it plays

Notes, the Arrangement and control lanes can change without a new engine. Each track carries on with the edited song from the first frame that has not been handed over yet, so an edit is heard after the same latency as a launch with no grid.

- A note that was playing and is no longer there ends on that frame. No edit can leave one hanging.
- A note that the edited song would have started earlier waits for its next turn. It never comes in half way.
- A note that is sounding keeps its original attack velocity and tuning. A new release speed can reach that note if the release has yet to be handed over. Tested at 48 kHz and all six buffer sizes with a release due on frame 8,192. An edit at 4,096 reached it. One at 7,168 first affected the next note.
- A control is set again only if its own lane changed. Controls come and go like devices. Each is known by its id, so the others don't notice, and a new one is put where its lane is.
- The loop and the tempo can change too, from the first frame on that nobody has been told of. What comes after sounds, sample for sample, as if the song had always been so. A tempo that would change what has gone by is refused, and the song plays on.
- A clip that is gone falls silent, and nothing plays instead until something is launched. A launch of it that is still to come never happens. What was heard before is still in the take.

For a launch with a project clip id, match the id across an edit.
A different clip in its old slot or at its old number cannot take over.
If the id disappears, keep the source of each launch already handed
over. End it at the following switch or at the first frame this track
can still change, whichever comes first. Never extend it to the end of
the take. A switch exactly at that boundary was still pending. Keep no
more than one interval per launch, and share the source across its
repetitions. Anonymous model clips have no lasting identity to save.

**Example and test.** At 50 frames per quarter, launch at quarter four.
Remove the clip once the track has handed over frames 0 through 209.
The take keeps the ten frames from 200 through 209. A second launch at
six is cancelled. Test with a new clip at the old number, with a stop,
with Capture before the end, and through a loop. At 48 kHz, repeat with
an import, Undo, Stop, restart and compare the saved sound in the mix.

Tracks can come and go as well. Each is known by its id and not by its place, so the others don't notice: what they play, what was launched on them, the keys that are held on them and their meters stay theirs.

- One that is deleted lets go of its keys and is turned down over 5 ms, on the devices that are there. Then its devices go, with any reverb among them. What it gave to a return or to the mix rings out there.
- One that is added is heard as soon as the new devices have taken over, in the middle of whatever it plays by then. A key that is held on it waits for them too.
- One that comes back, after an undo, plays what was launched on it and has everything in the take that was played on it. Keys that were down are not struck again.
- If no track is left, the song still goes on, and one that joins does so where the song is.
- While playing, Capture writes the tracks that are there. Stop and recovery keep [what was played on removed tracks and controls](proposals/recording.md#removing-a-track-or-device) too. Restore them before capturing a stopped take.

A track that goes away releases the keys each instrument was
actually told to hold. One release per key on that instrument's
first unsent frame, at most 128 per track. Of two events on one
key the later frame wins, and a strike wins at the same frame.
Count the keys handed over, including separate messages by hand.
Reading ahead to reconstruct the score hands over nothing.

For example an instrument at frame 28,800 can be holding key 60
when its replacement is still at frame zero. The first releases
60 at 28,800. The second sends no release ahead of its first bass
setting. If it has only played up to frame 500 where key 59 is
down instead, it releases 59 at 500. Keep the take and the point
of return on Undo at the later boundary of the score in all three
cases. A release written only to finish the take is never sent to
an instrument, even on Undo at that exact frame. No finger from
before removal is struck again. [Delete during replay](../crates/model/tests/tracks.rs).
Check the [messages at a plugin](../crates/headless/tests/remote/order.rs)
and that the [other track](../crates/headless/tests/kept.rs) plays
on sample for sample, with no late events.

Solo and changes to a fader, pan or mute without a lane are edits. They are heard as soon as possible and stay out of a take. A [turn with a lane](#lanes-on-the-mixer) is an event and can be captured. Each channel moves at one unit of linear gain per 5 ms. Aim straight at the new gain from the last sample, without overshooting or restarting from an older value. Going from 1 to 0 takes 240 samples at 48 kHz and 480 at 96 kHz. Going halfway takes half as long. The last step can be smaller. Allow one frame for rounding at 44.1, 48 and 96 kHz. Check both channels against an uninterrupted drone in `a_unit_of_gain_takes_five_milliseconds_at_each_rate`. The built-in ducker hears a track before its volume, so a muted kick still ducks the bass. A plugin can also [listen after volume](#plugin-inputs-and-outputs).

A captured launch without [note chance](#note-chance) follows the clip by identity. Editing the clip before Capture changes what that launch plays. An overdub makes a separate clip for the part played over. It keeps the notes and sound pieces it took from the song when the overdub was made. Editing the original afterwards leaves that part alone. [Tested](reviews/2026-12-26b.md) with a change of file before Capture, save and reopen.

Capture keeps the splits inside each matching turn even if another turn on that track changes. An attack in the take still begins a new turn. At 120 BPM and 48 kHz a split after two quarters of a four-quarter clip used to disappear on launching four quarters later. [Bounded check](../crates/project/tests/continuations.rs) at every interior twelfth of a quarter over two turns with and without a new attack.

Each channel a plugin writes begins empty for this piece. Empty
means zero even if the preceding piece wrote sound to that channel.
For example, after 256 frames with a right channel at −0.5, a CLAP
processor that writes only the left side leaves 256 silent frames
on the right. Check [unchanged, shorter and longer pieces](../crates/plugin-worker/tests/plugin.rs)
up to the 1,024-frame worker limit. This is independent of a plugin
choosing to play its own tail.

## Controls

A CLAP device without the audio ports extension has no audio
buses. The absence of buffers never shortens a block. For example
a device with no buses receives a change at offset 7 in an
eight-frame block, writes no audio and still remembers that
change. The same block limit applies as for devices with sound.
Check both forms of this in
`no_audio_ports_and_an_absent_extension_both_have_zero_buses`.

A control is turned at an exact beat, and it reaches its device in time with the sound the device hears. A device that shapes what comes out has to hold the change back by its own latency, or it would change sound from before the beat.

A hand takes over from its first turn until [the hand lifts](#when-the-hand-lifts) or the take ends. Capture writes those parts into the lane, for each pass of the loop.

The song keeps a lane even when the device has nothing for it to turn.
Only a named setting can turn one of our devices. Only a number can turn
a plugin. Keep all 32 bits in the song, even for a missing setting.
A worker checks which settings its plugin actually offers for
automation when it starts, after loading state and when the plugin
announces a change to the list. Keep read-only, hidden and unautomatable
settings out of both the list and the stream of changes. When a device becomes
available, find the value then in force by lane identity.

**Tested.** A 48 kHz kick sent through Drive came out differently on
46,743 frames when a lane for plugin setting 0 turned on oversampling.
It now matches the plain sound on every frame. In both engines a
simulated plugin receives its own settings 0 and 4,294,967,295 but
nothing for an unknown name. Tested [after seek, Capture and reopen](../crates/headless/tests/remote/addresses.rs).

A lane is a list of steps. Each one holds its value until the next, or goes to it in a straight line over the beats between them. Two steps on one beat are a jump. A line is followed every 64 frames, counted from the song's first frame. So where blocks begin can never be heard, and every engine and every export says the same.

If several points share a beat, the first ends the incoming line and the last sets the value from that beat on. At a loop end or a turn by hand, keep that incoming value. On the boundary itself only the new pass or the hand is heard. Capture replaces only the beats when the hand was down. A hand can remain down at the start of a later pass. Leave earlier and later points alone, even when two holds have the same value.

At 48 kHz and 120 BPM, draw a line from 0 to 1 over two quarters and jump to 0 at its end. Loop those quarters. At frame 24,000 a simulated plugin used to get 0. It now gets 0.5. Move the jump to beat 5/2 and turn there. After Capture and reopening, the plugin gets 0.4 at frame 24,000 as it did live. Tested in `headless/tests/remote/jumps.rs`. A separate test checks every change in two four-quarter passes for seven block lengths, including 32 and 1,024 frames. This is evidence for these cases. It gives no general bound on plugin behaviour.

A pass owns its first frame and stops before the first frame of the next pass. Even a point a fraction of a beat before the return can round onto the excluded frame. Keep it as a target for the incoming slope. Give the plugin no command there unless the next pass or a hand has one. A running plugin keeps its last value. A fresh plugin joining in the gap gets nothing. In a written performance, hold the last point or grid value that actually played. If neither has played yet, write nothing. On stopping, send the first known setting again in case it was still on the way. Send later changes only once.

**Tested.** At 120 BPM and 48 kHz a line starts on quarter 1023/512 at 0 and reaches 1 at quarter 2. Loop [0,2). The simulated plugin got 0 at 47,954 and an extra 1 at 48,000. It now gets only 0, also after writing out and reopening the performance. Tested at 64, 256 and 1,024 frames in `the_plugin_gets_no_reset_when_only_it_knows_the_start_of_the_loop`. The tests in `model/tests/lines.rs` include fractional returns, a block spanning several passes, joining late and stopping. The grid stays anchored to frame zero.

For live playback the player looks up the part of the lane around the block in each pass. The last point before it can round up to the first frame. The first point beyond it gives an incoming line its slope. That point need not fit the frame counter until it plays. A later hold outside the frame range used to stop even the first block. If the search bounds need too fine a fraction, the player keeps the whole pass. Capture still has every point.

Tested in `model/tests/dense.rs` with a corner every 375 frames, a grid tick every 64, a loop that ends between ticks, a hand over a tempo change and several turns that land on the same frame. See [the cost of one lane](ARCHITECTURE.md#one-long-lane).

A control can turn a setting of a plugin, which it knows by the plugin's own number. Several rules come with that.

- What a plugin is told arrives with the sound that it hears, like a note does. On one frame its settings come before its notes, so that a note sounds the way it is meant to.
- Every value is a jump on its own frame. VST3 means a line from one value to the next, so there the worker also says where the setting was on the frame before.
- A lane with a written base starts there. Otherwise only the plugin knows where it is and nothing is said before its first point.
- When another engine takes over, it puts right each setting that the plugin was last told differently, as it does with keys. A plugin keeps its settings when a song starts over, and so does that memory.
- One plugin can have 128 of its settings turned, by one control each. All of them can move at the same time.
- While the song is stopped, a control is where its lane has it on the beat that the song would start from, and an edit of the lane there is heard at once. Turning it then is an edit, because there is no moment to play it at.

Inside a hold, edit the step that holds. Exactly on a point, edit
the last point on that beat. Inside a line, leave its incoming
slope alone and jump at Start to the value asked for. Continue in
a line from there to the original destination. One turn adds at
most two points, on one exact beat. Later turns there change the
second of the two. A line from 100 Hz at zero to 900 Hz at beat
8 reaches 500 Hz at beat 4. Turning it to 300 there leaves 300
at beat 2 and gives 600 at beat 6. Check the turn, Undo and the
reopened song in `turning_inside_a_line_sets_the_value_at_start`.

At a block of eight frames, a song can turn four settings on the
test plugin at frame zero. With its first three unavailable for
automation they keep their saved values and the fourth one changes.
That includes after restoring state. The search is bounded by the
same setting limit as discovery. Check `only_offered_settings_can_be_automated`
in each format.

### Where a setting rests

A control has a base, the value before the first point. On our
devices it is in the device settings, or the default in the
[table of controls](proposals/controls.md). Write the plain value at
which a plugin lane was made in `base`. A plugin lane with no known
base still leaves the setting alone until the first point.

Deliver a known base on the first frame if there is no earlier
point. A point on that frame wins. On seek or when another engine
takes over, send the value in force even if it happens to be the
base. On a loop the part before the first point goes back to the
base. A hand stays down through the return. Capture keeps the base
apart from what the hand did.

Example at 48 kHz and 120 BPM. Set a filter to 700 Hz. Its first
point at beat 2 says 350 Hz. In a loop from beat 1 to beat 3 it
returns to 700 at frame 72,000, then to 350 at frame 96,000.
An empty lane still gives 700. For a plugin with an unknown base
the 350 holds on return. Test both in `model/tests/lines.rs`.

A setting without a lane is an edit. A turn reaches the first
block the engine can still change and leaves the running device
in place. Coalesce several edits of the same knob before that
block. A turn with a lane follows the timing of that lane. On one
frame settings come before notes. The kick takes its three
settings together at the strike. Moving one affects the next hit.
Other controls take effect on the input frame, including a change
of drive before the lookahead. A delayed sample already inside a
device keeps the gain it arrived with.

There are at most three such settings per device of ours. Each
without a lane costs at most one event per handover. A setting
with a lane still uses the [existing bounds](#controls) including
the first value. No name lookup or allocation on the sound thread.
Test an edit through a held note and an echo, a change of drive
with audio in flight, Capture, reopen and both engines in
`headless/tests/parameters.rs` and the live checks.

### One macro, several clocks

A macro is a knob on a rack, from 0 to 1. As with any other
control, its held value is the hand, else the lane, else the base.
[Capture](#when-the-hand-lifts) writes only what the hand held, on
one lane. A route adds a push in the units of its destination. Its
ends may be in either order. At a source value of 0 use the low
end exactly and at 1 use the high end. In between, use
`low + (high - low) * source` in binary64, without contraction.

Use the **heard** value of each source. Work from outer racks in,
in the order of the macros in each. A macro can reach its rack's
selector, any built-in control inside its chains, and the macros
of racks inside it. It cannot reach a peer or its own value.
Start each sum at the held destination, add pushes in that order,
then limit once and round once if it has steps. Send one result
per destination on a frame, before a strike there. Never find
a held value by removing a push from the result.

For example, hold a cutoff at 1,200 Hz. A macro at 0.5 that adds
0 to 600 Hz and a second adding −50 Hz give 1,450 Hz. With the
hand lifted to a line at 1,000 the result is 1,250. The take has
1,200, never 1,450. Adding 200 and then −300 to 5,900 gives
5,800, even though the first sum passes the 6,000 limit.
Two pushes of 0.3 on selector 63 give 64.

Each destination hears the change with its own input. Schedule
the source once, up to the furthest occurrence any destination
needs. Keep the already chosen changes for the slower paths until
they too need them. Start a replacement engine from the earliest
occurrence it needs, picking up the last value at each destination's
first frame. Choose a time for the hand that all paths can still
meet. A change of base without a lane remains an edit at the next
available block of each processor.

At 48 kHz and 120 BPM take two controls, one each side of a
128 ms delay. A point at beat 1 reaches the first on frame 24,000,
the second on 30,144. A point on the second control at beat 1/2
must arrive before that, even with a much longer delay. On a
track nudged by +10 ms both arrivals move 480 frames later. Test
different block lengths, a loop shorter than the delay, a seek,
a change of graph, a direct turn under a push, Capture and export
against equivalent controls written out by hand on both engines.

**Bounds.** Eight macros per rack, 16 destinations per macro,
16 sources in the calculation of one device and 256 pairs of source
and device in one graph. Count indirect sources too. Keep at most
65,536 delayed deliveries per engine. A change on a lane counts
towards the control budget of every device that hears it. Refuse
a graph that exceeds the bound or a render that runs out of room.
No route search, allocation or waiting on the audio thread.
Plugin targets remain closed until [held values and echoes](proposals/contracts.md#what-the-audio-side-gets)
can be told apart.

### When the hand lifts

A hand takes a control on the first value the player gives it. Merely
pressing the fader writes nothing. It owns an interval in performance
time, through loop returns. It owns the first beat and leaves the
beat of release to the lane. Keep the old turn by hand as Latch.
`Return` ends even a latch. Both the turn and the release land at
the first instant still available to that control on all the
devices that are playing, just as a launch does. A request for a
moment already played fails without changing anything.

- **Touch.** Lift to go back to the lane. Only the last hand on
  that control can release it. Bind the hand to the control id and
  the gesture, even across an edit. A new hand supersedes the old
  one. A key command, typed value or controller with no release
  signal holds until Return or Stop. Never infer a release from
  how long it has been still. Cancelling a pull lifts a touch.
  In Latch and Write, it restores the value on pressing if known,
  otherwise it gives the lane back. It never undoes a later hand.
  For example cancel a pull from −15 dB after a key has set
  −24 dB. Keep −24 dB. Check it in `studio/tests/lanes/hands.rs`.
- **Latch.** Stay where the player left it until Return or Stop.
  This is how an ordinary turn has always worked.
- **Write.** Arm one lane explicitly. Take it from Start when the
  song begins, or from the first possible frame if armed during
  playback. Hold its known value and then the player's movements
  as for Latch. Never invent a value for a plugin. Disarm on
  Return or Stop. A double click in the ruler starts the armed
  run if at rest. During playback it stops one run and starts
  another, disarmed. Arming an empty lane with no known value
  must leave it alone.
- An override is the time the hand is in charge. All such turns
  go into the performance. Only Capture writes them into the song.
  A transport restart starts a fresh performance. Stopped turns
  are still [edits](#controls).
- Removing a lane lets go of it on its first available frame,
  before the edit. Undo can bring back its performance without
  leaving a hand down. Keep a gesture across a change of order.
  For example, with volume before pan, remove volume while
  holding both. On Undo, pan alone is held. Test this together
  with a lift from a previous run and a Write from beat 2 in
  `studio/tests/lanes/hands.rs`. Keep at most one owner per lane.
  Go through the lanes once at Start, Return all and a removal.
  Only Write takes hold without movement. Read at Start for a
  new run. During play use the last held request, otherwise
  the last value sent. Before that control has played its first
  frame, read at the exact Start of this run. The base may be
  different and choosing the next Start must have no effect.
  For example a volume of −32 dB at beat 2 wins over a resting
  0 dB when Play from beat 2 and Write arrive before the first
  block. One lane lookup, only before that first frame. Test
  Write, a switch and MIDI pickup in `studio/tests/lanes/hands.rs`.

Return inside a line sends the value at that beat at once. As for
any new point, its frame is the first frame at or after that beat.
If this is a grid frame, the point wins. For example a return at
frame 255½ on a sweep from 0 to 1 over 48,000 frames sends exactly
511/96,000 on frame 256. Follow the original line from the next
grid frame, 320. On a jump send only the outgoing value.
Before a first point go back
to the base. If only a plugin knows that value, send nothing
until the lane has a value. A release right on the loop boundary
belongs to the incoming pass. For one moment, the last request
wins. A new touch released on its very first beat covers nothing.
A request replaces later requests on the same control, also when
replacing a turn that has yet to sound.

Capture keeps every original point in the gaps between hands,
including a jump at a release. Keep the arrival where the hand
first interrupted a line, and keep each [surviving piece](#keeping-part-of-a-line).
On a single pass write only the part inside that pass and leave
the lane after it alone. A gesture crossing a loop end can affect
several passes, once per pass. A whole performance writes the
same changes at their played times.

Example at 120 BPM and 48 kHz. Raise a setting from 0 to 1 over
two beats. Hold 0.8 on frames 12,000 to 17,999 and 0.2 on frames
30,000 to 35,999. At 12,000 the setting receives 0.8, with an
arrival of 0.25 kept in the song. At 18,000 it receives 0.375.
At 18,048 the next grid value is 0.376. At 24,000 it is 0.5.
At 36,000 it is 0.75. Exercise those frames with different block
lengths, a jump and a loop in `model/tests/lift.rs`. Check the
same release positions in both engines in `headless/tests/remote/lift.rs`.

Keep one action per distinct beat of a gesture, including release.
Look up actions by beat. For a block consult only its actions, the
last action before it, its predecessor if that action is a release
and the next action. Read no earlier actions, however long the
performance. A host gesture needs no work or storage on the audio
thread. A plugin can itself report a turn as it plays.

**Tested.** A simulated plugin received each expected value once
in both engines, in the player with 2,400 frames of lead and after
Capture, reopening and export. Also checked release on a jump and
during the addition of 3,000 frames of delay. In the model a release
was tried before and after a loop return, during a change of tempo
and before a plugin's first known point. These checks start at the
player. A plugin's own editor and physical controllers need their
own checks.

### Turning a knob in a plugin

**Known gap.** [Grouped VST3 changes](reviews/2026-12-29.md#two-knobs-in-a-plugin)
can still reach successive pieces when the editor asks for a common
time. The processor rule below applies to each accepted change. A
group handoff and a bound for it remain open.

A processor can tell us what the player **already did**. That is
different from asking us to do it. Record it once, on the lane for
this device and setting, on the input clock of the processor that
played it. A name or the last number touched is never enough.

- Keep begin, each value and end in order, even for two turns of
  one knob in one reply. Require a global setting offered for
  automation, an explicit gesture and a finite value in range.
  Keep the processor units, including normalized VST3 values.
  A value on its own, a host echo, a state restore, a note change
  and CLAP events marked against recording write nothing. They
  can still change the plugin. No lane means no recorded hand.
- Count from the first input frame of the accepted piece after
  any overlap. Subtract the track offset and the engine's lead
  exactly once, as for telling the plugin what to play. A CLAP
  process event adds its offset inside that piece. An idle flush
  establishes no such time. Carry it to the first frame the
  processor plays with it. Give a VST3 controller turn to the
  processor on that first frame too. Never use the clock of
  the window, a latency estimate or the time the reply arrives.
  Use the actual pass, even across a loop return.
- For example the processor is two blocks ahead of the speakers.
  It begins a piece on input frame 12,000 of the performance,
  after a 240-frame track offset. A CLAP change at 17 belongs
  on frame 12,017. A controller change applied on entry belongs
  on 12,000. At 120 BPM and 48 kHz that is half a quarter note.
  The same change belongs there with an extra 3,000 frames of
  plugin latency. Check the input clock, takeover and Capture
  with a simulated device in `headless/tests/remote` and the
  two adapters with the test plugin in another process.
- The first value takes the setting. A VST3 turn on entry wins
  over a lane in that piece. A read requested after a completed
  block must reflect its queued changes even if the worker was
  waiting for that request. Drain the same bounded controller
  queue (at most 1,024 changes per turn) before answering. For
  example, if gain moves from 0.75 to 0.125 on the last frame
  and nobody turns it again, the next read says 0.125. Check
  the first reply, without polling, in `plugin-worker/tests/vst3.rs`.
  After learning of a turn withhold
  later lane messages for the setting, including repairs and
  messages prepared in advance. CLAP can report a turn **after**
  processing a list it already received. We cannot withdraw any
  of that list. If the order leaves a conflicting later value
  in that piece, report the gap. Never claim to have captured a
  turn we cannot place.
- End asks for a lift. For Touch, return on the first frame both
  engines can still change, just as for a fader. A later hand
  wins. An already applied value can occupy an earlier frame
  than the next scheduled request. Keep that later request.
  A pending automatic lift from this same editor is the
  exception. A second touch before the lift cancels it. For
  instance touch again on frame 787 while the first lift is
  waiting for 2,656. Still hold on frame 3,000. Check this in
  `headless/tests/remote/editor.rs`.
  Refresh the two engines' memory of the setting at their next
  editable frame. Do not echo the editor's own value back to
  it. An editor movement during the lead before Start sets the
  value on Start. While stopped, edit the lane as for a mapped
  knob. Latch and Write keep their value as usual. Closing an
  editor ends an unfinished touch. Never carry a release from
  an old run into a new one. If the reply is late or lost, do
  not backdate a later value to fill the hole.
- No search through the song or growing list of moves on the
  audio thread. Allow 128 changes per piece, 128 settings at
  once and 1,024 events awaiting collection per device. Check
  every time, kind and number from the worker. On loss or
  overflow, give up the affected gestures and say so. Exercise
  the limits, late answers and a transport restart.

**Tested.** A test plugin ran in a separate process, without a
window. Gain moved to 3 at sample 17 in CLAP and to 0.75 of its
range on sample 0 in VST3. In both cases an input of 0.125 came
out at 0.375 on the expected sample. A host echo wrote nothing.
A CLAP veto changed the samples and wrote nothing. A conflicting
later change at 31 in the same list produced a warning in the
reply. See [the two runs](../crates/plugin-worker/tests/common/mod.rs).

A [simulated processor](../crates/headless/tests/remote/editor.rs)
moved a sweep on frame 273. Touch gave back the setting on frame
2,656. Both frames survived Capture, save, reopen and replay in
both engines, with zero and 3,000 frames of plugin latency.
Also tested a missing lift, a change of devices, a turn in a
second pass and a track nudged each way. A [studio rehearsal](../crates/studio/tests/lanes/editor.rs)
covers the modes, stopped edits and Undo. Which installed
plugins report usable gestures is unknown.

### Keeping part of a line

A turn can cut a line in two. Keep the two original values, its
original length and how far into it the piece begins. At each grid
time add the distance from the start of the piece to that offset
in exact quarter notes. Compute the share in the original line,
once, with the same arithmetic the uncut line uses. Never calculate
the new slope from the rounded value at a cut. At a jump keep the
incoming end as well as the new value. Apply the same rule to a
loop return, a partial pass, a stopped turn and automation moving
with a clip. Moving a whole piece keeps its line. Changing either
end makes a new one.

The offset is nonnegative and the positive length covers the
entire piece. Its two end values must agree with the original to
the bit. Keep at most one such original per piece even after many
cuts. Whole lines and holds need none. Look up the same two steps
as before. A cut outside the range of exact beats must fail
without changing what was there.

Example at 120 BPM, 48 kHz. Draw mute from 0 to 1 over two
quarters. Turn it to 0.9 at frame 26,464 and Capture. The value
at 24,000 is still exactly 0.5. Interpolating to the new end
would give the double just below 0.5 and delay mute by 64 frames.
Check the samples through save, reopen and export in
`headless/tests/mixer.rs`, with the studio's 2,400 frames of
lookahead. Check the numbers between cuts in `model/tests/lines.rs`.

**Tested.** Both engines and export agreed with the uncut sweep
of a mute at 44,100, 48,000 and 96,000 Hz, including after saving
and reopening. The song is [Halfway](../crates/project/tests/songs/4-line-parts.json).
Checked a seek between cuts, automation moving with clips and a
recovered loop pass. A point edited after a recording can become
the new end of the line that resumes after Capture. Keep the point
and drop the old interpolation on that part alone.

**Measured.** In the [original case](reviews/2026-12-27c.md#where-the-ramp-changed)
344 of 6,000 later turns changed the earlier mute. Repeated with the
same settings and consecutive turn frames 24,001 to 30,000 after
keeping the original line. None changed it. Other rates, tempos and
positions are not covered by that count.

### Lanes on the mixer

Automate volume in dB from −60 (silence) to +6, pan from −1
(left) to 1 (right), or mute from 0 to 1 (muted from halfway).
The master has the same three controls. A send has its own volume
in dB. Address each by its own id. A track can give two different
shares to the same return. Solo remains an edit.

A lane has the same base, grid, hand, loop, seek and Capture
rules as a [device control](#where-a-setting-rests). The mixer
uses the track's clock, with its nudge, at the output of its last
device. Decide a turn once for the track and all of its sends,
before the paths split. Delay the audio on shorter paths. The
dry sound, a group and a slow return each hear the change on the
same frame of the song. Changing the length of one path changes
none of the others' beats.

Apply all changes on a frame before calculating either channel.
A post-fader send aims at the product of the track and send gains.
One taken before volume ignores both volume and pan. Mute and
solo still close either path. A turn of something without a lane
leaves the moving controls alone. At Start or a seek, begin
directly at the value in force. Thereafter take the [usual
5 ms per unit](#editing-while-it-plays) towards each resulting
gain, once per output. On return round a loop keep moving from
the last sample. A point on a later frame can interrupt a move.

Example at 120 BPM and 48 kHz. Send a track at unity to a return
with 6,144 frames of latency. Turn the pan all the way left at
quarter 1. The right channel of both the track and a post-fader
send first falls at frame 24,000, by 1/240. The pre-fader send
stays level. Mute at quarter 2. The left side of all three and
the right of the pre-fader send first fall at frame 48,000.
With a nudge of +10 ms both moves are 480 frames later.

A stepped control entered by hand goes to its nearest step.
For a range in whole units, add the chosen step number to the
minimum exactly. In particular 4 of 6 on [−3, 3] gives 1. A
value just below 1 truncates to 0 on a stepped CLAP parameter.
Keep normalized plugin values in their own range. Check every
step in the small ranges in `studio/tests/lanes.rs`.

A physical knob takes hold when it crosses the fader or comes
within one controller step. For a playing lane compare with the
last accepted turn, even when it has yet to sound. Pass an
automated fader to the player without waiting for the window.
With a controller from 0 to 127, volume moves by 66/127 dB per
step. At 0 dB, 115 reaches the fader. If 120 and 127 arrive
before anyone draws again, the last turn is +6 dB. For pan the
middle is 64 and each step is 1/63, limited to one side or the
other. A new mapping starts without a previous position.
Test the fast turn and send pickup at rest and in play in
`studio/tests/studio/touching/faders.rs`.

One strip can have up to three lanes plus one per send, at most
128 moving together. Each uses one entry per turn regardless of how many
outputs it affects. The existing event and connection limits
apply. A change needs no lookup by name or id, and no allocation
on the sound thread. Check the example, two sends to one return,
a change of latency, a turn while playing, Capture and the
exported stems in `headless/tests/mixer.rs`.
## The fixture

At 48 kHz and 174 BPM, with a transport loop of `[0, 48000)` and a source at occurrence 48,013, which is 13 frames into the second pass:

| Point | What happens | Render frame | Offset at 128 |
|---|---|---:|---:|
| Source | A unit impulse, and its inverse from a second source | 48,013 | 13 |
| Join | One arm is 257 frames late and the dry arm is padded to match. They cancel exactly. | 48,270 | 14 |
| Control | The late arm gains 5,887 more. A trigger, a sidechain, a gain step and the transport phase meet it here. | 54,157 | 13 |
| Sink | A 31-frame master device | 54,188 | 44 |

At the control point the gain goes from 0 to 1 on exactly that frame, and the quarter-note phase is `377/480000` of a cycle. Both inputs to the join must be shown to be present, since two missing signals also cancel.

The launch case runs at 120 BPM. Bar two falls on frame 96,000, two paths have leads of 257 and 0, and everything before frame 95,800 is committed. The earliest possible frame is 96,057, so both edits move to 192,000.

[compensated_chain.json](../tests/reference/compensated_chain.json) holds all of this in a form an engine test can load. Two references confirm it by different routes: [timing.py](../tests/reference/timing.py) by arithmetic, and [check_case.py](../tests/reference/check_case.py) by rendering every sample.

## The kernel

| Package | Holds |
|---|---|
| `crates/timing` | Frame types, blocks and event delivery, transport history, tempo maps and time signatures, passes of a loop over them, launch deadlines, and the plan checker. It has no dependencies. |
| `crates/touch` | How a key is played: velocity and tuning. The song, the engine and the plugins all mean the same by it. It has no dependencies. |
| `crates/engine` | The compiler that finds the padding, the plain renderer that serves as the reference, and the live engine. Both run devices through the same code and differ only in how they carry sound between them. |
| `crates/model` | Clips, the Arrangement, scenes, controls, and what a performance did to them. It knows nothing about audio. |
| `crates/headless` | Performs a song on either engine with a few small devices. It can play offline, or hand its sound to another thread. |
| `crates/project` | A song as it is edited, undone and saved. Beats are written as exact fractions, so saving never moves a note. What a file promises is in [ARCHITECTURE.md](ARCHITECTURE.md#the-song-file). |
| `crates/studio` | A project being edited and played, and every command that can be given to it. Whatever sounds does so on a thread of its own, for as long as the project is open, so nothing on screen can hold it up. |
| `crates/plugins` | Our end of the line to a plugin: shared memory for its sound, and messages for everything else. It never loads one. |
| `crates/rack` | Finds the plugins that a computer has, and minds those that a song needs. |
| `crates/plugin-worker` | The process that a plugin runs in, and the only program of ours that loads one. |
| `crates/host` | The sound card, and the guard in front of it. It knows nothing about songs. |
| `crates/desktop` | The window. Every button and key gives one of the studio's commands. |

The compiler and the checker are separate. `AcceptedPlan` can only be made by the checker, and the renderer takes nothing else, so an unchecked plan can't run.

The renderer cuts a block wherever a device's own view of the song jumps, and counts event offsets from the start of each part. It sets all its memory aside beforehand. When it can't do something exactly it stops and says why, and it doesn't carry on afterwards.

**The Rust is tested, not verified.** No tool has yet connected it to the proofs, the event mapper included.

## Obligations

- **Proven** means Z3 found no counterexample over unbounded integers. It says nothing about machine integers, the Rust code, concurrency or hardware. Check numbers refer to [timing.smt2](../proofs/timing.smt2).
- **Tested** means the Rust kernel passed on the cases described, natively and in WebAssembly under Node.

| ID | Obligation | Proven | Tested in Rust | Still open |
|---|---|---|---|---|
| P1 | Accepted plans keep labels aligned at every input and sink. Invalid plans never run. | Two paths (checks 1, 3, 6). Any graph is argued above on paper only. | 2,000 random graphs match a walk of every route. Changing any one number in a plan by a frame gets it refused. The live engine's own delays are compared with the plan before it plays, and it matches the reference on every test. | Machine-checked induction, nested groups |
| P2 | Each event has one owner per destination, whatever the block size. | Splitting one block in two (check 2) | Every split of small blocks. 300 random graphs with random blocks. A full or disordered queue stops the render. Every note started is ended once, in 300 random performances. A stop drops what was handed over for later and lets go of every key on one frame, in both engines. | Order across merged streams, cancelling only some of what was already handed over |
| P3 | Transport reads the right occurrence through loops, seeks, tempo edits and stops. | | Every small loop against a playhead stepped by hand, latency longer than the loop, rounding at a constant tempo. Loops that end between frames, exact to the beat over 3,000 passes. 200 nudged devices in such loops. 2,000 songs whose loop changes while they play, against a playhead moved a frame at a time, and 150 random graphs in such songs. Every small loop with a stop on every frame, and 150 random graphs with nudged tracks that stop, each device on the same moment of the song. Tempo changes and ramps, against a playhead that walks through 21 songs in exact fractions and never rounds, through 4,000 small random songs and 1,500 loops a frame at a time, and in songs of ten hours with up to a thousand points. Random graphs and performances in songs whose tempo changes while they play. Whole songs on both engines, where a tempo that is changed on the way sounds to the bit as if it had been written so. | Seek |
| P4 | Nothing leaks, disappears or is reused across an epoch change. | Only that a raw latency change can't be continuous (check 4) | A switch inside reserved latency changes nothing before its beat and leaves nothing behind after its fade. Any other change is exactly the old devices before it and exactly the new ones after its fade, on one thread and on two. A stand-in for a plugin gets every frame and every note once through twelve changes around it, and latency that comes and goes is inaudible to the bit. Tracks that come and go are the same: what is left, or what is there then, is what a song written like that would have played, to the bit. A sound that is playing is the same to the bit through edits around it, and both engines give it as it is in its file. With the settings that the program uses, one track played through 588 random edits of the tracks, devices and latencies around it without one sample being different. A song that stops sounds as if it had been written to end there, tails and all, and one that starts sounds as if nothing had been played before it, both against the other engine and to the bit. | Real plugins |
| P5 | A scene commits everywhere or nowhere, and capture replays it. | The deadline of two paths (check 5) | The deadline, to the frame, with tracks that differ. A scene with a missing clip changes nothing. 300 random performances, most of them in loops that change on the way, match a frame-by-frame definition. Captures made on one engine replay to identical samples on the other, and 200 random looping performances give takes that match their pass. The same holds for controls, and 400 random lanes with lines and jumps match what a line is. 600 random songs with sounds in their clips, through loops, launches and edits, have the right frame of the right sound on every frame, against a definition of its own, and 150 takes with keys played over sounds sound the way they did. 300 random edits during a performance leave no note hanging, and in 300 more, where tracks come, go and change places, those that stay play the same as alone. 400 random performances with keys played over them, and 200 looping ones, give takes that sound the way they did. 400 more have the same velocity, release and tuning on every note, whoever played it. | Keeping a clip's phase on launch, cancelling |
| P6 | Arithmetic and memory stay in bounds for every accepted plan. | | Overflow is an error in the timing package, where a lint flags unchecked arithmetic. Rendering doesn't touch the heap. Limits are exact. | A proof over machine integers |
| P7 | Adapters keep verified timestamps within what each format can express. | | For CLAP and VST3, with one test plugin in both formats and in another process: notes and settings on their frames, velocity, release and tuning as the song has them, its latency, the song's position, and for CLAP an export through two of them that is the same to the last bit as without. The VST3 goes in a line between values, as the format says, and our jumps still land on their frame in blocks of any length. A song with a lane, exported through each of them, has the right gain on every frame. | For real plugins and hardware it can only ever be measured |

All of it trusts that devices report their latency correctly. One that is wrong by a single frame shows up as a failed null in the tests, but nothing detects it while playing.

## Checking

```sh
just check      # everything below, side by side
just proofs     # solver answers, then deliberate breakages
just reference  # both references against the fixture
just test       # the Rust kernel
just wasm       # the same tests in WebAssembly
just mutants    # break the kernel one change at a time
```

`proofs/check.py` compares each answer Z3 gives, because Z3 exits successfully whatever it finds. It also breaks the model nine ways and requires the matching check to notice.

## Changing this contract

A change needs the new wording here, an example that would have failed before, a proof or a stated bound, and a test. The references never import the engine. The fixture, the proofs and any tolerance change only in their own commit with the owner's review, and never to make a failing engine pass.
