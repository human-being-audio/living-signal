# Tempo changes, ramps and time signatures

**Status, December 2026:** built and in use, from the file to the plugins. The rules are in [timing.md](../timing.md#tempo-changes). This says why they are what they are, how exact they are, and what is still open.

## Why this and not something else

### A ramp that is even over time

If the speed changes evenly over beats instead, the time between two beats is a logarithm. No fraction holds it, so neither direction could be exact, and every reader would need the same table or the same rounding. Even over time, the beat is a square with exact numbers. Both directions are whole-number arithmetic, and the length of a ramp is a plain fraction: `2 × beats ÷ (from + to)`.

It also sounds as one would expect, like a hand that turns a knob at one speed. On a ruler of beats it is a slightly bent line: halfway through the beats from 120 to 140 the speed is 130.4, not 130. The lane over the Arrangement draws it like that.

Some programs and formats may ramp evenly over beats. Such a ramp would have to be split into several. We have not looked into which do.

### Changes between frames

The simplest rule would let a change begin on the first whole frame after its beat, and count from there. Each change then moves all the rest by part of a frame, and more often one way than the other. With 1,000 changes at 48 kHz, a trial was 62 frames away from the tempo as written. The same song would also drift apart from itself at another sample rate. Keeping the moment costs 16 bytes a point and nothing when it is played.

### One rounding, to a grain

Exact beats would need the product of all speeds so far in their fraction. That does not fit in 128 bits after a handful of points. Counting from the last point avoids it, and the moment of that point is the only thing taken along.

A grain is 1 / (60,480,000 × sample rate) of a quarter note. The number was chosen so that every allowed speed is a whole number of grains per frame, which makes steady stretches exact. A grain is less than a millionth of what a frame holds at 1 BPM, and less than a hundred-millionth at 120.

## How exact it is, on paper

Write `s` for a speed in grains per frame, so `s ≥ 1,008,000`, and `N` for the frames of a ramp.

- **Strictly increasing.** Within a stretch the beat is `⌊s·t + b·t²⌋` grains after the stretch's own beat, computed to the last bit. A frame adds at least 1,008,000 grains and rounding takes away less than one. Across a point, the frame before is short of the point's beat, because its moment is rounded down, and the frame after is at it or past it.
- **Identity.** `frame_at` finds the first frame whose beat is at or after a position. Beats strictly increase, so for a frame's own beat that is the frame itself.
- **Less than a frame late.** This follows from the same definition.
- **Error.** A steady stretch gets to the next point at most 2⁻⁶⁴ of a frame early. A ramp's `b` is less than 2⁻⁶⁴ grains too large, so after `N` frames it is less than `N²·2⁻⁶⁴` grains ahead, and at most that divided by `s` frames early. Stretches start on exact beats, so these errors add up and never grow. In total they are below `points · 2⁻⁶⁴ + (all frames)² · 2⁻⁶⁴ / 1,008,000` frames. A loop adds the same small error on every pass, and nothing else.
- **Range.** Speeds are below 2³⁰ and ramps have at most 2³³ frames, so the largest number in a ramp is below 2¹²⁶. Everything that depends on what is asked is checked, and an overflow is an error.

This has been argued, not checked by a solver. The products inside a ramp are 256 bits wide and are put together by hand, so a test compares them with long multiplication.

## Settled on the way

- **Devices that keep a length in beats**, such as the echo, fade from one length to the next in 256 frames. So no echo changes its pitch, as a tape would. They have room for the slowest tempo that the song has when they are made. A slower one is refused while they play.
- **Changing the tempo while the song plays** works for everything that is still ahead, by the same "from this frame on" as a loop. A map that differs before that is refused, and the song plays on as it was.

- **Capture of a whole looping performance** writes every pass out, with its tempo and its bars. Each pass keeps its own edits. A [later turn](../timing.md#tempo-across-repeated-passes) cannot change what played on a previous pass. A separate limit applies if a loop starts or ends inside a ramp. The speed there is not a whole step, and rounding it can move a note by a frame, so such a capture is refused. Taking a single pass has no such problem.
- **Saving the written performance** puts the tempos and bars in the project and switches the loop off. Its placements already contain every repeat. If the project's clock has changed since, refuse the replacement. Keep optional fields on a tempo or meter change only while the same point survives at the same place. The window takes a single pass. It leaves the project's clock and loop alone.

## Open

- **Songs** with a speed below 1, or one that is not a whole step, are refused. The window has never been able to make one.
- **Following a tempo from outside**, such as a clock or Link.
