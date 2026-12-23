# Workspace apply

**Contract version:** 2.0.0

## Purpose

Connect one private project to a local target directory or Git checkout without committing private instructions to the public repository. The CLI syntax is `agentenv apply [PROJECT_CONFIG_DIR] [--target PROJECT_REPOSITORY_DIR] [--dry-run]`.

## Requirements

### Requirement: Select and validate a code checkout

Apply SHALL load the named, selected, or current project config and resolve one target according to its layout. Single Repository SHALL use the config directory. Split layouts SHALL use a distinct target, and Git-backed sources SHALL use a separate Git worktree. An existing registration SHALL retain its bound target and recorded layout, including in noninteractive and JSON mode.

#### Scenario: Select a target for a split layout

- **WHEN** an unbound split project uses a Git-backed source
- **THEN** apply uses an explicit target or an interactive browser that supports navigation, directory creation, and existing or new checkout selection
- **AND** apply requires an explicit target in noninteractive and JSON mode, requires origin and Git root validation for an existing checkout, and may clone into an empty or missing target

#### Scenario: Use a split layout with a local repository source

- **WHEN** the split project has `project.repository.type: local`
- **THEN** apply uses the resolved Source directory directly, without cloning, checking out a revision, or requiring a separate target

#### Scenario: Apply to a local directory without Git

- **WHEN** a Single Repository project or a split project with a `local` source has an existing target directory without a Git worktree
- **THEN** apply reconciles the supported files, links, skills, and agent settings and warns that it skipped Git exclusions
- **AND** apply skips Git hooks and continues to configure AI hooks
- **AND** doctor checks the resulting workspace and skips Git exclusion checks

#### Scenario: Reject checkout rebinding

- **WHEN** apply would change the target of an existing workspace registration
- **THEN** apply stops before cloning or reconciling and reports the existing binding

#### Scenario: Apply Single Repository with no remote

- **WHEN** a single-repository config is at a Git worktree root with no origin and apply runs without `--target`
- **THEN** AgentEnv registers and reconciles that same checkout without prompting for a target, requiring a configured origin, or invoking a clone

#### Scenario: Supply the wrong single-repository target

- **WHEN** `--target` resolves to any directory other than the config directory
- **THEN** apply reports the derived target and stops before mutation

#### Scenario: Supply the config checkout to a split layout

- **WHEN** a split-layout target resolves to the config checkout, another linked worktree of the same repository, or a checkout with a recognizably identical Git origin
- **THEN** apply reports the repository conflict before creating documentation or managed files

#### Scenario: Repeat apply for a registered workspace

- **WHEN** a project configuration already records an existing checkout and apply runs without `--target`
- **THEN** apply reuses that checkout without prompting for a target or cloning the repository

#### Scenario: Choose a new checkout folder

- **WHEN** a user selects a parent directory and enters a new folder name for a split layout with a Git-backed source
- **THEN** apply clones the declared repository into that folder

#### Scenario: Existing checkout points elsewhere

- **WHEN** an existing checkout's origin does not match the declared split-layout Git source
- **THEN** apply fails, names both repository sources, and explains how to select or correct the checkout

### Requirement: Refresh and check sources before reconciliation

Apply SHALL attempt to refresh configured Marketplace and standalone skill sources and verify their availability before preparing the checkout or reconciling managed files. Refresh SHALL use each source's declared ref and update the local workspace cache after a successful fetch. Dry run SHALL leave the cache untouched.

#### Scenario: An existing source cannot be refreshed

- **WHEN** Apply cannot refresh a configured remote source and a verified local copy is available for the requested ref
- **THEN** Apply reports a warning and reconciles using the verified local copy
- **AND** the last successful metadata snapshot remains available for browsing

#### Scenario: A required source is unavailable

- **WHEN** a required local source is missing or a failed fetch leaves no verified local source for the requested ref
- **THEN** Apply reports the unavailable source and stops before changing the checkout or its workspace registration

### Requirement: Copy private instruction templates

Apply SHALL generate at most one shared `AGENTS.md` per checkout scope from
the private shared template, selected shared profile guidance, documentation
references and generated skill-scope rules. It SHALL preserve project-owned
files and nonempty private templates. It SHALL NOT generate `CLAUDE.md`.
Git-local exclusions SHALL cover managed outputs at the narrowest applicable
path.

#### Scenario: Generate instructions for any enabled agent

- **WHEN** Codex, Claude Code, or both are available and a scope has guidance
- **THEN** the shared template at `.agentenv/agents/AGENTS.md` or
  `.agentenv/agents/paths/<project-path>/AGENTS.md` leads the generated file
- **AND** the same effective guidance produces the same file for each agent selection
- **AND** no Claude import or second instruction file is generated

#### Scenario: Link configured project paths

- **WHEN** the project declares paths and shared instructions are generated
- **THEN** the root `AGENTS.md` lists the configured paths and links to each generated scoped `AGENTS.md`
- **AND** the root asks agents to read a scoped file before changing files there
- **AND** paths without generated instructions are listed without a link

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
- **THEN** AgentEnv copies it after expanding the supported repository placeholders and reports conflicting copies

#### Scenario: Legacy private instructions

- **WHEN** legacy project instruction files contain text absent from the shared source
- **THEN** apply reports the paths and requests explicit migration before
  discarding their guidance

### Requirement: Omit empty instructions

Apply SHALL omit an empty or whitespace-only `AGENTS.md` result and remove
any unchanged managed copy. Config saves and Apply SHALL also remove empty or
whitespace-only private instruction templates.

#### Scenario: Retire empty instructions

- **WHEN** a scope's resulting instructions contain only whitespace or are empty
- **THEN** Apply omits its `AGENTS.md` and removes any unchanged managed copy
- **AND** modified or project-owned files and nonempty private templates are preserved
- **AND** generated profile guidance, documentation and skill rules still contribute to the result

#### Scenario: Clean private instruction templates

- **WHEN** a shared or path instruction template is empty or contains only whitespace
- **THEN** saving Config or applying the workspace removes the private template
- **AND** a dry run reports the removal without changing the file
- **AND** nonempty templates, other files and symbolic links are preserved

### Requirement: Expand repository paths in managed outputs

Apply SHALL replace every `<AGENTENV_CONFIG_PATH>` with the canonical absolute
configuration repository path and every `<AGENTENV_CODE_PATH>` with the
canonical absolute code repository path in managed Markdown, JSON and TOML
outputs. It SHALL expand keys and values, escaping paths for the output
format. Other placeholders and environment variables SHALL remain unchanged.
Source files SHALL remain unchanged.

#### Scenario: Render a single repository

- **WHEN** configuration and code share a repository
- **THEN** both placeholders resolve to the same canonical path
- **AND** overlapping JSON objects and TOML tables are merged recursively

#### Scenario: Render a dual repository

- **WHEN** configuration and code use separate repositories
- **THEN** each placeholder resolves to its respective canonical path
- **AND** repeated occurrences in instructions, native settings and other
  managed files are expanded

#### Scenario: Preview and repeat Apply

- **WHEN** a user runs `apply --dry-run` or repeats a successful Apply
- **THEN** the preview compares the same rendered content without writing files
- **AND** repeated Apply leaves unchanged outputs untouched

### Requirement: Record only machine-local checkout paths

Apply SHALL store canonical paths, project roots, manifest digest, managed projections, and resolved skill identities in machine-local state under `~/.agentenv/workspaces/`. It SHALL read legacy state `1.0.0` and write `2.0.0`. The private manifest SHALL keep portable source references and repository-relative project paths. `AGENTENV_USER_HOME` MAY override the local home.

#### Scenario: Two developers use one private manifest

- **WHEN** they run apply into different local checkout paths
- **THEN** each machine records its own absolute path without changing `.agentenv/project.yaml`

### Requirement: Preview existing checkout changes

`--dry-run` SHALL inspect an existing checkout and report planned specification directory creation, link creation or retirement, resolved skills, copied instructions, and Marketplace registration. It SHALL leave both roots, Git exclusions, and workspace state untouched. It SHALL reject a target that does not exist.

#### Scenario: Preview before linking

- **WHEN** the user runs `agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR --dry-run` for private specifications
- **THEN** AgentEnv reports planned work and leaves the checkout unchanged

#### Scenario: Preview missing public specification directories

- **WHEN** the target exists and enabled public documentation directories are missing
- **THEN** the preview names the planned target paths and leaves them absent

### Requirement: Use the resolved specification root

Apply SHALL prepare enabled specification and documentation directories inside the resolved owner root. OpenSpec SHALL use the configured path and its `specs/` child. Spec Kit SHALL use `.specify/` and `specs/` under the same owner root. Arc42 and ADR SHALL use their configured paths. Apply SHALL preserve existing content and reject paths escaping the owner. Disabled directories SHALL remain uncreated.

#### Scenario: Apply a fresh private specification checkout

- **WHEN** Git has omitted empty specification or documentation directories under the config root
- **THEN** apply recreates the enabled directories there before linking them into the checkout

#### Scenario: Apply Single Repository

- **WHEN** a single-repository project enables OpenSpec, Arc42, or ADR
- **THEN** apply prepares the enabled directories directly in the common checkout, with zero specification links or new Git exclusions for those directories

#### Scenario: Apply public specifications alongside code

- **WHEN** a dual project uses location Code
- **THEN** apply prepares enabled directories directly at the target root, preserves tracked content, leaves the config tree's specification directories untouched, and creates zero root or scoped specification links or new exclusions for the target specification directories

#### Scenario: Start from a configured path with repository-owned documents

- **WHEN** a project with repository-owned specifications has nested project paths
- **THEN** generated guidance identifies the enabled directories at the checkout root and every scope shares that location

### Requirement: Protect the registered topology and specification location

Workspace state SHALL record the effective layout and location. Legacy registrations SHALL resolve to Dual and Config. Ordinary apply and dry-run SHALL reject layout, target, or location mismatches before mutation. Changing topology SHALL remain manual. Only the dedicated confirmed Dual Repository move may update a registered specification location in place.

#### Scenario: Change repository topology by hand

- **WHEN** a registered manifest changes between Single and Dual
- **THEN** apply and dry-run report the recorded and requested layout before writing either checkout, local exclusions, or workspace state

#### Scenario: Change only the specification location by hand

- **WHEN** a Dual Repository manifest declares a different location from the registration
- **THEN** ordinary apply and dry-run report the mismatch and preserve the source, target, and managed projection

#### Scenario: Register a manually consolidated project

- **WHEN** a team manually prepares the repository or repositories and a fresh registration for the new topology
- **THEN** apply reconciles the prepared project under its declared layout

### Requirement: Preview a specification move within Dual Repository

AgentEnv SHALL prepare a read-only move plan between the two bound checkouts. It SHALL inventory enabled OpenSpec or Spec Kit trees, Arc42, ADR, and their managed projections. The plan SHALL show source and destination paths, affected files, changes to managed links and exclusions, and associated manifest and registration changes.

#### Scenario: Plan a move from Config to Code

- **WHEN** the user requests Code for an established Dual Repository project with Config as its location
- **THEN** the plan identifies the files that would enter the code checkout, including ignored files within the specified trees, and the managed projection links and exclusions it would retire
- **AND** preview leaves both worktrees, Git metadata, manifest, and workspace state untouched

#### Scenario: Plan a move from Code to Config

- **WHEN** the user requests Config for an established Dual Repository project with Code as its location
- **THEN** the plan shows which configured trees move to the config checkout and which private projections will be created

#### Scenario: Configured trees overlap

- **WHEN** an enabled documentation tree is inside another enabled tree
- **THEN** the plan moves those paths together once and preserves their relative structure

### Requirement: Check both repositories and preserve owners

Relocation SHALL require both Git worktrees to be clean before confirmation and execution. It SHALL reject unsafe or ambiguous paths, conflicting destination contents, and projections it cannot establish ownership of. It SHALL preserve user and shared Git exclusions and reject a surviving rule that would hide the destination.

#### Scenario: A worktree has pending changes

- **WHEN** either checkout contains staged, unstaged, or untracked changes
- **THEN** the move is refused and AgentEnv identifies the affected checkout

#### Scenario: A destination is already occupied

- **WHEN** a real destination contains another project's content, an unowned symlink, or a modified former projection link
- **THEN** AgentEnv reports the blocked path before writing and preserves existing content

#### Scenario: A Git exclusion would hide the new destination

- **WHEN** a user-owned or shared exclusion would still hide a relocated tree
- **THEN** AgentEnv reports the conflicting path, preserves the exclusion, and stops before relocation

### Requirement: Execute a confirmed specification move with recovery

AgentEnv SHALL revalidate an explicitly confirmed plan before writing and verify staged destination copies before retiring sources. It SHALL change the specification location and registration only as part of a successful move. On failure it SHALL restore the prior state or retain recoverable data and block apply and start until recovery.

#### Scenario: Execute a valid move

- **WHEN** the user confirms an unchanged valid plan
- **THEN** AgentEnv moves the inventory to the other checkout with its relative paths preserved, reconciles applicable managed projections and owned exclusions, and updates the manifest location and workspace state
- **AND** project topology, bound checkouts, unrelated files, Git history, and other settings remain intact
- **AND** the resulting worktree changes are left for the team to commit

#### Scenario: Retire tracked source files when moving from Code to Config

- **WHEN** a confirmed move verifies and relocates every tracked descendant of a code-owned specification tree
- **THEN** the move may install its managed projection at the vacated directory, provided the link path itself is clear of tracked files and conflicts
- **AND** AgentEnv leaves the Git index intact and reports which code-side deletions the team must stage before ordinary reconciliation

#### Scenario: The workspace changes after preview

- **WHEN** content, destination ownership, workspace state, or an applicable Git exclusion changes before execution
- **THEN** AgentEnv rejects the stale plan and requires a new preview

#### Scenario: A move fails after it starts

- **WHEN** relocation fails after staging or changing a managed path
- **THEN** AgentEnv does not report success and restores the old files, projection state, manifest, and workspace registration
- **AND** if rollback cannot complete, it preserves recovery data and reports the paths and operation that need attention

### Requirement: Keep Spec Kit in its resolved owner root

Apply SHALL prepare Spec Kit in the layout's specification root and omit Spec Kit links. Configured project scopes SHALL use the same Spec Kit root as the project.

#### Scenario: Apply with private or public Spec Kit

- **WHEN** Spec Kit is enabled
- **THEN** `.specify/` and `specs/` are prepared beneath the config directory for Dual with Config, beneath the target directory for Dual with Code, or beneath the common root for Single Repository

### Requirement: Resolve command rules per agent

Apply SHALL combine project rules and eligible saved profile rules after checking the Marketplace's AgentEnv and trust settings, profile activation, and matching rule snapshots. Trust-generated selections SHALL be eligible only while the source is trusted. Explicit selections SHALL remain eligible for an active profile from the same untrusted source. Path-selected rules SHALL apply at project root.

#### Scenario: Conflicting decisions

- **WHEN** the project allows a prefix and an eligible selected profile rule denies the same prefix for Codex
- **THEN** Codex receives the deny decision regardless of source order
- **AND** other agents receive their independently resolved decisions

#### Scenario: Skip an unselected rule

- **WHEN** a profile proposes a rule without a matching selection and the project independently declares the same prefix
- **THEN** AgentEnv reports the skipped profile rule and resolves the project rule normally

#### Scenario: Revoke a rule

- **WHEN** a previously selected profile rule is revoked
- **THEN** Apply removes its owned native output unless another applicable rule requires it
- **AND** dry-run reports the planned removal without writing

### Requirement: Resolve conflicting decisions for each agent

For each configured agent and normalized token prefix, Apply SHALL deduplicate rules and choose the most restrictive decision in the order `deny`, `ask`, `allow`. Source order SHALL NOT affect the result. Distinct prefixes SHALL remain distinct. An agent excluded by a rule or absent from the manifest SHALL receive no output for that rule.

#### Scenario: Resolve independent prefixes

- **WHEN** two eligible rules use different token prefixes
- **THEN** Apply retains both decisions for their configured agents

### Requirement: Render managed native command rules

After merging native settings, AgentEnv SHALL render applicable rules for each configured agent. Unsupported rendering SHALL fail before affected output is written. Codex SHALL receive literal prefixes in `rules/agentenv-managed.rules`, headed by a generated-file notice. Claude Code SHALL receive native permission entries.

#### Scenario: Render both agents

- **WHEN** the project declares allow, ask, and deny prefixes for both agents
- **THEN** Claude Code receives `Bash(<tokens> *)` on macOS and Linux or `PowerShell(<tokens> *)` on Windows in the appropriate permission array
- **AND** Codex receives prefix rules with `allow`, `prompt`, or `forbidden`
- **AND** native command tokens and Codex justification are safely serialized

#### Scenario: Agent is not configured

- **WHEN** the manifest does not configure an agent
- **THEN** apply does not render or modify that agent's home

### Requirement: Reconcile owned command-rule output

AgentEnv SHALL track the Claude permissions it adds in Git-excluded runtime
state under the target's `.claude/.agentenv/` directory. Apply SHALL remove previously owned entries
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

### Requirement: Preview command-rule changes without writing

Dry-run SHALL report planned command-rule additions, removals, skipped approvals, and unsupported renderings without changing native files or ownership state.

#### Scenario: Preview a changed rule

- **WHEN** a dry-run would remove a managed permission and add another
- **THEN** the preview reports both changes and leaves all files unchanged

### Requirement: Reconcile native configuration for enabled AI hooks

Apply SHALL render enabled Codex hooks into the target's `.codex/hooks.json`
and their matching trust state into `.codex/config.toml`. It SHALL merge
enabled Claude Code hooks into the target's `.claude/settings.json`. Claude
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

### Requirement: Enforce Marketplace trust during Apply

Apply SHALL use the manifest's current AgentEnv opt-in and trust settings and the saved profile and item selections. It SHALL NOT create selections or prompt for trust. Untrusted forced profiles SHALL require an explicit profile selection. Automatic item selections SHALL be ignored when trust is removed, and owned output no longer required SHALL be reconciled. Native plugin registration and native settings retain their existing behavior.

#### Scenario: Apply without saved choices

- **WHEN** an untrusted Marketplace declares a forced profile with hooks and rules
- **THEN** Apply does not activate the profile or its items
- **AND** Apply reports that Config can be used to select them

#### Scenario: Apply after trust is removed

- **WHEN** a previously trusted Marketplace is now untrusted
- **THEN** Apply excludes trust-generated hook and rule selections
- **AND** it preserves explicitly selected items only for explicitly active profiles
- **AND** it removes previously managed output that is no longer required

#### Scenario: Apply after a new profile item appears

- **WHEN** a trusted Marketplace adds a hook or rule after the last Config save
- **THEN** Apply does not implicitly select the new item
- **AND** Config can offer the trusted default on the next review

### Requirement: Preview managed plugin reconciliation

Apply dry-run SHALL report planned plugin installations, removals, updates,
repairs and blocking conflicts per agent without changing
native state, ownership records, paths or Git exclusions.

#### Scenario: Preview a changed selection

- **WHEN** a managed plugin is removed and another is added
- **THEN** dry-run reports both operations for each affected agent
- **AND** no native command that changes state is executed
