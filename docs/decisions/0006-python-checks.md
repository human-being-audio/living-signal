# Python checks for the tools and references

26 December 2026. The independent timing references, solver driver,
repository checks and frame analysis use Python. The desktop app does
not need Python.

## Run them

Install Python 3.11 or newer and [uv](https://docs.astral.sh/uv/).
Use uv 0.10.11 or newer. CI bootstraps 0.14.0 from the wheel hashes
in [tools/uv.txt](../../tools/uv.txt).

- `just setup-python` checks the solver pin before syncing the local
  environment from [uv.lock](../../uv.lock). Run it again when the lock
  changes. It leaves unrelated installed packages in place.
- `just python` checks the lock and environment offline, then runs
  `ruff format --check`, `ruff check` and `ty check`.
  Both `just lint` and `just check` include it.
- `just fix` includes the safe Ruff fixes for the tools, references
  and spikes, then formats the Python sources outside the protected
  driver. Review the diff. This command also fixes and formats Rust.
- `just proofs` and `just reference` still run the programs. Do both
  after changing anything they use. A type check cannot tell whether
  a reference gives the right frame.

## Why these settings

[One configuration](../../pyproject.toml) applies to the whole repository,
including new scripts. [Ruff](https://docs.astral.sh/ruff/linter/) starts
with all stable rules. Use its formatter. Standalone programs have no
package or copyright header requirement. We write docstrings where they
explain a decision. Keep type annotations on functions. The scripts
can print results and the independent references can assert numerical
examples and use seeded randomness. Our unit tests use the standard library.

[ty](https://docs.astral.sh/ty/reference/configuration/) treats every rule
as an error, checks strict equality and generic narrowing, and ignores
blanket `type: ignore` comments. Check against the oldest supported
interpreter. New code should narrow uncertain values where it uses them.

Keep the proof driver unchanged. It checks the number of answers and the
solver exit status itself. Its executable search rejects an empty path
and a missing path alike. Lint and type check it with the documented
exceptions. Leave it out of automatic fixes and formatting. The solver
version and every allowed wheel hash must agree with the reviewed
[requirements](../../proofs/requirements.txt). Disable source builds.
The timing job on macOS, Linux and Windows still uses those requirements.

## Updating and testing

Review the release, license and wheel hashes. The current tools are uv
(MIT or Apache-2.0), Ruff 0.17.8 (MIT) and ty 1.5.0 (MIT). Change the
tool pin, run `uv lock` and review any new diagnostics. Keep the separate
solver review rule. A new lint is a reason to inspect the code.

Tested on Apple silicon with clean Python 3.11 and 3.14 environments.
Both ran the proofs and both references. Compared the printed results of
the existing tools and references before and after the annotations.
The reference still checks all 1,942 places and frames against the
unchanged tempo fixture. In a temporary directory, a badly formatted
script with an unused import and a wrong return type failed all three
checks. The lock tests reject a changed solver version, a changed wheel
hash and allowing source builds.
