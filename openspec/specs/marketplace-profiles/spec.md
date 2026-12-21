# Marketplace conformance profiles

**Contract version:** 2.0.0

## Purpose

An explicitly opted-in Marketplace may publish conformance profiles containing technology conventions, agent settings, and hook-based policy checks. The normative Marketplace layout, `.agentenv/marketplace.yaml` catalog, and `profile.yaml` schema are defined by the [Framework Marketplace and profile contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/MARKETPLACES.md). This specification describes how this implementation resolves and applies that data. The project lead chooses optional profiles and hook selections in `agentenv config`; the private project records those choices for every developer.

## Requirements

### Requirement: Load an opted-in Marketplace catalog

`agentenv: true` SHALL enable profile loading from `.agentenv/marketplace.yaml` for `local`, `github`, and `remote` sources. AgentEnv SHALL validate the `uae@v2` catalog ID and its profile declarations. An absent or empty Marketplace display name SHALL default to its ID. Project selections SHALL use the configured Marketplace source identity.

#### Scenario: Resolve profile declarations

- **WHEN** the catalog declares a profile by ID alone or by `{id, path}`
- **THEN** the profile path resolves from `.agentenv/`, using `profiles/<id>/profile.yaml` for an ID alone, and its ID matches the declaration
- **AND** AgentEnv rejects catalog, profile, or asset paths that escape the Marketplace root

#### Scenario: An opted-in Marketplace has no AgentEnv catalog

- **WHEN** an available Marketplace source contains no `.agentenv/marketplace.yaml`
- **THEN** Marketplace fetch and apply SHALL continue, including native Marketplace registration when enabled
- **AND** apply SHALL skip that Marketplace's profile selections and preserve the saved selections
- **AND** doctor SHALL report `Marketplace does not contain AgentEnv configuration, skipped` without counting it as a failure

Plugin registration SHALL be enabled by default. A profile-only Marketplace MAY set `plugins: false`. A Marketplace entry SHALL enable at least one of plugin registration or profile loading. Organization-wide settings SHALL be provided through a Marketplace with `agentenv: true` and forced profiles, without a separate `organization` manifest field.

### Requirement: Merge agent default configuration

Forced and root-selected profiles SHALL contribute native settings from `agents/<agent-id>/` to the corresponding managed home in Marketplace declaration and profile catalog order. Project settings from `.agentenv/agents/<agent-id>/` SHALL apply last. Path-only profile native agent settings SHALL be reported and skipped. Command rules are handled separately.

#### Scenario: Overlay native settings files

- **WHEN** a profile or the project supplies `config.toml` for Codex or `settings.json` for Claude Code
- **THEN** project-directory placeholders are expanded, JSON objects and TOML tables merge recursively, and arrays and scalars at matching keys are replaced
- **AND** unrelated settings and management of owned entries are preserved
- **AND** Claude Code settings validate against the bundled strict settings schema, rejecting unknown top-level keys and invalid values

#### Scenario: Merge root profile settings

- **WHEN** multiple active root profiles and the project provide settings for an agent
- **THEN** AgentEnv merges the profiles in documented order and applies project settings last
- **AND** unrelated native settings remain intact

#### Scenario: Skip path-only native settings

- **WHEN** an optional profile is selected only for a project path and provides native settings
- **THEN** AgentEnv reports the skipped settings without applying them to the shared agent home

#### Scenario: Detect legacy Marketplace defaults

- **WHEN** a Marketplace contains legacy `.agentenv/agents/<agent-id>/` settings
- **THEN** AgentEnv reports that the files must be moved to the profiles that provide them

### Requirement: Resolve profile activation

A profile SHALL declare a matching `id`, a nonempty `name`, and an `optional` or `forced` activation mode. Forced profiles SHALL apply at the root without a private selection entry. Optional profiles MAY be chosen globally or for a declared path. Git hooks SHALL be available only at the root.

#### Scenario: Select a profile for a project path

- **WHEN** an optional profile is selected only at a configured path
- **THEN** its selected AI hooks and agent instructions apply at that scope and Git hooks remain unselected

### Requirement: Persist the project lead's choices

Project Config SHALL support global and path profile and hook selections. It SHALL persist the Marketplace source, profile ID, scope and approved IDs in `.agentenv/selections.yaml` using `uae@v2`. Apply SHALL use saved selections without prompting. Global selections SHALL be inherited by project paths.

#### Scenario: A new hook is added to a selected profile

- **WHEN** a Marketplace profile gains a hook
- **THEN** a forced profile’s new hook applies and an optional profile’s new hook stays inactive until its ID is selected

### Requirement: Compose instructions and assets

Profile instructions in `agents/codex/AGENTS.md` and `agents/claude-code/CLAUDE.md` SHALL contribute only to the matching agent at the selected scope. Profile `assets` SHALL be safe relative paths copied to managed checkout storage and exposed to hooks through `AGENTENV_PROFILE_ROOT`. Unmodified owned outputs SHALL be removed after deselection.

#### Scenario: Keep agent instructions separate

- **WHEN** a selected profile supplies different Codex and Claude Code instructions
- **THEN** each agent receives only its own profile instructions at the selected scope

#### Scenario: Migrate a shared snippet

- **WHEN** a profile contains a legacy `AGENTS.md` beside `profile.yaml`
- **THEN** AgentEnv reports that it must be moved into the appropriate `agents/<agent-id>/` directory

### Requirement: Install AI and Git hooks

AgentEnv SHALL generate native Codex and Claude Code hooks for selected agents. Path-only AI hooks SHALL run only within their effective invocation or process scope. Git hooks SHALL use the worktree-specific hook path and preserve unrelated configuration. AgentEnv SHALL pass hook exit status to the native host and Doctor SHALL check installation and drift.

#### Scenario: Select an AI or Git event

- **WHEN** the user configures hooks for a Marketplace profile
- **THEN** AI events include `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`, `PostCompact`, `SubagentStart`, `SubagentStop`, `Stop`, and `Interrupt`
- **AND** Git events include `pre-commit`, `prepare-commit-msg`, `commit-msg`, `post-commit`, `pre-push`, `post-checkout`, `post-merge`, and `pre-merge-commit`
- **AND** Git uses the wrapper exit status to stop a failed operation, and AI hook decisions follow the native harness

#### Scenario: Apply hooks to a local checkout without Git

- **WHEN** the target is a supported local directory without Git
- **THEN** AgentEnv warns and defers Git hooks while applying eligible AI hooks and other configuration

#### Scenario: Apply the same selection to multiple harnesses

- **WHEN** a forced profile or a saved optional profile selection enables an AI hook
- **THEN** AgentEnv resolves the equivalent event, matcher, command, scope and ordering for each eligible agent, subject to Marketplace and hook agent filters and native support
- **AND** the project editor shows the applicable agents and the enabled state without requiring a second per-agent selection
- **AND** an unsupported native event or matcher is reported before the selected hooks are installed

### Requirement: Bootstrap through apply

`agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR` SHALL initialize a new workspace from the saved private configuration without prompting for optional profile selections. An interactive apply without a target MAY offer a target browser if the layout needs one. A registered workspace SHALL support apply without arguments.

#### Scenario: Bootstrap a teammate’s workspace

- **WHEN** a teammate has the project configuration and supplies its code checkout
- **THEN** Apply registers the target and uses the committed selections for profiles and hooks

### Requirement: Terminal selection

Interactive Config SHALL offer discrete project settings and Marketplace, path, profile and hook selection. Target browsers SHALL support arrow-key navigation. Interactive workspace loading SHALL offer the workspace selector. Scripts MAY load an explicit destination using shell integration.

#### Scenario: Select a workspace using the keyboard

- **WHEN** a user opens workspace loading from an initialized interactive shell
- **THEN** they can browse the registered, loadable workspaces using arrow keys and choose one with Enter

### Requirement: Load profile command rules

AgentEnv SHALL accept optional `commandRules` in Marketplace `profile.yaml` files using the same validation as project rules. It SHALL retain the rules and their source identity when resolving profiles. Forced profiles and optional profiles selected at root or for a project path SHALL contribute rules at project root. AgentEnv SHALL report rules promoted from path selections as INFO. Path-selected rules SHALL apply without separate approval.

#### Scenario: Resolve profile scopes

- **WHEN** a forced profile, a root-selected optional profile, and a path-only optional profile declare rules
- **THEN** all three profiles contribute eligible rules at project root
- **AND** AgentEnv reports the path-selected rules as activated at root

#### Scenario: Reject invalid profile rules

- **WHEN** a selected profile declares an invalid command rule or an unknown rule field
- **THEN** AgentEnv reports the Marketplace, profile, and rule before rendering

### Requirement: Record approval of optional profile allows

AgentEnv SHALL store root-selected optional profile `allow` approvals as snapshots in `.agentenv/selections.yaml`. A snapshot SHALL match the source, profile, scope, normalized command tokens, `allow` decision, agents, and justification. A missing or changed snapshot SHALL exclude the optional allow. Project and forced-profile rules, and optional `ask` and `deny` rules, require no approval.

#### Scenario: Existing selections remain valid

- **WHEN** a selection file has hooks but no `commandRules` field
- **THEN** AgentEnv treats it as having no command-rule approvals and preserves its hooks

#### Scenario: Approve or revoke a rule

- **WHEN** the project lead explicitly approves or revokes an optional profile's root `allow` rule in config
- **THEN** AgentEnv persists or removes the matching snapshot without changing unrelated selections
- **AND** apply uses that recorded choice without prompting

#### Scenario: A rule changes after approval

- **WHEN** an approved rule's command, agents, or justification changes in the Marketplace while its decision remains `allow`
- **THEN** the old snapshot does not approve the new rule
- **AND** AgentEnv skips and reports an unapproved `allow` rule until it is approved again

#### Scenario: Change the decision

- **WHEN** a previously approved `allow` becomes `ask` or `deny`
- **THEN** AgentEnv applies the restriction without approval and the previous `allow` snapshot does not match the changed rule

#### Scenario: Restrict without approval

- **WHEN** a root-selected optional profile contains `allow`, `ask`, and `deny` rules without approvals
- **THEN** AgentEnv skips and reports the `allow` rule and applies the `ask` and `deny` rules
