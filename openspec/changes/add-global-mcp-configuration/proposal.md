# Configure MCP servers globally

## Why

MCP servers can be defined independently of plugins. AgentEnv needs one
project-wide configuration surface for standalone servers, plugin server
selection and servers supplied by Marketplace profiles.

## What changes

- Add global stdio and Streamable HTTP definitions and per-plugin server
  selection. Profiles provide the same definitions using Marketplace trust
  and saved choices.
- Show profile configuration as a list with Status, Type and Information.
  Hooks, command rules and MCP servers have type-specific details.
- Generate Claude project MCP configuration and Codex project TOML.
  Claude uses strict MCP loading and explicitly receives selected plugin
  servers. Codex retains native plugin ownership.
- Generate sandbox and permission defaults in isolated agent homes.
  Remove native agent settings from the Config editors and examples.
- Update the Framework contracts and dummy repository documentation.

## Impact

The optional project and profile fields extend `uae@v2`. Existing native
settings files are legacy inputs and require review. Existing Claude plugin
servers skipped by the previous strict launch remain disabled during
migration. Codex plugin opt-outs are preserved where present in native
configuration.
