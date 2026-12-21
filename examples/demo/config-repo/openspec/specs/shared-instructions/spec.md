# Shared instructions

## Requirements

### Requirement: Copy and augment private instruction templates

The demo checkout SHALL use `.agentenv/agents/AGENTS.md` from the private configuration as the shared root instruction template for Codex and Claude Code. AgentEnv SHALL generate no `CLAUDE.md`. AgentEnv SHALL append a table of active standalone skills to generated instructions. The private template SHALL remain unchanged.

#### Scenario: Apply private guidance

- **WHEN** `.agentenv/agents/AGENTS.md` changes after an apply
- **THEN** doctor reports drift and apply refreshes the managed checkout copy
