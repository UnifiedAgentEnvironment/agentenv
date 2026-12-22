# AgentEnv – Release Notes

## 3.0.0 – Unreleased

AgentEnv 3.0.0 changes where project configuration and local agent data are
stored. Existing workspaces can migrate with consent during an upgrade.
Release versions now use `MAJOR.MINOR.PATCH`, including the patch component
in the Git tag, for example `3.0.0`. Older tags remain installable.
The configuration contract remains `uae@v2` and the JSON schema remains
`2.0.0`.

### Project configuration and local storage

- **Breaking:** Native agent homes move from `.agenthome/` to
  `.agentenv/.homedirs/` in the project configuration directory. AgentEnv
  ownership records move from `.agentenv-state/` or `.agentenv-states/` to
  `.agentenv/.states/`. Both new directories remain locally excluded from Git.
- AgentEnv writes managed native settings and plugin registrations to the code
  checkout’s `.codex/config.toml` and `.claude/settings.json`. Codex rules
  live under the checkout’s `.codex/rules/`. Project templates and selections
  remain in the configuration repository’s `.agentenv/` directory.
- Newly generated native files and AgentEnv’s checkout ownership directories
  are excluded locally from Git. Existing tracked project settings remain
  tracked. Review the intended sharing policy before committing settings.
- Managed Apply and Start keep native runtime data in the project homes and
  leave the user’s Codex and Claude configuration untouched. Codex options that
  require user or session scope are supplied as session overrides. Native
  project trust and approval requirements still apply.
- Workspace registrations and machine-local caches remain under
  `~/.agentenv/`. Project settings and runtime ownership records are stored
  in the project locations described above.
- Apply reconciles managed plugins, hooks, and command rules in the checkout.
  Unrelated native settings and unowned installations are preserved. Review
  reported conflicts before retrying an apply.
- Migration retains legacy settings backups under the target agent’s
  `.agentenv/` directory, preserves runtime data, and updates recorded cache
  paths. Review settings and backups before sharing them, especially if older
  settings contain secrets.

### Workspace migration

- After installing an upgrade, the installer checks registered workspaces
  and asks before migrating and reapplying them. Declining leaves the
  workspaces unchanged. Quiet and noninteractive upgrades do not approve a
  migration.
- Use `agentenv workspace migrate --dry-run` to inspect pending work. Run
  `agentenv workspace migrate` to approve it, or pass a configuration directory
  to select one workspace. `--yes` explicitly approves migration for scripts.
  The preview reports ready and blocked workspaces. Failed or interrupted work
  can be retried after resolving reported conflicts. JSON output is available
  with `agentenv --json workspace migrate --dry-run`.
- Load and Start require the new storage layout. Upgrade from an older binary
  whose bundled installer lacks the migration hook requires running the new
  migration command manually once. Preview with `agentenv apply --dry-run`
  and verify with `agentenv doctor` after migration.
- The older `.agents/codex/` and `.agents/claude/` homes are not migrated.
  Existing data there remains in place. Native skills under `.agents/skills/`
  remain supported.

## 2.4 – AgentEnv release

AgentEnv 2.4.0 adds sparse Git skill checkouts and repository path
placeholders, and improves progress reporting and diagnostics. The manifest
contract remains `uae@v2`. JSON and workspace schemas remain at `2.0.0`.

### Sparse Git skills

- Set `sparse` to the repository-relative directory containing `SKILL.md`
  for GitHub and remote Git skills. AgentEnv validates the name and copies
  the skill's regular assets. Full and sparse sources use separate caches.
- Git requests blob filtering when supported. If the server ignores it,
  AgentEnv keeps the working tree sparse and reports the limitation.
  Local and Marketplace skills cannot set `sparse`.

### Repository path placeholders

- **Breaking:** Replace `<PROJECT CONFIG DIR>` and
  `<PROJECT REPOSITORY DIR>` in templates with
  `<AGENTENV_CONFIG_PATH>` and `<AGENTENV_CODE_PATH>`, respectively.
- Apply expands the canonical paths in managed Markdown, JSON and TOML,
  including JSON and TOML keys. Source templates remain unchanged.
  Single Repository projects resolve both names to the same directory.
- Review affected templates and native settings with `agentenv apply --dry-run`, then apply and run `agentenv doctor`.

### CLI and configuration

- Doctor summarizes failures and informational findings. Console and full-screen
  progress show weighted step completion, with aligned markers and clearer
  phase outcomes. Workspace cleanup reports findings before removal.
- Config uses consistent keyboard legends and shows the Sparse field in skill
  details even when unset.
- Claude Code settings retain syntax and object checks. Teams verify individual
  settings against their installed Claude Code version. Native doctor reports
  remain informational.

### Hook scope

The Framework supports Marketplace hook selection in the global `/ (global)`
context. Review path-only hook selections and select hooks globally when
project-wide execution is intended. AgentEnv 2.4 still accepts path-only AI
hooks based on invocation or process directory. This does not isolate every
file touched by a tool. Path-selected command rules remain project-wide and
Doctor reports their root activation.

## 2.3 – AgentEnv release

AgentEnv 2.3.0 unifies project instructions for Codex and Claude Code,
reconciles native plugins, and separates managed agent homes from native
repository files. The configuration contract remains `uae@v2` and the JSON
and workspace schemas remain at `2.0.0`.

### Shared instructions and project documentation

- Use `.agentenv/agents/AGENTS.md` and optional
  `.agentenv/agents/paths/<project-path>/AGENTS.md` templates. Apply generates
  one `AGENTS.md` per scope for both agents. Marketplace profiles use
  `instructions.md` beside `profile.yaml`; native settings remain under
  `agents/<agent-id>/`.
- Project documentation is enabled by default at `docs/project` for new and
  existing projects. Configure or disable it in Config. The earlier `custom`
  key is accepted and saved as `project`.
- Project opens the directory browser and Spec-Driven opens the framework
  selector. General appears first under Agents, and the shared instructions
  editor soft-wraps long lines without changing the file.

### Native plugins and managed homes

- Apply reconciles managed plugins by selector and version, including removals
  and disabled agents. Native installations without ownership evidence are
  preserved. Review reported conflicts and pending operations before retrying.
- **Breaking:** Project-scoped native homes now live in `.agenthome/codex/` and
  `.agenthome/claude/`. Apply creates fresh homes and registrations. Existing
  credentials and native data remain under `.agents/` and are not migrated.
- Git excludes `.agenthome/` locally. Native skills and Marketplace metadata
  remain in `.agents/`. Existing Git exclusions are preserved. Include hidden
  runtime files in private backups when needed.

### Compatibility notes

Review differing per-agent instruction templates and profile text before
consolidating them into the shared files. Review profile agent filters when
moving instructions because shared text applies to all agents at that scope.
Claude Code reads `AGENTS.md` directly with version 2.1.277 or newer, or 2.1.281
or newer in some environments. Project-owned `CLAUDE.md` and `CLAUDE.local.md`
files can override discovery. Check Project instructions in Claude's `/config`.
Preview with `agentenv apply --dry-run`, then apply and run `agentenv doctor`.
AgentEnv preserves modified, tracked and unowned checkout files.

## 2.2 – AgentEnv release

AgentEnv 2.2.0 introduces explicit Marketplace trust and per-item profile
selections, improves Git credential handling, and makes CLI progress visible
in the terminal by default. The configuration contract remains `uae@v2` and
the JSON and workspace schemas remain at `2.0.0`.

### Marketplace trust and profile selections

- Marketplace `agentenv` and `trusted` flags both default to `false`. Enable
  AgentEnv explicitly and mark only reviewed sources as trusted. Native plugin
  registration remains independently configured.
- Trusted, AgentEnv-enabled Marketplaces can activate forced profiles at
  the repository root. Untrusted forced profiles require explicit selection.
- In Config, select individual AI hooks, Git hooks, and command rules under
  **Hooks / Command Rules**. Eligible items from trusted sources are initially
  selected. Untrusted items start unselected. Save the choices before Apply.
- Apply uses saved selections and current trust. New items and changed
  command rules require a saved selection. Removing trust invalidates
  automatic choices. Explicit choices remain eligible for explicitly active
  profiles. Changing a Marketplace source, ref, or sparse selection in Config
  clears its trust and source-bound choices.
- Path-selected command rules are registered at project root and apply
  project-wide. Config shows a warning for path selections. AI hooks follow
  the selected invocation scope. Git hooks are selectable at root only.
- Native settings and plugins can independently configure hooks and permissions.
  Review them separately and retain the native agents' trust controls.

### Git authentication and output

- Remove embedded user information from HTTP and HTTPS Git URLs before
  invoking Git. Use a Git credential helper for private repositories.
  Internal HTTP sources remain supported.
- Redact URL credentials and potentially sensitive URL paths, queries, and
  fragments from progress and error output. SSH transport retains the user
  name needed for authentication.

### CLI and workspaces

- Stream Apply, Doctor, and workspace operation progress to the terminal by
  default. Use `--gui` for the full-screen progress view or `--console` to
  select terminal output explicitly. JSON and quiet modes remain available.
- Workspace loading exports `AGENTENV_WORKSPACE_NAME` as the project name,
  with an ID fallback, and adds `AGENTENV_WORKSPACE_CONFIG`,
  `AGENTENV_WORKSPACE_CONFIG_PATH`, and `AGENTENV_WORKSPACE_CODE_PATH`.
  The paths are absolute. These variables are reserved for workspace loading.
- Include OpenAI plugin hooks in the configuration catalog. Fix Windows
  test compilation when warnings are treated as errors.

### Migration

Review existing Marketplace entries before applying with 2.2. Explicitly set
`agentenv: true` for sources that provide AgentEnv profiles. Set
`trusted: true` only where automatic defaults are intended. Review and save
profile and item selections in Config. Preview with `agentenv apply --dry-run`,
apply the configuration, then run `agentenv doctor`. Existing V1 configurations still require
the migration described in the 2.0 notes.

## 2.1 – AgentEnv release

The 2.1 release ships AgentEnv 2.1.0. It continues to use the `uae@v2` configuration contract and JSON and workspace schema version `2.0.0`. V1 configurations still require migration as described in the 2.0 notes below.

### Marketplace configuration

- Run `agentenv config --marketplace DIR` to edit `.agentenv/marketplace.yaml` and its profiles in a dedicated two-tab editor. Configure profile paths, information, agent files, command rules, and AI and Git hooks.
- Move Marketplace-wide `.agentenv/agents/<agent-id>/` files and shared profile `AGENTS.md` snippets to `agents/<agent-id>/` beside the relevant `profile.yaml`. Use a forced profile for shared defaults. Apply merges settings from forced and root-selected profiles before project settings, and reports skipped path-only settings.
- Edit catalog and profile values inline, use a multiline editor for the profile description, and reorder profiles, command rules, and hooks. The editor keeps changes in a draft, detects external edits before saving, and preserves files when a profile declaration is removed.
- Skip AgentEnv profile discovery when a Marketplace contains no `.agentenv/marketplace.yaml`. Doctor reports the omission, and native plugin integration can continue.

### Native hooks and command rules

- Configure selected Codex and Claude Code hooks from the same project selections. Apply writes Codex hook definitions and matching trust state to `.codex/` and merges Claude hook groups into both the target `.claude/settings.json` and the managed Claude home. Native workspace trust and managed policy still apply.
- Validate managed hook configuration before launch, reconcile only owned entries, and surface unsupported mappings or drift in Apply and Doctor.
- Wrap long command rules and hook commands while editing a single logical line. Manage Marketplace profile rules in the Marketplace editor and keep optional-rule approval in the project editor.

### Workspace and progress

- Open the full workspace selector from `agentenv workspace` and `agentenv workspace load` even when only one workspace is available. The active workspace appears above a blank separator and the remaining workspaces. Enter confirms loading. Scripts can load directly by supplying a directory or ID.
- Show process phases and substeps for Apply, Doctor, Workspace Load, and Workspace Cleanup. The activity log uses an aligned status column and updates running rows in place to show success, warnings or errors. Up/Down scrolls the log, and completed process views and reports for Workspace Unload and Upgrade close on Enter.
- Apply Single Repository and local Dual Repository projects without Git. Git exclusions and hooks are skipped with a warning while other files and agent settings are configured.

### Source refresh and TUI

- Browse cached Marketplace and skill metadata in the project editor. Refresh on demand with F11 or Ctrl+R and see the last successful refresh time in the footer.
- Refresh configured sources before Apply. Use a verified local source or an existing native Marketplace registration where applicable if a fetch fails. Apply stops before modifying the checkout if a required source is missing.
- Share navigation, browsers, and input controls across the project and Marketplace editors. Keep an extra space in content-sized table columns and let the last column fill the available width.

### TUI refinements

- Use the same header and footer across views. Show operation status beside the version, workspace and config IDs in the footer, and mark modified configs explicitly.
- Show the metadata refresh time as `Updated:` and place `F11 Refresh Metadata` at the right edge. Ctrl+R remains available without appearing in the legend.
- Save with F2 or Ctrl+S without leaving the editor. Show Add and Delete only when available, support Ctrl+A and Ctrl+D, and underline the shortcut letters in the legend. F10 and Ctrl+C remain available for exit.
- Prepopulate refresh phases, separate Marketplace and skill updates, and log each source by name. Keep the progress indicator on its own full-width row with spacing below the panels.
- Show workspace names with IDs below in the selector. Display layout, resolved paths, repository details, documentation settings, agents and configured paths in the scrollable details panel. Exit the selector with Esc.
- Add the `git-commit` and `security-review` development skills and document build, verification, design and commit practices in `AGENTS.md`.

### Fixes

- Keep process-log scrolling independent of menu navigation. Follow log markers to highlight the corresponding phase and substep, including diagnostic failures.
- Use the project name in Apply, falling back to the ID when the name is missing or blank.
- Apply command rules from path-selected profiles at project root and report the activation as INFO. Optional root-selected allows still require explicit approval.
- Preserve the Marketplace editor draft after saving so further edits can be saved without reopening it.
- Render progress below the activity and navigation panels in both process views and metadata refresh.

## 2.0 – AgentEnv release

AgentEnv 2.0 introduces the `uae@v2` project contract, flexible repository layouts, and portable command rules for Codex and Claude Code.

### Breaking changes and migration

**AgentEnv 2.0 is incompatible with V1 configurations.** It rejects `uae@v1` manifests, selections, and Marketplace profiles. Existing V1 projects must be migrated before using 2.0. Updating the executable alone does not migrate a project.

AgentEnv JSON output now reports `schemaVersion: 2.0.0`. Existing local workspace state with schema `1.0.0` is upgraded on the next apply.

Rename Marketplace catalogs from `.agentenv/config.yaml` to `.agentenv/marketplace.yaml`. AgentEnv loads the new filename for profile discovery, configuration previews, and Marketplace skills.

- Place the project manifest at `.agentenv/project.yaml` and use `apiVersion: uae@v2`. Review the V2 manifest structure, including project-wide plugins and environment variables.
- Update the saved selections and the Marketplace catalogs and profiles used by the project to the V2 contract. Move private instruction templates from `instructions/` to `.agentenv/agents/codex/AGENTS.md` and `.agentenv/agents/claude-code/CLAUDE.md` as appropriate.
- Agent homes now live under the project configuration directory in `.agents/codex/` and `.agents/claude/`. Existing V1 home data remains at its previous location.

Back up the configuration and selections first. Review the [V2 configuration guide](README.md#configure-agentenvprojectyaml), run `agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR --dry-run` for a Dual project, then apply and run `agentenv doctor`. For a Single project, apply from its Git root without `--target`.

### Repository layouts and specifications

- Choose Single Repository to share one root for configuration, code, and specifications. Dual Repository remains the default and supports separate configuration and code checkouts.
- Choose whether specifications, Arc42, and ADRs live in the configuration or code checkout of a Dual project. OpenSpec and Spec Kit use fixed locations. Existing V2 projects default to Dual with specifications in Config.
- Move specification and documentation trees between existing Dual checkouts through a reviewed preview and confirmation. AgentEnv checks the worktrees, preserves recoverable data, and updates managed links and exclusions. Repository consolidation and Git history remain manual.
- Apply, dry-run, doctor, and agent startup use the resolved layout and specification root. Workspace bindings detect inconsistent layouts or locations.

### Agent configuration and guidance

- Share one managed home per agent across project paths. Startup selects the invocation path's environment variables and skills while launching the agent from the checkout root.
- Provide agent-specific instruction templates at the root or under `paths/<project-path>/` in each agent's configuration directory. Apply adds profile guidance and skill-scope instructions to the generated files.
- Merge project-native Codex and Claude settings after Marketplace defaults. Preserve unrelated settings and validate edits in the configuration interface.

### Portable command rules

- Declare `project.commandRules` in the project manifest or `commandRules` in a Marketplace profile. Rules support `allow`, `ask`, and `deny`, optional agent filters, and an optional justification. Omitting the filter applies a rule to all configured agents.
- Rules use literal command prefixes with an optional trailing `*`. Validation rejects unsupported shell syntax and `project.paths[].commandRules`.
- Edit project rules in **Path Configuration → / (global) → Command Rules**. Add, edit, or remove rules and configure their decisions and agents. Profile rules appear under **Profiles → Hooks / Command Rules**.
- Forced and selected profiles contribute rules. Root-selected optional-profile `allow` rules require explicit per-rule approval in the configuration editor. Changed approved rules require new approval. Optional `ask` and `deny` rules apply without approval. Path-selected rules apply at root without separate approval and are reported as INFO.
- For each agent and normalized prefix, the most restrictive decision wins. Apply merges Claude Code rules into native permissions using Bash on macOS and Linux or PowerShell on Windows. Codex receives `allow`, `prompt`, and `forbidden` prefix rules in `rules/agentenv-managed.rules`.
- Reconciliation removes stale AgentEnv-owned permissions and preserves unrelated native entries and Codex `default.rules`. Dry-run previews changes and skipped rules. Doctor reports output drift.
- Native agents determine matching. Command rules are conventions, and Codex rules are experimental and govern requests outside its sandbox. See the [command rules guide](README.md#command-rules) for examples.
- The native Codex read-only and workspace sandbox profiles passed on macOS. Other hosts and Claude Code PowerShell matching on Windows still need native verification.

### Configuration and workspace experience

- Reorganize Project Settings around Information, Repository, Specification, Agents, and Environment variables. Layout becomes read-only after the first save.
- Browse paths relative to the resolved target, with the absolute resolved location shown for information. Improve profile and skill details, scrolling, and scrollbars.
- Align tables to their contents, use the remaining width for the last column, and present environment variables and specification locations in clearer tables.
- Edit agent instructions and native settings in the configuration interface. Validate settings drafts before saving and merge project settings after Marketplace defaults.
- Use a 40-character navigation column across configuration tabs. Open profile and plugin hooks from their lists to view hook details. Global and path skills share a table with scope markers.
- Show neutral gray scrollbars in all focus states and use portable forward slashes for relative paths displayed and saved by the directory browser.
- Run Linux and Windows validation for development pushes. The full platform build matrix remains available for releases.

## 1.4 – AgentEnv release

Version 1.4 improves the configuration editor, Marketplace metadata, console reports, and CI builds.

### Console output

- Add a TUI-inspired header with the version and a right-aligned cyan operation name, a step log, and a tailored summary to CLI operations.
- Size separator lines to the terminal width, with a fallback for redirected output.
- Show relevant results for config, apply and preview, doctor, workspace load, unload and cleanup, and agent start.
- Update the POSIX and PowerShell installers and upgrades with the same format, including version, commit and binary location.
- Present errors with operation context and corrective guidance.
- Preserve machine-readable JSON and shell integration output, and respect quiet and color settings.

### Configuration interface

- Consolidate Project Settings into a form with inline editing and directory browsing. Keep the local repository target in sync with its source without checking it out again.
- Simplify Path Configuration with an expandable tree, compact skill details, and clearer profile and plugin information.
- Align tab, panel, header, footer, and dialog styling. Highlight active entries and tabs consistently and redraw when the terminal is resized.
- Reserve a stable 14-line Marketplace details panel and keep catalog artefacts informational.

### Project YAML and Marketplace discovery

- Indent YAML sequences by two additional spaces and write Marketplace `artefacts` as a list of discovered kinds, such as `[agents, plugins, skills]`.
- Omit unresolved or absent artefact kinds. Keep native plugin registration and AgentEnv integration controlled by their respective settings.

### Builds and releases

- Run formatting, Clippy, tests, and a Linux x64 build for development pushes. Pull requests targeting `main` and pushes to `main` run the broader platform matrix.
- Share CI steps across workflows and publish release assets from the successful `main` build for the tagged commit.

## 1.3 – AgentEnv release

Version 1.3 improves Marketplace metadata and makes profile and plugin configuration easier to inspect.

### Marketplace profiles

- Show activation as Req or Opt and display profile tags in the Marketplace table.
- Support multiple tags in profile YAML while retaining support for a single tag and legacy categories.
- Show profile IDs, descriptions, tags, activation and hooks in separate sections of Path Configuration.

### Plugin details and configuration

- Show plugin descriptions, versions, owners and licenses when available.
- List registered AI hooks below plugin details as read-only information, with keyboard navigation for long lists.
- Display the project ID in the Config footer, falling back to the configuration directory name when the ID is empty.

## 1.2 – AgentEnv release

Version 1.2 improves interactive configuration, Marketplace discovery, and local repository handling.

### Configuration and navigation

- Navigate configuration pages and columns with the arrow keys. Child menus reset their selection when the parent changes.
- Save without leaving the editor with F2, create and delete entries with F7/F8 or a/x, and open the exit menu with F10 or Ctrl+C.
- Show configuration changes in the footer and display validation errors with field details and corrective guidance.
- Rename Project Paths to Path Configuration. Show global plugin selection only at the root and separate global and path skills.
- Improve skill table alignment and layout, and show Marketplace profiles and artefacts directly after loading.

### Marketplaces and repositories

- Discover Marketplace skills and plugins in the configuration editor, and resolve Marketplace skills during Apply.
- Canonicalize Marketplace paths before catalog discovery to fix missing profiles with macOS temporary directory aliases.
- Use the configured local repository directory directly as the target and validate it by path. Git-backed sources still support cloning.

### Specifications

- Use `adr` and `docs/adr` as the default specification entry and directory. Existing `adrs` entries remain readable.
- Keep the specification path in sync when switching frameworks.
- Create Arc42 and ADR directories only when their respective entries are enabled.

## 1.1 – AgentEnv release

Version 1.1 refines Marketplace profile support, workspace loading, build identification, and the interactive terminal experience. It also streamlines releases by reusing the successful build for the same commit.

### Marketplace profiles and workspace loading

- Support explicit Marketplace IDs and display names, with the name optional and defaulting to the ID.
- Parse profile declarations with stable IDs and file paths, and accept the current profile schema including `apiVersion` and `tags`.
- Allow `agentenv workspace load` to load the workspace associated with a supplied directory or the current directory. If no workspace matches, open the workspace selector, including when there are no known workspaces.

### Builds and releases

- Include the short source revision in `agentenv --version`; release builds embed the commit SHA during compilation.
- Reuse the successful build artifact for the same commit when creating a tagged release, avoiding a duplicate build run.

### Interactive terminal interface

- Show live file and link reconciliation activity during `agentenv apply`.
- Align the Apply screen with the Config interface, including consistent headers and footers, clearer tab content spacing, and a compact progress bar.
- Use a consistent 30/70 layout for operation progress panes.

### Product capabilities

AgentEnv uses the `agentenv` CLI and environment-variable prefix, the `.agentenv/` Marketplace and project metadata directory, and `~/.agentenv/` for machine-local workspace state and isolated agent homes. The configuration contract was introduced with the 1.0 release and has no compatibility aliases for earlier names or paths.

### Project configuration and sources

- Define agents, repository sources, Marketplaces, plugins, skills, environment variables, specification directories, and project paths in the versioned project manifest.
- Load configuration from local directories, Git remotes, and GitHub repositories, with optional refs for Git-backed sources.
- Scope profiles, skills, and environment variables to the repository root or configured project paths.

### Agent configuration and guidance

- Distribute native plugins and their bundled MCP servers, skills, and hooks, plus agent-specific Codex and Claude Code defaults.
- Bundle conventions, instructions, assets, and optional or forced policy profiles in Marketplaces.
- Install private instruction templates and standalone skills at the repository root or selected project paths.
- Configure native AI hooks and repository-wide Git hooks, including worktree-specific Git hook paths.

### Workspace setup and lifecycle

- Prepare or clone a code checkout, preview changes with `--dry-run`, and reconcile managed files with `agentenv apply`.
- Track ownership and detect conflicts so project-owned or locally modified files are preserved.
- Inspect installation and configuration drift with `agentenv doctor`.
- Register, select, load, unload, inspect, and clean up local workspaces.

### Project environment and launch

- Keep Codex and Claude Code settings in separate project-isolated managed homes.
- Apply project-wide and path-specific environment variables and launch the native agent with `agentenv start`.
- Integrate with Bash, Zsh, and PowerShell for shell directory and environment loading.

### Interfaces and platforms

- Provide full-screen terminal interfaces for configuration, apply, diagnosis, and workspace operations, plus machine-readable JSON output.
- Install and upgrade on macOS, Linux, and Windows.
