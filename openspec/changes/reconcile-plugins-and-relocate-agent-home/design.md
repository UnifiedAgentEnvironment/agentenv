# Design

## Locations and ownership

Resolve each managed home from the canonical configuration root and native
agent name. All code checkout paths in the project share that home. Use
`.agenthome/.runtime.lock` for operations that change managed runtime state.
Keep `.agents/skills`, repository Marketplace metadata and other native
project files at their existing locations. Do not write plugin selections
into repository-level native configuration.

Git-local exclusions cover the managed `.agenthome/` directory in the
configuration checkout. Reconcile only old exclusion entries with recorded
AgentEnv ownership. Older releases may have added a broad `.agents/`
exclusion without recording ownership. Preserve such entries and report them
for review. Preserve user exclusions and separate exclusions for generated
skills. If a legacy home remains, protect it with a narrow exclusion while it
needs to be retained. Detect tracked content or unsafe paths before migration.

## Existing homes

Apply performs migration before native registration. Recognize a legacy home
only through AgentEnv ownership state, and validate paths without following
unexpected links. Acquire the new project lock and the legacy lock when
present before moving state. Preserve the complete managed home, including
settings, credentials, native registrations and plugin state, with their
permissions. Never move an unowned directory or merge two occupied homes.

Use a recoverable move with a recorded phase. Native state may contain
absolute paths. Verify registrations at the new location and repair paths
through supported native operations where possible. If verification or a
move fails, preserve the original data and leave an actionable recovery
state. Do not start an agent from an unresolved migration. Start and Doctor
report a pending migration. Dry-run previews it without moving files.

## Plugin reconciliation

Build a desired set per native agent from applicable project declarations,
keyed by the full `plugin@marketplace` selector. Read the recorded managed
state and the native installed list in the isolated home. Compare sets
independently of declaration order. The existing `plugins.json` format
remains readable. Record selector, requested constraint, observed version
and ownership as needed for reliable reconciliation.

Remove obsolete owned installations using the native CLI in the same home.
Codex documents `codex plugin remove` and Claude documents
`claude plugin uninstall --scope user`. Preserve Claude plugin data with
`--keep-data` when supported. Do not request dependency pruning or delete
cache directories manually. Probe or report unsupported CLI options and
never fall back to deleting the home. Native user-scope registrations for
Claude are isolated by `CLAUDE_CONFIG_DIR`.

Install missing desired plugins through the native CLI. A removed native
installation with a matching managed record can be reinstalled. A changed
constraint that the installed version still satisfies only updates the
record. For an incompatible version, use a supported native update or a
controlled uninstall and reinstall with data preserved where supported.
Native installers may not select versions. Verify the resulting version,
record any actual installation even when the constraint is unsatisfied, and
report the mismatch. Never claim successful convergence in that case.

An unrecorded native plugin is preserved. If a desired selector is already
installed without reliable ownership evidence, report the conflict rather
than claiming or removing it. Likewise, an externally changed managed
installation with uncertain identity or version requires review before
destructive operations. Entries from another scope or home are not owned.

Persist progress atomically after each verified operation. Record enough
intent before native mutations to recover a crash between a CLI operation
and the state write. On retry inspect native state and finish or report an
ambiguous outcome. Remove a stale record when the native installation is
already absent. Do not discard records for failed removals.

## Marketplace ordering

Plan removals against the existing native registrations before retiring or
replacing a Marketplace. Reconcile desired Marketplace sources before new
plugin installs. Retire only AgentEnv-owned Marketplace registrations when
safe, and account for native Marketplace removal that may also uninstall
plugins. Preserve unrelated installations and report a conflict if retirement
would remove them. Source and revision changes must not silently reuse the
wrong catalog. This is the minimum Marketplace reconciliation needed to
support removing a plugin and its source together.

When a source or revision changes, revalidate the provenance of each
affected managed plugin even if its selector is unchanged. Replace the
installation when it belongs to the old source and the new source is ready.
Preserve unowned registrations and report conflicts before retiring a source.
Preflight available sources and native capabilities before removing a
working installation where possible.

Disabling an agent makes its desired managed plugin set empty. Reconcile
its existing owned state without deleting the home or changing other
settings. If the required native CLI is unavailable, report pending cleanup
and fail Apply rather than reporting success. An enabled agent without a CLI
and without pending cleanup retains the existing skip behavior.

## References

- [Codex CLI reference](https://learn.chatgpt.com/docs/cli/reference)
- [Claude plugin commands](https://code.claude.com/docs/en/plugins/cli-reference)
