# Sound while the song is stopped

**Status, 25 December 2026:** built as described here. What it costs is under [Measured](#measured), and what is left under [Not done](#not-done).

Until now `Play` built an engine and opened the sound card, and `Stop` ended both. An instrument was silent unless the song played, tails were cut, and every start cost a build. This separates the two. The sound card and an engine run for as long as a project is open, and the song is something that rolls or doesn't inside them.

## The idea

**An engine rolls at most once.** It begins at rest or with a run, and a run ends at rest. It never starts again.

- **Starting is a new engine.** Its devices are new, and it is told where the song starts, exactly as before. So a run is what an export of it would be, to the last bit.
- **Stopping is the same engine going on.** The song stops at one frame, the keys that are down go up, and whatever the devices still hold rings out by itself.
- **Resting is an engine that never rolled.** It is a silent song whose transport is stopped, played by hand.

Nothing about a run changes, so every proof and test about one still holds. What is new is an end to it, and something to play before and after it.

## Frames

| Counter | Counts | Over |
|---|---|---|
| Render frame | What one engine has played | Goes on through the stop. Stands still while the engine sleeps. |
| Song frame | From the song's own first beat | One run. At rest there is no song, and nothing is counted from it. |
| `Clock` | Which frame of a stage is being heard | One for each stage, so a key can't be placed by the frames of another. |
| `Piece.steady` | What one plugin has lived through | From one start to the next, with the time that it slept. |

**The epoch** is the engine, as before. A start is always a new one, and so is a change of devices at rest or not. A stop is no new epoch, because no latency changes.

**The performance** covers one run. It begins with the start and is over when the song is asked to stop. Its take is made at that moment, from what had been heard. Keys that are pressed at rest are no part of any performance, because there is no beat to put them on.

**The vault** writes down an unsaved project within half a second, whatever the song does. The per-bar saving of what is played by hand belongs to a run: each begins counting bars again, and a rest has nothing to save.

## Starting

1. The window's side builds the devices and says `Play`. It doesn't wait for anything.
2. The show's thread sets the run up and hands its stage to the audio thread.
3. The audio thread lets go of what is on over 256 frames (5.3 ms). The next frame is the first of the run. If what is on is asleep, there is nothing to let go, and that is the first frame of the next buffer.

A scene that starts the song goes with it in the same message. Otherwise it could come a moment after the first notes were handed over, and miss beat 1.

The two never play side by side. So nothing old is in a run from its first frame on, a plugin is never asked by two engines, and a start costs no more than playing. A track with 128 ms of lookahead lines up with the others because the run is compiled and padded like any other. What is heard first is heard after the latency of the slowest track, as before.

**Devices are reset at every start.** We chose this over letting tails ring into the next run. What it costs: a reverb that is still ringing is faded out when somebody presses play, and a free-running modulation starts over. What it gives: a take replays and an export sounds exactly like what was heard, whatever was played before it. The recorded work and correct timing come before convenience in [PRODUCT.md](../PRODUCT.md).

Keys that are down when a run starts are not carried into it. They would be notes from before its first beat.

## Stopping

Notes are handed over 50 ms ahead, so whoever says `Stop` can't choose the frame: any frame that is surely free is too late to feel right, and any other can have been played already. The audio thread chooses it, at the start of its next buffer. Every device then stops at the same moment of the song, each when that moment reaches it.

- What was handed over for that moment or later is dropped. That is what makes a stop as quick as a key.
- Every key that is down goes up on that frame, whoever pressed it.
- The transport reads as stopped from there on, and plugins hear `Piece.place = None`.
- What was played before is heard to its end. So a song with 128 ms of latency is heard 128 ms longer, and then its tails.

A change of devices that was on its way in when the song stopped is given up and made again at rest. The engine that was being warmed up had already played past that moment.

## At rest

Keys go to the chosen track in the same way as during a run: one buffer and 2 ms after they were pressed, then through the whole chain. Changing devices uses the same hand-over between two engines, so a plugin is shared, a held key goes on, and nothing clicks. A different tempo needs a new engine at rest, which comes in the way a start does.

A beat-synced device has no beats at rest. Our gate stays open then, or a track with a gate would be silent under the keys.

## Sleeping

An engine at rest falls asleep once nothing that it has heard can still be heard:

- every device has put out nothing louder than −120 dB for a second, plus the longest memory of any of them, plus the latency of the graph. An echo of four beats can be silent for that long in between;
- nothing has been said to it since;
- every plugin says that it can rest. A CLAP says so with every block. A VST3 says how long its tail is, and never rests while a key is down. One that never says so keeps the engine awake;
- it has caught up with its plugins. Another engine can have asked one for more before devices changed, and a key could only reach it after that;
- no window of a plugin is open.

Then the audio thread writes zeros and plays no device. Anything that is said to the engine wakes it for the next buffer. Its frames stand still meanwhile, and the clock and `steady` know by how much, so a key that wakes it sounds as long after it was pressed as any other.

New devices don't have to be warmed up for an engine that sleeps. A key that is still down by then is over, and is not struck again.

## When the sound card goes

During a run nothing changes: the song stops and the transport says why. At rest nobody hears a difference, so nothing is said. The show ends, and the next key or `Play` opens whatever output is chosen by then, at its own sample rate. A sound card that stops asking for sound without a word is given up in the same way.

## What we rejected

- **One engine for good, with stopped stretches in its transport.** It needs no second engine, but its devices would remember the run before. A take would then sound different from what was heard, or every device, ours and others', would need a reset that is as good as new. And a tail can't ring out of a device that has just been reset.
- **Letting the old engine ring out under the new run.** It sounds nice with an echo. But a plugin has one state, so it can't ring and start over at once, a start would cost twice the work, and what is heard would not be what is captured.
- **A frame for the stop that is chosen ahead of time.** Safe at 50 ms, and it feels late.
- **Closing the sound card at rest.** It costs nothing then, and opening it takes longer than a key may.
- **Mixing plugins that ask to go on with those that can sleep.** Only the whole engine sleeps. Letting parts of it sleep would save more with one restless plugin, and would need its own proof that no part is woken late.

## Measured

On a Mac mini's built-in output, muted, at 48 kHz and 256 frames, while other programs were being built. The load average was 4 to 8 for the numbers from before, and 20 to 130 for those of now. "Before" is the same program built from the commit before this.

| | Before | Now |
|---|---:|---:|
| From a key to its sound, stopped | never | 136.6 ms (136.6 to 136.7, 20 of 20) |
| From play to the first beat, 2 tracks | 170.5 ms (162.3 to 181.0) | 135.2 ms (131.0 to 139.3) |
| From play to the first beat, 64 tracks | 170.0 ms (162.1 to 175.3) | 136.0 ms (134.4 to 139.9) |
| of which the window waited, 64 tracks | 3.4 ms | 0.8 ms |
| Open and silent, 2 tracks | 0.05% of a core | 0.17% |
| Open and silent, 64 tracks | 0.05% | 0.20% |
| Playing, 2 and 64 tracks | not measured | 1.8% and 15% |

The devices hold everything back by 129.3 ms, which is in all of these times. So a key takes one buffer and 2 ms more than the devices do, and a start up to one buffer and the time to set it up.

A buffer that is slept through takes the audio thread a microsecond. Beside that, macOS spends about 2.2% of a core more on its own audio process while any output is open (3.3% instead of 1.1%), whoever opens it. That is the price of a key that sounds at once, and closing the output is the only way not to pay it.

A plugin's process took 0.75% of a core while it rested, because both of its threads kept looking for something to do. Now it is 0.25%. One that never says that it can rest takes 1.4%, and keeps us at 1.7%.

## Not done

- **Controls at rest.** Turning one while the song is stopped does nothing, as before. It could be heard now. What the next run should do with such a turn, which starts from the lane, is a question of its own.
- **A plugin that wants to wake up by itself.** A CLAP can ask for that with `request_process`, for example when it hears from a network. We don't listen to that yet. With its window open it is awake anyway.
- **A sound card that changes during a run.** The song still stops then, and the transport says why.
- **The way a real sound card fails** was not tried, only a pretend one that fails in the same way.
