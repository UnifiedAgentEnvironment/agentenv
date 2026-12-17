# Private project manifest

**Contract version:** 2.0.0

## Purpose

Define this implementation's parsing, validation, and serialization behavior for the framework's `.agentenv/project.yaml` contract. The normative manifest shape, field meanings, and configuration repository layout are maintained in the [Framework Project configuration contract](https://github.com/UnifiedAgentEnvironment/framework/blob/main/docs/PROJECT-CONFIGURATION.md).

## Requirements

### Requirement: Parse and emit the current project shape

AgentEnv SHALL read and emit `.agentenv/project.yaml` using `uae@v2`. Local repository, Marketplace, and skill references SHALL continue to resolve from the config root. Specification and documentation paths SHALL use the root determined by the layout and specification location. New projects SHALL default to manifest version `0.1.0` and use the supported agents `codex` and `claude-code`.

#### Scenario: Preserve the public format

- **WHEN** the editor saves a manifest, including one originally using string agents or legacy `project.environmentVariables`, `project.specification`, `project.documentation`, or `project.plugins`
- **THEN** the editor emits the current public structure, preserves its values, indents block sequences two spaces beyond the owning key, and validates the serialized result
- **AND** internal normalization is allowed during read and editing

#### Scenario: Serialize Marketplace metadata

- **WHEN** the editor saves Marketplace declarations
- **THEN** `artefacts` lists only discovered kinds from the resolved source (`agents`, `plugins`, `mcp`, `skills`), preferably in flow style, and the editor still reads the legacy boolean-object form
- **AND** the `agentenv` and `plugins` settings independently control integration

#### Scenario: Enable Arc42 or ADR documentation

- **WHEN** a project enables either Arc42 or ADR
- **THEN** apply prepares the enabled path and uses the layout to choose links or the original checkout directory
- **AND** the root AGENTS.md rule identifies available ADR, Arc42, and specification locations and resolves conflicts in the order ADRs > Arc42 > specifications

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

### Requirement: Declare layout and specification location independently

The V2 manifest SHALL accept top-level `projectLayout: single|dual` with default `dual`. Dual SHALL require `project.repository` and SHALL accept `specificationLocation: config|code` with default `config`. Single SHALL omit `specificationLocation` and `project.repository`. The editor SHALL save the effective layout and, for Dual, the effective location explicitly.

#### Scenario: Open a legacy V2 manifest

- **WHEN** a V2 manifest has its repository declaration and omits both new fields
- **THEN** AgentEnv resolves the effective values to `dual` and `config`

#### Scenario: Apply defaults independently

- **WHEN** a dual manifest with a repository omits `specificationLocation`
- **THEN** AgentEnv uses `config` as its specification location

#### Scenario: Infer Dual for a manifest with an explicit location

- **WHEN** a manifest has a repository and `specificationLocation: code` but omits `projectLayout`
- **THEN** AgentEnv uses the default `dual` layout and the declared `code` location

#### Scenario: Save a single repository

- **WHEN** the editor saves Single
- **THEN** it writes `projectLayout: single` and omits both `specificationLocation` and `project.repository`

#### Scenario: Save a dual repository

- **WHEN** the editor saves Dual
- **THEN** it writes `projectLayout: dual`, the chosen `specificationLocation`, and the repository declaration

#### Scenario: Diagnose an incompatible declaration

- **WHEN** a Dual manifest omits its repository declaration, a Single manifest declares a repository or location, or either field has an unsupported value
- **THEN** validation identifies the incompatible or missing field and the supported combination

### Requirement: Preserve the layout of an existing manifest

Normal config saves SHALL preserve an explicit layout already present on disk. If the field is absent, the first successful save SHALL write the selected or default layout. For a registered project with no explicit layout, the editor SHALL use only the layout recorded or inferred for that registration.

#### Scenario: Save an unrelated change to an established project

- **WHEN** a user saves edits to an existing manifest that already has an explicit layout
- **THEN** its recorded layout stays the same and any concurrent conflicting assignment is reported before saving

#### Scenario: Explicitly record the layout of a legacy registration

- **WHEN** a legacy registered project opens config with no layout field
- **THEN** the first editor save records the registered or inferred layout and location
- **AND** the editor writes `projectLayout: dual` and `specificationLocation: config` for the legacy pair

### Requirement: Anchor specification paths to their owner

Specification, Arc42, and ADR paths SHALL resolve from the config root in Dual with location Config, from the target root in Dual with location Code, and from the common root in Single. Portable validation SHALL check relative path syntax without requiring a target. Filesystem validation SHALL reject paths escaping the resolved owner.

#### Scenario: Resolve one relative documentation path in every configuration

- **WHEN** the manifest declares `docs/adr`
- **THEN** Dual with Config uses `<config-dir>/docs/adr`, Dual with Code uses `<target-dir>/docs/adr`, and Single uses the common root

#### Scenario: Reject an escaping documentation path

- **WHEN** a documentation directory uses a traversal path or a symlink ancestor would resolve it outside the owner root
- **THEN** AgentEnv reports the field and owner root and leaves the external directory untouched

### Requirement: Serialize the selected specification framework

The public specification list SHALL omit `framework` when `spec-driven` is false. When enabled, it SHALL record the selected framework as `openspec` or `speckit`. OpenSpec uses `openspec/` and Spec Kit uses `specs/` together with its `.specify/` metadata directory.

#### Scenario: Disable Spec-Driven

- **WHEN** the editor saves None for Spec-Driven
- **THEN** the public manifest contains `spec-driven: false` without a framework or path
