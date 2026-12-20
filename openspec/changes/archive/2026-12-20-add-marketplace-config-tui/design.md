# Design

## Context

The project config editor already provides tab navigation, nested menus, agent file previews, rule editing, and hook displays. Marketplace discovery currently reads shared `AGENTS.md` snippets beside profiles and merges native settings from `.agentenv/agents/` at Marketplace scope. The Framework contract now assigns these files to individual profiles.

## Goals / Non-Goals

**Goals**

- Reuse the project editor's interaction patterns and shared terminal components.
- Edit the catalog and its profile files as one draft, with safe validation and conflict detection.
- Apply agent-specific profile instructions and settings according to profile scope and precedence.

**Non-Goals**

- Edit native plugin manifests or arbitrary Marketplace files.
- Fetch remote sources, apply a project, or update projects that reference a changed Marketplace ID.

## Decisions

### Route to a separate editor

Parse `--marketplace DIR` in the config command and reject a missing directory, `--target`, or a positional project directory in this mode. Resolve an existing directory as the Marketplace root. Dispatch before project initialization or workspace discovery. Reuse shared TUI layout, dialogs, file previews, text editing, and command-rule controls without invoking project-only save or apply behavior.

### Match the project navigation

Use **Marketplace Settings** and **Profiles** as the only top-level tabs. Marketplace Settings contains Information with the catalog ID, name, and read-only API version. Profiles uses the Path Configuration tree pattern. Each expanded profile exposes Relative Path, Information, Agents, Command Rules, AI Hooks, and Git Hooks. Information edits ID, Name, Description, Tags, and Activation. Agents expands to each supported agent and its instructions and native settings. Rule and hook lists support add, edit, and remove. Retain the project's focus and keyboard conventions.

Agent activation in this view controls the profile's agent files. It does not change the agents enabled by a consuming project or filter independent hooks and rules. Infer the initial state from existing files. Confirm removal of existing instruction and settings files when deactivating an agent, and preserve other files in the directory.

Relative Path displays the profile directory relative to `.agentenv/`. The catalog records the corresponding `profile.yaml` path. Preserve existing explicit paths and declaration order. Changing a path opens the chosen profile or creates a draft there. Do not silently move or delete files at the previous path.

### Keep files scoped to profiles

Store Codex instructions and settings in `<profile-dir>/agents/codex/AGENTS.md` and `config.toml`. Store Claude Code instructions and settings in `<profile-dir>/agents/claude-code/CLAUDE.md` and `settings.json`. Missing files contribute nothing. Validate settings in their native format. Use the same safe file editing behavior as project agent settings.

Generate instructions per agent at the selected scope. Merge native settings for forced or root-selected profiles in Marketplace declaration order and profile catalog order, then apply project settings and command rules. The managed home is shared across paths, so report native settings from path-only selections as skipped. Preserve unrelated native settings and existing ownership safeguards.

### Validate and save the draft

Keep catalog, profile YAML, and agent files in memory until save. Validate IDs, references, hooks, rules, native settings, and paths within the Marketplace. Support new profiles and create their files on save. Reject unsupported API versions and fields the editor cannot preserve. Detect external changes before replacing files and use safe writes with rollback on partial failure. F2 saves and exits. F10 offers Save & Exit, Exit without Saving, and Continue Editing. Warn when changing an existing Marketplace ID. Deleting a catalog entry does not delete its files.

### Migrate the contract and examples

Move Marketplace-wide defaults into the profiles that need them. To retain globally shared behavior, authors can use a forced profile. Move each shared profile `AGENTS.md` into the appropriate agent instruction files. Update the dummy Marketplace and tests together with runtime support. Project agent files remain unchanged.

## Risks / Trade-offs

- YAML reserialization can change formatting and comments. Preserve supported data and document the formatting behavior.
- Changing a catalog or profile ID can affect project selections. Warn before saving and leave external project files untouched.
- Existing Marketplace-wide settings and shared snippets require manual assignment to profiles. Report legacy files with migration guidance.
