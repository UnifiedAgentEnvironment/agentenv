# Share project instructions across agents

## Why

Project instruction templates currently live in agent directories. Apply can
produce different instruction files for Codex and Claude Code, including a
Claude import. Maintain one project instruction source and generate one
`AGENTS.md` per scope for all enabled agents.

## What changes

- Move the project template to `.agentenv/agents/AGENTS.md`, with optional
  scoped templates under `.agentenv/agents/paths/<project-path>/AGENTS.md`.
  Keep native settings under each agent directory.
- Generate only `AGENTS.md` for project instructions, including when Claude Code
  is the only enabled agent. Stop generating `CLAUDE.md`.
- Introduce shared Marketplace profile instructions in `instructions.md` next
  to `profile.yaml`. Migrate existing agent-specific profile instructions
  explicitly, with review of differences and scope.
- Add a configurable Project documentation directory, defaulting to
  `docs/project`, enabled for new and existing projects without an explicit
  setting. Handle it like Arc42 and ADR for location and projection.
- Update the project editor, framework contract, examples, diagnostics and
  migration guidance.

## Compatibility

This changes the instruction file contract for V2. Existing files need an
explicit migration. Existing Claude Code versions and settings must support
reading `AGENTS.md` directly. No compatibility `CLAUDE.md` is generated.
See design.md for the selected behavior and migration safeguards.
