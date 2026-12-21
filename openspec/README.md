# agentenv OpenSpec

**Contract version:** 2.0.0

`config.yaml` selects the `spec-driven` schema. The supported behavior is in `specs/<capability>/spec.md`.

## Capabilities

- [Project manifest](specs/project-manifest/spec.md)
- [Configuration TUI](specs/configuration-tui/spec.md)
- [Workspace apply](specs/workspace-apply/spec.md)
- [Agent start](specs/agent-start/spec.md)
- [Marketplaces and plugins](specs/marketplaces-and-plugins/spec.md)
- [Marketplace profiles](specs/marketplace-profiles/spec.md)
- [Standalone skills](specs/standalone-skills/spec.md)
- [Diagnostics and output](specs/diagnostics-and-output/spec.md)
- [Installation](specs/installation/spec.md)
- [Builds and releases](specs/build-and-release/spec.md)

## Try the CLI

Build with `cargo build --release --locked` and inspect `target/release/agentenv --help`. Run `agentenv config PROJECT_CONFIG_DIR` in an interactive terminal to create or edit the project configuration, then run `agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR`. From inside the checkout, run `agentenv start codex resume` or `agentenv start claude`.

The local example uses an isolated temporary home and no network marketplaces: `cargo build --locked && ./examples/demo/run-demo.sh`. It creates a private configuration and a Git checkout with two project paths, then prints their paths for inspection.

## Change state

The capability specifications in `specs/` describe the implemented contract. Archived changes record the designs and verification tasks for [portable command rules](changes/archive/2026-12-21-add-command-rules/proposal.md), the [Marketplace configuration editor](changes/archive/2026-12-20-add-marketplace-config-tui/proposal.md), [Codex hook approval](changes/archive/2026-12-20-approve-project-codex-hooks/proposal.md), [Claude Code hook configuration](changes/archive/2026-12-20-approve-project-claude-hooks/proposal.md), and [shared TUI components](changes/archive/2026-12-20-standardize-tui-components/proposal.md). Use the main specifications for current behavior when an earlier design differs. Remaining native platform checks are recorded in the [command-rule tasks](changes/archive/2026-12-21-add-command-rules/tasks.md).

The [Linux target verification change](changes/verify-targets-on-linux/proposal.md)
updates CI to compile the library and check all release targets on Linux.
Native release builds remain on the platform runners. The
[first GitHub Actions run](https://github.com/UnifiedAgentEnvironment/agentenv/actions/runs/50805600688)
succeeded.

The [CI workflow reorganization](changes/reorganize-ci-workflows/proposal.md)
separates development verification, native builds and releases.

The proposed [sparse checkout for Git skills](changes/add-sparse-skill-checkout/proposal.md)
is under consideration. Its design and tasks describe a possible implementation;
the current skill contract remains unchanged.

The [Marketplace trust and profile selections change](changes/archive/2026-12-21-select-profile-hooks-and-command-rules/proposal.md)
is implemented. Its [verification tasks](changes/archive/2026-12-21-select-profile-hooks-and-command-rules/tasks.md)
record the structural OpenSpec check and the unavailable strict CLI validation.
