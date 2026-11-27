# AgentEnv – Release Notes

## 1.0 – AgentEnv pre-release

This pre-release establishes the product identity **AgentEnv** under the **UnifiedAgentEnvironment** organization. The repository, executable, installers, package metadata, documentation, examples, Marketplace contract, environment variables, and local state paths use the same name.

The contract is intentionally new for the first publication. It uses the `agentenv` CLI and environment-variable prefix, the `.agentenv/` Marketplace and project metadata directory, and `~/.agentenv/` for machine-local workspace state and isolated agent homes. There are no compatibility aliases for earlier names or paths.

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
