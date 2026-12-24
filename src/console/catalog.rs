use crate::command_rules::CommandRule;
use crate::config::git_source;
use crate::{err, Result};
use serde::{Deserialize, Serialize};
use serde_yaml::Value as Yaml;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct MarketplaceInfo {
    pub signature: String,
    pub name: Option<String>,
    pub id: Option<String>,
    pub plugins: Vec<(String, String)>,
    pub profiles: Vec<(String, String, String, bool)>,
    pub profile_descriptions: BTreeMap<String, String>,
    pub plugin_details: BTreeMap<String, PluginDetails>,
    pub profile_hooks: BTreeMap<String, Vec<(String, String)>>,
    pub profile_hook_details: BTreeMap<String, BTreeMap<String, crate::profiles::AiHook>>,
    pub agents: Vec<String>,
    pub profile_rules: BTreeMap<String, Vec<CommandRule>>,
    #[serde(default)]
    pub profile_mcp_servers: BTreeMap<String, Vec<crate::mcp::Server>>,
    pub skills: Vec<String>,
    pub artefacts: Vec<String>,
    pub skill_descriptions: BTreeMap<String, String>,
    pub status: String,
    pub output: Vec<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct PluginDetails {
    pub description: String,
    pub version: String,
    pub owner: String,
    pub license: String,
    pub hooks: Vec<(String, String)>,
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, PluginMcp>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct PluginMcp {
    pub transport: String,
    pub agents: Vec<String>,
}

fn plugin_hooks(
    directory: Option<&Path>,
    manifests: &[serde_json::Value],
    entry: &serde_json::Value,
) -> Vec<(String, String)> {
    use serde_json::Value;
    use std::collections::BTreeSet;

    fn collect(value: &Value, rows: &mut Vec<(String, String)>, seen_hooks: &mut BTreeSet<String>) {
        let Some(events) = value.get("hooks").unwrap_or(value).as_object() else {
            return;
        };
        for (event, groups) in events {
            let Some(groups) = groups.as_array() else {
                continue;
            };
            for group in groups {
                let hooks = group.get("hooks").and_then(Value::as_array);
                for hook in hooks
                    .into_iter()
                    .flatten()
                    .chain(hooks.is_none().then_some(group))
                {
                    let matcher = group
                        .get("matcher")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if !seen_hooks.insert(format!("{event}|{matcher}|{hook}")) {
                        continue;
                    }
                    let label = ["id", "name", "statusMessage", "command", "type"]
                        .iter()
                        .find_map(|key| hook.get(key).and_then(Value::as_str))
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("Hook");
                    rows.push((event.clone(), label.to_owned()));
                }
            }
        }
    }

    let mut rows = Vec::new();
    let mut seen_hooks = BTreeSet::new();
    let mut files = vec!["hooks/hooks.json".to_owned()];
    for manifest in manifests.iter().chain(std::iter::once(entry)) {
        for hooks in [
            manifest.get("hooks"),
            manifest.pointer("/extensions/com.openai/hooks"),
        ]
        .into_iter()
        .flatten()
        {
            let declarations = hooks
                .as_array()
                .cloned()
                .unwrap_or_else(|| vec![hooks.clone()]);
            for declaration in declarations {
                if let Some(path) = declaration.as_str() {
                    files.push(
                        path.trim_start_matches("${CLAUDE_PLUGIN_ROOT}/")
                            .trim_start_matches("${PLUGIN_ROOT}/")
                            .to_owned(),
                    );
                } else {
                    collect(&declaration, &mut rows, &mut seen_hooks);
                }
            }
        }
    }
    let mut seen = BTreeSet::new();
    let Some(directory) = directory else {
        return rows;
    };
    for file in files {
        let Ok(path) = directory.join(file).canonicalize() else {
            continue;
        };
        if !path.starts_with(directory) || !seen.insert(path.clone()) {
            continue;
        }
        if let Ok(data) = fs::read(path) {
            if let Ok(value) = serde_json::from_slice::<Value>(&data) {
                collect(&value, &mut rows, &mut seen_hooks);
            }
        }
    }
    rows
}

fn plugin_details(root: &Path, entry: &serde_json::Value) -> PluginDetails {
    fn text(value: &serde_json::Value, key: &str) -> Option<String> {
        value
            .get(key)
            .and_then(|v| {
                v.as_str()
                    .or_else(|| v.get("name").and_then(|n| n.as_str()))
            })
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
    }
    let source = entry.get("source").and_then(|v| {
        v.as_str()
            .or_else(|| v.get("path").and_then(|p| p.as_str()))
    });
    let directory = source
        .and_then(|source| root.join(source).canonicalize().ok())
        .filter(|directory| directory.starts_with(root));
    let manifests = directory
        .as_ref()
        .map(|directory| {
            [
                "plugin.json",
                ".claude-plugin/plugin.json",
                ".codex-plugin/plugin.json",
                ".agents/plugins/plugin.json",
            ]
            .iter()
            .filter_map(|path| {
                let file = directory.join(path).canonicalize().ok()?;
                if !file.starts_with(root) {
                    return None;
                }
                serde_json::from_slice::<serde_json::Value>(&fs::read(file).ok()?).ok()
            })
            .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let field = |key| {
        manifests
            .iter()
            .find_map(|manifest| text(manifest, key))
            .or_else(|| text(entry, key))
            .unwrap_or_default()
    };
    let owner = manifests
        .iter()
        .find_map(|manifest| text(manifest, "author").or_else(|| text(manifest, "owner")))
        .or_else(|| text(entry, "author"))
        .or_else(|| text(entry, "owner"))
        .or_else(|| {
            manifests.iter().find_map(|manifest| {
                manifest
                    .pointer("/extensions/com.openai/interface/developerName")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
            })
        })
        .unwrap_or_default();
    let mut mcp_servers: BTreeMap<String, PluginMcp> = BTreeMap::new();
    if let Some(directory) = &directory {
        for (native, agent) in [("codex", "codex"), ("claude", "claude-code")] {
            if let Ok(servers) = crate::mcp::plugin_definitions(directory, native) {
                for (id, definition) in servers {
                    let transport = definition.get("type").and_then(|v| v.as_str()).unwrap_or(
                        if definition.get("command").is_some() {
                            "stdio"
                        } else {
                            "http"
                        },
                    );
                    let transport = match transport {
                        "streamable-http" if native == "codex" => "http",
                        other => other,
                    };
                    if !matches!(transport, "stdio" | "http") {
                        continue;
                    }
                    let entry = mcp_servers.entry(id).or_default();
                    if entry.transport.is_empty() {
                        entry.transport = transport.into();
                    }
                    entry.agents.push(agent.into());
                }
            }
        }
    }
    PluginDetails {
        description: field("description"),
        version: field("version"),
        owner,
        license: field("license"),
        hooks: plugin_hooks(directory.as_deref(), &manifests, entry),
        mcp_servers,
    }
}

pub(super) fn inspect(root: &Path, signature: String) -> MarketplaceInfo {
    // Compare canonical paths on both sides, including temporary directories
    // reached through aliases such as macOS /var -> /private/var.
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(error) => {
            return MarketplaceInfo {
                signature,
                status: format!(
                    "Cannot resolve Marketplace directory {}: {error}",
                    root.display()
                ),
                ..Default::default()
            }
        }
    };
    let root = root.as_path();
    let mut info = MarketplaceInfo {
        signature,
        status: "Ready".into(),
        ..Default::default()
    };
    for location in [
        ".claude-plugin/marketplace.json",
        ".agents/plugins/marketplace.json",
    ] {
        let path = root.join(location);
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(data) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                if info.name.is_none() {
                    info.name = data.get("name").and_then(|v| v.as_str()).map(str::to_owned);
                }
                if let Some(plugins) = data.get("plugins").and_then(|v| v.as_array()) {
                    for plugin in plugins {
                        let Some(id) = plugin
                            .get("id")
                            .or_else(|| plugin.get("name"))
                            .and_then(|v| v.as_str())
                        else {
                            continue;
                        };
                        let name = plugin.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                        if !info.plugins.iter().any(|(known, _)| known == id) {
                            info.plugins.push((id.to_owned(), name.to_owned()));
                            info.plugin_details
                                .insert(id.into(), plugin_details(root, plugin));
                        }
                    }
                }
            }
        }
    }
    let index = root.join(crate::profiles::MARKETPLACE_CATALOG);
    if let Ok(bytes) = fs::read(index) {
        if let Ok(data) = serde_yaml::from_slice::<Yaml>(&bytes) {
            info.id = data.get("id").and_then(Yaml::as_str).map(str::to_owned);
            if info.name.is_none() {
                let id = data.get("id").and_then(Yaml::as_str);
                let name = data
                    .get("name")
                    .and_then(Yaml::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .or(id);
                info.name = name.map(str::to_owned);
            }
            if let Some(profiles) = data.get("profiles").and_then(Yaml::as_sequence) {
                for declaration in profiles {
                    let id = declaration
                        .as_str()
                        .or_else(|| declaration.get("id").and_then(Yaml::as_str));
                    let Some(id) = id else { continue };
                    let profile_path = declaration
                        .get("path")
                        .and_then(Yaml::as_str)
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("profiles").join(id).join("profile.yaml"));
                    let path = root.join(".agentenv").join(profile_path);
                    let Ok(path) = path.canonicalize() else {
                        continue;
                    };
                    if !path.starts_with(root) {
                        continue;
                    }
                    if let Ok(bytes) = fs::read(path) {
                        if let Ok(profile) = serde_yaml::from_slice::<Yaml>(&bytes) {
                            let name = profile.get("name").and_then(Yaml::as_str).unwrap_or(id);
                            let tags = match profile.get("tags") {
                                Some(Yaml::Sequence(tags)) => tags
                                    .iter()
                                    .filter_map(Yaml::as_str)
                                    .collect::<Vec<_>>()
                                    .join(", "),
                                Some(tag) => tag.as_str().unwrap_or_default().to_owned(),
                                None => profile
                                    .get("category")
                                    .and_then(Yaml::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                            };
                            let description = profile
                                .get("description")
                                .and_then(Yaml::as_str)
                                .unwrap_or_default();
                            info.profile_descriptions
                                .insert(id.into(), description.into());
                            let forced =
                                profile.get("activation").and_then(Yaml::as_str) == Some("forced");
                            info.profiles.push((id.into(), name.into(), tags, forced));
                            let mut hooks = Vec::new();
                            for (field, prefix) in [("aiHooks", "ai"), ("gitHooks", "git")] {
                                if let Some(entries) =
                                    profile.get(field).and_then(Yaml::as_sequence)
                                {
                                    hooks.extend(entries.iter().filter_map(|hook| {
                                        Some((
                                            format!("{prefix}:{}", hook.get("id")?.as_str()?),
                                            hook.get("event")?.as_str()?.to_owned(),
                                        ))
                                    }));
                                }
                            }
                            info.profile_hooks.insert(id.into(), hooks);
                            let details = profile
                                .get("aiHooks")
                                .and_then(Yaml::as_sequence)
                                .into_iter()
                                .flatten()
                                .filter_map(|hook| {
                                    serde_yaml::from_value::<crate::profiles::AiHook>(hook.clone())
                                        .ok()
                                })
                                .map(|hook| (format!("ai:{}", hook.id), hook))
                                .collect();
                            info.profile_hook_details.insert(id.into(), details);
                            if let Some(rules) = profile.get("commandRules") {
                                if let Ok(rules) =
                                    serde_yaml::from_value::<Vec<CommandRule>>(rules.clone())
                                {
                                    info.profile_rules.insert(id.into(), rules);
                                }
                            }
                            if let Some(servers) = profile.get("mcpServers") {
                                if let Ok(servers) = serde_yaml::from_value(servers.clone()) {
                                    info.profile_mcp_servers.insert(id.into(), servers);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    fn scan_catalog(
        root: &Path,
        path: &Path,
        info: &mut MarketplaceInfo,
        found: &mut BTreeSet<&'static str>,
        depth: usize,
    ) {
        if depth > 6 {
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|s| s == ".git") {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                scan_catalog(root, &path, info, found, depth + 1);
            } else if !file_type.is_file() {
                continue;
            } else if path.file_name().is_some_and(|s| s == "SKILL.md") {
                if let Ok(bytes) = fs::read(path) {
                    if let Some((name, description)) = crate::workspace::skill_metadata(&bytes) {
                        if !name.is_empty() && !info.skills.contains(&name) {
                            info.skills.push(name.clone());
                            if !description.trim().is_empty() {
                                info.skill_descriptions.insert(name, description);
                            }
                        }
                    }
                }
            } else {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                let in_agents = relative
                    .components()
                    .any(|part| part.as_os_str() == "agents");
                if in_agents
                    && path.extension().is_some_and(|ext| {
                        matches!(ext.to_str(), Some("md" | "toml" | "json" | "yaml" | "yml"))
                    })
                {
                    found.insert("agents");
                }
                if path.file_name().is_some_and(|name| {
                    matches!(
                        name.to_str(),
                        Some(".mcp.json" | "mcp.json" | "plugin.json")
                    )
                }) {
                    if let Ok(bytes) = fs::read(&path) {
                        if let Ok(data) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                            if data.get("mcpServers").is_some_and(|servers| {
                                servers
                                    .as_object()
                                    .is_some_and(|entries| !entries.is_empty())
                                    || servers.as_str().is_some_and(|path| !path.is_empty())
                            }) || (path
                                .file_name()
                                .is_some_and(|name| name == ".mcp.json" || name == "mcp.json")
                                && data.get("mcpServers").is_none()
                                && data.as_object().is_some_and(|entries| !entries.is_empty()))
                            {
                                found.insert("mcp");
                            }
                        }
                    }
                }
            }
        }
    }
    let mut found = BTreeSet::new();
    scan_catalog(root, root, &mut info, &mut found, 0);
    if !info.plugins.is_empty() {
        found.insert("plugins");
    }
    if !info.skills.is_empty() {
        found.insert("skills");
    }
    info.artefacts = ["agents", "plugins", "mcp", "skills"]
        .into_iter()
        .filter(|kind| found.contains(kind))
        .map(str::to_owned)
        .collect();
    info.plugins.sort();
    info.profiles.sort();
    info.skills.sort();
    info
}

pub(super) fn remote_location(
    kind: &str,
    source: &str,
    reference: Option<&str>,
) -> Result<(String, String)> {
    let parsed = git_source(source)?;
    let remote = if kind == "github" {
        format!(
            "https://github.com/{}.git",
            parsed.source.trim_end_matches(".git")
        )
    } else {
        parsed.source
    };
    let reference = reference
        .map(str::to_owned)
        .or(parsed.reference)
        .unwrap_or_else(|| "HEAD".into());
    Ok((remote, reference))
}

pub fn fetch(
    config_root: &Path,
    kind: &str,
    source: &str,
    reference: Option<&str>,
    sparse: Option<&str>,
) -> MarketplaceInfo {
    let signature = format!(
        "{kind}|{source}|{}|{}",
        reference.unwrap_or(""),
        sparse.unwrap_or("")
    );
    if source.is_empty() {
        return MarketplaceInfo {
            signature,
            status: "Source required".into(),
            output: vec!["Source required".into()],
            ..Default::default()
        };
    }
    let mut output = vec!["Inspecting Marketplace source".to_owned()];
    let result: Result<MarketplaceInfo> = (|| {
        let mut staging = None;
        let root: PathBuf = if kind == "local" {
            let path = if source == "~" {
                crate::home()?
            } else if let Some(relative) = source.strip_prefix("~/") {
                crate::home()?.join(relative)
            } else {
                PathBuf::from(source)
            };
            let path = if path.is_absolute() {
                path
            } else {
                config_root.join(path)
            };
            fs::canonicalize(path)
                .map_err(|e| err(11, format!("Cannot open local Marketplace: {e}")))?
        } else {
            let (remote, reference) = remote_location(kind, source, reference)?;
            let temp = tempfile::tempdir().map_err(|e| err(11, e.to_string()))?;
            let root = temp.path().to_path_buf();
            let init = Command::new("git")
                .arg("init")
                .arg("-q")
                .arg(&root)
                .output()
                .map_err(|e| err(11, e.to_string()))?;
            if !init.status.success() {
                return Err(err(11, "Cannot initialize Marketplace staging directory"));
            }
            let fetch = Command::new("git")
                .env("GIT_TERMINAL_PROMPT", "0")
                .arg("-C")
                .arg(&root)
                .args([
                    "fetch",
                    "--quiet",
                    "--depth",
                    "1",
                    "--no-tags",
                    "--",
                    &remote,
                    &reference,
                ])
                .output()
                .map_err(|e| err(11, e.to_string()))?;
            output.push("Git fetch".into());
            if !fetch.status.success() {
                return Err(err(
                    11,
                    format!(
                        "Marketplace fetch failed ({}). Check the remote, network and Git credential helper.",
                        fetch.status
                    ),
                ));
            }
            let checkout = Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["checkout", "--quiet", "--detach", "FETCH_HEAD"])
                .output()
                .map_err(|e| err(11, e.to_string()))?;
            output.push("Git checkout".into());
            output.extend(
                String::from_utf8_lossy(&checkout.stdout)
                    .lines()
                    .map(str::to_owned),
            );
            output.extend(
                String::from_utf8_lossy(&checkout.stderr)
                    .lines()
                    .map(str::to_owned),
            );
            if !checkout.status.success() {
                return Err(err(11, "Cannot inspect Marketplace revision"));
            }
            staging = Some(temp);
            root
        };
        let value = inspect(&root, signature.clone());
        drop(staging);
        Ok(value)
    })();
    let mut info = result.unwrap_or_else(|error| MarketplaceInfo {
        signature,
        status: error.message,
        ..Default::default()
    });
    output.push(if info.status == "Ready" {
        "Catalog ready".into()
    } else {
        info.status.clone()
    });
    info.output = output;
    info
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn reads_openai_extension_hook_files_alongside_claude_hooks() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::create_dir(root.join("hooks")).unwrap();
        fs::write(
            root.join("hooks/hooks.json"),
            r#"{"hooks":{"SessionStart":[{"hooks":[{"command":"claude-hook"}]}]}}"#,
        )
        .unwrap();
        fs::write(
            root.join("hooks/codex.json"),
            r#"{"hooks":{"Stop":[{"hooks":[{"command":"codex-hook"}]}]}}"#,
        )
        .unwrap();
        let manifest =
            serde_json::json!({"extensions":{"com.openai":{"hooks":"./hooks/codex.json"}}});
        let rows = plugin_hooks(Some(&root), &[manifest], &serde_json::Value::Null);
        assert!(rows.contains(&("SessionStart".into(), "claude-hook".into())));
        assert!(rows.contains(&("Stop".into(), "codex-hook".into())));
    }

    #[test]
    fn discovers_catalog_entries_through_a_noncanonical_marketplace_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("marketplace");
        fs::create_dir_all(root.join(".agentenv/profiles/demo")).unwrap();
        fs::write(
            root.join(".agentenv/marketplace.yaml"),
            "id: demo-market\nprofiles: [demo]\n",
        )
        .unwrap();
        fs::write(
            root.join(".agentenv/profiles/demo/profile.yaml"),
            "id: demo\nname: Demo\n",
        )
        .unwrap();
        fs::create_dir_all(root.join(".claude-plugin")).unwrap();
        fs::write(
            root.join(".claude-plugin/marketplace.json"),
            r#"{"name":"demo-market","plugins":[{"name":"demo-plugin"}]}"#,
        )
        .unwrap();
        fs::create_dir_all(root.join("skills/demo")).unwrap();
        fs::write(
            root.join("skills/demo/SKILL.md"),
            "---\nname: demo-skill\n---\n",
        )
        .unwrap();
        fs::create_dir_all(root.join(".agentenv/agents/codex")).unwrap();
        fs::write(
            root.join(".agentenv/agents/codex/config.toml"),
            "model = 'test'\n",
        )
        .unwrap();
        fs::write(
            root.join(".mcp.json"),
            r#"{"mcpServers":{"demo":{"command":"demo"}}}"#,
        )
        .unwrap();
        let alias = temp.path().join("alias");
        symlink(&root, &alias).unwrap();
        let info = inspect(&alias, "test".into());
        assert_eq!(info.profiles.len(), 1);
        assert_eq!(info.plugins.len(), 1);
        assert_eq!(info.skills, vec!["demo-skill"]);
        assert_eq!(info.artefacts, vec!["agents", "plugins", "mcp", "skills"]);
    }

    #[test]
    fn empty_catalogs_do_not_report_artefacts() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join(".mcp.json"), r#"{"mcpServers":{}}"#).unwrap();
        let info = inspect(temp.path(), "test".into());
        assert!(info.artefacts.is_empty());
    }

    #[test]
    fn rejects_profile_outside_marketplace() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("marketplace");
        fs::create_dir_all(root.join(".agentenv/profiles/demo")).unwrap();
        fs::write(
            root.join(".agentenv/marketplace.yaml"),
            "id: demo-market\nprofiles: [demo]\n",
        )
        .unwrap();
        let outside = temp.path().join("outside.yaml");
        fs::write(&outside, "id: demo\nname: Demo\n").unwrap();
        symlink(outside, root.join(".agentenv/profiles/demo/profile.yaml")).unwrap();
        assert!(inspect(&root, "test".into()).profiles.is_empty());
    }
    #[test]
    fn remote_fetch_with_alias_tmpdir() {
        const CHILD_SOURCE: &str = "AGENTENV_TEST_REMOTE_ALIAS_SOURCE";
        if let Ok(source) = std::env::var(CHILD_SOURCE) {
            let info = fetch(Path::new("."), "remote", &source, None, None);
            assert_eq!(info.status, "Ready", "{:?}", info.output);
            assert_eq!(info.profiles.len(), 1);
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        let real_tmp = temp.path().join("real-tmp");
        let alias_tmp = temp.path().join("alias-tmp");
        fs::create_dir_all(repo.join(".agentenv/profiles/demo")).unwrap();
        fs::create_dir(&real_tmp).unwrap();
        symlink(&real_tmp, &alias_tmp).unwrap();
        fs::write(
            repo.join(".agentenv/marketplace.yaml"),
            "id: demo-market\nprofiles: [demo]\n",
        )
        .unwrap();
        fs::write(
            repo.join(".agentenv/profiles/demo/profile.yaml"),
            "id: demo\nname: Demo\n",
        )
        .unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "."],
            vec![
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-qm",
                "fixture",
            ],
        ] {
            let result = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        let source = format!("file://{}", repo.display());
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "console::catalog::tests::remote_fetch_with_alias_tmpdir",
                "--nocapture",
            ])
            .env(CHILD_SOURCE, source)
            .env("TMPDIR", alias_tmp)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
