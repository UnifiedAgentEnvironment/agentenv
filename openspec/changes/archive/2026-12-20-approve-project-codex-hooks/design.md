# Design

## Project approval and parity

Use `.agentenv/selections.yaml` and the existing profile activation rules. Optional hooks are enabled by the project selection; forced profile hooks apply with the profile. Filter by configured agent, hook agent filter and scope. No separate native approval action is required after a hook is enabled in the project configuration.

Compute trust from the current rendered definition on apply. Changes to a selected Marketplace hook take effect and receive new native trust state on the next apply. Report changed output in the plan so teams can review source changes through their normal process. Use the same effective hook set and meaning for Claude and Codex wherever supported. Native formats and trust mechanisms remain agent-specific. See the [framework contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md#agent-hook-configuration).

## Native identity and location

Generate `.codex/hooks.json` first in the apply plan. Compute the native hash from the final rendered hook definition, including the wrapper command and matcher, using the supported Codex normalization and SHA-256 encoding. Derive each state key from Codex's source path, event label and group/handler indices. Use the actual target path and final ordering, including on Windows. Do not hash the YAML or whole JSON file as a substitute for the native hash.

Write `[hooks.state."<native-key>"]` with `enabled = true` and `trusted_hash = "sha256:…"` in the target root's `.codex/config.toml`. Merge TOML structurally, preserving unrelated settings, comments where possible, and unrelated hook state. Track the entries added by AgentEnv in local workspace state. Preserve pre-existing matching entries without claiming them. Report conflicting entries, including an explicit disable, or externally modified owned entries before writing. Retire only unchanged owned entries when a hook is removed or its key changes. Remove an AgentEnv-created empty file only when safe.

## Codex compatibility

The [Codex hook-state layer selection](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/config_rules.rs) accepts user and session state and ignores project state. The [hook discovery code](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/engine/discovery.rs) defines the normalized hash, and [the key format](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/lib.rs) includes the source and indices. Pin compatibility tests to the supported Codex version and check the native hook list against generated fixtures.

For affected versions, `agentenv start codex` SHALL pass session `-c` overrides only for entries independently recomputed from the private project selections and verified generated hooks. Do not derive trust from arbitrary entries in the target checkout. Keep native project trust checks intact and do not use a blanket hook-trust bypass. Direct Codex launches may still request approval on versions that ignore project state. Do not change the user's global Codex configuration.

## Apply and diagnostics

Plan hook JSON and TOML state together before writing. Validate existing file types, TOML and ownership, and use existing safe write and recovery mechanisms. Dry-run reports additions, removals and conflicts without writing. Doctor checks generated entries and their correspondence to the selected hooks without running them. Report unsupported mappings or settings that prevent enabled hooks from running.

## Verification

Use isolated fixtures for multiple events, matchers, group ordering, scoped hooks, agent filtering, path changes, Windows paths and changed definitions. Compare the resulting keys and hashes with native Codex discovery where available. Exercise the session overrides with an isolated Codex home and confirm that unrelated hooks remain untrusted. Keep native integration checks opt-in when Codex is unavailable.
