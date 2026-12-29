"""Run proofs/timing.smt2 and check what Z3 actually said.

Z3 exits 0 whether a statement holds, fails or is unknown, so the answers are
compared one by one. Each mutation then breaks the model on purpose, and the
check that guards that rule has to change its answer. A mutation nobody notices
means the check proves nothing.

Usage: .venv/bin/python proofs/check.py
"""

import os
import pathlib
import shutil
import subprocess
import sys

VERSION = "4.13.3"
TIMEOUT_SECONDS = 30
MODEL = pathlib.Path(__file__).with_name("timing.smt2")

# unsat: no counterexample exists, so the statement holds.
CHECKS = [
    ("sat", "the assumptions are consistent"),
    ("unsat", "padding is nonnegative, aligned and the least possible"),
    ("unsat", "exactly one half-open block owns each frame"),
    ("unsat", "the input's source occurrence is recovered exactly"),
    ("unsat", "a raw delay change cannot keep input time consecutive"),
    ("unsat", "the common deadline holds iff both edits are still possible"),
    ("sat", "a one-frame padding error is caught"),
]

# (what goes wrong, original text, broken text, the check that must notice)
MUTATIONS = [
    ("contradictory assumptions", "(>= b 0) (> n 0)", "(>= b 0) (< b 0) (> n 0)", 0),
    ("padding one frame long", "() Int (- L a))", "() Int (+ (- L a) 1))", 1),
    ("compensation applied twice", "() Int (- L b))", "() Int (* 2 (- L b)))", 1),
    ("blocks overlap by one frame", "(< x len)", "(<= x len)", 2),
    ("blocks miss their first frame", "(<= 0 x)", "(< 0 x)", 2),
    ("transport read from the global clock", "(- (+ start k) L)", "(+ start k)", 3),
    ("equal delays treated as a change", "(and (distinct a b) (=", "(and (= a a) (=", 4),
    ("launch at the earliest path, not the latest", "(ite (>= (+ f a) (+ g b))", "(ite (<= (+ f a) (+ g b))", 5),
    ("the deliberate error removed", "(+ q b pb 1)", "(+ q b pb 0)", 6),
]


def find_z3():
    # On Windows Python isn't in the folder that packages put their programs in.
    places = [pathlib.Path(sys.executable).parent, pathlib.Path(sys.prefix) / "bin"]
    found = shutil.which("z3", path=os.pathsep.join(map(str, places))) or shutil.which("z3")
    if not found:
        sys.exit("z3 not found. See the commands in AGENTS.md.")
    version = subprocess.run([found, "--version"], capture_output=True, text=True, check=True).stdout
    if version.split()[2:3] != [VERSION]:
        sys.exit(f"need Z3 {VERSION}, found: {version.strip()}")
    return found


def solve(z3, model):
    run = subprocess.run(
        [z3, f"-T:{TIMEOUT_SECONDS}", "-smt2", "-in"],
        input=model, capture_output=True, text=True, timeout=TIMEOUT_SECONDS + 10,
    )
    answers = run.stdout.split()
    if run.returncode or run.stderr.strip() or set(answers) - {"sat", "unsat"} or len(answers) != len(CHECKS):
        sys.exit(f"z3 gave no clean set of answers (exit {run.returncode}):\n{run.stdout}{run.stderr}")
    return answers


def main():
    z3 = find_z3()
    model = MODEL.read_text(encoding="utf-8")
    failures = 0

    for number, (answer, (expected, meaning)) in enumerate(zip(solve(z3, model), CHECKS)):
        ok = answer == expected
        failures += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {number} {answer:<5} {meaning}")

    for fault, original, broken, guard in MUTATIONS:
        if model.count(original) != 1:
            sys.exit(f"mutation '{fault}' no longer matches the model exactly once")
        ok = solve(z3, model.replace(original, broken))[guard] != CHECKS[guard][0]
        failures += not ok
        print(f"{'ok  ' if ok else 'FAIL'} check {guard} notices: {fault}")

    if failures:
        sys.exit(f"{failures} failed")
    print(f"{len(CHECKS)} checks and {len(MUTATIONS)} mutations passed with Z3 {VERSION}")


if __name__ == "__main__":
    main()
