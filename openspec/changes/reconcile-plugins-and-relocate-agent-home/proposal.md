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
- Reconcile declared plugins on Apply by installing missing plugins,
  uninstalling removed managed plugins and handling changed constraints.
  Preserve installations not owned by AgentEnv.
- Coordinate plugin removal with Marketplace changes and make interrupted
  operations retryable. Report actual changes and conflicts in Apply, dry-run
  and Doctor.
- Update the framework contract, examples, documentation and tests during
  implementation.

## Compatibility

The public project manifest remains unchanged. This is a breaking change
for managed runtime homes. Existing `.agents/<agent>/` homes are left
untouched and are not read or migrated. Apply creates fresh registrations
under `.agenthome/`. Native repository files in `.agents/` remain in place.
