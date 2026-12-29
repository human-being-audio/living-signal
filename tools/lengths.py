"""No Rust file in `crates/` is longer than somebody can keep in mind.

An agent that reads one takes all of it into its context, again after every change.
"""

import subprocess
import sys
from pathlib import Path

MOST = 700


def main() -> None:
    # Use Git from the developer environment. All arguments are fixed.
    listed = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "crates/*.rs"],  # noqa: S607
        capture_output=True,
        check=True,
        encoding="utf-8",
    )
    paths = [Path(name) for name in listed.stdout.splitlines()]
    count = {path: len(path.read_bytes().splitlines()) for path in paths if path.exists()}
    if not count:
        sys.exit("There are no files to check. Run this from the root of the repository.")
    long = {path: lines for path, lines in count.items() if lines > MOST}
    for path, lines in sorted(long.items(), key=lambda one: -one[1]):
        print(f"{path} has {lines} lines, and {MOST} is the most.")
    if long:
        sys.exit("Move what belongs together into a module of its own.")


if __name__ == "__main__":
    main()
