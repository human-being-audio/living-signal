# 0008. How a plugin knows which key to release

**Implemented on 26 December 2026.** A pitch can have one held key
per track. A release ends that hold. Its sound can carry on while the
next note on the same key is playing. A number in the song can order
two gestures on one frame. A plugin needs a separate way to tell two
voices apart. Keep the voice numbers inside one instance of the plugin.

## The strike and its release

[CLAP events](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/events.h)
address a voice by port, channel, key and note ID. A wildcard can
match several. A synthetic receiver got a note 50 cents sharp and
released it at zero. Striking the key again 50 cents flat retuned
both voices. Letting go at full speed changed the earlier release too.

Give each native strike a fresh number. Use it again for the tuning
expression on that frame and the first release. Ignore another
release for a key that is up. Keep the numbers across blocks,
pauses and reactivation of the same plugin. If a key is down, the
first input must keep its port ID and understand the dialect it
received. Keep speaking that dialect even if the plugin now supports
another. Otherwise stop the instance and report the change.

A note end from the plugin can arrive long after a release. Avoid a
list of tails and any need to trust those notifications. Reserve zero
for a key that is up. Count from 1 to 2,147,483,646 without wrapping.
On exhaustion fail the block and retire the instance. Only an actual
reset of the plugin frees all the numbers. Tested the last number and
the next refusal by starting one below the limit.

[VST3 3.8.0 events](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/v3.8.0_build_66/vst/ivstevents.h)
give tuning in cents for both the press and release. Save the first
value for the release. Use the existing unknown ID of −1. There is no
later tuning event that could retune a tail. The CLAP fallback to
MIDI 1 has no tuning per note and seven bits of velocity. Never send
a zero velocity press in that dialect. In all three cases a new
strike over a held key first releases the old one at zero.

## Room in advance

The [shared slots](../SECURITY.md#3-plugins-are-contained-for-reliability)
hold 4,480 messages including repairs. One message can turn into an
extra release, the new strike and a tuning expression.

| Input | Events reserved | Bytes requested before | Bytes requested now |
| --- | ---: | ---: | ---: |
| CLAP native | 13,440 | 14,981,120 | 860,676 |
| CLAP with MIDI 1 | 8,960 | 14,981,120 | 573,956 |
| CLAP without notes | 4,480 | 14,981,120 | 287,236 |
| VST3 | 9,088 | 221,184 | 436,224 |

**Measured** with a counting allocator on Apple silicon. The CLAP
rows include 516 bytes of key state in the new buffer. Its typed
slots take 64 bytes each. Clack 0.2.0's general buffer reserved the
size of a transport event in aligned headers for every event. The
VST3 row counts only the input array. Allow 528 more bytes for the
held keys and tuning. Reserve room for a release of every key on
reset. These are allocation requests. Total memory use depends on
the plugin.

**Tested.** The [native and MIDI buffers](../../crates/plugin-worker/src/clap/input.rs)
took and freed no heap memory while filling and reading a full block.
The [VST3 adapter](../../crates/plugin-worker/src/vst3/sound/notes.rs)
did the same with 128 held keys, a reset and 4,480 strikes of one
key. The test read 9,087 events through the plugin interface.

**Tested in a separate process.** Strike key 127 on the last frame
of a block. On the first frame of the next block release it and
strike again. Replace that note two frames later and let go on the
fourth frame. [Exact](../../crates/plugin-worker/tests/common/mod.rs)
reports the last tail separately from the active voice. Both native
formats reported +0.5, +0.5, −0.5 and +0.25 semitones on the tail.
MIDI reported no tuning and a new press at 1 of 127 for a written
velocity of zero. The tests cover the six sizes from 32 to 1,024
frames. Only one held voice and its most recent tail are simulated.

**Unknown.** Other instruments may ignore note numbers, keep voices
after a reset or drop them on deactivation. A plugin can change the
meaning of an input without changing its ID. No test with our own
devices establishes how third-party instruments handle these cases.
