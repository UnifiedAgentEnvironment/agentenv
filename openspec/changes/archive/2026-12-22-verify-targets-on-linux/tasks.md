# Implementation tasks

- [x] Add Linux library builds and checks for the six supported Rust targets.
- [x] Limit native macOS validation and full builds to main pushes.
- [x] Preserve release artifact names, checksums and publishing.
- [x] Document local verification and its limitations.
- [x] Confirm Linux target verification in GitHub Actions.

The [development run](https://github.com/UnifiedAgentEnvironment/agentenv/actions/runs/50921458991)
passed all six target checks after the workflow reorganization. The current
build specification includes the later workflow changes.
