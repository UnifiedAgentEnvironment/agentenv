## ADDED Requirements

### Requirement: Resolve the Spec Kit initialization directory

When Spec Kit is enabled, AgentEnv SHALL set `SPECIFY_INIT_DIR` to the canonical specification owner root for every agent start, including starts from configured project paths.

#### Scenario: Start with private Spec Kit

- **WHEN** an agent starts in a Dual Repository workspace with Spec Kit in Config
- **THEN** `SPECIFY_INIT_DIR` points to the config directory

#### Scenario: Start with Spec Kit alongside code

- **WHEN** an agent starts in a Dual Repository workspace with Spec Kit in Code or a Single Repository workspace using Spec Kit
- **THEN** `SPECIFY_INIT_DIR` points to the target root, which is also the config directory in Single Repository

### Requirement: Start only under the registered layout and location

AgentEnv SHALL verify both effective manifest fields against the workspace registration before starting a native agent. A pending relocation recovery SHALL prevent launch.

#### Scenario: Start after changing the manifest layout by hand

- **WHEN** the effective layout in the manifest differs from the registered layout
- **THEN** start reports the mismatch and returns before launching the agent

#### Scenario: Start during an unresolved specification relocation

- **WHEN** the specification location differs from the registration or a previous move requires recovery
- **THEN** start reports the mismatch or recovery and returns before launching the agent
