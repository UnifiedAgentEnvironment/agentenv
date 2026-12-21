## ADDED Requirements

### Requirement: Select a Git skill directory

AgentEnv SHALL accept an optional repository-relative `sparse` directory on
standalone GitHub and remote Git skill declarations. It SHALL reject unsafe
paths and reject `sparse` for local or Marketplace skill declarations. A
selected directory SHALL contain a regular `SKILL.md` with the declared name
and a nonempty description. AgentEnv SHALL include its safe regular assets.

#### Scenario: Select a skill in a large repository

- **WHEN** a Git skill declares `sparse: skills/git-commit` and
  `name: git-commit`
- **THEN** AgentEnv resolves `skills/git-commit/SKILL.md` and its assets
- **AND** unrelated skill directories are not checked out for that source

#### Scenario: Reject an invalid selection

- **WHEN** the directory is unsafe, missing, or contains a mismatched skill
- **THEN** AgentEnv reports the declaration and reason before modifying the
  checkout

#### Scenario: Preserve existing discovery

- **WHEN** a Git skill has no `sparse` field
- **THEN** AgentEnv uses the existing recursive name lookup and rejects
  ambiguous matches

### Requirement: Cache sparse Git sources safely

AgentEnv SHALL request blob filtering for sparse Git sources and SHALL retain
the selected working tree in the verified cache. It SHALL distinguish sparse
directories and full checkouts for the same remote and ref. When filtering is
unavailable, AgentEnv MAY fetch full Git objects while keeping the working tree
sparse and SHALL report the limitation when detectable.

#### Scenario: Reuse a verified sparse source offline

- **WHEN** a fetch fails and a verified cache matches the remote, ref and
  selected directory
- **THEN** Apply may use that revision and reports the failed refresh

#### Scenario: Do not reuse a different directory

- **WHEN** two skills use the same remote and ref with different sparse paths
- **THEN** each resolves from its own matching snapshot
- **AND** a cached sparse source is never treated as a full checkout

#### Scenario: Start without fetching

- **WHEN** an installed sparse skill is checked during agent startup
- **THEN** AgentEnv verifies the recorded revision and files without fetching
