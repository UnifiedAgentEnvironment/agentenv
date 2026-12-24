# MCP configuration format

## Status

Implemented for project and profile definitions. Native output is written to
`.mcp.json` for Claude Code and `.codex/config.toml` for Codex. The examples below
record the requested target shapes. No example server is installed.

## Portable model

Keep `project.mcpServers` and profile `mcpServers` as ordered lists. Each
server applies to both configured agents. Remove the per-server `agents`
selector. Use `type` as a discriminator and validate fields for the selected
transport. Keep plugin-server selection separate. A plugin selection applies
to every configured agent for which that plugin provides the server.

Proposed fields

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | string | Stable identifier, unique in the effective configuration |
| `type` | `stdio` or `http` | Transport |
| `enabled` | boolean, optional | Defaults to true for project definitions |
| `command`, `args`, `cwd`, `env` | stdio only | Executable, argument list, working directory and environment pairs |
| `url`, `headers`, `headersHelper`, `oauth` | http only | Endpoint and authentication inputs |
| `toolTimeoutMs` | positive integer, optional | Maximum tool-call duration in milliseconds |
| `permissions.allow`, `permissions.deny` | optional tool-name lists | Tool restrictions converted for both agents |
| `permissions.defaultApproval` | optional Codex mode | Default approval behavior for Codex tools |
| `claude`, `codex` | optional objects | Native capabilities without an equivalent in the other agent |

Require `command` for stdio and `url` for HTTP. Reject fields from the other
transport. `enabled` on a project definition is independent of profile selection.
Resolve relative paths against the code checkout and verify each native
client's path handling before choosing the emitted representation.

`env` and `headers` are key-value maps of strings. The editor shows a pair per
row. An empty environment value in the editor is a shortcut for the same-name
reference, for example `MYPASSEDKEY: "${MYPASSEDKEY}"`. Store the reference, not
the secret. The editor explains this shortcut. An empty literal can be supplied directly in YAML.

For Codex, a whole-value `${VAR}` header becomes `env_http_headers` with
`VAR` as its value. A literal becomes `http_headers`. The special header
`Authorization: Bearer ${TOKEN}` becomes `bearer_token_env_var = "TOKEN"`.
Claude receives the original header string. Reject duplicate header names
case-insensitively and conflicting Authorization sources. A mixed value such
as `prefix-${VAR}` cannot be expressed as a Codex `env_http_headers` entry.
Report it before writing rather than passing the template as a variable name.
Recognize valid environment variable names only. A raw Authorization reference
without the `Bearer ` prefix is an ordinary `env_http_headers` entry.

For stdio, the argument field accepts a command-line-style string and stores
an array. Split unquoted whitespace, preserve quoted arguments and empty quoted
arguments, and reject unclosed quotes. Do not expand shell variables or run a
shell. Formatting an existing array and parsing it again must preserve every
argument, including spaces and Windows paths.

`oauth` contains optional `clientId`, `clientSecret`, `callbackPort` and
`scopes` (a list). Open a dedicated OAuth submenu to edit them. Do not expose
`authServerMetadataUrl`, `mcp_oauth_callback_url` or per-server callback URLs.
Rely on `.well-known` discovery and the native loopback callback defaults.
Leave `callbackPort` unset unless a registered client needs a fixed port.

`clientSecret` is temporary for initial tests. Mask it in the editor and
previews and redact it from logs. A configured secret requires a client ID.
It may be stored in project configuration and, for Codex, in the generated
TOML. Do not commit real secrets. A later change will move secrets out of
configuration. Claude stores client secrets through its native `--client-secret` registration flow. AgentEnv supplies the secret through `MCP_CLIENT_SECRET`, tracks a fingerprint and does not put it in `.mcp.json`. A live OAuth login requires a real provider and has not been verified by the automated tests.

Keep native-only properties under `claude` and `codex`. Proposed properties
include `claude.alwaysLoad`,
`codex.auth`, `codex.required`, `codex.startupTimeoutMs`,
`codex.startupReadiness` and `codex.tools`. Tool policy contains optional
`enabled`, `disabled`, `defaultApproval` and `approvalByTool` values.
Native-specific properties apply only to their named output. An empty object
leaves native defaults intact.

The Permissions submenu accepts tool names separated by spaces. The default
approval field accepts Codex's current modes `auto`, `prompt`, `writes` and
`approve`. Claude has no matching default-approval field.

Illustrative portable definition using the supplied values

```yaml
mcpServers:
  - id: max-remote-server
    type: http
    enabled: true
    url: https://mcp.example.com/mcp
    headers:
      X-Custom-Header: statischer-wert
      X-Api-Key: "${API_KEY}"
    oauth:
      clientId: mein-oauth-client-id
      callbackPort: 8080
    toolTimeoutMs: 120000
    permissions:
      allow: [get_file, search_components]
      deny: [delete_item]
      defaultApproval: prompt
    claude:
      alwaysLoad: true
    codex:
      auth: oauth
      required: false
      startupTimeoutMs: 30000
      startupReadiness: connection
      tools:
        approvalByTool:
          delete_item: prompt
  - id: max-local-server
    type: stdio
    command: /usr/local/bin/npx
    args: [-y, "@modelcontextprotocol/server-filesystem", ./src]
    cwd: ./backend
    env:
      API_KEY: "${API_KEY}"
      NODE_ENV: production
      PATH: "${PATH}"
    toolTimeoutMs: 60000
    claude:
      alwaysLoad: false
    codex:
      required: false
      startupTimeoutMs: 30000
```

This example uses a same-name environment reference for Codex. The requested
`API_KEY <- MY_SECRET_KEY` alias is covered by the compatibility rule below.
`headersHelper` and headers can coexist when they do not supply conflicting
credentials.

## Field comparison and conversion

| Portable field | Claude Code | Codex |
| --- | --- | --- |
| `id` | key under `mcpServers` | key under `mcp_servers` |
| `type` | explicit `stdio` or `http` | inferred from `command` or `url` |
| `enabled` | omit disabled server from generated file | `enabled` |
| `command`, `args` | same keys | same keys |
| `cwd` | AgentEnv stdio adapter | `cwd` |
| `env` literal | `env` | `env` |
| `env` reference | `env.KEY: ${VAR}` | `env_vars` when source and destination names match |
| `url` | `url` | `url` |
| `headers` literal | `headers` | `http_headers` |
| `headers` reference | `headers.KEY: ${VAR}` | `env_http_headers` |
| `headersHelper` | `headersHelper` | `http_headers_helper` |
| `headers.Authorization: "Bearer ${VAR}"` | unchanged header | `bearer_token_env_var` |
| `oauth.clientId`, `callbackPort`, `scopes` | `oauth.clientId`, `callbackPort`, space-separated `scopes` | `oauth.client_id`, `oauth.callback_port`, server-level `scopes` |
| `oauth.clientSecret` | native credential store, provisioning needs verification | `oauth.client_secret` |
| `toolTimeoutMs` | `timeout` in milliseconds | `tool_timeout_sec` in seconds |
| `permissions.allow` | `.claude/settings.json permissions.allow`, qualified as `mcp__<server>__<tool>` | `enabled_tools` |
| `permissions.deny` | `.claude/settings.json permissions.deny`, qualified as `mcp__<server>__<tool>` | `disabled_tools` |
| `permissions.defaultApproval` | no equivalent | `default_tools_approval_mode` |
| generated server IDs | `.claude/settings.json enabledMcpjsonServers` | no equivalent |
| `claude.alwaysLoad` | `alwaysLoad` | no equivalent |
| `codex.auth` | no equivalent | `auth` |
| `codex.required` | no equivalent | `required` |
| `codex.startupTimeoutMs` | no equivalent | `startup_timeout_ms` in milliseconds |
| `codex.startupReadiness` | no equivalent | `startup_readiness` |
| `codex.tools.approvalByTool` | no equivalent in the MCP file | `tools.NAME.approval_mode` |

### Compatibility rules

- A same-name reference such as `API_KEY: "${API_KEY}"` becomes `API_KEY` in
  Codex `env_vars`. A literal becomes an `env` entry. An alias such as
  `API_KEY: "${MY_SECRET_KEY}"` cannot be represented directly in `env_vars`.
  AgentEnv uses its stdio adapter to rename the forwarded variable at process start. Never resolve environment references into generated files. The
  temporary explicit OAuth client secret is the exception described above.
- Claude documents `timeout` for tool calls and HTTP request response limits.
  Codex separates startup and tool timeouts. Do not infer a startup timeout
  from a tool timeout. Convert units explicitly and reject values the target
  cannot represent precisely. Claude's per-server timeout requires at least
  1000 ms.
- Claude's `alwaysLoad` controls tool deferral. Codex's
  `startup_readiness` controls connection versus cached catalog readiness.
  These settings have different effects.
- Codex supports default and per-tool approval modes `auto`, `prompt`, `writes`, and `approve`.
  The supplied `always` value is not a documented mode. Use `prompt` for
  the intended per-tool confirmation. Disabled tools take precedence over the
  enabled list. Claude's allow and deny rules are written into project
  `.claude/settings.json`. Generated project server IDs are added to
  `enabledMcpjsonServers` so they can be approved after workspace trust.
- Validate `codex.auth` as `oauth` or `chatgpt`, `startupReadiness` as
  `connection` or `catalog`, and all tool approval values against the same
  documented approval modes. An omitted tool list and an empty list remain
  distinct where the native client distinguishes them.
- Codex `auth` is a fallback, with explicit bearer tokens and authorization
  headers taking precedence. `chatgpt` is intended for trusted first-party
  origins. Validate conflicting explicit Authorization sources. Helpers and
  static headers may coexist when their keys do not conflict.
- The installed Claude CLI ignored `cwd` during an isolated process probe. AgentEnv's stdio adapter changes directory before executing the command. The generated Claude command points to the installed AgentEnv executable.
- Preserve omitted values as omitted. Unsupported common settings produce a
  diagnostic before writing. Native-only settings are intentionally scoped to
  one adapter and should be labeled as such in the editor.
- Claude supports variable expansion in more fields than Codex. Validate
  templates before conversion. Do not write unresolved templates into Codex
  literal fields that would pass them through unchanged.

## Requested native target shapes

Claude `.mcp.json` uses the following keys. The two examples are combined here
for readability. For a configured `cwd`, AgentEnv emits an adapter command as described above.

```json
{
  "mcpServers": {
    "max-remote-server": {
      "type": "http",
      "url": "https://example.com",
      "headers": {"X-Custom-Header": "statischer-wert"},
      "headersHelper": "./scripts/get-auth-header.sh",
      "oauth": {
        "clientId": "mein-oauth-client-id",
        "callbackPort": 8080
      },
      "timeout": 30000,
      "alwaysLoad": true
    },
    "max-local-server": {
      "type": "stdio",
      "command": "/usr/local/bin/node",
      "args": ["./server.js", "--port", "3000"],
      "env": {"API_KEY": "${MY_SECRET_KEY}", "NODE_ENV": "production"},
      "cwd": "./backend",
      "timeout": 15000,
      "alwaysLoad": false
    }
  }
}
```

Codex `.codex/config.toml` uses the following keys. The requested `always`
approval is represented by the documented `prompt` value. Put server-level
keys before nested tables so they do not accidentally become environment
variables.

```toml
[mcp_servers.max_remote_server]
url = "https://mcp.example.com/mcp"
auth = "oauth"
bearer_token_env_var = "MY_MCP_TOKEN"
http_headers = { "X-Custom-Header" = "wert" }
env_http_headers = { "X-Api-Key" = "API_KEY" }
http_headers_helper = "./scripts/get-token.sh"
enabled = true
required = false
startup_timeout_sec = 30
tool_timeout_sec = 120
startup_readiness = "connection"
enabled_tools = ["read_data", "search", "delete_item"]
disabled_tools = ["delete_item"]
default_tools_approval_mode = "writes"

[mcp_servers.max_remote_server.tools.delete_item]
approval_mode = "prompt"

[mcp_servers.max_remote_server.oauth]
client_id = "mein-oauth-client-id"
client_secret = "<temporary test secret>"
callback_port = 8080

[mcp_servers.max_local_server]
command = "/usr/local/bin/npx"
args = ["-y", "@modelcontextprotocol/server-filesystem", "./src"]
cwd = "./backend"
env_vars = ["PATH", "HOME", "API_KEY"]
enabled = true
required = false
startup_timeout_sec = 30
tool_timeout_sec = 60
enabled_tools = ["read_file", "list_dir"]
disabled_tools = []
default_tools_approval_mode = "auto"

[mcp_servers.max_local_server.env]
NODE_ENV = "production"
LOG_LEVEL = "debug"
```

These target shapes show available keys. The portable example above is a
separate illustration and does not produce these exact records. Treat
authentication precedence and helper behavior as validation concerns.

## Editor behavior

- Match the Plugins table padding, column widths and panel borders. Keep the
  right column unfocused until the menu is confirmed. Show details in a
  separate scrolling panel with room for all fields and wrapped values.
- Use `type` first, then `id` and the fields for the selected transport. Open a
  visible selection list on Enter for type and other enums. Confirm a choice
  with Enter and cancel the list with Esc.
- Display `env` and `headers` as editable key-value rows like Environment
  Variables. Explain that an empty environment value forwards the same-name
  variable. Mask sensitive values in previews. Keep advanced Claude and Codex
  fields in separate groups and open OAuth in a submenu.
- Toggle `enabled` with Space in the MCP server list. Do not duplicate the
  toggle inside the editor.
- Support F5/F6 to move servers in the global list and retain selection after
  moving. Preserve list order in the project configuration.
- Esc from the server editor commits a valid draft to the list and returns
  focus to it. An invalid draft stays open with a clear error and an explicit
  discard action. F2 saves the overall configuration. Esc inside a field or
  selection list cancels only that inner edit.
- Apply the same editor behavior in Marketplace Config. Remove the Agents
  field from server definitions and plugin overrides. Existing agent-filtered
  definitions require review during migration before being applied to both
  agents.

## Sources

- [Claude Code MCP configuration](https://code.claude.com/docs/en/mcp)
- [Codex configuration reference](https://developers.openai.com/codex/config-reference/)
