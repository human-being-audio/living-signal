"""Check the proof runner's solver hashes before installing Python tools."""

import re
import tomllib
from pathlib import Path


def verify(requirements: str, lock: str, project: str) -> None:
    """Refuse a second solver version, an unreviewed wheel or a source build."""
    settings = tomllib.loads(project)["tool"]["uv"]
    if settings.get("no-build") is not True:
        msg = "Keep source builds off for the solver"
        raise ValueError(msg)
    packages = tomllib.loads(lock)["package"]
    solvers = [package for package in packages if package["name"] == "z3-solver"]
    version = re.search(r"^z3-solver==([\d.]+)\s", requirements, re.MULTILINE)
    if not version or len(solvers) != 1 or solvers[0]["version"] != version[1]:
        msg = "The solver version must match proofs/requirements.txt"
        raise ValueError(msg)
    allowed = set(re.findall(r"--hash=(sha256:[a-f0-9]{64})\b", requirements))
    actual = {wheel["hash"] for wheel in solvers[0]["wheels"]}
    if not allowed or actual != allowed:
        msg = "The solver wheel hashes must match proofs/requirements.txt"
        raise ValueError(msg)


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[1]
    verify(
        (root / "proofs/requirements.txt").read_text(encoding="utf-8"),
        (root / "uv.lock").read_text(encoding="utf-8"),
        (root / "pyproject.toml").read_text(encoding="utf-8"),
    )
