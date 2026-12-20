# Design

## Project selection and parity

Use the existing project selection as approval. Resolve forced profiles and explicitly selected optional hooks, respecting the configured agents, hook filters and path scope. Do not require a separate Claude approval or a new selection schema. A change to the selected source definition takes effect on the next apply; report changed generated definitions in the plan. Review Marketplace source changes under the team's normal source-control process.

Use the same effective hook set and meaning for Claude and Codex wherever both support it. Preserve event, matcher, command, Windows alternative, scope and ordering. Report unsupported mappings rather than silently dropping a hook. See the framework's [agent hook contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md#agent-hook-configuration).

## Claude settings

Reuse the existing scoped `agentenv _profile-hook` wrapper. Render native event groups, matchers and command handlers into the target's `.claude/settings.json` and the managed home's `.agents/claude/settings.json` under the configuration directory. The managed home is the source used by `agentenv start claude` with `--setting-sources user`. Do not load arbitrary project settings at launch or add a second copy of the hooks through a session override.

Merge the generated hook entries after native defaults and project settings. Preserve unrelated settings and pre-existing hooks. Track entries added by AgentEnv in local state, remove only unchanged owned entries and report externally modified or conflicting entries before writing. Avoid claiming equivalent pre-existing entries. Repeated apply and start must not duplicate hooks.

## Native trust and readiness

Claude uses the `hooks` section for definitions and native workspace trust for execution. It does not document a per-hook approval hash. Do not write invented trust fields, modify Claude's trust database, or bypass workspace trust. Interactive trust may still be requested; headless sessions have different trust behavior. Detect disabling settings or unsupported hooks where possible and report the blocking condition before a managed start. Do not claim a hook ran merely because it was configured.

## Verification

Plan both outputs before writing. Integrate ownership checks with apply, dry-run, doctor and recovery. Test agent filters, forced and optional profiles, multiple events, matchers, scoped hooks, Windows commands, selection changes, disabled agents, malformed JSON, external edits and idempotency. Test the managed launch with a fake Claude executable and native validation where available.
