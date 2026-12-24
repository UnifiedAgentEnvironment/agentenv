use super::defaults::{regular_destination, write_settings};
use super::home::{agent_home, agent_state};
use super::plugins;
use crate::config::Config;
use crate::profiles::ActiveProfile;
use crate::{err, mcp, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table};

type Entries = BTreeMap<String, Value>;

#[derive(Default, Serialize, Deserialize)]
struct Ownership {
    entries: Entries,
    #[serde(default)]
    claude_settings: Entries,
    #[serde(default)]
    legacy_disabled: BTreeSet<String>,
    #[serde(default)]
    native_plugin_policies: Entries,
    #[serde(default)]
    claude_oauth_fingerprints: BTreeMap<String, String>,
}

fn claude_permission_rule(server: &str, tool: &str) -> String {
    if tool.starts_with("mcp__") {
        tool.to_owned()
    } else if tool == "*" {
        format!("mcp__{server}")
    } else {
        format!("mcp__{server}__{tool}")
    }
}

fn claude_settings_desired(
    config: &Config,
    active: &[ActiveProfile],
    entries: &Entries,
) -> Entries {
    let mut servers = BTreeSet::new();
    for key in entries.keys() {
        let Ok(path) = keys(key) else {
            continue;
        };
        if path.first().is_some_and(|field| field == "mcpServers") {
            if let Some(id) = path.get(1) {
                servers.insert(id.clone());
            }
        }
    }
    let definitions = config
        .manifest
        .project
        .mcp_servers
        .iter()
        .chain(active.iter().flat_map(|profile| profile.mcp_servers.iter()))
        .filter(|server| server.enabled.unwrap_or(true));
    let mut allow = BTreeSet::new();
    let mut deny = BTreeSet::new();
    for server in definitions {
        if let Some(permissions) = &server.permissions {
            allow.extend(
                permissions
                    .allow
                    .iter()
                    .map(|tool| claude_permission_rule(&server.id, tool)),
            );
            deny.extend(
                permissions
                    .deny
                    .iter()
                    .map(|tool| claude_permission_rule(&server.id, tool)),
            );
        }
    }
    let mut desired = Entries::new();
    for (field, values) in [
        (
            "enabledMcpjsonServers",
            servers.into_iter().collect::<Vec<_>>(),
        ),
        ("permissions.allow", allow.into_iter().collect()),
        ("permissions.deny", deny.into_iter().collect()),
    ] {
        if values.is_empty() {
            continue;
        }
        let path: Vec<String> = if field == "enabledMcpjsonServers" {
            vec![field.to_owned()]
        } else {
            field.split('.').map(str::to_owned).collect()
        };
        desired.insert(serde_json::to_string(&path).unwrap(), json!(values));
    }
    desired
}

fn claude_settings_next(
    root: &Path,
    desired: &Entries,
    previous: &Entries,
) -> Result<(PathBuf, String, String)> {
    let path = root.join(".claude/settings.json");
    crate::workspace::validate_parent(&path, root)?;
    regular_destination(&path)?;
    let original = if path.exists() {
        fs::read_to_string(&path)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?
    } else {
        String::new()
    };
    if desired.is_empty() && previous.is_empty() {
        return Ok((path, original.clone(), original));
    }
    let mut document = if original.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str::<Value>(&original)
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?
    };
    if !document.is_object() {
        return Err(err(
            11,
            format!("{} must contain a JSON object", path.display()),
        ));
    }
    for key in previous
        .keys()
        .chain(desired.keys())
        .collect::<BTreeSet<_>>()
    {
        let path_keys = keys(key)?;
        let current_value = json_get(&document, &path_keys);
        if current_value.is_some_and(|value| !value.is_array()) {
            return Err(err(
                11,
                format!("Claude MCP permission setting {} must be an array", key),
            ));
        }
        let current = current_value
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let formerly_owned = previous
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let wanted = desired
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if formerly_owned.iter().any(|value| !current.contains(value)) {
            return Err(err(
                11,
                format!(
                    "Managed Claude MCP permission setting {} was edited outside AgentEnv",
                    key
                ),
            ));
        }
        let mut next = current
            .into_iter()
            .filter(|value| !formerly_owned.contains(value))
            .collect::<Vec<_>>();
        for value in wanted.iter() {
            if !next.contains(value) {
                next.push(value.clone());
            }
        }
        let replacement = (!next.is_empty()).then_some(Value::Array(next));
        json_set(&mut document, &path_keys, replacement.as_ref())?;
    }
    let output = if !path.exists() && desired.is_empty() && previous.is_empty() {
        String::new()
    } else {
        format!(
            "{}\n",
            serde_json::to_string_pretty(&document).map_err(|e| err(11, e.to_string()))?
        )
    };
    Ok((path, original, output))
}

fn marker(agent: &str, config: &Config) -> PathBuf {
    agent_state(agent, &config.root).join("mcp-servers.json")
}

fn read_state(path: &Path, root: &Path) -> Result<Ownership> {
    crate::workspace::validate_parent(path, root)?;
    regular_destination(path)?;
    if !path.exists() {
        return Ok(Ownership::default());
    }
    let bytes =
        fs::read(path).map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?;
    let state: Ownership = serde_json::from_slice(&bytes)
        .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
    Ok(state)
}

pub(crate) fn plugin_key(plugin: &str, server: &str) -> String {
    serde_json::to_string(&(plugin, server)).unwrap()
}

pub(crate) fn legacy_disabled(root: &Path) -> Result<BTreeSet<String>> {
    let path = agent_state("claude", root).join("mcp-servers.json");
    Ok(read_state(&path, root)?.legacy_disabled)
}
pub(crate) fn codex_disabled(root: &Path) -> Result<BTreeSet<String>> {
    let path = agent_state("codex", root).join("mcp-servers.json");
    Ok(read_state(&path, root)?.legacy_disabled)
}

fn codex_native_disabled(root: &Path, config: &Config) -> Result<BTreeSet<String>> {
    let mut disabled = BTreeSet::new();
    for (path, boundary) in [
        (
            agent_home("codex", &config.root).join("config.toml"),
            config.root.as_path(),
        ),
        (root.join(".codex/config.toml"), root),
    ] {
        crate::workspace::validate_parent(&path, boundary)?;
        regular_destination(&path)?;
        if !path.exists() {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| err(11, e.to_string()))?;
        let document = text
            .parse::<DocumentMut>()
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
        let Some(plugins) = document.get("plugins").and_then(Item::as_table) else {
            continue;
        };
        for (plugin, entry) in plugins.iter() {
            let Some(servers) = entry.get("mcp_servers").and_then(Item::as_table) else {
                continue;
            };
            for (server, policy) in servers.iter() {
                if let Some(enabled) = policy.get("enabled").and_then(Item::as_bool) {
                    let key = plugin_key(plugin, server);
                    if enabled {
                        disabled.remove(&key);
                    } else {
                        disabled.insert(key);
                    }
                }
            }
        }
    }
    Ok(disabled)
}

fn codex_project_policies(root: &Path) -> Result<Entries> {
    let path = root.join(".codex/config.toml");
    crate::workspace::validate_parent(&path, root)?;
    regular_destination(&path)?;
    if !path.exists() {
        return Ok(Entries::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| err(11, e.to_string()))?;
    let document = text
        .parse::<DocumentMut>()
        .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
    let mut policies = Entries::new();
    if let Some(plugins) = document.get("plugins").and_then(Item::as_table) {
        for (plugin, entry) in plugins.iter() {
            if let Some(servers) = entry.get("mcp_servers").and_then(Item::as_table) {
                for (server, policy) in servers.iter() {
                    if let Some(enabled) = policy.get("enabled").and_then(Item::as_bool) {
                        let key = serde_json::to_string(&vec![
                            "plugins",
                            plugin,
                            "mcp_servers",
                            server,
                            "enabled",
                        ])
                        .unwrap();
                        policies.insert(key, json!(enabled));
                    }
                }
            }
        }
    }
    Ok(policies)
}
fn expand(value: &mut Value, paths: &crate::placeholders::RepositoryPaths) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|e| err(11, e.to_string()))?;
    let bytes = paths.render(Path::new("mcp.json"), &bytes)?;
    *value = serde_json::from_slice(&bytes).map_err(|e| err(11, e.to_string()))?;
    Ok(())
}

fn replace_strings(value: &mut Value, replacements: &[(&str, &str)]) {
    match value {
        Value::String(s) => {
            for (from, to) in replacements {
                *s = s.replace(from, to);
            }
        }
        Value::Array(values) => values
            .iter_mut()
            .for_each(|v| replace_strings(v, replacements)),
        Value::Object(values) => values
            .values_mut()
            .for_each(|v| replace_strings(v, replacements)),
        _ => {}
    }
}

// Claude currently ignores the native stdio cwd field. Codex cannot rename
// forwarded environment variables. Run only these cases through our stdio
// adapter, keeping credentials in the process environment.
fn adapt_stdio(server: &mcp::Server, agent: &str, root: &Path, value: &mut Value) -> Result<()> {
    if server.transport != mcp::Transport::Stdio {
        return Ok(());
    }
    let aliases: Vec<_> = if agent == "codex" {
        server
            .env
            .iter()
            .filter_map(|(key, value)| {
                mcp::reference(value)
                    .filter(|source| *source != key)
                    .map(|source| (key.as_str(), source))
            })
            .collect()
    } else {
        Vec::new()
    };
    let cwd = (agent == "claude")
        .then(|| value.get("cwd").and_then(Value::as_str))
        .flatten()
        .map(|cwd| root.join(cwd));
    if cwd.is_none() && aliases.is_empty() {
        return Ok(());
    }
    let executable = std::env::current_exe()
        .map_err(|e| err(11, format!("Cannot locate the MCP stdio adapter: {e}")))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| err(11, "Invalid stdio configuration"))?;
    let command = object
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| err(11, "Missing stdio command"))?
        .to_owned();
    let mut args = vec![json!("__mcp-stdio")];
    if let Some(cwd) = cwd {
        args.extend([json!("--cwd"), json!(cwd)]);
        object.remove("cwd");
    }
    for (key, source) in aliases {
        args.extend([json!("--env"), json!(key), json!(source)]);
    }
    args.extend([json!("--"), json!(command)]);
    if let Some(original) = object.get("args").and_then(Value::as_array) {
        args.extend(original.iter().cloned());
    }
    object.insert("command".into(), json!(executable));
    object.insert("args".into(), Value::Array(args));
    Ok(())
}

fn desired(
    agent: &str,
    root: &Path,
    config: &Config,
    active: &[ActiveProfile],
    legacy_disabled: &mut BTreeSet<String>,
    native_plugin_policies: &Entries,
    migrate: &BTreeSet<String>,
) -> Result<Entries> {
    let agent_id = if agent == "claude" {
        "claude-code"
    } else {
        "codex"
    };
    let paths = crate::placeholders::RepositoryPaths::new(&config.root, root)?;
    let mut desired = Entries::new();
    for server in config
        .manifest
        .project
        .mcp_servers
        .iter()
        .chain(active.iter().flat_map(|profile| profile.mcp_servers.iter()))
        .filter(|server| agent != "claude" || server.enabled.unwrap_or(true))
    {
        let key = serde_json::to_string(&vec![
            if agent == "claude" {
                "mcpServers"
            } else {
                "mcp_servers"
            },
            &server.id,
        ])
        .unwrap();
        let mut value = if agent == "claude" {
            server.claude()
        } else {
            server
                .codex()
                .map_err(|message| err(11, format!("MCP {}: {message}", server.id)))?
        };
        expand(&mut value, &paths)?;
        adapt_stdio(server, agent, root, &mut value)?;
        if desired.insert(key, value).is_some() {
            return Err(err(
                11,
                format!("Multiple active MCP definitions use id {}", server.id),
            ));
        }
    }
    let configured: BTreeSet<_> = config
        .manifest
        .project
        .plugins
        .iter()
        .filter(|plugin| super::marketplaces::applies(&plugin.agents, agent))
        .map(|plugin| plugin.id.as_str())
        .collect();
    if configured.is_empty() {
        return Ok(desired);
    }
    let installed = plugins::installed_plugins(agent, root, &config.root)?;
    let mut found = BTreeSet::new();
    for (selector, records) in installed {
        if !configured.contains(selector.as_str()) {
            continue;
        }
        let Some(record) = records
            .iter()
            .find(|record| agent == "codex" || record.scope == "project")
        else {
            continue;
        };
        let Some(path) = record
            .identity
            .as_ref()
            .and_then(|v| v.get("installPath"))
            .and_then(Value::as_str)
        else {
            if agent == "claude"
                || config
                    .manifest
                    .project
                    .plugin_mcp_servers
                    .iter()
                    .any(|p| p.plugin == selector)
            {
                return Err(err(
                    11,
                    format!("Cannot locate installed plugin {selector} to inspect MCP servers"),
                ));
            }
            continue;
        };
        let plugin_root = Path::new(path);
        let definitions = mcp::plugin_definitions(plugin_root, agent)?;
        for (server, mut definition) in definitions {
            found.insert((selector.clone(), server.clone()));
            let identity = plugin_key(&selector, &server);
            if agent == "claude" && migrate.contains(&selector) {
                legacy_disabled.insert(identity.clone());
            }
            let enabled = config
                .manifest
                .project
                .plugin_mcp_servers
                .iter()
                .find(|entry| {
                    entry.plugin == selector
                        && entry.server == server
                        && (entry.agents.is_empty() || entry.agents.iter().any(|a| a == agent_id))
                })
                .map_or(!legacy_disabled.contains(&identity), |entry| entry.enabled);
            if agent == "codex" {
                let explicit = config
                    .manifest
                    .project
                    .plugin_mcp_servers
                    .iter()
                    .any(|entry| {
                        entry.plugin == selector
                            && entry.server == server
                            && (entry.agents.is_empty()
                                || entry.agents.iter().any(|a| a == agent_id))
                    });
                let key = serde_json::to_string(&vec![
                    "plugins",
                    &selector,
                    "mcp_servers",
                    &server,
                    "enabled",
                ])
                .unwrap();
                if explicit {
                    desired.insert(key, json!(enabled));
                } else if let Some(policy) = native_plugin_policies.get(&key) {
                    desired.insert(key, policy.clone());
                }
                continue;
            }
            if !enabled {
                continue;
            }
            let kind = definition
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    if definition.get("command").is_some() {
                        "stdio"
                    } else {
                        "http"
                    }
                })
                .to_owned();
            if !matches!(kind.as_str(), "stdio" | "http") {
                return Err(err(
                    11,
                    format!("Plugin {selector} MCP {server} uses unsupported transport {kind}"),
                ));
            }
            if definition.get("type").is_none() {
                definition["type"] = json!(kind);
            }
            let (plugin_name, market) = selector
                .split_once('@')
                .unwrap_or((&selector, "marketplace"));
            let id = format!("plugin__{plugin_name}__{market}__{server}");
            let data = agent_home(agent, &config.root)
                .join("plugins/data")
                .join(format!("{plugin_name}-{market}"));
            let plugin_path = plugin_root.to_string_lossy();
            let data_path = data.to_string_lossy();
            let code_path = root.to_string_lossy();
            replace_strings(
                &mut definition,
                &[
                    ("${CLAUDE_PLUGIN_ROOT}", &plugin_path),
                    ("${CLAUDE_PLUGIN_DATA}", &data_path),
                    ("${CLAUDE_PROJECT_DIR}", &code_path),
                ],
            );
            if definition.to_string().contains("${user_config.") {
                return Err(err(11, format!(
                    "Plugin {selector} MCP {server} uses plugin user configuration that cannot be copied into Claude's strict MCP configuration. Disable this server in Config or provide a standalone definition."
                )));
            }
            expand(&mut definition, &paths)?;
            let key = serde_json::to_string(&vec!["mcpServers", &id]).unwrap();
            if desired.insert(key, definition).is_some() {
                return Err(err(11, format!("Duplicate MCP server {id}")));
            }
        }
    }
    for selection in &config.manifest.project.plugin_mcp_servers {
        if configured.contains(selection.plugin.as_str())
            && selection.agents.iter().any(|a| a == agent_id)
            && !found.contains(&(selection.plugin.clone(), selection.server.clone()))
        {
            return Err(err(11, format!(
                "MCP server {} from plugin {} is unavailable for {agent_id}. Review the selection in Config.",
                selection.server, selection.plugin
            )));
        }
    }
    Ok(desired)
}

fn keys(key: &str) -> Result<Vec<String>> {
    serde_json::from_str(key).map_err(|e| err(11, format!("Invalid MCP ownership key: {e}")))
}

fn json_get<'a>(value: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(value, |value, key| value.get(key))
}

fn json_set(value: &mut Value, path: &[String], replacement: Option<&Value>) -> Result<()> {
    let (last, parents) = path.split_last().ok_or_else(|| err(11, "Empty MCP path"))?;
    let mut current = value;
    for key in parents {
        current = current
            .as_object_mut()
            .ok_or_else(|| err(11, "MCP configuration must be an object"))?
            .entry(key)
            .or_insert_with(|| json!({}));
    }
    let map = current
        .as_object_mut()
        .ok_or_else(|| err(11, "MCP configuration must be an object"))?;
    if let Some(replacement) = replacement {
        map.insert(last.clone(), replacement.clone());
    } else {
        map.remove(last);
    }
    Ok(())
}

fn item_value(item: &Item) -> Result<Value> {
    fn value(item: &toml_edit::Value) -> Result<Value> {
        Ok(match item {
            toml_edit::Value::String(v) => json!(v.value()),
            toml_edit::Value::Integer(v) => json!(v.value()),
            toml_edit::Value::Float(v) => json!(v.value()),
            toml_edit::Value::Boolean(v) => json!(v.value()),
            toml_edit::Value::Datetime(v) => json!(v.value().to_string()),
            toml_edit::Value::Array(v) => Value::Array(v.iter().map(value).collect::<Result<_>>()?),
            toml_edit::Value::InlineTable(v) => Value::Object(
                v.iter()
                    .map(|(key, v)| Ok((key.to_owned(), value(v)?)))
                    .collect::<Result<_>>()?,
            ),
        })
    }
    match item {
        Item::Value(v) => value(v),
        Item::Table(table) => Ok(Value::Object(
            table
                .iter()
                .map(|(key, v)| Ok((key.to_owned(), item_value(v)?)))
                .collect::<Result<_>>()?,
        )),
        _ => Err(err(11, "Unsupported MCP TOML value")),
    }
}

fn toml_get(document: &DocumentMut, path: &[String]) -> Result<Option<Value>> {
    let Some((first, rest)) = path.split_first() else {
        return Ok(None);
    };
    let mut item = document.get(first);
    for key in rest {
        item = item.and_then(|i| i.get(key));
    }
    item.filter(|i| !i.is_none()).map(item_value).transpose()
}

fn toml_set(
    document: &mut DocumentMut,
    path: &[String],
    replacement: Option<&Value>,
) -> Result<()> {
    let (last, parents) = path.split_last().ok_or_else(|| err(11, "Empty MCP path"))?;
    let mut table = document.as_table_mut();
    for key in parents {
        if !table.contains_key(key) {
            table.insert(key, Item::Table(Table::new()));
        }
        table = table
            .get_mut(key)
            .and_then(Item::as_table_mut)
            .ok_or_else(|| err(11, format!("MCP configuration {key} must be a table")))?;
    }
    if let Some(value) = replacement {
        table.insert(last, mcp::toml_item(value)?);
    } else {
        table.remove(last);
    }
    Ok(())
}

fn claude_oauth_servers(
    config: &Config,
    active: &[ActiveProfile],
) -> Result<BTreeMap<String, (String, String)>> {
    let mut servers = BTreeMap::new();
    for server in config
        .manifest
        .project
        .mcp_servers
        .iter()
        .chain(active.iter().flat_map(|profile| profile.mcp_servers.iter()))
        .filter(|server| server.enabled.unwrap_or(true))
    {
        let Some(secret) = server
            .oauth
            .as_ref()
            .and_then(|oauth| oauth.client_secret.as_ref())
        else {
            continue;
        };
        let bytes = serde_json::to_vec(&(&server.url, &server.oauth))
            .map_err(|e| err(11, e.to_string()))?;
        let fingerprint = format!("{:x}", Sha256::digest(bytes));
        servers.insert(server.id.clone(), (fingerprint, secret.clone()));
    }
    Ok(servers)
}

// Claude stores client secrets in its credential store. Its native add-json
// command requires the secret at registration time and never needs it in argv.
fn sync_claude_oauth(
    root: &Path,
    config: &Config,
    path: &Path,
    original: Option<&str>,
    document: &Value,
    prior: &BTreeMap<String, String>,
    next: &BTreeMap<String, (String, String)>,
) -> Result<()> {
    let executable = crate::find_executable("claude")
        .ok_or_else(|| err(11, "Claude CLI is required to store MCP OAuth credentials"))?;
    let run = |args: &[&str], secret: Option<&str>| -> Result<()> {
        let mut command = std::process::Command::new(&executable);
        command
            .args(args)
            .current_dir(root)
            .env("CLAUDE_CONFIG_DIR", agent_home("claude", &config.root))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(secret) = secret {
            command.env("MCP_CLIENT_SECRET", secret);
        } else {
            command.env_remove("MCP_CLIENT_SECRET");
        }
        let status = command.status().map_err(|e| {
            err(
                11,
                format!("Cannot run Claude for MCP OAuth credentials: {e}"),
            )
        })?;
        if !status.success() {
            return Err(err(11, "Claude could not update MCP OAuth credentials. Check the native credential store and retry apply."));
        }
        Ok(())
    };
    let update = || -> Result<()> {
        let mut staged = document.clone();
        for (id, fingerprint) in prior {
            if next.get(id).is_some_and(|(new, _)| new == fingerprint) {
                continue;
            }
            // The native remove command needs a project entry to locate its credentials.
            if staged["mcpServers"].get(id).is_none() {
                if let Some(entry) = original
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .and_then(|v| v["mcpServers"].get(id).cloned())
                {
                    staged["mcpServers"][id] = entry;
                } else {
                    return Err(err(
                        11,
                        format!("Cannot locate Claude MCP {id} to remove its OAuth credentials"),
                    ));
                }
            }
            write_settings(
                path,
                serde_json::to_string_pretty(&staged)
                    .map_err(|e| err(11, e.to_string()))?
                    .as_bytes(),
            )?;
            run(&["mcp", "remove", "--scope", "project", id], None)?;
            staged["mcpServers"].as_object_mut().unwrap().remove(id);
        }
        for (id, (fingerprint, secret)) in next {
            if prior.get(id) == Some(fingerprint) {
                continue;
            }
            let entry = document["mcpServers"]
                .get(id)
                .ok_or_else(|| err(11, format!("Missing Claude MCP {id}")))?;
            staged["mcpServers"].as_object_mut().unwrap().remove(id);
            write_settings(
                path,
                serde_json::to_string_pretty(&staged)
                    .map_err(|e| err(11, e.to_string()))?
                    .as_bytes(),
            )?;
            let entry = serde_json::to_string(entry).map_err(|e| err(11, e.to_string()))?;
            run(
                &[
                    "mcp",
                    "add-json",
                    "--scope",
                    "project",
                    "--client-secret",
                    id,
                    &entry,
                ],
                Some(secret),
            )?;
            staged["mcpServers"][id] = document["mcpServers"][id].clone();
        }
        Ok(())
    };
    let result = update();
    // Always restore the original or publish the complete desired document.
    let restored = match (&result, original) {
        (Err(_), Some(text)) => write_settings(path, text.as_bytes()),
        (Err(_), None) => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(err(
                11,
                format!("Cannot restore {}: {error}", path.display()),
            )),
        },
        (Ok(()), _) => write_settings(
            path,
            serde_json::to_string_pretty(document)
                .map_err(|e| err(11, e.to_string()))?
                .as_bytes(),
        ),
    };
    restored?;
    result
}

fn reconcile(
    agent: &str,
    root: &Path,
    config: &Config,
    active: &[ActiveProfile],
    apply: bool,
    migrate: &BTreeSet<String>,
) -> Result<Vec<String>> {
    let state_path = marker(agent, config);
    let state = read_state(&state_path, &config.root)?;
    let mut legacy_disabled = state.legacy_disabled;
    let mut native_plugin_policies = state.native_plugin_policies;
    let prior_oauth = state.claude_oauth_fingerprints;
    let prior_claude_settings = state.claude_settings;
    let mut prior = state.entries;
    if agent == "codex" {
        for (key, value) in codex_project_policies(root)? {
            if !prior.contains_key(&key) {
                native_plugin_policies.insert(key, value);
            }
        }
    }
    if agent == "codex" && !state_path.exists() {
        legacy_disabled = codex_native_disabled(root, config)?;
    }
    let no_migration = BTreeSet::new();
    let desired = desired(
        agent,
        root,
        config,
        active,
        &mut legacy_disabled,
        &native_plugin_policies,
        if state_path.exists() {
            &no_migration
        } else {
            migrate
        },
    )?;
    let claude_settings = if agent == "claude" {
        let desired_settings = claude_settings_desired(config, active, &desired);
        let (settings_path, settings_original, settings_output) =
            claude_settings_next(root, &desired_settings, &prior_claude_settings)?;
        Some((
            settings_path,
            settings_original,
            settings_output,
            desired_settings,
        ))
    } else {
        None
    };
    for (key, value) in &native_plugin_policies {
        if desired.contains_key(key) {
            prior.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    let path = root.join(if agent == "claude" {
        ".mcp.json"
    } else {
        ".codex/config.toml"
    });
    crate::workspace::validate_parent(&path, root)?;
    regular_destination(&path)?;
    let existed = path.exists();
    let original = if existed {
        fs::read_to_string(&path)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?
    } else {
        String::new()
    };
    let mut json_doc: Value = if agent == "claude" && !original.trim().is_empty() {
        serde_json::from_str(&original)
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?
    } else {
        json!({"mcpServers": {}})
    };
    let mut changed = false;
    if agent == "claude" {
        let object = json_doc
            .as_object_mut()
            .ok_or_else(|| err(11, format!("{} must contain a JSON object", path.display())))?;
        if !object.contains_key("mcpServers") {
            object.insert("mcpServers".into(), json!({}));
            changed = true;
        } else if !object["mcpServers"].is_object() {
            return Err(err(
                11,
                format!("mcpServers in {} must be an object", path.display()),
            ));
        }
    }
    let mut toml_doc = if agent == "codex" {
        original
            .parse::<DocumentMut>()
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?
    } else {
        DocumentMut::new()
    };
    let all: BTreeSet<_> = prior.keys().chain(desired.keys()).cloned().collect();
    for key in all {
        let path_keys = keys(&key)?;
        let current = if agent == "claude" {
            json_get(&json_doc, &path_keys).cloned()
        } else {
            toml_get(&toml_doc, &path_keys)?
        };
        let next = desired
            .get(&key)
            .or_else(|| native_plugin_policies.get(&key));
        if current.as_ref() == next {
            continue;
        }
        if current.is_some() && current.as_ref() != prior.get(&key) {
            return Err(err(
                11,
                format!(
                    "Unmanaged or modified MCP entry {} in {}. Review it before applying.",
                    key,
                    path.display()
                ),
            ));
        }
        if agent == "claude" {
            json_set(&mut json_doc, &path_keys, next)?;
        } else {
            toml_set(&mut toml_doc, &path_keys, next)?;
        }
        changed = true;
    }
    if agent == "claude" {
        if let Some(servers) = json_doc.get("mcpServers").and_then(Value::as_object) {
            for id in servers.keys() {
                let key = serde_json::to_string(&vec!["mcpServers", id]).unwrap();
                if !desired.contains_key(&key) {
                    return Err(err(11, format!(
                        "Unmanaged MCP server {id} in {} would be loaded by Claude. Move it into AgentEnv configuration or remove it before applying.",
                        path.display()
                    )));
                }
            }
        }
    }
    if agent == "codex" {
        if toml_doc
            .get("mcp_servers")
            .is_some_and(|item| item.as_table().is_none())
        {
            return Err(err(
                11,
                format!("mcp_servers in {} must be a table", path.display()),
            ));
        }
        if let Some(servers) = toml_doc.get("mcp_servers").and_then(Item::as_table) {
            for (id, _) in servers.iter() {
                let key = serde_json::to_string(&vec!["mcp_servers", id]).unwrap();
                if !desired.contains_key(&key) {
                    return Err(err(11, format!(
                        "Unmanaged MCP server {id} in {}. Move it into AgentEnv configuration or remove it before applying.",
                        path.display()
                    )));
                }
            }
        }
        let home_config = agent_home("codex", &config.root).join("config.toml");
        crate::workspace::validate_parent(&home_config, &config.root)?;
        regular_destination(&home_config)?;
        if home_config.exists() {
            let text = fs::read_to_string(&home_config).map_err(|e| err(11, e.to_string()))?;
            let home = text
                .parse::<DocumentMut>()
                .map_err(|e| err(11, format!("Invalid {}: {e}", home_config.display())))?;
            if home
                .get("mcp_servers")
                .is_some_and(|item| item.as_table().is_none_or(|t| !t.is_empty()))
            {
                return Err(err(11, "Unmanaged MCP servers remain in the isolated Codex home. Move them to project.mcpServers and remove the legacy entries."));
            }
        }
    }
    let mut changes = Vec::new();
    if let Some((path, original, output, _)) = &claude_settings {
        if original != output {
            if apply {
                write_settings(path, output.as_bytes())?;
            }
            changes.push(format!(
                "Updated Claude MCP permissions in {}",
                path.display()
            ));
        }
    }
    let oauth = if agent == "claude" {
        claude_oauth_servers(config, active)?
    } else {
        BTreeMap::new()
    };
    let fingerprints: BTreeMap<_, _> = oauth
        .iter()
        .map(|(id, (fingerprint, _))| (id.clone(), fingerprint.clone()))
        .collect();
    let oauth_changed = prior_oauth != fingerprints;
    if oauth_changed {
        if apply {
            sync_claude_oauth(
                root,
                config,
                &path,
                existed.then_some(original.as_str()),
                &json_doc,
                &prior_oauth,
                &oauth,
            )?;
        }
        changes.push("Updated Claude MCP OAuth credential registration".into());
    }
    let must_create = agent == "claude" && !existed;
    if changed || must_create {
        let output = if agent == "claude" {
            format!(
                "{}\n",
                serde_json::to_string_pretty(&json_doc).map_err(|e| err(11, e.to_string()))?
            )
        } else {
            toml_doc.to_string()
        };
        if apply {
            write_settings(&path, output.as_bytes())?;
        }
        changes.push(format!(
            "Updated {agent} MCP configuration in {}",
            path.display()
        ));
    }
    if apply {
        native_plugin_policies.retain(|key, _| desired.contains_key(key));
        super::marketplaces::atomic_json(
            &state_path,
            &Ownership {
                entries: desired,
                claude_settings: claude_settings
                    .as_ref()
                    .map(|(_, _, _, settings)| settings.clone())
                    .unwrap_or_default(),
                legacy_disabled,
                native_plugin_policies,
                claude_oauth_fingerprints: fingerprints,
            },
        )?;
    } else if prior != desired || !state_path.exists() {
        changes.push(format!(
            "Managed {agent} MCP ownership needs reconciliation"
        ));
    }
    Ok(changes)
}

pub(super) fn sync(
    agent: &str,
    root: &Path,
    config: &Config,
    active: &[ActiveProfile],
    migrate: &BTreeSet<String>,
) -> Result<Vec<String>> {
    reconcile(agent, root, config, active, true, migrate)
}

pub(super) fn current(
    agent: &str,
    root: &Path,
    config: &Config,
    active: &[ActiveProfile],
) -> Result<bool> {
    Ok(reconcile(agent, root, config, active, false, &BTreeSet::new())?.is_empty())
}

pub fn preview(
    agent: &str,
    root: &Path,
    config: &Config,
    active: &[ActiveProfile],
) -> Result<Vec<String>> {
    if !plugins::plugin_preview(agent, root, config)?.is_empty() {
        return Ok(vec![format!(
            "Reconcile {agent} plugins before inspecting their MCP servers"
        )]);
    }
    let migrate = migration_candidates(agent, root, config)?;
    reconcile(agent, root, config, active, false, &migrate)
}

pub(super) fn migration_candidates(
    agent: &str,
    root: &Path,
    config: &Config,
) -> Result<BTreeSet<String>> {
    if agent != "claude"
        || marker(agent, config).exists()
        || !plugins::has_managed_plugins(agent, &config.root)?
    {
        return Ok(BTreeSet::new());
    }
    Ok(plugins::installed_plugins(agent, root, &config.root)?
        .into_iter()
        .filter(|(_, records)| records.iter().any(|record| record.scope == "project"))
        .map(|(selector, _)| selector)
        .collect())
}
