"""Check compensated_chain.json by rendering it one sample at a time.

timing.py reaches the expected frames by arithmetic. This moves actual samples
through actual delays and looks where they land, so the two agree only if the
fixture is right. Neither may ever import the engine.

Usage: python3 tests/reference/check_case.py
"""

import json
import pathlib
import runpy
import sys
from fractions import Fraction
from typing import NotRequired, TypedDict

if not __debug__:
    sys.exit("run without -O: optimised Python skips every check")

HERE = pathlib.Path(__file__).parent
case = json.loads((HERE / "compensated_chain.json").read_text(encoding="utf-8"))
expected = case["expected"]
q = case["source_occurrence"]
LENGTH = expected["sink"]["frame"] + 100


Edge = TypedDict("Edge", {"from": str, "pad": int})
Signal = list[int]
Outputs = dict[str, Signal]


class Node(TypedDict):
    id: str
    kind: str
    value: NotRequired[int]
    latency: NotRequired[int]
    inputs: NotRequired[list[Edge]]


def delay(signal: Signal, frames: int) -> Signal:
    return ([0] * frames + signal)[:LENGTH]


def only_impulse(signal: Signal) -> int:
    hits = [frame for frame, value in enumerate(signal) if value]
    assert len(hits) == 1, hits
    return hits[0]


def impulse(value: int) -> Signal:
    return [value if frame == q else 0 for frame in range(LENGTH)]


def render(nodes: list[Node]) -> tuple[Outputs, dict[str, Outputs]]:
    """Return each node's output and the padded inputs it saw."""
    outputs: Outputs = {}
    inputs: dict[str, Outputs] = {}
    for node in nodes:
        name = node["id"]
        if "inputs" not in node:
            outputs[name] = delay(impulse(node.get("value", 1)), node.get("latency", 0))
            continue
        assert "latency" in node, name
        pads = [edge["pad"] for edge in node["inputs"]]
        assert min(pads) == 0, f"{name} is padded more than it needs"
        inputs[name] = {e["from"]: delay(outputs[e["from"]], e["pad"]) for e in node["inputs"]}
        arrivals = {only_impulse(signal) for signal in inputs[name].values()}
        assert len(arrivals) == 1, f"{name} inputs arrive at {sorted(arrivals)}"
        # The probe passes its audio input through. Everything else sums.
        heard = list(inputs[name].values())[: 1 if node["kind"] == "probe" else None]
        outputs[name] = delay([sum(values) for values in zip(*heard, strict=True)], node["latency"])
    return outputs, inputs


outputs, inputs = render(case["nodes"])
seen = {
    "source": only_impulse(outputs["note"]),
    "join": only_impulse(inputs["null_bus"]["arm_b"]),
    "control": only_impulse(outputs["control"]),
    "sink": only_impulse(outputs["master"]),
}
assert seen == {name: point["frame"] for name, point in expected.items()}, seen
assert all(expected[name]["offset_in_128"] == frame % 128 for name, frame in seen.items())
assert set(outputs["null_bus"]) == {expected["join"]["sum"]}

# A constant one through the gain step: silent up to the frame, open from it.
step = expected["control"]["gain_step"]
gain, level = [], step["before"]
for event in inputs["control"]["step"]:
    level = step["after"] if event else level
    gain.append(level)
assert set(gain[: step["from_frame"]]) == {0} and set(gain[step["from_frame"] :]) == {1}

# The control and the sink stay put however late the trigger's own output is.
for variant in case["trigger_variants"]:
    nodes = json.loads(json.dumps(case["nodes"]))
    next(n for n in nodes if n["id"] == "trigger")["latency"] = variant["latency"]
    control = next(n for n in nodes if n["id"] == "control")
    next(e for e in control["inputs"] if e["from"] == "trigger")["pad"] = variant["pad"]
    assert only_impulse(render(nodes)[0]["master"]) == expected["sink"]["frame"], variant["name"]

# Walk the transport frame by frame, so nothing here relies on a modulo.
start, end = case["transport_loop"]
project_frames, playhead = [], start
for _ in range(LENGTH):
    project_frames.append(playhead)
    playhead = start if playhead + 1 == end else playhead + 1
for point in case["loop_history"]:
    assert project_frames[point["render_frame"] - point["input_latency"]] == point["project_frame"]
latency = expected["control"]["frame"] - q
beats = Fraction(
    project_frames[expected["control"]["frame"] - latency] * case["tempo_bpm"],
    case["sample_rate"] * 60,
)
assert beats % 1 == Fraction(expected["control"]["quarter_note_phase"])

# Every block size delivers each point once, at the frame it should.
for size in case["block_sizes"]:
    for frame in seen.values():
        owners = [b for b in range(0, LENGTH, size) if frame in range(b, b + size)]
        assert len(owners) == 1

# The first bar that every affected path can still reach.
launch = case["launch"]
bar = case["sample_rate"] * 60 * launch["beats_per_bar"] // launch["tempo_bpm"]
assert launch["requested_bar_frame"] == bar


def reachable(frame: int) -> bool:
    return all(frame - lead >= launch["first_editable_frame"] for lead in launch["remaining_leads"])


assert reachable(launch["earliest_frame"]) and not reachable(launch["earliest_frame"] - 1)
candidate = bar
while not reachable(candidate):
    candidate += bar
assert candidate == launch["committed_frame"]

# The two references must agree with each other too.
arithmetic = runpy.run_path(str(HERE / "timing.py"))
assert arithmetic["want"] == seen
assert arithmetic["phase"] == Fraction(expected["control"]["quarter_note_phase"])
assert (arithmetic["earliest"], arithmetic["committed"]) == (
    launch["earliest_frame"],
    launch["committed_frame"],
)
print(
    f"{case['name']}: {len(case['nodes'])} nodes rendered "
    f"over {LENGTH} frames, both references agree"
)
