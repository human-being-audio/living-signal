"""What is in some Rust files, and on which lines, so that nobody has to read all of one.

    python3 tools/outline.py crates/studio/src/studio.rs
    python3 tools/outline.py crates/studio/src/studio.rs --find change

With `--find`, whatever has that in its name is printed in full.
"""

import re
import sys
from pathlib import Path

ITEM = re.compile(
    r"^(?P<indent>(?:    )?)(?:pub(?:\([a-z: ]+\))? )?"
    r"(?:(?:const|async|unsafe|extern \"[A-Za-z]+\") )*"
    r"(?P<kind>fn|struct|enum|union|trait|impl|mod|type|static|const|macro_rules!)\b(?P<rest>.*)$"
)
NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


class Item:
    """One item, from its comments and attributes to its last line, counted from 0."""

    def __init__(self, first: int, start: int, last: int, kind: str, name: str) -> None:
        self.first, self.start, self.last = first, start, last
        self.kind, self.name = kind, name
        self.inside: list[Item] = []


def top_of(lines: list[str], start: int) -> int:
    """The first line of the comments and attributes above an item."""
    first = start
    while first > 0:
        above = lines[first - 1].strip()
        if above.startswith(("//", "#[")) and not above.startswith("//!"):
            first -= 1
        elif above in (")]", "]") or above.endswith(")]"):
            opens = first - 1
            while opens > 0 and not lines[opens].strip().startswith("#["):
                opens -= 1
            first = opens
        else:
            break
    return first


def last_of(lines: list[str], start: int, indent: str) -> int:
    """The line that closes an item. The code is formatted, so it is as far in."""
    if re.search(r"[;}]\s*$", lines[start]) and lines[start].count("{") == lines[start].count("}"):
        return start
    for at in range(start + 1, len(lines)):
        line = lines[at]
        if line.startswith(f"{indent}->") and line.endswith(";"):
            return at
        if (
            line.startswith(indent)
            and line[len(indent) : len(indent) + 1] in ("}", ")", "]")
            and not line.rstrip().endswith("{")
        ):
            return at
    return len(lines) - 1


def items(text: str) -> list[Item]:
    """The items of a file, with those of each `impl` and `mod` inside it."""
    lines = text.split("\n")
    found: list[Item] = []
    at = 0
    while at < len(lines):
        match = ITEM.match(lines[at])
        if not match:
            at += 1
            continue
        indent, kind = match["indent"], match["kind"]
        last = last_of(lines, at, indent)
        header = " ".join(match["rest"].split()).rstrip(" {")
        name = header if kind == "impl" else (NAME.search(header) or [""])[0]
        item = Item(top_of(lines, at), at, last, kind, name)
        if indent and found and found[-1].last > at:
            found[-1].inside.append(item)
        elif not indent:
            found.append(item)
        opens = not indent and kind in ("impl", "mod", "trait")
        at = at + 1 if opens else last + 1
    return found


def words(item: Item) -> str:
    return f"{item.name} {item.first + 1}-{item.last + 1}"


def show(path: str, wanted: str | None) -> None:
    text = Path(path).read_text(encoding="utf-8")
    lines = text.split("\n")
    if wanted is None:
        print(f"{path}, {len(lines) - 1} lines")
    for item in items(text):
        if wanted is None:
            inside = ", ".join(words(one) for one in item.inside)
            print(f"  {item.kind} {words(item)}" + (f": {inside}" if inside else ""))
            continue
        for one in item.inside or [item]:
            if wanted in one.name:
                print(f"{path}:{one.first + 1}")
                print("\n".join(lines[one.first : one.last + 1]))


def main(arguments: list[str]) -> None:
    wanted = None
    if "--find" in arguments:
        at = arguments.index("--find")
        wanted = arguments[at + 1]
        del arguments[at : at + 2]
    for path in arguments:
        show(path, wanted)


if __name__ == "__main__":
    main(sys.argv[1:])
