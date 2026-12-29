# Living Signal tasks: https://just.systems/man/en/

# List the recipes.
[default]
help:
    @just --list --unsorted

# Every gate, run side by side. It must pass before each commit.
[parallel]
check: lint proofs reference test wasm deny

# Run every gate with fewer workers per Cargo build and per nextest suite.
[arg("jobs", pattern='^[1-9][0-9]*$')]
check-limited jobs='4':
    @CARGO_BUILD_JOBS={{quote(jobs)}} NEXTEST_TEST_THREADS={{quote(jobs)}} just check

# Install the checked wheels once. Keep other packages in a developer's environment.
setup-python:
    python3 -B tools/python_lock.py
    uv sync --locked --inexact

# Check the environment offline, then format, lint and type check without writing.
python:
    python3 -B tools/test_python_lock.py
    uv sync --check --offline --locked --inexact
    .venv/bin/ruff format --check
    .venv/bin/ruff check
    .venv/bin/ty check

# Dependencies between packages and the rules every one inherits.
boundaries:
    python3 -B tools/test_boundaries.py
    python3 -B tools/boundaries.py

# Check even private links in the documentation beside the code.
[env("RUSTDOCFLAGS", "-D warnings")]
rustdoc:
    cargo doc --workspace --all-features --document-private-items --no-deps --locked

# Formatting, lints and workflows.
[env("CARGO_BUILD_WARNINGS", "deny")]
lint: python boundaries rustdoc
    python3 tools/lengths.py
    python3 tools/review.py --strict
    cargo fmt --check
    zizmor --offline .github
    cargo shear --locked --deny-warnings
    cargo lint
    cargo lint-safe

# Apply the formatting and lint fixes that can be made automatically.
fix:
    cargo clippy --workspace --all-features --all-targets --locked --fix --allow-dirty --allow-staged
    cargo fmt
    .venv/bin/ruff check --fix tools tests/reference spikes
    .venv/bin/ruff format

# How long ago the architecture was looked at, and what has changed for ever since.
review:
    @python3 tools/review.py

# What is in some Rust files, and where. `--find NAME` prints what is called that.
outline *args:
    @python3 tools/outline.py {{args}}

# The solver's answers, then deliberate breakages of the model.
proofs:
    .venv/bin/python proofs/check.py

# Both references against the timing fixture.
reference:
    python3 tests/reference/check_case.py
    python3 tests/reference/tempo_map.py

# Every test, on this machine.
[env("NEXTEST_STATUS_LEVEL", env("NEXTEST_STATUS_LEVEL", "leak"))]
test:
    cargo nextest run --workspace --locked
    # Match the standalone worker without the song reader's JSON features.
    cargo test --locked -p plugins --lib talk::tests

# The same tests in WebAssembly, and the engine for browsers. The host, plugins and
# the window talk to a real computer, so they stay out.
[env("CARGO_TARGET_DIR", env("CARGO_TARGET_DIR", "target") / "wasm")]
[env("NEXTEST_STATUS_LEVEL", env("NEXTEST_STATUS_LEVEL", "leak"))]
wasm:
    cargo check -p engine --target wasm32-unknown-unknown --locked
    cargo lint-web
    cargo lint-wasi
    cargo nextest run --workspace --exclude host --exclude desktop --exclude plugins --exclude plugin-worker --exclude rack --exclude test-plugin --target wasm32-wasip1 --locked

# Advisories, licenses and sources of every dependency.
deny:
    cargo deny check

# Open the window.
app:
    cargo build --release -p plugin-worker
    cargo run --release -p desktop

# Play the jam live. Add `demo` to have it perform by itself.
play *args:
    cargo run --release -p host --example play -- {{args}}

# Break the kernel one change at a time. Slow, so it is not part of `check`.
mutants *args:
    cargo mutants --jobs 8 --timeout 20 {{args}}
