# Implementation tasks

## 1. Contracts and migration
- [x] Update the framework project configuration, Marketplace contract and
  examples for shared templates, shared profile text and Project.
- [x] Document migration of differing root/scoped instructions and legacy
  profile files, Claude version/settings requirements, and ownership rules.
- [x] Update OpenSpec capability specifications when implementing the change.

## 2. Instruction composition and profiles
- [x] Read shared root and scoped templates once and compose one AGENTS.md
  per scope, retaining documentation and skill/plugin guidance.
- [x] Load shared profile instructions once per scope; diagnose legacy files
  with actionable migration guidance. Preserve settings, hooks and filters.
- [x] Stop generating CLAUDE.md; reconcile unchanged owned legacy outputs
  safely and preserve user-owned or modified files.
- [x] Update Doctor, dry run and startup checks for the new outputs and
  report known Claude compatibility or instruction-file conflicts.

## 3. Project documentation
- [x] Extend the manifest model, public normalization, serialization and
  validation with Project and its enabled-by-default behavior.
- [x] Extend directory preparation, links, Git exclusions, relocation and
  recovery to include Project at the resolved specification root.
- [x] Generate the Project reference independently of Arc42 and ADR.

## 4. Configuration UI
- [x] Update the Marketplace profile editor for shared instructions and
  legacy-file diagnostics while preserving native settings controls.
- [x] Add the shared Instructions entry under Agents and remove individual
  instruction controls. Preserve agent settings and activation.
- [x] Add Project enablement and path under Specification, including the
  directory browser, default and save/discard behavior.

## 5. Examples and verification
- [x] Update framework descriptions and README, including the project
  configuration, Marketplace and specification contracts.
- [x] Update `dummy-project-config`, `dummy-marketplace` and
  `dummy-project-repo` descriptions, templates, profiles and generated examples
  as applicable. Preserve unrelated native settings.
- [x] Update AgentEnv README, release/migration notes and demo.
- [x] Test Codex-only, Claude-only, both and unavailable agents; root and
  scoped templates; identical output across agent selections; no CLAUDE.md
  creation; profile ordering and legacy diagnostics.
- [x] Test Project defaults for old and new manifests, disabled/configured paths,
  all layouts, safe paths, overlaps, links, relocation and exclusions.
- [x] Test ownership, modified and tracked legacy files, dry run, repeated
  apply, Doctor drift, editor round trips and native settings regressions.
- [x] Run formatting, Clippy and the complete locked test suite.

Run from the AgentEnv repository root.

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```
