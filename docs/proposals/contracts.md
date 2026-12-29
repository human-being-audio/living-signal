# Four shared contracts

**Status: [decided](#what-the-owner-decided) on 26 December 2026. Rows 1 to 9 of the [order](#order-of-building) are built on [version 4 of the song file](#format-version-4). Row 10 includes take lanes, comping and chance. Per-note curves are proposed. Listening to three real breaks and the layered bass remains open.** This is the design for [the contracts to settle in the first step](../GOALS.md#contracts-to-settle-in-the-first-step). What it says of the present code was read, not run. The lines are under [Evidence](#evidence).

Racks, macros, automation, sidechains, expression, warping and comping all refer to the same four things. If each invents its own way, the song format moves once for each. So decide the four together, move the format once, and build only what the next step uses.

## In short

| | The contract | The main choice |
|---|---|---|
| **Parameter** | `{"part": id, "what": name or number}` for everything that can be turned, faders and macros too | One value is *held*. Macros and modulators *push* it. Neither writes into the other. |
| **Port** | A part, and a named way in or out of it. No name means the main one. | Everything that enters a device lines up before the device's own latency. |
| **Note** | A number that lasts, unique in its clip | Chance belongs to the placed clip. Each has a lasting seed, so its rolls go with it. |
| **Sound** | One *reading*: which frames of which file, how fast or by which beat map, how loud | A beat map is a part of its own that several cuts share. |

Three rules hold for all four.

- **The song says what was meant, and the audio side gets what to do.** Ids, names, maps and dice stay on the side that prepares. The callback gets small numbers, frames and values.
- **A reference to something missing stays in the file and does nothing.** It is shown, and never guessed at. Only deleting the thing itself takes its references along, in the same undo step.
- **Things in the song have ids. Things inside a clip have numbers.** An id is 64 random bits, as now. A number only means something in its clip.

What happens to each of them:

| | Parameter | Port | Note | Sound |
|---|---|---|---|---|
| **Move** | The address names no track or rack, so nothing changes | The same | Keeps its number, and a moved clip its dice | The clip is shared, as now |
| **Split** | | | The left half keeps the number, the right one gets a new one | Both parts keep the reading and the map. The right one has its own offset and a new number |
| **Duplicate** | New ids. What points inside the copy points into the copy | The same | A new number | A new number, the same map |
| **Make independent** | | | Numbers and dice stay | Its own copy of the map |
| **Undo** | Back as it was | Back as it was | Back as it was | Back as it was |
| **Capture** | Writes points, never an address | Nothing changes | A clip without chance stays linked. One with chance becomes a new clip of what sounded | The whole reading. Only its beginning may be corrected, as now |
| **Missing plugin or file** | Lanes, routes and base stay | The connection stays | Nothing changes | Reading and map stay, in silence |
| **Into another song** | Addresses inside the copy are rewritten. Those that point outside are left behind, and named | The same | Stays, with its clip | The file goes by its hash, the map gets a new id |

## 1. Parameters

```json
"controls": [
  {"id": "c1…", "name": "Cutoff", "turns": {"part": "f1…", "what": 214},
   "base": 800.0, "steps": [{"at": "0", "value": 1000.0, "line": true}]},
  {"id": "c2…", "name": "Bass volume", "turns": {"part": "t2…", "what": "volume"}, "steps": []}
],
"routes": [
  {"id": "r1…", "from": {"part": "m1…"}, "to": {"part": "f1…", "what": 214}, "low": 0.0, "high": 600.0}
]
```

`turns` is what a lane says today. What is new is that `part` can also be a track, a send, the master or a macro. A rack is a device that holds macros and chains of devices, with ids like all others.

`base` is where the parameter rests without a lane. Our own devices keep it in their settings. A plugin keeps it in a state that we can't read, so the song writes it down once the parameter has a lane or a route. See [controls on the devices](controls.md) and [when a turn is heard](../timing.md#where-a-setting-rests).

The source of a route gives a number from 0 to 1. The push is `low` at 0 and `high` at 1, in the units of the target. That covers range and polarity: 0.3 to 0 is upside down, and −50 to 50 swings both ways.

```rust
struct Address { part: Id, what: What }          // `What` is there already
struct Control { id: Id, name: String, turns: Address, base: Option<f64>, steps: Vec<Step> }
struct Route   { id: Id, from: Output, to: Address, low: f64, high: f64 }  // `Output`: a part, and a port if it has several
```

### Which value wins

```text
held  = the hand, if it has turned it. Otherwise the lane. Otherwise the base.
heard = held + every push, kept within the range once, then rounded if it has steps
```

**The hard case.** Rack A holds rack B. The macro *Dirt* on A pushes a drive, an echo and the cutoff of a filter in B. The cutoff has a lane, which is at 1,000 Hz here, and an LFO that takes off 50 at this moment. *Dirt* is at 0.5 and pushes the cutoff by up to 600.

| | No hand | The hand is on the cutoff, at 1,200 | The hand is on *Dirt*, at 0.8 |
|---|---:|---:|---:|
| Held, where the knob points | 1,000 | 1,200 | 1,000 |
| *Dirt* pushes | +300 | +300 | +480 |
| The LFO pushes | −50 | −50 | −50 |
| **Heard, shown by a second mark** | **1,250** | **1,450** | **1,430** |
| Capture writes | nothing | 1,200, into the cutoff's lane | 0.8, into the lane of *Dirt* |

The hand beats the lane, and never fights the macro. Capture writes what the hand held. If it wrote what was heard, playing it back would push it twice. If *Dirt* has no lane, turning it is an edit, like any knob.

Outer macros are worked out before inner ones, and then modulators in the order of the chain. A route may only point forward in that order, within its own rack or track. So there is never a circle, and a saved rack has everything that it needs.

**Why a macro pushes instead of taking over.** The parameters keep their own knobs, lanes and hands. Macro and modulator are one mechanism. Removing the macro leaves everything where it was. The strongest case against it: in other programs a mapped knob belongs to its macro, and somebody can be surprised that the cutoff still moves by itself. The second mark has to make this plain.

### What the audio side gets

- `Set { setting, value }`, as now, in time with the sound that the device hears.
- `Push { setting, by }`, only for a CLAP parameter that says it takes modulation. All others get the sum as `Set`, because VST3 has no message for a push. Both move on the 64-frame grid that lanes have now.
- **Never there:** an id, a name or a search for a route. Withhold lane values while somebody holds a knob in the plugin's own window, from the time [the processor reports it](../timing.md#turning-a-knob-in-a-plugin).

A VST3 parameter can report or save the sum. Keep the held value
separately and send the current result after restoring the state. Subtracting
a push cannot recover the held value. A knob held at 0.9 with a push of
0.3 can report 1. Subtraction gives 0.7. A stepped knob loses information
even inside the range. An echo of our own change must leave the held value
alone. **Open before adding pushes to plugin knobs.** Determine which
gestures we can distinguish from echoes on each adapter. Specify and test
a hand turn at a limit, a stepped turn and the end of a touch before
recording such a gesture.

A pushed CLAP parameter counts as two of the 128 that one device can have moving. With all 128 moving and pushed, a block of 1,024 frames would fill its 4,096 messages and have no room for a note.

| Feature | Stores | Needs |
|---|---|---|
| Lanes on our own devices | A control with a name | [Ranges, units and steps](controls.md) for each device. Built |
| [Lanes on the mixer](mixer.md) | Track and master volume, pan and mute, and send volume | [When to turn](../timing.md#lanes-on-the-mixer). The 5 ms movement stays |
| [Macro](../timing.md#one-macro-several-clocks) | Its value and name on the rack, and its routes | [Built-in knobs and inner macros](../ARCHITECTURE.md#macros) first. Plugin targets stay closed |
| Modulator | A device with routes from it | Nothing more |
| Pads and knobs | An address, instead of one word for each kind | Nothing more |
| Touch, latch, write | Nothing. They only say how long the hand holds | [Begin, value and end of a reported gesture](../timing.md#turning-a-knob-in-a-plugin). Built |

**Left out.** The tempo has a lane but is no parameter: a macro on it would make the place of every note depend on a hand. Solo is for listening. Curved pushes and pushes on a single voice can be added later.

## 2. Ports

[Connection rules after review](ports.md) and [timing](../timing.md#plugin-inputs-and-outputs).
A route with two plugin ends would need two guards. The first
connections have one each.

```json
{"id": "x1…", "kind": "plugin", "inputs": [
  {"into": 1, "part": "kick…", "seen": "Sidechain", "channels": 2, "auxiliary": true}
]}
```

`part` is what is heard, `port` is which way out of it, and `into` is the way in here. A track without a `port` means the end of its devices, before its volume, as `inputs` means today. `"port": "after volume"` is the other choice. A device can be named too: a `port` of 3 on a track names the CLAP id 3 or the VST3 bus at zero-based index 3 of the source plugin. Keep its name, role and width there too. The main way through a chain is never written.

```rust
struct Port  { name: What, kind: Kind, pairs: u8 }   // Kind: Sound or Events
struct Input { into: Option<What>, part: Id, port: Option<What>, seen: String }
```

Our ports have names, such as `"key"` on the ducker. A CLAP port has a lasting number. **A VST3 port has none.** It is known by its place in a list, so `seen` keeps its name. If another name is there after an update, the connection stays, plays nothing and says so.

### The hard case

A kick is 100 frames late after its own devices. A bass is 300 frames late before a compressor, which has 256 frames of its own and listens to the kick.

| | Arrives | Waits | |
|---|---:|---:|---|
| Bass at the compressor | 300 | 0 | The latest one sets the time |
| Kick at its side input | 100 | 200 | Now both are at 300 |
| Compressor at the mix | 300 + 256 = 556 | 0 | |
| Kick at the mix | 100 | 456 | Ducking and kick on the same frame |

This is the present rule for a group, with nothing added. The key is **not** moved by the compressor's 256 frames. A look-ahead delays the music inside the plugin and expects both inputs together. Both pairs go to the plugin's process in one message, so that hand-over delays them equally.

The table counts wait from the earliest arrival. The live plan may move 200 frames before the kick's source, leaving 256 on the way from the kick to the mix. Both ways give the same frames at the compressor and at the mix.

Both formats have one latency for the whole plugin, so we take all its outputs as equally late. If a plugin treats its side input differently, it can't tell us. Two devices that listen to each other are a circle, which is refused, as for tracks today.

### What the audio side gets

- A list of stereo pairs in and out for each device. [The graph and the worker](../ARCHITECTURE.md#channels) can carry the main pair and eight extra pairs each way.
- Deactivate a side port while disconnected when the plugin permits it. A [CLAP plugin](ports.md) may give no such choice. A port that is on and silent can turn off a compressor.
- Four kinds of event: notes, `Set`, `Push` and the shape of a note.
- **Never there:** a port that comes or goes while playing. That takes a new engine, as a change of latency does. A number from the plugin's process is checked before it is used.

| Feature | Stores | Needs |
|---|---|---|
| [Sidechain into a plugin](ports.md) | One `inputs` entry on the device | Built with the additional pairs to the plugin |
| [Instrument with several outputs](ports.md) | One `inputs` entry on each track that takes one | Built with the additional pairs back |
| [Rack that splits](racks.md) | Named chains with key, velocity and selector ranges | Built with a key split, note merge and compensated audio sum |
| Notes from a plugin to a track | An entry whose port is of the kind Events | The plugin's event output, which is closed today |

**Left out.** Feedback, raw MIDI, control voltages, and more than one pair on a port. A wider bus will be [a bundle of pairs](../ARCHITECTURE.md#channels).

## 3. Notes

Numbers and chance are in use. The example includes a proposed
`shape` for a pitch curve. How it combines with a note's static
tuning is [still open](../reviews/2026-12-27i.md#before-somebody-else-saves-a-song).

```json
{"id": "clip…", "notes": [
  {"number": 17, "at": "3/2", "length": "1/2", "key": 62, "chance": 500,
   "shape": {"tuning": [{"at": "0", "value": 0.0, "line": true}, {"at": "1/2", "value": 1.0}]}},
  {"number": 18, "at": "2", "length": "1/2", "key": 62, "chance": 500, "rolls_as": 17,
   "shape": {"tuning": [{"at": "0", "value": 1.0, "line": true}, {"at": "1/2", "value": 2.0}]}}
]}
```

A placement can say how it rolls. Most never have to:

```json
{"id": "p7…", "clip": "clip…", "at": "16", "length": "8", "offset": "0", "rolls": {"seed": "p2…", "turn": 4}}
```

- `chance` is in thousandths. Left out means always.
- `shape` holds points like those of a lane. They count from the start of the note, and tuning counts in semitones from its key. MPE needs no more than other names beside `tuning`.
- `seed` is an id. Left out, it is the placement's own. `turn` says in which turn of its clip the placement begins, counted from where its dice began. Left out, it is 0.

```rust
struct Note { number: u32, /* as now */ chance: Chance, rolls_as: Option<u32>, shape: Option<Arc<Shape>> }
struct Placement { /* as now */ rolls: Option<Rolls> }
struct Rolls { seed: Option<Id>, turn: i64 }
```

**Why a small number and not an id.** Nothing outside a clip refers to a note. Every edit checks that all ids in the song differ, and a song can have hundreds of thousands of notes. *Make independent* copies the numbers and leaves the placement alone, and so changes nothing that is heard. The strongest case against it: ids let two people add parts to two copies and merge them. With numbers both can add a note 19. The first keeps it, the other gets a new one, and loses its dice.

### The number, as built

Row 4 has built this for notes and cuts in the program, and version 4 of the file says it.

```json
{"id": "clip…", "length": "4", "numbers": 9, "notes": [
  {"number": 2, "at": "0", "length": "1", "key": 60}, {"number": 5, "at": "1", "length": "1", "key": 64}]}
```

- **Notes and cuts are two lists, and each can have a 1.** A number says nothing of the order.
- **A new one gets the number after the highest that its clip has had.** Notes and cuts share that mark, and it goes with the clip, also into an independent one. Undo takes it back too. So a number can come again after an undo and another edit, but then no undo or redo leads to the note that had it before.
- **`numbers` is that highest one, and is only there if nothing in the clip has it any more.** The next note in the example is number 10. Without `numbers` it would be 6, which may have been another note.
- **The same note has the same number in every file:** in the song, in a recovery record with the song as it was saved, and in every take.
- **A file can say something that makes no sense, and nobody is told,** because nothing is different that anybody has made. A note without a number gets a new one, and so does one with 0 or with something that is no whole number up to 4,294,967,295. If two have the same number, the first keeps it. That is so when two people have each added one to a copy. If a clip has come to 4,294,967,295, nothing could be added to it any more, so its notes and its cuts count from 1 again.
- **What is damaged keeps its number.** That goes for a note that can be read and not played, and for a [sound that is kept](#a-damaged-song).
- **A number counts when it affects a draw.** Compare the number a
  note rolls as whenever it can miss. Compare a placement's seed
  even if only its id supplies it. On renumbering for room, keep
  earlier draw numbers in `from_roll` and skip them on new notes.
  For ordinary notes an edit
  to identity alone still leaves the song saved.
- **An edit that was prepared for other notes is not made,** even if they look the same.
- **Crop keeps the numbers of the first turn,** and gives new ones to what comes again. A scene made from several clips counts from 1.
- **Playback keeps draw numbers only for notes with chance.** They
  live in a separate table on the clip. The voice that plays a note
  still has its own lifetime and number.

**What it costs.** Measured on a busy M4 Max, old and new in turn, with a song of 100 tracks and 200,000 notes. A note, a cut and a clip take as much memory as before, 96, 176 and 144 bytes, because the number fits where they had room. Reading the song takes 1 to 3% longer: 59.0 ms before and 60.7 ms after, the fastest of 15. Writing, editing, undoing and playing show no difference.

In the file a number takes about 25 bytes with its line. A song with 100,000 notes and 6,400 crossfades has 18.6 MB with them and 15.9 MB without. It is written in 21.7 ms instead of 19.4, and read in 60 to 63 ms instead of 50, each the median of 31. That is `cargo run --release -p project --example saving` on the same computer.

No command splits a note yet. An edit that takes out one note and puts in two with its number does what the [table](#in-short) says: the first keeps it.

### Chance

```text
a note sounds if  dice(seed, rolls_as or number, turn, pass) < chance
seed = the placement's `rolls.seed`, or its own id
turn = `rolls.turn` + how often the clip has begun again in this placement
pass = how often this run has gone back over this place in the song
```

Version 4 names `note-chance` in `needs` for chance, groups,
cropped draws or explicit placement rolls. A fresh placement
already has its seed in its id. A connected split keeps the seed
and full turns, even if chance was first added after the split.

Choose **Chance** above the notes. The pins, fader and keyboard
work in tenths of a percent. In Notes, **Roll together** shares
a number within each source. At 30% and 70% the less likely note
always comes with the more likely note. At two equal percentages
the notes play together or both miss. **Roll separately** restores
individual draws. Copying a group gives the copy its own draw.
The original leader can be left behind.

Crop keeps a repeated note's old number and extra turn in
`from_roll`, for example `{"number":17,"turn":2}`. Add this turn
before folding in the visit. This is how note 19 in the new cycle
can still play exactly as 17 did on the third turn.
[Timing](../timing.md#note-chance) gives the full rule and bounds.

**Measured.** Six alternating pairs on the M4 Max with the
`saving` example above gave a median write of 22.9 ms before
chance and 23.1 ms with it. Reading went from 66.0 to 67.6 ms.
The same 100,000 ordinary notes, 6,400 sound cuts and 50,000
points still occupied 18,571,712 bytes. This measures a song
without chance. A note in the editor still fits in 96 bytes and
one in the playback model in 80.

**Measured.** With 1,024 placements of one 4,096-note source the
model took 11.48 ms to follow an edit that rebuilt identical
notes. Comparing each source once and looking first at the same
position in the track brought that to 0.103 ms. With the last
chance changed, 2.48 ms became 0.085 ms. These are medians of six
alternating pairs of 31 calls, on the M4 Max in release. The
[`versions` example](../../crates/model/examples/versions.rs) checks
the first chord. It times the performance following the edit,
excluding preparing the song, the audio callback and the window.

| | Dice |
|---|---|
| **Move a clip, insert bars before it, change the tempo** | Stay |
| **Split, trim, cut a hole** | Stay. Each part that is left gets the seed and its own `turn`. An offset is always less than one turn, so it can't tell |
| **Duplicate, copy and paste** | New, because the id is. Eight copies of one bar roll eight times |
| **Cut and paste** | The first paste keeps them, because that is a move. Each later one is a copy |
| **Make independent, change other notes** | Stay |
| **Change the cycle length** | Keep the seed. Count turns again across pieces that still join. An independent start keeps its turn. See [the timing rule](../timing.md#note-chance). |
| **Crop to selection** | Keep the placement seed and starting turn. Repeated notes have new identities and carry their old draw number and turn offset in `from_roll`. See [the rule](../timing.md#note-chance) |
| **Roll again** | A new `seed`, and one step to undo |
| **Into another song** | Stay. The seed goes along, even if the id has to change |
| **Two layers of one clip** | Roll apart. Chords inside a clip stay together with `rolls_as` |

**Passes of a loop differ,** because `pass` counts them. It counts only what was played before at this place. So once a song has left its loop, the rest rolls as if there had been none. An export has no loop, and is the first pass.

**A launch has no placement.** Its seed is made from the clip's id and the beat on which the launch began. Two launches roll apart. Nothing has to be remembered, so both engines agree, and a take that is worked out again rolls the same.

**Why a seed for each placement, and not the beat in the song.** With the beat nothing has to be stored, and two layers roll together. But a phrase that is moved would roll again, and four new bars at the start would change every roll after them. The owner chose that an arrangement can be changed without losing a good roll. The cost is that layers roll apart. If somebody misses that, a command can give two placements one seed, and the file has room for it.

The [draw and its examples](../timing.md#note-chance) are part of the song. They can never change. On 27 December the owner chose to leave listening alone. Chance makes no take until somebody performs or records.

### The hard case

A note has a chance of a half and bends up by two semitones over a quarter. It is split in the middle, transposed, duplicated and captured.

| | Number | Chance | Bend |
|---|---|---|---|
| **Split** | 17 stays on the left, 18 is new | 18 rolls as 17, so there is never half a note | Cut at one semitone, which both halves get there |
| **Transpose, resize** | Stays | Stays | Stays, relative to the key. Points past a shorter end stay in the file |
| **Duplicate** | 19 and 20 | 20 rolls as 19, and the copy apart from the original | Copied |
| **Capture** | New, in a new clip | Gone. Only what sounded is there | As it was played |

The right half strikes again, as any note does.

**Capture needs an exception.** Today a captured launch refers to its clip, so a later edit changes what was launched. With chance that would not keep what was heard. So a turn with chance in it becomes a clip of its own, from the notes as they played. All others stay linked.

### What the audio side gets

- Only notes that sound. Dice are rolled by the half that prepares the events.
- A voice number for every strike, as [CLAP has now](../decisions/0008-plugin-notes.md). It is never the note's number: a loop can strike note 17 again while the last one still rings.
- **Proposed.** `Shape { voice, what, value }` on the 64-frame grid. The first value comes right after its note, on the same frame. If there is too much, points of shapes are thinned out first.
- **Never there:** a roll that depends on the block size, or a release lost to make room.

| Feature | Stores | Needs |
|---|---|---|
| Chance | `chance`, `from_roll` after a crop and `rolls` on a placement | The dice function |
| Chords that come together or not at all | `rolls_as` | Nothing more |
| "1 and 3 of 4" | A pattern of its own, later | The count of turns. It is not random |
| Expression, MPE | `shape` | Voice numbers for VST3, which gets none today |

**Left out.** Two notes on one key at once are still refused, though numbers make them possible later. So are ties, and pressure for a whole channel.

## 4. Sounds

```json
"needs": ["beat-map"],
"maps": [
  {"id": "aa00000000000001", "rate": 48000,
   "points": [{"beat": "0", "frame": 1200}, {"beat": "2", "frame": 36100}, {"beat": "4", "frame": 71018}]}
],
"clips": [{"id": "cc00000000000001", "length": "4", "sounds": [
  {"number": 2, "at": "2", "length": "2",
   "reading": {"sound": "b100000000000001", "from": "2", "to": "4", "backwards": true,
               "map": "aa00000000000001", "gain_tenths": -30, "fade_in": "1/100"},
   "join": {"before": "2", "reading": {"sound": "a100000000000001", "from": "0", "map": "aa00000000000001"}}}
]}]
```

- A cut and the outgoing side of a join have the same kind of [reading](#a-reading-as-built).
  Fades are in seconds. `join.before` counts quarter notes between their
  envelope origins. At a captured return, a mapped reading can say how far
  its envelope began before its musical origin in signed quarter notes
  (`fade_offset`). This keeps the written fade in time without moving a beat.
- A reading at its own speed counts `from` and `to` in frames of the file.
  A reading with `map` counts both in quarter notes of the recording.
  Without `to` each ends at the file end. A map takes neither a changed
  `speed` nor an `advance` in seconds. Keep the musical offset instead.
- Every map has its own id, the rate of its original frames and at least two
  strictly increasing anchors. Follow the [timing rule](../timing.md#beat-anchors)
  in either direction. Keep a reference to the map on both halves of a
  split and on duplicates. **Make independent** gives the copy its own map.
  Mark a shared map where its anchors are edited.
- The pitch follows the speed unless the map has
  [`stretch`](stretch.md). Store `kind` (`periods`), `version` (1),
  `frames`, `cents`, `forward` and `reverse`. Each list gives pairs of
  original frames in listening order, an attack and a repeat distance.
  A reading can carry `phase`, the physical first sample of one attack
  and a signed shift in beats. The [example song](../../crates/project/tests/songs/4-stretch.json)
  has both sides of a join. The [clock](../timing.md#keeping-the-pitch)
  is the same for every microphone on the map.
- The optional `recorded` on a file is a pair. Compare signed first
  frame numbers within one Capture id before linking recordings.

### The hard case

A break is recorded twice, each time by two microphones on one sound card. Take 1 plays beats 0 to 2. Take 2 plays beats 2 to 4, backwards. The song slows down at beat 2.

1. **Microphones.** The two files of a take have one clock, so a frame is the same moment in both. They share one map. We don't offer this for two sound cards, which have two clocks.
2. **Comp.** One list of picks, `[0: take 1, 2: take 2]`, is a part that both tracks refer to. No pick can move on one microphone alone. Every take stays in the clip, heard or not.
3. **Cut.** Both halves count from the beat, so a cut alone is not heard and needs no crossfade.
4. **Backwards.** Beats are mirrored, not frames. The hit on beat 3 is heard one beat after the join, whatever the drummer did.
5. **Tempo.** From beat 2 each beat lasts longer. That is all that changes, and no anchor moves.
6. **Crossfade.** It belongs to the incoming half, as now. Take 1 goes on past beat 2 by its own map while take 2 comes in, with the same ramp on both microphones.
7. **Stretch.** This is the trap. Keeping the pitch means choosing where to cut the sound into grains. If each microphone chooses for itself, they no longer match, and the sound turns hollow. **So linked readings are stretched as one:** one choice, made from all of them, used on each.

### What the audio side gets

- Prepared pieces with a place, a step and a bend. The last lets a ramp follow the beat exactly to the [stated bound](../timing.md#beat-anchors).
- Something that answers "here are the frames" or "not yet". Whether that is memory or disk is its own business.
- **Never there:** a map, a tempo, opening a file or waiting for a disk. Frames that come too late are silent and counted as lost. The wrong ones are never played.

| Feature | Stores | Needs |
|---|---|---|
| [Reading from disk](long-sounds.md), built | Nothing | The start of each cut in memory |
| [Following the beat](beat-map.md), built | `map` | Quadratic pieces that are the same in both engines |
| [Keeping the pitch](stretch.md), built | `stretch` | One search for all the microphones. Listening is open |
| [Slicing](slicing.md) | Linked splits on the Arrangement and a bank of one-shot pads | [Transients](transients.md), beat anchors and the grid |
| [Comping](comping.md) | Lanes in a clip and a shared list of picks | `join`, made from the picks |
| [Sampler](sampler.md), built | A reading on a device | Key relative to Root key, plus note and instrument tuning |
| [Bounce in place](bounce.md), built | A new sound with a plain reading | The isolated source before effects and mix |

**Left out.** Curves between anchors, ARA, and finding the tempo of a recording.

## Format version 4

Built on 26 December 2026. It plays nothing new. It says what songs have now in the new words, so that each later feature only adds.

**It is the only version that opens.** The owner said on 26 December 2026: "we're entirely greenfield so you dont have to worry about old formats". Nobody else has a song yet, so there is no converter, and nothing in the program is there for an older file. A song of another version is refused with a sentence that says so. The file is left alone, and nothing is ever saved over it. The same goes for recovery records and takes: they stay on the disk. **The promise that a song opens for ever begins with the first release that somebody else gets.** Until then the format can change without a converter.

What a file can say:

| | In the file |
|---|---|
| What is turned | `{"part": id, "what": name or number}`: `turns` of a lane, and `does: {"turn": …}` of a pad |
| The master | The part with the id `0000000000000001`. No other part can have that |
| What a ducker listens to | `inputs`, each with the `part` and `"into": "key"` |
| A sound in a clip | `at`, `offset`, a written `length`, and its `reading` |
| Which note or cut it is | `number`, and `numbers` for the highest that the clip has had, [as above](#the-number-as-built) |
| How it is read | `sound`, `from`, `to`, `backwards`, `speed` or `map`, `gain_tenths`, `fade_in`, `fade_out`, `advance`, `limit` |
| A crossfade | `join` on the cut that comes in: the `reading` that fades out, and how many beats `before` it began |
| Several presses on one frame, and a split that goes on | `press_order` and `release_order` of a note, `continues` of a placement |
| An anchor | `beat` and `frame` in `points` of a map with an `id` and a `rate` |
| [Slices](slicing.md) | `banks` have an `id`, a `name` and `pads`. A pad has an `id`, a `length` in quarters and `sounds`, each a `track` and a `clip` by id |
| Chance | `chance`, `rolls_as`, `from_roll` on a note, `rolls` on a placement |
| Take lanes | [Member clips and picks](comping.md#in-the-song) in `comps` |
| What it can't do without | [The writer](../../crates/project/src/format/needs.rs) names capabilities in `needs`, including `beat-map`, `stretch`, `slice-pads`, `take-lanes` and `note-chance` |

What has its usual value is left out. Fields that nobody knows stay on the part that they were on, and are written back. `4-keys.txt` in `crates/project/tests/songs` lists selected paths checked against example songs. See [the missing file cases](../reviews/2026-12-27i.md#before-somebody-else-saves-a-song).

**One lane for each setting.** A setting has one [held value](#1-parameters), so it has one lane. That holds for our own devices as for plugins. No edit makes a second one: a new device has no lanes, turning a lane on for a setting that has one gives the one that is there, and a take that brings a lane for such a setting leaves the song's own. If a file has two, the first counts. The other is kept, does nothing, and is named when the song opens.

**A pad names an address,** and not a lane. For the volume, pan and mute of a track or the master it turns the thing itself. For anything else it is the one lane that the setting has. Without that the pad does nothing and is kept.

### A reading, as built

```json
{"sound": "b100000000000001", "from": "36100", "to": "71018", "backwards": true, "speed": "1/2",
 "gain_tenths": -30, "fade_in": "1/100"}
```

- **Places are in frames of the file or, [with a map](#4-sounds), beats of the recording. Times are in seconds.** Both are fractions in lowest terms, as text. So a song never says at which sample rate somebody made an edit, and nobody has to know it. An edit on frame 1,000 of a song at 48 kHz, in a file with 44,100 frames in a second, is `"3675/4"`.
- **A window without `to` ends where its file ends,** and so does an unmapped one with a `to` behind that. There is no other way to say "to the end".
- **A fade is as long as it says,** to the nearest frame of what is played. In a window that is too short the fade in comes first, and the fade out gets what is left. The [rule is in timing.md](../timing.md#a-window-on-a-sound).
- **An open cut is one that says none of this:** no end, map, direction, speed or fade. Only that one can go on for longer if the tempo slows.
- **`advance` is how much is over when it begins.** A join in the middle of a sound at another speed needs it, because there is no whole frame of the file at that place.
- **`limit` is where a fixed slice stops.** Count from the same origin as `advance`, even when a join moves the start later. This preserves the filter history at a fractional file position.
- **The musical offset of the cut is `offset`.** Add its signed `fade_offset` for the age of its envelope. On the outgoing side of a join, add `before` to that age, then subtract the outgoing `fade_offset` to find the outgoing musical offset. The two offsets agree away from a [captured return](../timing.md#beat-anchors).

**One rule where the first program had two.** It rounded the end of a fade in the file for a sound at its own speed, and took a share of what is heard for the others. So the same fade could be one frame longer in one sound than in the next. An example: 1,001 frames at 48 kHz are 919.67 frames at 44.1 kHz. The first rule made 919 of them, because it rounded two places and took one from the other. Now they are 920.

**Compared once, with the last songs of the first program.** The song with everything in it and two recovery records were written as version 4 and played at 44.1, 48 and 96 kHz by both engines. With the lengths of the fades as they had been, everything was the same to the last bit. With the new rule, 4 of 35 windows at each rate have a fade that is one frame longer or shorter, and nothing else is different.

**No number in a file can overflow.** A place or a time has a numerator and a denominator of 64 bits. They are multiplied and added in 128 bits, and a result that doesn't fit is refused. For a reading at its own speed a place behind the end of the file is its end. A time longer than what there is to hear is all of it.

### A damaged song

A damaged song should lose [as little as possible, and say what](../ARCHITECTURE.md#the-song-file). Keep the contents of anything that cannot be used. It does nothing, costs nothing beside it, and is named when the song opens:

- a lane or a pad for something that isn't there, and a second lane for a setting
- an input of a ducker that leads nowhere, with all the others in its list
- a sound in a clip that can't be read, or that plays nothing at any rate
- a pad or a slot of a scene that can't be read. It can be damaged, or from a newer program that didn't say so in `needs`. Nobody can tell which, and pressing it does nothing

When a second lane has the same address, keep that address in
`duplicate`, with its fields intact. When a knob turns a lane
that is missing on a device in the song, keep its target in
`unbound`. Neither can take the place of something the player
adds or removes later. See [the cases tested](../reviews/2026-12-27b.md).

One thing is left out instead: a [place where nothing arrived](takes.md#where-a-recording-lost-sound) that can't be in its recording. It is a note about a sound and not a part of the song, and it is named as well.

## Order of building

Each row can be merged alone. In rows 1 to 4 the file didn't change.

| | What | Unlocks |
|---|---|---|
| 1 | A song with everything in it, and its sound. [Built](#a-song-with-everything-in-it) | Proof for all that follows |
| 2 | One address in the program. Faders, sends, pads and lanes change by id, with one edit. **Built** | Lanes on the mixer |
| 3 | One reading in the program, for both sides of a crossfade. [Built](#a-reading-as-built) | Maps, comping, the sampler |
| 4 | Numbers for notes and cuts. [Built](#the-number-as-built) | Chance, expression |
| 5 | **Version 4.** [Built](#format-version-4) | Everything below |
| 6 | [Reading from disk](long-sounds.md), [beat anchors](beat-map.md), [slicing](slicing.md), [Keep pitch](stretch.md), [Find sounds](finding.md) and [Bounce in place](bounce.md) built | A break at 174, step 2 of the [order of work](../GOALS.md#order-of-work) |
| 7 | [Device controls and a plugin’s `base`](controls.md) and [lanes on the mixer](mixer.md) built. [Touch, Latch and Write](../timing.md#when-the-hand-lifts) in the window and on gestures reported by a plugin | Step 3 |
| 8 | [More pairs to and from a plugin](ports.md) built | Sidechains, several outputs |
| 9 | [Racks, macros and routes](racks.md) in both engines and the window. [Rack files](racks.md#save-a-rack) carry [sampler selections](sampler.md#build-the-layered-bass) | Sounds that can be saved with their controls |
| 10 | [Picks and lanes](comping.md) and [chance](#chance) built. Next, shape | Step 4 |

Rows 2 to 4 touch different files, apart from the list of edits, and can be built side by side. Add new requirements to `needs` as they are built.

### A song with everything in it

It is in `crates/project/tests/songs`, and is there **to notice a change that nobody meant**:

| File | What it is |
|---|---|
| `4-all.json` | The original version 4 example with 291 unknown fields |
| `4-all.44100.txt`, `.48000`, `.96000` | What it sounds like: the mix and each stem as one number for every quarter of a second, and the exact first frame of each. Also ten seconds with the launcher and the loop, and the take |
| `4-take.kept` | A recovery record with a take that was never captured |
| `4-takes.kept`, `4-takes-2.take`, `4-takes-3.take` | A record with two older takes in files of their own |
| `4-lost-lane.json`, `4-lost-input.json` | Saved songs in which one id was changed by hand, so that a lane or an input points to nothing |
| `4-everything.json`, `4-sounds.json` | Two small songs with more fields |
| `4-anchors.json`, `4-stretch.json`, `4-slices.json` | Beat maps, independent pitch and pads |
| `4-controls.json`, `4-mixer.json`, `4-line-parts.json` | Controls, mixer lanes and parts of lines |
| `4-chance.json` | A cropped chord with two turn counts, shared draws and later fields |

Until the first release the program may change the format, and then these files change with it. The sound may not. If it does, say where, by how much and why, and work out one value by hand.

**Compared to the last bit,** without a tolerance. Both engines agree on the mix at all three rates. A few places are also worked out by hand in `crates/headless/tests/frozen/by_hand.rs`. Those allow 10^-6, because they are worked out in 64 bits.

**What the sound can't tell.** A split that continues is only heard where a note is held over it, on a device that starts again with each note. That is one place of eleven. The others are only in the text of the song, and one held bass note is tested by its events.

**What a window plays** is also compared with a second description of the rules, in `crates/project/tests/readings/places.rs`: 60,000 windows at six sample rates, from files of seven rates and edits at six, at five speeds and in both directions. It works in whole numbers and knows nothing of the program. This is a test over many cases and no proof.

## What the owner decided

On 26 December 2026. All as recommended, except the second.

1. **A macro pushes a parameter** and doesn't take it over. The parameter keeps its own knob, lane and hand.
2. **Each placed clip has a lasting seed for its chance.** Moving it or changing the song around it keeps every roll. The proposal was to roll by the beat in the song.
3. **Capturing a clip with chance makes a clip of its own,** no longer linked. All others stay linked.
4. **A note has a number in its clip,** not a full id. It changes [a rule of the song file](../ARCHITECTURE.md#the-song-file).
5. **Cuts share a beat map.** Moving an anchor moves all of them, with *Make independent* for the exception.
6. **A reversed sound that follows the beat mirrors its beats,** so that hits stay on the grid.
7. **Every released version of a stretch stays in the program,** from the alpha on. This limits which methods we can take.
8. **We move to version 4 now,** once row 1 is in. The old file was to be kept as `Name.v3`. Later that day the owner decided that [older files needn't open](#format-version-4), so that isn't built.

Each row that is built changes the other documents with it. Architecture gets identity, parameters and the rules for the song file. timing.md gets the dice, the push, the shape of a note, the place in a map and the exception for Capture, each with an example, a bound and a test. DESIGN.md gets the words macro, rack, chance, anchor and comp.

## Evidence

Read at `247cabb`, before any row was built, so much of it has changed. Nothing here was run. `project/`, `model/` and so on are short for `crates/project/src/` and its neighbors. The plugin formats are the sources that `Cargo.lock` pins, in `~/.cargo`.

### Parameters

- The file already says `turns: {part, what}`, and the program has a track and a place instead: `project/format/parts.rs:188`, `project/control.rs:10-42`. Moving a device renumbers its controls: `project/edit/chains.rs:53-59`. Row 2 has changed both. The type is in `project/address.rs`.
- Six edits change values by position: `Send`, `Chain`, `Automate`, `Lane`, `Mix` and `Tempo`, `project/edit.rs:110-168`. Since row 2, `Set` changes them by address, and `Automate` and `Lane` go by id. `Send` makes and deletes one, and says whether it is taken before the volume. `Tempo` and `Solo` are no parameters.
- Only a plugin's number and one switch on the drive do anything: `headless/build.rs:83-97`. Two controls on one setting are refused, and so are more than 128 on a device: `headless/build.rs:144-165`, `engine/turned.rs:11`.
- A lane whose part is no device of the song is dropped with a message: `project/format/reading.rs:288-293`.
- The master has a reserved id in the program and none in the file: `project/id.rs:22`. Version 4 [can name it](#format-version-4).
- A touch in a plugin's window arrives as a number without value, beginning or end: `plugins/talk.rs:67-70`. VST3 `beginEdit` does nothing: `plugin-worker/vst3/handler.rs:124-146`. CLAP's beginning is ignored: `plugin-worker/clap/sound.rs:253-265`.
- The limit of a block: 4,096 events and 384 repairs, `engine/halves.rs:26-35`. The grid is 64 frames: `model/control.rs:9`.
- CLAP has a value and a separate amount of modulation, and a flag for parameters that take it: `clap-sys-0.5.0/src/events.rs:71-98`, `clap-sys-0.5.0/src/ext/params.rs:17`. We send only values: `plugin-worker/clap/input.rs:168-174`.
- The VST3 bindings have no modulation of a parameter. The word appears only as a category of effect: `vst3-0.3.0/src/bindings.rs:15049`. They have a way to ask for the new number of an old parameter: `:12587-12594`.

### Ports

- One pair each way to a plugin, and three kinds of event: `plugins/link.rs:53-55`, `:84-129`. A changed layout gets a new name for its order, so that an old worker refuses it: `plugins/talk.rs:21-33`.
- The kernel lets a node have several outputs, each with its own latency, and pads each input: `timing/graph.rs:24-54`. The builder uses one output: `headless/rig.rs:126-153`.
- A sidechain is a second input, taken from the end of the other track's devices: `headless/wiring.rs:206-210`, `:353-359`. A device in another process only passes on the first: `engine/halves.rs:226-230`. Only the ducker can listen: `project/document.rs:369-371`.
- VST3: only the first bus of each kind is on, and event outputs are never on: `plugin-worker/vst3/buses.rs:70-88`.
- A CLAP port has a stable id: `clap-sys-0.5.0/src/ext/audio_ports.rs:17-24`, and the comment in `clack-extensions-0.2.0/src/audio_ports.rs:164-167`. A VST3 `BusInfo` has a name, a type and a channel count, and no id: `vst3-0.3.0/src/bindings.rs:4918-4925`. Each format has one latency: `clap-sys-0.5.0/src/ext/latency.rs:9-11`, `vst3-0.3.0/src/bindings.rs:5712`.

### Notes

- A note has no id: `project/note.rs:9-40`. An edit finds it by its whole value, `project/edit/chord.rs:21-24`, and its unknown fields by key and start, `project/document.rs:240-243`. Row 4 has changed the first: `project/number.rs`. The second stays, because it hands the fields to the playback model, which has no number. There no two notes share a key and a start.
- Every edit checks all ids of the song: `project/edit.rs:291-295`, `project/format.rs:502-540`. *Make independent* copies a clip and gives only the clip a new id: `project/edit/clips/independent.rs:153-156`.
- In the playback model a note takes 80 bytes, as [timing.md](../timing.md) says. By its fields there are 3 bytes to spare, so a 32-bit number would make it 96: `model/clip.rs:33-47`, `timing/tempo.rs:7-11`. Keep numbers in a list beside the notes, as unknown fields are, or measure first.
- Two notes on one key at once are refused: `model/clip.rs:224-233`.
- A split keeps the clip and marks the right part as continuing: `project/edit/clips/phrase.rs:95-106`. So its turns begin on the same beats as before. It gives that part a new id, and its offset is wrapped into one turn: `:98-105`, `model/song.rs:139-140`. So the number of the turn is lost there, and has to be written down. Placing a clip over the middle of another does the same: `project/edit/clips/placing.rs:206`.
- A placement has a lasting id: `project/document.rs:391-404`. A paste gets a new one: `project/edit/clips/transfer.rs:223`.
- The transport knows how much music has been repeated: `timing/route.rs:25-35`.
- Capture refers to the clip that was launched: `project/take.rs:265-273`. The take still has the clip as it played: `:278`. One edit may expand to 262,144 things: `project/edit/expansion.rs:10`.
- CLAP expression 6 is pressure. The standard VST3 Note Expression type 6 is text. VST3 carries poly pressure in a separate event with a note id. See `clap-sys-0.5.0/src/events.rs:49-55` and `vst3-0.3.0/src/bindings.rs:4805-4826,14225-14229`. The first value belongs on the frame of the note: `clack-common-0.2.0/src/events/event_types/note_expression.rs:84-88`.

- [Steinberg's tuning type](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/v3.8.0_build_66/vst/ivstnoteexpression.h)
  has a neutral value of 0.5. Add the bend in semitones divided
  by 240. [CLAP](https://github.com/free-audio/clap/blob/1.2.6/include/clap/events.h)
  takes the bend in semitones. One octave up gives 0.55 and 12.
  Both bindings call tuning type 2.

### Sounds

- A cut and the other side of a crossfade repeat the same fields: `project/sounds.rs:59-96`, `project/sounds/crossfade.rs:12-33`. A window: `project/sounds/window.rs:13-41`. Row 3 has changed that in the program, and version 4 in the file.
- A place in the file is worked out as one exact fraction and rounded once: `project/sounds/window.rs:61-70`. The result depends only on the value of that fraction, so writing it as a fraction of file frames loses nothing. That was an argument on paper. Row 3 has tested it, and so has the [comparison](#a-reading-as-built) with the last songs of the first program.
- The two ways of rounding a fade: `project/sounds/window.rs:128-147` and `:197-218`.
- Every use of `origin` that I found takes it off `offset` or puts it back: `project/sounds.rs:370`, `:434-437`, `project/sounds/window.rs:75-77`, and in `project/edit/clips/`, `transfer/copies.rs:145` and `independent/join.rs:302-321`.
- A device has a version of its sound, which `stretch` copies: `project/document.rs:314-319`.

### The format

- The version, the seven names and the two refusals: `project/format.rs:34`, `:47-106`, `:185-195`.
- A program won't save over a file that it can't read, and keeps the one before as `.bak`: `project/file.rs:89-112`. Tested in `crates/project/tests/files.rs:64-77`, and for version 4 itself in `documents.rs:312-318`.

### Not known

- How real plugins take a push, what they save meanwhile, and whether what they report in their own window includes it. The pinned sources don't say. Try the test plugin first.
- Whether every plugin expects its side input on the same frame as its main one. The pinned sources don't say. We take it that they do.
- Which expressions each plugin supports, on which bus and channel, and which values it permits. The pinned VST3 description gives a default, range and step count in `vst3-0.3.0/src/bindings.rs:14128-14133`.
- How the shared stretch sounds on three real breaks. [Synthetic measurements](stretch.md#cost-on-one-mac) cover one computer.
- How many points of expression a real MPE controller sends, and whether 4,096 messages in a block are enough for them.
- How many mapped sounds can play together on a particular computer. The [bound on position](../timing.md#beat-anchors) says nothing about processor time.
