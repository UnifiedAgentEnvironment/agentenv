## ADDED Requirements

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

## MODIFIED Requirements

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
