# Verify supported targets on Linux

## Why

Pull requests currently occupy macOS runners for validation and builds even
when no release artifacts are needed. Rust can check target-specific code on
Linux without a macOS SDK or Windows linker.

## What changes

- Run the existing native Linux and Windows checks for development and pull
  requests. Compile the library and check all Rust targets on Linux for both
  architectures of Linux, macOS and Windows.
- Keep native validation and release builds on the full platform matrix for
  pushes to main. Release artifacts and publishing remain unchanged.
- Document the limits of target checking and how to reproduce it locally.

## Impact

Development and pull-request workflows no longer require macOS runners.
The library build generates target-specific machine code. The check covers
the CLI and test targets through type checking. Neither links an executable
or runs foreign tests.
