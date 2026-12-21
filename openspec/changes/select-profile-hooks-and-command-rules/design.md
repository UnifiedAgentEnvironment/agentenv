# Design

## Marketplace trust

The project manifest owns the `trusted` flag on each Marketplace entry. Its default is false. It grants automatic AgentEnv profile behavior only for that entry, and has no effect unless `agentenv: true`. The two flags do not enable one another. Native plugin registration and the native agent's own trust mechanisms remain independent.

```yaml
marketplaces:
  - type: github
    source: example/team-marketplace
    agentenv: true
    trusted: true
    plugins: false
```

With `agentenv: true`, AgentEnv may discover the catalog for an untrusted source. A trusted source's forced profiles apply at root. For an untrusted source, present forced profiles like optional profiles and require an explicit project selection at root or a configured path. This prevents a catalog's activation policy from silently enabling a profile. Optional profiles always require a project selection.

Changing the source, ref, or sparse selection in Config clears the old trust and source-bound selections for that entry. The project lead may explicitly trust the new source. A manifest that explicitly sets `trusted: true` records trust for the source and revision declared there.

## Selection defaults and scope

Reuse `.agentenv/selections.yaml` and the existing Marketplace source, profile, and scope identity. Store selected hook IDs and full command-rule snapshots. For an enabled profile from a trusted source, Config initially selects eligible hooks and rules of every decision. For an untrusted source, all items initially remain unselected. The project lead can change either default in the hooks and command rules view.

Persist explicit choices, including deselections, and distinguish choices generated from trust from choices made by the project lead. Reopening Config or refreshing metadata must preserve explicit deselections. Newly discovered items use the current trust default in Config and become effective only after saving. A changed rule requires a new matching snapshot. Apply never creates selections or assumes trust from a forced profile.

If trust is removed, previously automatic selections are no longer eligible. Preserve explicit item and profile selections for the same source. A forced profile previously active only because of trust becomes inactive until explicitly selected. Existing selection files without origin metadata retain explicitly recorded selections and never imply trust. Previously implicit forced items remain inactive for untrusted sources.

Root selections are inherited by paths. Removing a selected profile clears its scoped item selections. Hook approval continues to use the hook ID within its source, profile and scope. A changed hook with the same ID retains its selection. Command-rule snapshots match normalized command tokens, decision, agents and justification for every decision and scope.

## Apply

Filter profile items against saved selections and current trust before resolving native output. Report changed, missing, or no-longer-trusted selections without prompting. Resolve eligible rules with project rules using existing per-agent precedence. A skipped profile rule must not suppress a matching project rule.

Command rules are registered at project root even when selected for a path. AI hook registrations are also stored at root, while the existing invocation or process scope guard limits path-only AI hooks to the selected path. Git hooks remain selectable only at root. Native agent filters and supported events remain unchanged.

Native agent settings and plugins retain their existing behavior. Native settings may independently contain hooks or permissions. Config should identify these settings when a profile is selected so the project lead can review them. Trust of AgentEnv profile items does not grant native plugin or workspace trust.

## Config

Expose separate AgentEnv and trusted toggles in Marketplace settings. Show the effective activation policy for forced profiles from untrusted sources. Allow their profile selection and item views to be opened without automatically activating the profile. Require the profile to be selected before its individual items take effect.

Show each item's selected state and whether it comes from trust or an explicit choice. Show command, decision, agents and justification before saving a rule choice. Trusted forced profiles remain globally enabled, with editable items. Root selections inherited by paths remain locked in path views.

For a non-global path, render a red line immediately below the `HOOKS / COMMAND RULES` heading. Explain that hooks and command rules are registered at project root, AI hooks run in the selected path, and command rules apply project-wide. Keep Git hooks root-only and wrap the line in narrow terminals.

## Contract alignment

Update the Framework Marketplace and project configuration contracts to describe the opt-in, trust flag, activation and selection rules. Document the migration for teams that relied on implicit forced profiles or restrictions. Native settings and plugins need their own review because their behavior is outside the profile-item selection mechanism.
