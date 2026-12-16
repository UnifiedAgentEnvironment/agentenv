# AgentEnv – Release Notes

## 1.4 – AgentEnv release

Version 1.4 introduces a consistent console format for AgentEnv operations.

### Console output

- Add a TUI-inspired header, operation badge, step log and tailored summary to CLI operations.
- Show relevant results for config, apply and preview, doctor, workspace load, unload and cleanup, and agent start.
- Update the POSIX and PowerShell installers and upgrades with the same format, including version, commit and binary location.
- Present errors with operation context and corrective guidance.
- Preserve machine-readable JSON and shell integration output, and respect quiet and color settings.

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
