# Contributing to AgentEnv

This guide covers local development, verification and testing a published
GitHub Actions build. Run commands from the `agentenv` repository root unless
noted otherwise.

## Setup

Install Git and [rustup](https://rustup.rs/). Then install stable Rust with
the formatting and linting components and build the CLI.

```bash
rustup toolchain install stable --component rustfmt --component clippy
rustup default stable
cargo build --locked
cargo run --locked -- --help
```

Git is used by the build and integration tests. Native agent tests are ignored
by default and require the corresponding installed CLIs. Run them explicitly
with `cargo test --locked -- --ignored` when those prerequisites are available.
For interactive testing, use a temporary project and home directory to avoid
changing your real workspace registrations or agent settings.

## Local verification before pushing

Follow these steps in order as much as possible. Use the same revision and file
contents on each machine. The Development workflow runs native validation first
and starts the six target checks only after validation succeeds.

### 1. Validate Unix/Mac and Windows

Run the Unix checks on Linux or WSL from the repository root. They need a
native C toolchain, Python 3, Git, Bash, jq, Node.js and sha256sum.

```bash
(
  set -e
  cargo +stable fmt --all -- --check
  cargo +stable clippy --all-targets --locked -- -D warnings
  cargo +stable test --locked
  python3 -m unittest discover -s .github/tests -v
)
```

On macOS, run the three Cargo commands above to validate the native macOS
build. CI runs the Unix/Mac job on Ubuntu, so use Linux or WSL to reproduce
that job in full.

Run the Windows checks in PowerShell from the same revision. Install the
MSVC Rust prerequisites, including the Visual Studio C++ build tools and
Windows SDK. A Windows machine or VM is needed for native Windows tests.

```powershell
cargo +stable clippy --all-targets --locked -- -D warnings
if ($LASTEXITCODE -ne 0) { throw "Clippy failed" }
cargo +stable test --locked
if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
```

CI runs formatting and script tests on Linux. Fix any failures before
continuing to target verification.

### 2. Verify all targets on Linux

After both native validations pass, use Linux or WSL with stable Rust to
reproduce the target checks. Run this Bash block from the repository root.

```bash
(
  set -e
  export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
  targets=(
    x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
    x86_64-apple-darwin aarch64-apple-darwin
    x86_64-pc-windows-msvc aarch64-pc-windows-msvc
  )
  rustup target add --toolchain stable "${targets[@]}"
  for target in "${targets[@]}"; do
    echo "Verifying $target"
    cargo +stable build --lib --locked --target "$target"
    cargo +stable check --all-targets --locked --target "$target"
  done
)
```

The library build generates target-specific machine code. The check also
type-checks the CLI and test targets. These commands do not link executables
or run foreign tests. CI runs the six checks in parallel.

### 3. Push after both stages pass

Review the changes, commit the intended files and push your branch.

```bash
git status
git diff --check
git diff --cached --check
git push -u origin HEAD
```

Check the AgentEnv Development run for the pushed revision. Native release
builds run on pushes to `main` and pull requests targeting `main`.

The development binary is `target/debug/agentenv` on macOS and Linux, or
`target/debug/agentenv.exe` on Windows. The standard release binary is under
`target/release/`. Use `--dry-run` with `apply` to preview workspace changes.

## Build for Windows on macOS

Cross-compile locally to catch Windows compilation and linking errors before
using GitHub runner minutes. Install LLVM and
[`cargo-xwin`](https://github.com/rust-cross/cargo-xwin), then add the Rust
target you need.

```bash
brew install llvm
export PATH="$(brew --prefix llvm)/bin:$PATH"
cargo install --locked cargo-xwin
rustup target add x86_64-pc-windows-msvc
cargo xwin build --release --locked --target x86_64-pc-windows-msvc
```

The first build downloads the Microsoft SDK and CRT components used by
`cargo-xwin`. Review the linked Microsoft license in its documentation.
The output is `target/x86_64-pc-windows-msvc/release/agentenv.exe`.
For Windows Arm64, use `aarch64-pc-windows-msvc` in both the target
installation and build commands.

Cross-compilation does not execute the Windows binary or its tests. Use a
Windows machine, VM or GitHub Windows runner to verify Windows-specific
behavior, installers and shell integration. Local builds catch problems early.
CI remains the independent verification of the committed revision.

## GitHub Actions

The three entry workflows are `verify.yml`, `build.yml` and `release.yml`.

- AgentEnv Development runs on pushes to `develop` and on pull requests.
  It validates Linux and Windows natively, then compiles the library and
  checks all six Rust targets in parallel on Ubuntu. The Unix/Mac validation
  job runs on Ubuntu. macOS target checks also run on Ubuntu.
- AgentEnv Build runs on pushes to `main` and pull requests targeting
  `main`. It builds release binaries on the six native runners and uploads
  binaries and checksums as artifacts for 90 days. Native validation runs
  on Linux x64, Windows x64 and macOS ARM64 for main pushes. The macOS
  validation also runs for pull requests targeting main.
- AgentEnv Release runs on tag pushes. It locates a successful push build
  on main for the exact tagged commit, waiting for an in-progress build
  when needed. It verifies checksums and publishes the artifacts and
  installers. Missing or failed builds prevent publication.

The reusable `validate.yml` groups the Unix/Mac and Windows validation jobs.
Shared steps live in `.github/actions/` and `.github/scripts/`. GitHub
requires reusable workflows to live directly in `.github/workflows/`.
The release workflow never builds binaries itself. A pull-request build
cannot supply release artifacts.

## Prepare and publish a release

1. Set the package version in `Cargo.toml` and `Cargo.lock`. Use three numeric
   components, such as `3.0.0`, and the identical tag without a `v` prefix.
   A prerelease suffix such as `-rc.1` is supported. The release workflow
   rejects invalid tags and tags that differ from the package version.
2. Update the version in `README.md`. Add the release summary, migration
   notes and compatibility details to `RELEASE-NOTES.md`. Keep the entry marked
   Unreleased during preparation and remove the marker when finalizing.
3. Archive completed OpenSpec changes and check their links. Run the
   [local verification](#local-verification-before-pushing) stages.
4. Commit the release preparation and push it to `main`. Wait for the
   successful AgentEnv Build run for that exact commit.
5. Create and push the release tag on that commit. The Release workflow
   verifies the build artifacts and publishes the binaries, checksums,
   installers and release notes. Check the workflow and release assets.

## Install a specific GitHub Actions build

Install the [GitHub CLI](https://cli.github.com/) and sign in with access to
the repository and its Actions artifacts.

```bash
gh auth login --hostname github.com
gh auth status --hostname github.com
gh run list --repo UnifiedAgentEnvironment/agentenv --workflow build.yml --branch main --status success
```

Copy the numeric run ID of a successful full build from the list or from its
GitHub Actions URL. Inspect the run and install its artifact for your platform.

```bash
BUILD_ID=1234567890  # Replace with the actual run ID
gh run view "$BUILD_ID" --repo UnifiedAgentEnvironment/agentenv
agentenv upgrade --build "$BUILD_ID"
agentenv --version
```

The upgrader uses `gh auth token` when `GH_TOKEN` and `GITHUB_TOKEN` are unset.
The account needs Actions read access. The run must contain an unexpired
artifact for your OS and architecture. The Development workflow does not
upload these artifacts. The installer verifies the SHA-256 checksum
before replacing the installed binary. Choose a trusted build, since this
installs executable code from that run.

Use `agentenv upgrade` for the latest published release or
`agentenv upgrade --tag 2.2` for a specific release tag.

## Submit a change

1. Create a branch for the change.
2. Update the relevant OpenSpec capability or active change when behavior
   changes, and add focused tests.
3. Run the [local verification](#local-verification-before-pushing) stages.
4. Review `git diff` and commit with a concise Conventional Commit message.
5. Push the branch and open a pull request. Review the CI results for the
   committed revision and investigate any platform-specific failures.
