# Diagnostics and output

**Contract version:** 2.0.0

## Purpose

Make project configuration, apply, start, workspace selection, and cleanup understandable and actionable in English.

## Requirements

### Requirement: Protect Git credentials in output

AgentEnv SHALL remove credentials from Git URLs before displaying them in progress, reports, errors, JSON, or configuration views. Displayed URLs SHALL omit user information, paths, queries, and fragments, since any of these can contain credentials. SCP-style Git remotes SHALL be masked in full. AgentEnv SHALL NOT include raw Git or native marketplace fetch error output in its diagnostics, as it can contain credentials.

#### Scenario: Clone a repository with embedded credentials

- **WHEN** a repository source contains a username, password, or token in its URL
- **THEN** progress and the final report show only the URL scheme and host, with the remaining URL masked
- **AND** no embedded credentials appear in terminal or JSON output

#### Scenario: A remote returns a credential-bearing error

- **WHEN** Git or a native marketplace command fails and its error contains credentials
- **THEN** AgentEnv reports the operation, exit status, and guidance for checking the remote and credential helper
- **AND** the raw remote error is omitted

#### Scenario: Display a source in the configuration editor

- **WHEN** a Git URL is shown in a configuration view or diagnostic
- **THEN** credentials are masked before rendering
- **AND** URL input is hidden while editing

### Requirement: Organize command help

Running `agentenv` without arguments SHALL display help and exit successfully. Help SHALL group `config`, `apply`, and `doctor` under Project Configuration, `start` and `workspace` under Workspaces, and `upgrade` under Tools. `workspace` defaults to selection. Context-sensitive commands SHALL use the current directory to locate a workspace.

#### Scenario: Show top-level help

- **WHEN** a user runs `agentenv` without arguments
- **THEN** it prints the grouped command help and exits successfully

### Requirement: Use a consistent console operation report

Human-readable operation results SHALL use the AgentEnv header, a list of steps, and a summary with useful results and corrective guidance. Success, preview, cancellation, and failure SHALL be distinguishable without color. Reports SHALL honor terminal detection, `NO_COLOR`, and quiet mode. JSON and shell integration SHALL preserve machine-readable stdout. Native agent output SHALL pass through unchanged.

#### Scenario: Display a readable operation report

- **WHEN** an interactive operation leaves its progress view or a command prints a plain result
- **THEN** the header comes before the steps and shows the green `>_` symbol, bold `agentenv`, muted version, and a cyan operation name aligned to the right, with a width-appropriate rule
- **AND** Install and Upgrade report the version, source commit when known, and binary location; Apply and its preview report project, target, and change count; and Doctor reports passed, failed, and skipped counts
- **AND** Config reports the project and manifest location, Workspace Load and Unload report the workspace when known, Cleanup distinguishes removals from previews, and Start names the agent and workspace before launch

#### Scenario: Apply completes in the terminal

- **WHEN** apply runs in a terminal
- **THEN** the APPLY header precedes its progress output and the project summary remains visible after completion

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

### Requirement: Keep process output in terminal history by default

Apply, Doctor, Workspace Load, Workspace Unload, and Workspace Cleanup SHALL stream progress and results to the normal terminal by default. `--console` SHALL explicitly select this mode. `--gui` SHALL select the full-screen progress view on an interactive terminal and SHALL wait for Enter at completion. JSON and quiet mode SHALL suppress progress. Noninteractive process output SHALL use plain lines without a pinned footer or completion prompt.

#### Scenario: Follow a running operation

- **WHEN** a process runs in console mode on a capable terminal
- **THEN** the header and separator fit the terminal width and activity is appended to terminal history
- **AND** a `Progress:` bar starts at the same left edge as the current step and uses light-gray blocks and a right-aligned percentage with two spaces before the three-character number and a trailing `%`
- **AND** when both completed blocks and the remaining line are visible, one blank cell separates them to prevent glyph overlap
- **AND** the current `Step x/y: Phase › Task` and progress bar appear above the AgentEnv brand-colored separator, with at least two blank rows after the log and one blank row before the separator
- **AND** workspace and configuration context appears below the separator
- **AND** completion clears the fixed footer and leaves the output and summary visible without waiting for input

#### Scenario: Read a completed operation in the full-screen view

- **WHEN** a process completes in the full-screen view
- **THEN** the result stays visible until the user presses Enter, and the summary is then printed in the normal terminal
- **AND** Workspace Load and Unload print their success summary after the calling shell executes the generated shell commands

### Requirement: Select the view for interactive operations

Workspace selection SHALL use the TUI. Metadata refresh initiated in a process SHALL use the active process view. Refresh initiated in the configuration editor SHALL use the TUI. Interactive upgrade reports SHALL wait for Enter.

#### Scenario: Refresh metadata in the editor

- **WHEN** a user refreshes metadata in Config
- **THEN** progress appears in the TUI

### Requirement: Use aligned level markers for console progress

Each console progress log line SHALL use `[STEP]` for main step announcements, `[INFO]` for substeps, informational messages and successful outcomes, `[WARN]` for warnings, or `[ERROR]` for errors. Markers SHALL be left-aligned and padded with ASCII spaces so message text starts in the ninth column. Each main step announcement after the first SHALL have a blank line before it.

#### Scenario: Read an activity log with mixed levels

- **WHEN** messages at different levels appear in the console
- **THEN** two spaces follow `[STEP]`, `[INFO]`, and `[WARN]`, and one space follows `[ERROR]`
- **AND** the message column is the same with or without ANSI colors
- **AND** later outcomes appear on new lines while earlier announcements remain in the history

#### Scenario: Calculate progress across main steps and substeps

- **WHEN** a main step or one of its substeps completes
- **THEN** each main step receives an equal share of 100 percent and its substeps share that allocation equally
- **AND** the combined percentage is rounded down and updates without decreasing at the next main step
- **AND** the bar keeps its width as the percentage changes

#### Scenario: Follow status changes in the full-screen view

- **WHEN** work starts and completes successfully in the full-screen view
- **THEN** its activity marker changes from `WORK` to `DONE` in place

### Requirement: Color console progress markers

With ANSI colors enabled, `[STEP]` SHALL use the AgentEnv brand color and its text SHALL be bold. Other messages SHALL color only their markers. `[INFO]` SHALL use green, `[WARN]` yellow, and `[ERROR]` red. Padding SHALL follow the color reset.

#### Scenario: Display a warning in color

- **WHEN** a console warning is displayed with ANSI colors enabled
- **THEN** only the marker is yellow and padding follows the color reset

### Requirement: Report findings and actions in their process phase

Console process output SHALL report the work being performed and its findings or outcomes in the phase where they arise. Apply and its preview SHALL report evaluated sources, the validated target, and applicable managed and native agent changes or plans. Doctor SHALL report check results in the phase that produced them.

#### Scenario: Inspect cleanup before changes are made

- **WHEN** workspace cleanup runs
- **THEN** the registry phase lists the workspaces selected for inspection
- **AND** the directory phase identifies each workspace it checks and reports why a registration is stale
- **AND** the reconciliation phase reports which stale registrations it removes or would remove in a dry run

### Requirement: Report workspace shell preparation

Workspace Load SHALL report the Apply work followed by preparation of the calling shell environment. Workspace Unload SHALL report the resolved workspace and preparation of the shell restoration.

#### Scenario: Load a workspace

- **WHEN** a workspace is loaded
- **THEN** the report shows Apply followed by preparation of the shell environment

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
- **AND** it includes the configured agents' native doctor output as informational diagnostics when their CLIs are available

#### Scenario: Review findings at the end of the report

- **WHEN** Doctor finishes its human-readable report
- **THEN** a blank line after the check counts separates a findings summary listing every failed and informational check
- **AND** each entry includes its check ID and message
- **AND** multiline messages show their first nonempty line and refer to the detailed log
- **AND** the summary indicates when there are no failed or informational checks

Native doctor results SHALL be informational and SHALL NOT change the workspace
doctor exit code or run during apply and start verification.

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

Apply SHALL use a bound workspace’s registered config and checkout, or resolve the target for an unbound project as described by [Workspace apply](../workspace-apply/spec.md). It SHALL reconcile managed configuration, run diagnostics, and report any failure. A dry-run SHALL preview changes without mutating the workspace. Modified managed files and unowned destinations SHALL be protected.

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

Bash, Zsh, and PowerShell SHALL be supported. `workspace shell-init` SHALL display setup instructions or emit only code for the named shell. `workspace` and `workspace load [DIRECTORY_OR_ID]` SHALL open the selector in an initialized interactive shell. An explicit matching destination preselects it. Noninteractive loading SHALL require an explicit destination. `workspace unload` SHALL restore the prior directory and environment values or unset status.

#### Scenario: List and confirm loadable workspaces

- **WHEN** the workspace selector opens
- **THEN** it lists all registrations with an existing config and checkout on the left and selected workspace details on the right
- **AND** the active workspace appears first, followed by a blank row if more are present, with the rest in alphabetical order
- **AND** Enter applies the chosen workspace, changes to its checkout, and exports root environment variables and the workspace identity and paths
- **AND** F10 or Esc exits without loading

#### Scenario: Choose from a single workspace

- **WHEN** an interactive user runs `workspace` or `workspace load` with only one loadable workspace
- **THEN** the selector SHALL display that workspace and wait for confirmation before starting apply

#### Scenario: Switch between workspaces

- **WHEN** a shell has one workspace loaded and `workspace load` selects another
- **THEN** after successful Apply, the shell restores the first workspace's prior variables and directory before setting those of the next workspace

#### Scenario: Preserve project identity and paths

- **WHEN** a workspace has a project name different from its configuration ID
- **THEN** `AGENTENV_WORKSPACE_NAME` contains the name and `AGENTENV_WORKSPACE_CONFIG` contains the ID
- **AND** the two path variables contain the absolute configuration and target directories respectively

#### Scenario: Leave a workspace

- **WHEN** `workspace unload` runs in a shell initialized by AgentEnv
- **THEN** the workspace marker and project variables are restored to their pre-load values and the shell returns to its previous directory

### Requirement: Export workspace identity and paths

Loading SHALL export `AGENTENV_WORKSPACE_NAME` from the project name, `AGENTENV_WORKSPACE_CONFIG` from the project configuration ID, `AGENTENV_WORKSPACE_CONFIG_PATH` as the absolute configuration directory, and `AGENTENV_WORKSPACE_CODE_PATH` as the absolute target directory. The workspace registration ID remains available as `AGENTENV_WORKSPACE_ID`. Project environment declarations SHALL NOT override these reserved variables.

#### Scenario: Reject an identity override

- **WHEN** project environment variables declare a reserved workspace name
- **THEN** loading retains the workspace identity value

### Requirement: Keep the supported scope explicit

One project configuration SHALL bind one code repository. Conformance profiles and policy hooks SHALL come from declared AgentEnv Marketplaces. Spec Kit files SHALL use the configured specification owner. AgentEnv SHALL distinguish configuration enforcement from model behavior and SHALL NOT claim that instructions or skill selection provide a hard path boundary. Native agent and Git features are subject to host permissions and confirmation.

#### Scenario: Report machine-wide skills separately

- **WHEN** a native agent can see machine-wide personal skills alongside project skills
- **THEN** AgentEnv does not describe the personal skills as project selections or as governed by the managed home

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

### Requirement: Diagnose managed plugin drift

Doctor SHALL compare desired plugins, recorded ownership and native
project registrations and their native installations. It SHALL identify missing, obsolete,
incompatible or ambiguously owned installations.
It SHALL report the affected agent and selector or path, with an actionable
remedy. Unrelated native plugins SHALL remain untouched.

#### Scenario: Detect plugin drift

- **WHEN** a managed plugin is removed from the manifest or native home
- **THEN** Doctor reports the pending removal or repair
- **AND** it does not install or uninstall plugins

#### Scenario: Native state cannot be inspected

- **WHEN** the native CLI is missing or returns invalid data for a required check
- **THEN** Doctor reports that the state could not be verified
- **AND** it does not treat the check as successful
