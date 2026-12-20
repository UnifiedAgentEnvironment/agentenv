# Diagnostics and output

**Contract version:** 2.0.0

## Purpose

Make project configuration, apply, start, workspace selection, and cleanup understandable and actionable in English.

## Requirements

### Requirement: Organize command help

Running `agentenv` without arguments SHALL display help and exit successfully. Help SHALL group `config`, `apply`, and `doctor` under Project Configuration; `start` and `workspace` under Workspaces; and `upgrade` under Tools. The workspace command SHALL default to workspace selection. The removed `workspace list` and `workspace info` commands, redundant `status` and `agent` commands, and global `--workspace` option SHALL not be offered. Workspace selection for context-sensitive commands SHALL follow the current directory.

#### Scenario: Show top-level help

- **WHEN** a user runs `agentenv` without arguments
- **THEN** it prints the grouped command help and exits successfully

### Requirement: Use a consistent console operation report

Human-readable results for install, upgrade, config, apply, doctor, workspace load,
unload and cleanup, and agent start SHALL use the AgentEnv TUI brand header,
an operation name, a short sequence of completed steps, and a summary with
fields relevant to the operation. The header SHALL precede the steps in the
report. The summary SHALL distinguish success, preview, cancellation and failure.
Reports SHALL preserve useful change details and actionable error context.

The header SHALL show the green `>_` symbol, bold `agentenv`, a muted version,
and a cyan operation name aligned to the right without a badge. Green rules
SHALL span the terminal width, using a fallback when the width is unavailable.
Success, warning and failure markers SHALL be distinguishable
without color. Color SHALL respect terminal detection and `NO_COLOR`.
Interactive operations SHALL retain their TUI progress and show the report
after leaving the alternate screen. Quiet mode SHALL suppress human reports.

Install and upgrade summaries SHALL show the installed version, source commit
when available, and binary location. Apply and preview SHALL show the project,
target and change count. Doctor SHALL show the workspace and counts of passed,
failed and skipped checks. Config SHALL show the project and manifest location.
Workspace load and unload SHALL identify the workspace when known. Cleanup
SHALL distinguish removed registrations from preview candidates. Start SHALL
identify the agent and workspace before handing control to the native agent.

JSON and shell integration output SHALL remain machine-readable. Shell
initializers and workspace shell commands SHALL keep stdout suitable for
evaluation, with human reports on stderr when appropriate. Native agent output
SHALL remain untouched.

#### Scenario: Apply completes in the terminal

- **WHEN** an interactive apply finishes and the user leaves the progress view
- **THEN** the console shows the APPLY header, completed steps and project summary

#### Scenario: A workspace operation fails

- **WHEN** an operation fails
- **THEN** the report shows the operation header, failure and available corrective details

#### Scenario: Shell integration evaluates output

- **WHEN** a shell evaluates workspace command output
- **THEN** stdout contains only shell code and any human report goes to stderr

### Requirement: Report actions and remedies

All AgentEnv commands and messages SHALL be in English. Human-readable apply and start output SHALL identify selected private and code paths and significant actions. Errors SHALL name the affected path, value, or native operation and give a concrete correction where possible.

#### Scenario: Repository source is invalid

- **WHEN** `project.repository.source` uses `git@https://host/path`
- **THEN** the error explains valid HTTPS and SSH Git URL forms

### Requirement: Present readable terminal output

Human-readable output SHALL use headings, spacing, aligned labels, and clear success, warning, and failure markers. On a capable terminal AgentEnv SHALL use color to distinguish these states. Color SHALL be omitted when output is redirected or `NO_COLOR` is set; `CLICOLOR_FORCE=1` MAY enable color for redirected output. JSON output SHALL contain no terminal escape sequences.

#### Scenario: Terminal is configured without color

- **WHEN** `NO_COLOR` is set
- **THEN** the same headings and labels remain readable without ANSI color codes

### Requirement: Keep interactive process results visible

Interactive `agentenv apply`, `agentenv doctor`, `agentenv workspace load`, and `agentenv workspace cleanup` SHALL use the full-screen terminal UI with the shared header and footer. Their content SHALL show process steps in a left panel and details for the active step in a right panel. After completion, these progress views and the text reports for interactive `agentenv workspace unload` and `agentenv upgrade` SHALL display `Finished. Press Enter to close.` after a blank line and wait for Enter. JSON, quiet, and noninteractive execution SHALL continue without waiting for input.

#### Scenario: Read a completed diagnostic

- **WHEN** an interactive `agentenv doctor` completes
- **THEN** the user can read the result in the progress view until pressing Enter

### Requirement: Explain project configuration errors first

A human-readable configuration error SHALL show `Project configuration error` in the summary after the operation header. It SHALL include its details and, where available, the `.agentenv/project.yaml` path and line, field, expected value or form, actual value, and a corrective action. YAML parser errors SHALL use the parser's source location. Semantic validation errors SHALL use the corresponding manifest field and list item.

#### Scenario: Invalid repository value

- **WHEN** `project.repository.source` contains `git@https://host/path`
- **THEN** the error names `project.repository.source`, its line in `.agentenv/project.yaml`, a valid Git source form, the invalid value, and a fix

### Requirement: Diagnose workspace drift

`doctor` SHALL validate the workspace under its selected project layout and report how to repair failing checks. It SHALL exit 0 when valid and 17 on drift. Manifest errors SHALL identify the specific field where available, including ambiguous skill names.

#### Scenario: Check an applied workspace

- **WHEN** doctor inspects a registered workspace
- **THEN** it checks the manifest digest, layout, specification location, target binding, code origin where required, enabled specification directories at their resolved root, configured project roots, managed links and generated files, and local Git exclusions
- **AND** it checks Marketplace and project-wide plugin state, resolved standalone skill identities, copied skill assets, generated instructions, and managed Claude settings

#### Scenario: A managed link is removed

- **WHEN** a managed specification link disappears from a checkout using the private specification layout
- **THEN** doctor reports the failed link check and exits 17

#### Scenario: A managed instruction copy is removed

- **WHEN** a configured project path's managed `AGENTS.md` copy disappears after apply
- **THEN** `doctor` reports the failed managed copy check and exits 17

#### Scenario: Check repository-owned specifications

- **WHEN** doctor inspects a single-repository workspace or a workspace with public specifications
- **THEN** it checks the enabled directories directly in the checkout and expects zero managed specification links

#### Scenario: Diagnose a workspace binding mismatch

- **WHEN** the manifest implies a different layout, specification location, or target from the registration
- **THEN** doctor reports the differing fields and exits 17
- **AND** it distinguishes a manual topology migration from a specification move or local registration reconciliation

### Requirement: Apply an existing workspace

`apply` SHALL use the registered checkout and private project configuration when a workspace is already bound. For an unbound project, apply SHALL resolve or select the checkout according to the layout as specified by [Workspace apply](../workspace-apply/spec.md). Apply SHALL reconcile managed instructions, standalone skills, layout-specific specification directories and links, local Git exclusions, Marketplace registrations, and project-wide plugins. It SHALL run diagnostics after applying changes and report remaining failures. `apply --dry-run` SHALL preview checkout changes without mutating the workspace. It SHALL preserve the existing ownership checks: modified managed files and unowned destinations SHALL not be overwritten automatically.

#### Scenario: An instruction copy is missing

- **WHEN** `doctor` reports a missing managed `AGENTS.md` copy
- **THEN** `apply` restores it in the registered checkout and subsequent `doctor` passes

#### Scenario: A managed file was edited in the checkout

- **WHEN** the current contents differ from AgentEnv's recorded copy
- **THEN** `apply` stops without replacing that file

#### Scenario: Review layout-dependent work

- **WHEN** apply runs with `--dry-run` against an existing checkout
- **THEN** the preview names the selected layout, effective specification location, and resolved specification root and lists applicable directory and link changes

### Requirement: Support machine-readable inspection

`--json` SHALL emit AgentEnv JSON output with schema version `2.0.0` for AgentEnv commands, including errors. Native `start` output SHALL remain the native agent's output and native exit status.

#### Scenario: Inspect a workspace in automation

- **WHEN** a user runs `agentenv --json doctor`
- **THEN** the result contains structured checks and status suitable for a script

#### Scenario: Inspect a configuration error in automation

- **WHEN** `agentenv --json apply` rejects `.agentenv/project.yaml`
- **THEN** the JSON error contains a title, message, and structured context without ANSI formatting

### Requirement: Prune stale workspace registrations

`workspace cleanup` SHALL remove registrations whose private project or registered checkout no longer exists. It SHALL preserve healthy registrations, project directories, checkout contents, and managed agent homes. `workspace cleanup --dry-run` SHALL report candidates without removing them. JSON output SHALL include the stale workspace records and paths.

#### Scenario: Private project was removed

- **WHEN** a registered project configuration directory no longer exists
- **THEN** `workspace cleanup` removes its machine-local registration even when the checkout still exists

#### Scenario: Checkout was removed

- **WHEN** a registered checkout directory no longer exists
- **THEN** `workspace cleanup` removes its registration

### Requirement: Enter and leave a workspace shell

AgentEnv SHALL provide shell initializers for bash, zsh, and PowerShell. `workspace shell-init` without a shell name SHALL display integration instructions for all three shells. With a shell name it SHALL emit only code suitable for evaluation by that shell. In an initialized interactive shell, `workspace` and `workspace load [DIRECTORY_OR_ID]` SHALL show all loadable workspaces in a full-screen two-column selector, with the selected workspace details on the right. A matching directory or ID SHALL preselect an entry. Enter SHALL apply the selected workspace and change that shell's directory to the registered checkout, export root-level project environment variables, and set `AGENTENV_WORKSPACE_NAME`. F10 or Esc SHALL exit without loading. Noninteractive loading SHALL require an explicit directory or ID. `workspace unload` SHALL restore the prior directory and prior values or unset status of those variables. Loading a different workspace SHALL unload the current one before applying the next. The underlying workspace selection and environment data SHALL be independent of the host operating system. The active workspace SHALL appear first, with one blank line before the remaining entries when present. The remaining entries SHALL be sorted alphabetically. A missing private project or checkout SHALL not be loadable.

#### Scenario: Choose from a single workspace

- **WHEN** an interactive user runs `workspace` or `workspace load` with only one loadable workspace
- **THEN** the selector SHALL display that workspace and wait for confirmation before starting apply

#### Scenario: Switch between workspaces

- **WHEN** a shell has one workspace loaded and `workspace load` selects another
- **THEN** the first workspace's variables and directory are restored before the next workspace is applied

#### Scenario: Leave a workspace

- **WHEN** `workspace unload` runs in a shell initialized by AgentEnv
- **THEN** the workspace marker and project variables are restored to their pre-load values and the shell returns to its previous directory

### Requirement: Keep the supported scope explicit

One project configuration binds one code repository. Shared conformance profiles and policy hooks come from declared AgentEnv Marketplaces. Spec Kit files remain in the project configuration directory. Native marketplace and plugin commands may require network access, authentication, or native confirmation. Windows symlinks require OS permission.

AgentEnv SHALL distinguish configuration enforcement from model behavior. It SHALL NOT claim that standalone skill selection, `AGENTS.md`, or descriptions provide a hard path boundary. A separately constrained process or environment is required for hard isolation. Machine-wide personal skills discovered by a native agent SHALL not be reported as project-selected or governed merely because AgentEnv uses a managed agent home.

#### Scenario: Organization-wide profile is declared

- **WHEN** a configured Marketplace has `agentenv: true` and a forced profile
- **THEN** apply applies the profile across the project

### Requirement: Report specification move outcomes

The relocation interface SHALL report the move direction, both local checkouts, affected trees, managed link and exclusion changes, and any conflict or recovery action. It SHALL distinguish preview, cancellation, failure, and success.

#### Scenario: Move content into Code

- **WHEN** a user previews moving specifications from Config to Code
- **THEN** the preview calls out the files entering the code checkout before confirmation

#### Scenario: The Code index still records moved files

- **WHEN** a successful move to Config leaves verified code-side deletions unstaged
- **THEN** AgentEnv reports the affected paths and the pending index update

#### Scenario: A move needs recovery

- **WHEN** a failed move cannot be rolled back completely
- **THEN** AgentEnv identifies the preserved data, recovery record, and paths needing attention
