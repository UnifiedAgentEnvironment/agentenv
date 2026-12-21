## MODIFIED Requirements

### Requirement: Copy private instruction templates

Apply SHALL generate at most one shared `AGENTS.md` per checkout scope from
the private shared template, selected shared profile guidance, documentation
references and generated skill-scope rules. It SHALL preserve project-owned
files and the private templates. It SHALL NOT generate `CLAUDE.md`.
Git-local exclusions SHALL cover managed outputs at the narrowest applicable
path.

#### Scenario: Generate instructions for any enabled agent

- **WHEN** Codex, Claude Code, or both are available and a scope has guidance
- **THEN** the shared template at `.agentenv/agents/AGENTS.md` or
  `.agentenv/agents/paths/<project-path>/AGENTS.md` leads the generated file
- **AND** the same effective guidance produces the same file for each agent selection
- **AND** no Claude import or second instruction file is generated

#### Scenario: Generate skill-scope rules

- **WHEN** a scope has active standalone skills or the root has configured plugins
- **THEN** AgentEnv generates English instructions that allow configured root
  plugins, root standalone skills, and standalone skills selected for that scope
- **AND** the instructions list allowed plugin IDs and selected skills, plus
  excluded skills from other scopes, using bundled names only when known

#### Scenario: Project documentation

- **WHEN** Project is enabled
- **THEN** the shared instructions reference the configured Project directory
- **AND** the directory is prepared and made available using the same layout,
  link and exclusion rules as Arc42 and ADR
- **AND** Project is referenced even when Arc42 and ADR are disabled

#### Scenario: Retire managed Claude outputs

- **WHEN** a previous apply owns an unchanged generated `CLAUDE.md`
- **THEN** apply may remove that obsolete output and its managed exclusion
- **AND** modified, tracked or unowned files are preserved and reported

#### Scenario: An instruction template changes

- **WHEN** a private shared scoped template changes after apply
- **THEN** Doctor reports drift and apply refreshes the unchanged managed file

#### Scenario: Public project owns the destination

- **WHEN** `AGENTS.md` is tracked or already exists as a project-owned file
- **THEN** apply reports the conflicting path and preserves the file

#### Scenario: Reconcile the single-repository exclude file

- **WHEN** apply uses one checkout for both config and target
- **THEN** Git-local exclusions retain runtime exclusions and exact managed
  artifact entries without excluding repository-owned documentation

#### Scenario: Supplemental Markdown

- **WHEN** enabled agent directories provide supplemental Markdown
- **THEN** AgentEnv copies it byte for byte and reports conflicting copies

#### Scenario: Legacy private instructions

- **WHEN** legacy project instruction files contain text absent from the shared source
- **THEN** apply reports the paths and requests explicit migration before
  discarding their guidance
