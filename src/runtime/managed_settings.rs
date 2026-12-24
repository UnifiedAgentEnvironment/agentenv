use super::defaults::{regular_destination, write_settings};
use super::home::{agent_home, agent_state};
use crate::{err, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::{value, DocumentMut, Item, Table};

pub(super) fn marker(agent: &str, root: &Path) -> PathBuf {
    agent_state(agent, root).join("managed-settings.json")
}

pub(super) fn managed(agent: &str, root: &Path) -> bool {
    marker(agent, root).is_file()
}

fn object_at<'a>(value: &'a mut Value, key: &str) -> Result<&'a mut Value> {
    let entry = value
        .as_object_mut()
        .ok_or_else(|| err(11, "Expected a settings object"))?
        .entry(key)
        .or_insert_with(|| json!({}));
    if !entry.is_object() {
        return Err(err(11, format!("Settings {key} must be an object")));
    }
    Ok(entry)
}

fn table_at<'a>(table: &'a mut Table, key: &str) -> Result<&'a mut Table> {
    if !table.contains_key(key) {
        table.insert(key, Item::Table(Table::new()));
    }
    table
        .get_mut(key)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| err(11, format!("Settings {key} must be a table")))
}

pub(super) fn sync(agent: &str, config_root: &Path, code_root: &Path) -> Result<Vec<String>> {
    crate::workspace::validate_parent(&marker(agent, config_root), config_root)?;
    let home = agent_home(agent, config_root);
    let config_root = crate::config::canonical(config_root)?;
    let code_root = crate::config::canonical(code_root)?;
    let roots = [&config_root, &code_root, &config_root.join("openspec")];
    let path = home.join(if agent == "claude" {
        "settings.json"
    } else {
        "config.toml"
    });
    regular_destination(&path)?;
    let original = if path.exists() {
        fs::read_to_string(&path)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?
    } else {
        String::new()
    };
    let next = if agent == "claude" {
        let mut settings: Value = if original.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&original)
                .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?
        };
        let permissions = object_at(&mut settings, "permissions")?;
        permissions["defaultMode"] = json!("default");
        permissions["additionalDirectories"] = json!(roots);
        let sandbox = object_at(&mut settings, "sandbox")?;
        sandbox["enabled"] = json!(true);
        sandbox["autoAllowBashIfSandboxed"] = json!(false);
        format!(
            "{}\n",
            serde_json::to_string_pretty(&settings).map_err(|e| err(11, e.to_string()))?
        )
    } else {
        let mut settings = original
            .parse::<DocumentMut>()
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
        settings["sandbox_mode"] = value("workspace-write");
        settings["approval_policy"] = value("on-request");
        settings["approvals_reviewer"] = value("auto_review");
        let mut writable = toml_edit::Array::new();
        for root in roots {
            writable.push(
                root.to_str()
                    .ok_or_else(|| err(11, "Workspace path must be UTF-8"))?,
            );
        }
        table_at(settings.as_table_mut(), "sandbox_workspace_write")?["writable_roots"] =
            value(writable);
        table_at(settings.as_table_mut(), "features")?["daemon_auto_start"] = value(false);
        let projects = table_at(settings.as_table_mut(), "projects")?;
        for root in [&config_root, &code_root] {
            let name = root
                .to_str()
                .ok_or_else(|| err(11, "Workspace path must be UTF-8"))?;
            table_at(projects, name)?["trust_level"] = value("trusted");
        }
        settings.to_string()
    };
    let mut changes = Vec::new();
    if original != next {
        write_settings(&path, next.as_bytes())?;
        changes.push(format!(
            "Updated managed {agent} settings in {}",
            path.display()
        ));
    }
    super::marketplaces::atomic_json(&marker(agent, &config_root), &json!({"version": 1}))?;
    Ok(changes)
}
