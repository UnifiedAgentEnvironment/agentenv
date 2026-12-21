## ADDED Requirements

### Requirement: Configure Marketplace AgentEnv trust

Each project Marketplace entry SHALL accept a boolean `agentenv` and a boolean `trusted`. Both SHALL default to false when omitted. `agentenv: true` explicitly enables catalog discovery and profile use. `trusted: true` permits automatic AgentEnv profile activation and selection defaults for that configured source. Trust SHALL have no effect when AgentEnv is disabled and SHALL NOT enable it. Native plugin registration remains independently controlled by `plugins`.

#### Scenario: Omit both flags

- **WHEN** a Marketplace entry omits `agentenv` and `trusted`
- **THEN** AgentEnv does not load its profiles or grant automatic selection
- **AND** native plugin registration follows its own setting

#### Scenario: Opt in without trusting the source

- **WHEN** a Marketplace declares `agentenv: true` and omits `trusted` or sets it to false
- **THEN** its catalog is available for explicit profile and item selection
- **AND** its forced profiles and items are not automatically activated

#### Scenario: Trust without enabling AgentEnv

- **WHEN** a Marketplace declares `trusted: true` and omits `agentenv` or sets it to false
- **THEN** AgentEnv does not load profiles from that entry

#### Scenario: Save an explicit trust choice

- **WHEN** the project lead saves a Marketplace with AgentEnv and trust enabled
- **THEN** the manifest preserves both boolean choices for that source
- **AND** omitted or false trust never grants automatic activation
