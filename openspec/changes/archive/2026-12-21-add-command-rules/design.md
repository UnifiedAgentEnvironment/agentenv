# Command rules design

## Contract and validation

Use the framework's `project.commandRules` and profile-level `commandRules` fields. Represent each rule as a command prefix, decision, optional agent list, and optional justification. Normalize whitespace and remove a single trailing `*` token for comparison. Reject empty commands, other wildcards, quoting, shell operators, redirections, substitutions, and environment assignments. Validate the decision and agent IDs before any output is changed. Reject `project.paths[].commandRules` even if empty.

Keep the field optional in V2. Reject unknown fields within a rule and reject malformed rules rather than dropping a restriction. Preserve rules through config load and save. Native settings remain a separate layer.

## Resolution and approvals

Collect project rules and rules from forced and selected profiles. Apply path-selected rules at root and report their activation as INFO. Filter by configured agent, then group by normalized tokens and agent. Choose `deny` over `ask` over `allow` independent of source order. Keep different prefixes separate for the native agent to evaluate.

Use a `commandRules` list in each root `selections.yaml` entry for approved `allow` rule snapshots. Each snapshot uses the same fields as a rule. Match the Marketplace source, profile ID, root scope, normalized tokens, decision, agent set, and justification. A changed rule requires a new approval. Missing entries mean no approvals. Existing hook selections and files without this list remain valid. Interactive config exposes explicit approval and revocation per optional rule; apply only reads recorded choices.

## Native output and ownership

For Claude Code, use `Bash` on macOS and Linux and `PowerShell` on Windows. Remove previously owned entries from the managed home before overlaying native Marketplace and project settings, then add current rules to the corresponding permission arrays without duplicates. Record only entries actually added by AgentEnv in local state under `.agents/`. Preserve pre-existing and newly supplied native entries, including identical entries, and all unrelated settings during rule reconciliation. The existing native overlay still replaces arrays supplied by a native settings source. Validate existing file types and contents before writing.

For Codex, write `rules/agentenv-managed.rules` under the managed Codex home. Begin with a generated, do-not-edit notice and emit safely escaped `prefix_rule` calls with literal token lists and the native decision. Rewrite this owned file each apply, including when there are no remaining rules. Never modify `default.rules`. Report a conflicting unowned destination instead of overwriting it.

Write files and ownership state atomically where possible, and report errors without claiming a successful reconciliation. Only render for configured agents. Dry-run computes the same plan without modifying settings, rule files, or state.

## Native verification

The installed Codex CLI can check rule fixtures with `codex execpolicy check --rules <file> -- <command>`. A local check with Codex 0.177.4 confirmed `allow`, `prompt`, and `forbidden` for literal prefixes and no match for `git -C . push` against `git push`. This checks matching, not sandbox enforcement. Claude Code documents the `Bash` and `PowerShell` rule forms. Verify Windows PowerShell behavior on a Windows runner before shipping; the local macOS check cannot establish it.

See the [Codex rules reference](https://developers.openai.com/codex/rules/) and [Claude Code permissions reference](https://code.claude.com/docs/en/permissions). Verify managed-home discovery separately from the explicit `--rules` fixture check.

Codex rules are experimental and apply to requests outside the sandbox. Report an unrenderable rule and stop before writing affected output rather than approximating it. These rules do not replace sandboxing or managed policy.
