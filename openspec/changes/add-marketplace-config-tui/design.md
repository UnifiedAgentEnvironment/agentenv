# Design

## Context

The current config command initializes project directories and returns a project-specific result that can trigger apply. Marketplace catalogs are read by profile discovery and the project TUI, but have no authoring view. The catalog format is defined by the Framework and validated in `src/profiles.rs`.

## Goals / Non-Goals

**Goals**

- Share terminal conventions and catalog validation with existing code.
- Edit a catalog independently of project registration and preserve the declared profile order and path form.
- Protect existing files from invalid drafts, concurrent edits, and path escapes.

**Non-Goals**

- Editing individual `profile.yaml` files, profile assets, native agent settings, or plugin manifests.
- Fetching remote sources, applying a project, or updating projects that reference a changed Marketplace ID.

## Decisions

### Route to a separate editor

Parse `--marketplace DIR` in the config command and reject a missing directory, `--target`, or a positional project directory in this mode. Resolve an existing directory as the Marketplace root. Dispatch before project initialization or workspace discovery. Reuse shared TUI layout, dialogs, and input widgets in a focused catalog view. Reusing the project form directly would couple catalog edits to project-only save and apply behavior.

### Share the catalog contract

Extract catalog parsing and validation from profile discovery into a reusable path-based operation. Keep `uae@v2` fixed and expose ID, optional name, and an ordered list of shorthand IDs or explicit ID/path pairs. Resolve paths from `.agentenv/` and validate profile identity and assets using the same rules as discovery. An empty profile list is valid. New references must point to existing valid profiles; the editor does not create their files.

Reject unsupported versions, malformed YAML, and unrecognized fields on load to avoid silently dropping data. Preserve supported declaration forms when serializing. Show the effective ID fallback for an omitted name.

### Save only the catalog

Hold changes in memory until save. Validate the draft and resolve paths within the Marketplace root. Check the original file contents before replacement and use the existing safe file-writing facilities for an atomic update. Reject symlink destinations and paths that escape the root. Create `.agentenv/` only on a successful save of a new catalog. F2 saves and exits; F10 offers Save & Exit, Exit without Saving, and Continue Editing. The project apply action is unavailable in this mode.

## Risks / Trade-offs

- YAML reserialization can change formatting and comments. Keep the supported data and declaration forms intact, and document the formatting behavior.
- Catalog references can become invalid after editing. Validate again immediately before saving and report the affected path or ID.
- Changing a catalog ID may affect consumers using that ID for skills. Show a warning when an existing ID changes; external project files remain untouched.
