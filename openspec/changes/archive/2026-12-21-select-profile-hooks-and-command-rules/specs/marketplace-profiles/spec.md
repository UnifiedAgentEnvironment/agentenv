## MODIFIED Requirements

### Requirement: Load an opted-in Marketplace catalog

`agentenv: true` SHALL enable catalog discovery from `.agentenv/marketplace.yaml` for `local`, `github`, and `remote` sources. AgentEnv SHALL validate the `uae@v2` catalog ID and its profile declarations. An absent or empty Marketplace display name SHALL default to its ID. Project selections SHALL use the configured Marketplace source identity. The separate `trusted` flag SHALL control automatic activation and selection defaults, and SHALL NOT enable discovery by itself. Plugin registration SHALL remain enabled by default. A Marketplace entry SHALL enable at least one of plugin registration or AgentEnv profiles.

#### Scenario: Resolve profile declarations

- **WHEN** an opted-in catalog declares a profile by ID alone or by `{id, path}`
- **THEN** the profile path resolves from `.agentenv/`, using `profiles/<id>/profile.yaml` for an ID alone, and its ID matches the declaration
- **AND** AgentEnv rejects catalog, profile, or asset paths that escape the Marketplace root

#### Scenario: An opted-in Marketplace has no AgentEnv catalog

- **WHEN** an available Marketplace source contains no `.agentenv/marketplace.yaml`
- **THEN** Marketplace fetch and apply SHALL continue, including native Marketplace registration when enabled
- **AND** Apply SHALL skip that Marketplace's profile selections and preserve the saved selections
- **AND** Doctor SHALL report the missing AgentEnv configuration without counting it as a failure

### Requirement: Merge agent default configuration

Active root profiles SHALL contribute native settings from `agents/<agent-id>/` to the corresponding managed home in Marketplace declaration and profile catalog order. Root activation SHALL follow the Marketplace trust and explicit profile selection rules. Project settings from `.agentenv/agents/<agent-id>/` SHALL apply last. Path-only profile native agent settings SHALL be reported and skipped. Command rules are handled separately.

#### Scenario: Overlay native settings files

- **WHEN** an active root profile or the project supplies `config.toml` for Codex or `settings.json` for Claude Code
- **THEN** project-directory placeholders are expanded, JSON objects and TOML tables merge recursively, and arrays and scalars at matching keys are replaced
- **AND** unrelated settings and management of owned entries are preserved

#### Scenario: Merge root profile settings

- **WHEN** multiple active root profiles and the project provide settings for an agent
- **THEN** AgentEnv merges the profiles in documented order and applies project settings last
- **AND** project settings use the existing recursive merge behavior

#### Scenario: Skip an unselected untrusted forced profile

- **WHEN** an untrusted Marketplace declares a forced profile that the project has not selected
- **THEN** its native settings and instructions are not applied

#### Scenario: Skip path-only native settings

- **WHEN** a profile is selected only for a project path and provides native settings
- **THEN** AgentEnv reports the skipped settings without applying them to the shared agent home

#### Scenario: Detect legacy Marketplace defaults

- **WHEN** a Marketplace contains legacy `.agentenv/agents/<agent-id>/` settings
- **THEN** AgentEnv reports that the files must be moved to the profiles that provide them

### Requirement: Resolve profile activation

A profile SHALL declare a matching `id`, a nonempty `name`, and an `optional` or `forced` activation mode. A forced profile from an AgentEnv-enabled, trusted Marketplace SHALL apply at root without a private activation entry. A forced profile from an untrusted Marketplace SHALL require an explicit project selection and SHALL be presented as optional. Optional profiles SHALL always require a project selection. Git hooks SHALL be available only at root.

#### Scenario: Resolve a trusted forced profile

- **WHEN** an AgentEnv-enabled Marketplace has `trusted: true` and declares a forced profile
- **THEN** the profile applies at root
- **AND** Config supplies trusted item defaults for its hooks and command rules

#### Scenario: Resolve an untrusted forced profile

- **WHEN** an AgentEnv-enabled Marketplace is untrusted and declares a forced profile
- **THEN** the profile is discoverable in Config and remains inactive until explicitly selected
- **AND** selecting the profile leaves its hooks and command rules unselected by default

#### Scenario: Select a profile for a project path

- **WHEN** a project explicitly selects an optional or untrusted forced profile for a configured path
- **THEN** its selected AI hooks and agent instructions apply at that scope
- **AND** Git hooks remain unavailable for selection there

### Requirement: Persist the project lead's choices

Project Config SHALL support global and path profile and item selections. It SHALL persist the Marketplace source, profile ID, scope, selected hook IDs, and selected command-rule snapshots in `.agentenv/selections.yaml` using `uae@v2`. It SHALL distinguish explicit choices, including deselections, from trust-generated defaults. Apply SHALL use saved selections without prompting. Global selections SHALL be inherited by project paths. Missing selections or lists SHALL mean no items are selected.

#### Scenario: Set defaults in Config

- **WHEN** Config opens or refreshes an enabled profile
- **THEN** eligible hooks and rules default to selected only when the Marketplace is trusted
- **AND** previously explicit choices remain unchanged

#### Scenario: Remove trust

- **WHEN** a Marketplace becomes untrusted after Config generated selections from trust
- **THEN** those automatic selections cease to be eligible
- **AND** explicit selections for the same source remain available for an explicitly active profile

#### Scenario: A new hook is added to a selected profile

- **WHEN** a Marketplace profile gains a hook
- **THEN** Config offers the current trust default for the new hook
- **AND** Apply does not enable it until the resulting selection is saved

#### Scenario: Revoke a selection

- **WHEN** the project lead deselects a hook or rule, or disables an explicitly selected profile at a scope
- **THEN** AgentEnv removes the corresponding active selections without changing unrelated choices
- **AND** reopening Config does not automatically reselect an explicitly deselected item

#### Scenario: Read an existing selection file

- **WHEN** an existing file contains recorded hook IDs or rule snapshots without origin metadata
- **THEN** AgentEnv preserves those choices as explicit selections for the same source and scope
- **AND** it does not infer Marketplace trust or approval for implicit forced items

### Requirement: Install AI and Git hooks

AgentEnv SHALL generate native Codex and Claude Code hooks only for eligible saved profile selections. Path-only AI hooks SHALL run only within their effective invocation or process scope. Git hooks SHALL use the worktree-specific hook path and preserve unrelated configuration. AgentEnv SHALL pass hook exit status to the native host and Doctor SHALL check installation and drift.

#### Scenario: Select an AI or Git event

- **WHEN** the project lead configures hooks for an enabled Marketplace profile
- **THEN** AI events include `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`, `PostCompact`, `SubagentStart`, `SubagentStop`, `Stop`, and `Interrupt`
- **AND** Git events include `pre-commit`, `prepare-commit-msg`, `commit-msg`, `post-commit`, `pre-push`, `post-checkout`, `post-merge`, and `pre-merge-commit`
- **AND** Git uses the wrapper exit status to stop a failed operation, and AI hook decisions follow the native harness

#### Scenario: Apply hooks to a local checkout without Git

- **WHEN** the target is a supported local directory without Git
- **THEN** AgentEnv warns and defers Git hooks while applying eligible AI hooks and other configuration

#### Scenario: Apply the same selection to multiple harnesses

- **WHEN** a saved selection enables an AI hook from a trusted or untrusted Marketplace profile
- **THEN** AgentEnv resolves the equivalent event, matcher, command, scope and ordering for each eligible agent, subject to Marketplace and hook agent filters and native support
- **AND** the project editor shows the applicable agents and enabled state without requiring a second per-agent selection
- **AND** an unsupported native event or matcher is reported before the selected hooks are installed

### Requirement: Load profile command rules

AgentEnv SHALL accept optional `commandRules` in Marketplace `profile.yaml` files using the same validation as project rules. It SHALL retain the rules and source identity when resolving profiles. Only eligible saved rule selections from trusted or untrusted profiles SHALL contribute rules at project root. AgentEnv SHALL report selected rules promoted from path selections as INFO.

#### Scenario: Resolve profile scopes

- **WHEN** trusted forced, root-selected optional, and path-selected profiles declare rules
- **THEN** only their selected matching rules contribute at project root
- **AND** AgentEnv reports the project-wide effect of selected path rules as INFO

#### Scenario: Reject invalid profile rules

- **WHEN** a selected profile declares an invalid command rule or an unknown rule field
- **THEN** AgentEnv reports the Marketplace, profile, and rule before rendering

## REMOVED Requirements

### Requirement: Record approval of optional profile allows

**Reason** Every profile rule decision and scope now uses a saved selection, with a default derived from Marketplace trust in Config.

**Migration** Preserve matching existing explicit approvals as explicit choices. Never infer trust from them or from a forced profile.

## ADDED Requirements

### Requirement: Record selection of profile command rules

AgentEnv SHALL store selected profile rules as snapshots in `.agentenv/selections.yaml`. A snapshot SHALL match the Marketplace source, profile, scope, normalized command tokens, decision, agents, and justification. A missing or changed snapshot SHALL exclude the rule until Config saves a new selection. Project rules SHALL continue to apply without a profile selection.

#### Scenario: Select or revoke a rule

- **WHEN** the project lead selects or revokes a profile rule in Config
- **THEN** AgentEnv persists the matching choice without changing unrelated selections
- **AND** Apply uses that choice without prompting

#### Scenario: A rule changes after selection

- **WHEN** the command, decision, agents, or justification changes in the Marketplace
- **THEN** the old snapshot does not select the new rule
- **AND** AgentEnv skips and reports it until Config saves a matching selection

#### Scenario: Select a restriction from an untrusted source

- **WHEN** an untrusted profile declares `allow`, `ask`, or `deny` rules
- **THEN** all decisions remain unselected by default
- **AND** the project lead can explicitly select each rule in Config

#### Scenario: Trust a source with new rules

- **WHEN** Config displays an enabled profile from a trusted Marketplace
- **THEN** new eligible rules default to selected for every decision
- **AND** explicit deselections are preserved and the defaults take effect only after saving
