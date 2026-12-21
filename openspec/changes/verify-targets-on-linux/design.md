# Linux target verification

## Approach

Use one Ubuntu job after native validation. Install the six Rust standard
libraries with rustup. For each release target, build the library with
`cargo build --lib --locked --target` and check the CLI and tests with
`cargo check --all-targets --locked --target`. A failed installation,
build or check fails the job. The compiler evaluates target-specific
configuration for each target.

## Native builds

Keep the existing release matrix and its native runners. Pushes to main
still produce the binaries and checksums consumed by the release workflow.
Native Windows Clippy and tests continue in development and pull requests.
Native macOS validation runs on main before the release builds.

## Limits

The library build generates machine code and packages it in an rlib.
Cargo check skips code generation for the CLI and tests. Neither command
links the final executable or establishes that a platform SDK, linker, or
runtime works. Build
scripts and procedural macros still run on the host. Native release builds
and tests remain necessary for platform integration.

## References

- [Cargo check](https://doc.rust-lang.org/cargo/commands/cargo-check.html)
- [Rust Apple target support](https://doc.rust-lang.org/rustc/platform-support/apple-darwin.html)
- [OSXCross](https://github.com/tpoechtrager/osxcross)

Full macOS executable cross-builds are possible with a suitable linker and
SDK. SDK acquisition and licensing require separate consideration. The
verification job avoids that dependency by building the Rust library and
checking the remaining targets.
