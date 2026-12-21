## MODIFIED Requirements

### Requirement: Reconcile owned command-rule output

AgentEnv SHALL track the Claude permissions it adds in Git-excluded runtime
state under `.agenthome/`. Apply SHALL remove previously owned entries
before adding current rules, preserving unrelated and pre-existing entries.
It SHALL rewrite only its owned Codex rules file and report an unowned file
at that path. `default.rules` SHALL stay untouched.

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

### Requirement: Reconcile native configuration for enabled AI hooks

Apply SHALL render enabled Codex hooks into the target's `.codex/hooks.json`
and their matching trust state into `.codex/config.toml`. It SHALL merge
enabled Claude Code hooks into the target's `.claude/settings.json` and the
configuration checkout's managed `.agenthome/claude/settings.json`. Claude
Code uses native hook entries without a per-hook trust field. Both outputs
SHALL reflect the same project selection wherever the native harnesses support it.

#### Scenario: Enable, change, or disable a hook

- **WHEN** a supported selected hook is changed or deselected
- **THEN** Apply replaces or removes only managed entries and preserves unrelated native configuration
- **AND** applying the same selection repeatedly produces no duplicates

#### Scenario: Detect incompatible or changed native settings

- **WHEN** affected settings are malformed, contain conflicting edits to managed entries, or have a detected option that disables the selected hooks
- **THEN** AgentEnv reports the affected agent and configuration
- **AND** dry-run previews the consequences without writing native files
- **AND** Doctor checks generated hook and approval output against the active selection

## ADDED Requirements

### Requirement: Preview managed plugin reconciliation

Apply dry-run SHALL report planned plugin installations, removals, updates,
repairs, home migrations and blocking conflicts per agent without changing
native state, ownership records, paths or Git exclusions.

#### Scenario: Preview a changed selection

- **WHEN** a managed plugin is removed and another is added
- **THEN** dry-run reports both operations for each affected agent
- **AND** no native command that changes state is executed
