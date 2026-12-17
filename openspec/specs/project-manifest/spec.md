# Private project manifest

**Contract version:** 2.0.0

## Purpose

Define this implementation's parsing, validation, and serialization behavior for the framework's `.agentenv/project.yaml` contract. The normative manifest shape, field meanings, and configuration repository layout are maintained in the [Framework Project configuration contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md).

## Requirements

### Requirement: Parse and emit the current project shape

AgentEnv SHALL read and emit manifests at `.agentenv/project.yaml` using the framework contract `uae@v2`. Relative local repository, Marketplace, skill, specification, and documentation paths SHALL resolve from the configuration directory root. This implementation SHALL default a newly created manifest's `version` to `0.1.0` and SHALL use the supported agent IDs `codex` and `claude-code`.

The runtime MAY normalize this public structure internally. Existing manifests with string agents or `project.environmentVariables`, `project.specification`, `project.documentation`, and `project.plugins` SHALL remain readable. The config editor SHALL save the current public structure.

The editor SHALL indent block sequences two spaces beyond their owning mapping key. It SHALL preserve the manifest's values when formatting and validate the serialized result before saving. Marketplace `artefacts` SHALL be a list of discovered catalog kinds (`agents`, `plugins`, `mcp`, `skills`), preferably in flow style. The editor SHALL omit kinds that were not found or whose source could not be resolved. Legacy boolean-object lists SHALL remain readable. The `agentenv` and `plugins` settings control integration independently of the informational list.

Enabled Arc42 and ADR directories SHALL be linked to each configured checkout project root. Enabling either SHALL add a root AGENTS.md rule identifying available ADR, Arc42, and specification locations and resolving conflicts in the order ADRs > Arc42 > specifications.

Creating a private project SHALL create `docs/arc42` and `docs/adr`, or their configured paths, only when the corresponding specification is enabled.

#### Scenario: Root project

- **WHEN** `project.paths` is absent or `[]`
- **THEN** the repository root is the only project root

#### Scenario: Monorepo

- **WHEN** `project.paths` contains `frontend` and `backend`
- **THEN** those paths are resolved relative to the code repository root and must exist there

#### Scenario: Project-wide plugin

- **WHEN** `plugins` declares `spring-boot@team-catalog`
- **THEN** apply installs it once in the managed agent home shared by all starts in that repository

### Requirement: Accept explicit Git and marketplace sources

The parser SHALL accept the repository and Marketplace source forms defined by the [framework contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md). It SHALL reject malformed Git syntax, including `git@https://...`, and report the manifest field that contains the invalid source. Marketplace identity SHALL be resolved from the registered native Marketplace catalog rather than an implementation-assigned ID.

#### Scenario: Remote marketplace at a branch

- **WHEN** a remote marketplace declares `source: https://host/owner/repo.git` and `ref: main`
- **THEN** AgentEnv passes that source and ref to the applicable native agent marketplace command

### Requirement: Omit unset optional source values

Config SHALL omit unset optional fields such as `ref` and `sparse` when serializing `.agentenv/project.yaml`. It SHALL NOT write YAML `null` values for these optional fields. This applies consistently to repository, Marketplace, and standalone skill declarations.

#### Scenario: Save a local repository without a ref

- **WHEN** a local repository has no ref value
- **THEN** the serialized repository contains its `type` and `source` but no `ref` key

### Requirement: Validate scopes, variables, and plugin references

AgentEnv SHALL validate manifest values against the framework contract. It SHALL additionally require Marketplace and plugin agent filters to refer to declared agents, resolve plugin selectors against registered native Marketplace names, reject duplicate environment variable keys, and reject unsafe project and sparse paths. The implementation SHALL continue to read the legacy `plugins: false` Marketplace flag. When an optional value such as `ref` or `sparse` is unset, serialization SHALL omit it instead of writing YAML `null`.

#### Scenario: Plugin names an absent native marketplace

- **WHEN** a project plugin uses `frontend-react@team-market` but the configured sources register another native name
- **THEN** apply fails and names the plugin, missing native name, and names that were registered

### Requirement: Resolve project paths

Each configured project path SHALL resolve relative to the selected checkout root and SHALL identify an existing directory before apply completes.

#### Scenario: Apply a monorepo configuration

- **WHEN** the framework manifest declares `frontend`, `backend`, and `playwright` paths
- **THEN** AgentEnv resolves each beneath the same checkout root and reports missing or unsafe paths with the relevant manifest field
