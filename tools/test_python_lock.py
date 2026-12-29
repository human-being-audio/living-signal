"""The installed solver must be one the proof runner already allows."""

import tomllib
import unittest
from pathlib import Path

from python_lock import verify

ROOT = Path(__file__).resolve().parents[1]
REQUIREMENTS = (ROOT / "proofs/requirements.txt").read_text(encoding="utf-8")
LOCK = (ROOT / "uv.lock").read_text(encoding="utf-8")
PROJECT = (ROOT / "pyproject.toml").read_text(encoding="utf-8")


class SolverLock(unittest.TestCase):
    def test_the_project_uses_the_reviewed_solver(self) -> None:
        verify(REQUIREMENTS, LOCK, PROJECT)

    def test_a_different_wheel_is_rejected(self) -> None:
        solver = next(p for p in tomllib.loads(LOCK)["package"] if p["name"] == "z3-solver")
        changed = LOCK.replace(solver["wheels"][0]["hash"], "sha256:" + "0" * 64)
        with self.assertRaisesRegex(ValueError, "hashes"):
            verify(REQUIREMENTS, changed, PROJECT)

    def test_changing_the_solver_version_is_rejected(self) -> None:
        other = REQUIREMENTS.replace("z3-solver==", "z3-solver==99.")
        with self.assertRaisesRegex(ValueError, "version"):
            verify(other, LOCK, PROJECT)

    def test_a_source_build_is_rejected(self) -> None:
        other = PROJECT.replace("no-build = true", "no-build = false")
        with self.assertRaisesRegex(ValueError, "build"):
            verify(REQUIREMENTS, LOCK, other)


if __name__ == "__main__":
    unittest.main()
