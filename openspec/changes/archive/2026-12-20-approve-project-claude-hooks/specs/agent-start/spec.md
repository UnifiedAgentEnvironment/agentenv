## ADDED Requirements

### Requirement: Start Claude with configured hooks

A managed Claude start SHALL use the managed home with `--setting-sources user` and verify that enabled hooks are present in its native settings. It SHALL stop the managed start and report the cause when it detects missing, modified, disabled or unsupported managed hooks. It SHALL preserve native workspace trust and managed policy.

#### Scenario: Start with enabled hooks

- **WHEN** the managed settings match the project's enabled hooks
- **THEN** AgentEnv starts Claude with those hooks configured and no additional per-hook approval

#### Scenario: Native policy prevents execution

- **WHEN** a detectable native setting prevents an enabled hook from running
- **THEN** AgentEnv reports the blocker and does not present the environment as ready

#### Scenario: Workspace trust

- **WHEN** Claude requires native workspace trust
- **THEN** Claude controls that decision and AgentEnv does not bypass it
