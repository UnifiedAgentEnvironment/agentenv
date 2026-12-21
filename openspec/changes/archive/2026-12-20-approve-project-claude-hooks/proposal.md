# Configure enabled Claude Code hooks per project

## Why

The project configuration already selects Marketplace hooks. The managed Claude environment must start with all applicable enabled hooks configured, so the project's checks and defaults are available without a second per-hook approval.

## What Changes

- Render the effective project hook selection in Claude's native `hooks` format in `<targetdir>/.claude/settings.json` and the managed Claude home's `settings.json`.
- Merge generated entries with existing settings, track ownership and remove only unchanged entries that are no longer enabled.
- Retain the isolated Claude launch with `--setting-sources user`. Verify the managed settings before launch and report hooks that cannot run.
- Use the same project selection and scope resolution as Codex. Apply native differences only where required by the harness.

## Capabilities

- `configuration-tui` — show effective hook selections and agent filters.
- `marketplace-profiles` — resolve enabled hooks per agent and scope.
- `workspace-apply` — render and reconcile Claude settings.
- `agent-start` — verify the managed Claude environment.

## Impact

No additional per-hook approval is required after project configuration enables a hook. Claude has no documented Codex-style per-hook trust hash. Native workspace trust and managed policy still apply; interactive workspace trust may require user action. See the [Claude hook reference](https://code.claude.com/docs/en/hooks#workspace-trust). Git hooks remain separate. The framework documents cross-harness consistency and native limitations.
