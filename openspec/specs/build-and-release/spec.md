# Builds and releases

**Contract version:** 2.0.0

## Purpose

Keep development validation inexpensive while producing verified release binaries for every supported platform.

## Requirements

### Requirement: Share and scale CI validation

The development workflow SHALL run on pushes to `develop` and on pull
requests. It SHALL validate Linux and Windows natively, then build the Rust
library and check all six supported Rust targets in parallel on Linux.
Formatting SHALL be checked on Linux. Each target job SHALL display its
system and architecture. Shared steps SHALL use local actions and scripts.

#### Scenario: Validate a development push

- **WHEN** a commit is pushed to `develop`
- **THEN** the development workflow runs validation and six parallel target checks without a native release build

#### Scenario: Validate a pull request

- **WHEN** a pull request is opened or updated
- **THEN** the development workflow runs validation and target checks

### Requirement: Build native binaries

The build workflow SHALL run on pushes to `main` and pull requests targeting
`main`. It SHALL build Linux, macOS and Windows x64 and arm64 binaries on
matching native runners, embed the commit hash, and upload target-specific
binaries and SHA-256 sidecars. Native validation SHALL run on Linux x64,
Windows x64 and macOS ARM64 for main pushes and on macOS ARM64 for pull
requests targeting main.

#### Scenario: Build a pull request

- **WHEN** a pull request targets `main`
- **THEN** the build workflow produces native artifacts for inspection

#### Scenario: Build main

- **WHEN** a commit is pushed to `main`
- **THEN** the build workflow produces the full native release matrix

### Requirement: Publish verified build artifacts

A tag push SHALL locate the latest matching `main` push build for the same
commit, waiting for an in-progress build when necessary. The release
workflow SHALL reuse its artifacts, verify all expected binaries against
their checksums, and publish the installers with them. It SHALL fail if the
matching build or required assets are unavailable. A tag containing a hyphen
SHALL be published as a prerelease.

#### Scenario: Tag a release

- **WHEN** a tag points to a commit with a successful full `main` build
- **THEN** the release publishes that build's assets and the release notes without rebuilding the binaries

### Requirement: Validate release versions

New release tags SHALL use `MAJOR.MINOR.PATCH` without a `v` prefix and match
the package version in `Cargo.toml`. A prerelease suffix MAY follow the
version. The workflow SHALL reject invalid or mismatched tags before locating
build artifacts. Existing published tags remain available to installers.

#### Scenario: Reject a mismatched release tag

- **WHEN** a tag differs from the package version or omits a numeric component
- **THEN** the workflow stops before locating build artifacts
