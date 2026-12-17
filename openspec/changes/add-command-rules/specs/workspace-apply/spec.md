## ADDED Requirements

### Requirement: Resolve command rules per agent

Apply SHALL combine project and applicable profile rules after checking optional-profile approvals. For each configured agent and normalized token prefix, it SHALL deduplicate rules and choose the most restrictive decision in the order `deny`, `ask`, `allow`. Source order SHALL not affect the result. Distinct prefixes SHALL remain distinct. An agent excluded by a rule or absent from the manifest SHALL receive no output for that rule.

#### Scenario: Conflicting decisions

- **WHEN** the project allows a prefix and a forced profile denies the same prefix for Codex
- **THEN** Codex receives the deny decision regardless of source order
- **AND** other agents receive their independently resolved decisions

#### Scenario: Skip an unapproved allow

- **WHEN** an optional profile proposes an unapproved allow and the project independently declares the same prefix
- **THEN** AgentEnv reports the skipped profile rule and resolves the project rule normally

### Requirement: Render managed native command rules

After applying native Marketplace and project settings, AgentEnv SHALL render resolved rules for configured agents into their managed homes. Claude Code SHALL receive `Bash(<tokens> *)` on macOS and Linux or `PowerShell(<tokens> *)` on Windows in `permissions.allow`, `permissions.ask`, or `permissions.deny`. Codex SHALL receive literal-token `prefix_rule` entries in `rules/agentenv-managed.rules` with decisions `allow`, `prompt`, or `forbidden` and optional justification. The Codex file SHALL start with a generated, do-not-edit notice. AgentEnv SHALL report an unsupported rendering and stop before writing affected output.

#### Scenario: Render both agents

- **WHEN** the project declares allow, ask, and deny prefixes for both agents
- **THEN** Claude Code receives the corresponding permission entries and Codex receives the corresponding prefix rules
- **AND** native command tokens and Codex justification are safely serialized

#### Scenario: Agent is not configured

- **WHEN** the manifest does not configure an agent
- **THEN** apply does not render or modify that agent's home

### Requirement: Reconcile owned command-rule output

AgentEnv SHALL track the Claude permission entries it adds in Git-excluded runtime state under `.agents/`. On subsequent applies it SHALL remove previously owned entries before merging current native defaults and adding current rules. It SHALL preserve native and manually added entries, avoid duplicates, and not claim ownership of pre-existing entries. AgentEnv SHALL completely rewrite its owned Codex rules file on each apply, including when no rules remain. It SHALL never modify `default.rules` and SHALL report a conflicting unowned file at the managed path.

#### Scenario: Remove a rule and preserve native settings

- **WHEN** a previously rendered rule is removed and a user has added unrelated permissions
- **THEN** apply removes the owned entry, preserves user and native entries, and leaves unrelated settings intact

#### Scenario: An entry already exists in native settings

- **WHEN** a rendered Claude permission is already present in native settings
- **THEN** AgentEnv does not duplicate or claim that entry and does not remove it when the portable rule is later deleted

#### Scenario: Protect Codex user rules

- **WHEN** apply changes or removes generated Codex rules
- **THEN** `default.rules` and other user rules files remain unchanged
- **AND** an unowned file at `agentenv-managed.rules` is reported without being overwritten

### Requirement: Preview command-rule changes without writing

Dry-run SHALL report planned command-rule additions, removals, skipped approvals, and unsupported renderings without changing native files or ownership state.

#### Scenario: Preview a changed rule

- **WHEN** a dry-run would remove a managed permission and add another
- **THEN** the preview reports both changes and leaves all files unchanged
