# Design

## Project instruction sources

Use the canonical uppercase filename `AGENTS.md` on all platforms. The private
root source is `.agentenv/agents/AGENTS.md`. Optional path sources live at
`.agentenv/agents/paths/<project-path>/AGENTS.md`. Read each source once per
scope, then compose one output from the template, selected shared profile
guidance, documentation references and the existing skill/plugin rules.
Preserve scope inheritance and ordering. The generated file belongs to the
checkout scope; it is independent of which enabled agent uses it.

Generate the file when there is a template or applicable generated guidance
and at least one supported agent is available. Preserve existing behavior for
documentation-only projects without agents. A Claude-only project must get
the same output as a Codex-only project for the same inputs. Do not copy
Codex templates as a fallback and do not generate or import `CLAUDE.md`.

Keep `config.toml` and `settings.json` in
`.agentenv/agents/<agent-id>/` and retain their existing merge precedence,
validation, hooks and command-rule reconciliation. Preserve handling of
supplemental Markdown and collision checks, except for the retired native
instruction filenames. Review which supplemental files remain useful in
examples and documentation.

## Claude Code compatibility

Anthropic documents direct AGENTS.md support from 2.1.277, with 2.1.281
needed in some environments. Claude normally reads CLAUDE.md or
CLAUDE.local.md in preference to AGENTS.md when present in the working
directory or an ancestor. The built-in reader can be disabled or configured
differently. See https://code.claude.com/docs/en/memory#agentsmd and
https://claude.com/changelog/claude-code-reads-agents-md.

Use only AGENTS.md, including for Claude-only setups. Document the version
and settings requirements. Detect and report a known incompatible local
version or a conflicting project instruction file where feasible. Treat
unknown managed settings as unknown, and provide verification guidance.
Never delete a project-owned or user-authored Claude file to force loading.
No automatic import-file fallback is planned.

## Marketplace profiles

Use optional `instructions.md` beside `profile.yaml` as the shared profile
source. Apply it once at the selected scope, using existing activation and
ordering rules. Keep agent filters for native settings, hooks and other
agent-specific capabilities. Shared text is visible to every agent receiving
that scope, including when a profile previously targeted only one agent.
Document this explicitly in the migration guide and require review of
agent filters and differing text before moving it.

Before apply, report legacy project and profile instruction sources whose
content would otherwise be lost. Require explicit migration of substantive
text before retiring those sources. An import-only Claude template can be
retired after checking ownership and the new shared source.

Do not silently concatenate, discard or reinterpret old
`agents/codex/AGENTS.md` and `agents/claude-code/CLAUDE.md` profile files.
Report their locations and migration instructions. A standalone import in
an old Claude file is not independent guidance. Keep native settings in the
profile agent directories. Apply the same explicit migration principle to
old project templates and scoped templates.

## Project documentation

Add a single `project` document source alongside `arc42` and `adr`. Public YAML
uses a `specification` list entry such as:

```yaml
- project: true
  path: docs/project
```

Internally use `project.documentation.project` with `enabled` and `path`.
An omitted Project entry defaults to enabled with `docs/project`, including
existing manifests. An explicit false remains false on round trip. Ensure
default handling also works when the whole documentation section is absent.
Use the specification root and existing Arc42/ADR directory preparation,
projection and exclusion rules. In Dual/Config this uses managed links into
the code checkout; Single and Dual/Code use the original directory. Extend
specification-location moves and recovery to include Project. Validate paths
and handle overlapping paths and collisions consistently with existing docs.

Add a reference to enabled Project documentation to the generated instructions
independently of Arc42 and ADR. Describe it as additional project context
without changing the existing ADR, Arc42 and specification precedence.

## Editor and lifecycle

Under Agents, add a General or Instructions entry for the shared root file.
Individual agents retain activation and native Settings. Keep the existing
multiline editor, preview, unsaved draft behavior and save/discard semantics.
Under Specification, add Project with enablement and an editable path using
the same directory browser and validation as Arc42 and ADR.

Use the existing ownership records for reconciliation. Retire only unchanged
managed CLAUDE.md outputs. Preserve modified, tracked and unowned files and
report conflicts. Dry run and Doctor must show the new plan and drift. Do
not write files during inspection. New and existing manifests receive the
Project default on read; saving records the effective choice.

## Migration and rollout

1. Publish the framework contract and examples with the AgentEnv change.
2. Review old project and profile instructions, including scoped files.
   Move shared content to the new locations. Resolve differing text manually.
   Remove obsolete import-only files after review.
3. Review any existing CLAUDE.md, CLAUDE.local.md or .claude/CLAUDE.md in the
   target and ancestors. Verify Claude's version and Project instructions
   setting before applying. Preserve files owned by the project.
4. Review the new default Project path and existing contents. Use dry run,
   apply, then Doctor. Check actual instruction loading in both harnesses.

## Implementation entry points

- `src/workspace/guidance.rs` currently loads separate agent templates and
  renders the Claude import. Replace that composition with a shared source
  per scope. Retain the existing managed-file ownership machinery.
- `src/profiles.rs` and the Marketplace editor load and edit native profile
  files. Introduce the shared profile source and report legacy instructions.
- `src/config/types.rs`, `parser.rs` and `directories.rs` own documentation
  defaults, public YAML conversion and path validation. Extend
  `workspace/mapping.rs` and `workspace/relocation.rs` for Project.
- `src/console/agent_settings.rs` owns the agent controls. Add the shared
  editor there or alongside it and update `config_screen.rs` for Project.
  Review `workspace/diagnostics.rs` and agent startup checks for drift.
- Update `framework/docs/PROJECT-CONFIGURATION.md`,
  `framework/docs/MARKETPLACES.md` and `framework/docs/SPECIFICATION.md`.
  Review `framework/README.md` for affected descriptions.
- Update `dummy-project-config` with the shared template, Project configuration,
  example documentation and README. Update `dummy-marketplace` with shared
  profile instructions and its README. Update `dummy-project-repo` examples
  and README to reflect the generated files and Project references. Review
  existing generated outputs using the ownership rules before replacing them.
- Update the AgentEnv demo and its documentation alongside the examples.
