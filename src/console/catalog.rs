use crate::config::git_source;
use crate::{err, Result};
use serde_yaml::Value as Yaml;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Default)]
pub struct MarketplaceInfo {
    pub signature: String,
    pub name: Option<String>,
    pub id: Option<String>,
    pub plugins: Vec<(String, String)>,
    pub profiles: Vec<(String, String, String, bool)>,
    pub profile_hooks: BTreeMap<String, Vec<(String, String)>>,
    pub skills: Vec<String>,
    pub status: String,
    pub output: Vec<String>,
}

fn inspect(root: &Path, signature: String) -> MarketplaceInfo {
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
                        }
                    }
                }
            }
        }
    }
    let index = root.join(".agentenv/config.yaml");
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
                            let category = profile
                                .get("category")
                                .and_then(Yaml::as_str)
                                .or_else(|| profile.get("tags").and_then(Yaml::as_str))
                                .unwrap_or("General");
                            let forced =
                                profile.get("activation").and_then(Yaml::as_str) == Some("forced");
                            info.profiles
                                .push((id.into(), name.into(), category.into(), forced));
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
                        }
                    }
                }
            }
        }
    }
    fn scan_skills(path: &Path, names: &mut Vec<String>, depth: usize) {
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
            if path.is_dir() {
                scan_skills(&path, names, depth + 1);
            } else if path.file_name().is_some_and(|s| s == "SKILL.md") {
                if let Ok(text) = fs::read_to_string(path) {
                    if let Some(name) = text
                        .lines()
                        .find_map(|line| line.trim().strip_prefix("name:"))
                    {
                        let name = name.trim().trim_matches('"').trim_matches('\'');
                        if !name.is_empty() && !names.iter().any(|known| known == name) {
                            names.push(name.into());
                        }
                    }
                }
            }
        }
    }
    scan_skills(root, &mut info.skills, 0);
    info.plugins.sort();
    info.profiles.sort();
    info.skills.sort();
    info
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
            let parsed = git_source(source)?;
            let remote = if kind == "github" {
                format!(
                    "https://github.com/{}.git",
                    parsed.source.trim_end_matches(".git")
                )
            } else {
                parsed.source
            };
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
                .arg("-C")
                .arg(&root)
                .args([
                    "fetch",
                    "--progress",
                    "--depth",
                    "1",
                    "--no-tags",
                    "--",
                    &remote,
                    reference.or(parsed.reference.as_deref()).unwrap_or("HEAD"),
                ])
                .output()
                .map_err(|e| err(11, e.to_string()))?;
            output.push("Git fetch".into());
            output.extend(
                String::from_utf8_lossy(&fetch.stdout)
                    .lines()
                    .map(str::to_owned),
            );
            output.extend(
                String::from_utf8_lossy(&fetch.stderr)
                    .split(['\n', '\r'])
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            );
            if !fetch.status.success() {
                return Err(err(
                    11,
                    format!(
                        "Marketplace fetch failed: {}",
                        String::from_utf8_lossy(&fetch.stderr).trim()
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
