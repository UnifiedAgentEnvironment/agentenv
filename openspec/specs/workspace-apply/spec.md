# Workspace apply

**Contract version:** 1.0.0

## Purpose

Connect one private project to one local Git checkout without copying private instructions into the public repository. The CLI syntax is `agentenv apply [PROJECT_CONFIG_DIR] [--target PROJECT_REPOSITORY_DIR] [--dry-run]`.

## Requirements

### Requirement: Select and validate a code checkout

Apply SHALL read the named project configuration directory, the configuration of a workspace selected from the current checkout, or the current directory. When that configuration is already bound to a checkout, apply without `--target` SHALL reuse its recorded target, including in noninteractive and JSON mode. It SHALL not clone a repository for an already bound workspace, and it SHALL reject a different or missing target before any clone. For an unbound configuration, apply without `--target` in an interactive terminal SHALL provide a text directory browser supporting navigation, folder creation, existing checkout selection, and a new checkout directory name. Noninteractive or JSON apply of an unbound configuration SHALL require `--target`. A missing or empty target for an unbound configuration SHALL be cloned from `project.repository`; an existing Git worktree SHALL have a matching `origin` and be its root.

For `project.repository.type: local`, the resolved Source directory SHALL be the target. Apply SHALL use it directly without cloning or checking out a revision, and SHALL not require a separate `--target`.

### Requirement: Recreate private specification directories

Before a non-preview apply reconciles the checkout, it SHALL recreate missing directories for enabled specifications and documentation in the private project root. OpenSpec SHALL use the configured specification directory and its `specs` subdirectory. Spec Kit SHALL use `.specify` and the private root's `specs` directory. Enabled Arc42 and ADR documentation SHALL use their configured paths. Apply SHALL preserve existing contents, reject paths escaping the private root, and leave disabled directories uncreated. Dry runs SHALL not create directories.

#### Scenario: Apply after a fresh private checkout

- **WHEN** Git has omitted empty specification or documentation directories
- **THEN** apply recreates the enabled directories locally before continuing

#### Scenario: Repeat apply for a registered workspace

- **WHEN** a project configuration already records an existing checkout and apply runs without `--target`
- **THEN** apply reuses that checkout without prompting for a target or cloning the repository

#### Scenario: Choose a new checkout folder

- **WHEN** a user selects a parent directory and enters a new folder name
- **THEN** apply clones the declared repository into that folder

#### Scenario: Existing checkout points elsewhere

- **WHEN** an existing checkout's `origin` does not match `project.repository`
- **THEN** apply fails, names both repository sources, and explains how to select or correct the checkout

### Requirement: Copy private instruction templates

Apply SHALL read optional root templates from `.agentenv/agents/codex/AGENTS.md` and `.agentenv/agents/claude-code/CLAUDE.md`. For a configured project path, it SHALL read templates with the same filenames under each agent's `paths/<project-path>/` directory. For each enabled agent with a template, apply SHALL preserve the template bytes at the beginning of that agent's generated file in the matching checkout scope. Apply SHALL include selected profile guidance and generated skill-scope instructions. A standalone `@AGENTS.md` instruction in a Claude template SHALL import the generated guidance in that scope. Where both agent-specific templates are absent, apply SHALL generate the usual Claude import wherever it generates an `AGENTS.md`.

The generated English skill-scope instructions SHALL direct the agent to use only skills from configured root plugins, root standalone skills, and standalone skills selected for the affected path, even if other skills are visible. They SHALL list root plugin IDs and selected standalone skills in allowed tables, and list path-specific skills from other scopes that are excluded here. Plugin-bundled skill names SHALL only be listed when AgentEnv knows them. A scope with active standalone skills SHALL receive generated instructions. The repository root SHALL also receive them if it has configured plugins. Additional Markdown files beside an enabled agent's template SHALL be copied byte for byte. Conflicting copies for the same destination SHALL fail apply. Private templates SHALL remain unchanged.

For OpenSpec, apply SHALL link the private specification directory at `specification.path` at the root and configured paths. Git-local `info/exclude` SHALL use one exact anchored entry for each specification link and each managed skill directory. Other managed instruction copies SHALL retain exact file entries. Directory entries SHALL be as narrow as possible to keep unrelated checkout files visible to Git. Apply SHALL preserve tracked and unowned checkout files, as well as local modifications to managed copies.

#### Scenario: An instruction template changes

- **WHEN** private `.agentenv/agents/codex/paths/frontend/AGENTS.md` changes after apply
- **THEN** doctor reports drift and apply refreshes the unchanged managed `frontend/AGENTS.md` in the checkout

#### Scenario: Public project owns the destination

- **WHEN** `AGENTS.md` is tracked or already exists as a project-owned file where AgentEnv plans a copy
- **THEN** apply reports the conflicting path and preserves the file

### Requirement: Keep Spec Kit private

For `specification.type: speckit`, `specification.path` SHALL be `.specify` in the private root. Apply SHALL NOT create a `.specify` symlink in the code checkout. Agent start SHALL set `SPECIFY_INIT_DIR` to the private root.

#### Scenario: Set up a Spec Kit project

- **WHEN** apply reads a Spec Kit project with private `.specify/`
- **THEN** instruction links are created, `.specify` remains private, and later agent launches receive `SPECIFY_INIT_DIR`

### Requirement: Record only machine-local checkout paths

Apply SHALL store canonical absolute private and code paths, the manifest digest, project roots, managed links and copied files, and resolved skill source identities in machine-local workspace state under `~/.agentenv/workspaces/`. The workspace state SHALL identify schema version `1.0.0`. The private manifest SHALL contain only source references and repository-relative project paths. `AGENTENV_USER_HOME` MAY override the user home for isolated runs.

#### Scenario: Two developers use one private manifest

- **WHEN** they run apply into different local checkout paths
- **THEN** each machine records its own absolute path without changing `.agentenv/project.yaml`

### Requirement: Preview existing checkout changes

`--dry-run` SHALL inspect an existing checkout and report planned specification links, resolved skills, copied instructions, and Marketplace registration without changing the workspace or private project. It SHALL reject a target that does not exist.

#### Scenario: Preview before linking

- **WHEN** the user runs `agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR --dry-run`
- **THEN** AgentEnv reports planned work and leaves the checkout unchanged
