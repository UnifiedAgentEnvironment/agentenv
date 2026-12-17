# Add portable command rules

## Why

Teams need to share shell-command permission conventions across Claude Code and Codex. The framework now defines `commandRules` for projects and Marketplace profiles. Native settings alone cannot safely combine profile rules or remove previously generated entries.

## What changes

- Parse, validate, and preserve root project and profile command rules in `uae@v2`.
- Resolve rules from forced and root-selected profiles, with the most restrictive decision winning. Skip path-only rules and require recorded approval for optional-profile `allow` rules.
- Extend private selections and interactive configuration to record and revoke per-rule approvals.
- Render the resolved rules into managed Claude Code permissions and a dedicated Codex rules file on apply, with safe reconciliation of owned output.
- Report skipped or unsupported rules and preview changes without writing during dry-run.

## Capabilities

- `project-manifest` — parse, validate, and serialize project rules.
- `marketplace-profiles` — load profile rules, resolve activation and persist approvals.
- `workspace-apply` — render and reconcile native rules, including removal and preview.

## Impact

The contract remains `uae@v2` with an optional field. Older consumers may reject or ignore new fields, so project teams must upgrade AgentEnv before applying manifests with rules. Changes affect manifest and profile parsing, selection editing, apply, native home reconciliation, and tests. Existing native settings remain supported.

Command rules are agent conventions and do not provide a security boundary. Codex rules govern requests outside its sandbox and native matching differs between agents.
