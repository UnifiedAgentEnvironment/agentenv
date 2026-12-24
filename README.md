# agentenv

[![Build AgentEnv](https://github.com/UnifiedAgentEnvironment/agentenv/actions/workflows/build.yml/badge.svg?branch=main&event=push)](https://github.com/UnifiedAgentEnvironment/agentenv/actions/workflows/build.yml)
[![Release AgentEnv](https://github.com/UnifiedAgentEnvironment/agentenv/actions/workflows/release.yml/badge.svg?event=release)](https://github.com/UnifiedAgentEnvironment/agentenv/actions/workflows/release.yml)

**Version:** 3.0.0 · In preparation

**Breaking change in 3.0.0** Existing workspaces require a storage migration.
See the [unreleased notes](RELEASE-NOTES.md#300--unreleased) and run
`agentenv workspace migrate --dry-run` to review it.

**Breaking change** AgentEnv 2.0 does not support V1 configurations. Follow the [V1 migration guide](#migrating-from-v1) before applying an existing project.

AgentEnv distributes a complete, project-specific configuration and starts Codex or Claude Code inside the resulting workspace. It brings agent settings, MCP servers, plugins, skills, instructions, environment variables, and Git behavior together from a project manifest, declared Marketplaces, and a code checkout. Apply tracks the files it manages so later runs can reconcile configuration changes safely.

![AgentEnv project configuration and managed workspace flow](assets/agentenv-architecture.svg)

![AgentEnv commands and interactive terminal views](assets/agentenv-workflow.svg)

## What AgentEnv manages

AgentEnv covers the project setup and runtime around a coding agent. The features fall into five related groups:

### 1. Project definition and configuration sources

- A versioned `.agentenv/project.yaml` declares Codex, Claude Code, or both; the code repository; Marketplaces; plugins; skills; environment variables; specification directories; and project paths.
- Project configuration can live separately from the code checkout. Sources may be local directories, Git remotes, or GitHub repositories, with optional refs for Git-backed sources.
- Project paths let teams scope skills, profiles, and environment variables to parts of a repository.
- OpenSpec and Spec Kit project structures can be connected to the workspace.

### 2. Shared agent configuration and project guidance

- Marketplaces distribute native plugins, including their bundled MCP servers, skills, and hooks, plus agent-specific defaults for Codex and Claude Code.
- AgentEnv profiles bundle conventions, instructions, assets, and optional or forced settings. Trusted Marketplaces can activate forced profiles at root. Other profiles and their items require project selections.
- The shared private Markdown template becomes one managed `AGENTS.md` per scope for both Codex and Claude Code. Standalone skills can be sourced from local or Git repositories and installed at the repository root or a configured path.

### 3. Workspace setup and configuration reconciliation

- `agentenv apply` prepares an existing checkout or clones a repository into a target directory, then installs selected configuration. `--dry-run` previews changes.
- AgentEnv records ownership of managed files, links, skills, and hook configuration. It updates or removes only content it can verify as managed and stops when a destination conflicts with project-owned or modified content.
- AgentEnv records managed paths in Git's local `info/exclude`, keeping them out of normal repository status. Selected Git hooks use a worktree-specific `core.hooksPath`; AI hooks are written to the supported native agent configuration.
- `agentenv doctor` checks installation and configuration drift. Re-running `apply` reconciles changes from the project manifest and declared sources.

### 4. Project environment and agent launch

- Codex and Claude Code use isolated runtime homes and load generated settings from the target checkout.
- Project-wide and path-specific environment variables are applied when a workspace is loaded or an agent is started from a configured path.
- `agentenv start codex` and `agentenv start claude` launch the native CLI with the selected workspace, isolated home, and applicable project environment.
- The workspace selector can register, inspect, load, unload, and clean up local workspaces. Shell integration supports Bash, Zsh, and PowerShell so loading a workspace can also change the current shell directory and environment.

### 5. Configuration and operations interface

- Full-screen terminal views support configuration, apply, diagnosis, workspace selection, and cleanup. JSON output supports scripts and other tools.
- Installers and the `upgrade` command support macOS, Linux, and Windows.

AgentEnv manages configuration and local policy hooks; it does not create an operating-system sandbox or replace native trust prompts and server-side Git protections.

## Install or upgrade AgentEnv

The installers fetch the latest published [AgentEnv release](https://github.com/UnifiedAgentEnvironment/agentenv/releases/latest) by default. Run the same command again to update. Pass a published tag to install that release instead. New release tags use `MAJOR.MINOR.PATCH` without a `v` prefix. Older tags such as `2.4` remain available.

On macOS or Linux, run the POSIX installer from any shell:

```sh
curl -fL https://github.com/UnifiedAgentEnvironment/agentenv/releases/latest/download/install.sh -o install.sh
sh install.sh
sh install.sh 2.4
```

It installs to `~/.local/bin/agentenv` by default. Use `--install-dir DIR` or `AGENTENV_INSTALL_DIR` to choose another location. For bash or zsh, the installer adds `PATH` and workspace shell integration to the current user's profile if that integration is not already present. Open a new terminal afterward. Use `--no-shell-integration` to leave the profile unchanged.

On Windows, run the PowerShell installer (also usable from PowerShell 7 on macOS and Linux):

```powershell
Invoke-WebRequest https://github.com/UnifiedAgentEnvironment/agentenv/releases/latest/download/install.ps1 -OutFile install.ps1
./install.ps1
./install.ps1 2.4
```

Use `-InstallDir DIR` to choose another location. On Windows the default is `%LOCALAPPDATA%\Programs\agentenv\bin`, which the installer adds to the user's `PATH`. It also adds workspace integration to the current user's PowerShell profile unless it already exists; use `-NoShellIntegration` to skip that change. From another Windows shell, invoke the script through `powershell -File install.ps1` or `pwsh -File install.ps1`.

After the first installation, upgrade from any directory:

```text
agentenv upgrade
agentenv upgrade --tag 2.4
```

`upgrade` uses the installer embedded in the current binary and keeps that binary's installation directory. On Windows it starts the installer in a separate process, which replaces `agentenv.exe` after the current process exits. The installer then checks registered workspaces with the new binary and asks before migrating and reapplying them. Declining leaves the workspaces unchanged. Noninteractive and quiet upgrades do not approve migrations.

Use `agentenv workspace migrate --dry-run` to inspect pending migrations. Run
`agentenv workspace migrate` to approve them later, or pass a configuration directory to select one workspace. For scripts, `--yes` explicitly approves the migration. An interrupted migration can be retried with the same command. An upgrade from a version whose bundled installer predates this feature requires running the new command manually once.

The installer verifies the release's SHA-256 sidecar and runs the downloaded binary's version command before replacing an existing installation. Public releases need no GitHub credentials. For private releases, obtain the scripts from an authenticated checkout and set `GH_TOKEN` or `GITHUB_TOKEN`; the POSIX installer also needs `jq` or `python3` to read private release metadata. Each release must contain a binary named `agentenv-<Rust target>` (with `.exe` on Windows) and a matching `.sha256` file. Tag pushes publish these assets and the installers through the release workflow.

## Configure and apply a project

1. Run `agentenv config PROJECT_CONFIG_DIR` to create or edit `.agentenv/project.yaml`; this works in a new empty directory. Without a manifest, config starts from defaults and prepares the private project directories. Its three tabs are **Project Settings** (Information, Repository, Specification, Agents, Environment variables), **Marketplaces**, and **Path Configuration**. Repository is available for Dual projects. It indexes configured Marketplaces and offers to prepare the selected repository checkout so project paths can be browsed locally. On finish, choose **Save and apply**, **Save only**, **Exit without saving**, or **Continue editing**. Pass `--target DIR` to preselect a checkout.
2. Run `agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR --dry-run` to preview managed changes against an existing checkout.
3. Run `agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR` to reconcile the configuration or clone its repository into an empty target. Re-run apply after changing configuration or to repair missing managed files. Apply stops if a managed destination was modified or replaced by an unowned file.
4. Run `agentenv doctor` to check configuration and workspace drift.

In **Project Settings → Agents**, the table lists supported agents and their activation state. Expand an agent to toggle **Activate** or edit **Settings** in the multiline editor. Shared instructions are under **Path Configuration → / (global) → Instructions**. Each configured path has its own **Instructions** editor directly after **Relative Path**. Use Shift+Up/Down to scroll the preview. Esc returns to the preview and keeps the draft for this session. F2 or a save option in the exit dialog writes the changes to the config checkout. **Exit without Saving** discards the drafts. Renaming a path copies its instructions to the new location when no template exists there. Removing or renaming a path preserves the old template in the configuration repository for review.

Apply (including previews), Doctor, Workspace Load, Workspace Unload, and Workspace Cleanup stream progress to the normal terminal by default. The AgentEnv header is followed by scrollable output. While the command runs, the current `Step x/y: Phase › Task` and progress bar stay above the footer separator, with space between the log and the progress display. The output stays in terminal history when the command finishes.

Use `--gui` to open the full-screen progress view with Up/Down scrolling and Enter to close. Use `--console` to select the scrollable terminal output explicitly. Redirected output uses plain lines without a fixed footer. The workspace selector, directory browser, and configuration editors use the TUI. A process refreshes metadata in its current view. Console activity uses aligned `[STEP]`, `[INFO]`, `[WARN]`, and `[ERROR]` markers. Main steps are separated by a blank line and appear bold on color-enabled terminals. Substeps use `[INFO]`. The footer has a brand-colored separator and a progress bar aligned with the current step, showing the percentage of completed work, rounded down.

`--json` returns machine-readable AgentEnv output with `schemaVersion: 2.0.0`, including errors. `--quiet` suppresses progress and results. Config requires an interactive terminal. Workspace loading applies configuration before writing shell commands to stdout. Selection, progress, and completion messages for shell load and unload use stderr. Interactive reports for upgrade wait for Enter. On Windows, interactive upgrade shows its report in the installer's own console.

The activity log shows `WORK`, `DONE`, `WARN`, `ERROR`, and `INFO` in a fixed status column. A running step updates its original row when it finishes. Wrapped details, including the cause and next steps for a failed operation, align below the message.

A teammate with a fresh machine can run `agentenv apply PROJECT_CONFIG_DIR --target PROJECT_REPOSITORY_DIR` after checking out the private project. This registers and prepares a code checkout using the profile selections committed in `PROJECT_CONFIG_DIR/.agentenv/selections.yaml`; it does not ask the teammate to select profiles. Without `--target`, an interactive apply from an unregistered private project opens the checkout directory browser. Commit the private selection file to share the project lead's choices.

Project MCP definitions are configured globally under Path Configuration.
Marketplace profiles may supply their own `mcpServers` and are selected using
the saved trust-based choices. Plugin servers can be enabled individually.
Use `<AGENTENV_CONFIG_PATH>` and `<AGENTENV_CODE_PATH>` for repository paths.

Apply expands `<AGENTENV_CONFIG_PATH>` to the canonical configuration
repository path and `<AGENTENV_CODE_PATH>` to the canonical code checkout
path. Single Repository uses the same path for both. Expansion applies to
managed `.md`, `.json` and `.toml` outputs, including JSON and TOML keys.
JSON and TOML paths are escaped for their format. Source files stay unchanged,
and `apply --dry-run` plans the same rendered content without writing it.
Other placeholders and environment variables remain unchanged.

AgentEnv generates isolated native home defaults automatically. Native
settings files under `.agentenv/agents/<agent-id>/` are legacy inputs and
are no longer applied. Review and remove them after migrating MCP definitions.

`agentenv doctor` includes the available agents' native doctor reports for troubleshooting. Their results are informational.

Run `agentenv workspace` to open the full-screen workspace selector. Use Up/Down to navigate available workspaces, Enter to load the selected workspace, and Esc to exit without loading. This changes the current shell directory when shell integration is enabled. Run `agentenv workspace cleanup --dry-run` to preview stale registrations, then `agentenv workspace cleanup` to remove registrations whose private project or checkout no longer exists. Cleanup removes only machine-local workspace registrations; it leaves code checkouts, private projects, and agent homes untouched.

AgentEnv uses `PROJECT_CONFIG_DIR/.agentenv/.homedirs/codex/` as `CODEX_HOME` and `PROJECT_CONFIG_DIR/.agentenv/.homedirs/claude/` as `CLAUDE_CONFIG_DIR` for native runtime data. AgentEnv writes generated project settings and plugin registrations to the target checkout's `.codex/config.toml` and `.claude/settings.json`. Codex rules live in the target's `.codex/rules/`. AgentEnv keeps ownership records in `.agentenv/.states/` under the configuration directory. Both runtime directories are excluded locally from Git.

Codex loads project settings only for trusted projects. AgentEnv manages trust, sandbox and approval settings in the isolated Codex home. It also manages permission and sandbox defaults in the isolated Claude home. Legacy native settings are backed up before managed defaults are written. Apply also moves legacy `.agenthome/` and `.agentenv-state/` directories under `.agentenv/`, preserving runtime data and updating recorded cache paths. Use `agentenv apply --dry-run` to preview changes.

The previous `.agents/codex/` and `.agents/claude/` runtime homes are no
longer used or migrated. Apply creates runtime homes under `.agentenv/.homedirs/` and
registers the configured plugins in the target checkout. Existing credentials and native data remain
at their previous locations. AgentEnv leaves `.agents/skills/` and native
Marketplace metadata in place.

Running `agentenv` without arguments displays the grouped command help.

## Migrating from V1

AgentEnv 2.0 cannot load V1 configurations using `uae@v1`. Back up the project configuration and migrate it before applying with 2.0. Move the manifest to `.agentenv/project.yaml` and update its structure to the V2 format shown below. Set `apiVersion: uae@v2` in the manifest, saved selections, and the Marketplace catalogs and profiles it uses. Move shared private instruction templates to `.agentenv/agents/AGENTS.md`. Review and consolidate old agent-specific instructions first. Review local paths relative to the config root. Run apply with `--dry-run`, then apply and doctor. Apply prepares fresh V2 agent homes. Previous V1 agent data remains at its original location under the user home.

## Project layout and specification location

Under **Project Settings → Information**, **Project Layout** defaults to **Dual Repository**. Choose **Single Repository** before the first save to make the config directory the target. For a single repository, run `agentenv apply PROJECT_CONFIG_DIR`. The code, configuration, and specification share that root, and the two placeholders expand to the same canonical path. The layout is read-only after saving. Single Repository projects and Dual Repository projects with a `local` source can use directories without Git. Apply warns and skips Git exclusions and Git hooks there while configuring the remaining files and agent settings.

For Dual Repository, set the source and target under **Repository**. **Specification → Specification Location** defaults to **Config** and can be set to **Code**. Arc42, ADR and Project paths are selected under the specification root. Project defaults to `docs/project` and is enabled for existing projects unless disabled. Spec-Driven offers **None**, **openspec**, and **spec-kit**. Its path is fixed to `openspec/` or `specs/`, with Spec Kit also using `.specify/` for tool metadata. `agentenv --json apply --dry-run` reports the layout and the planned work. Once applied, `doctor` checks the recorded layout, location, and target.

To change the location of an applied Dual Repository workspace, save or discard any other edits first. Commit or put aside pending tracked and untracked changes in both checkouts. Select the other **Specification Location**, scroll through the preview, and confirm the move. AgentEnv moves only the enabled specification and documentation trees and updates their links, local exclusions, manifest location, and registration. Review the content before putting it in the code repository. The Git index and history remain under the team's control. When moving Code to Config, review and stage the indicated code-side deletions before ordinary apply or doctor.

If a relocation reports a recovery record, stop working in both checkouts and retain the listed source backup and destination stage. The record lists ordered rename, projection, and metadata operations, the number completed, and any in-flight operation. Review and reverse completed effects in reverse order, verifying both endpoints of any in-flight operation and restoring original files, links, exclusions, and workspace state from the record. After reviewing the restored state, move the recovery record aside and run `doctor`. Keep the backups until the checks pass. If the record shows the relocation committed successfully, verify the new state and finish removing the recorded staging directories. On other machines with an old registration, review and retire old managed links and their exclusively owned exclusions before accepting the migrated files and establishing the new local registration.

A repository topology change is a manual migration. Start from clean checkouts and back up the manifest, ignored content, workspace record, and local exclusions. Move the relevant files and manage any repository or history merge separately. Retire only old managed artifacts that match their records, then register the prepared checkout under its new layout and verify with apply dry-run and doctor.

## Configure `.agentenv/project.yaml`

`agentenv config PROJECT_CONFIG_DIR` prepares a `skills/` directory and saves a starting manifest and the selected specification directories for a new project. A project can select plugins for the whole checkout and standalone skills for the root or individual paths:

The runnable demo is in [`examples/demo/config-repo`](examples/demo/config-repo); [`project-full.example.yaml`](examples/demo/project-full.example.yaml) shows all manifest sections and scoped profiles.

```yaml
apiVersion: uae@v2
projectLayout: dual
specificationLocation: config
id: example
name: Example
version: 2.0.0
environmentVariables:
  - key: DISABLE_TELEMETRY
    value: 1
specification:
  - arc42: true
    path: docs/arc42
  - adr: true
    path: docs/adr
  - spec-driven: true
    framework: openspec
marketplaces:
  - type: github
    source: organization/marketplace
    agentenv: true
    trusted: true
    plugins: true
    artefacts: [agents, plugins, skills]
plugins:
  - id: shared-tools@marketplace-name
project:
  repository:
    type: github
    source: organization/example
  profiles:
    - id: base@marketplace-name
  skills:
    - type: local
      source: ./skills
      name: project-context
  paths:
    - path: frontend
      profiles:
        - id: react@marketplace-name
      skills:
        - type: github
          source: owner/skills
          name: frontend-workflow
```

`project.repository.type`, `marketplaces[].type`, `project.skills[].type`, and `project.paths[].skills[].type` accept `github`, `remote`, or `local`:

| Type | Source | Example |
| --- | --- | --- |
| `github` | GitHub `owner/repo` shorthand | `owner/skills` |
| `remote` | Git URL, including HTTPS or SSH syntax | `https://host/owner/repo.git`, `git@host:owner/repo.git` |
| `local` | Directory path, absolute or relative to the project configuration root | `./skills`, `/srv/marketplace` |

SSH remotes use the machine's Git and SSH configuration. Git-backed repositories and marketplaces can select a branch, tag, or commit with `ref`; marketplaces can also set `sparse`. A local repository or marketplace cannot set `ref`. A skill's `name` must match the name in its `SKILL.md` frontmatter. To activate shared forced profiles automatically, configure a reviewed Marketplace with `agentenv: true` and `trusted: true`.

When saving from the configuration UI, `artefacts` records the catalog kinds found in the resolved Marketplace (`agents`, `plugins`, `mcp`, `skills`). Unresolved or absent kinds are omitted. The `agentenv` and `plugins` switches still control profile and native plugin integration.

## Edit a Marketplace

Run `agentenv config --marketplace DIR` to edit an existing Marketplace's `DIR/.agentenv/marketplace.yaml` and its profiles. This mode is independent of project configuration and cannot be combined with a project directory or `--target`.

**Marketplace Settings → Information** edits the catalog ID and name. **Profiles** shows a summary for each declaration and expands into Information, Relative Path, Agents, Command Rules, and Hooks. The directory browser is bounded to the directory containing `marketplace.yaml`. Profiles with agents need a subdirectory. New directories are created immediately. Agent activation controls the presence of that profile's instruction and settings files. Applying an edit to an inactive agent's file activates it in the draft. It leaves project agent activation, hooks, and rules unchanged.

Use Tab to switch pages, arrow keys and Enter to navigate, and Esc or Left to return. The profile tree stays visible while editing. Select **+ Add Profile** below the profile list to add a profile. Marketplace and profile values are edited inline, while Description opens a multiline editor below the information. Activation opens a full-panel selection. Select an agent in the tree to edit its fields and files in the right pane. F7 or Ctrl+A adds entries, and F8 or Ctrl+D removes them when available. F5 and F6 reorder profiles, command rules, or hooks. Hooks are grouped by type, and reordering stays within each group. A new hook's AI or GIT type is selected before editing and cannot be changed later. Enter opens a field or agent file for editing, Space toggles a checkbox, and F2 applies a file edit to the draft. Shift+Up/Down scrolls the preview.

F2 or Ctrl+S saves the Marketplace and keeps the editor open. F10 or Ctrl+C opens the Marketplace Config exit dialog with Save & Exit, Exit without Saving, and Continue Editing. Valid pending text and file edits are applied to the draft before the dialog. The editor validates the draft and checks for external changes before writing. Removing a declaration keeps its files. Changing an existing ID warns about project references, which remain unchanged. Editing YAML may reformat it and remove comments in the edited file. Unedited YAML files retain their original bytes.

## Command rules

Declare portable shell-command prefixes under `project.commandRules` or in a Marketplace profile.
In `agentenv config`, open **Path Configuration → / (global) → Command Rules**.
Use `a` to add, Enter to edit, and `x` to remove a project rule. The editor
offers the command, decision, agents, and optional justification. Save the rule
to return to the list, then save the configuration with F2. Profile rules are edited in `agentenv config --marketplace DIR` under **Profiles → Command Rules**. Project users select profile rules in the project editor.

```yaml
project:
  commandRules:
    - command: npm run test *
      decision: allow
    - command: git push *
      decision: deny
      justification: Pushes go through the review workflow.
    - command: git merge
      decision: ask
      agents: [claude-code]
```

Rules accept literal tokens and an optional trailing `*`. AgentEnv chooses the most restrictive decision for each prefix and agent. Every profile rule requires a saved matching selection. Config initially selects all eligible rules for trusted Marketplaces and leaves untrusted sources unselected. Path-selected rules are registered at project root and apply across the project. AgentEnv reports their root activation as INFO.

Use `agentenv apply --dry-run` to preview changes and skipped rules, then `agentenv apply` to reconcile the target's native settings. `agentenv doctor` checks the resulting output for drift. Claude permissions are merged with native settings. Codex rules live in `.codex/rules/agentenv-managed.rules` and leave `default.rules` untouched.

Native agents determine command matching. Codex rules are experimental and govern requests outside its sandbox. See the [Codex rules reference](https://developers.openai.com/codex/rules/) and [Claude permissions reference](https://code.claude.com/docs/en/permissions).

## Conformance profiles and policy hooks

Set `agentenv: true` on a Marketplace entry to load its `.agentenv/marketplace.yaml`. Its named technology profiles act as conformance profiles: a central or project team can bundle conventions and hook-based checks. This works with local, GitHub, and remote Git marketplaces; the same entry can still provide native agent plugins. AgentEnv expects this layout at the Marketplace repository root:

```text
.agentenv/
  marketplace.yaml
  profiles/
    java/
      profile.yaml
      instructions.md
      agents/
        codex/
        claude-code/
      scripts/
        session-context.sh
        verify.sh
```

For a Marketplace containing profiles but no agent plugins, also set `plugins: false`. Plugin registration remains enabled by default, and at least one of `agentenv` or `plugins` must be enabled. If a source has no `.agentenv/marketplace.yaml`, Apply skips profile loading and Doctor reports the omission. Native plugin registration can still proceed. An organization-wide configuration can use a Marketplace with `agentenv: true` and `trusted: true`. Its forced profiles apply at root.

```yaml
# .agentenv/marketplace.yaml
apiVersion: uae@v2
id: team-marketplace
profiles:
  - id: java
    path: profiles/java/profile.yaml
```

```yaml
# .agentenv/profiles/java/profile.yaml
apiVersion: uae@v2
id: java
name: Java
description: Java development rules and checks
activation: optional # or forced
assets: [scripts/session-context.sh, scripts/verify.sh]
aiHooks:
  - id: context
    event: SessionStart
    command: '"$AGENTENV_PROFILE_ROOT/scripts/session-context.sh"'
    agents: [codex, claude-code] # optional
    matcher: startup             # optional native matcher
gitHooks:
  - id: verify
    event: pre-commit
    command: '"$AGENTENV_PROFILE_ROOT/scripts/verify.sh"'
```

An optional `instructions.md` beside each profile.yaml contributes shared instructions at the scope where the profile is active. Profiles can declare portable MCP servers in `mcpServers`. The project selects them globally using saved choices and Marketplace trust. Move legacy Marketplace-wide `.agentenv/agents/<agent-id>/` files and shared `AGENTS.md` files beside profiles into the profiles that use them. A trusted forced profile can hold shared defaults. Files listed under `assets` are copied to the managed checkout and exposed to hook commands through `AGENTENV_PROFILE_ROOT`. `forced` profiles apply at the repository root automatically only for trusted, AgentEnv-enabled Marketplaces. Untrusted forced profiles require explicit selection. In interactive config, optional profiles can be selected for the root or a configured `project.paths[]` directory. The Framework supports Marketplace AI and Git hook activation only in the global `/ (global)` context. Select the profile and hooks at root for project-wide use. Path-only AI hook selections may still be accepted by AgentEnv 2.4 and are evaluated by invocation or process directory. They do not cover every file touched by a tool. Hook commands run in the target checkout.

Hooks run through `sh -c` on macOS and Linux, or `cmd /C` on Windows. Set `commandWindows` on a hook to override its command on Windows. Git hook arguments are forwarded to the command. Use platform-appropriate scripts or tools in `assets` for cross-platform profiles.

A Marketplace entry's optional `agents` list limits native plugin registration, generated AI hooks and MCP servers to those agents. Shared profile instructions are visible to all agents using the scope. Git hooks remain repository-wide.

Config writes profile item choices to the private project’s `.agentenv/selections.yaml`. The `hooks` and `commandRules` lists contain explicit selections. Trust-generated selections and explicit deselections are recorded separately:

```yaml
apiVersion: uae@v2
selections:
  - marketplace: organization/marketplace
    profile: java
    scope: "." # global profile and hook selection
    hooks: [ai:context]
    commandRules:
      - {command: git status *, decision: allow}
    excludedHooks: [ai:other]
```

Before reconciliation, **Apply** and **Save & Apply** try to refresh the configured Marketplaces and standalone skills. Successful fetches update the local workspace cache. If a fetch fails, Apply warns and uses a verified local copy of the requested ref or an existing native Marketplace registration where applicable. Apply checks source availability before changing the target checkout. A missing required source stops Apply.

`apply` reads this file without asking again. It resolves active profiles and uses saved hook and rule selections. New items stay inactive until Config saves them. Removing trust invalidates automatic selections while preserving explicit choices for explicitly active profiles. Global profile and skill selections apply throughout the repository; path selections add scope-specific entries. The Framework supports hook selection only at root. Path-selected command rules are registered at root and apply project-wide; Doctor reports that scope. For native plugins, apply refreshes already registered Git Marketplaces without a `ref`; a declared `ref` keeps the selected revision. Apply reconciles managed plugins by selector and constraint. It removes deselected plugins, repairs missing installations and replaces incompatible versions using the native CLI. Unowned installations are preserved. Apply refuses to overwrite unrelated checkout files or an existing Git hook configuration. Managed Git hooks use a worktree-specific `core.hooksPath` and are removed when no longer selected.

`forced` activates the profile at root when the Marketplace is trusted and AgentEnv is enabled. Both flags default to false. Review existing sources and save selections in Config when migrating from implicit activation. Changing a source, ref, or sparse selection in Config clears its trust and source-bound choices. Hook commands can check policies at supported events. A nonzero Git hook exit stops the corresponding Git operation; AI hook outcomes follow native agent semantics. `agentenv doctor` checks installation and drift, not the result of every policy check. Git hooks are local checks and do not replace server-side branch protection.

### Project-specific profile paths

Select a profile at the directory where its instructions apply. The project
chooses the directory in `project.paths`, for example

```yaml
project:
  paths:
    - path: qa/browser-tests
      profiles:
        - id: playwright@team-marketplace
```

A Playwright profile can instruct agents to work from the selected directory
and inspect its `package.json`. The project can add details in
`.agentenv/agents/paths/qa/browser-tests/AGENTS.md`. MCP servers from profiles apply at the repository root only. Put project-specific definitions in `project.mcpServers`. Use `<AGENTENV_CODE_PATH>` when an absolute
checkout path is required.

### Native hook configuration and trust

The project selection authorizes applicable hooks for each configured agent. Config defaults eligible hooks to selected for trusted sources and unselected for untrusted sources. Agent and Marketplace filters and the selected scope still apply. The project editor shows the applicable agents and hook details. A matcher on an event that cannot use it is reported before apply.

Apply writes Codex hooks to `.codex/hooks.json` and their matching state to `.codex/config.toml` in the target checkout. Codex 0.177.4 reads hook trust from user or session layers, so `agentenv start codex` supplies verified, project-specific session state. It preserves native workspace trust and never changes the global Codex configuration. Starting Codex directly may still require native approval.

Apply writes Claude Code hooks to the target's `.claude/settings.json`. The managed start uses `--setting-sources user,project`. Claude Code has no per-hook approval hash. Its workspace trust and managed policy still apply. Interactive trust may be requested, and headless sessions have different trust behavior. Claude Code was checked with a project-scoped SessionStart hook.

The generated entries are reconciled on apply, including changes to selected source definitions and deselection. Unrelated settings and hooks are preserved. Modified owned entries and detectable settings that disable hooks are reported. Review changes in Marketplace sources through the normal source-control process before applying. Managed Claude hook changes outside AgentEnv are detected before start. Direct native launches do not perform these checks.

Select Marketplace hooks at `/ (global)` for project-wide behavior. AgentEnv 2.4 still accepts existing path-only AI hook selections. Managed starts keep the repository root as the native process directory and use the invocation directory for these hooks when the process remains at root. If the native process changes directory, that directory determines the scope. This behavior provides no reliable file-level isolation. Review path-only selections before applying.

Supported AI events are `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`, `PostCompact`, `SubagentStart`, `SubagentStop`, `Stop`, and `Interrupt`. Supported Git events are `pre-commit`, `prepare-commit-msg`, `commit-msg`, `post-commit`, `pre-push`, `post-checkout`, `post-merge`, and `pre-merge-commit`. Hook event behavior and decision outputs are defined by the native agents; see the [Codex hook reference](https://learn.chatgpt.com/docs/hooks) and [Claude Code hook reference](https://code.claude.com/docs/en/hooks).

## Enter a workspace in your shell

Shell integration is needed because an external program cannot change its parent shell's directory or environment. Evaluate the matching initializer once per terminal session, or add it to your shell profile:

Run `agentenv workspace shell-init` to display instructions for all supported shells.

```bash
eval "$(agentenv workspace shell-init bash)" # bash
eval "$(agentenv workspace shell-init zsh)"  # zsh
```

```powershell
Invoke-Expression (agentenv workspace shell-init powershell | Out-String)
```

In an interactive terminal, run `agentenv workspace` or `agentenv workspace load` to see all loadable workspaces, even if only one is available. The selector shows the active workspace first, separated by a blank line from the remaining workspaces, which are sorted by project ID. The selector shows workspace metadata on the right. Enter applies the selected configuration, changes to its checkout, and exports top-level `environmentVariables` and the workspace variables below. Esc exits without loading. Pass a directory or project ID to `agentenv workspace load` to preselect an entry in the terminal or load it directly in a script.

| Variable | Value |
| --- | --- |
| `AGENTENV_WORKSPACE_NAME` | Project name, falling back to the project ID when no name is configured |
| `AGENTENV_WORKSPACE_CONFIG` | Project configuration ID |
| `AGENTENV_WORKSPACE_CONFIG_PATH` | Absolute configuration directory |
| `AGENTENV_WORKSPACE_CODE_PATH` | Absolute target directory |
| `AGENTENV_WORKSPACE_ID` | Local workspace registration ID |

These names are reserved for workspace loading and cannot be set in project `environmentVariables`.

Run `agentenv workspace unload` to restore the previous directory and environment values. Loading another workspace first unloads the current one. If no workspace is loaded, `agentenv start codex` or `agentenv start claude` opens the same selector. With shell integration, the selection also loads the workspace into the shell before launching the agent. Without shell integration, the selection applies to that start only. Path-specific environment variables still apply when `start` is invoked from a configured path inside the selected workspace.

## Git authentication

Use a Git credential helper for private repositories and marketplaces. Configure
one for your platform, for example `git config --global credential.helper osxkeychain`
on macOS, or `git config --global credential.helper manager` when Git Credential
Manager is installed. Authenticate with Git before running AgentEnv if your
helper requires an interactive sign-in.

HTTP and HTTPS sources remain supported. AgentEnv removes embedded URL user
information before invoking Git. Keep credentials in the helper and omit them
from manifest URLs. AgentEnv masks URL paths, queries, fragments and user
information in its output.

## Plugins and standalone skills

Declare native plugins under `plugins` using `plugin@native-marketplace-name`. Plugins and their bundled MCP servers, hooks, and skills are shared across starts for each repository and agent. Path declarations accept profiles and skills; environment variables apply project-wide.

Declare standalone skills under `project.skills` or `project.paths[].skills`:

```yaml
skills:
  - type: github
    source: wshobson/agents
    name: architecture-patterns
  - type: remote
    source: https://github.com/github/awesome-copilot
    name: git-commit
    sparse: skills/git-commit
  - type: local
    source: ./skills
    name: hello-world
```

AgentEnv finds each named `SKILL.md` in its source and copies the containing skill's files to `.agents/skills/` for Codex or `.claude/skills/` for Claude Code, at the repository root or configured path. Relative local sources resolve from `PROJECT_CONFIG_DIR`, so project configuration skills can live under `PROJECT_CONFIG_DIR/skills/`. Root skills also apply under configured paths. Each path can add skills for that path and its descendants.

For `github` and `remote` skills, optional `sparse` names the repository-relative directory containing `SKILL.md`. AgentEnv checks the declared name and copies its regular assets. Without `sparse`, AgentEnv searches the repository by name. Git requests blob filtering for sparse sources when supported and warns when the server ignores it. Local and Marketplace skills cannot set `sparse`.

## Private instruction templates

Place the shared root template at `.agentenv/agents/AGENTS.md`. For a configured project path, use `.agentenv/agents/paths/<project-path>/AGENTS.md`. AgentEnv appends applicable shared profile guidance, documentation references and skill-scope rules. The generated root `AGENTS.md` lists configured paths and links to their instruction files when present. Empty and whitespace-only results are omitted, and unchanged managed copies are removed. Claude Code reads AGENTS.md directly with version 2.1.277 or later, or 2.1.281 in some environments. Existing CLAUDE.md or CLAUDE.local.md files can override discovery. Check Claude's Project instructions setting before migrating. Review differing legacy templates before consolidating them.

Additional Markdown files beside an agent's template are copied byte for byte to the same checkout scope. If two enabled agents supply the same destination filename, their copies must agree. AgentEnv excludes managed checkout files and directories through Git-local `info/exclude`.

Saving Config or running Apply removes empty or whitespace-only shared and path instruction templates. A dry run reports the planned removal and leaves the templates in place.

The generated scope rules allow skills from configured root plugins, root standalone skills, and standalone skills selected for that path. They exclude skills selected only for other paths, even when an agent can see them. AgentEnv lists plugin IDs because it does not know the names of all skills bundled inside each plugin.

In the project configuration TUI, press **F11** or **Ctrl+R** to refresh Marketplace and Git skill metadata. The footer shows the most recent successful metadata update in UTC. The editor uses machine-local workspace snapshots when opening or browsing. Confirming an edit loads any missing metadata for the affected Marketplace or skill and adds it to the workspace cache. Locally installed skill descriptions can also be shown when they match the applied manifest. If a remote source is unavailable, the editor keeps its last successful snapshot.

Start the agent with `agentenv start codex` after loading a workspace, or choose one when prompted. Git-backed skills use their installed cache during start. Skill selections and instructions guide agent behavior. Hard filesystem boundaries require a separately constrained execution environment.

See the [manifest contract](openspec/specs/project-manifest/spec.md) and [standalone skill contract](openspec/specs/standalone-skills/spec.md).

Copyright © 2026 Stefan Bechtold. All rights reserved.

## MCP servers and managed defaults

Use **Path Configuration → / (global) → MCP Servers** to add stdio or HTTP
connections and select individual plugin servers. Use **Marketplace Config →
Profiles → MCP Servers** to maintain profile definitions. The
[framework contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md#mcp-servers)
lists the transport-specific fields and environment variable references.

Apply generates `.mcp.json` for Claude Code and MCP entries in
`.codex/config.toml` for Codex. Claude starts with strict MCP configuration,
an explicit project file and Claude AI connectors disabled. Selected plugin
servers are copied into that file. Codex starts with `--disable apps` and
retains native plugin ownership. AgentEnv writes sandbox, permission,
workspace trust and directory defaults to its isolated homes.
Native trust and authentication requirements still apply.
