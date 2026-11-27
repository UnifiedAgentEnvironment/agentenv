# Shared instructions

## Requirements

### Requirement: Copy and augment private instruction templates

The demo checkout SHALL use `instructions/AGENTS.md` from the private configuration as the root instruction template. AgentEnv SHALL append a table of active standalone skills to generated instructions. The private template SHALL remain unchanged.

#### Scenario: Apply private guidance

- **WHEN** `instructions/AGENTS.md` changes after an apply
- **THEN** doctor reports drift and apply refreshes the managed checkout copy
