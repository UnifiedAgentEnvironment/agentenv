## ADDED Requirements

### Requirement: Parse portable command rules

AgentEnv SHALL accept optional `project.commandRules` in `uae@v2`. Each entry SHALL contain a `command` string and a `decision` of `allow`, `ask`, or `deny`, and MAY contain `agents` and `justification`. An omitted `agents` list SHALL apply to all configured agents. An explicit list SHALL contain supported agent IDs. AgentEnv SHALL preserve rules when saving the manifest and reject unknown rule fields.

#### Scenario: Round-trip project rules

- **WHEN** a manifest contains rules with and without agent restrictions and justification
- **THEN** loading and saving preserves their meaning and fields
- **AND** a legacy manifest without `commandRules` remains valid

#### Scenario: Reject invalid rule syntax

- **WHEN** a command is empty, contains a wildcard other than one trailing `*` token, or includes quotes, shell operators, redirections, substitutions, or environment assignments
- **THEN** validation identifies the rule and rejects the manifest before apply

#### Scenario: Reject invalid decisions and agents

- **WHEN** a rule has an unknown decision, an unsupported agent ID, an empty explicit agent list, or an unknown field
- **THEN** validation reports the offending field and does not silently discard the rule

#### Scenario: Reject path-scoped rules

- **WHEN** `project.paths[]` contains `commandRules`, including an empty list
- **THEN** validation rejects the field and explains that command rules can only be declared at project root or in profiles

### Requirement: Normalize command prefixes

AgentEnv SHALL compare literal command tokens separated by whitespace. A single trailing `*` token SHALL be optional and SHALL NOT change the meaning of the prefix. There SHALL be no exact-match form.

#### Scenario: Equivalent prefixes

- **WHEN** rules declare `git add` and `git add *`
- **THEN** both resolve to the same token prefix

#### Scenario: Keep argument boundaries

- **WHEN** a rule declares `git add`
- **THEN** its rendered prefix matches `git add file` and `git add` according to the native agent's matching behavior
- **AND** it does not match `git address`
