# Design

## Selection and scope

The profile activation mode controls profile availability and instruction composition. It does not authorize individual hooks or command rules. A forced profile remains enabled at root, with its item selections editable in Config. An optional profile can be enabled globally or at a declared path. Enabling either kind of profile never selects its items automatically.

Reuse `.agentenv/selections.yaml` and the existing profile, Marketplace and scope identity. Store selected hook IDs and full command-rule snapshots in the corresponding entry. A forced profile may have a root selection entry for its items. A missing entry or list means no items are selected. Root selections are inherited by paths. Removing an optional profile from a scope clears its selections there.

Hook approval continues to use the existing hook ID within its Marketplace, profile and scope. A change to a hook with the same ID therefore keeps the selection. A new ID remains unselected. This change does not add hook content snapshots. Command rules retain their snapshot matching for normalized command tokens, decision, agents and justification, now for every decision and scope. A changed rule requires selection again.

Selections govern hooks and command rules declared in Marketplace profiles. Native agent settings and plugin configuration retain their existing behavior and may independently define hooks or permissions.

## Apply

Filter profile items against saved selections before resolving native output. Apply never asks for approval. Report changed or missing rule approvals and omit the affected rules. Resolve selected rules with project rules using the existing per-agent precedence. A skipped profile rule must not suppress a matching project rule.

Command rules are registered at project root even when selected for a path. AI hook registrations are also stored at root, while the existing invocation or process scope guard limits path-only AI hooks to the selected path. Git hooks remain selectable only at root. Native agent filters and supported events remain unchanged.

Existing optional hook ID selections and matching root `allow` snapshots remain valid. Previously implicit forced hooks and rules, and optional `ask`, `deny` or path rules without snapshots, stay inactive until selected. Document this migration and the effect on restrictions. Do not infer approval from the current profile contents.

The current Framework Marketplace contract defines forced hooks and rules as automatic and excludes path-only command rules. Align that contract with this change before adopting the new behavior. In particular, teams relying on forced `deny` rules must explicitly select them during migration.

## Config

Show each item and its selected state in the existing profile view. Selecting an item records the choice; deselecting removes it. Show the command rule details before recording a selection, including its decision, agents and justification. Forced profile activation stays locked while its items can be selected. Items inherited from root remain locked in path views.

For a non-global path, render a red line immediately below the `HOOKS / COMMAND RULES` heading. Suggested copy is “Note: Selected hooks and command rules are registered at the project root. Path-specific native settings are not supported. AI hooks run in the selected path; command rules apply to the whole project.” Keep the existing root-only restriction on Git hooks. Wrap the line when needed in narrow terminals. Do not show the line for the global scope.
