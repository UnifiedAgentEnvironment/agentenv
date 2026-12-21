# Select Marketplace hooks and command rules explicitly

## Why

Marketplace profiles can activate executable hooks and command rules when a profile is enabled. The existing Config view already lists these items. Selecting an individual item there can serve as the project lead's approval and make the effects of enabling a profile visible.

## What changes

- Require an explicit selection for each Marketplace profile hook and command rule. Enabling a profile alone selects neither. This also applies to forced profiles, which remain enabled globally.
- Use the existing Config selection as approval. Apply reads the saved selections without prompting. Show unselected items and allow the project lead to select or revoke them.
- Allow command rules from path-selected profiles to be selected explicitly. Selected rules apply at the project root.
- Show a red informational line directly below `HOOKS / COMMAND RULES` for non-global paths explaining where the selected items are registered and how their scope works.
- Preserve existing project command rules and the current scope behavior of AI and Git hooks.

## Capabilities

- `marketplace-profiles` — select and persist profile hooks and rules explicitly.
- `configuration-tui` — expose selection and the path notice in Config.
- `workspace-apply` — apply only selected profile items and report skipped rules.

## Impact

Forced profiles no longer activate their hooks or rules solely through their activation mode. Existing forced profiles need explicit item selections before those items take effect. Optional `ask` and `deny` rules also require selection, so teams must select restrictions they intend to enforce. Existing project rules remain active. The change retains `uae@v2` and extends the private selection handling.
