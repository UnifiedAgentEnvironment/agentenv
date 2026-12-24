## MODIFIED Requirements

### Requirement: Path settings and skill details

Path Configuration SHALL use a 40-character navigation column beside a
details column. Enter or Right SHALL expand only the focused path. Left or Esc
SHALL collapse the tree. Each scope SHALL show Relative Path, Instructions and
Command Rules. The global scope SHALL additionally show Plugins and MCP
Servers before Profiles and Skills. Other scopes SHALL omit editable Plugins
and MCP controls and show project wide command rules read only.

#### Scenario: Edit instructions for a scope

- **WHEN** a user opens Instructions under Global or a project path
- **THEN** the details column shows a multiline preview and opens a large editor directly
- **AND** Global edits `.agentenv/agents/AGENTS.md` and a project path edits `.agentenv/agents/paths/<project-path>/AGENTS.md`
- **AND** Esc returns to the preview, Shift+Up/Down scrolls it, and save or discard follows the project configuration workflow
- **AND** changing a path keeps its draft at the new location without overwriting existing instructions
- **AND** renaming or removing a path preserves its existing private template for review

#### Scenario: Inspect configured profiles and skills

- **WHEN** a user opens a path's Profiles or Skills
- **THEN** Profiles reserves eight detail rows separated from the list by a blank row, shows ID and name together and leaves a blank row after the heading
- **AND** Enter or Right on a profile opens its configuration list and shows the selected item's details
- **AND** Skills combines global and scoped skills in one table with `[G]` or `[P]` in the Scope column and reserves 15 detail rows after a blank row
- **AND** Skill Details always shows Type, Source, Ref, Sparse and Name, displaying `-` for unset values
- **AND** Sparse is editable for GitHub and remote skills and the details pane leaves room for the description

#### Scenario: Expand path settings

- **WHEN** a user opens a path from the Path Configuration list
- **THEN** the editor expands only that path and shows its relative path and, after a blank row, its absolute Resolved location, wrapping long paths
- **AND** the global scope resolves to the target root and the path browser displays locations relative to that root

### Requirement: Configure project paths and scoped selections

Path Configuration SHALL retain the nonremovable `/ (global)` scope. Other
paths SHALL be added with `a`, removed with `x`, and stored relative to the
target. Each scope SHALL offer profiles and skills. Root selections SHALL be
inherited and locked for child paths. Disabling a profile SHALL clear its
item selections in that scope. MCP servers SHALL be configured only at root.

#### Scenario: Browse and change a scoped selection

- **WHEN** the user browses an expanded project path
- **THEN** the tree uses short branches and a fixed left marker, Left and Right navigate except during input, and changing a parent selects its first child
- **AND** the profile table shows Status, Marketplace and Name above the profile metadata and available approval controls
- **AND** skills show Scope, Name, Type and Source, and local entries can be added, edited and removed
- **AND** a Marketplace skill is stored with `type: marketplace`, the Marketplace ID as `source`, and its `name`
- **AND** saved YAML omits unset optional values

#### Scenario: Inspect global plugins

- **WHEN** the user opens Plugins under `/ (global)`
- **THEN** the list uses registered Marketplaces and shows the selected plugin's name, description, version, and available owner and license in a nine row panel below a blank row

#### Scenario: Edit project command rules

- **WHEN** the user opens Command Rules in the global scope
- **THEN** the TUI lists the project's rules and shows the selected rule's command, decision, agents and justification
- **AND** `a` creates a rule, Enter edits it, and `x` removes it
- **AND** the editor supports allow, ask and deny, all configured agents or an explicit agent selection, and an optional justification
- **AND** saving validates the rule before changing the manifest, while Esc discards the draft
- **AND** rules declared by Marketplace profiles remain in the profile view

#### Scenario: Browse plugin hooks

- **WHEN** the user selects a global plugin and presses Enter or Right
- **THEN** the details view shows its hooks and MCP servers with their source
- **AND** hooks remain read only and individual MCP servers can be selected in the global MCP view

#### Scenario: Browse a project path

- **WHEN** a user adds a path beneath the selected target
- **THEN** the browser permits navigation and directory creation only inside the target checkout

### Requirement: Edit a Marketplace and its profiles

The Marketplace editor SHALL expose profile MCP definitions alongside hooks
and command rules. Native agent settings SHALL no longer be editable.

#### Scenario: Open a profile

- **WHEN** a user opens a profile
- **THEN** the tree shows Information, Relative Path, MCP Servers, Command Rules and Hooks

#### Scenario: Edit profile settings and hooks

- **WHEN** a Marketplace author adds or edits a profile MCP, hook or rule
- **THEN** the editor shows the fields applicable to that type
- **AND** MCP definitions are saved to the profile's `mcpServers` list

#### Scenario: Save or discard Marketplace edits

- **WHEN** the user saves or discards edits
- **THEN** a valid draft is saved only when requested
- **AND** conflicting external changes or invalid fields prevent saving

### Requirement: Select profile hooks and command rules in Config

The profile view SHALL list hooks, command rules and MCP servers with Status,
Type and Information columns. The detail panel SHALL show fields for the
selected type and the selection origin. Eligible items SHALL default to
selected for trusted Marketplaces and unselected for untrusted ones.
Toggling an item SHALL record an explicit choice. Root selections SHALL remain
locked in path views.

#### Scenario: Select a command rule

- **WHEN** the project lead selects a rule from an enabled profile
- **THEN** Config shows its command, decision, agents and justification before saving the selection
- **AND** the selection records the matching rule snapshot and scope

#### Scenario: Select a hook

- **WHEN** the project lead toggles a hook in an enabled profile
- **THEN** Config saves or removes its ID for the profile and scope
- **AND** Git hooks are offered only at root

#### Scenario: Select a profile MCP

- **WHEN** the project lead toggles an MCP in a root profile
- **THEN** Config records the choice and connection snapshot
- **AND** the detail view shows transport, command or URL, arguments and environment references as applicable
- **AND** a path-only profile shows its MCPs as unavailable for that scope

#### Scenario: Show the path notice

- **WHEN** the user opens profile configuration for a non-global path
- **THEN** Config shows a red informational line explaining that hooks and rules are registered at project root, AI hooks run in the selected path, and command rules apply project wide
- **AND** the line wraps when space is limited

#### Scenario: Show the global view

- **WHEN** the user opens global profile configuration
- **THEN** Config omits the path notice

## ADDED Requirements

### Requirement: Configure global MCP servers

Config SHALL provide an MCP Servers view under `/ (global)` for project
definitions and selected plugins' servers. Users SHALL add, edit and remove
project definitions and toggle individual plugin servers. Native agent
settings SHALL be managed by AgentEnv.

#### Scenario: Edit a server

- **WHEN** a user selects a transport
- **THEN** the editor shows only the fields applicable to that transport


### Requirement: Edit MCP definitions

The project and Marketplace editors SHALL share a transport-aware MCP editor.
Type SHALL be the first field and use a confirmed selection list. Environment
and header entries SHALL be editable as key-value pairs. An empty environment
value SHALL forward the variable with the same name. The editor SHALL provide
OAuth and Permissions submenus and mask client secrets. The Permissions page
SHALL accept space-separated allow and deny tool names and a default approval
mode.

#### Scenario: Save an MCP draft

- **WHEN** the user leaves a valid MCP definition with Esc
- **THEN** the definition is kept in the current draft
- **AND** an invalid definition remains open with an error

#### Scenario: Reorder MCP definitions

- **WHEN** the user selects a standalone MCP server and presses F5 or F6
- **THEN** the server moves within the ordered list
