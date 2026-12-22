# Add sparse checkout for Git skills

## Why

Standalone skills can come from large repositories containing many unrelated
skills. AgentEnv currently fetches and checks out the full tree to resolve a
single skill. For example, `github/awesome-copilot` contains
`skills/git-commit/SKILL.md` alongside many other skills.

## What changes

- Propose an optional `sparse` directory on Git-backed standalone skill
  declarations, relative to the repository root.
- Use Git sparse checkout for the selected directory and its assets. Request
  a blob-filtered fetch when supported to reduce network transfer.
- Keep the selected directory in the verified local cache and preserve the
  existing behavior when `sparse` is absent.
- Expose the field in the project editor and document it in the framework
  contract and examples if the proposal is approved.

## Example

```yaml
skills:
  - type: github
    source: github/awesome-copilot
    name: git-commit
    sparse: skills/git-commit
```

## Impact

This is an optional V2 manifest extension. Older AgentEnv versions may reject
it. The implementation would affect source preparation, skill resolution,
cache identity, diagnostics, the configuration editor, and the framework
project configuration contract. No behavior changes until the change is
implemented.
