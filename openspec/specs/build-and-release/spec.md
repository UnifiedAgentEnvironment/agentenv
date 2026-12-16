# Builds and releases

**Contract version:** 1.0.0

## Purpose

Keep development validation inexpensive while producing verified release binaries for every supported platform.

## Requirements

### Requirement: Share and scale CI validation

The `develop` push workflow SHALL run formatting, Clippy, and tests and build Linux x64. Pull requests targeting `main` SHALL validate on Linux, macOS, and Windows and build the full target matrix. Pushes to `main` SHALL run the full validation and release build matrix. Shared steps SHALL use the reusable CI workflow.

The full build matrix SHALL cover x64 and arm64 for macOS, Linux, and Windows. Release builds SHALL embed the source commit hash and produce a target-named binary and SHA-256 sidecar for each target.

#### Scenario: Validate a development push

- **WHEN** a commit is pushed to `develop`
- **THEN** CI runs the checks and builds Linux x64 without running the full platform matrix

### Requirement: Publish verified build artifacts

A tag push SHALL locate the successful `main` build for the same commit, waiting for an in-progress build when necessary. The release workflow SHALL reuse its artifacts, require all expected binaries and checksums, and publish the installers with them. It SHALL fail if the matching build or required assets are unavailable. A tag containing a hyphen SHALL be published as a prerelease.

#### Scenario: Tag a release

- **WHEN** a tag points to a commit with a successful full `main` build
- **THEN** the release publishes that build's assets and the release notes without rebuilding the binaries
