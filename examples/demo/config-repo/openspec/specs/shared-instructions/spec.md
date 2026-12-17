# Shared instructions

## Requirements

### Requirement: Copy and augment private instruction templates

The demo checkout SHALL use `.agentenv/agents/codex/AGENTS.md` from the private configuration as the Codex root instruction template. Claude Code uses the sibling agent directory's `CLAUDE.md` to import the generated root guidance. AgentEnv SHALL append a table of active standalone skills to generated instructions. The private template SHALL remain unchanged.

#### Scenario: Apply private guidance

- **WHEN** `.agentenv/agents/codex/AGENTS.md` changes after an apply
- **THEN** doctor reports drift and apply refreshes the managed checkout copy
