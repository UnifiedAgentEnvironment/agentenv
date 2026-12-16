# Standalone skills

**Contract version:** 1.0.0

## Purpose

Install explicitly selected skills from independent sources into the agent directories of a local checkout. The normative skill declaration fields and source forms are defined by the [Framework Project configuration contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md).

## Requirements

### Requirement: Resolve direct skill declarations

AgentEnv SHALL resolve declarations in `project.skills` and `project.paths[].skills` according to the framework contract. Git sources SHALL resolve to a recorded commit, using the default branch unless the source or a separate `ref` field specifies a revision. The two ref forms SHALL NOT be combined. Local skills SHALL NOT declare `ref`. AgentEnv SHALL use its own resolver.

AgentEnv SHALL search the source recursively for a `SKILL.md` whose frontmatter `name` matches the declaration and whose description is nonempty. If several files match, it SHALL report all candidate paths. If none match, it SHALL identify the declaration and source. AgentEnv SHALL read source files without modifying them.

A declaration with `type: marketplace` SHALL resolve `source` to the ID of an opted-in registered AgentEnv Marketplace and find the named skill in that source. It SHALL use the same copy, inheritance, and ownership rules as other standalone skills. An unknown or disabled Marketplace SHALL produce an error.

#### Scenario: Resolve a nested skill

- **WHEN** a local skill source contains `packages/frontend/skills/review/SKILL.md` with frontmatter `name: review`
- **THEN** AgentEnv selects the containing skill directory and its assets

### Requirement: Apply repository-wide and path selections

Root skills SHALL apply to the root and all configured paths. Path declarations SHALL add skills for that path and its descendants. AgentEnv SHALL deduplicate identical declarations inherited from ancestors and reject conflicting identities for the same skill name.

Apply SHALL copy each selected skill directory's regular files, including its original `SKILL.md` and assets, into `.agents/skills/<name>/` for Codex and `.claude/skills/<name>/` for Claude Code at the root or path where the skill applies. An inherited skill SHALL remain installed at its ancestor scope. AgentEnv SHALL reject symlinked assets and unsafe destination paths.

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
