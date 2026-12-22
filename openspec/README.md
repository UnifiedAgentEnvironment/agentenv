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

The archived [Linux target verification](changes/archive/2026-12-22-verify-targets-on-linux/proposal.md)
introduced cross-target checks. The archived [CI workflow reorganization](changes/archive/2026-12-22-reorganize-ci-workflows/proposal.md)
separates development verification, native builds and releases. Its
[verification tasks](changes/archive/2026-12-22-reorganize-ci-workflows/tasks.md)
link the successful GitHub Actions runs.

The archived [shared project instructions change](changes/archive/2026-12-22-share-project-instructions/proposal.md)
and its Project documentation settings are reflected in the capability specs.

The archived [managed home and plugin reconciliation change](changes/archive/2026-12-22-reconcile-plugins-and-relocate-agent-home/proposal.md)
records the Windows runtime verification review in its
[tasks](changes/archive/2026-12-22-reconcile-plugins-and-relocate-agent-home/tasks.md).

The archived [sparse checkout for Git skills](changes/archive/2026-12-22-add-sparse-skill-checkout/proposal.md)
is implemented in the [standalone skill contract](specs/standalone-skills/spec.md).
The change records its design and verification tasks.

The [Marketplace trust and profile selections change](changes/archive/2026-12-21-select-profile-hooks-and-command-rules/proposal.md)
is implemented. Its [verification tasks](changes/archive/2026-12-21-select-profile-hooks-and-command-rules/tasks.md)
record the structural OpenSpec check and the unavailable strict CLI validation.
