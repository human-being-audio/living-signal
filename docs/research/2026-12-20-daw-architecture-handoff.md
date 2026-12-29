# DAW architecture handoff for a fresh  session

**Research snapshot · 20 December 2026**<br>
**Status · Product intent, research findings and proposed engineering contract. No DAW implementation is implied.**

## 1. Start with the failure a musician can hear

At 174 BPM, a sixteenth note lasts 86.21 ms. Put a 2,048-frame linear-phase EQ and a 4,096-frame spectral processor before a beat-synced gate at 48 kHz. The audio reaching the gate is 128 ms old, almost one and a half sixteenths. If the gate sees the global playhead, it opens over the wrong part of the bass. Delaying the other tracks at the master cannot repair that performance.

Now launch a scene on the next bar, use a kick on another track to duck that bass, switch oversampling on, record the jam into the arrangement, then export stems. **Can we prove the notes, sidechain, gate, automation, transport and recorded edits still describe the same performance?** This is the product's first engineering question.

Use these failures to evaluate the architecture before committing to a framework.

| Failure | Consequence | First proof to demand |
|---|---|---|
| A graph aligns waveforms but sends one transport position everywhere | LFOs, sequencers and automation drift relative to their own input | A downstream phase probe and a gain step agree with a latency-free reference through a loop |
| A late scene launch reaches only some tracks before their render deadlines | One gesture becomes two musical events | All affected tracks commit together or all defer, with a reason |
| A MIDI transformer and the receiving instrument both apply compensation | Notes are double-delayed, sometimes only at block boundaries | Trace note identity from origin to audible impulse through both paths |
| A latency change invalidates queued audio or capture timestamps | Pops, missing notes, misplaced overdubs | Change latency during a held note and inspect the transition and take |
| Plugin UI, file reads, RPC or an agent stalls the audio callback | Audible interruptions or a lost project | Hang each service under load while measuring callback deadlines and recovery |
| A project saves opaque state with missing plugins or samples | A song becomes impossible to reproduce on another OS | Restore offline, preserve unknown state and play an aligned freeze |
| A desktop dependency leaks into the engine | Linux or browser support becomes a rewrite | Run the same headless fixture on three OSes and in WebAssembly |

### Non-negotiable correctness rule

**Make delay compensation formally exact within its declared scope, starting with the first commit.** Keep the kernel small. Each extension must preserve the old guarantees and prove its own timing assumptions before entering verified operation. This rules out a parallel, less precise scheduling path for clips, agents or exports. [Section 5](#5-formal-correctness-is-a-lifecycle-requirement) includes five solver-checked statements, a deliberate counterexample and the proof obligations for the actual implementation. [Section 10](#10-first-implementation-task) is the first coding assignment.

### Product mandate

Build an original digital audio workstation (DAW) for electronic production and performance. Use Ableton Live and Bitwig Studio as workflow references. A musician should be able to improvise in a clip launcher, keep other tracks playing a linear arrangement, capture that performance, edit it, automate and modulate devices, route audio and MIDI freely, then export exactly what was intended. Dense, phase-sensitive bass music at 170–178 BPM is a useful stress case.

- **User priorities** — Automatic plugin delay compensation (PDC) for audio, MIDI, automation and musical context. macOS, Windows and Linux from the start. A scalable architecture. Native third-party plugin editors embedded in the rack where supported. Use modern coding agents to accelerate engineering.
- **Recommended direction** — Desktop first, portable Rust engine, Rune as a replaceable native UI candidate, VST3 and CLAP adapters, early WebAssembly (Wasm) validation. Browser-only operation with built-ins is valuable. A browser product or an in-app AI assistant is optional.
- **Open decisions** — Product name, repository, licensing and distribution, reuse versus implementation, plugin isolation defaults, UI framework commitment, scheduling limits and performance targets. No decision here authorizes publishing, purchasing or choosing a code license for the user.
- **Meaning of “better”** — Publish reproducible tests, traceable latency, predictable failure behavior and repeatable creative workflows. Avoid blanket claims about competitors. No public evidence reviewed establishes who leads across all these cases.

### Instructions for the next agent

1. Inspect the selected workspace, applicable `AGENTS.md`, Git status, manifests, existing tests and CI. Preserve ongoing work. This handoff assumes no particular checkout. If explicitly asked to implement in an empty writable project, start a small Rust workspace there.
2. Start with [the prior art](#2-what-already-exists) and [the first implementation task](#10-first-implementation-task). Check the cited revisions before making a dependency decision. Keep an evidence log with source, revision, finding, uncertainty and a reproducible test.
3. Build an independent timing reference, then evaluate whether an existing graph meets the contract. Run the tests and report actual results, gaps and exact commands. Keep the first change reviewable. Leave the full GUI, plugin library, AI integrations and distributed execution for later milestones.
4. Read [the numerical fixture](#11-executable-reference-fixture) before writing a scheduler. It fixes the sign, time origin and expected output frames. A fresh session needs no chat history.

## 2. What already exists

**Suhina is the closest match found. Leyline is the first reusable component to evaluate.** Several teams clearly are thinking about timing early. A README checkbox for PDC says little about event timing during graph changes. The opportunity is to demonstrate the entire workflow under stress and let users inspect the result.

These are source and documentation observations. No competitor was built, benchmarked or auditioned for this handoff. Pinned links identify inspected snapshots. Roadmaps, issue status and release claims can change.

| Project | Evidence and significance | What to do with it |
|---|---|---|
| [Suhina](https://github.com/suhina-daw/suhina-daw) | Pre-alpha Rust DAW, launcher and arrangement, three desktop OSes, isolated plugin hosting, shared actions and undo for UI, CLI and agents. Its [timing specification][su-spec] distinguishes source, device input, presentation and scheduling lead. [Automation tests][su-tests] and [effect context tests][su-context] exercise real cases. | Read first. At the pinned revision the spec lists further work on note/instrument context, live latency changes, recording and render-ahead transitions. Recheck [the tracking issue](https://github.com/suhina-daw/suhina-daw/issues/1566). Benchmark those exact cases. |
| [Tessera](https://github.com/tcrigdon1/Tessera_DAW) | Early Rust DAW with both views. Its [engine tests][te-tests] check quantization, empty slots and overrides. A [realtime test][te-rt] instruments launches and MIDI for allocations. | Adopt the idea of testing musical semantics and allocation behavior separately. Check behavior with unequal route latency. |
| [Leyline][ly-readme] and [Grimoire][grimoire] | Rust graph and headless engine projects in the Signals & Sorcery ecosystem. Leyline tests [heard versus processing time][ly-send], [event compensation][ly-events], [random block cuts][ly-reference] and [heap traffic][ly-alloc]. Its snapshot lists a common latency per node, no event-output-to-parameter routing and no parallel level execution yet. | Run the same fixtures through a thin adapter. Check heterogeneous output timing, control fan-in, state migration and future multicore scheduling. Look for extension points before writing a new executor. |
| [Ethereal](https://github.com/diegoimbert/ethereal) | Arrangement-focused DAW with a Rust engine, native and web execution. Inspect the [worklet][eth-worklet], [Wasm controller][eth-web] and [plugin capabilities][eth-formats]. | A concrete portability reference. Verify feature differences and costs across builds. Its workflow does not establish launcher parity. |
| [openDAW](https://opendaw.studio/manuals/delay-compensation) | Browser DAW documenting downstream automation alignment and a 100 ms path limit. Also documents [WebCLAP devices](https://opendaw.studio/manuals/create-webclap-with-ai) and [one undo step per agent request](https://opendaw.studio/manuals/connect-ai-agent). | Against that documented cap, the 128 ms example leaves 28 ms, or 1,344 frames at 48 kHz, uncompensated. This is arithmetic from its policy, not a measured result. Make limits visible and reject or explicitly degrade. |
| [AURA][aura] | Agent-built Rust/Tauri DAW with local AI services and a policy-gated MCP endpoint. Its reviewed roadmap lists graph PDC and VST3 as future work. | Study agent workflows and crash reports. Verify present source before relying on advertised features. |
| [SignalDAW][signal] | Small browser scheduler that computes relative offsets against the longest track chain. | Useful starter comparison. A track-level offset alone cannot resolve a mid-chain event, sidechain merge or historical transport. |

### Learn from mature systems

- [Live's Delay Compensation FAQ](https://help.ableton.com/hc/en-us/articles/209072409-Delay-Compensation-FAQ) documents compensation of audio, automation and modulation, plus exceptions for song-position-synced devices, visual timing and certain return routings. Saying Live ignores automation would be inaccurate.
- [Bitwig's engineering overview](https://www.bitwig.com/modern-foundations/) advertises PDC, sample-accurate VST3 automation and per-note features. Treat these as baseline expectations. Compare with identical fixtures, monitoring settings, versions and audio buffers before making a competitive claim.
- Tracktion Engine's [summing node][tr-sum], [latency node][tr-delay] and [plugin node][tr-plugin] are useful precedents for path balancing, audio and MIDI buffering, state reuse, automation and bypass.
- Ardour's [route implementation][ard-route] and [delay line][ard-delay] show how pre-roll, automation, MIDI buffering and transitions complicate a simple longest-path algorithm.
- [Live Session View](https://www.ableton.com/en/live-manual/12/session-view/) and [Bitwig launcher behavior](https://www.bitwig.com/userguide/latest/triggering_launcher_clips_0/) inform the playback model below. [DAWproject][dawproject] is an interchange candidate with scenes, clips and arrangement structure. Preserve a richer native format and report export losses.

**Build versus reuse decision** — Keep the product's time model, musical edits and acceptance tests independent. Compare an existing engine, a graph dependency and a minimal custom reference against the same fixtures. Record pass/fail, adaptation cost, license compatibility, supported platforms, stability and structural gaps. Study code under its own license. Do not import code or tests on the assumption that a public repository permits arbitrary reuse. Leyline's [manifest][ly-cargo] lists MIT, and Suhina identifies GPL terms. Recheck all dependencies before adoption.

## 3. One performance model for Session and Arrangement

The transport keeps moving while the musician changes views. Every track has one active source, plus an optional pending change. Changing the visible panel does nothing to playback.

| State or instruction | Proposed behavior |
|---|---|
| `Arrangement` | Read linear placements at the current song position. |
| `Launcher(clip_revision, start, phase, loop)` | Read the launched content against its own phase, using the shared tempo and meter. Distinguish retrigger from legato phase inheritance. |
| `LauncherStopped` | Silence new source events and release owned notes. Keep device tails according to policy. Arrangement continues elsewhere. |
| `ReturnToArrangement` | Resume the arrangement at its current position. Default to the earliest feasible instant. Allow an explicit grid. |
| `Scene` | A transaction of per-track launch, stop, return or no-op actions. An empty slot must distinguish stop from leave unchanged. A scene tempo or meter change is part of the same commit. |
| `Pending` | Store request ID, requested grid, target occurrence, revision, status and reason for any deferral. Show queued and sounding states separately. |

Keep clips as immutable content revisions with stable IDs. A placement holds a source range, phase, warp map, loop behavior, transpose, gain and envelopes. Beats are appropriate for musical content and absolute frames for source audio. Preserve both through tempo edits. Track inserts, routing, sends and mixer state survive a source switch.

### A scene has a deadline before the musician hears the bar

Consider a session with a 6,144-frame processing delay. If only 200 frames remain before an audible downbeat, the source audio for that downbeat can already be irrevocably processed. Moving the playhead or quantizing the UI gesture cannot make the engine meet that deadline.

1. Timestamp the gesture at ingress, map the requested grid to a specific future occurrence and compute a candidate presentation time.
2. Work backward through each affected path's processing lead, device queue and render-ahead commitments. Compare each required source or control injection point with its first still-editable frame. Count each delay once. Preflight assets, capacity and cancellation of obsolete commands.
3. If any required edit is too late, defer the entire transaction to the next feasible grid in Studio mode. Show the chosen boundary and reason. A separate Performance policy may choose a different, visibly reduced-latency path. Never partially launch by accident.
4. Commit at the agreed musical occurrence, releasing old notes, handling sustain, expression and chase, then emitting new events in a deterministic order. For same-frame retriggers, release the old owned voice before starting its replacement. Preserve explicitly ordered plugin events.
5. Capture the **committed** transition, clip revision, launch phase, source offsets, resolved chance/follow actions, tempo changes, automation, stops and returns. Keep the requested time for diagnostics. Build editable arrangement placements in one undoable take. Preserve the underlying arrangement. Replay without a live launcher and compare the event trace and rendered audio.

Define how arrangement loops, launcher loops and the recording destination interact. For an arrangement loop, increment an occurrence counter and write a new take per pass. A repeated bar number cannot identify a unique recorded event. Keep clip envelopes, lane automation, manual overrides and modulation distinct. Specify parameter domains, summing or override rules, clamping and return-to-automation behavior per parameter. Log the winning value and its origin in diagnostic builds.

## 4. Time is the engine contract

Use signed 64-bit frame positions at the engine rate, checked arithmetic for allocations and offsets, and an explicit rounding rule at musical boundaries. Derive grid positions from an anchored tempo map with sufficient precision. Avoid accumulating rounded beat lengths. Keep the distinction between a sample frame and an individual stereo channel sample.

| Quantity | Meaning |
|---|---|
| `r`, render frame | Monotonic output frame index within a render epoch. Workers may compute ranges early or out of order. Wall time is separate. |
| `q`, source occurrence | Unique frame on an unrolled source stream. The same project bar may appear many times. In the simple fixture, a zero-latency source emits occurrence `q` at `r = q`. |
| `H(q)`, transport history | Immutable spans mapping occurrences to project frame, quarter-note position, tempo curve, meter, loop pass, play state, launch phase and revision. Include explicit pre-roll and discontinuities. |
| `A(v)`, aligned input latency | How far behind the source stream the material arriving at processor `v` is. Its own processing latency is excluded. |
| `P`, presentation | For a stable single sink, occurrence `q` leaves the graph at `q + L_sink`. Convert that frame to estimated device presentation time using device timestamps and queue depth. Account for buffering once. |
| Render-ahead | Amount already computed or committed before playback. It affects edit deadlines and memory. It is not additional musical delay by definition. |

For a stable, feed-forward, same-rate graph, a processor at render frame `r` receives musical context **`H(r − A(v))`**. It will usually produce material corresponding to an older occurrence. Supply input time for input-relative processing. A deliberate output-synced generator or a parameter controlling output gain may need a different declared anchor. A black-box plugin may not disclose this distinction.

### Compile the graph

The editable project is authoritative. Its compiler resolves typed ports, channel layouts, timing groups, sample-rate conversions, plugin contracts, alignment delays and bounded storage off the audio thread. A render plan is immutable topology plus separately owned mutable DSP state. The real-time executor borrows prepared buffers. UI and background tasks never mutate the active graph.

Apply these equations to each group of inputs that must represent the same musical instant. Let `d` be intrinsic processing delay and `t` be non-artistic transfer delay.

```text
arrival(e) = output_latency(source_port(e)) + t(e)
A(group)   = max(arrival(e) for e in group), or 0 at a source
pad(e)     = A(group) - arrival(e)
out(v,p)   = A(reference_group(v,p)) + d(v,p)
```

Propagate in topological order. This latency pass costs O(vertices + edges) for a directed acyclic graph (DAG). It says nothing about real-time DSP cost. Include nested groups, returns, dry/wet paths, instrument inputs, aligned sidechains, cue buses, the metronome and export taps. Model each output sink and decide which need mutual alignment. A monitoring mix may deliberately have a different budget.

- Compensate technical delays such as lookahead, resampling and declared IPC buffering. Preserve musical delays such as echo, groove, leading silence, manual track offsets and intentional sidechain anticipation. A filter's frequency-dependent phase shift is not removable with a single integer delay.
- Treat audio, timestamped notes, parameter changes, modulation and analysis as typed connections. Declare an anchor and a delivery contract per port. A detector that reports an earlier transient has both the time it refers to and the earliest frame at which the result is available.
- For a scheduled input-relative event with occurrence `q`, inject at `q + A(v)`. In a callback covering `[b, b+n)` emit offset `q + A(v) − b` only if it lies in `[0, n)`. In a split block rebase to the sub-block start. Deliver a boundary event once in the next block.
- For routed plugin events, translate the plugin's output offset to an absolute emitted frame first. Apply residual edge compensation once. Keep the originating occurrence or known mapping when available. If a plugin already delayed its MIDI output, blindly adding its reported audio latency again is wrong. Distinguish pass-through, delayed, predictive, generated and unknown semantics. Mark uncertainty and support measured overrides.
- A routed control path that is late must delay the consuming audio or use scheduled precomputation when possible. Sending a trigger into the past is impossible. One MIDI stream feeding two instruments may need different delivery frames.
- Detect strongly connected components. Reject algebraic cycles with the offending path. Allow explicit causal feedback with a true delay and a processing quantum small enough to honor it, or constrain feedback to at least a supported quantum. Do not change a musical feedback delay merely because the hardware buffer size changed.
- At an oversampling boundary convert delay to the common timebase, preserving rational residuals. Implement and measure fractional compensation where necessary or disclose the residual. The first integer-frame proof makes no sub-sample phase guarantee.

### History, events and plugin adapters

A single subtraction from the current song cursor fails at a loop. For a loop `[0, 48000)`, at render frame 48,010 an input delayed by 257 still sees frame 47,753 of the preceding pass. It reaches the new pass at 48,257. Keep bounded history covering the maximum permitted delay and outstanding transitions. Split work when each node's delayed span crosses a discontinuity. Do not reconstruct prior tempo or automation from the latest edited project.

| Adapter | Required translation |
|---|---|
| VST3 | Read [processor latency][vst-audio], respond to [latency restart notifications](https://steinbergmedia.github.io/vst3_dev_portal/pages/FAQ/Processing.html), and populate [ProcessContext][vst-time] with consistent project samples, beats, bar position, flags, tempo and cycle bounds at the node input. Preserve the SDK's distinct continuous-time semantics. Set only valid fields. Use [event offsets][vst-events] and [parameter queues][vst-param]. Communicate presentation latency where supported. |
| CLAP | Preserve [steady time][clap-process] independently of musical jumps. Use timed [transport, note, expression, value and modulation events][clap-events]. Follow [activation and restart rules][clap-latency] for latency changes. |
| Built-in | Supply sample-rate modulation where needed. Let processors consume span iterators or exact sub-blocks. Count generated and dropped events and keep note ownership through all transitions. |
| External MIDI or hardware insert | Calibrate audio loopback, distinguish device input, device output and graph delay, map event clocks to the audio clock, monitor drift and measure jitter. Apply recording correction once. Show uncertainty for devices without reliable timestamps. |

The inspected VST3 headers are SDK 3.8.1. VST3 parameter points imply piecewise linear interpolation. For a step at `k`, send the old value at `k−1` and the new value at `k`, preserving the prior endpoint when the step lands at block start. Test an interpolating consumer, not just a queue dump. For ramps, define approximation error and event budgets. Split or approximate time-varying context within each format's capability. Some plugins smooth parameters, quantize internally, ignore transport, require fixed blocks or report wrong latencies. Distinguish **host-delivery accuracy** from observable plugin response. Keep a compatibility record by plugin ID, version, format, OS and sample rate.

### State changes and causality

| Situation | Proposed behavior and test |
|---|---|
| Start, seek, loop, stop | Prime history and required DSP state before audible playback. For a hard seek, use a new epoch, invalidate stale events, release or chase notes, and define tail policy. For a loop, let delayed pre-wrap material finish under the old context. |
| Bypass and freeze | Latency-preserving dry path for compensated bypass, with an appropriate crossfade. Preserve note cleanup. Mark whether frozen files already contain compensation and where they re-enter the graph. |
| Live latency change | Validate and allocate a replacement plan off-thread. Reuse compatible state by persistent ID. Rebase queued events using occurrence and revision. Activate at a safe boundary. Use retained history, bounded reserves or a documented fade/re-prime. Reject over-budget edits without corrupting the running plan. Never process one plugin instance concurrently in two plans. |
| Late MIDI or a monitored mic | Schedule at the earliest feasible point and mark lateness. Offer a separate low-latency monitoring path. Recording alignment and what the performer heard are different quantities. Cannot predict live input through 128 ms of lookahead. |
| Offline export and stems | Use the same graph and scheduler, pre-roll, remove technical lead once, drain tails and preserve inter-track sidechains. Distinguish additive pre-master stems from solo renders through a nonlinear master. Only claim null tests for mathematically equivalent paths. |
| Overload, queue full, crashed plugin | Preflight caps. Prefer refusing an edit over silent truncation. Reserve a note-release/reset path. On a live deadline miss use a defined delay-matched fallback, instrument silence or controlled fade, raise a counter and recover outside the callback. |

Proposed modes are Studio for exact scheduled playback, Performance for bounded monitoring latency with visible exclusions, and Offline for throughput and repeatable output. Add per-route hybrid monitoring only once clocks and recording offsets have tests. Define a maximum supported compensation duration and memory budget from measurements. Above the limit, show the offending path and offer freeze, bypass or a larger prepared budget.

## 5. Formal correctness is a lifecycle requirement

A feature that bypasses the timing model is a correctness regression even if it sounds fine in one demo. The core rule is simple enough to review on paper.

> For each accepted plan, every aligned port processing render frame `r` must identify the same source occurrence `q` as its peers. Its transport and scheduled controls must refer to that occurrence. Every accepted event must reach each intended destination exactly once at the specified frame, or have an explicit, auditable cancellation under an allowed transition.

### Make the contract small enough to verify

Put one pure timing kernel between the project and every backend. Use distinct types such as `Occurrence`, `RenderFrame`, `ProjectFrame`, `Delay`, `BlockOffset` and `PlanEpoch`. No implicit casts. Keep sample math out of UI widgets, plugin wrappers and agent integrations. Make one representation authoritative and derive caches. Use newtypes with range checks and zero heap work in the inner loop.

**Proposed proof boundary.** Begin with finite same-rate DAGs, nonnegative integral latency, delay-honest ports, constant latency within an epoch, a known source history, bounded accepted resources and timely execution. Each output carries a logical time label. A lookahead limiter can inspect future samples while its output still represents a declared reference frame. PDC aligns these labels, not waveform peaks. A reverb tail, parameter smoothing or nonlinear DSP need not reproduce a dry input.

Have the optimizer emit a **plan certificate** alongside every candidate plan. A small, independent checker runs off the audio thread before publication. It verifies full port and edge coverage against the canonical graph, topological ranks, cut feedback edges, source anchors, device/port contracts, group maxima, nonnegative pads, buffer bounds, history capacity, exact event routes, output leads and schedule dependencies. Bind the certificate to the immutable plan, graph revision, device rate and validated plugin configuration. Reject invalid plans, retain the previous one if still valid and identify the violating edge. If a live device already changed its latency, quarantine or re-prime it instead of continuing under a false certificate.

**Why this works for a fixed DAG.** A source at `q` produces a label `q`. Suppose each predecessor carries that label at its certified output frame. On edge `e` the label arrives at `q + arrival(e)`. Applying `A − arrival(e)` delivers it at exactly `q + A`. Every edge in the group agrees. The processor contract advances delivery by `d` and preserves the reference label. Induction in topological order proves sink alignment. The maximum is the least feasible common arrival because every causal pad is nonnegative. Half-open interval partitioning gives unique event block ownership. Actual exactly-once delivery still requires correct queues, fan-out and cancellation.

**An impossibility result matters here.** If delay changes from `a` at frame `r` to `b` at `r+1`, adjacent source labels differ by `1 + a − b`. They are consecutive only if `a = b`. A raw change of delay tap necessarily repeats or skips source time. For uninterrupted strict playback, keep a constant effective latency within a prepared budget and prove input history, processor state and event migration remain valid. A reserve by itself does not restore plugin state. Otherwise defer the change, or end one epoch and explicitly re-prime the next. Crossfading can hide a click. It cannot prove a seamless time mapping.

### Proof obligations that stay in the repository

| ID | Obligation | Required evidence before enabling the capability |
|---|---|---|
| P1 | Accepted acyclic plans preserve source labels at every aligned input and sink. No invalid plan is activated. | Machine-checked induction or verified traversal, plus independent certificate checker and invalid-certificate tests. |
| P2 | Each accepted event has exactly one owner per destination. Splitting or coalescing callbacks preserves its absolute frame, value and deterministic ordering. | Interval proof plus queue, fan-out, same-sample ordering, bounded capacity and cancellation invariants. |
| P3 | Transport reads the correct occurrence through wrap, seek, tempo edits and stops. Automation interpolation preserves specified endpoints. | History lookup and split-span proof. Explicit rounding and approximation bounds. Compare with an independent high-precision reference. |
| P4 | No old-epoch event leaks or disappears during swaps. No state is reused after retirement. | Transition model including stale commands, pending note-offs, failure and cancellation. Concurrency and ownership tests on the real implementation. |
| P5 | All affected scene edits commit at one accepted occurrence or none commit. Captured playback reproduces those source transitions. | Deadline, transaction and replay invariants with late, missing-resource and cancellation cases. |
| P6 | Arithmetic and memory bounds hold for every admitted plan. Unsupported cases fail explicitly. | Check fixed-width overflow, negative pre-roll, indexing, capacity, conversions, wraparound and rejection behavior. |
| P7 | Every adapter preserves the verified timestamps within its declared capability. | Trace comparison at the actual ABI boundary, plugin probes, hardware loopback and measured jitter. Mark third-party and physical behavior as measured or unknown. |

**Tooling recommendation.** Start with the [SMT-LIB](https://smt-lib.org/logics.shtml) checks below and a small Rust checker. Prototype [Verus](https://verus-lang.github.io/verus/guide/) on the actual integer checker and event mapper so the specification stays close to production code. If a separate mathematical development is justified, [Lean 4](https://lean-lang.org/doc/reference/latest/) can express the DAG and trace theorems. Require an explicit refinement argument to the shipped Rust in that case. [Kani](https://model-checking.github.io/kani/) is useful for bounded implementation checks. [TLA+ with TLC](https://lamport.azurewebsites.net/tla/tools.html) can explore edit, cancellation and epoch interleavings. Select the smallest maintainable toolchain. A bounded state search is not a general proof.

**Lifecycle gate.** Pin verifier versions and assumptions. Put the invariant IDs in the spec, code, tests, review template and CI. Every changed behavior needs a changed contract, a falsifying example, a proof or explicitly bounded claim, an implementation trace and a regression test. Fail the verified build on an unproved obligation, `unknown`, timeout, skipped verifier, new unchecked assumption or an unexpected solver result. Require review for changes to the oracle, trusted code, numerical tolerance or scope. Mutation-test +1 frame, double compensation, wrong clock, stale epoch, early launch and overflow. Archive small counterexamples, seeds and proof logs. Unsupported behavior stays outside the verified mode. Run checks after scheduler optimizations and every dependency upgrade.

### Checked starting point

The following block is a standalone solver input. Save as `timing.smt2` and run `z3 timing.smt2` with [Z3](https://github.com/Z3Prover/z3). At preparation time Z3 4.13.3 checked these assertions via its library API. Expected output, in order, is `sat unsat unsat unsat unsat unsat sat`. Check 0 excludes inconsistent assumptions. Checks 1–5 ask for a counterexample to each statement. Check 6 deliberately breaks alignment. In check 5, `a,b` denote remaining leads to a common presentation boundary, `f,g` the first editable injection frames in the same frame domain and `t` the proposed boundary. Round the resulting earliest time up to the next legal grid.

```smt2
(set-logic QF_LIA)
(declare-const q Int)
(declare-const a Int)
(declare-const b Int)
(declare-const t Int)
(declare-const start Int)
(declare-const n Int)
(declare-const m Int)
(declare-const f Int)
(declare-const g Int)
(assert (and (>= a 0) (>= b 0) (> n 0) (> m 0)))
(define-fun L () Int (ite (>= a b) a b))
(define-fun pa () Int (- L a))
(define-fun pb () Int (- L b))
(define-fun r () Int (+ q L))
(define-fun k () Int (- r start))
(define-fun inside ((x Int) (len Int)) Bool (and (<= 0 x) (< x len)))
(check-sat) ; 0. Assumptions have a model
(push 1)
(assert (not (and (>= pa 0) (>= pb 0)
                  (= (+ q a pa) r) (= (+ q b pb) r)
                  (=> (and (>= t a) (>= t b)) (>= t L)))))
(check-sat) ; 1. Nonnegative, aligned, least possible common latency
(pop 1)
(push 1)
(assert (and (inside k (+ n m))
             (not (and (xor (inside k n) (inside (- k n) m))
                       (= (ite (inside k n) (+ start k)
                              (+ start n (- k n))) r)))))
(check-sat) ; 2. Exactly one half-open sub-block owns r, reconstructing r
(pop 1)
(push 1)
(assert (not (= q (- (+ start k) L))))
(check-sat) ; 3. Recover the source occurrence at the input
(pop 1)
(push 1)
(assert (and (distinct a b) (= (- (+ start 1) b) (+ (- start a) 1))))
(check-sat) ; 4. A direct delay change cannot preserve consecutive input time
(pop 1)
(push 1)
(define-fun earliest () Int (ite (>= (+ f a) (+ g b)) (+ f a) (+ g b)))
(assert (not (= (>= t earliest) (and (>= (- t a) f) (>= (- t b) g)))))
(check-sat) ; 5. Common deadline iff both source injections remain editable
(pop 1)
(push 1)
(assert (and (= a 257) (= b 0) (distinct (+ q b pb 1) r)))
(check-sat) ; 6. A deliberate one-frame padding error admits a counterexample
(pop 1)
(exit)
```

**Scope of the result.** Five integer statements were solver-checked for arbitrary mathematical integers satisfying their premises. This does not yet prove an arbitrary Rust graph, machine-size arithmetic, device performance, note lifecycle, concurrency, a live plugin or an entire DAW. Those obligations remain visible above. Never turn an arithmetic proof into a product-wide guarantee.

## 6. A scalable implementation that preserves the model

Start with a few packages. Split only where a capability, dependency or ownership boundary warrants it.

| Boundary | Owns | Must stay independent of |
|---|---|---|
| `model` | Stable IDs, schema, commands, undo, transactions, clip sources, routing, tempo map | Windows, devices and the audio callback |
| `timing` | Checked frame types, transport spans, event mapping, plan validation and evidence | Runtime scheduling, native APIs and plugins |
| `engine` | Compiler, delay lines, buffer arena, processor contracts, single-thread reference and production executor | GUI, files, networking and platform event loops in the render path |
| `host` | Device clocks, audio/MIDI I/O, scanner, VST3/CLAP adapters, native editors, isolation and calibration | Musical scheduling decisions |
| `desktop`, `web`, `headless` | Rune views, browser worklet bridge or CLI, all submitting the same commands | Private playback logic or mutable access to active DSP state |

Rust and a C++ adapter can share a native process with borrowed buffers. Prefer a narrow C ABI with opaque handles or a reviewed `cxx` bridge. Keep exceptions and panics from crossing FFI. Encode buffer lifetime, thread ownership and destruction rules. A shared library is still native. Process isolation changes the ownership and deadline contract.

### Real-time rules

- No heap allocation or last-reference destruction, locks, blocking waits, file/network calls, GUI work, unbounded retries or synchronous logging on the callback. Preallocate delay rings, scratch audio, histories, event queues and telemetry. Pre-touch memory. Keep OS scheduling and plugin behavior in the measured trust boundary.
- Prepare plan swaps off-thread. Use a bounded handoff, explicit acknowledgements and off-thread retirement. Preserve compatible state including delayed events. Never queue an unbounded number of plans while a user drags a control. Parameter edits usually update event streams without recompiling topology.
- Start single-threaded. Keep an independent offline oracle. Then schedule independent branches with persistent workers, bounded tasks and precomputed dependencies. Prioritize the longest remaining compute path. Preserve a stable mix order. Benchmark serial chains separately from wide parallel graphs and account for third-party plugins' own workers.
- Stream media from background workers through prefetch rings. Record into bounded buffers with an independent writer, recovery journal and visible disk-pressure policy. Version project schemas, store content hashes, non-destructive edits, plugin IDs, opaque state and fallback renders. Test crash recovery, undo after reload and missing-device relinking.
- Keep a latency inspector per port showing intrinsic delay, input time, pad, output lead, clock origin, capacity, misreport overrides and reasons for deferral. Timestamp meters and playheads against presentation. Collect trace data in preallocated rings with an explicit dropped-telemetry counter.

At 48 kHz, 64 frames give 1.333 ms for the entire callback. A stereo 32-bit float delay ring for 6,144 frames costs 48 KiB. A thousand such rings cost 46.875 MiB before metadata, longer histories, event queues and overlapping plans. Budget in bytes and operations, not only tracks. Share read-only delay history for compatible fan-outs with distinct read taps. Reject excess before activation.

**Proposed performance protocol.** CI runs deterministic fixtures and simulated deadlines. Physical machines run 44.1/48/96 kHz at 32–1,024 frames where supported. Scale 16/64/256-track projects with serial DSP, wide fan-in, dense automation, sends, recording and rapid editor churn. Add 1,000+ lightweight nodes for compiler and memory stress. Record callback median, p99, p99.9, maximum, actual missed deadlines, underruns, command lead, queue high-water marks, graph compile/swap duration, worker utilization and bytes. Run a 30-minute baseline and overnight soak on named hardware. Target zero host-caused dropouts and zero host callback allocations at the declared supported load. No percentile alone establishes a hard deadline guarantee.

## 7. Native hosting and inline plugin editors

**Source-level finding.** [Rune][rune] is a pre-release GPU UI framework. The earlier inspection used [381a56c](https://github.com/anomalyco/rune/commit/381a56ccf2617dfb7d5e99d33e6a6fd2d577473e). The native APIs were rechecked at [75744ce][rune] for this handoff. Pin the full revision in experiments. Rune's [NativeView][rune-view] exposes the expected parent handles. A working cross-platform VST3 host still requires an integration test. Rune's [desktop embedding API][rune-inverse] covers the reverse direction, such as building a plugin whose UI uses Rune.

1. Keep a persistent `NativeView::new()` in UI state. Mount with `el().size(w, h).native_view(&slot)`. Enable [desktop-shell][rune-features] and X11 where needed. Wait for a backed, mounted slot and successful `HasWindowHandle` access via `raw-window-handle`. An unmounted slot may be hidden while `in_window()` stays true. Track visibility and attachment separately.
2. Add a wrapper that fills Rune's slot. Inside it, maintain a host-owned native parent at the **negotiated** editor size. Rune auto-sizes direct children. This extra level lets fixed-size editors scroll or center without being stretched. Keep pointer lifetimes on the UI thread and release children before the slot.
3. Create the VST3 controller's `ViewType::kEditor`, check availability and supported platform type, get its preferred size, install `IPlugFrame` and attach using [IPlugView][vst-view]. Be ready for a synchronous resize during attachment. For host requests consult `canResize` and `checkSizeConstraint`. For an accepted plugin request that changes size, resize the parent and deliver `onSize` within that call stack. Guard reentrancy. Update Rune state afterward. See the [SDK EditorHost][vst-host] and [resize sequence](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical%2BDocumentation/Workflow%2BDiagrams/Resize%2BView%2BCall%2BSequence.html).
4. Forward relevant focus and keyboard behavior without stealing text input or processing shortcuts twice. On detach, follow the SDK sample, clear the frame and call `removed()` once for a successfully attached view while the parent is alive. Release the editor independently of DSP. A missing or broken custom UI should leave usable generic parameter controls.
5. Compare a thin SDK adapter against [JUCE's VST3 host][juce-vst] and [native parent support][juce-parent] if reuse warrants it. Evaluate message-loop ownership, latency/event translation, license, build size and compatibility. Choose a single owner for each plugin instance and GUI loop. CLAP has its own [GUI contract][clap-gui].

| Target | Native integration and initial I/O candidates |
|---|---|
| macOS | [Rune AppKit][rune-mac] exposes an [NSView](https://developer.apple.com/documentation/appkit/nsview) above Metal. Use AppKit points and main-thread lifetime. Test Retina changes, menus, responder chain and Apple Silicon binaries. Core Audio and Core MIDI. Consider AU later. |
| Windows | [Rune Win32][rune-win] exposes a child HWND. VST3 expects physical pixels. Check [Per-Monitor V2](https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows), [window DPI](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getdpiforwindow) and optional [VST3 scale support][vst-scale]. Avoid double scaling. Test 100/125/150/200% and mixed monitors. WASAPI, ASIO and timestamped MIDI where available. |
| Linux | [Rune Linux][rune-linux] creates backing lazily. Target native Linux plugins under X11 first, including an X11 build running under XWayland. Test XEmbed and the VST3 event/timer run loop. PipeWire, JACK or ALSA, with corresponding MIDI input. A Linux process does not automatically host Windows binaries. |

**Wayland is a distinct engineering track.** Rune's shared-display subsurface alone does not implement Steinberg's [Wayland host/compositor contract][vst-wayland]. The reviewed CLAP GUI header specifies floating windows for Wayland. Offer a separate compatible editor window or generic controls where possible. Do not promise X11 embedding inside a native Wayland window. Keep Linux in the first CI matrix even if editor capabilities differ.

Start device evaluation with [CPAL](https://github.com/RustAudio/cpal) behind a narrow trait. Measure full-duplex timing, device changes, timestamps and low-latency controls before selecting final backends. Scan unknown plugins out of process from the beginning. Use trusted test plugins in process for the first editor spike. Evaluate worker-per-instance or grouped workers for production, explicitly budgeting IPC and queue latency. A native pointer is process-local. In-process embedding tests do not establish cross-process UI support. Never block the callback indefinitely on a plugin host.

**Editor test matrix.** Start with SDK samples, a self-authored timing probe and an open instrument such as Surge XT. If available, add Serum, Vital, Pro-Q, soothe2 and Kontakt. Record actual versions. Exercise attach/detach 100 times, scroll, clip, resize, hide/show, edit text, open menus, drag between monitors, close a parent mid-edit and crash a worker. Native children are OS-composited surfaces. Arbitrary Rune transforms, shader effects or alpha blending over them cannot be assumed. [macOS tests][rune-mac-tests] and [Windows tests][rune-win-tests] are useful starting points.

## 8. Browser portability without making desktop wait

**A browser can run the portable engine.** A standard browser page cannot directly load arbitrary installed native VST3 binaries, host their OS windows or assume ASIO access. Wasm executes inside a [sandbox](https://webassembly.org/docs/security/). A plugin built specifically for the web is different from an existing native binary.

- **Pure browser** — Compile the same scheduler, project model and built-in DSP to Wasm. Render through [AudioWorkletProcessor](https://developer.mozilla.org/en-US/docs/Web/API/AudioWorkletProcessor/process) using the actual frame count and [Web Audio contract](https://www.w3.org/TR/webaudio/). Keep the internal graph under one timing authority. Allocate and warm up ahead of playback. Test single-thread first, then SIMD and workers where available. Feature-detect [cross-origin isolation](https://developer.mozilla.org/en-US/docs/Web/API/Window/crossOriginIsolated) for shared buffers, provide a bounded fallback and measure its added lead. Use [output timestamps](https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/getOutputTimestamp) for the display and detect [Web MIDI](https://developer.mozilla.org/en-US/docs/Web/API/Web_MIDI_API) support. Test suspend, tab throttling, resume, device changes, storage limits and export. Evaluate [WAM 2](https://www.webaudiomodules.com/docs/intro/) and WebCLAP before designing a portable plugin ABI.
- **Browser with a local native engine** — If native plugins are essential, run the entire audio graph and device clock in an installed service. Send versioned commands and metering across an explicitly paired, origin-restricted, authenticated channel. Keep audio local. Offer native floating editors or web parameter panels. Account for late commands and disconnection. This is no longer a zero-install product.
- **Desktop and browser interchange** — Keep original plugin state, aligned frozen audio, dependencies and an explicit capability report. Opening and saving a project on another platform must not destroy a missing plugin. A future remote render worker can reuse the same contract. Defer distributed live DSP until drift, failure, jitter and network lead are measured.

## 9. How to use coding agents effectively

Use agents first as implementers, independent test authors and reviewers. In-product AI is a separate decision. A deterministic headless interface helps both.

- Assign small changes with an invariant ID, failing fixture, approved scope and acceptance command. Have an independent reviewer derive counterexamples from the contract. Keep the oracle independent of the scheduler. An agent must not make a failing test pass by silently relaxing the timing tolerance.
- Expose versioned operations with stable IDs, expected project revision, idempotency key, target occurrence, validation, preview, atomic commit and undo. Use the same commands for the UI, CLI and any future Model Context Protocol (MCP) integration. Distinguish accepted, queued, committed, deferred, rejected and cancelled. A stale revision must fail cleanly.
- Provide headless commands for graph inspection, an event trace, a source-to-sink latency explanation, fixed-range renders, capture/replay and minimized reproductions. Agent-generated code and network work stay off the audio thread. If enabling an assistant, default to scoped project access and one undo group per request. See [Suhina's design record][su-mcp].
- Keep a short `AGENTS.md`, architecture decision records, a runnable fixture corpus and evidence matrix in the eventual repository. Never rely on a previous conversation or a screenshot for a timing requirement.

## 10. First implementation task

**Deliver a headless timing proof and a reuse decision.** No plugin installation or audio hardware is needed. If the next prompt is simply “start,” implement the first three steps in the designated project and run the available checks. Preserve this specification and report exactly which guarantees remain open.

1. **Commit the contract first.** Add `docs/timing.md`, `proofs/timing.smt2`, `tests/reference/timing.py` and a machine-readable case for section 11. Use the embedded checks verbatim as a baseline. Make CI validate the solver output, not merely its process exit code. Include a table linking P1–P7 to proof status, trusted assumptions, test names and outstanding gaps.
2. **Implement a pure Rust slice.** Add typed frames, half-open spans, an occurrence history with loops, and a small feed-forward plan compiler with a separate validator. Implement a fixture processor that actually delays samples, an instrument that emits a single impulse per note, a gain step, a phase probe and a recorder of per-port event offsets. Compare rendered buffers and observed calls against the independent fixture. Do not compute expected results by calling production code. Implement the first machine-checked Rust refinement for the event mapper or label that implementation explicitly unverified.
3. **Run a comparison.** Evaluate pinned Leyline through a disposable adapter if dependencies are available. Measure the same graph, include one event port with a different latency from audio, and document any unsupported operations. Decide whether to reuse, extend or replace it. A failed dependency fetch does not block the offline reference. Return commands, environment, test reports, counterexamples and a short decision record.
4. **Next vertical slice.** Two tracks, one sidechain, one scene, a silent stop, a return and capture to arrangement. Schedule once on time and once too late. Compare replay audio and events. Only then add live processing and physical device tests. Run a small independent Rune plugin-editor spike early enough to avoid committing to a UI architecture on assumption.

After creating the workspace, adapt these checks to its actual package names and pinned toolchain.

```sh
python3 tests/reference/timing.py
z3 proofs/timing.smt2
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo check -p engine --target wasm32-unknown-unknown --locked
```

Add an actual Wasm runtime test alongside the compile check. Use CI runners for macOS, Windows and Linux from the first slice. Run fixed-seed tests on each change, a larger seed corpus nightly and real hardware validation on release candidates. Distinguish “compiled,” “ran headless,” “ran in a browser,” “ran against an actual plugin” and “measured at physical output.”

### Staged exit criteria

| Stage | Release evidence |
|---|---|
| M0 · Timing kernel | Section 11 passes, proof runner and negative controls enforced, typed overflow and capacity errors, reference traces archived. |
| M1 · Graph and events | Random DAGs, nested sends, note transformations, sidechains, automation steps and ramps, tempo/meter changes, bypass, history bounds and arbitrary partitions agree with an independent renderer. |
| M2 · Performance model | Quantized and immediate launches, cancellation, legato/retrigger, automation overrides, scenes, return, recording, replay, undo and save/reload validated. |
| M3 · Desktop and web backends | Native duplex playback/recording and loopback measurements on each OS. Real AudioWorklet render with the same built-in fixture. Inline editor prototype results by platform. |
| M4 · Real plugin hosting | Actual VST3 and CLAP test plugins trace transport, notes and parameters. Exercise dynamic latency, scanner quarantine, editor failure and fallback. Validate sample rate and buffer changes. |
| M5 · Production workflow | Usable launcher, arrangement, piano roll, automation, racks, mixer, media browser, freeze and stem export. Recover a real project after a forced crash. |
| M6 · Scale | Compare serial and parallel plans, stress graph edits, plugin isolation, recording and agent commands under load. Publish workload, supported limits and residual uncertainty. |

A milestone cannot waive a proof obligation for a previously verified capability. The scope of the verified mode expands only as the evidence does.

## 11. Executable reference fixture

**A fixed expected result independent of implementation.** All indexing is zero-based. Use 48 kHz, 174 BPM, an artificial transport loop `[0, 48000)` and an unrolled one-shot source occurrence `q = 48013`. The non-bar-aligned loop is intentional. Audio routing is continuous across it. Start the probe with empty state at `r = 0`.

| Observation | Construction | Expected render frame | Offset in a 128-frame callback |
|---|---|---:|---:|
| Source | A note excites a unit impulse, a second source supplies its inverse | 48,013 | 13 |
| Join | Arm A actually delays by 257, dry arm B gets automatic padding of 257. Observe both separately before summing. | 48,270 | 14 |
| Control | Tap the positive aligned arm through another 5,887 frames. Align an independent trigger, an audio sidechain, a step and the transport phase here. | 54,157 | 13 |
| Sink | Add a 31-frame master delay after the positive control tap. | 54,188 | 44 |

Route the null bus to an observed sink so graph pruning cannot remove it. The join must null exactly and its two inputs must be present. At the control node a separate constant-one test signal must switch gain from 0 to 1 at 54,157, with no earlier ramp. A quarter-note saw locked to project beat must read `377/480000` of a cycle there. The master impulse must be present exactly once. Repeat with a plugin-generated trigger reporting its own delay, and separately with immediate MIDI pass-through. The sink target remains the same when the graph knows the correct contracts.

For the final launch check use a separate timeline at 120 BPM, 4/4. The target is the bar at presentation frame 96,000. Two edits enter at distinct injection points with 257 and 0 frames of remaining lead. Both have already committed frames below 95,800. The earliest common presentation frame is 96,057. Defer both edits to 192,000. Capture that second bar boundary, not the request frame.

The following Python 3 reference was executed during preparation. It checks arithmetic and test vectors only. The next agent must use actual processor data, including nonzero taps, and assert the step, phase, MIDI and replay conditions against a running engine.

```python
from fractions import Fraction
from random import Random

RATE, BPM, LOOP = 48_000, 174, 48_000
Q = 48_013  # occurrence, 13 frames after wrap
# Manually derived from the diagram in the table. No graph compiler here.
want = {"source": 48013, "join": 48270, "control": 54157, "sink": 54188}
assert Q + 257 == want["join"]
assert want["join"] + 5887 == want["control"] == Q + 6144
assert want["control"] + 31 == want["sink"]
assert (48010 - 257) % LOOP == 47753
assert (48257 - 257) % LOOP == 0

def beat(q):
    return Fraction((q % LOOP) * BPM, RATE * 60)

phase = beat(Q) % 1
assert phase != beat(want["control"]) % 1
assert Fraction(6144 * 1000, RATE) == 128
assert Fraction(6144 * BPM * 4, RATE * 60) == Fraction(928, 625)

# One output frame for each tagged input impulse. The two branches carry
# +1 and -1. A separate positive tap catches the "both missing" false pass.
def impulses(a, b):
    out = {}
    for pos, value in ((a, 1), (b, -1)):
        out[pos] = out.get(pos, 0) + value
    return {k: v for k, v in out.items() if v}

assert not impulses(Q + 257, Q + 257)
assert impulses(Q + 257, Q + 258) == {48270: 1, 48271: -1}

def check_blocks(width):
    rng = Random(174)
    found = []
    start = 0
    while start <= want["sink"]:
        n = width or rng.randint(1, 1024)
        for name, target in want.items():
            if start <= target < start + n:
                found.append((name, start, target - start))
        start += n
    assert [(name, b + k) for name, b, k in found] == list(want.items())
    if width == 128:
        assert [k for _, _, k in found] == [13, 14, 13, 44]

for size in (1, 16, 32, 64, 127, 128, 256, 512, 1024, None):
    check_blocks(size)

# Separate launch example. Times use one common presentation-frame origin.
bar = 96_000  # 4/4, 120 BPM, 48 kHz
first_editable = bar - 200
leads = (257, 0)
earliest = max(first_editable + lead for lead in leads)
committed = ((earliest + bar - 1) // bar) * bar
assert earliest == 96057 and committed == 192000
print(want, "quarter-note phase", phase, "scene", committed)
```

Add adversarial cases at `k−1`, `k` and `k+1` around every block, loop, launch and plan boundary. Include negative pre-roll, 0/1/127/128/129/257/6,144-frame latencies, long runs, tempo ramps, a delay longer than the loop, fan-out to unequal routes, missing plugins, a full event ring and a sample-rate change during recording. For timing use exact frame equality. For floating DSP choose a justified tolerance per operation and separately report any onset displacement.

## 12. Handoff checklist

- [ ] Which operations are formally verified, bounded-checked, tested only, measured only or unsupported?
- [ ] Can an engineer trace a note, an automation value and its corresponding audio through every port and epoch?
- [ ] Can a musician see why a bar was deferred, what the take recorded and how much monitoring latency a device costs?
- [ ] Does the same project preserve its timing across block sizes, tempo edits, launch capture, export and supported platforms?
- [ ] Can a new agent reproduce failures from a command and a small case without this conversation?
- [ ] Which existing components did we evaluate, and what concrete evidence led us to adopt or reject each?

The next engineering report should lead with the smallest failing case or strongest newly proven guarantee. Leave a runnable command and the exact next unresolved obligation.

[su-spec]: https://github.com/suhina-daw/suhina-daw/blob/5e0454969c2e77852930e3859ed6c42ee7c23e4c/docs/spec/plugin-delay-compensation.md
[su-tests]: https://github.com/suhina-daw/suhina-daw/blob/5e0454969c2e77852930e3859ed6c42ee7c23e4c/crates/engine/src/pdc_tests.rs
[su-context]: https://github.com/suhina-daw/suhina-daw/blob/5e0454969c2e77852930e3859ed6c42ee7c23e4c/crates/engine/src/pdc_context_tests.rs
[su-mcp]: https://github.com/suhina-daw/suhina-daw/blob/5e0454969c2e77852930e3859ed6c42ee7c23e4c/docs/decisions/0028-mcp-in-the-running-app.md
[te-tests]: https://github.com/tcrigdon1/Tessera_DAW/blob/0ba37099dea03a9a98b8dfe843f8b711968e882b/crates/engine/src/engine/tests.rs
[te-rt]: https://github.com/tcrigdon1/Tessera_DAW/blob/0ba37099dea03a9a98b8dfe843f8b711968e882b/crates/engine/tests/realtime_launch.rs
[ly-readme]: https://github.com/signalsandsorcery/leyline-audio-graph/blob/64874aac5a2197cb7ba3806234623cb512cdc665/README.md
[ly-send]: https://github.com/signalsandsorcery/leyline-audio-graph/blob/64874aac5a2197cb7ba3806234623cb512cdc665/crates/leyline/tests/sends.rs
[ly-events]: https://github.com/signalsandsorcery/leyline-audio-graph/blob/64874aac5a2197cb7ba3806234623cb512cdc665/crates/leyline/tests/events.rs
[ly-reference]: https://github.com/signalsandsorcery/leyline-audio-graph/blob/64874aac5a2197cb7ba3806234623cb512cdc665/crates/leyline/tests/reference.rs
[ly-alloc]: https://github.com/signalsandsorcery/leyline-audio-graph/blob/64874aac5a2197cb7ba3806234623cb512cdc665/crates/leyline/tests/alloc.rs
[ly-cargo]: https://github.com/signalsandsorcery/leyline-audio-graph/blob/64874aac5a2197cb7ba3806234623cb512cdc665/Cargo.toml
[grimoire]: https://github.com/signalsandsorcery/grimoire-daw-engine/blob/79f9e42c1e95ade118e559fce93b28c89bf8dd5d/README.md
[eth-worklet]: https://github.com/diegoimbert/ethereal/blob/5f576ccae4a7b479d0c35ef33784928fbb162b9b/apps/web/src/engine/engineProcessor.ts
[eth-web]: https://github.com/diegoimbert/ethereal/blob/5f576ccae4a7b479d0c35ef33784928fbb162b9b/crates/ether-wasm/src/web.rs
[eth-formats]: https://github.com/diegoimbert/ethereal/blob/5f576ccae4a7b479d0c35ef33784928fbb162b9b/docs/PLUGIN-FORMATS.md
[aura]: https://github.com/knobo/aura-daw/blob/860bb0b295900f8bc6b28619cdd18003d9c79950/README.md
[signal]: https://github.com/mgkvibez/signaldaw/blob/69e5bccb89fa2cfa1173cef7d509613bfd323f64/src/scheduler.ts
[tr-sum]: https://github.com/Tracktion/tracktion_engine/blob/f222a3b23ccf4d3ffd4abe1c5eea9ae5e75b76d2/modules/tracktion_graph/tracktion_graph/nodes/tracktion_SummingNode.h
[tr-delay]: https://github.com/Tracktion/tracktion_engine/blob/f222a3b23ccf4d3ffd4abe1c5eea9ae5e75b76d2/modules/tracktion_graph/tracktion_graph/nodes/tracktion_LatencyNode.h
[tr-plugin]: https://github.com/Tracktion/tracktion_engine/blob/f222a3b23ccf4d3ffd4abe1c5eea9ae5e75b76d2/modules/tracktion_engine/playback/graph/tracktion_PluginNode.cpp
[ard-route]: https://github.com/Ardour/ardour/blob/36cb46edae29ec377c131a96da83d6ecd3d0049f/libs/ardour/route.cc
[ard-delay]: https://github.com/Ardour/ardour/blob/36cb46edae29ec377c131a96da83d6ecd3d0049f/libs/ardour/delayline.cc
[dawproject]: https://github.com/bitwig/dawproject/blob/ee4dcdde75940f30e14e55401a26955a58b8322b/README.md
[vst-audio]: https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/vst/ivstaudioprocessor.h
[vst-time]: https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/vst/ivstprocesscontext.h
[vst-events]: https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/vst/ivstevents.h
[vst-param]: https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/vst/ivstparameterchanges.h
[vst-view]: https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/gui/iplugview.h
[vst-scale]: https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/gui/iplugviewcontentscalesupport.h
[vst-wayland]: https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/gui/iwaylandframe.h
[vst-host]: https://github.com/steinbergmedia/vst3_public_sdk/blob/586dc5e6c8012c3e4b01c79389375cbe96bdb1da/samples/vst-hosting/editorhost/source/editorhost.cpp
[clap-process]: https://github.com/free-audio/clap/blob/e0657772aac32bb40ab383d9bc2e342ee77aab6a/include/clap/process.h
[clap-events]: https://github.com/free-audio/clap/blob/e0657772aac32bb40ab383d9bc2e342ee77aab6a/include/clap/events.h
[clap-latency]: https://github.com/free-audio/clap/blob/e0657772aac32bb40ab383d9bc2e342ee77aab6a/include/clap/ext/latency.h
[clap-gui]: https://github.com/free-audio/clap/blob/e0657772aac32bb40ab383d9bc2e342ee77aab6a/include/clap/ext/gui.h
[juce-vst]: https://github.com/juce-framework/JUCE/blob/2c30378c68f3a28774cb91b27bd2321992767d96/modules/juce_audio_processors/format_types/juce_VST3PluginFormat.cpp
[juce-parent]: https://github.com/juce-framework/JUCE/blob/2c30378c68f3a28774cb91b27bd2321992767d96/modules/juce_gui_basics/components/juce_Component.h
[rune]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/README.md
[rune-view]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune-shell/src/native_view/mod.rs
[rune-inverse]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune/src/platform/embed/desktop.rs
[rune-features]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune/Cargo.toml
[rune-mac]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune-shell/src/native_view/macos/mod.rs
[rune-win]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune-shell/src/native_view/windows/mod.rs
[rune-linux]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune-shell/src/native_view/linux/mod.rs
[rune-mac-tests]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune/src/native_view/macos_tests.rs
[rune-win-tests]: https://github.com/anomalyco/rune/blob/75744cec4665b9e11516d1a69f31c588cdef3e9a/crates/rune/src/native_view/windows/tests.rs
