# Workflow organization

## Entry points

`verify.yml` validates development pushes and pull requests. Its Linux
runner handles Unix/Mac validation, with target-specific macOS checks on
Linux. Windows validation runs on Windows. The six target jobs run in
parallel after validation.

`build.yml` runs native release builds for main pushes and pull requests
targeting main. It validates the native platforms on main and validates
macOS ARM64 on main pull requests. The build script checks the Rust host
against the requested target before compiling.

`release.yml` resolves the tagged commit and selects the latest matching
push build on main. It waits for an in-progress build and fails on an
unsuccessful build or when no matching build appears. It verifies the
checksums before publishing the artifacts and installers.

## Shared steps

The callable `validate.yml` groups the native validation jobs under the
Validate job in the development workflow. GitHub requires reusable workflows
to live directly in the workflows directory. Local composite actions contain
the validation, target verification and build steps. Shell scripts prepare artifacts, locate builds and publish
releases. The release lookup excludes pull-request builds.

## References

[GitHub reusable workflow locations](https://docs.github.com/en/actions/how-tos/reuse-automations/reuse-workflows)
