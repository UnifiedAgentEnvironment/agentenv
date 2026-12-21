# Select Marketplace hooks and command rules explicitly

## Why

Marketplace profiles can activate executable hooks, command rules, and native agent settings. A Marketplace should not gain automatic profile activation simply by declaring a profile as forced. Project leads need to decide which sources they trust and review the effects of other sources in Config.

## What changes

- Default Marketplace `agentenv` to `false` in the manifest and Config. The project lead must enable it explicitly to use profiles.
- Add a project-level `trusted` flag to each Marketplace, defaulting to `false`. It applies to AgentEnv profile behavior for that configured source.
- Only a trusted, AgentEnv-enabled Marketplace may automatically activate forced profiles. Present forced profiles from an untrusted source as optional for the project lead to enable.
- In Config, default profile hooks and command rules to selected only for trusted Marketplaces. For untrusted sources, the project lead selects each item in the hooks and command rules view. Preserve explicit choices and record the origin of automatic selections.
- Apply saved selections without prompting. Revoke automatically selected items when trust is removed, while preserving explicit choices. Show a red path notice about native registration and scope.
- Preserve project command rules, agent filters, and the existing scope behavior of AI and Git hooks.

## Capabilities

- `project-manifest` — configure AgentEnv opt-in and Marketplace trust.
- `marketplace-profiles` — resolve profile activation and persist item choices and their origin.
- `configuration-tui` — expose trust, selection defaults, and the path notice.
- `workspace-apply` — apply only eligible saved selections and report trust-related omissions.

## Impact

Existing Marketplaces without `trusted: true` are untrusted. Existing explicit selections remain available, while implicit forced profiles and automatically selected items require review or an explicit trust decision. Native plugins and their native settings remain a separate trust surface. This change retains `uae@v2` and extends the private selection handling.
