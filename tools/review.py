"""When the architecture has to be looked at again.

The newest file in `docs/reviews/` says at which commit that was done last. A review is
due after so many commits or days, whichever comes first, and `just lint` then says so.
At twice that it refuses to pass.
"""

import re
import subprocess
import sys
from datetime import date, datetime
from pathlib import Path

COMMITS = 60
DAYS = 30
OVERDUE = 2
REVIEWS = Path("docs/reviews")

# What a song file, a plugin or another process can see is for ever.
FOR_EVER = [
    "crates/project/src/format.rs",
    "crates/project/src/document.rs",
    "crates/plugins/src/link.rs",
    "docs/timing.md",
]


def git(*arguments: str) -> str | None:
    # The commands below are fixed. A shallow clone may lack the revision.
    done = subprocess.run(  # noqa: S603
        ["git", *arguments],  # noqa: S607
        capture_output=True,
        encoding="utf-8",
        check=False,
    )
    return done.stdout.strip() if done.returncode == 0 else None


def state(commits: int, days: int) -> int:
    """How urgent it is: 0 if it can wait, 1 if it is due, 2 if it is far too late."""
    return min(OVERDUE, max(commits // COMMITS, days // DAYS))


def main() -> None:
    files = sorted(REVIEWS.glob("[0-9]*.md"))
    if not files:
        sys.exit(f"There is no review in {REVIEWS}.")
    newest = files[-1]
    found = re.search(r"at commit `([0-9a-f]{7,40})`", newest.read_text(encoding="utf-8"))
    if not found:
        sys.exit(f"{newest} doesn't say `at commit` followed by the commit.")
    since = f"{found[1]}..HEAD"
    commits = git("rev-list", "--count", since)
    earlier = 0
    touched: set[str] = set()
    # The first public snapshot follows the last pre-public review by
    # 31 commits. Carry the count and the two durable changes forward
    # until a new review names a commit in the public history.
    if (
        commits is None
        and found[1] == "3f99b6b"
        and git("rev-parse", "--is-shallow-repository") == "false"
        and (root := git("rev-list", "--max-parents=0", "--first-parent", "HEAD")) is not None
    ):
        since = f"{root}..HEAD"
        commits = git("rev-list", "--count", since)
        earlier = 31
        touched.update({"crates/project/src/format.rs", "docs/timing.md"})
    if commits is None:
        # CI has only the last commit.
        print("The history is not here, so nobody knows when a review is due.")
        return
    commits = int(commits) + earlier
    days = (datetime.now().astimezone().date() - date.fromisoformat(newest.stem[:10])).days
    changed = git("diff", "--name-only", since, "--", *FOR_EVER) or ""
    print(f"The architecture was reviewed {commits} commits and {days} days ago.")
    for path in sorted(touched.union(changed.splitlines())):
        print(f"  {path} has changed since, and that is for ever.")
    urgent = state(commits, days)
    if urgent:
        print(f"A review is due: see {REVIEWS}/README.md.")
    if urgent == OVERDUE and "--strict" in sys.argv:
        sys.exit(1)


if __name__ == "__main__":
    main()
