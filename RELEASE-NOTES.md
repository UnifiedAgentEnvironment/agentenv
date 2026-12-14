# AgentEnv – Release Notes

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
