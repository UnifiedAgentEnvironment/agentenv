# Reconcile project plugins and relocate managed agent homes

## Why

Changing or removing a plugin declaration currently makes Apply request
manual deletion of the managed home and plugin state. This can discard
unrelated settings and registrations. The managed homes also live under
`.agents/`, which is used by Codex for repository configuration and skills.

## What changes

- Move project-scoped managed homes to `<config-dir>/.agenthome/codex/` and
  `<config-dir>/.agenthome/claude/`. Keep native repository configuration and
  standalone skill locations unchanged.
- Migrate existing AgentEnv-managed homes safely. Preserve native state and
  report conflicts before changing either location.
- Reconcile declared plugins on Apply by installing missing plugins,
  uninstalling removed managed plugins and handling changed constraints.
  Preserve installations not owned by AgentEnv.
- Coordinate plugin removal with Marketplace changes and make interrupted
  operations retryable. Report actual changes and conflicts in Apply, dry-run
  and Doctor.
- Update the framework contract, examples, documentation and tests during
  implementation.

## Compatibility

The public project manifest remains unchanged. Existing plugin state is
read during migration. The old `.agents/` tree can also contain native
repository files and is never removed as a whole. See [design](design.md)
for migration and ownership rules.
