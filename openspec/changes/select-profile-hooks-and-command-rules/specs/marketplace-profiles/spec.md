## MODIFIED Requirements

### Requirement: Resolve profile activation

A profile SHALL declare a matching `id`, a nonempty `name`, and an `optional` or `forced` activation mode. Forced profiles SHALL apply at root without a private profile activation entry. Optional profiles MAY be chosen globally or for a declared path. Profile activation SHALL NOT select hooks or command rules. Git hooks SHALL be available only at root.

#### Scenario: Enable a profile

- **WHEN** a forced profile is loaded or an optional profile is enabled
- **THEN** its instructions and assets apply according to the profile scope
- **AND** only explicitly selected hooks and command rules are eligible for activation

#### Scenario: Select a profile for a project path

- **WHEN** an optional profile is selected only at a configured path
- **THEN** its selected AI hooks and agent instructions apply at that scope
- **AND** Git hooks remain unavailable for selection there

### Requirement: Persist the project lead's choices

Project Config SHALL support global and path profile and hook selections. It SHALL persist the Marketplace source, profile ID, scope, selected hook IDs, and selected command-rule snapshots in `.agentenv/selections.yaml` using `uae@v2`. Forced profiles MAY have root entries for item selections without an activation entry in the project manifest. Apply SHALL use saved selections without prompting. Global selections SHALL be inherited by project paths. Missing selections or lists SHALL mean no items are selected.

#### Scenario: A new hook is added to a selected profile

- **WHEN** a Marketplace profile gains a hook
- **THEN** the new hook stays inactive until its ID is selected, including for a forced profile

#### Scenario: Revoke a selection

- **WHEN** the project lead deselects a hook or rule, or disables an optional profile at a scope
- **THEN** AgentEnv removes the corresponding item selections without changing unrelated selections

#### Scenario: Read an existing selection file

- **WHEN** an existing file contains optional hook IDs or root allow snapshots
- **THEN** AgentEnv preserves those matching selections
- **AND** it does not infer selections for previously automatic items

### Requirement: Install AI and Git hooks

AgentEnv SHALL generate native Codex and Claude Code hooks for explicitly selected profile hooks and eligible agents. Path-only AI hooks SHALL run only within their effective invocation or process scope. Git hooks SHALL use the worktree-specific hook path and preserve unrelated configuration. AgentEnv SHALL pass hook exit status to the native host and Doctor SHALL check installation and drift.

#### Scenario: Select an AI or Git event

- **WHEN** the user configures hooks for a Marketplace profile
- **THEN** AI events include `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`, `PostCompact`, `SubagentStart`, `SubagentStop`, `Stop`, and `Interrupt`
- **AND** Git events include `pre-commit`, `prepare-commit-msg`, `commit-msg`, `post-commit`, `pre-push`, `post-checkout`, `post-merge`, and `pre-merge-commit`
- **AND** Git uses the wrapper exit status to stop a failed operation, and AI hook decisions follow the native harness

#### Scenario: Apply hooks to a local checkout without Git

- **WHEN** the target is a supported local directory without Git
- **THEN** AgentEnv warns and defers Git hooks while applying eligible AI hooks and other configuration

#### Scenario: Apply the same selection to multiple harnesses

- **WHEN** a saved selection enables an AI hook from a forced or optional profile
- **THEN** AgentEnv resolves the equivalent event, matcher, command, scope and ordering for each eligible agent, subject to Marketplace and hook agent filters and native support
- **AND** the project editor shows the applicable agents and the enabled state without requiring a second per-agent selection
- **AND** an unsupported native event or matcher is reported before the selected hooks are installed

### Requirement: Load profile command rules

AgentEnv SHALL accept optional `commandRules` in Marketplace `profile.yaml` files using the same validation as project rules. It SHALL retain the rules and their source identity when resolving profiles. Only explicitly selected rules from forced or optional profiles SHALL contribute rules at project root. AgentEnv SHALL report selected rules promoted from path selections as INFO.

#### Scenario: Resolve profile scopes

- **WHEN** forced, root-selected optional, and path-selected optional profiles declare rules
- **THEN** only their selected matching rules contribute at project root
- **AND** AgentEnv reports the project-wide effect of selected path rules as INFO

#### Scenario: Reject invalid profile rules

- **WHEN** a selected profile declares an invalid command rule or an unknown rule field
- **THEN** AgentEnv reports the Marketplace, profile, and rule before rendering

## REMOVED Requirements

### Requirement: Record approval of optional profile allows

**Reason** Every profile rule decision and scope now uses explicit selection.

**Migration** Replace this requirement with the rule selection requirement below. Preserve matching existing root allow snapshots.

## ADDED Requirements

### Requirement: Record selection of profile command rules

AgentEnv SHALL store selected profile rules as snapshots in `.agentenv/selections.yaml`. A snapshot SHALL match the Marketplace source, profile, scope, normalized command tokens, decision, agents, and justification. A missing or changed snapshot SHALL exclude the rule for every decision. Project rules SHALL continue to apply without a profile selection.

#### Scenario: Select or revoke a rule

- **WHEN** the project lead selects or revokes a profile rule in Config
- **THEN** AgentEnv persists or removes the matching snapshot without changing unrelated selections
- **AND** apply uses that choice without prompting

#### Scenario: A selected rule changes

- **WHEN** the command, decision, agents, or justification changes in the Marketplace
- **THEN** the old snapshot does not select the new rule
- **AND** AgentEnv skips and reports it until the project lead selects it again

#### Scenario: Select a restriction

- **WHEN** a profile declares `ask` or `deny` without a matching selection
- **THEN** AgentEnv does not apply the rule and reports the missing selection
