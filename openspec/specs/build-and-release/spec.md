# Builds and releases

**Contract version:** 2.0.0

## Purpose

Keep development validation inexpensive while producing verified release binaries for every supported platform.

## Requirements

### Requirement: Share and scale CI validation

A `develop` push SHALL run formatting on Linux, Clippy and tests on Linux and Windows, and a Linux x64 build. Pull requests targeting `main` and pushes to `main` SHALL validate on Linux, macOS, and Windows and build the full matrix. Shared steps SHALL use reusable CI.

#### Scenario: Produce full build artifacts

- **WHEN** CI builds the full matrix
- **THEN** Linux, macOS, and Windows build x64 and arm64 binaries with the embedded commit hash, a target-specific filename, and its SHA-256 sidecar

#### Scenario: Validate a development push

- **WHEN** a commit is pushed to `develop`
- **THEN** CI checks Linux and Windows and builds Linux x64 without running the full build matrix

### Requirement: Publish verified build artifacts

A tag push SHALL locate the successful `main` build for the same commit, waiting for an in-progress build when necessary. The release workflow SHALL reuse its artifacts, require all expected binaries and checksums, and publish the installers with them. It SHALL fail if the matching build or required assets are unavailable. A tag containing a hyphen SHALL be published as a prerelease.

#### Scenario: Tag a release

- **WHEN** a tag points to a commit with a successful full `main` build
- **THEN** the release publishes that build's assets and the release notes without rebuilding the binaries
