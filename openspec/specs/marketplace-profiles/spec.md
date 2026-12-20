# Marketplace conformance profiles

**Contract version:** 2.0.0

## Purpose

An explicitly opted-in Marketplace may publish conformance profiles containing technology conventions, agent settings, and hook-based policy checks. The normative Marketplace layout, `.agentenv/marketplace.yaml` catalog, and `profile.yaml` schema are defined by the [Framework Marketplace and profile contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/MARKETPLACES.md). This specification describes how this implementation resolves and applies that data. The project lead chooses optional profiles and hook selections in `agentenv config`; the private project records those choices for every developer.

## Requirements

### Requirement: Load an opted-in Marketplace catalog

AgentEnv SHALL load `.agentenv/marketplace.yaml` only when the Marketplace entry opts into profile catalog loading with `agentenv: true`. The catalog SHALL include `apiVersion: uae@v2`, a valid stable Marketplace `id`, and `profiles`; its optional `name` SHALL default to the ID when absent or empty. AgentEnv SHALL validate these fields, resolve catalog paths relative to `.agentenv/`, require each declared profile ID to match the referenced profile, and reject catalog files, profile files, or assets that escape the Marketplace root. Marketplace profile selections SHALL continue to use the project manifest's Marketplace source identity. It SHALL accept `local`, `github`, and `remote` Marketplace sources.

#### Scenario: An opted-in Marketplace has no AgentEnv catalog

- **WHEN** an available Marketplace source contains no `.agentenv/marketplace.yaml`
- **THEN** Marketplace fetch and apply SHALL continue, including native Marketplace registration when enabled
- **AND** apply SHALL skip that Marketplace's profile selections and preserve the saved selections
- **AND** doctor SHALL report `Marketplace does not contain AgentEnv configuration, skipped` without counting it as a failure

Plugin registration SHALL be enabled by default. A profile-only Marketplace MAY set `plugins: false`. A Marketplace entry SHALL enable at least one of plugin registration or profile loading. Organization-wide settings SHALL be provided through a Marketplace with `agentenv: true` and forced profiles, without a separate `organization` manifest field.

### Requirement: Merge agent default configuration

An opted-in Marketplace MAY provide `.agentenv/agents/codex/config.toml` and `.agentenv/agents/claude-code/settings.json`. During apply, AgentEnv SHALL merge each applicable file into the corresponding isolated local agent home. Marketplace values SHALL be added when missing and SHALL override matching local values; unrelated local values SHALL remain. JSON objects SHALL merge recursively. Marketplace files SHALL remain inside the Marketplace source. Later declared Marketplaces SHALL take precedence over earlier ones. The placeholders `<PROJECT CONFIG DIR>` and `<PROJECT REPOSITORY DIR>` SHALL resolve to the canonical project configuration and repository directories before merging. `--target` chooses the project repository directory.

AgentEnv SHALL apply optional project settings in `.agentenv/agents/codex/config.toml` and `.agentenv/agents/claude-code/settings.json` after Marketplace defaults, using the same placeholder expansion. Every apply SHALL load the existing native settings, overlay Marketplace and project values in order, and persist the merged result. JSON objects and TOML tables SHALL merge recursively. Scalars and arrays at matching keys SHALL be replaced, and keys absent from the source SHALL be preserved.

### Requirement: Resolve profile activation

A profile SHALL declare a matching `id`, a nonempty `name`, and `activation: forced|optional`. Forced profiles SHALL apply at the repository root without a private selection entry. Optional profiles MAY be chosen for the root or a declared `project.paths[].path`. Git hooks SHALL be selectable only at the root; a path selection MAY still use the same profile's snippet and AI hooks.

### Requirement: Persist the project lead's choices

Interactive config SHALL offer optional profiles at the repository-wide `global` scope and each configured project path, and SHALL allow hook selection where supported. It SHALL write `.agentenv/selections.yaml` in the private project, using `apiVersion: uae@v2`. The file SHALL record Marketplace source, profile ID, scope, and approved hook IDs. Apply SHALL read this file without asking for selections. A new optional hook SHALL remain inactive until config records its ID. Forced profile hooks SHALL be applied on apply. Selections made globally SHALL be inherited by project paths.

### Requirement: Compose instructions and assets

A profile MAY contain `AGENTS.md`, which AgentEnv SHALL append to the managed `AGENTS.md` at its selected scope. Profile `assets` SHALL be safe relative file paths and SHALL be copied into managed checkout storage. Hook commands SHALL receive `AGENTENV_PROFILE_ROOT` pointing to these files. Owned generated files SHALL be removed on apply after a profile or asset is deselected, provided no user changes have occurred.

### Requirement: Install AI and Git hooks

AgentEnv SHALL accept AI events `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`, `PostCompact`, `SubagentStart`, `SubagentStop`, `Stop`, and `Interrupt`. AgentEnv SHALL generate native Codex and Claude Code hook configuration for declared agents. Path hooks SHALL run only when the agent process working directory is within the selected path. AgentEnv SHALL accept Git events `pre-commit`, `prepare-commit-msg`, `commit-msg`, `post-commit`, `pre-push`, `post-checkout`, `post-merge`, and `pre-merge-commit`. It SHALL install a worktree-specific Git hook path without overwriting an unrelated existing hook configuration.

Policy hook commands SHALL run through AgentEnv's hook wrapper and return their exit status. A failing Git hook SHALL stop the corresponding Git operation. AI hook decisions SHALL follow the native agent's supported event and exit semantics. `doctor` SHALL check that managed hook files match the selected profiles; it SHALL NOT claim to have executed every policy check.

### Requirement: Bootstrap through apply

`agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR` SHALL initialize a new local workspace from a private project and a checkout, without offering optional profile choices. An interactive apply from an unregistered private project MAY browse for the target. Existing managed workspaces SHALL continue to support `agentenv apply` with no arguments.

### Requirement: Terminal selection

Interactive config SHALL offer menus for discrete project choices, Marketplace registration, project paths, and profile and hook selection. Checkout browsing during apply SHALL support arrow-key directory navigation. Workspace loading without a name SHALL offer an arrow-key selector. Explicit arguments and JSON output SHALL remain usable in noninteractive workflows.
