"""Check the direct imports each part of the DAW may take on.

Cargo supplies the real package names, including dependencies hidden behind
a rename, an optional feature or a platform selection. Checking every source
of an edge keeps higher layers out of the core even through another member.
"""

import json
import subprocess
import sys
import tomllib
from collections.abc import Iterator, Sequence
from pathlib import Path
from typing import TypedDict

# Express what may be used. Each Cargo.toml says what is actually used.
CLOCK = {"timing", "touch"}
DATA = CLOCK | {"model", "sound"}
FILES = DATA | {"project", "tape"}
RENDER = FILES | {"engine"}
PLAYER = RENDER | {"headless"}
STUDIO = PLAYER | {"studio"}
TEXT = {"serde", "serde_json"}
AUDIO = {"libm", "rtrb"}
PLUGIN_API = {"clack-extensions", "vst3"}

# Keep the two leaves free of any dependencies. Neither side of the
# model/engine boundary takes a dependency on the other.
IMPORTS = {
    "timing": set(),
    "touch": set(),
    "model": CLOCK,
    "engine": CLOCK | {"crossbeam-utils", "leyline"},
    "sound": {"libm", "sha2"},
    "tape": AUDIO | {"sound"},
    "project": DATA | TEXT | {"base64", "libm", "winapi-util"},
    "headless": RENDER | AUDIO | {"serde_json"},
    "studio": PLAYER,
    "plugins": CLOCK | TEXT | {"engine", "libc"},
    "test-plugin": PLUGIN_API | {"clack-plugin"},
    "plugin-worker": PLUGIN_API
    | {
        "plugins",
        "engine",
        "touch",
        "clack-host",
        "core-foundation",
        "core-foundation-sys",
        "objc2",
        "objc2-app-kit",
        "objc2-foundation",
    },
    "host": {
        "cpal",
        "midir",
        "core-foundation",
        "libc",
        "objc2-core-audio",
        "objc2-core-foundation",
    },
    "rack": TEXT | {"headless", "plugins", "project", "studio"},
    "desktop": STUDIO | {"host", "rack", "rune", "libm", "serde_json"},
}

# Test harnesses and examples can drive the rest of the system.
DEV = {
    "engine": {"serde_json"},
    "studio": {"engine", "serde_json"},
    "rack": {"engine", "timing"},
    "host": {"headless", "model", "plugins", "project", "timing"},
    "plugin-worker": {"project", "rack", "serde_json", "studio", "timing"},
}


class Dependency(TypedDict):
    name: str
    kind: str | None
    rename: str | None
    target: str | None
    optional: bool


class Package(TypedDict):
    name: str
    publish: list[str] | None
    dependencies: Sequence[Dependency]


def check_package(package: Package, manifest: dict[str, dict[str, bool]]) -> Iterator[str]:
    """All issues in one Cargo package, including imports on other targets."""
    name = package["name"]
    if name not in IMPORTS:
        yield f"{name} has no place in tools/boundaries.py"
        return
    if manifest.get("lints", {}).get("workspace") is not True:
        yield f"{name} needs workspace = true in [lints]"
    if package["publish"] != []:
        yield f"{name} must inherit publish = false"
    for dep in package["dependencies"]:
        other = dep["name"]
        kind = dep["kind"]
        if other in IMPORTS[name] or (kind == "dev" and other in DEV.get(name, ())):
            continue
        how = f" as {dep['rename']}" if dep.get("rename") is not None else ""
        where = f" for {dep['target']}" if dep.get("target") is not None else ""
        group = f"{kind}-" if kind is not None else ""
        yield f"{name} cannot import {other}{how} in [{group}dependencies]{where}"


def main() -> None:
    """Check Cargo's workspace. No compilation or target filtering is needed."""
    # Read the workspace with the same Cargo that builds it.
    output = subprocess.check_output(
        [  # noqa: S607
            "cargo",
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--no-deps",
        ]
    )
    workspace = json.loads(output)
    packages = workspace["packages"]
    if not packages:
        sys.exit("No Cargo packages found")
    problems = []
    for package in packages:
        with Path(package["manifest_path"]).open("rb") as source:
            problems.extend(check_package(package, tomllib.load(source)))
    if problems:
        for problem in sorted(problems):
            print(problem, file=sys.stderr)
        sys.exit("Check docs/ARCHITECTURE.md before changing the allowed imports.")
    print(f"Checked imports and lint inheritance in {len(packages)} workspace packages")


if __name__ == "__main__":
    main()
