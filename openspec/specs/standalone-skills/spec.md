# Standalone skills

**Contract version:** 2.0.0

## Purpose

Install explicitly selected skills from independent sources into the agent directories of a local checkout. The normative skill declaration fields and source forms are defined by the [Framework Project configuration contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md).

## Requirements

### Requirement: Resolve direct skill declarations

Apply SHALL resolve each skill’s declared source and name. Git sources SHALL resolve to a commit at the default or declared ref. Inline and separate refs SHALL be mutually exclusive, and local sources SHALL reject refs. The resolver SHALL leave all source files unchanged.

#### Scenario: Match the skill from its source

- **WHEN** a skill is declared
- **THEN** AgentEnv finds a `SKILL.md` with the matching frontmatter name and a nonempty description or explains which source was missing or ambiguous
- **AND** `type: marketplace` resolves the opted-in Marketplace by ID, rejects unknown or disabled sources, and uses the same skill copy, inheritance, and ownership rules

#### Scenario: Resolve a nested skill

- **WHEN** a local skill source contains `packages/frontend/skills/review/SKILL.md` with frontmatter `name: review`
- **THEN** AgentEnv selects the containing skill directory and its assets

### Requirement: Apply repository-wide and path selections

Root skills SHALL apply throughout the repository and path skills SHALL apply within their scope and descendants. AgentEnv SHALL deduplicate identical inherited skills and reject conflicting identities, symlinked assets, and unsafe destinations. It SHALL install inherited skills at their ancestor scope.

#### Scenario: Copy a complete selected skill

- **WHEN** the selected scope provides a standalone skill for Codex or Claude Code
- **THEN** AgentEnv copies the original `SKILL.md` and regular assets into `.agents/skills/<name>/` or `.claude/skills/<name>/` respectively

#### Scenario: Inherit a repository skill

- **WHEN** the root declares `review` and `frontend` declares `frontend-workflow`
- **THEN** frontend instructions list both skills, and AgentEnv installs `frontend-workflow` under `frontend`

### Requirement: Verify managed copies and source identity

AgentEnv SHALL record source revisions and content digests in machine-local workspace state. Explicit apply and doctor SHALL check Git sources at their configured ref. Start SHALL verify the recorded Git revision and cached files without fetching. Doctor SHALL detect missing, modified, or stale copies and provide the path or manifest field to repair. Apply SHALL preserve tracked, unowned and locally modified files and SHALL only remove stale copies whose ownership and content it verifies.

#### Scenario: Start while a Git skill remote is unavailable

- **WHEN** apply previously installed a skill and its remote is currently unavailable
- **THEN** start validates the installed cache and launches the agent if the workspace is valid

#### Scenario: Local source asset changes

- **WHEN** a local source changes a skill asset after apply
- **THEN** doctor reports drift and apply can apply an unchanged managed copy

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
