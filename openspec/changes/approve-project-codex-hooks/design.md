# Design

## Scope and approval

Use the existing project hook selection flow and private `.agentenv/selections.yaml`. Add an optional snapshot for each explicitly approved AI hook, keyed by Marketplace source, profile ID, scope and hook ID. Capture the effective definition, including event, matcher, command, Windows command and agent filter, in a stable representation. Compare snapshots independently of the local checkout path. Keep Git and Claude hook behavior unchanged.

Only a selected hook with a matching snapshot and an enabled Codex agent is eligible for generated Codex trust. A forced profile can install hooks under the existing rules, but automatic activation alone does not count as an explicit trust approval. Offer review of such hooks in the project configuration if approval is desired. Preserve existing selections without snapshots and show how to approve them again. An edited definition must be reviewed again even when its ID stays the same.

## Native identity and location

Generate the existing `.codex/hooks.json` first in the apply plan. Compute the native hash from the final rendered hook definition, including the wrapper command and matcher, using the supported Codex normalization and SHA-256 encoding. Derive each state key from Codex's source path, event label and group/handler indices. Use the actual target path and final ordering, including on Windows. Do not hash the YAML or the whole JSON file as a substitute for the native hash.

Write `[hooks.state."<native-key>"]` with `enabled = true` and `trusted_hash = "sha256:…"` in the target root's `.codex/config.toml`. Merge TOML structurally, preserving unrelated settings, comments where possible, and unrelated hook state. Track the entries added by AgentEnv in local workspace state. Preserve pre-existing matching entries without claiming them. Report conflicting entries, including an explicit disable, or externally modified owned entries before writing. Retire only unchanged owned entries when a hook is removed or its key changes. Remove an AgentEnv-created empty file only when safe.

## Codex compatibility

The [Codex hook-state layer selection](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/config_rules.rs) accepts user and session state and ignores project state. The [hook discovery code](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/engine/discovery.rs) defines the normalized hash, and [the key format](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/lib.rs) includes the source and indices. Pin compatibility tests to the supported Codex version and check the native hook list against generated fixtures.

For affected versions, `agentenv start codex` shall pass session `-c` overrides only for entries independently recomputed from the private approved snapshots and the verified generated hooks. Do not derive trust from arbitrary entries in the target checkout. Keep Codex's project trust checks intact and do not use a blanket hook-trust bypass. Direct Codex launches may still request approval on versions that ignore project state. Do not change the user's global Codex configuration.

## Apply and diagnostics

Plan hook JSON and TOML state together before any writes. Validate existing file types, TOML and ownership, and use the existing safe write and recovery mechanisms. Dry-run reports additions, removals, stale approvals and conflicts without writing. Doctor checks the generated entries and approval correspondence without running hooks. A changed definition remains untrusted until reviewed in config.

## Verification

Use isolated fixtures for multiple events, matchers, group ordering, scoped hooks, agent filtering, path changes, Windows paths and changed definitions. Compare the resulting keys and hashes with native Codex discovery where available. Exercise the session overrides with an isolated Codex home and confirm that unrelated hooks remain untrusted. Keep native integration checks opt-in when Codex is unavailable.
