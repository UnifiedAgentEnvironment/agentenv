use super::agent_settings::{AgentFileEdit, AgentSettings};
use super::catalog::{MarketplaceInfo, PluginDetails};
use super::catalog_cache::{
    format_last_refresh, CatalogCache, CatalogRequest, CatalogSource, RefreshReport, NOT_INDEXED,
};
use super::command_rule_editor::{agents_label, decision_label, CommandRuleEditor, EditorAction};
use super::directory_browser::{self, bounded_directory, portable_path as portable_relative_path};
use super::field_panel::render_fields;
use super::instructions::Instructions;
use super::mcp_editor::McpEditor;
use super::selection::{self, checkbox, move_selection, AvailableActions, ChoiceAction};
use super::table_layout::aligned_rows;
use super::text_input::TextBuffer;
use super::tree::TreeRow;
use super::tui::{self, Tui};
use crate::command_rules::CommandRule;
#[cfg(test)]
use crate::command_rules::Decision;
use crate::config;
use crate::project;
use crate::{err, Result};
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use serde_yaml::{Mapping, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub struct ConfigResult {
    pub prepared_sources: Option<crate::sources::PreparedSources>,
    pub yaml: String,
    pub target: Option<PathBuf>,
    pub apply: bool,
    pub resume_tab: Option<usize>,
    pub checkout: bool,
    pub configure_profiles: bool,
    pub profile_hooks: Vec<ProfileHookUpdate>,
    pub removed_profile_hooks: Vec<ProfileHookUpdate>,
    agent_files: Vec<AgentFileEdit>,
}

struct ConfigFileChange {
    path: PathBuf,
    original: Option<Vec<u8>>,
    content: Option<Vec<u8>>,
}

impl ConfigResult {
    pub fn save(&self, root: &Path) -> Result<()> {
        use crate::workspace::{
            empty_instruction_templates, is_instruction_template, read_copy, remove_copy,
            validate_parent, write_copy,
        };
        let manifest = config::project_manifest(root);
        let mut files: Vec<_> = self
            .agent_files
            .iter()
            .map(|edit| ConfigFileChange {
                path: edit.path.clone(),
                original: edit.original.as_ref().map(|text| text.as_bytes().to_vec()),
                content: (!(is_instruction_template(root, &edit.path)
                    && edit.text.trim().is_empty()))
                .then(|| edit.text.as_bytes().to_vec()),
            })
            .collect();
        for (path, contents) in empty_instruction_templates(root)? {
            if !files.iter().any(|change| change.path == path) {
                files.push(ConfigFileChange {
                    path,
                    original: Some(contents),
                    content: None,
                });
            }
        }
        validate_parent(&manifest, root)?;
        let original_manifest = read_copy(&manifest)?;
        if original_manifest.as_deref() != Some(self.yaml.as_bytes()) {
            files.push(ConfigFileChange {
                path: manifest,
                original: original_manifest.clone(),
                content: Some(self.yaml.as_bytes().to_vec()),
            });
        }
        for ConfigFileChange { path, original, .. } in &files {
            validate_parent(path, root)?;
            if read_copy(path)? != *original {
                return Err(err(
                    14,
                    format!(
                        "{} changed during editing. Reopen config and retry.",
                        path.display()
                    ),
                ));
            }
        }

        let proposed = config::validate_text(root, &self.yaml)?;
        if original_manifest.is_some() {
            let previous: Value = serde_yaml::from_slice(
                original_manifest.as_deref().unwrap_or_default(),
            )
            .map_err(|error| err(11, format!("Cannot read current project.yaml: {error}")))?;
            if (get(&previous, "projectLayout").is_some()
                && single_repository(&previous)
                    != (proposed.manifest.layout == config::ProjectLayout::Single))
                || (!single_repository(&previous)
                    && proposed.manifest.layout == config::ProjectLayout::Dual
                    && specification_in_code(&previous)
                        != (proposed.manifest.specification_location()
                            == config::SpecificationLocation::Code))
            {
                return Err(err(14, "Saved project layout and specification location changed. Reopen config. Use the specification relocation workflow to change an established location."));
            }
        }
        if let Some(current) = crate::workspace::get(root)? {
            crate::workspace::resolve_target(&proposed, Some(&current), self.target.as_deref())?;
        }

        let mut applied = 0;
        let result: Result<()> = (|| {
            for ConfigFileChange {
                path,
                original,
                content,
            } in &files
            {
                match (original.as_deref(), content.as_deref()) {
                    (_, Some(content)) => write_copy(path, content, original.as_deref())?,
                    (Some(original), None) => remove_copy(path, original)?,
                    (None, None) => {}
                }
                applied += 1;
            }
            config::load(root)?;
            Ok(())
        })();
        if let Err(mut error) = result {
            for ConfigFileChange {
                path,
                original,
                content,
            } in files[..applied].iter().rev()
            {
                let rollback = validate_parent(path, root).and_then(|()| {
                    match (original.as_deref(), content.as_deref()) {
                        (Some(original), content) => write_copy(path, original, content),
                        (None, Some(content)) => remove_copy(path, content),
                        (None, None) => Ok(()),
                    }
                });
                if let Err(rollback) = rollback {
                    error
                        .message
                        .push_str(&format!(" Cannot restore {}: {rollback}.", path.display()));
                }
            }
            return Err(error);
        }
        Ok(())
    }
}

pub type ProfileHookUpdate = crate::profiles::Selection;
type ProfileChoices = BTreeMap<(String, String), crate::profiles::Selection>;
const SECTIONS: [&str; 10] = [
    "Information",
    "Agents",
    "Environment variables",
    "Specification",
    "Marketplaces",
    "Plugins",
    "Project Repository",
    "Project paths",
    "Profiles",
    "Skills",
];
const PROJECT_SETTINGS: [usize; 4] = [0, 6, 3, 2];
const ACTIVATION: [usize; 3] = [5, 8, 9];

fn page_for(section: usize) -> usize {
    match section {
        4 => 1,
        7 => 2,
        5 | 8 | 9 => 3,
        _ => 0,
    }
}

fn page_sections(page: usize) -> &'static [usize] {
    match page {
        0 => &PROJECT_SETTINGS,
        1 => &[4],
        2 => &[7],
        _ => &ACTIVATION,
    }
}

fn page_name(page: usize) -> &'static str {
    [
        "Project Settings",
        "Marketplaces",
        "Path Configuration",
        "Activation",
    ][page.min(3)]
}

fn first_section(page: usize) -> usize {
    match page {
        0 => PROJECT_SETTINGS[0],
        1 => 4,
        2 => 7,
        _ => ACTIVATION[0],
    }
}
fn section_index(context: &str) -> usize {
    match context {
        "agents" => 1,
        "environmentVariables" => 2,
        "arc42" | "adr" | "project" | "specification" | "documentation" => 3,
        "marketplaces" => 4,
        "plugins" => 5,
        "repository" => 6,
        "paths" => 7,
        "profiles" => 8,
        "skills" => 9,
        _ => 0,
    }
}
fn default_manifest(root: &Path) -> String {
    let name = root
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("new-project");
    let id = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    format!("apiVersion: {api_version}\nid: {id:?}\nname: {name:?}\nversion: 0.1.0\nenvironmentVariables: []\nspecification:\n  - arc42: true\n    path: docs/arc42\n  - adr: true\n    path: docs/adr\n  - project: true\n    path: docs/project\n  - spec-driven: true\n    framework: openspec\nmarketplaces: []\nplugins: []\nproject:\n  repository:\n    type: github\n    source: ''\n  profiles: []\n  skills: []\n  paths: []\n", api_version = config::API_VERSION)
}

fn key(name: &str) -> Value {
    Value::String(name.into())
}
fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_mapping()?.get(key(name))
}
fn get_mut<'a>(value: &'a mut Value, name: &str) -> Option<&'a mut Value> {
    value.as_mapping_mut()?.get_mut(key(name))
}
fn section_mut(yaml: &mut Value, selected: usize) -> Option<&mut Value> {
    let field = match selected {
        2 => "environmentVariables",
        4 => "marketplaces",
        5 => "plugins",
        6 => "repository",
        7 => "paths",
        9 => "skills",
        _ => return None,
    };
    if selected == 4 {
        get_mut(yaml, field)
    } else {
        get_mut(yaml, "project").and_then(|p| get_mut(p, field))
    }
}
fn string(value: &Value) -> String {
    match value {
        Value::String(v) => v.clone(),
        Value::Null => "Not set".into(),
        Value::Sequence(v) => format!("{} entries", v.len()),
        Value::Mapping(v) => format!("{} fields", v.len()),
        other => serde_yaml::to_string(other)
            .unwrap_or_default()
            .trim()
            .into(),
    }
}
fn template(kind: &str) -> Value {
    let pairs: &[(&str, Value)] = match kind {
        "marketplaces" => &[
            ("source", key("")),
            ("type", key("github")),
            ("agentenv", Value::Bool(false)),
            ("trusted", Value::Bool(false)),
            ("plugins", Value::Bool(true)),
            ("agents", Value::Sequence(vec![])),
        ],
        "paths" => &[
            ("path", key("")),
            ("environmentVariables", Value::Sequence(vec![])),
            ("profiles", Value::Sequence(vec![])),
            ("skills", Value::Sequence(vec![])),
        ],
        "environmentVariables" => &[("key", key("")), ("value", key(""))],
        "plugins" => &[("id", key("")), ("agents", Value::Sequence(vec![]))],
        "profiles" => &[("id", key(""))],
        "skills" => &[
            ("type", key("local")),
            ("source", key("")),
            ("name", key("")),
        ],
        _ => return key(""),
    };
    let mut map = Mapping::new();
    for (name, value) in pairs {
        map.insert(key(name), value.clone());
    }
    Value::Mapping(map)
}
fn fill_optional(node: &mut Value, context: &str) {
    let Value::Mapping(map) = node else { return };
    if let Value::Mapping(defaults) = template(context) {
        for (k, v) in defaults {
            let value = if context == "marketplaces" && k == key("agentenv") {
                Value::Bool(false)
            } else {
                v
            };
            map.entry(k).or_insert(value);
        }
    }
    if context == "specification" {
        map.entry(key("path")).or_insert(key("openspec"));
        map.entry(key("enabled")).or_insert(Value::Bool(true));
    }
}
fn labels(map: &Mapping) -> Vec<String> {
    map.keys().map(string).collect()
}
fn summary(value: &Value) -> Vec<String> {
    match value {
        Value::Mapping(map) => aligned_rows(
            &map.iter()
                .map(|(k, v)| (string(k), string(v)))
                .collect::<Vec<_>>(),
        ),
        Value::Sequence(seq) => seq
            .iter()
            .enumerate()
            .map(|(i, v)| {
                format!(
                    "{:>2}  {}",
                    i + 1,
                    match v {
                        Value::Mapping(map) => map
                            .get(key("source"))
                            .or_else(|| map.get(key("path")))
                            .or_else(|| map.get(key("id")))
                            .or_else(|| map.get(key("name")))
                            .or_else(|| map.get(key("key")))
                            .map(string)
                            .unwrap_or_else(|| string(v)),
                        _ => string(v),
                    }
                )
            })
            .collect(),
        _ => vec![string(value)],
    }
}
fn option_values(context: &str, field: &str) -> Option<Vec<String>> {
    match field {
        "type" if context == "repository" || context == "marketplaces" || context == "skills" => {
            Some(vec!["github".into(), "remote".into(), "local".into()])
        }
        "type" if context == "specification" => Some(vec!["openspec".into(), "speckit".into()]),
        "enabled" | "agentenv" | "trusted" | "plugins" => Some(vec!["true".into(), "false".into()]),
        _ => None,
    }
}
fn scalar_from_text(old: &Value, value: String) -> Value {
    match old {
        Value::Bool(_) => Value::Bool(value == "true"),
        Value::Number(_) => serde_yaml::from_str::<Value>(&value).unwrap_or(Value::String(value)),
        Value::Null if value.is_empty() => Value::Null,
        _ => Value::String(value),
    }
}
#[allow(clippy::too_many_arguments)]
fn edit_scalar(
    tui: &mut Tui,
    node: &mut Value,
    context: &str,
    field: &str,
    names: &[String],
    selected: usize,
    root: &Path,
    target: Option<&Path>,
    source_type: Option<&str>,
) -> Result<()> {
    if let Some(options) = option_values(context, field) {
        let current = options.iter().position(|v| *v == string(node)).unwrap_or(0);
        if let Some(choice) = tui.select_field(
            "CONFIG",
            names,
            selected,
            &options,
            current,
            false,
            &[current],
        )? {
            *node = scalar_from_text(node, options[choice[0]].clone());
        }
        return Ok(());
    }
    if field == "path" && context == "paths" {
        if let Some(target) = target.filter(|p| p.is_dir()) {
            if let Some(chosen) = tui.browse(target, "Select a project directory")? {
                match chosen.strip_prefix(target) {
                    Ok(relative) if !relative.as_os_str().is_empty() => {
                        *node = key(&portable_relative_path(relative));
                    }
                    _ => {
                        let _ = tui.confirm(
                            "CONFIG",
                            "Choose a directory below the target root",
                            &["Continue editing"],
                        )?;
                    }
                }
            }
            return Ok(());
        }
        let _ = tui.confirm(
            "CONFIG",
            "Prepare a target checkout before selecting project paths",
            &["Continue editing"],
        )?;
        return Ok(());
    }
    if field == "source" && source_type == Some("local") {
        let start = if context == "repository" {
            root.parent().unwrap_or(root)
        } else {
            root
        };
        if let Some(chosen) = tui.browse(start, "Select a local source directory")? {
            *node = key(&chosen.display().to_string());
        }
        return Ok(());
    }
    if field == "path" && matches!(context, "specification" | "arc42" | "adr" | "project") {
        if let Some(chosen) = tui.browse(root, "Select specification directory")? {
            if let Ok(relative) = chosen.strip_prefix(root) {
                *node = key(&portable_relative_path(relative));
            }
        }
        return Ok(());
    }
    let initial = if node.is_null() {
        String::new()
    } else {
        string(node)
    };
    if let Some(value) = tui.edit_field("CONFIG", names, selected, &initial)? {
        *node = scalar_from_text(node, value);
    }
    Ok(())
}
fn edit_node(
    tui: &mut Tui,
    node: &mut Value,
    context: &str,
    root: &Path,
    target: Option<&Path>,
    depth: usize,
) -> Result<()> {
    if depth > 8 {
        return Err(err(11, "Configuration nesting is too deep"));
    }
    fill_optional(node, context);
    let mut selected = 0usize;
    let notice = String::new();
    loop {
        match node {
            Value::Mapping(map) => {
                let mut names = labels(map);
                if context == "marketplaces" {
                    names.sort_by_key(|name| match name.as_str() {
                        "type" => 0,
                        "source" => 1,
                        _ => 2,
                    });
                }
                if names.is_empty() {
                    return Ok(());
                }
                selected = selected.min(names.len() - 1);
                let field = &names[selected];
                let value = map.get(key(field)).cloned().unwrap_or(Value::Null);
                let details = summary(&value);
                let context_section = section_index(context);
                let nav_indices = page_sections(page_for(context_section));
                let nav_labels = nav_indices
                    .iter()
                    .map(|index| SECTIONS[*index].to_owned())
                    .collect::<Vec<_>>();
                let nav_selected = nav_indices
                    .iter()
                    .position(|index| *index == context_section)
                    .unwrap_or(0);
                tui.draw(|frame| {
                    let body = tui::shell(
                        frame,
                        "CONFIG",
                        &format!("{}  /  {}", context, field),
                        &format!("Configure {field}"),
                        "↑↓ Field  ·  Enter Select  ·  → Select  ·  Esc / ← Back",
                        root.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .as_ref(),
                        if notice.is_empty() {
                            "Unsaved"
                        } else {
                            &notice
                        },
                    );
                    let [left, right] = tui::columns(body);
                    tui::list_focus(
                        frame,
                        left,
                        page_name(page_for(context_section)).to_uppercase().as_str(),
                        &nav_labels,
                        nav_selected,
                        tui::TEAL,
                        false,
                    );
                    let panes = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([Constraint::Percentage(55), Constraint::Min(6)])
                        .split(right);
                    tui::list_focus(
                        frame,
                        panes[0],
                        &context.to_uppercase(),
                        &names,
                        selected,
                        tui::TEAL,
                        true,
                    );
                    tui::details(frame, panes[1], &field.to_uppercase(), &details);
                })?;
                match tui.key()?.code {
                    KeyCode::Up => selected = selected.saturating_sub(1),
                    KeyCode::Down => selected = (selected + 1).min(names.len() - 1),
                    KeyCode::Left | KeyCode::Esc => return Ok(()),
                    KeyCode::Enter | KeyCode::Right => {
                        let field = names[selected].clone();
                        let source_type = map
                            .get(key("type"))
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let value = map.get_mut(key(&field)).expect("displayed field");
                        if value.is_mapping() || value.is_sequence() {
                            edit_node(tui, value, &field, root, target, depth + 1)?;
                        } else {
                            edit_scalar(
                                tui,
                                value,
                                context,
                                &field,
                                &names,
                                selected,
                                root,
                                target,
                                source_type.as_deref(),
                            )?;
                        }
                    }
                    _ => {}
                }
            }
            Value::Sequence(seq) => {
                if context == "agents" {
                    let options: Vec<String> = vec!["codex".into(), "claude-code".into()];
                    let checked = options
                        .iter()
                        .enumerate()
                        .filter_map(|(i, v)| {
                            seq.iter()
                                .any(|entry| entry.as_str() == Some(v.as_str()))
                                .then_some(i)
                        })
                        .collect::<Vec<_>>();
                    if let Some(choice) = tui.select_field(
                        "CONFIG",
                        &[context.to_owned()],
                        0,
                        &options,
                        0,
                        true,
                        &checked,
                    )? {
                        if !choice.is_empty() {
                            *seq = choice.iter().map(|i| key(&options[*i])).collect();
                        }
                    }
                    return Ok(());
                }
                let names = seq
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let label = summary(v).first().cloned().unwrap_or_default();
                        format!("{:>2}  {label}", i + 1)
                    })
                    .collect::<Vec<_>>();
                let mut rows = names.clone();
                rows.push("＋  Add entry".into());
                selected = selected.min(rows.len() - 1);
                let detail = seq
                    .get(selected)
                    .map(summary)
                    .unwrap_or_else(|| vec!["Add a new entry".into()]);
                tui.draw(|frame| {
                    let body = tui::shell(
                        frame,
                        "CONFIG",
                        &format!("{}  /  entries", context),
                        &format!("Configure {context}"),
                        "↑↓ Entry  ·  Enter Select  ·  → Select  ·  a Add  ·  x Remove  ·  Esc / ← Back",
                        root.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .as_ref(),
                        if notice.is_empty() {
                            "Unsaved"
                        } else {
                            &notice
                        },
                    );
                    let [left, right] = tui::columns(body);
                    tui::list_focus(
                        frame,
                        left,
                        "SECTIONS",
                        &SECTIONS.map(str::to_owned),
                        section_index(context),
                        tui::TEAL,
                        false,
                    );
                    let panes = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([Constraint::Percentage(55), Constraint::Min(6)])
                        .split(right);
                    tui::list_focus(
                        frame,
                        panes[0],
                        &context.to_uppercase(),
                        &rows,
                        selected,
                        tui::TEAL,
                        true,
                    );
                    tui::details(frame, panes[1], "DETAILS", &detail);
                })?;
                match selection::collection_shortcut(tui.key()?).code {
                    KeyCode::Up => selected = selected.saturating_sub(1),
                    KeyCode::Down => selected = (selected + 1).min(rows.len() - 1),
                    KeyCode::Left | KeyCode::Esc => return Ok(()),
                    KeyCode::F(7) => {
                        seq.push(template(context));
                        selected = seq.len() - 1;
                    }
                    KeyCode::F(8) if selected < seq.len() => {
                        seq.remove(selected);
                        selected = selected.min(seq.len());
                    }
                    KeyCode::Enter | KeyCode::Right if selected == seq.len() => {
                        seq.push(template(context));
                        selected = seq.len() - 1;
                    }
                    KeyCode::Enter | KeyCode::Right => {
                        if let Some(entry) = seq.get_mut(selected) {
                            if entry.is_mapping() || entry.is_sequence() {
                                edit_node(tui, entry, context, root, target, depth + 1)?;
                            } else {
                                let initial = string(entry);
                                if let Some(value) =
                                    tui.edit_field("CONFIG", &rows, selected, &initial)?
                                {
                                    *entry = key(&value);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => return Ok(()),
        }
    }
}

fn marketplace_parts(entry: &Value) -> (String, String, Option<String>) {
    let kind = get(entry, "type")
        .and_then(Value::as_str)
        .unwrap_or("github")
        .to_owned();
    let source = get(entry, "source")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let reference = get(entry, "ref").and_then(Value::as_str).map(str::to_owned);
    (kind, source, reference)
}

fn filter_marketplace_catalog(info: &mut MarketplaceInfo, entry: &Value) {
    info.agents = get(entry, "agents")
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let agentenv = get(entry, "agentenv")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let plugins = get(entry, "plugins")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !agentenv {
        info.profiles.clear();
        info.profile_descriptions.clear();
        info.profile_hooks.clear();
        info.profile_hook_details.clear();
        info.profile_rules.clear();
    }
    if !plugins {
        info.plugins.clear();
        info.plugin_details.clear();
    }
    if !agentenv {
        info.skills.clear();
        info.skill_descriptions.clear();
    }
}

fn marketplace_signature(entry: &Value) -> String {
    let (kind, source, reference) = marketplace_parts(entry);
    let sparse = get(entry, "sparse").and_then(Value::as_str);
    format!(
        "{kind}|{source}|{}|{}|{}",
        reference.as_deref().unwrap_or(""),
        sparse.unwrap_or(""),
        serde_yaml::to_string(entry).unwrap_or_default()
    )
}

fn single_repository(yaml: &Value) -> bool {
    get(yaml, "projectLayout").and_then(Value::as_str) == Some("single")
}

fn specification_in_code(yaml: &Value) -> bool {
    !single_repository(yaml)
        && get(yaml, "specificationLocation").and_then(Value::as_str) == Some("code")
}

fn specification_root_for_editor(
    root: &Path,
    yaml: &Value,
    target: Option<&Path>,
) -> Result<PathBuf> {
    if !specification_in_code(yaml) {
        return Ok(root.to_path_buf());
    }
    let target =
        target.ok_or_else(|| err(11, "Choose and prepare a valid target in Repository first."))?;
    let target = config::canonical(target)?;
    let text = serde_yaml::to_string(yaml).map_err(|e| err(11, e.to_string()))?;
    let config = config::validate_text(root, &text)?;
    crate::workspace::validate_checkout(&config, &target)?;
    Ok(target)
}

fn serialize_project_config(yaml: &Value, infos: &[MarketplaceInfo]) -> Result<String> {
    let mut snapshot = yaml.clone();
    if let Some(map) = snapshot.as_mapping_mut() {
        map.entry(key("projectLayout")).or_insert(key("dual"));
        if single_repository(yaml) {
            map.remove(key("specificationLocation"));
            if let Some(project) = map.get_mut(key("project")).and_then(Value::as_mapping_mut) {
                project.remove(key("repository"));
            }
        } else {
            map.entry(key("specificationLocation"))
                .or_insert(key("config"));
        }
    }
    if let Some(markets) = snapshot
        .get_mut(key("marketplaces"))
        .and_then(Value::as_sequence_mut)
    {
        for (index, entry) in markets.iter_mut().enumerate() {
            let signature = marketplace_signature(entry);
            let matching = infos.get(index).filter(|info| info.signature == signature);
            if let Some(map) = entry.as_mapping_mut() {
                if matching.is_some_and(|info| info.status == NOT_INDEXED) {
                    // Without metadata, retain the last saved hints for this source.
                    continue;
                }
                map.remove(key("artefacts"));
                if let Some(info) =
                    matching.filter(|info| info.status == "Ready" && !info.artefacts.is_empty())
                {
                    map.insert(
                        key("artefacts"),
                        Value::Sequence(info.artefacts.iter().map(|kind| key(kind)).collect()),
                    );
                }
            }
        }
    }
    config::serialize_manifest(snapshot)
        .map_err(|error| err(11, format!("Cannot serialize project.yaml: {error}")))
}

fn set_marketplace_source_field(entry: &mut Value, field: &str, value: &str) {
    let before = catalog_source(entry);
    if let Some(map) = entry.as_mapping_mut() {
        if matches!(field, "ref" | "sparse") && value.is_empty() {
            map.remove(key(field));
        } else {
            map.insert(key(field), key(value));
        }
    }
    if before != catalog_source(entry) {
        if let Some(map) = entry.as_mapping_mut() {
            map.remove(key("artefacts"));
            map.insert(key("trusted"), Value::Bool(false));
        }
    }
}

fn remove_marketplace_profiles(yaml: &mut Value, source: &str) {
    let selector = crate::git_url::source_selector(source);
    let Some(project) = get_mut(yaml, "project") else {
        return;
    };
    let remove = |node: &mut Value| {
        if let Some(profiles) = get_mut(node, "profiles").and_then(Value::as_sequence_mut) {
            profiles.retain(|entry| {
                !get(entry, "id")
                    .and_then(Value::as_str)
                    .and_then(|id| id.split_once('@'))
                    .is_some_and(|(_, market)| market == selector)
            });
        }
    };
    remove(project);
    if let Some(paths) = get_mut(project, "paths").and_then(Value::as_sequence_mut) {
        for path in paths {
            remove(path);
        }
    }
}

fn reconcile_marketplace_changes(
    yaml: &mut Value,
    choices: &mut ProfileChoices,
    previous: &mut Vec<CatalogSource>,
) -> bool {
    let current: Vec<_> = marketplace_entries(yaml)
        .iter()
        .map(catalog_source)
        .collect();
    let mut changed = false;
    for (index, old) in previous.iter().enumerate() {
        if !current.contains(old) {
            remove_marketplace_profiles(yaml, &old.source);
            choices.retain(|_, selection| selection.marketplace != old.source);
            changed = true;
            if previous.len() == current.len() {
                if let Some(map) = get_mut(yaml, "marketplaces")
                    .and_then(Value::as_sequence_mut)
                    .and_then(|entries| entries.get_mut(index))
                    .and_then(Value::as_mapping_mut)
                {
                    map.insert(key("trusted"), Value::Bool(false));
                }
            }
        }
    }
    *previous = current;
    changed
}

fn catalog_source(entry: &Value) -> CatalogSource {
    let (kind, source, reference) = marketplace_parts(entry);
    CatalogSource {
        kind,
        source,
        reference,
        sparse: get(entry, "sparse")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

fn marketplace_entries(yaml: &Value) -> &[Value] {
    get(yaml, "marketplaces")
        .and_then(Value::as_sequence)
        .map_or(&[], Vec::as_slice)
}

fn load_marketplace_infos(
    root: &Path,
    yaml: &Value,
    cache: &mut CatalogCache,
) -> Vec<MarketplaceInfo> {
    marketplace_entries(yaml)
        .iter()
        .map(|entry| {
            let mut source = catalog_source(entry);
            source.sparse = None;
            let mut info = cache
                .get(root, &source)
                .cloned()
                .unwrap_or_else(|| MarketplaceInfo {
                    status: if source.source.is_empty() {
                        "Source required"
                    } else {
                        NOT_INDEXED
                    }
                    .into(),
                    ..Default::default()
                });
            info.signature = marketplace_signature(entry);
            filter_marketplace_catalog(&mut info, entry);
            info
        })
        .collect()
}

fn project_skill_entries(yaml: &Value) -> impl Iterator<Item = (Option<usize>, &Value)> {
    let path_count = get(yaml, "project")
        .and_then(|project| get(project, "paths"))
        .and_then(Value::as_sequence)
        .map_or(0, Vec::len);
    std::iter::once(None)
        .chain((0..path_count).map(Some))
        .flat_map(move |scope| {
            skill_list_mut_ref(yaml, scope)
                .into_iter()
                .flatten()
                .map(move |skill| (scope, skill))
        })
}

fn indexable_source(entry: &Value) -> Option<CatalogSource> {
    let mut source = catalog_source(entry);
    // Marketplace sparse paths govern native registration, while catalog
    // metadata is indexed in full. Skill sparse paths select a directory.
    if get(entry, "name").is_none() {
        source.sparse = None;
    }
    (matches!(source.kind.as_str(), "github" | "remote" | "local") && !source.source.is_empty())
        .then(|| source.fetch_key())
}

fn catalog_sources(yaml: &Value) -> BTreeSet<CatalogSource> {
    marketplace_entries(yaml)
        .iter()
        .chain(project_skill_entries(yaml).map(|(_, skill)| skill))
        .filter_map(indexable_source)
        .collect()
}

fn catalog_request_for_form(yaml: &Value, form: &InputForm) -> Option<CatalogRequest> {
    let (entry, skill) = match &form.target {
        FormTarget::Marketplace(index, _) => (marketplace_entries(yaml).get(*index)?, None),
        FormTarget::PathSkill(scope, index, _) => {
            let entry = skill_list_mut_ref(yaml, *scope)?.get(*index)?;
            let name = get(entry, "name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .map(str::to_owned);
            (entry, name)
        }
        _ => return None,
    };
    Some(CatalogRequest {
        source: indexable_source(entry)?,
        skill,
    })
}

fn is_catalog_refresh_key(event: crossterm::event::KeyEvent) -> bool {
    event.code == KeyCode::F(11)
        || (event.code == KeyCode::Char('r') && event.modifiers == KeyModifiers::CONTROL)
}

fn refresh_catalogs(
    tui: &mut Tui,
    root: &Path,
    yaml: &Value,
    cache: &mut CatalogCache,
    sources: &BTreeSet<CatalogSource>,
) -> Result<RefreshReport> {
    let config_id = tui::config_id(root, get(yaml, "id").and_then(Value::as_str));
    let workspace = get(yaml, "name")
        .and_then(Value::as_str)
        .unwrap_or(&config_id);
    let mut subjects = BTreeMap::<CatalogSource, BTreeSet<String>>::new();
    for market in marketplace_entries(yaml) {
        if let Some(source) = indexable_source(market).filter(|source| sources.contains(source)) {
            let kind = if source.kind == "local" {
                config::MarketplaceType::Local
            } else {
                config::MarketplaceType::Remote
            };
            let name = cache
                .cached(&source)
                .and_then(|info| info.name.as_ref().or(info.id.as_ref()))
                .cloned()
                .unwrap_or_else(|| crate::sources::marketplace_name(&source.source, &kind));
            subjects
                .entry(source)
                .or_default()
                .insert(format!("marketplace {name}"));
        }
    }
    for (_, skill) in project_skill_entries(yaml) {
        if let Some(source) = indexable_source(skill).filter(|source| sources.contains(source)) {
            let label = match get(skill, "name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
            {
                Some(name) => format!("skill {name}"),
                None => "skill source".into(),
            };
            subjects.entry(source).or_default().insert(label);
        }
    }
    let mut current = 0;
    let plan: Vec<_> = sources
        .iter()
        .map(|source| {
            subjects
                .get(source)
                .map(|items| items.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_else(|| vec!["configured source".into()])
        })
        .collect();
    let mut messages = Vec::new();
    let report = cache.refresh(sources, |source| {
        current += 1;
        let subject = subjects
            .get(source)
            .map(|items| {
                items
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_else(|| "configured source".into());
        messages.push(crate::sources::source_action(
            source.kind != "local",
            &subject,
        ));
        tui.draw(|frame| {
            let body = tui::config_shell(
                frame,
                "CONFIG",
                "",
                workspace,
                &config_id,
                "Refreshing metadata",
            );
            tui::render_source_progress(frame, tui::progress_body(body), current, &plan, &messages);
        })?;
        Ok(source.fetch(root))
    })?;
    if !report.errors.is_empty() {
        tui.config_preview_with_accent(
            "Catalog refresh failed for some sources",
            workspace,
            &report.errors,
            "Enter Select  ·  Esc Back",
            tui::RED,
        )?;
    }
    Ok(report)
}

fn load_changed_catalogs(
    tui: &mut Tui,
    root: &Path,
    yaml: &Value,
    cache: &mut CatalogCache,
    sources: BTreeSet<CatalogRequest>,
) -> Result<Option<String>> {
    let missing = cache.missing_sources(sources);
    if missing.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        refresh_catalogs(tui, root, yaml, cache, &missing)?.summary(missing.len()),
    ))
}

fn merge_catalog_defaults<K: Ord + Clone, V: Clone>(
    baseline: &mut BTreeMap<K, V>,
    draft: &mut BTreeMap<K, V>,
    defaults: BTreeMap<K, V>,
    edited: impl Fn(&K) -> bool,
) {
    for (key, value) in defaults {
        if !baseline.contains_key(&key) && !edited(&key) {
            draft.entry(key.clone()).or_insert_with(|| value.clone());
        }
        baseline.entry(key).or_insert(value);
    }
}

fn prepare_checkout(
    tui: &mut Tui,
    root: &Path,
    yaml: &Value,
    target: &mut Option<PathBuf>,
) -> Result<bool> {
    if single_repository(yaml) || repository_is_local(yaml) {
        sync_local_target(root, yaml, target);
        return Ok(false);
    }
    let Some(chosen) = target.as_ref() else {
        return Ok(false);
    };
    if chosen.is_dir() && fs::read_dir(chosen).is_ok_and(|mut entries| entries.next().is_some()) {
        // Existing worktrees need validation, not checkout preparation.
        return Ok(false);
    }
    let text = serialize_project_config(yaml, &[])?;
    let proposed = config::validate_text(root, &text)?;
    let registered = crate::workspace::get(root)?;
    crate::workspace::resolve_target(&proposed, registered.as_ref(), Some(chosen))?;
    if tui.confirm(
        "CONFIG",
        "Prepare the repository checkout now?",
        &["Later", "Checkout now"],
    )? != Some(1)
    {
        return Ok(false);
    }
    let result = config::repository_source(&proposed)
        .and_then(|source| project::checkout::ensure_checkout(chosen, &source))
        .and_then(|(actual, changes)| {
            crate::workspace::validate_checkout(&proposed, &actual)?;
            Ok((actual, changes))
        });
    match result {
        Ok((actual, _)) => {
            *target = Some(actual);
            Ok(true)
        }
        Err(error) => {
            let _ = tui.confirm("CONFIG", &error.message, &["Continue editing"])?;
            Ok(false)
        }
    }
}

fn repository_is_local(yaml: &Value) -> bool {
    get(yaml, "project")
        .and_then(|project| get(project, "repository"))
        .and_then(|repository| get(repository, "type"))
        .and_then(Value::as_str)
        == Some("local")
}

fn sync_local_target(root: &Path, yaml: &Value, target: &mut Option<PathBuf>) {
    if single_repository(yaml) {
        *target = Some(root.to_path_buf());
    } else if repository_is_local(yaml) {
        *target = get(yaml, "project")
            .and_then(|project| get(project, "repository"))
            .and_then(|repository| get(repository, "source"))
            .and_then(Value::as_str)
            .and_then(|source| config::local_repository_path(root, source).ok());
    }
}

fn edit_plugin(tui: &mut Tui, entry: &mut Value, infos: &[MarketplaceInfo]) -> Result<()> {
    fill_optional(entry, "plugins");
    let Some(map) = entry.as_mapping_mut() else {
        return Ok(());
    };
    let labels = ["Marketplace", "Plugin ID", "Version", "Agents"].map(str::to_owned);
    let current_id = map
        .get(key("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let current_market = current_id
        .split_once('@')
        .map(|(_, market)| market)
        .unwrap_or("");
    let available = infos
        .iter()
        .enumerate()
        .filter(|(_, info)| info.name.is_some() && !info.plugins.is_empty())
        .collect::<Vec<_>>();
    if available.is_empty() {
        let _ = tui.confirm(
            "CONFIG",
            "No indexed Marketplace plugins are available",
            &["Continue editing"],
        )?;
        return Ok(());
    }
    let choices = available
        .iter()
        .map(|(_, info)| info.name.clone().unwrap_or_default())
        .collect::<Vec<_>>();
    let selected = choices
        .iter()
        .position(|name| name == current_market)
        .unwrap_or(0);
    let Some(market_choice) =
        tui.select_field("CONFIG", &labels, 0, &choices, selected, false, &[selected])?
    else {
        return Ok(());
    };
    let (_, info) = available[market_choice[0]];
    let plugin_choices = info
        .plugins
        .iter()
        .map(|(id, name)| format!("{name}  ({id})"))
        .collect::<Vec<_>>();
    let current_plugin = current_id.split_once('@').map(|(id, _)| id).unwrap_or("");
    let selected = info
        .plugins
        .iter()
        .position(|(id, _)| id == current_plugin)
        .unwrap_or(0);
    let Some(plugin_choice) = tui.select_field(
        "CONFIG",
        &labels,
        1,
        &plugin_choices,
        selected,
        false,
        &[selected],
    )?
    else {
        return Ok(());
    };
    map.insert(
        key("id"),
        key(&format!(
            "{}@{}",
            info.plugins[plugin_choice[0]].0,
            info.name.as_deref().unwrap_or_default()
        )),
    );
    let version = map
        .get(key("version"))
        .filter(|v| !v.is_null())
        .map(string)
        .unwrap_or_default();
    if let Some(value) = tui.edit_field("CONFIG", &labels, 2, &version)? {
        if value.is_empty() {
            map.remove(key("version"));
        } else {
            map.insert(key("version"), key(&value));
        }
    }
    Ok(())
}

fn specification_fields() -> [String; 8] {
    [
        "Arc42 · enabled",
        "Arc42 · path",
        "ADR · enabled",
        "ADR · path",
        "Project · enabled",
        "Project · path",
        "Spec-driven · enabled",
        "Spec-driven · framework",
    ]
    .map(str::to_owned)
}

fn specification_field_mut(yaml: &mut Value, index: usize) -> Option<&mut Value> {
    let project = get_mut(yaml, "project")?;
    if index < 6 {
        let documentation = get_mut(project, "documentation")?;
        let document = get_mut(
            documentation,
            if index < 2 {
                "arc42"
            } else if index < 4 {
                "adr"
            } else {
                "project"
            },
        )?;
        get_mut(
            document,
            if index.is_multiple_of(2) {
                "enabled"
            } else {
                "path"
            },
        )
    } else {
        let spec = get_mut(project, "specification")?;
        get_mut(spec, if index == 6 { "enabled" } else { "type" })
    }
}
fn skill_locations(yaml: &Value) -> Vec<(Option<usize>, usize, String)> {
    let mut result = Vec::new();
    let Some(project) = get(yaml, "project") else {
        return result;
    };
    if let Some(skills) = get(project, "skills").and_then(Value::as_sequence) {
        for (index, skill) in skills.iter().enumerate() {
            let name = get(skill, "name").map(string).unwrap_or_default();
            result.push((None, index, format!("{name}  ·  Global")));
        }
    }
    if let Some(paths) = get(project, "paths").and_then(Value::as_sequence) {
        for (path_index, path) in paths.iter().enumerate() {
            let scope = get(path, "path").map(string).unwrap_or_default();
            if let Some(skills) = get(path, "skills").and_then(Value::as_sequence) {
                for (index, skill) in skills.iter().enumerate() {
                    let name = get(skill, "name").map(string).unwrap_or_default();
                    result.push((Some(path_index), index, format!("{name}  ·  {scope}")));
                }
            }
        }
    }
    result
}
fn skill_list_mut(yaml: &mut Value, path_index: Option<usize>) -> Option<&mut Vec<Value>> {
    let project = get_mut(yaml, "project")?;
    let node = if let Some(path_index) = path_index {
        get_mut(project, "paths")?
            .as_sequence_mut()?
            .get_mut(path_index)?
    } else {
        project
    };
    get_mut(node, "skills")?.as_sequence_mut()
}
fn path_choices(yaml: &Value) -> Vec<String> {
    let mut choices = vec!["Global".into()];
    if let Some(paths) = get(yaml, "project")
        .and_then(|p| get(p, "paths"))
        .and_then(Value::as_sequence)
    {
        choices.extend(
            paths
                .iter()
                .filter_map(|path| get(path, "path").and_then(Value::as_str).map(str::to_owned)),
        );
    }
    choices
}
#[derive(Clone)]
struct PluginOption {
    id: String,
    market: String,
    name: String,
    details: PluginDetails,
}

fn plugin_options(infos: &[MarketplaceInfo]) -> Vec<PluginOption> {
    let mut options = BTreeMap::new();
    for info in infos {
        let Some(market) = info.name.as_deref() else {
            continue;
        };
        for (plugin, name) in &info.plugins {
            let id = format!("{plugin}@{market}");
            options.entry(id.clone()).or_insert_with(|| PluginOption {
                id,
                market: market.into(),
                name: name.clone(),
                details: info.plugin_details.get(plugin).cloned().unwrap_or_default(),
            });
        }
    }
    options.into_values().collect()
}

fn plugin_active(yaml: &Value, id: &str) -> bool {
    get(yaml, "project")
        .and_then(|p| get(p, "plugins"))
        .and_then(Value::as_sequence)
        .is_some_and(|plugins| {
            plugins
                .iter()
                .any(|p| get(p, "id").and_then(Value::as_str) == Some(id))
        })
}

fn toggle_global_plugin(yaml: &mut Value, id: &str) {
    let Some(project) = get_mut(yaml, "project").and_then(Value::as_mapping_mut) else {
        return;
    };
    let Some(plugins) = project
        .entry(key("plugins"))
        .or_insert(Value::Sequence(Vec::new()))
        .as_sequence_mut()
    else {
        return;
    };
    let active = plugins
        .iter()
        .any(|p| get(p, "id").and_then(Value::as_str) == Some(id));
    if active {
        plugins.retain(|p| get(p, "id").and_then(Value::as_str) != Some(id));
        if let Some(overrides) = project
            .get_mut(key("pluginMcpServers"))
            .and_then(Value::as_sequence_mut)
        {
            overrides.retain(|entry| get(entry, "plugin").and_then(Value::as_str) != Some(id));
        }
    } else {
        plugins.push(profile_entry(id));
    }
}

fn profile_scopes(yaml: &Value, id: &str) -> Vec<usize> {
    let Some(project) = get(yaml, "project") else {
        return Vec::new();
    };
    let mut scopes = Vec::new();
    let has_id = |node: &Value| get(node, "id").and_then(Value::as_str) == Some(id);
    if get(project, "profiles")
        .and_then(Value::as_sequence)
        .is_some_and(|items| items.iter().any(has_id))
    {
        scopes.push(0);
    }
    if let Some(paths) = get(project, "paths").and_then(Value::as_sequence) {
        for (index, path) in paths.iter().enumerate() {
            if get(path, "profiles")
                .and_then(Value::as_sequence)
                .is_some_and(|items| items.iter().any(has_id))
            {
                scopes.push(index + 1);
            }
        }
    }
    scopes
}
fn profile_entry(id: &str) -> Value {
    let mut map = Mapping::new();
    map.insert(key("id"), key(id));
    Value::Mapping(map)
}
fn set_profile_scopes(yaml: &mut Value, id: &str, scopes: &[usize]) {
    let Some(project) = get_mut(yaml, "project") else {
        return;
    };
    let update = |node: &mut Value, selected: bool| {
        if let Some(map) = node.as_mapping_mut() {
            let list = map
                .entry(key("profiles"))
                .or_insert(Value::Sequence(Vec::new()));
            if let Some(items) = list.as_sequence_mut() {
                items.retain(|entry| get(entry, "id").and_then(Value::as_str) != Some(id));
                if selected {
                    items.push(profile_entry(id));
                }
            }
        }
    };
    update(project, scopes.contains(&0));
    if let Some(paths) = get_mut(project, "paths").and_then(Value::as_sequence_mut) {
        for (index, path) in paths.iter_mut().enumerate() {
            update(path, !scopes.contains(&0) && scopes.contains(&(index + 1)));
        }
    }
}
fn profile_options(infos: &[MarketplaceInfo], yaml: &Value) -> Vec<ProfileOption> {
    infos
        .iter()
        .flat_map(|info| {
            let source = info.signature.split('|').nth(1).unwrap_or("").to_owned();
            let selector = crate::git_url::source_selector(&source).to_owned();
            let market = info
                .name
                .clone()
                .unwrap_or_else(|| marketplace_source_label(&source));
            let trusted = get(yaml, "marketplaces")
                .and_then(Value::as_sequence)
                .into_iter()
                .flatten()
                .any(|entry| {
                    marketplace_parts(entry).1 == source
                        && get(entry, "agentenv").and_then(Value::as_bool) == Some(true)
                        && get(entry, "trusted").and_then(Value::as_bool) == Some(true)
                });
            info.profiles
                .iter()
                .map(move |(id, name, category, forced)| ProfileOption {
                    id: format!("{id}@{selector}"),
                    name: name.clone(),
                    category: category.clone(),
                    description: info
                        .profile_descriptions
                        .get(id)
                        .cloned()
                        .unwrap_or_default(),
                    market: market.clone(),
                    source: source.clone(),
                    forced: *forced && trusted,
                    declared_forced: *forced,
                    trusted,
                    hooks: info.profile_hooks.get(id).cloned().unwrap_or_default(),
                    hook_details: info
                        .profile_hook_details
                        .get(id)
                        .cloned()
                        .unwrap_or_default(),
                    agents: info.agents.clone(),
                    rules: info.profile_rules.get(id).cloned().unwrap_or_default(),
                    mcp_servers: info
                        .profile_mcp_servers
                        .get(id)
                        .cloned()
                        .unwrap_or_default(),
                })
        })
        .collect()
}

fn load_profile_choices(root: &Path, profiles: &[ProfileOption]) -> ProfileChoices {
    let Ok(data) = fs::read_to_string(root.join(".agentenv/selections.yaml"))
        .and_then(|text| serde_yaml::from_str::<Value>(&text).map_err(std::io::Error::other))
    else {
        return BTreeMap::new();
    };
    let mut choices = BTreeMap::new();
    for entry in get(&data, "selections")
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
    {
        let Ok(selection) = serde_yaml::from_value::<crate::profiles::Selection>(entry.clone())
        else {
            continue;
        };
        if let Some(profile) = profiles.iter().find(|profile| {
            profile.source == selection.marketplace
                && profile.id.split('@').next() == Some(selection.profile.as_str())
        }) {
            choices.insert((profile.id.clone(), selection.scope.clone()), selection);
        }
    }
    choices
}

fn prepare_profile_choices(yaml: &Value, profiles: &[ProfileOption], choices: &mut ProfileChoices) {
    for profile in profiles {
        let scopes = profile_scopes(yaml, &profile.id);
        let mut names = Vec::new();
        if profile.forced || scopes.contains(&0) {
            names.push(".".to_owned());
        } else {
            for scope in scopes.iter().filter(|scope| **scope > 0) {
                names.push(current_scope_name(yaml, Some(*scope - 1)));
            }
        }
        for scope in names {
            let entry = choices
                .entry((profile.id.clone(), scope.clone()))
                .or_insert_with(|| {
                    crate::profiles::Selection::new(
                        profile.source.clone(),
                        profile.id.split('@').next().unwrap_or_default().into(),
                        scope.clone(),
                    )
                });
            let hooks: Vec<_> = profile
                .hooks
                .iter()
                .filter(|(id, _)| scope == "." || !id.starts_with("git:"))
                .map(|(id, _)| id.clone())
                .collect();
            entry.automatic_profile = profile.forced && scope == ".";
            entry.refresh_defaults(&hooks, &profile.rules, profile.trusted);
            if scope == "." {
                entry.refresh_mcp_defaults(&profile.mcp_servers, profile.trusted);
            }
        }
    }
}

fn profile_hook_updates(
    initial: &ProfileChoices,
    choices: &ProfileChoices,
    profiles: &[ProfileOption],
    yaml: &Value,
) -> Vec<ProfileHookUpdate> {
    choices
        .iter()
        .filter(|(key, value)| {
            let Some(profile) = profiles.iter().find(|profile| profile.id == key.0) else {
                return false;
            };
            let scopes = profile_scopes(yaml, &profile.id);
            let active = (key.1 == "." && (profile.forced || scopes.contains(&0)))
                || (!profile.forced
                    && !scopes.contains(&0)
                    && scopes
                        .iter()
                        .filter(|scope| **scope > 0)
                        .any(|scope| current_scope_name(yaml, Some(*scope - 1)) == key.1));
            active && initial.get(*key) != Some(*value)
        })
        .map(|(_, selection)| selection.clone())
        .collect()
}

fn removed_profile_hooks(
    initial: &ProfileChoices,
    choices: &ProfileChoices,
) -> Vec<ProfileHookUpdate> {
    initial
        .iter()
        .filter(|(key, _)| !choices.contains_key(*key))
        .map(|(_, selection)| selection.clone())
        .collect()
}

fn project_path_rows(yaml: &Value) -> Vec<String> {
    let mut rows = vec!["/ (global)".into()];
    if let Some(paths) = get(yaml, "project")
        .and_then(|project| get(project, "paths"))
        .and_then(Value::as_sequence)
    {
        rows.extend(paths.iter().map(|entry| {
            let path = get(entry, "path").map(string).unwrap_or_default();
            format!("{path}/")
        }));
    }
    rows
}

fn path_navigation_rows(
    yaml: &Value,
    selected_path: usize,
    field: usize,
    expanded: bool,
) -> (Vec<TreeRow>, usize) {
    let paths = project_path_rows(yaml);
    let mut rows = Vec::new();
    let mut selected_row = 0;
    for (index, path) in paths.iter().enumerate() {
        if index == selected_path {
            if expanded {
                rows.push(TreeRow::Expanded(path.clone()));
                let fields = scope_fields(index == 0);
                for (position, (id, label)) in fields.iter().enumerate() {
                    if *id == field {
                        selected_row = rows.len();
                    }
                    rows.push(TreeRow::branch(label, &[], position + 1 == fields.len()));
                }
            } else {
                selected_row = rows.len();
                rows.push(TreeRow::Root(path.clone()));
            }
        } else {
            rows.push(TreeRow::Root(path.clone()));
        }
    }
    (rows, selected_row)
}

fn current_scope_name(yaml: &Value, scope: Option<usize>) -> String {
    scope
        .and_then(|index| {
            get(yaml, "project")
                .and_then(|project| get(project, "paths"))
                .and_then(Value::as_sequence)
                .and_then(|paths| paths.get(index))
                .and_then(|entry| get(entry, "path"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| ".".into())
}

fn instruction_scopes(yaml: &Value) -> Vec<String> {
    let mut scopes = vec![".".to_owned()];
    if let Some(paths) = get(yaml, "project")
        .and_then(|project| get(project, "paths"))
        .and_then(Value::as_sequence)
    {
        scopes.extend(paths.iter().filter_map(|path| {
            get(path, "path")
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
        }));
    }
    scopes
}

fn resolved_target_location(target: Option<&Path>) -> Option<PathBuf> {
    let path = target?.to_path_buf();
    Some(config::canonical(&path).unwrap_or_else(|_| std::path::absolute(&path).unwrap_or(path)))
}

fn resolved_project_path(target: Option<&Path>, relative: &str) -> Option<PathBuf> {
    let target = resolved_target_location(target)?;
    if relative.is_empty() || relative == "." {
        return Some(target);
    }
    resolved_target_location(Some(&target.join(relative)))
}

fn relative_directory(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = config::canonical(root).ok()?;
    let path = config::canonical(path).ok()?;
    let root_parts = root.components().collect::<Vec<_>>();
    let path_parts = path.components().collect::<Vec<_>>();
    let common = root_parts
        .iter()
        .zip(&path_parts)
        .take_while(|(left, right)| left == right)
        .count();
    if common == 0 {
        return None;
    }
    let mut relative = PathBuf::new();
    for _ in &root_parts[common..] {
        relative.push("..");
    }
    for part in &path_parts[common..] {
        relative.push(part.as_os_str());
    }
    if relative.as_os_str().is_empty() {
        relative.push(".");
    }
    Some(relative)
}

fn browser_location(browser: &BrowserState, config_root: &Path) -> String {
    match &browser.target {
        BrowserTarget::Specification(_) | BrowserTarget::ProjectPath(_) => browser
            .root_limit
            .as_deref()
            .and_then(|root| bounded_directory(root, &browser.current))
            .filter(|relative| !relative.as_os_str().is_empty())
            .map_or_else(|| ".".into(), |relative| portable_relative_path(&relative)),
        BrowserTarget::MarketplaceSource(_) => relative_directory(config_root, &browser.current)
            .map_or_else(
                || "(different volume)".into(),
                |path| portable_relative_path(&path),
            ),
        BrowserTarget::RepositorySource | BrowserTarget::TargetDirectory => {
            config::canonical(&browser.current)
                .unwrap_or_else(|_| browser.current.clone())
                .display()
                .to_string()
        }
    }
}

fn browser_display_rows(browser: &BrowserState) -> Vec<String> {
    directory_rows(browser).0
}

fn path_skill_entries(yaml: &Value, scope: Option<usize>) -> Vec<PathSkillEntry> {
    let Some(project) = get(yaml, "project") else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    if let Some(path_index) = scope {
        if let Some(global) = get(project, "skills").and_then(Value::as_sequence) {
            entries.extend(global.iter().enumerate().map(|(index, skill)| {
                PathSkillEntry {
                    scope: None,
                    index,
                    name: get(skill, "name")
                        .map(string)
                        .unwrap_or_else(|| "(unnamed skill)".into()),
                    inherited: true,
                }
            }));
        }
        if let Some(local) = get(project, "paths")
            .and_then(Value::as_sequence)
            .and_then(|paths| paths.get(path_index))
            .and_then(|path| get(path, "skills"))
            .and_then(Value::as_sequence)
        {
            entries.extend(local.iter().enumerate().map(|(index, skill)| {
                PathSkillEntry {
                    scope: Some(path_index),
                    index,
                    name: get(skill, "name")
                        .map(string)
                        .unwrap_or_else(|| "(unnamed skill)".into()),
                    inherited: false,
                }
            }));
        }
    } else if let Some(global) = get(project, "skills").and_then(Value::as_sequence) {
        entries.extend(global.iter().enumerate().map(|(index, skill)| {
            PathSkillEntry {
                scope: None,
                index,
                name: get(skill, "name")
                    .map(string)
                    .unwrap_or_else(|| "(unnamed skill)".into()),
                inherited: false,
            }
        }));
    }
    entries
}

// Scope field IDs are shared with the detail handlers. Their display order
// depends on whether the selected scope is global.
fn scope_fields(global: bool) -> &'static [(usize, &'static str)] {
    if global {
        &[
            (0, "Relative Path"),
            (5, "Instructions"),
            (4, "Command Rules"),
            (3, "Plugins"),
            (6, "MCP Servers"),
            (1, "Profiles"),
            (2, "Skills"),
        ]
    } else {
        &[
            (0, "Relative Path"),
            (5, "Instructions"),
            (4, "Command Rules"),
            (1, "Profiles"),
            (2, "Skills"),
        ]
    }
}

fn project_command_rules(yaml: &Value) -> Vec<CommandRule> {
    get(yaml, "project")
        .and_then(|project| get(project, "commandRules"))
        .map(|rules| serde_yaml::from_value(rules.clone()).expect("validated command rules"))
        .unwrap_or_default()
}

fn project_mcp_servers(yaml: &Value) -> Vec<crate::mcp::Server> {
    get(yaml, "project")
        .and_then(|project| get(project, "mcpServers"))
        .and_then(|servers| serde_yaml::from_value(servers.clone()).ok())
        .unwrap_or_default()
}

struct McpListEntry {
    project_index: Option<usize>,
    plugin: Option<String>,
    id: String,
    transport: String,
    information: String,
    enabled: bool,
    partial: bool,
    default_enabled: bool,
}

fn project_mcp_entries(yaml: &Value, plugins: &[PluginOption], root: &Path) -> Vec<McpListEntry> {
    let mut entries: Vec<_> = project_mcp_servers(yaml)
        .iter()
        .enumerate()
        .map(|(index, server)| McpListEntry {
            project_index: Some(index),
            plugin: None,
            id: server.id.clone(),
            transport: format!("{:?}", server.transport).to_lowercase(),
            information: server
                .command
                .clone()
                .or_else(|| server.url.clone())
                .unwrap_or_default(),
            enabled: server.enabled.unwrap_or(true),
            partial: false,
            default_enabled: true,
        })
        .collect();
    let legacy = crate::runtime::legacy_disabled_plugin_mcp(root).unwrap_or_default();
    let codex_legacy = crate::runtime::codex_disabled_plugin_mcp(root).unwrap_or_default();
    let overrides: Vec<crate::mcp::PluginServer> = get(yaml, "project")
        .and_then(|p| get(p, "pluginMcpServers"))
        .and_then(|v| serde_yaml::from_value(v.clone()).ok())
        .unwrap_or_default();
    for plugin in plugins
        .iter()
        .filter(|plugin| plugin_active(yaml, &plugin.id))
    {
        for (id, server) in &plugin.details.mcp_servers {
            let identity = crate::runtime::plugin_mcp_key(&plugin.id, id);
            let defaults: Vec<_> = server
                .agents
                .iter()
                .map(|agent| {
                    if agent == "claude-code" {
                        !legacy.contains(&identity)
                    } else {
                        !codex_legacy.contains(&identity)
                    }
                })
                .collect();
            let states: Vec<_> = server
                .agents
                .iter()
                .zip(&defaults)
                .map(|(agent, default)| {
                    overrides
                        .iter()
                        .find(|entry| {
                            entry.plugin == plugin.id
                                && entry.server == *id
                                && entry.agents.contains(agent)
                        })
                        .or_else(|| {
                            overrides.iter().find(|entry| {
                                entry.plugin == plugin.id
                                    && entry.server == *id
                                    && entry.agents.is_empty()
                            })
                        })
                        .map_or(*default, |entry| entry.enabled)
                })
                .collect();
            let enabled = states.iter().any(|enabled| *enabled);
            let partial = enabled && states.iter().any(|enabled| !enabled);
            entries.push(McpListEntry {
                project_index: None,
                plugin: Some(plugin.id.clone()),
                id: id.clone(),
                transport: server.transport.clone(),
                information: format!(
                    "{}/{}{}",
                    plugin.id,
                    id,
                    if partial { " · partially enabled" } else { "" }
                ),
                enabled,
                partial,
                default_enabled: defaults.iter().all(|enabled| *enabled),
            });
        }
    }
    entries
}

fn toggle_plugin_mcp(yaml: &mut Value, entry: &McpListEntry) {
    let Some(plugin) = &entry.plugin else {
        return;
    };
    let Some(project) = get_mut(yaml, "project").and_then(Value::as_mapping_mut) else {
        return;
    };
    let values = project
        .entry(key("pluginMcpServers"))
        .or_insert_with(|| Value::Sequence(Vec::new()));
    let Some(values) = values.as_sequence_mut() else {
        return;
    };
    values.retain(|v| {
        !(get(v, "plugin").and_then(Value::as_str) == Some(plugin.as_str())
            && get(v, "server").and_then(Value::as_str) == Some(entry.id.as_str()))
    });
    let enabled = entry.partial || !entry.enabled;
    if enabled != entry.default_enabled || entry.partial {
        if let Ok(value) = serde_yaml::to_value(crate::mcp::PluginServer {
            plugin: plugin.clone(),
            server: entry.id.clone(),
            enabled,
            agents: Vec::new(),
        }) {
            values.push(value);
        }
    }
}

fn save_mcp_server(editor: &mut Option<McpEditor>, yaml: &mut Value, cursor: &mut usize) -> bool {
    let Some(active) = editor.as_mut() else {
        return true;
    };
    let result = active.finish().and_then(|server| {
        let project = get_mut(yaml, "project")
            .and_then(Value::as_mapping_mut)
            .ok_or("Project settings are unavailable")?;
        let servers = project
            .entry(key("mcpServers"))
            .or_insert_with(|| Value::Sequence(Vec::new()))
            .as_sequence_mut()
            .ok_or("MCP servers must be a list")?;
        let value = serde_yaml::to_value(&server).map_err(|e| e.to_string())?;
        if servers.iter().enumerate().any(|(i, v)| {
            Some(i) != active.index
                && get(v, "id").and_then(Value::as_str) == Some(server.id.as_str())
        }) {
            return Err("MCP server id already exists".into());
        }
        let index = active.index.unwrap_or(servers.len());
        if index < servers.len() {
            servers[index] = value;
        } else {
            servers.push(value);
        }
        Ok(index)
    });
    match result {
        Ok(index) => {
            *cursor = index;
            *editor = None;
            true
        }
        Err(error) => {
            active.set_error(error);
            false
        }
    }
}

fn remove_mcp_server(yaml: &mut Value, index: usize) {
    if let Some(servers) = get_mut(yaml, "project")
        .and_then(|p| get_mut(p, "mcpServers"))
        .and_then(Value::as_sequence_mut)
    {
        if index < servers.len() {
            servers.remove(index);
        }
    }
}

fn save_command_rule(
    editor: &mut Option<CommandRuleEditor>,
    yaml: &mut Value,
    cursor: &mut usize,
) -> bool {
    let Some(active) = editor.as_mut() else {
        return true;
    };
    let result = active.finish().and_then(|rule| {
        let value = serde_yaml::to_value(rule).map_err(|error| error.to_string())?;
        let project = get_mut(yaml, "project")
            .and_then(Value::as_mapping_mut)
            .ok_or("Project settings are unavailable")?;
        let index = if let Some(index) = active.index {
            let rules = project
                .get_mut(key("commandRules"))
                .and_then(Value::as_sequence_mut)
                .ok_or("Command rule no longer exists")?;
            *rules
                .get_mut(index)
                .ok_or("Command rule no longer exists")? = value;
            index
        } else {
            let rules = project
                .entry(key("commandRules"))
                .or_insert_with(|| Value::Sequence(Vec::new()))
                .as_sequence_mut()
                .ok_or("Command rules must be a list")?;
            rules.push(value);
            rules.len() - 1
        };
        Ok(index)
    });
    match result {
        Ok(index) => {
            *cursor = index;
            *editor = None;
            true
        }
        Err(error) => {
            active.set_error(error);
            false
        }
    }
}

fn remove_command_rule(yaml: &mut Value, index: usize) {
    let Some(project) = get_mut(yaml, "project").and_then(Value::as_mapping_mut) else {
        return;
    };
    let Some(rules) = project
        .get_mut(key("commandRules"))
        .and_then(Value::as_sequence_mut)
    else {
        return;
    };
    if index < rules.len() {
        rules.remove(index);
    }
    if rules.is_empty() {
        project.remove(key("commandRules"));
    }
}

fn move_scope_selection(selected: &mut usize, down: bool, global: bool) -> bool {
    let fields = scope_fields(global);
    let mut position = fields
        .iter()
        .position(|(id, _)| id == selected)
        .unwrap_or(0);
    let changed = move_selection(&mut position, down, fields.len());
    *selected = fields[position].0;
    changed
}

fn shorten_source(source: &str) -> String {
    let source = crate::git_url::redact(source);
    if source.chars().count() <= 25 {
        return source;
    }
    source
        .chars()
        .take(24)
        .chain(std::iter::once('…'))
        .collect()
}

fn skill_grid_rows(yaml: &Value, skills: &[PathSkillEntry]) -> Vec<[String; 4]> {
    skills
        .iter()
        .map(|entry| {
            let skill =
                skill_list_mut_ref(yaml, entry.scope).and_then(|list| list.get(entry.index));
            let field = |name: &str| {
                skill
                    .and_then(|v| get(v, name))
                    .map(string)
                    .unwrap_or_else(|| "—".into())
            };
            [
                if entry.scope.is_none() { "[G]" } else { "[P]" }.into(),
                entry.name.clone(),
                field("type"),
                shorten_source(&field("source")),
            ]
        })
        .collect()
}

fn is_marketplace_skill(yaml: &Value, skill: &PathSkillEntry) -> bool {
    skill_list_mut_ref(yaml, skill.scope)
        .and_then(|v| v.get(skill.index))
        .and_then(|v| get(v, "type"))
        .and_then(Value::as_str)
        == Some("marketplace")
}

const SKILL_DETAIL_FIELDS: [&str; 5] = ["type", "source", "ref", "sparse", "name"];

fn skill_supports_sparse(yaml: &Value, entry: &PathSkillEntry) -> bool {
    let kind = skill_list_mut_ref(yaml, entry.scope)
        .and_then(|list| list.get(entry.index))
        .and_then(|skill| get(skill, "type"))
        .and_then(Value::as_str);
    matches!(kind, Some("github" | "remote"))
}

fn skill_detail_rows(yaml: &Value, entry: &PathSkillEntry) -> Vec<String> {
    let Some(skill) = skill_list_mut_ref(yaml, entry.scope).and_then(|list| list.get(entry.index))
    else {
        return Vec::new();
    };
    let rows = SKILL_DETAIL_FIELDS
        .iter()
        .map(|field| {
            let value = get(skill, field)
                .filter(|value| {
                    !value.is_null() && !value.as_str().is_some_and(|text| text.trim().is_empty())
                })
                .map(string)
                .unwrap_or_else(|| "-".into());
            let label = match *field {
                "type" => "Type",
                "source" => "Source",
                "ref" => "Ref",
                "sparse" => "Sparse",
                _ => "Name",
            };
            (label, value)
        })
        .collect::<Vec<_>>();
    aligned_rows(&rows)
}

type LocalSkillDescriptions = BTreeMap<(String, String), Option<String>>;
type InstalledSkillDescriptions = BTreeMap<(Option<usize>, CatalogSource, String), String>;

fn installed_skill_descriptions(
    yaml: &Value,
    workspace: &crate::workspace::Workspace,
    manifest: &str,
) -> InstalledSkillDescriptions {
    use sha2::{Digest, Sha256};
    // The installed state stores a resolved commit but does not store the original ref.
    // Reuse it only for declarations from the exact applied manifest.
    if workspace.manifest_digest != format!("{:x}", Sha256::digest(manifest.as_bytes())) {
        return BTreeMap::new();
    }
    project_skill_entries(yaml)
        .filter_map(|(scope, entry)| {
            let source = catalog_source(entry);
            if !matches!(source.kind.as_str(), "github" | "remote" | "marketplace") {
                return None;
            }
            let name = get(entry, "name")?.as_str()?;
            let location = current_scope_name(yaml, scope);
            let installed = workspace
                .selections
                .iter()
                .find(|selection| Path::new(&selection.path) == Path::new(&location))?
                .skills
                .get(name)?;
            Some((
                (scope, source, name.to_owned()),
                installed.description.clone(),
            ))
        })
        .collect()
}

fn selected_skill_description(
    yaml: &Value,
    skill: &PathSkillEntry,
    root: &Path,
    infos: &[MarketplaceInfo],
    local: &mut LocalSkillDescriptions,
    catalogs: &mut CatalogCache,
    installed: &InstalledSkillDescriptions,
) -> Option<String> {
    let entry = skill_list_mut_ref(yaml, skill.scope)?.get(skill.index)?;
    let source = catalog_source(entry);
    if source.source.is_empty() {
        return None;
    }
    if source.kind == "local" {
        if let Some(description) = catalogs
            .cached(&source)
            .and_then(|info| info.skill_descriptions.get(&skill.name))
        {
            return Some(description.clone());
        }
        return local
            .entry((source.source.clone(), skill.name.clone()))
            .or_insert_with(|| {
                crate::workspace::description_in_source(&root.join(&source.source), &skill.name)
            })
            .clone();
    }
    let info = if source.kind == "marketplace" {
        infos
            .iter()
            .find(|info| info.id.as_deref() == Some(source.source.as_str()))
    } else {
        catalogs.get(root, &source)
    };
    if let Some(info) = info {
        return info.skill_descriptions.get(&skill.name).cloned();
    }
    installed
        .get(&(skill.scope, source, skill.name.clone()))
        .cloned()
        .or_else(|| Some(NOT_INDEXED.into()))
}

fn skill_list_mut_ref(yaml: &Value, path_index: Option<usize>) -> Option<&Vec<Value>> {
    let project = get(yaml, "project")?;
    let node = if let Some(path_index) = path_index {
        get(project, "paths")?.as_sequence()?.get(path_index)?
    } else {
        project
    };
    get(node, "skills")?.as_sequence()
}

fn scoped_profiles(
    yaml: &Value,
    profiles: &[ProfileOption],
    scope: Option<usize>,
) -> Vec<(bool, bool, String, String)> {
    profiles
        .iter()
        .map(|profile| {
            let scopes = profile_scopes(yaml, &profile.id);
            let global = profile.forced || scopes.contains(&0);
            let active_here = scope.map_or(global, |index| global || scopes.contains(&(index + 1)));
            let locked = profile.forced || (scope.is_some() && global);
            (
                active_here,
                locked,
                profile.market.clone(),
                profile.name.clone(),
            )
        })
        .collect()
}

fn effective_hook_agents(
    yaml: &Value,
    profile: &ProfileOption,
    hook: &crate::profiles::AiHook,
) -> Vec<String> {
    get(yaml, "agents")
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(|agent| {
            agent
                .as_str()
                .or_else(|| get(agent, "id").and_then(Value::as_str))
        })
        .filter(|agent| {
            (profile.agents.is_empty() || profile.agents.iter().any(|a| a == agent))
                && (hook.agents.is_empty() || hook.agents.iter().any(|a| a == agent))
        })
        .map(str::to_owned)
        .collect()
}

fn scoped_hook_rows(
    yaml: &Value,
    profile: Option<&ProfileOption>,
    scope: Option<usize>,
    choices: &ProfileChoices,
) -> (Vec<tui::ActivationTableRow>, bool, String) {
    let Some(profile) = profile else {
        return (Vec::new(), true, ".".into());
    };
    let scopes = profile_scopes(yaml, &profile.id);
    let global = profile.forced || scopes.contains(&0);
    let active_here = scope.map_or(global, |index| global || scopes.contains(&(index + 1)));
    let hook_scope = if scope.is_some() && global {
        ".".into()
    } else {
        current_scope_name(yaml, scope)
    };
    let locked = (scope.is_some() && global) || !active_here;
    let selection = choices.get(&(profile.id.clone(), hook_scope.clone()));
    let mut rows: Vec<_> = profile
        .hooks
        .iter()
        .filter(|(id, _)| scope.is_none() || !id.starts_with("git:"))
        .map(|(id, event)| {
            let enabled = active_here
                && selection.is_some_and(|entry| entry.hook_selected(id, profile.trusted));
            let origin = if selection.is_some_and(|entry| entry.excluded_hooks.contains(id)) {
                "explicitly deselected"
            } else if selection.is_some_and(|entry| entry.hooks.contains(id)) {
                "explicit"
            } else if enabled {
                "trusted"
            } else {
                "unselected"
            };
            let event = if let Some(hook) = profile.hook_details.get(id) {
                let agents = effective_hook_agents(yaml, profile, hook);
                if agents.is_empty() {
                    format!("{event} · no matching agent")
                } else {
                    format!("{event} · {}", agents.join(", "))
                }
            } else {
                event.clone()
            };
            (
                enabled,
                locked,
                format!("Hook · {event}"),
                format!("{id} · {origin}"),
            )
        })
        .collect();
    for rule in &profile.rules {
        let enabled = active_here
            && selection.is_some_and(|entry| entry.rule_selected(rule, profile.trusted));
        let origin = if selection.is_some_and(|entry| {
            entry
                .excluded_command_rules
                .iter()
                .any(|r| r.normalized() == rule.normalized())
        }) {
            "explicitly deselected"
        } else if selection.is_some_and(|entry| {
            entry
                .command_rules
                .iter()
                .any(|r| r.normalized() == rule.normalized())
        }) {
            "explicit"
        } else if enabled {
            "trusted"
        } else {
            "unselected"
        };
        let agents = rule
            .agents
            .as_ref()
            .map(|ids| format!(" [{}]", ids.join(", ")))
            .unwrap_or_default();
        let reason = rule
            .justification
            .as_ref()
            .map(|text| format!(" · {text}"))
            .unwrap_or_default();
        rows.push((
            enabled,
            locked,
            format!("Command Rule · {:?}", rule.decision),
            format!("{}{agents}{reason} · {origin}", rule.command),
        ));
    }
    if scope.is_none() {
        for server in &profile.mcp_servers {
            let enabled = active_here
                && selection.is_some_and(|entry| entry.mcp_selected(server, profile.trusted));
            rows.push((
                enabled,
                locked,
                format!("MCP · {:?}", server.transport).to_lowercase(),
                server.id.clone(),
            ));
        }
    }
    (rows, locked, hook_scope)
}

fn path_can_toggle(
    yaml: &Value,
    profile: Option<&ProfileOption>,
    scope: Option<usize>,
    focus: (usize, usize),
    hook_cursor: usize,
    plugin_available: bool,
    choices: &ProfileChoices,
) -> bool {
    match focus {
        (2, 1) => profile.is_some_and(|profile| {
            !scoped_profiles(yaml, std::slice::from_ref(profile), scope)[0].1
        }),
        (3, 1) => {
            let (rows, locked, _) = scoped_hook_rows(yaml, profile, scope, choices);
            !locked && hook_cursor < rows.len()
        }
        (2, 3) => scope.is_none() && plugin_available,
        _ => false,
    }
}

fn project_legend(actions: &AvailableActions, editing_rule: bool, editing_agent: bool) -> String {
    let mut keys = if editing_rule {
        vec!["Enter Select", "Esc Back"]
    } else if editing_agent {
        vec!["Esc Preview", "Ctrl+U Clear"]
    } else {
        vec!["Tab Pages", "Enter Select"]
    };
    actions.edit_hints(&mut keys);
    keys.push("F2 Save");
    actions.collection_hints(&mut keys);
    keys.push("F10 Exit");
    selection::prioritize_escape(&keys.join("  ·  ")).into_owned()
}

#[allow(clippy::too_many_arguments)]
fn render_project_paths(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    yaml: &Value,
    root: &Path,
    target: Option<&Path>,
    profiles: &[ProfileOption],
    plugins: &[PluginOption],
    plugin_cursor: usize,
    selected_path: usize,
    focus: usize,
    field_cursor: usize,
    profile_cursor: usize,
    hook_cursor: usize,
    rule_cursor: usize,
    skill_cursor: usize,
    skill_detail_cursor: usize,
    skill_description: Option<&str>,
    choices: &ProfileChoices,
    inspector: &InspectorState,
    instructions: &mut Instructions,
    rule_editor: Option<&mut CommandRuleEditor>,
) {
    let [left, right] = tui::config_navigation_columns(area);
    let (path_rows, selected_row) =
        path_navigation_rows(yaml, selected_path, field_cursor, focus > 0);
    tui::config_tree_list(
        frame,
        left,
        "PROJECT PATHS",
        &path_rows,
        selected_row.min(path_rows.len().saturating_sub(1)),
        focus <= 1 && matches!(inspector, InspectorState::View),
        if focus <= 1 {
            tui::TEAL
        } else {
            crate::ui::theme::INSPECTOR_ACCENT
        },
    );

    if let Some(editor) = rule_editor {
        editor.render(frame, right);
        return;
    }

    let path_scope = selected_path.checked_sub(1);
    let selected_path_name = current_scope_name(yaml, path_scope);

    if field_cursor == 5 {
        instructions.render(frame, right, &selected_path_name);
        return;
    }

    if let InspectorState::Browser(browser) = inspector {
        if matches!(browser.target, BrowserTarget::ProjectPath(_)) {
            let rows = browser_display_rows(browser);
            let path_label = browser_location(browser, root);
            tui::config_browser(
                frame,
                right,
                &path_label,
                &rows,
                browser.selected.min(rows.len().saturating_sub(1)),
                true,
                tui::TEAL,
            );
            return;
        }
    }

    if field_cursor == 0 {
        let relative = if path_scope.is_none() {
            "."
        } else {
            selected_path_name.as_str()
        };
        let resolved = resolved_project_path(target, relative)
            .map_or_else(|| "Not selected".into(), |path| path.display().to_string());
        tui::config_path_settings(frame, right, relative, &resolved);
        return;
    }

    let vertical_constraints = if field_cursor == 6 {
        [
            Constraint::Percentage(54),
            Constraint::Length(1),
            Constraint::Min(1),
        ]
    } else if matches!(field_cursor, 3 | 4) {
        [
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(9),
        ]
    } else if field_cursor == 1 {
        [
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(8),
        ]
    } else if field_cursor == 2 {
        [
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(15),
        ]
    } else {
        [
            Constraint::Percentage(54),
            Constraint::Length(1),
            Constraint::Min(1),
        ]
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vertical_constraints)
        .split(right);
    if field_cursor == 6 {
        let servers = project_mcp_entries(yaml, plugins, root);
        let entries: Vec<_> = servers
            .iter()
            .map(|server| {
                (
                    server.enabled,
                    false,
                    format!("{} · {}", server.id, server.transport),
                    server.information.clone(),
                )
            })
            .collect();
        tui::config_activation_table_notice(
            frame,
            rows[0],
            "MCP SERVERS",
            ["STATUS", "ID / TYPE", "INFORMATION"],
            &entries,
            rule_cursor.min(entries.len().saturating_sub(1)),
            focus == 2 && matches!(inspector, InspectorState::View),
            if focus == 2 { tui::TEAL } else { tui::LINE },
            None,
        );
        if let Some(server) = servers.get(rule_cursor) {
            let mut details = vec![
                ("ID".into(), server.id.clone()),
                ("Type".into(), server.transport.clone()),
                ("Information".into(), server.information.clone()),
                (
                    "Source".into(),
                    server.plugin.clone().unwrap_or_else(|| "Project".into()),
                ),
            ];
            if let Some(index) = server.project_index {
                if let Some(definition) = project_mcp_servers(yaml).get(index) {
                    details.extend(
                        definition
                            .details()
                            .into_iter()
                            .skip(2)
                            .filter(|(name, _)| name != "Agents"),
                    );
                }
            }
            tui::config_detail_table(frame, rows[2], "MCP DETAILS", &details);
        }
        return;
    }
    if field_cursor == 4 {
        let rules = project_command_rules(yaml);
        let table = rules
            .iter()
            .map(|rule| {
                [
                    decision_label(rule.decision).to_owned(),
                    agents_label(rule.agents.as_deref()),
                    rule.command.clone(),
                ]
            })
            .collect::<Vec<_>>();
        tui::config_scrolling_grid_table(
            frame,
            rows[0],
            if path_scope.is_some() {
                "COMMAND RULES · GLOBAL"
            } else {
                "COMMAND RULES"
            },
            ["DECISION", "AGENTS", "COMMAND"],
            &table,
            rule_cursor.min(table.len().saturating_sub(1)),
            focus == 2 && matches!(inspector, InspectorState::View),
            if focus == 2 {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
        let mut details = rules.get(rule_cursor).map_or_else(Vec::new, |rule| {
            vec![
                ("Command".into(), rule.command.clone()),
                ("Decision".into(), decision_label(rule.decision).into()),
                ("Agents".into(), agents_label(rule.agents.as_deref())),
                (
                    "Justification".into(),
                    rule.justification.clone().unwrap_or_default(),
                ),
            ]
        });
        if path_scope.is_some() {
            details.push(("Scope".into(), "Project-wide · edit under Global".into()));
        }
        tui::config_detail_table(frame, rows[2], "RULE DETAILS", &details);
        return;
    }
    if field_cursor == 3 {
        let selected = plugins.get(plugin_cursor);
        let hooks = selected.map_or(&[][..], |plugin| plugin.details.hooks.as_slice());
        if focus == 3 {
            tui::config_readonly_hooks(
                frame,
                rows[0],
                hooks,
                hook_cursor.min(hooks.len().saturating_sub(1)),
                matches!(inspector, InspectorState::View),
            );
            let details = hooks
                .get(hook_cursor)
                .map_or_else(Vec::new, |(event, hook)| {
                    vec![
                        (
                            "Plugin".into(),
                            selected.map_or_else(|| "—".into(), |plugin| plugin.name.clone()),
                        ),
                        ("Event".into(), event.clone()),
                        ("Hook".into(), hook.clone()),
                    ]
                });
            tui::config_detail_table(frame, rows[2], "HOOK DETAILS", &details);
            return;
        }
        let plugin_rows: Vec<_> = plugins
            .iter()
            .map(|plugin| {
                (
                    plugin_active(yaml, &plugin.id),
                    path_scope.is_some(),
                    plugin.market.clone(),
                    plugin.name.clone(),
                )
            })
            .collect();
        tui::config_profile_table(
            frame,
            rows[0],
            "PLUGINS",
            &plugin_rows,
            plugin_cursor.min(plugin_rows.len().saturating_sub(1)),
            focus == 2 && matches!(inspector, InspectorState::View),
            if focus == 2 {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
        let mut details = Vec::new();
        if let Some(plugin) = selected {
            details.push(("Name".into(), plugin.name.clone()));
            details.push(("Description".into(), plugin.details.description.clone()));
            details.push(("Version".into(), plugin.details.version.clone()));
            if !plugin.details.owner.is_empty() {
                details.push(("Owner".into(), plugin.details.owner.clone()));
            }
            if !plugin.details.license.is_empty() {
                details.push(("License".into(), plugin.details.license.clone()));
            }
        }
        tui::config_detail_table(frame, rows[2], "PLUGIN DETAILS", &details);
        return;
    }
    if field_cursor == 1 {
        let selected = profiles.get(profile_cursor);
        if focus == 3 {
            let (hooks, _, hook_scope) = scoped_hook_rows(yaml, selected, path_scope, choices);
            tui::config_activation_table_notice(
                frame,
                rows[0],
                "PROFILE CONFIGURATION",
                ["STATUS", "TYPE", "INFORMATION"],
                &hooks,
                hook_cursor.min(hooks.len().saturating_sub(1)),
                matches!(inspector, InspectorState::View),
                tui::TEAL,
                path_scope.map(|_| "Hooks and command rules are registered at project root. AI hooks run in the selected path. Command rules apply project-wide."),
            );
            let mut details = Vec::new();
            if let Some((active, locked, event, hook_id)) = hooks.get(hook_cursor) {
                details.push((
                    "Profile".into(),
                    selected.map_or_else(|| "—".into(), |p| p.name.clone()),
                ));
                details.push(("Event / Rule".into(), event.clone()));
                details.push(("Hook / Command".into(), hook_id.clone()));
                if let Some((profile, hook)) = selected.and_then(|profile| {
                    profile
                        .hooks
                        .iter()
                        .filter(|(id, _)| path_scope.is_none() || !id.starts_with("git:"))
                        .nth(hook_cursor)
                        .and_then(|(id, _)| profile.hook_details.get(id))
                        .map(|hook| (profile, hook))
                }) {
                    let agents = effective_hook_agents(yaml, profile, hook);
                    details.push(("Scope".into(), hook_scope.clone()));
                    details.push((
                        "Agents".into(),
                        if agents.is_empty() {
                            "No matching configured agent".into()
                        } else {
                            agents.join(", ")
                        },
                    ));
                    if let Some(matcher) = &hook.matcher {
                        details.push(("Matcher".into(), matcher.clone()));
                    }
                    details.push(("Command".into(), hook.command.clone()));
                    if let Some(command) = &hook.command_windows {
                        details.push(("Windows command".into(), command.clone()));
                    }
                    let unsupported: Vec<_> = agents
                        .iter()
                        .filter(|agent| {
                            hook.matcher.is_some()
                                && !crate::profiles::supports_hook_matcher(agent, &hook.event)
                        })
                        .collect();
                    if !unsupported.is_empty() {
                        details.push((
                            "Unsupported matcher".into(),
                            unsupported
                                .iter()
                                .map(|a| a.as_str())
                                .collect::<Vec<_>>()
                                .join(", "),
                        ));
                    }
                } else if let Some(profile) = selected {
                    let hook_count = profile
                        .hooks
                        .iter()
                        .filter(|(id, _)| path_scope.is_none() || !id.starts_with("git:"))
                        .count();
                    if let Some(server) = hook_cursor
                        .checked_sub(hook_count + profile.rules.len())
                        .and_then(|index| profile.mcp_servers.get(index))
                        .filter(|_| path_scope.is_none())
                    {
                        details.extend(server.details());
                    } else if let Some(rule) = hook_cursor
                        .checked_sub(hook_count)
                        .and_then(|index| profile.rules.get(index))
                    {
                        details.push((
                            "Scope".into(),
                            format!("{hook_scope} · registered at project root"),
                        ));
                        details.push(("Command".into(), rule.command.clone()));
                        details.push(("Decision".into(), decision_label(rule.decision).into()));
                        details.push(("Agents".into(), agents_label(rule.agents.as_deref())));
                        details.push((
                            "Justification".into(),
                            rule.justification.clone().unwrap_or_else(|| "None".into()),
                        ));
                    }
                }
                details.push((
                    "Status".into(),
                    match (*active, *locked) {
                        (true, true) => "Enabled (read-only)",
                        (false, true) => "Read-only",
                        (true, false) => "Enabled",
                        (false, false) => "Disabled",
                    }
                    .into(),
                ));
            }
            tui::config_detail_table(frame, rows[2], "HOOK DETAILS", &details);
            return;
        }
        let profile_rows = scoped_profiles(yaml, profiles, path_scope);
        tui::config_profile_table(
            frame,
            rows[0],
            &format!("PROFILES  ·  {}", profile_rows.len()),
            &profile_rows,
            profile_cursor.min(profile_rows.len().saturating_sub(1)),
            focus == 2 && matches!(inspector, InspectorState::View),
            if focus == 2 {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
        let mut details = Vec::new();
        if let Some(profile) = selected {
            details.extend([
                (
                    "ID / Name".into(),
                    format!(
                        "{} / {}",
                        profile.id.split('@').next().unwrap_or_default(),
                        profile.name
                    ),
                ),
                ("Description".into(), profile.description.clone()),
                ("Tags".into(), profile.category.clone()),
                (
                    "Activation".into(),
                    if profile.forced {
                        "Required"
                    } else if profile.declared_forced {
                        "Optional · untrusted Marketplace"
                    } else {
                        "Optional"
                    }
                    .into(),
                ),
            ]);
        }
        tui::config_detail_table(frame, rows[2], "PROFILE DETAILS", &details);
    } else {
        let skills = path_skill_entries(yaml, path_scope);
        let skill_rows = skill_grid_rows(yaml, &skills);
        tui::config_scrolling_grid_table(
            frame,
            rows[0],
            "SKILLS",
            ["SCOPE", "NAME", "TYPE", "SOURCE"],
            &skill_rows,
            skill_cursor.min(skill_rows.len().saturating_sub(1)),
            focus == 2 && matches!(inspector, InspectorState::View),
            if focus == 2 {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
        if let InspectorState::Input(form) = inspector {
            if matches!(form.target, FormTarget::PathSkill(_, _, _)) {
                render_input_form(frame, rows[2], "EDIT SKILL", form);
                return;
            }
        }
        if let InspectorState::Choice(choice) = inspector {
            if matches!(
                choice.target,
                ChoiceTarget::SkillType(_, _)
                    | ChoiceTarget::SkillMarketplace(_, _)
                    | ChoiceTarget::MarketplaceSkill(_, _)
            ) {
                let title = match choice.target {
                    ChoiceTarget::SkillMarketplace(_, _) => "MARKETPLACE",
                    ChoiceTarget::MarketplaceSkill(_, _) => "MARKETPLACE SKILL",
                    _ => "SKILL TYPE",
                };
                tui::config_list(
                    frame,
                    rows[2],
                    title,
                    &choice.options,
                    choice.selected,
                    true,
                    tui::TEAL,
                );
                return;
            }
        }
        let detail = skills
            .get(skill_cursor)
            .map(|skill| skill_detail_rows(yaml, skill))
            .unwrap_or_default();
        let selected_skill = skills.get(skill_cursor);
        let detail_lines = if detail.is_empty() {
            aligned_rows(&[
                ("Type", "-"),
                ("Source", "-"),
                ("Ref", "-"),
                ("Sparse", "-"),
                ("Name", "-"),
            ])
        } else {
            detail
        };
        tui::config_skill_details(
            frame,
            rows[2],
            selected_skill.map_or("SKILL DETAILS", |skill| {
                if skill.inherited {
                    "GLOBAL SKILL · READ ONLY"
                } else if is_marketplace_skill(yaml, skill) {
                    "MARKETPLACE SKILL · READ ONLY"
                } else {
                    "SKILL DETAILS"
                }
            }),
            &detail_lines,
            skill_detail_cursor.min(detail_lines.len().saturating_sub(1)),
            focus == 3 && selected_skill.is_some_and(|skill| !skill.inherited),
            skill_description,
        );
    }
}

fn marketplace_source_label(source: &str) -> String {
    if source.contains("://") || source.starts_with("git@") {
        crate::git_url::redact(source)
    } else {
        source.rsplit('/').next().unwrap_or(source).to_owned()
    }
}

fn marketplace_rows(yaml: &Value, infos: &[MarketplaceInfo]) -> Vec<String> {
    get(yaml, "marketplaces")
        .and_then(Value::as_sequence)
        .map(|entries| {
            entries
                .iter()
                .enumerate()
                .map(|(index, entry)| {
                    let (_kind, source, reference) = marketplace_parts(entry);
                    let name = infos
                        .get(index)
                        .and_then(|item| item.name.as_deref())
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| marketplace_source_label(&source));
                    format!(
                        "{name}  ·  {}",
                        crate::git_url::redact(reference.as_deref().unwrap_or(&source))
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn render_marketplace(
    frame: &mut ratatui::Frame<'_>,
    left: Rect,
    right: Rect,
    yaml: &Value,
    infos: &[MarketplaceInfo],
    selected: usize,
    market_focus: usize,
    profile_cursor: usize,
    artefact_cursor: usize,
) {
    let rows = marketplace_rows(yaml, infos);
    let mut list_rows = rows;
    list_rows.push("＋  Add marketplace".into());
    tui::config_list(
        frame,
        left,
        "MARKETPLACES",
        &list_rows,
        selected,
        market_focus == 0,
        if market_focus == 0 {
            tui::TEAL
        } else {
            crate::ui::theme::INSPECTOR_ACCENT
        },
    );

    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(34),
            Constraint::Length(4),
            Constraint::Min(6),
        ])
        .split(right);
    let Some(entry) = get(yaml, "marketplaces")
        .and_then(Value::as_sequence)
        .and_then(|entries| entries.get(selected))
    else {
        tui::config_text(
            frame,
            areas[0],
            "MARKETPLACE DETAILS",
            &["Select a marketplace to inspect its source and indexed contents.".into()],
            crate::ui::theme::INSPECTOR_ACCENT,
        );
        let panes = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(50),
                Constraint::Length(2),
                Constraint::Min(1),
            ])
            .split(areas[2]);
        tui::config_text(
            frame,
            panes[0],
            "PROFILES",
            &["No marketplace selected".into()],
            crate::ui::theme::INSPECTOR_ACCENT,
        );
        tui::config_text(
            frame,
            panes[2],
            "ARTEFACTS",
            &["No marketplace selected".into()],
            crate::ui::theme::INSPECTOR_ACCENT,
        );
        return;
    };

    let (kind, source, reference) = marketplace_parts(entry);
    let info = infos.get(selected);
    let name = info
        .and_then(|item| item.name.as_deref())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| marketplace_source_label(&source));
    let agentenv_enabled = get(entry, "agentenv")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let plugins_enabled = get(entry, "plugins")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let trusted = get(entry, "trusted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let sparse = get(entry, "sparse")
        .and_then(Value::as_str)
        .unwrap_or("None");
    tui::config_text(
        frame,
        areas[0],
        &name.to_uppercase(),
        &[
            format!("Source       {}", crate::git_url::redact(&source)),
            format!(
                "Type         {}",
                match kind.as_str() {
                    "github" => "GitHub",
                    "remote" => "Remote",
                    _ => "Local",
                }
            ),
            format!("Ref          {}", reference.as_deref().unwrap_or("-")),
            format!("Sparse       {sparse}"),
            format!(
                "Index        {}",
                info.map_or("Not loaded", |item| item.status.as_str())
            ),
        ],
        crate::ui::theme::INSPECTOR_ACCENT,
    );

    let controls = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(38),
            Constraint::Percentage(32),
            Constraint::Min(1),
        ])
        .split(areas[1]);
    tui::status_control(
        frame,
        controls[0],
        "AGENTENV PROFILES  ·  G",
        agentenv_enabled,
    );
    tui::status_control(frame, controls[1], "TRUSTED  ·  T", trusted);
    tui::status_control(frame, controls[2], "NATIVE PLUGINS  ·  P", plugins_enabled);

    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(54),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(areas[2]);
    let profiles = info
        .into_iter()
        .flat_map(|item| item.profiles.iter())
        .map(|(_, profile, category, _)| format!("{profile}  ·  {category}"))
        .collect::<Vec<_>>();
    let mut artefact_rows = info
        .into_iter()
        .flat_map(|item| item.plugins.iter())
        .map(|(id, plugin)| format!("{plugin}  ·  {id}"))
        .collect::<Vec<_>>();
    artefact_rows.extend(
        info.into_iter()
            .flat_map(|item| item.skills.iter())
            .map(|skill| format!("Skill  ·  {skill}")),
    );
    if profiles.is_empty() {
        tui::config_text(
            frame,
            panes[0],
            "PROFILES  0",
            &["No profiles indexed".into()],
            crate::ui::theme::INSPECTOR_ACCENT,
        );
    } else {
        tui::config_list(
            frame,
            panes[0],
            &format!("PROFILES  {}", profiles.len()),
            &profiles,
            profile_cursor,
            market_focus == 1,
            if market_focus == 1 {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
    }
    if artefact_rows.is_empty() {
        tui::config_text(
            frame,
            panes[2],
            "ARTEFACTS  0",
            &["No plugins or skills indexed".into()],
            crate::ui::theme::INSPECTOR_ACCENT,
        );
    } else {
        tui::config_list(
            frame,
            panes[2],
            &format!("ARTEFACTS  {}", artefact_rows.len()),
            &artefact_rows,
            artefact_cursor,
            market_focus == 2,
            if market_focus == 2 {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
    }
}

fn marketplace_config_rows(yaml: &Value) -> Vec<String> {
    get(yaml, "marketplaces")
        .and_then(Value::as_sequence)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let (_kind, source, _) = marketplace_parts(entry);
                    source.clone()
                })
                .collect()
        })
        .unwrap_or_default()
}

fn marketplace_properties(entry: &Value) -> Vec<String> {
    let (kind, source, reference) = marketplace_parts(entry);
    let sparse = get(entry, "sparse")
        .filter(|value| !value.is_null())
        .map(string)
        .unwrap_or_else(|| "-".into());
    let agentenv = get(entry, "agentenv")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let plugins = get(entry, "plugins")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    aligned_rows(&[
        ("Type", kind.as_str()),
        ("Source", source.as_str()),
        ("Ref", reference.as_deref().unwrap_or("-")),
        ("Sparse", sparse.as_str()),
        (
            "Native plugins",
            if plugins { "Enabled" } else { "Disabled" },
        ),
        (
            "AgentEnv profiles",
            if agentenv { "Enabled" } else { "Disabled" },
        ),
        (
            "Trusted",
            if get(entry, "trusted").and_then(Value::as_bool) == Some(true) {
                "Yes"
            } else {
                "No"
            },
        ),
    ])
}

fn marketplace_artifact_rows(
    info: Option<&MarketplaceInfo>,
    marketplace: &str,
) -> Vec<(String, String, String)> {
    let Some(info) = info else { return Vec::new() };
    let marketplace_id = info
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(marketplace);
    let mut rows = info
        .plugins
        .iter()
        .map(|(id, _name)| ("Plugin".to_owned(), marketplace_id.to_owned(), id.clone()))
        .collect::<Vec<_>>();
    rows.extend(
        info.skills
            .iter()
            .map(|name| ("Skill".to_owned(), marketplace_id.to_owned(), name.clone())),
    );
    rows
}

#[allow(clippy::too_many_arguments)]
fn render_marketplace_config(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    yaml: &Value,
    root: &Path,
    infos: &[MarketplaceInfo],
    selected: usize,
    focus: usize,
    property_cursor: usize,
    profile_cursor: usize,
    artifact_cursor: usize,
    inspector: &InspectorState,
) {
    if let InspectorState::Browser(browser) = inspector {
        if matches!(browser.target, BrowserTarget::MarketplaceSource(_)) {
            let rows = browser_display_rows(browser);
            let path_label = browser_location(browser, root);
            let [left, right] = tui::config_navigation_columns(area);
            tui::config_list(
                frame,
                left,
                "MARKETPLACES",
                &marketplace_config_rows(yaml),
                selected,
                false,
                crate::ui::theme::INSPECTOR_ACCENT,
            );
            tui::config_browser(
                frame,
                right,
                &path_label,
                &rows,
                browser.selected.min(rows.len().saturating_sub(1)),
                true,
                tui::TEAL,
            );
            return;
        }
    }
    let [left, right] = tui::config_navigation_columns(area);
    let list_rows = marketplace_config_rows(yaml);
    tui::config_list(
        frame,
        left,
        "MARKETPLACES",
        &list_rows,
        selected.min(list_rows.len().saturating_sub(1)),
        focus == 0 && matches!(inspector, InspectorState::View),
        if focus == 0 {
            tui::TEAL
        } else {
            crate::ui::theme::INSPECTOR_ACCENT
        },
    );

    let selected_entry = get(yaml, "marketplaces")
        .and_then(Value::as_sequence)
        .and_then(|entries| entries.get(selected));
    let properties = selected_entry
        .map(marketplace_properties)
        .unwrap_or_default();
    let profile_count = infos.get(selected).map_or(0, |info| info.profiles.len());
    let artifact_count = infos
        .get(selected)
        .map_or(0, |info| info.plugins.len() + info.skills.len());
    let mut property_rows = properties.clone();
    if selected_entry.is_none() {
        property_rows = aligned_rows(&[
            ("Type", ""),
            ("Source", ""),
            ("Ref", ""),
            ("Sparse", ""),
            ("Native plugins", ""),
            ("AgentEnv profiles", ""),
            ("Trusted", ""),
        ]);
    }
    property_rows.push(if selected_entry.is_some() {
        format!("Browse Profiles   {profile_count}")
    } else {
        "Browse Profiles".into()
    });
    property_rows.push(if selected_entry.is_some() {
        format!("Browse Artefacts  {artifact_count}")
    } else {
        "Browse Artefacts".into()
    });
    let right_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(14),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(right);
    let title = selected_entry
        .map(|entry| {
            let (_, source, _) = marketplace_parts(entry);
            let name = infos
                .get(selected)
                .and_then(|info| info.name.as_deref())
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| marketplace_source_label(&source));
            format!(
                "{name}  ·  {}",
                infos
                    .get(selected)
                    .map_or("Not indexed", |info| info.status.as_str())
            )
        })
        .unwrap_or_else(|| "Marketplace  ·  Unconfigured".into());
    tui::config_list(
        frame,
        right_rows[0],
        &title,
        &property_rows,
        if selected_entry.is_some() {
            match property_cursor {
                8 => 7,
                9 => 8,
                index => index,
            }
            .min(property_rows.len().saturating_sub(1))
        } else {
            usize::MAX
        },
        selected_entry.is_some() && focus == 1 && matches!(inspector, InspectorState::View),
        if focus == 1 {
            tui::TEAL
        } else {
            crate::ui::theme::INSPECTOR_ACCENT
        },
    );

    let lower = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(50),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(right_rows[2]);
    let editing_marketplace = matches!(
        inspector,
        InspectorState::Input(InputForm {
            target: FormTarget::Marketplace(_, _),
            ..
        }) | InspectorState::Choice(ChoiceState {
            target: ChoiceTarget::MarketplaceType(_),
            ..
        }) | InspectorState::MarketplaceToggle(_)
    );
    if editing_marketplace {
        match inspector {
            InspectorState::Input(form) => {
                render_input_form(
                    frame,
                    right_rows[2],
                    &format!("EDIT {}", form.labels[0]),
                    form,
                );
            }
            InspectorState::Choice(choice) => tui::config_list(
                frame,
                right_rows[2],
                if matches!(&choice.target, ChoiceTarget::MarketplaceType(_)) {
                    "MARKETPLACE TYPE"
                } else {
                    "REPOSITORY TYPE"
                },
                &choice.options,
                choice.selected,
                true,
                tui::TEAL,
            ),
            InspectorState::MarketplaceToggle(toggle) => tui::config_list(
                frame,
                right_rows[2],
                &toggle.label,
                &[format!("{}  Enabled", checkbox(toggle.enabled))],
                0,
                true,
                tui::TEAL,
            ),
            _ => {}
        }
        return;
    }

    let selected_info = infos.get(selected);
    let trusted = selected_entry.is_some_and(|entry| {
        get(entry, "agentenv").and_then(Value::as_bool) == Some(true)
            && get(entry, "trusted").and_then(Value::as_bool) == Some(true)
    });
    let profiles = selected_info
        .into_iter()
        .flat_map(|info| info.profiles.iter())
        .map(|(_, name, category, forced)| {
            (
                if *forced && trusted {
                    "Req".to_owned()
                } else {
                    "Opt".to_owned()
                },
                name.clone(),
                category.clone(),
            )
        })
        .collect::<Vec<_>>();
    let marketplace_source = selected_entry
        .map(|marketplace| marketplace_parts(marketplace).1)
        .unwrap_or_default();
    let artifacts = marketplace_artifact_rows(selected_info, &marketplace_source);
    tui::config_table(
        frame,
        lower[0],
        &format!("PROFILES  ·  {}", profiles.len()),
        ["ACT", "PROFILE", "TAGS"],
        &profiles,
        profile_cursor.min(profiles.len().saturating_sub(1)),
        focus == 2,
        if focus == 2 {
            tui::TEAL
        } else {
            crate::ui::theme::INSPECTOR_ACCENT
        },
    );
    tui::config_table(
        frame,
        lower[2],
        &format!("ARTEFACTS  ·  {}", artifacts.len()),
        ["TYPE", "MARKETPLACE / SOURCE", "ARTEFACT ID / NAME"],
        &artifacts,
        artifact_cursor.min(artifacts.len().saturating_sub(1)),
        focus == 3,
        if focus == 3 {
            tui::TEAL
        } else {
            crate::ui::theme::INSPECTOR_ACCENT
        },
    );
}

fn edit_skill_entry(
    tui: &mut Tui,
    yaml: &mut Value,
    selected: usize,
    root: &Path,
    target: Option<&Path>,
) -> Result<()> {
    let locations = skill_locations(yaml);
    let (old_scope, mut entry) = if let Some((scope, index, _)) = locations.get(selected) {
        let entry = skill_list_mut(yaml, *scope)
            .and_then(|v| v.get(*index))
            .cloned()
            .unwrap_or_else(|| template("skills"));
        (*scope, entry)
    } else {
        (None, template("skills"))
    };
    edit_node(tui, &mut entry, "skills", root, target, 0)?;
    let levels = path_choices(yaml);
    let old_level = old_scope.map_or(0, |i| i + 1);
    let choice = tui.select_field(
        "CONFIG",
        &["Level".into()],
        0,
        &levels,
        old_level,
        false,
        &[old_level],
    )?;
    let level = choice.and_then(|v| v.first().copied()).unwrap_or(old_level);
    if let Some((scope, index, _)) = locations.get(selected) {
        if let Some(list) = skill_list_mut(yaml, *scope) {
            list.remove(*index);
        }
    }
    if let Some(list) = skill_list_mut(yaml, if level == 0 { None } else { Some(level - 1) }) {
        list.push(entry);
    }
    Ok(())
}

fn section_details(
    yaml: &Value,
    selected: usize,
    target: Option<&Path>,
    infos: &[MarketplaceInfo],
) -> Vec<String> {
    let project = get(yaml, "project");
    match selected {
        0 => aligned_rows(
            &["id", "name", "version"]
                .map(|field| (field, get(yaml, field).map(string).unwrap_or_default())),
        ),
        1 => ["codex", "claude-code"]
            .iter()
            .map(|agent| {
                let enabled = get(yaml, "agents")
                    .and_then(Value::as_sequence)
                    .is_some_and(|v| v.iter().any(|e| e.as_str() == Some(agent)));
                format!("{}  {}", checkbox(enabled), agent)
            })
            .collect(),
        2 => project
            .and_then(|p| get(p, "environmentVariables"))
            .map(summary)
            .unwrap_or_default(),
        3 => {
            let documentation = project.and_then(|p| get(p, "documentation"));
            let spec = project.and_then(|p| get(p, "specification"));
            let entry = |name: &str, field: &str| {
                documentation
                    .and_then(|d| get(d, name))
                    .and_then(|d| get(d, field))
                    .map(string)
                    .unwrap_or_default()
            };
            aligned_rows(&[
                ("Arc42 · enabled", entry("arc42", "enabled")),
                ("Arc42 · path", entry("arc42", "path")),
                ("ADR · enabled", entry("adr", "enabled")),
                ("ADR · path", entry("adr", "path")),
                (
                    "Project · enabled",
                    if entry("project", "enabled").is_empty() {
                        "true".into()
                    } else {
                        entry("project", "enabled")
                    },
                ),
                (
                    "Project · path",
                    if entry("project", "path").is_empty() {
                        "docs/project".into()
                    } else {
                        entry("project", "path")
                    },
                ),
                (
                    "Spec-driven",
                    spec.and_then(|s| get(s, "enabled"))
                        .map(string)
                        .unwrap_or_default(),
                ),
                (
                    "Framework",
                    spec.and_then(|s| get(s, "type"))
                        .map(string)
                        .unwrap_or_default(),
                ),
            ])
        }
        4 => get(yaml, "marketplaces")
            .and_then(Value::as_sequence)
            .map(|entries| {
                entries
                    .iter()
                    .enumerate()
                    .map(|(i, entry)| {
                        let info = infos.get(i);
                        let source = get(entry, "source").map(string).unwrap_or_default();
                        let name = info.and_then(|v| v.name.as_deref()).unwrap_or(&source);
                        let status = info.map(|v| v.status.as_str()).unwrap_or("Not fetched");
                        format!("{name}  ·  {status}")
                    })
                    .collect()
            })
            .unwrap_or_default(),
        5 => project
            .and_then(|p| get(p, "plugins"))
            .map(summary)
            .unwrap_or_default(),
        6 => {
            let mut rows = project
                .and_then(|p| get(p, "repository"))
                .and_then(Value::as_mapping)
                .map(|map| {
                    map.iter()
                        .map(|(k, v)| (string(k), string(v)))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            rows.push((
                "Target directory".into(),
                target
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "Not selected".into()),
            ));
            aligned_rows(&rows)
        }
        7 => project
            .and_then(|p| get(p, "paths"))
            .map(summary)
            .unwrap_or_default(),
        8 => {
            let levels = path_choices(yaml);
            let rows = profile_options(infos, yaml)
                .into_iter()
                .map(|profile| {
                    let scopes = profile_scopes(yaml, &profile.id);
                    let level = if profile.forced {
                        "Global".into()
                    } else if scopes.is_empty() {
                        "Off".into()
                    } else {
                        scopes
                            .iter()
                            .filter_map(|i| levels.get(*i))
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    format!(
                        "{}  ·  {}  ·  {level}  @  {}",
                        profile.category, profile.name, profile.market
                    )
                })
                .collect::<Vec<_>>();
            if rows.is_empty() {
                vec!["No indexed profiles".into()]
            } else {
                rows
            }
        }
        _ => skill_locations(yaml)
            .into_iter()
            .map(|(_, _, label)| label)
            .collect(),
    }
}

const PROJECT_SETTING_SECTIONS: [&str; 5] = [
    "Information",
    "Agents",
    "Environment variables",
    "Specification",
    "Repository",
];

fn project_setting_sections(yaml: &Value) -> &'static [usize] {
    if single_repository(yaml) {
        &[0, 3, 2]
    } else {
        &[0, 4, 3, 2]
    }
}

#[derive(Clone)]
enum FormTarget {
    Information(String),
    Repository(String),
    Environment(usize),
    Marketplace(usize, String),
    PathSkill(Option<usize>, usize, String),
}

#[derive(Clone, Copy)]
enum ChoiceTarget {
    RepositoryType,
    SpecificationFramework,
    ProjectLayout,
    SpecificationLocation,
    MarketplaceType(usize),
    SkillType(Option<usize>, usize),
    SkillMarketplace(Option<usize>, usize),
    MarketplaceSkill(Option<usize>, usize),
}

fn specification_framework(yaml: &Value) -> &str {
    let spec = get(yaml, "project").and_then(|project| get(project, "specification"));
    if spec
        .and_then(|spec| get(spec, "enabled"))
        .and_then(Value::as_bool)
        == Some(false)
    {
        "None"
    } else if spec
        .and_then(|spec| get(spec, "type"))
        .and_then(Value::as_str)
        == Some("speckit")
    {
        "spec-kit"
    } else {
        "openspec"
    }
}

fn set_specification_framework(yaml: &mut Value, framework: &str) {
    let Some(spec) = get_mut(yaml, "project")
        .and_then(|project| get_mut(project, "specification"))
        .and_then(Value::as_mapping_mut)
    else {
        return;
    };
    spec.insert(key("enabled"), Value::Bool(framework != "None"));
    if framework != "None" {
        let kit = framework == "spec-kit";
        spec.insert(key("type"), key(if kit { "speckit" } else { "openspec" }));
        // Spec Kit also needs its tool metadata in .specify alongside specs/.
        spec.insert(key("path"), key(if kit { ".specify" } else { "openspec" }));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpecificationEntry {
    Location,
    Document(&'static str),
    Framework,
}

fn specification_entry(row: usize, single: bool) -> Option<SpecificationEntry> {
    if !single && row == 0 {
        return Some(SpecificationEntry::Location);
    }
    match row.checked_sub(usize::from(!single))? {
        0 => Some(SpecificationEntry::Document("arc42")),
        1 => Some(SpecificationEntry::Document("adr")),
        2 => Some(SpecificationEntry::Document("project")),
        3 => Some(SpecificationEntry::Framework),
        _ => None,
    }
}

fn specification_table_rows(yaml: &Value) -> Vec<[String; 2]> {
    let docs = get(yaml, "project").and_then(|project| get(project, "documentation"));
    let mut rows = [
        ("arc42", "Arc42", "docs/arc42"),
        ("adr", "ADR", "docs/adr"),
        ("project", "Project", "docs/project"),
    ]
    .into_iter()
    .map(|(field, label, default_path)| {
        let doc = docs.and_then(|docs| get(docs, field));
        let enabled = doc
            .and_then(|doc| get(doc, "enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let path = doc
            .and_then(|doc| get(doc, "path"))
            .and_then(Value::as_str)
            .unwrap_or(default_path);
        [
            format!("[{}] {label}", if enabled { "✓" } else { " " }),
            path.into(),
        ]
    })
    .collect::<Vec<_>>();
    let framework = specification_framework(yaml);
    let path = match framework {
        "None" => "—",
        "spec-kit" => "specs",
        _ => "openspec",
    };
    rows.push([
        format!(
            "[{}] Spec-Driven · {framework}",
            if framework == "None" { " " } else { "✓" }
        ),
        path.into(),
    ]);
    rows
}

fn environment_table_rows(yaml: &Value) -> Vec<[String; 2]> {
    get(yaml, "project")
        .and_then(|project| get(project, "environmentVariables"))
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .map(|entry| {
            [
                get(entry, "key").map(string).unwrap_or_default(),
                get(entry, "value").map(string).unwrap_or_default(),
            ]
        })
        .collect()
}

struct MarketplaceToggleState {
    marketplace: usize,
    field: String,
    label: String,
    enabled: bool,
}

impl MarketplaceToggleState {
    fn apply(&self, yaml: &mut Value) {
        if let Some(map) = get_mut(yaml, "marketplaces")
            .and_then(Value::as_sequence_mut)
            .and_then(|entries| entries.get_mut(self.marketplace))
            .and_then(Value::as_mapping_mut)
        {
            map.insert(key(&self.field), Value::Bool(self.enabled));
        }
    }
}

#[derive(Clone)]
struct ProfileOption {
    id: String,
    name: String,
    category: String,
    description: String,
    market: String,
    source: String,
    forced: bool,
    declared_forced: bool,
    trusted: bool,
    hooks: Vec<(String, String)>,
    hook_details: BTreeMap<String, crate::profiles::AiHook>,
    agents: Vec<String>,
    rules: Vec<CommandRule>,
    mcp_servers: Vec<crate::mcp::Server>,
}

#[derive(Clone)]
struct PathSkillEntry {
    scope: Option<usize>,
    index: usize,
    name: String,
    inherited: bool,
}

#[derive(Clone)]
enum BrowserTarget {
    Specification(String),
    RepositorySource,
    MarketplaceSource(usize),
    TargetDirectory,
    ProjectPath(usize),
}

struct InputForm {
    target: FormTarget,
    labels: Vec<String>,
    values: Vec<String>,
    selected: usize,
    typing: bool,
    buffer: TextBuffer,
}

fn render_input_form(frame: &mut ratatui::Frame<'_>, area: Rect, title: &str, form: &InputForm) {
    let fields = form
        .labels
        .iter()
        .cloned()
        .zip(form.values.iter().cloned())
        .collect::<Vec<_>>();
    render_fields(
        frame,
        area,
        title,
        &fields,
        form.selected,
        true,
        form.typing.then_some(&form.buffer),
    );
}

impl InputForm {
    fn scalar(target: FormTarget, label: &str, value: String) -> Self {
        Self {
            target,
            labels: vec![label.into()],
            values: vec![value.clone()],
            selected: 0,
            typing: true,
            buffer: TextBuffer::new(&value),
        }
    }

    fn environment(index: usize, key_value: String, value: String) -> Self {
        Self {
            target: FormTarget::Environment(index),
            labels: vec!["Key".into(), "Value".into()],
            values: vec![key_value, value],
            selected: 0,
            typing: false,
            buffer: TextBuffer::default(),
        }
    }

    fn begin_typing(&mut self) {
        self.buffer = TextBuffer::new(&self.values[self.selected]);
        self.typing = true;
    }

    fn accept_buffer(&mut self) {
        self.values[self.selected] = self.buffer.value();
        self.typing = false;
    }
}

struct ChoiceState {
    target: ChoiceTarget,
    options: Vec<String>,
    selected: usize,
}

struct BrowserState {
    target: BrowserTarget,
    current: PathBuf,
    root_limit: Option<PathBuf>,
    selected: usize,
    creating_directory: bool,
    directory_name: TextBuffer,
}

enum InspectorState {
    View,
    Input(InputForm),
    Choice(ChoiceState),
    MarketplaceToggle(MarketplaceToggleState),
    Browser(BrowserState),
}

fn setting_section_rows(yaml: &Value, section: usize, _target: Option<&Path>) -> Vec<String> {
    let project = get(yaml, "project");
    match section {
        0 => {
            let mut rows = vec![
                "ID".into(),
                "Name".into(),
                "Version".into(),
                "Project Layout".into(),
            ];
            if single_repository(yaml) {
                rows.push("Target Directory".into());
            }
            rows
        }
        1 => Vec::new(),
        2 => {
            let mut rows = project
                .and_then(|value| get(value, "environmentVariables"))
                .and_then(Value::as_sequence)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| {
                            get(entry, "key")
                                .and_then(Value::as_str)
                                .unwrap_or("(unnamed variable)")
                                .to_owned()
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            rows.push("＋ Add variable".into());
            rows
        }
        3 => {
            let docs = project.and_then(|value| get(value, "documentation"));
            let enabled = |group: &str| {
                docs.and_then(|value| get(value, group))
                    .and_then(|value| get(value, "enabled"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true)
            };
            let framework = specification_framework(yaml);
            let spec_enabled = project
                .and_then(|value| get(value, "specification"))
                .and_then(|value| get(value, "enabled"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let mut rows = vec![
                format!("{}  Arc42", checkbox(enabled("arc42"))),
                format!("{}  ADR", checkbox(enabled("adr"))),
                format!("{}  Project", checkbox(enabled("project"))),
                format!("{}  Spec-Driven · {}", checkbox(spec_enabled), framework),
            ];
            if !single_repository(yaml) {
                rows.insert(0, "Specification Location".into());
            }
            rows
        }
        _ if repository_is_local(yaml) => {
            vec![
                "Type".into(),
                "Source".into(),
                "Target Directory (from Source)".into(),
            ]
        }
        _ => {
            vec![
                "Type".into(),
                "Source".into(),
                "Ref".into(),
                "Target Directory".into(),
            ]
        }
    }
}

fn setting_value_preview(
    yaml: &Value,
    section: usize,
    row: usize,
    target: Option<&Path>,
) -> (String, Vec<String>) {
    let project = get(yaml, "project");
    match section {
        0 => {
            let (title, value) = match row {
                3 => (
                    "Project Layout",
                    if single_repository(yaml) {
                        "Single Repository".into()
                    } else {
                        "Dual Repository".into()
                    },
                ),
                4 => (
                    "Target Directory",
                    resolved_target_location(target)
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                ),
                row => {
                    let field = ["id", "name", "version"][row.min(2)];
                    (field, get(yaml, field).map(string).unwrap_or_default())
                }
            };
            (title.into(), vec![value])
        }
        1 => (String::new(), Vec::new()),
        2 => {
            let entries = project
                .and_then(|value| get(value, "environmentVariables"))
                .and_then(Value::as_sequence);
            if let Some(entry) = entries.and_then(|entries| entries.get(row)) {
                (
                    "ENVIRONMENT VARIABLE".into(),
                    aligned_rows(&[
                        ("Key", get(entry, "key").map(string).unwrap_or_default()),
                        ("Value", get(entry, "value").map(string).unwrap_or_default()),
                    ]),
                )
            } else {
                (String::new(), Vec::new())
            }
        }
        3 => match specification_entry(row, single_repository(yaml)) {
            Some(SpecificationEntry::Location) => (
                "Specification Location".into(),
                vec![if specification_in_code(yaml) {
                    "Code"
                } else {
                    "Config"
                }
                .into()],
            ),
            Some(SpecificationEntry::Document(group)) => {
                let document = project
                    .and_then(|value| get(value, "documentation"))
                    .and_then(|value| get(value, group));
                let title = match group {
                    "arc42" => "Arc42",
                    "adr" => "ADR",
                    _ => "Project",
                };
                (
                    title.into(),
                    aligned_rows(&[
                        (
                            "Enabled",
                            document
                                .and_then(|value| get(value, "enabled"))
                                .map(string)
                                .unwrap_or_default(),
                        ),
                        (
                            "Path",
                            document
                                .and_then(|value| get(value, "path"))
                                .map(string)
                                .unwrap_or_default(),
                        ),
                    ]),
                )
            }
            Some(SpecificationEntry::Framework) => {
                let spec = project.and_then(|value| get(value, "specification"));
                (
                    "Spec-Driven".into(),
                    aligned_rows(&[
                        (
                            "Enabled",
                            spec.and_then(|value| get(value, "enabled"))
                                .map(string)
                                .unwrap_or_default(),
                        ),
                        (
                            "Framework",
                            spec.and_then(|value| get(value, "type"))
                                .map(string)
                                .unwrap_or_default(),
                        ),
                    ]),
                )
            }
            None => (String::new(), Vec::new()),
        },
        _ => {
            let repository = project.and_then(|value| get(value, "repository"));
            let (title, value) = match row.min(3) {
                0 => (
                    "Repository type",
                    repository
                        .and_then(|value| get(value, "type"))
                        .map(string)
                        .unwrap_or_default(),
                ),
                1 => (
                    "Repository source",
                    repository
                        .and_then(|value| get(value, "source"))
                        .map(string)
                        .unwrap_or_default(),
                ),
                2 if repository_is_local(yaml) => (
                    "Target directory (from source)",
                    resolved_target_location(target)
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                ),
                2 => (
                    "Repository ref",
                    repository
                        .and_then(|value| get(value, "ref"))
                        .filter(|value| !value.is_null())
                        .map(string)
                        .unwrap_or_default(),
                ),
                _ => (
                    "Target directory",
                    resolved_target_location(target)
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                ),
            };
            (
                title.into(),
                vec![if value.is_empty() { "-".into() } else { value }],
            )
        }
    }
}

fn project_scalar_fields(
    yaml: &Value,
    section: usize,
    target: Option<&Path>,
) -> Vec<(String, String)> {
    let rows = setting_section_rows(yaml, section, target);
    let mut pairs = rows
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let (_, values) = setting_value_preview(yaml, section, index, target);
            let label = if section == 4 && label.starts_with("Target Directory") {
                "Target Directory"
            } else {
                label.as_str()
            };
            (
                label.to_owned(),
                values.first().cloned().unwrap_or_else(|| "-".into()),
            )
        })
        .collect::<Vec<_>>();
    let index = if section == 0 {
        3
    } else {
        pairs.len().saturating_sub(1)
    };
    pairs.insert(index, (String::new(), String::new()));
    pairs
}

#[cfg(test)]
fn project_settings_form_rows(yaml: &Value, section: usize, target: Option<&Path>) -> Vec<String> {
    let rows = setting_section_rows(yaml, section, target);
    match section {
        0 | 4 => {
            let fields = project_scalar_fields(yaml, section, target);
            let mut lines = aligned_rows(&fields);
            for (line, (label, _)) in lines.iter_mut().zip(fields) {
                if label.is_empty() {
                    line.clear();
                }
            }
            lines
        }
        1 => rows,
        2 => {
            let entries = get(yaml, "project")
                .and_then(|project| get(project, "environmentVariables"))
                .and_then(Value::as_sequence);
            let pairs = rows
                .iter()
                .enumerate()
                .filter_map(|(index, label)| {
                    entries.and_then(|entries| entries.get(index)).map(|entry| {
                        (
                            label.as_str(),
                            get(entry, "value").map(string).unwrap_or_default(),
                        )
                    })
                })
                .collect::<Vec<_>>();
            let mut result = aligned_rows(&pairs);
            result.extend(rows.iter().skip(pairs.len()).cloned());
            result
        }
        3 => {
            let project = get(yaml, "project");
            let pairs = rows
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    let offset = usize::from(!single_repository(yaml));
                    let value = match index.checked_sub(offset) {
                        None => {
                            if specification_in_code(yaml) {
                                "Code".into()
                            } else {
                                "Config".into()
                            }
                        }
                        Some(i @ 0..=2) => project
                            .and_then(|p| get(p, "documentation"))
                            .and_then(|docs| {
                                get(
                                    docs,
                                    if i == 0 {
                                        "arc42"
                                    } else if i == 1 {
                                        "adr"
                                    } else {
                                        "project"
                                    },
                                )
                            })
                            .and_then(|doc| get(doc, "path"))
                            .map(string)
                            .unwrap_or_else(|| {
                                if i == 2 {
                                    "docs/project".into()
                                } else {
                                    String::new()
                                }
                            }),
                        Some(_) => specification_framework(yaml).into(),
                    };
                    let label = label.split(" · ").next().unwrap_or(label);
                    (label, value)
                })
                .collect::<Vec<_>>();
            aligned_rows(&pairs)
        }
        _ => rows,
    }
}

fn setting_display_row(section: usize, row: usize, row_count: usize) -> usize {
    let padding_before = match section {
        0 => Some(3),
        4 => Some(row_count.saturating_sub(1)),
        _ => None,
    };
    row + usize::from(padding_before.is_some_and(|before| row >= before))
}

fn environment_entries_mut(yaml: &mut Value) -> Option<&mut Vec<Value>> {
    get_mut(yaml, "project")
        .and_then(|project| get_mut(project, "environmentVariables"))
        .and_then(Value::as_sequence_mut)
}

fn toggle_specification_entry(yaml: &mut Value, entry: SpecificationEntry) {
    let source = match entry {
        SpecificationEntry::Document(group) => get_mut(yaml, "project")
            .and_then(|project| get_mut(project, "documentation"))
            .and_then(|documentation| get_mut(documentation, group)),
        SpecificationEntry::Framework => {
            get_mut(yaml, "project").and_then(|project| get_mut(project, "specification"))
        }
        SpecificationEntry::Location => None,
    };
    if let Some(map) = source.and_then(Value::as_mapping_mut) {
        let enabled = map
            .get(key("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        map.insert(key("enabled"), Value::Bool(!enabled));
    }
}

fn apply_form(yaml: &mut Value, form: &InputForm) {
    match &form.target {
        FormTarget::Information(field) => {
            if let Some(root) = yaml.as_mapping_mut() {
                root.insert(key(field), key(&form.values[0]));
            }
        }
        FormTarget::Repository(field) => {
            if let Some(repository) =
                get_mut(yaml, "project").and_then(|project| get_mut(project, "repository"))
            {
                if let Some(map) = repository.as_mapping_mut() {
                    if field == "ref" && form.values[0].is_empty() {
                        map.remove(key(field));
                    } else {
                        map.insert(key(field), key(&form.values[0]));
                    }
                }
            }
        }
        FormTarget::Environment(index) => {
            let Some(entries) = environment_entries_mut(yaml) else {
                return;
            };
            while entries.len() <= *index {
                entries.push(template("environmentVariables"));
            }
            if let Some(map) = entries[*index].as_mapping_mut() {
                map.insert(key("key"), key(&form.values[0]));
                map.insert(key("value"), key(&form.values[1]));
            }
        }
        FormTarget::Marketplace(index, field) => {
            let Some(entry) = get_mut(yaml, "marketplaces")
                .and_then(Value::as_sequence_mut)
                .and_then(|entries| entries.get_mut(*index))
            else {
                return;
            };
            set_marketplace_source_field(entry, field, &form.values[0]);
        }
        FormTarget::PathSkill(path_index, index, field) => {
            let Some(list) = skill_list_mut(yaml, *path_index) else {
                return;
            };
            let Some(entry) = list.get_mut(*index) else {
                return;
            };
            if let Some(map) = entry.as_mapping_mut() {
                if matches!(field.as_str(), "ref" | "sparse") && form.values[0].is_empty() {
                    map.remove(key(field));
                } else {
                    map.insert(key(field), key(&form.values[0]));
                }
            }
        }
    }
}

fn directory_rows(browser: &BrowserState) -> (Vec<String>, Vec<PathBuf>, bool) {
    let root = browser.root_limit.as_deref();
    let directories =
        directory_browser::directories(&browser.current, root, true).unwrap_or_default();
    let parent = browser
        .current
        .parent()
        .is_some_and(|parent| root.is_none_or(|limit| bounded_directory(limit, parent).is_some()));
    let name = browser
        .creating_directory
        .then(|| browser.directory_name.shown());
    let rows = directory_browser::rows(&directories, parent, name.as_deref());
    (rows, directories, parent)
}

fn set_specification_path(yaml: &mut Value, group: &str, path: String) {
    if group == "specification" {
        if let Some(spec) = get_mut(yaml, "project")
            .and_then(|p| get_mut(p, "specification"))
            .and_then(Value::as_mapping_mut)
        {
            spec.insert(key("path"), key(&path));
        }
        return;
    }
    if let Some(document) = get_mut(yaml, "project")
        .and_then(|project| get_mut(project, "documentation"))
        .and_then(|documentation| get_mut(documentation, group))
    {
        if let Some(map) = document.as_mapping_mut() {
            map.insert(key("path"), key(&path));
        }
    }
}

fn set_repository_source(
    yaml: &mut Value,
    source: String,
    root: &Path,
    target: &mut Option<PathBuf>,
) {
    if let Some(repository) =
        get_mut(yaml, "project").and_then(|project| get_mut(project, "repository"))
    {
        if let Some(map) = repository.as_mapping_mut() {
            map.insert(key("source"), key(&source));
        }
    }
    sync_local_target(root, yaml, target);
}

fn specification_relocation(
    tui: &mut Tui,
    root: &Path,
    location: config::SpecificationLocation,
) -> Result<Option<Vec<String>>> {
    let move_plan = crate::workspace::plan_specification_move(root, location)?;
    if !tui.confirm_specification_move(&move_plan.preview())? {
        return Ok(None);
    }
    crate::workspace::execute_specification_move(&move_plan)?;
    Ok(Some(move_plan.pending_code_deletions()))
}

pub fn run(
    root: &Path,
    initial_target: Option<PathBuf>,
    initial_tab: usize,
) -> Result<Option<ConfigResult>> {
    let path = config::project_manifest(root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => default_manifest(root),
        Err(error) => return Err(err(11, format!("Cannot read {}: {error}", path.display()))),
    };
    let parsed = serde_yaml::from_str::<Value>(&text)
        .map_err(|error| err(11, format!("Cannot parse {}: {error}", path.display())))?;
    let workspace_state = crate::workspace::get(root)?;
    let registered = workspace_state
        .as_ref()
        .filter(|workspace| workspace.target_root.is_some());
    let layout_locked = get(&parsed, "projectLayout").is_some() || registered.is_some();
    let existing_manifest = path.is_file();
    let mut dual_target = initial_target.clone();
    let mut yaml = config::normalize_manifest(parsed);
    if let Some(rules) = get(&yaml, "project").and_then(|project| get(project, "commandRules")) {
        serde_yaml::from_value::<Vec<CommandRule>>(rules.clone())
            .map_err(|error| err(11, format!("Invalid project.commandRules: {error}")))?;
    }
    let single = single_repository(&yaml);
    if let Some(map) = yaml.as_mapping_mut() {
        map.entry(key("version")).or_insert(key("0.1.0"));
        map.entry(key("agents"))
            .or_insert_with(|| Value::Sequence(vec![key("codex"), key("claude-code")]));
        let project = map
            .entry(key("project"))
            .or_insert_with(|| Value::Mapping(Mapping::new()));
        let project = project.as_mapping_mut().expect("project mapping");
        for field in ["environmentVariables", "plugins", "skills", "paths"] {
            project
                .entry(key(field))
                .or_insert(Value::Sequence(Vec::new()));
        }
        project.entry(key("documentation")).or_insert_with(|| {
            serde_yaml::from_str(
                "arc42: {enabled: false, path: docs/arc42}\nadr: {enabled: false, path: docs/adr}\nproject: {enabled: true, path: docs/project}\n",
            )
            .expect("default documentation")
        });
        project.entry(key("specification")).or_insert_with(|| {
            serde_yaml::from_str("enabled: true\ntype: openspec\n").expect("default specification")
        });
        if !single {
            project.entry(key("repository")).or_insert_with(|| {
                serde_yaml::from_str("type: github\nsource: ''\nref: null\n")
                    .expect("default repository")
            });
        }
        if let Some(documentation) = project
            .get_mut(key("documentation"))
            .and_then(Value::as_mapping_mut)
        {
            documentation.entry(key("project")).or_insert_with(|| {
                serde_yaml::from_str("{enabled: true, path: docs/project}")
                    .expect("default project documentation")
            });
        }
        if let Some(specification) = project.get_mut(key("specification")) {
            fill_optional(specification, "specification");
        }
        if let Some(repository) = project.get_mut(key("repository")) {
            fill_optional(repository, "repository");
        }
    }
    let workspace = get(&yaml, "name")
        .map(string)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            root.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    let tabs = ["Project Settings", "Marketplaces", "Path Configuration"];
    let mut active_tab = initial_tab.min(tabs.len() - 1);
    let mut selected_section = 0usize;
    let mut field_cursor = 0usize;
    let mut column_focus = 0usize;
    let mut target = initial_target;
    sync_local_target(root, &yaml, &mut target);
    let mut inspector = InspectorState::View;
    let mut notice = String::new();
    let mut tui = Tui::new()?;
    let mut catalogs = CatalogCache::new(root);
    let mut infos = load_marketplace_infos(root, &yaml, &mut catalogs);
    let mut profile_catalog = profile_options(&infos, &yaml);
    let mut choices = load_profile_choices(root, &profile_catalog);
    let mut initial_yaml = yaml.clone();
    let mut initial_choices = choices.clone();
    let initial_target_snapshot = target.clone();
    let mut agents = AgentSettings::load(root)?;
    let mut instructions = Instructions::load(root)?;
    let mut configure_profiles = false;
    let mut checkout_prepared = false;
    let mut market_selected = 0usize;
    let mut market_focus = 0usize;
    let mut market_property_cursor = 0usize;
    let mut market_profile_cursor = 0usize;
    let mut market_artifact_cursor = 0usize;
    let mut path_selected = 0usize;
    let mut path_focus = 0usize;
    let mut path_field_cursor = 0usize;
    let mut path_profile_cursor = 0usize;
    let mut path_plugin_cursor = 0usize;
    let mut path_hook_cursor = 0usize;
    let mut path_rule_cursor = 0usize;
    let mut path_skill_cursor = 0usize;
    let mut path_skill_detail_cursor = 0usize;
    let mut local_skill_descriptions = BTreeMap::new();
    let installed_descriptions = workspace_state
        .as_ref()
        .map(|workspace| installed_skill_descriptions(&yaml, workspace, &text))
        .unwrap_or_default();
    let mut rule_editor: Option<CommandRuleEditor> = None;
    let mut mcp_editor: Option<McpEditor> = None;
    let mut changed_catalog_sources = BTreeSet::new();
    let mut refresh_all_catalogs = false;
    let mut previous_markets: Vec<_> = marketplace_entries(&yaml)
        .iter()
        .map(catalog_source)
        .collect();
    loop {
        configure_profiles |=
            reconcile_marketplace_changes(&mut yaml, &mut choices, &mut previous_markets);
        if refresh_all_catalogs || !changed_catalog_sources.is_empty() {
            if refresh_all_catalogs {
                let sources = catalog_sources(&yaml);
                notice = refresh_catalogs(&mut tui, root, &yaml, &mut catalogs, &sources)?
                    .summary(sources.len());
                local_skill_descriptions.clear();
                refresh_all_catalogs = false;
                changed_catalog_sources.clear();
            } else if let Some(status) = load_changed_catalogs(
                &mut tui,
                root,
                &yaml,
                &mut catalogs,
                std::mem::take(&mut changed_catalog_sources),
            )? {
                notice = status;
            }
            infos = load_marketplace_infos(root, &yaml, &mut catalogs);
            profile_catalog = profile_options(&infos, &yaml);
            merge_catalog_defaults(
                &mut initial_choices,
                &mut choices,
                load_profile_choices(root, &profile_catalog),
                |_| false,
            );
        }
        profile_catalog = profile_options(&infos, &yaml);
        prepare_profile_choices(&yaml, &profile_catalog, &mut choices);
        let section_order = project_setting_sections(&yaml);
        let section_index = section_order
            .iter()
            .position(|section| *section == selected_section)
            .unwrap_or(0);
        let section_labels: Vec<_> = section_order
            .iter()
            .map(|section| PROJECT_SETTING_SECTIONS[*section])
            .collect();
        let field_rows = if selected_section == 1 {
            agents
                .table_rows(&yaml)
                .into_iter()
                .map(|row| row[0].clone())
                .collect()
        } else {
            setting_section_rows(&yaml, selected_section, target.as_deref())
        };
        field_cursor = field_cursor.min(field_rows.len().saturating_sub(1));
        path_selected = path_selected.min(project_path_rows(&yaml).len().saturating_sub(1));
        if path_focus == 0 {
            path_field_cursor = 0;
        }
        if !scope_fields(path_selected == 0)
            .iter()
            .any(|(id, _)| *id == path_field_cursor)
        {
            path_field_cursor = 0;
        }
        if active_tab == 2 && path_field_cursor == 5 {
            let scope = current_scope_name(&yaml, path_selected.checked_sub(1));
            if let Err(error) = instructions.ensure(&scope) {
                notice = error.message;
            }
        }
        path_rule_cursor = if path_field_cursor == 6 {
            path_rule_cursor.min(
                project_mcp_entries(&yaml, &plugin_options(&infos), root)
                    .len()
                    .saturating_sub(1),
            )
        } else {
            path_rule_cursor.min(project_command_rules(&yaml).len().saturating_sub(1))
        };
        let status = if rule_editor.is_some() {
            "Editing command rule".into()
        } else if instructions.editing() {
            "Editing instructions".into()
        } else if !notice.is_empty() {
            notice.clone()
        } else if active_tab == 1 {
            let count = get(&yaml, "marketplaces")
                .and_then(Value::as_sequence)
                .map_or(0, Vec::len);
            format!(
                "{count} marketplaces · {} indexed",
                infos.iter().filter(|info| info.status == "Ready").count()
            )
        } else if active_tab == 2 {
            format!("{} project scopes", project_path_rows(&yaml).len())
        } else {
            match inspector {
                InspectorState::View => "Ready".into(),
                InspectorState::Input(_) => "Editing".into(),
                InspectorState::Choice(_) => "Choose an option".into(),
                InspectorState::MarketplaceToggle(_) => "Toggle marketplace setting".into(),
                InspectorState::Browser(_) => "Browsing directories".into(),
            }
        };
        let pending_input = matches!(&inspector, InspectorState::Input(form)
            if form.typing && form.buffer.value() != form.values[form.selected]);
        let config_id = tui::config_id(root, get(&yaml, "id").and_then(Value::as_str));
        let modified = yaml != initial_yaml
            || choices != initial_choices
            || target != initial_target_snapshot
            || pending_input
            || instructions.changed();
        let config_display = if modified {
            format!("{config_id} (modified)")
        } else {
            config_id.clone()
        };
        let (can_new, can_delete) = match &inspector {
            InspectorState::View if active_tab == 0 => (
                column_focus == 1 && selected_section == 2,
                column_focus == 1
                    && selected_section == 2
                    && field_cursor
                        < get(&yaml, "project")
                            .and_then(|p| get(p, "environmentVariables"))
                            .and_then(Value::as_sequence)
                            .map_or(0, Vec::len),
            ),
            InspectorState::View if active_tab == 1 => {
                (market_focus < 2, market_focus < 2 && !infos.is_empty())
            }
            InspectorState::View if active_tab == 2 => (
                (path_focus == 0 && target.as_deref().is_some_and(Path::is_dir))
                    || (path_field_cursor == 2 && path_focus >= 2)
                    || (matches!(path_field_cursor, 4 | 6)
                        && path_focus == 2
                        && path_selected == 0),
                (path_focus == 0 && path_selected > 0)
                    || (path_field_cursor == 2
                        && path_focus >= 2
                        && path_skill_entries(&yaml, path_selected.checked_sub(1))
                            .get(path_skill_cursor)
                            .is_some_and(|s| !s.inherited))
                    || (path_field_cursor == 4
                        && path_selected == 0
                        && path_focus == 2
                        && !project_command_rules(&yaml).is_empty())
                    || (path_field_cursor == 6
                        && path_selected == 0
                        && path_focus == 2
                        && path_rule_cursor < project_mcp_servers(&yaml).len()),
            ),
            InspectorState::Browser(browser) if !browser.creating_directory => (true, false),
            _ => (false, false),
        };
        let (can_new, can_delete) = if rule_editor.is_some() || mcp_editor.is_some() {
            (false, false)
        } else {
            (can_new, can_delete)
        };
        let specification_toggle = active_tab == 0
            && selected_section == 3
            && column_focus == 1
            && matches!(inspector, InspectorState::View)
            && matches!(
                specification_entry(field_cursor, single_repository(&yaml)),
                Some(SpecificationEntry::Document(_) | SpecificationEntry::Framework)
            );
        let path_toggle = active_tab == 2
            && matches!(inspector, InspectorState::View)
            && ((path_focus == 2
                && path_field_cursor == 6
                && path_rule_cursor
                    < project_mcp_entries(&yaml, &plugin_options(&infos), root).len())
                || path_can_toggle(
                    &yaml,
                    profile_catalog.get(path_profile_cursor),
                    path_selected.checked_sub(1),
                    (path_focus, path_field_cursor),
                    path_hook_cursor,
                    path_focus == 2
                        && path_field_cursor == 3
                        && plugin_options(&infos).get(path_plugin_cursor).is_some(),
                    &choices,
                ));
        let actions = AvailableActions {
            toggle: rule_editor
                .as_ref()
                .is_some_and(CommandRuleEditor::can_toggle)
                || matches!(inspector, InspectorState::MarketplaceToggle(_))
                || specification_toggle
                || path_toggle
                || (active_tab == 0
                    && selected_section == 1
                    && matches!(inspector, InspectorState::View)
                    && (agents.can_toggle() || (column_focus == 1 && !agents.is_open()))),
            add: can_new,
            delete: can_delete,
            reorder: active_tab == 2
                && path_focus == 2
                && path_field_cursor == 6
                && project_mcp_servers(&yaml).len() > 1
                && project_mcp_entries(&yaml, &plugin_options(&infos), root)
                    .get(path_rule_cursor)
                    .is_some_and(|entry| entry.project_index.is_some()),
        };
        let keys = project_legend(&actions, rule_editor.is_some(), instructions.editing());
        let skill_description = if active_tab == 2 && path_field_cursor == 2 && path_focus >= 2 {
            path_skill_entries(&yaml, path_selected.checked_sub(1))
                .get(path_skill_cursor)
                .and_then(|skill| {
                    selected_skill_description(
                        &yaml,
                        skill,
                        root,
                        &infos,
                        &mut local_skill_descriptions,
                        &mut catalogs,
                        &installed_descriptions,
                    )
                })
        } else {
            None
        };
        let refresh_allowed = matches!(inspector, InspectorState::View)
            && !instructions.editing()
            && rule_editor.is_none();
        let metadata_status = format_last_refresh(catalogs.last_refresh(&catalog_sources(&yaml)));
        tui.draw(|frame| {
            let body = tui::config_shell_with_metadata(
                frame,
                "config",
                &keys,
                &workspace,
                &config_display,
                &status,
                Some(tui::MetadataFooter {
                    updated: &metadata_status,
                    can_refresh: refresh_allowed,
                }),
            );
            let content = tui::config_tabs(frame, body, &tabs, active_tab);
            if active_tab == 1 {
                render_marketplace_config(
                    frame,
                    content,
                    &yaml,
                    root,
                    &infos,
                    market_selected,
                    market_focus,
                    market_property_cursor,
                    market_profile_cursor,
                    market_artifact_cursor,
                    &inspector,
                );
                return;
            }
            if active_tab == 2 {
                render_project_paths(
                    frame,
                    content,
                    &yaml,
                    root,
                    target.as_deref(),
                    &profile_catalog,
                    &plugin_options(&infos),
                    path_plugin_cursor,
                    path_selected,
                    path_focus,
                    path_field_cursor,
                    path_profile_cursor,
                    path_hook_cursor,
                    path_rule_cursor,
                    path_skill_cursor,
                    path_skill_detail_cursor,
                    skill_description.as_deref(),
                    &choices,
                    &inspector,
                    &mut instructions,
                    rule_editor.as_mut(),
                );
                if let Some(editor) = &mut mcp_editor {
                    editor.render(frame, tui::config_navigation_columns(content)[1]);
                }
                return;
            }
            if active_tab != 0 {
                let dummy = format!("{} view is empty for now", tabs[active_tab]);
                frame.render_widget(
                    ratatui::widgets::Paragraph::new(dummy)
                        .alignment(ratatui::layout::Alignment::Center)
                        .style(ratatui::style::Style::default().fg(tui::TEXT).bg(tui::BG)),
                    content,
                );
                return;
            }

            let areas = tui::config_navigation_columns(content);
            if agents.is_open() {
                agents.render(frame, areas, &section_labels, &yaml);
                return;
            }
            let [sections_area, inspector_area] = areas;
            tui::config_list(
                frame,
                sections_area,
                "PROJECT SETTINGS",
                &section_labels
                    .iter()
                    .map(|label| (*label).to_owned())
                    .collect::<Vec<_>>(),
                section_index,
                column_focus == 0 && matches!(inspector, InspectorState::View),
                if column_focus == 0 {
                    tui::TEAL
                } else {
                    crate::ui::theme::INSPECTOR_ACCENT
                },
            );
            match &inspector {
                InspectorState::View => {
                    if selected_section == 1 {
                        tui::config_settings_table(
                            frame,
                            inspector_area,
                            "AGENTS",
                            ["Agent", "Activated"],
                            &agents.table_rows(&yaml),
                            None,
                            None,
                            field_cursor,
                            column_focus == 1,
                        );
                        return;
                    }
                    if selected_section == 2 {
                        tui::config_settings_table(
                            frame,
                            inspector_area,
                            "ENVIRONMENT VARIABLES",
                            ["Key", "Value"],
                            &environment_table_rows(&yaml),
                            None,
                            Some("+ Add variable"),
                            field_cursor,
                            column_focus == 1,
                        );
                        return;
                    }
                    if selected_section == 3 {
                        let location = if single_repository(&yaml) {
                            None
                        } else {
                            Some((
                                "Specification Location",
                                if specification_in_code(&yaml) {
                                    "Code"
                                } else {
                                    "Config"
                                },
                            ))
                        };
                        tui::config_settings_table(
                            frame,
                            inspector_area,
                            "SPECIFICATION",
                            ["Specification", "Path"],
                            &specification_table_rows(&yaml),
                            location,
                            None,
                            field_cursor,
                            column_focus == 1,
                        );
                        return;
                    }
                    render_fields(
                        frame,
                        inspector_area,
                        PROJECT_SETTING_SECTIONS[selected_section],
                        &project_scalar_fields(&yaml, selected_section, target.as_deref()),
                        setting_display_row(selected_section, field_cursor, field_rows.len()),
                        column_focus == 1,
                        None,
                    );
                }
                InspectorState::Input(form) => {
                    if matches!(
                        form.target,
                        FormTarget::Information(_) | FormTarget::Repository(_)
                    ) {
                        render_fields(
                            frame,
                            inspector_area,
                            PROJECT_SETTING_SECTIONS[selected_section],
                            &project_scalar_fields(&yaml, selected_section, target.as_deref()),
                            setting_display_row(selected_section, field_cursor, field_rows.len()),
                            true,
                            Some(&form.buffer),
                        );
                        return;
                    }
                    let title = match form.target {
                        FormTarget::Information(ref field) => {
                            format!("Value for {}", field.to_uppercase())
                        }
                        FormTarget::Repository(ref field) => {
                            format!("Value for {}", field.to_uppercase())
                        }
                        FormTarget::Environment(_) => "Environment variable".into(),
                        FormTarget::Marketplace(_, ref field) => format!("Marketplace {field}"),
                        FormTarget::PathSkill(_, _, ref field) => format!("Skill {field}"),
                    };
                    render_input_form(frame, inspector_area, &title, form);
                }
                InspectorState::Choice(choice) => {
                    let title = match choice.target {
                        ChoiceTarget::RepositoryType => "REPOSITORY TYPE",
                        ChoiceTarget::SpecificationFramework => "SPECIFICATION FRAMEWORK",
                        ChoiceTarget::MarketplaceType(_) => "MARKETPLACE TYPE",
                        ChoiceTarget::SkillType(_, _) => "SKILL TYPE",
                        ChoiceTarget::SkillMarketplace(_, _) => "MARKETPLACE",
                        ChoiceTarget::MarketplaceSkill(_, _) => "MARKETPLACE SKILL",
                        ChoiceTarget::ProjectLayout => "PROJECT LAYOUT",
                        ChoiceTarget::SpecificationLocation => "SPECIFICATION LOCATION",
                    };
                    tui::config_list(
                        frame,
                        inspector_area,
                        title,
                        &choice.options,
                        choice.selected,
                        true,
                        tui::TEAL,
                    );
                }
                InspectorState::MarketplaceToggle(toggle) => {
                    tui::config_list(
                        frame,
                        inspector_area,
                        &toggle.label,
                        &[format!("{}  Enabled", checkbox(toggle.enabled))],
                        0,
                        true,
                        tui::TEAL,
                    );
                }
                InspectorState::Browser(browser) => {
                    let rows = browser_display_rows(browser);
                    let path_label = browser_location(browser, root);
                    tui::config_browser(
                        frame,
                        inspector_area,
                        &path_label,
                        &rows,
                        browser.selected.min(rows.len().saturating_sub(1)),
                        true,
                        tui::TEAL,
                    );
                }
            }
        })?;

        tui.bracketed_paste(
            instructions.editing()
                || rule_editor.is_some()
                || mcp_editor.is_some()
                || matches!(&inspector, InspectorState::Input(form) if form.typing)
                || matches!(&inspector, InspectorState::Browser(browser) if browser.creating_directory),
        )?;
        let mut key_event = match tui.input()? {
            tui::Input::Key(key) => key,
            tui::Input::Paste(text) => {
                if let Some(editor) = &mut mcp_editor {
                    editor.paste(&text);
                } else if let Some(editor) = &mut rule_editor {
                    editor.paste(&text);
                } else if let InspectorState::Input(form) = &mut inspector {
                    if form.typing {
                        form.buffer.paste(&text);
                    }
                } else if let InspectorState::Browser(browser) = &mut inspector {
                    if browser.creating_directory {
                        browser.directory_name.paste(&text);
                    }
                } else if instructions.editing() {
                    instructions.paste(&text);
                }
                continue;
            }
        };
        if key_event.code == KeyCode::Null {
            continue;
        }
        if key_event.code == KeyCode::Char('c')
            && key_event.modifiers.contains(KeyModifiers::CONTROL)
        {
            key_event.code = KeyCode::F(10);
            key_event.modifiers = KeyModifiers::NONE;
        }
        if refresh_allowed && is_catalog_refresh_key(key_event) {
            refresh_all_catalogs = true;
            market_profile_cursor = 0;
            market_artifact_cursor = 0;
            path_profile_cursor = 0;
            path_plugin_cursor = 0;
            path_hook_cursor = 0;
            if path_focus == 3 && matches!(path_field_cursor, 1 | 3) {
                path_focus = 2;
            }
            continue;
        }
        if mcp_editor.is_some() {
            if matches!(key_event.code, KeyCode::F(2) | KeyCode::F(10))
                || !mcp_editor.as_mut().unwrap().key(key_event)
            {
                save_mcp_server(&mut mcp_editor, &mut yaml, &mut path_rule_cursor);
            }
            continue;
        }
        if rule_editor.is_some() {
            if matches!(key_event.code, KeyCode::F(2) | KeyCode::F(10)) {
                if !save_command_rule(&mut rule_editor, &mut yaml, &mut path_rule_cursor) {
                    continue;
                }
            } else {
                let action = rule_editor
                    .as_mut()
                    .expect("active rule editor")
                    .key(key_event);
                match action {
                    EditorAction::Stay => {}
                    EditorAction::Cancel => {
                        rule_editor = None;
                    }
                    EditorAction::Save => {
                        save_command_rule(&mut rule_editor, &mut yaml, &mut path_rule_cursor);
                    }
                }
                continue;
            }
        }
        if matches!(inspector, InspectorState::View) {
            key_event = selection::collection_shortcut(key_event);
        } else if can_new && key_event.code == KeyCode::F(7) {
            key_event.code = KeyCode::Char('n');
        }
        if instructions.editing() {
            if matches!(key_event.code, KeyCode::F(2) | KeyCode::F(10)) {
                instructions.finish_edit();
            } else {
                instructions.key(key_event);
                continue;
            }
        }
        if key_event.code == KeyCode::F(2) {
            let mut sources = BTreeSet::new();
            if let InspectorState::Input(form) = &mut inspector {
                if form.typing {
                    form.accept_buffer();
                }
                apply_form(&mut yaml, form);
                sources.extend(catalog_request_for_form(&yaml, form));
            }
            if let InspectorState::MarketplaceToggle(toggle) = &inspector {
                toggle.apply(&mut yaml);
                configure_profiles |= matches!(toggle.field.as_str(), "trusted" | "agentenv");
                sources.extend(
                    marketplace_entries(&yaml)
                        .get(toggle.marketplace)
                        .and_then(indexable_source)
                        .map(CatalogRequest::from),
                );
                inspector = InspectorState::View;
            }
            configure_profiles |=
                reconcile_marketplace_changes(&mut yaml, &mut choices, &mut previous_markets);
            load_changed_catalogs(&mut tui, root, &yaml, &mut catalogs, sources)?;
            infos = load_marketplace_infos(root, &yaml, &mut catalogs);
            profile_catalog = profile_options(&infos, &yaml);
            prepare_profile_choices(&yaml, &profile_catalog, &mut choices);
            let serialized = serialize_project_config(&yaml, &infos)?;
            if let Err(error) = config::validate_text(root, &serialized) {
                tui.validation_error(&error, &tabs, active_tab, &workspace, &config_id)?;
                notice.clear();
                continue;
            }
            let agent_files = instructions.edits(&instruction_scopes(&yaml));
            return Ok(Some(ConfigResult {
                prepared_sources: None,
                yaml: serialized,
                agent_files,
                target,
                apply: false,
                resume_tab: Some(active_tab),
                checkout: checkout_prepared,
                configure_profiles,
                removed_profile_hooks: removed_profile_hooks(&initial_choices, &choices),
                profile_hooks: profile_hook_updates(
                    &initial_choices,
                    &choices,
                    &profile_catalog,
                    &yaml,
                ),
            }));
        }
        if matches!(key_event.code, KeyCode::Tab | KeyCode::BackTab) {
            active_tab = if key_event.code == KeyCode::Tab {
                (active_tab + 1) % tabs.len()
            } else {
                (active_tab + tabs.len() - 1) % tabs.len()
            };
            column_focus = 0;
            agents.close();
            market_focus = 0;
            path_focus = 0;
            inspector = InspectorState::View;
            continue;
        }
        if key_event.code == KeyCode::F(10) {
            let mut sources = BTreeSet::new();
            if let InspectorState::Input(form) = &mut inspector {
                if form.typing {
                    form.accept_buffer();
                }
                apply_form(&mut yaml, form);
                sources.extend(catalog_request_for_form(&yaml, form));
            }
            if let InspectorState::MarketplaceToggle(toggle) = &inspector {
                toggle.apply(&mut yaml);
                configure_profiles |= matches!(toggle.field.as_str(), "trusted" | "agentenv");
                sources.extend(
                    marketplace_entries(&yaml)
                        .get(toggle.marketplace)
                        .and_then(indexable_source)
                        .map(CatalogRequest::from),
                );
            }
            configure_profiles |=
                reconcile_marketplace_changes(&mut yaml, &mut choices, &mut previous_markets);
            inspector = InspectorState::View;
            let choice = tui.confirm_config_exit(
                &tabs,
                active_tab,
                &[
                    "Save & Exit",
                    "Save & Apply",
                    "Exit without Saving",
                    "Continue Editing",
                ],
                &workspace,
                &config_id,
                &status,
            )?;
            if choice == Some(2) {
                return Ok(None);
            }
            if let Some(choice @ (0 | 1)) = choice {
                if choice == 0 {
                    load_changed_catalogs(
                        &mut tui,
                        root,
                        &yaml,
                        &mut catalogs,
                        std::mem::take(&mut sources),
                    )?;
                    infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                    profile_catalog = profile_options(&infos, &yaml);
                }
                let mut serialized = serialize_project_config(&yaml, &infos)?;
                let proposed = match config::validate_text(root, &serialized) {
                    Ok(proposed) => proposed,
                    Err(error) => {
                        tui.validation_error(&error, &tabs, active_tab, &workspace, &config_id)?;
                        notice.clear();
                        continue;
                    }
                };
                if choice == 1 {
                    if let Some(local) = config::local_repository(&proposed)? {
                        target = Some(local);
                    }
                }
                if choice == 1 && target.is_none() {
                    active_tab = 0;
                    selected_section = 4;
                    field_cursor = 3;
                    column_focus = 1;
                    notice = "Choose a target directory before applying".into();
                    continue;
                }
                let agent_files = instructions.edits(&instruction_scopes(&yaml));
                let prepared_sources = if choice == 1 {
                    let plan = super::catalog_cache::metadata_plan(&proposed)?;
                    let mut messages = Vec::new();
                    let prepared =
                        super::refresh_metadata_for_apply(&proposed, |current, _, update| {
                            let crate::progress::Update::Task { message, .. } = update else {
                                return Ok(());
                            };
                            messages.push(message.to_owned());
                            tui.draw(|frame| {
                                let body = tui::config_shell(
                                    frame,
                                    "CONFIG",
                                    "",
                                    &workspace,
                                    &config_id,
                                    "Checking source availability",
                                );
                                tui::render_source_progress(
                                    frame,
                                    tui::progress_body(body),
                                    current,
                                    &plan,
                                    &messages,
                                );
                            })
                        })
                        .and_then(|sources| {
                            crate::runtime::preflight_marketplace_sources(&proposed, &sources)?;
                            Ok(sources)
                        });
                    match prepared {
                        Ok(prepared) => {
                            catalogs = CatalogCache::new(root);
                            infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                            profile_catalog = profile_options(&infos, &yaml);
                            serialized = serialize_project_config(&yaml, &infos)?;
                            Some(prepared)
                        }
                        Err(error) => {
                            tui.validation_error(
                                &error, &tabs, active_tab, &workspace, &config_id,
                            )?;
                            notice = "Apply blocked because a source is unavailable".into();
                            continue;
                        }
                    }
                } else {
                    None
                };
                prepare_profile_choices(&yaml, &profile_catalog, &mut choices);
                return Ok(Some(ConfigResult {
                    prepared_sources,
                    yaml: serialized,
                    agent_files,
                    target,
                    apply: choice == 1,
                    resume_tab: None,
                    checkout: checkout_prepared,
                    configure_profiles,
                    removed_profile_hooks: removed_profile_hooks(&initial_choices, &choices),
                    profile_hooks: profile_hook_updates(
                        &initial_choices,
                        &choices,
                        &profile_catalog,
                        &yaml,
                    ),
                }));
            }
            changed_catalog_sources.extend(sources);
            continue;
        }
        if agents.is_open() {
            agents.key(key_event, &mut yaml);
            continue;
        }
        if let InspectorState::Input(form) = &mut inspector {
            if form.typing {
                match key_event.code {
                    KeyCode::Enter => {
                        form.accept_buffer();
                        if matches!(&form.target, FormTarget::PathSkill(_, _, field) if field == "sparse")
                            && !form.values[0].is_empty()
                            && !crate::config::safe_git_directory(&form.values[0])
                        {
                            notice =
                                "Enter a repository-relative directory without unsafe components"
                                    .into();
                            form.begin_typing();
                            continue;
                        }
                        if !matches!(form.target, FormTarget::Environment(_)) {
                            apply_form(&mut yaml, form);
                            changed_catalog_sources.extend(catalog_request_for_form(&yaml, form));
                            inspector = InspectorState::View;
                            notice.clear();
                        } else if form.selected + 1 == form.values.len() {
                            apply_form(&mut yaml, form);
                            inspector = InspectorState::View;
                            notice.clear();
                        }
                    }
                    KeyCode::Esc => {
                        inspector = InspectorState::View;
                        notice.clear();
                    }
                    _ => form.buffer.key(key_event),
                }
                continue;
            }
        }

        if matches!(inspector, InspectorState::Input(_)) {
            match key_event.code {
                KeyCode::Esc | KeyCode::Left => {
                    inspector = InspectorState::View;
                    notice.clear();
                }
                KeyCode::Up => {
                    if let InspectorState::Input(form) = &mut inspector {
                        form.selected = form.selected.saturating_sub(1);
                    }
                }
                KeyCode::Down => {
                    if let InspectorState::Input(form) = &mut inspector {
                        let last = form.values.len().saturating_sub(1);
                        form.selected = (form.selected + 1).min(last);
                    }
                }
                KeyCode::Enter | KeyCode::Right => {
                    if let InspectorState::Input(form) = &mut inspector {
                        form.begin_typing();
                    }
                }
                _ => {}
            }
            continue;
        }

        if let InspectorState::Choice(choice) = &mut inspector {
            match selection::choice(key_event.code, &mut choice.selected, choice.options.len()) {
                ChoiceAction::Cancel => inspector = InspectorState::View,
                ChoiceAction::Accept | ChoiceAction::Toggle => {
                    let next_market_source = match &choice.target {
                        ChoiceTarget::MarketplaceType(index) => {
                            Some((*index, choice.options[choice.selected].clone()))
                        }
                        _ => None,
                    };
                    let next_skill_source = match &choice.target {
                        ChoiceTarget::SkillType(scope, index)
                            if choice.options[choice.selected] != "marketplace" =>
                        {
                            Some((*scope, *index))
                        }
                        _ => None,
                    };
                    match choice.target {
                        ChoiceTarget::ProjectLayout => {
                            let single = choice.selected == 0;
                            if single != single_repository(&yaml) {
                                if single {
                                    dual_target = target.clone();
                                    target = Some(root.to_path_buf());
                                } else {
                                    target = dual_target.clone();
                                }
                                yaml[key("projectLayout")] =
                                    key(if single { "single" } else { "dual" });
                            }
                        }
                        ChoiceTarget::SpecificationLocation => {
                            let requested = if choice.selected == 0 {
                                config::SpecificationLocation::Config
                            } else {
                                config::SpecificationLocation::Code
                            };
                            if requested == config::SpecificationLocation::Code
                                && specification_in_code(&yaml)
                                || requested == config::SpecificationLocation::Config
                                    && !specification_in_code(&yaml)
                            {
                                // Selecting the current location closes the picker.
                            } else if !existing_manifest {
                                yaml[key("specificationLocation")] =
                                    serde_yaml::to_value(requested).expect("location");
                            } else if yaml != initial_yaml
                                || choices != initial_choices
                                || target != initial_target_snapshot
                            {
                                notice = "Save or discard pending settings before moving specifications.".into();
                            } else {
                                match specification_relocation(&mut tui, root, requested) {
                                    Ok(Some(pending_deletions)) => {
                                        yaml[key("specificationLocation")] =
                                            serde_yaml::to_value(requested).expect("location");
                                        initial_yaml = yaml.clone();
                                        notice = "Specification location updated. Review Git changes in both checkouts.".into();
                                        if !pending_deletions.is_empty() {
                                            tui.config_preview(
                                                "Specification Move Completed",
                                                "Specifications",
                                                &pending_deletions,
                                                "Enter Select  ·  Esc Back",
                                            )?;
                                        }
                                    }
                                    Ok(None) => notice = "Specification move canceled.".into(),
                                    Err(error) => tui.validation_error(
                                        &error, &tabs, active_tab, &workspace, &config_id,
                                    )?,
                                }
                            }
                        }
                        ChoiceTarget::RepositoryType => {
                            let was_local = repository_is_local(&yaml);
                            let new_type = &choice.options[choice.selected];
                            if let Some(repo) =
                                get_mut(&mut yaml, "project").and_then(|p| get_mut(p, "repository"))
                            {
                                if let Some(map) = repo.as_mapping_mut() {
                                    map.insert(key("type"), key(new_type));
                                    if new_type == "local" {
                                        map.remove(key("ref"));
                                    }
                                }
                            }
                            if was_local && new_type != "local" {
                                target = None;
                            }
                            sync_local_target(root, &yaml, &mut target);
                        }
                        ChoiceTarget::SpecificationFramework => {
                            set_specification_framework(
                                &mut yaml,
                                &choice.options[choice.selected],
                            );
                        }
                        ChoiceTarget::MarketplaceType(index) => {
                            if let Some(entry) = get_mut(&mut yaml, "marketplaces")
                                .and_then(Value::as_sequence_mut)
                                .and_then(|entries| entries.get_mut(index))
                            {
                                set_marketplace_source_field(
                                    entry,
                                    "type",
                                    &choice.options[choice.selected],
                                );
                            }
                            infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                        }
                        ChoiceTarget::SkillMarketplace(scope, index) => {
                            let available: Vec<_> = infos
                                .iter()
                                .enumerate()
                                .filter(|(_, i)| i.id.is_some() && !i.skills.is_empty())
                                .collect();
                            if let Some((_market_index, info)) = available.get(choice.selected) {
                                if let Some(map) = skill_list_mut(&mut yaml, scope)
                                    .and_then(|v| v.get_mut(index))
                                    .and_then(Value::as_mapping_mut)
                                {
                                    map.insert(
                                        key("source"),
                                        key(info.id.as_deref().unwrap_or_default()),
                                    );
                                    map.remove(key("ref"));
                                }
                                inspector = InspectorState::Choice(ChoiceState {
                                    target: ChoiceTarget::MarketplaceSkill(scope, index),
                                    options: info.skills.clone(),
                                    selected: 0,
                                });
                                continue;
                            }
                        }
                        ChoiceTarget::MarketplaceSkill(scope, index) => {
                            if let Some(map) = skill_list_mut(&mut yaml, scope)
                                .and_then(|v| v.get_mut(index))
                                .and_then(Value::as_mapping_mut)
                            {
                                map.insert(key("name"), key(&choice.options[choice.selected]));
                            }
                        }
                        ChoiceTarget::SkillType(scope, index) => {
                            if let Some(entry) = skill_list_mut(&mut yaml, scope)
                                .and_then(|entries| entries.get_mut(index))
                            {
                                if let Some(map) = entry.as_mapping_mut() {
                                    map.insert(key("type"), key(&choice.options[choice.selected]));
                                    if !matches!(
                                        choice.options[choice.selected].as_str(),
                                        "github" | "remote"
                                    ) {
                                        map.remove(key("sparse"));
                                    }
                                }
                            }
                        }
                    }
                    if let ChoiceTarget::SkillType(scope, index) = choice.target {
                        if choice.options[choice.selected] == "marketplace" {
                            let sources = marketplace_entries(&yaml)
                                .iter()
                                .filter(|entry| {
                                    get(entry, "agentenv")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false)
                                })
                                .filter_map(indexable_source)
                                .map(CatalogRequest::from)
                                .collect();
                            if let Some(status) = load_changed_catalogs(
                                &mut tui,
                                root,
                                &yaml,
                                &mut catalogs,
                                sources,
                            )? {
                                notice = status;
                                infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                            }
                            let options: Vec<_> = infos
                                .iter()
                                .filter_map(|i| i.id.clone().filter(|_| !i.skills.is_empty()))
                                .collect();
                            if options.is_empty() {
                                notice = "No registered Marketplace skills available".into();
                                inspector = InspectorState::View;
                            } else {
                                inspector = InspectorState::Choice(ChoiceState {
                                    target: ChoiceTarget::SkillMarketplace(scope, index),
                                    options,
                                    selected: 0,
                                });
                            }
                            continue;
                        }
                    }
                    if let Some((index, kind)) = next_market_source {
                        market_focus = 1;
                        market_property_cursor = 0;
                        let source = get(&yaml, "marketplaces")
                            .and_then(Value::as_sequence)
                            .and_then(|entries| entries.get(index))
                            .and_then(|entry| get(entry, "source"))
                            .map(string)
                            .unwrap_or_default();
                        if kind == "local" {
                            let existing = PathBuf::from(&source);
                            let start = if existing.is_absolute() {
                                existing
                            } else {
                                root.join(existing)
                            };
                            inspector = InspectorState::Browser(BrowserState {
                                target: BrowserTarget::MarketplaceSource(index),
                                current: if start.is_dir() {
                                    start
                                } else {
                                    root.to_path_buf()
                                },
                                root_limit: None,
                                selected: 0,
                                creating_directory: false,
                                directory_name: TextBuffer::default(),
                            });
                        } else {
                            inspector = InspectorState::Input(InputForm::scalar(
                                FormTarget::Marketplace(index, "source".into()),
                                "Source",
                                source,
                            ));
                        }
                    } else if let Some((scope, index)) = next_skill_source {
                        path_skill_detail_cursor = 1;
                        let source = skill_list_mut_ref(&yaml, scope)
                            .and_then(|items| items.get(index))
                            .and_then(|entry| get(entry, "source"))
                            .map(string)
                            .unwrap_or_default();
                        inspector = InspectorState::Input(InputForm::scalar(
                            FormTarget::PathSkill(scope, index, "source".into()),
                            "Source",
                            source,
                        ));
                    } else {
                        inspector = InspectorState::View;
                    }
                }
                _ => {}
            }
            continue;
        }

        if let InspectorState::MarketplaceToggle(toggle) = &mut inspector {
            match selection::edit_checkbox(key_event.code, &mut toggle.enabled) {
                ChoiceAction::Cancel => inspector = InspectorState::View,
                ChoiceAction::Toggle => {}
                ChoiceAction::Accept => {
                    toggle.apply(&mut yaml);
                    configure_profiles |= matches!(toggle.field.as_str(), "trusted" | "agentenv");
                    changed_catalog_sources.extend(
                        marketplace_entries(&yaml)
                            .get(toggle.marketplace)
                            .and_then(indexable_source)
                            .map(CatalogRequest::from),
                    );
                    inspector = InspectorState::View;
                }
                _ => {}
            }
            continue;
        }

        if let InspectorState::Browser(browser) = &mut inspector {
            if browser.creating_directory {
                match key_event.code {
                    KeyCode::Esc => {
                        browser.creating_directory = false;
                        browser.directory_name = TextBuffer::default();
                    }
                    KeyCode::Enter => {
                        let name = browser.directory_name.value();
                        match directory_browser::create(
                            &browser.current,
                            browser.root_limit.as_deref(),
                            &name,
                        ) {
                            Ok(_) => {
                                browser.creating_directory = false;
                                browser.directory_name = TextBuffer::default();
                                notice = format!("Created directory {}", name.trim());
                            }
                            Err(error) => notice = error,
                        }
                    }
                    _ => browser.directory_name.key(key_event),
                }
                continue;
            }
            let (_, dirs, parent_allowed) = directory_rows(browser);
            match directory_browser::navigate(
                key_event.code,
                &mut browser.current,
                &mut browser.selected,
                &dirs,
                parent_allowed,
            ) {
                directory_browser::Action::Cancel => {
                    if let BrowserTarget::ProjectPath(index) = &browser.target {
                        let is_placeholder = get(&yaml, "project")
                            .and_then(|project| get(project, "paths"))
                            .and_then(Value::as_sequence)
                            .and_then(|paths| paths.get(*index))
                            .and_then(|entry| get(entry, "path"))
                            .and_then(Value::as_str)
                            .is_none_or(str::is_empty);
                        if is_placeholder {
                            if let Some(paths) = get_mut(&mut yaml, "project")
                                .and_then(|project| get_mut(project, "paths"))
                                .and_then(Value::as_sequence_mut)
                            {
                                if *index < paths.len() {
                                    paths.remove(*index);
                                }
                            }
                            path_selected = path_selected.saturating_sub(1);
                        }
                    }
                    inspector = InspectorState::View;
                }
                directory_browser::Action::Create => {
                    browser.creating_directory = true;
                    browser.directory_name = TextBuffer::default();
                    notice.clear();
                }
                directory_browser::Action::Select => {
                    match &browser.target {
                        BrowserTarget::TargetDirectory => {
                            target = Some(browser.current.clone());
                            match prepare_checkout(&mut tui, root, &yaml, &mut target) {
                                Ok(prepared) => checkout_prepared |= prepared,
                                Err(error) => notice = error.message,
                            }
                        }
                        BrowserTarget::Specification(field) => {
                            let Some(relative) = browser
                                .root_limit
                                .as_ref()
                                .and_then(|owner| bounded_directory(owner, &browser.current))
                                .filter(|path| !path.as_os_str().is_empty())
                            else {
                                notice = "Choose a directory below the specification root.".into();
                                continue;
                            };
                            if field == "specification" && relative.components().count() != 1 {
                                notice = "Select a single directory directly under the specification root.".into();
                                continue;
                            }
                            set_specification_path(
                                &mut yaml,
                                field,
                                portable_relative_path(&relative),
                            );
                        }
                        BrowserTarget::RepositorySource => {
                            set_repository_source(
                                &mut yaml,
                                browser.current.display().to_string(),
                                root,
                                &mut target,
                            );
                        }
                        BrowserTarget::MarketplaceSource(index) => {
                            let Some(relative) = relative_directory(root, &browser.current) else {
                                notice = "Choose a Marketplace on the same volume as the config directory.".into();
                                continue;
                            };
                            if let Some(entry) = get_mut(&mut yaml, "marketplaces")
                                .and_then(Value::as_sequence_mut)
                                .and_then(|entries| entries.get_mut(*index))
                            {
                                set_marketplace_source_field(
                                    entry,
                                    "source",
                                    &portable_relative_path(&relative),
                                );
                                changed_catalog_sources
                                    .extend(indexable_source(entry).map(CatalogRequest::from));
                            }
                        }
                        BrowserTarget::ProjectPath(index) => {
                            let Some(target_root) = target.as_deref() else {
                                notice = "Select a target directory first".into();
                                continue;
                            };
                            let Some(relative) = bounded_directory(target_root, &browser.current)
                            else {
                                notice = "Choose a directory inside the target directory".into();
                                continue;
                            };
                            if relative.as_os_str().is_empty() {
                                notice = "The target root is represented by Global".into();
                                continue;
                            }
                            let relative = portable_relative_path(&relative);
                            let duplicate = get(&yaml, "project")
                                .and_then(|project| get(project, "paths"))
                                .and_then(Value::as_sequence)
                                .is_some_and(|paths| {
                                    paths.iter().enumerate().any(|(other, path)| {
                                        other != *index
                                            && get(path, "path")
                                                .and_then(Value::as_str)
                                                .is_some_and(|existing| {
                                                    Path::new(existing) == Path::new(&relative)
                                                })
                                    })
                                });
                            if duplicate {
                                notice = format!("Project path '{relative}' is already registered");
                                continue;
                            }
                            let old_scope = get(&yaml, "project")
                                .and_then(|project| get(project, "paths"))
                                .and_then(Value::as_sequence)
                                .and_then(|paths| paths.get(*index))
                                .and_then(|entry| get(entry, "path"))
                                .map(string)
                                .unwrap_or_default();
                            if let Err(error) = instructions.rename(&old_scope, &relative) {
                                notice = error.message;
                                continue;
                            }
                            if let Some(entry) = get_mut(&mut yaml, "project")
                                .and_then(|project| get_mut(project, "paths"))
                                .and_then(Value::as_sequence_mut)
                                .and_then(|paths| paths.get_mut(*index))
                            {
                                if let Some(map) = entry.as_mapping_mut() {
                                    map.insert(key("path"), key(&relative));
                                }
                            }
                            if !old_scope.is_empty() && old_scope != relative {
                                for profile in &profile_catalog {
                                    if let Some(mut selection) =
                                        choices.remove(&(profile.id.clone(), old_scope.clone()))
                                    {
                                        selection.scope = relative.clone();
                                        choices.insert(
                                            (profile.id.clone(), relative.clone()),
                                            selection,
                                        );
                                    }
                                }
                                configure_profiles = true;
                            }
                            path_selected = index + 1;
                            path_field_cursor = 0;
                            path_focus = 1;
                            notice = format!("Selected project path {relative}");
                        }
                    }
                    inspector = InspectorState::View;
                }
                directory_browser::Action::Stay => {}
            }
            continue;
        }

        if active_tab == 1 && matches!(inspector, InspectorState::View) {
            let market_count = get(&yaml, "marketplaces")
                .and_then(Value::as_sequence)
                .map_or(0, Vec::len);
            market_selected = market_selected.min(market_count.saturating_sub(1));
            match key_event.code {
                KeyCode::Left => {
                    market_focus = match market_focus {
                        3 => 2,
                        2 => 1,
                        1 => 0,
                        _ => 0,
                    };
                    if market_focus == 1 {
                        market_property_cursor = 8;
                    }
                    if market_focus == 2 {
                        market_property_cursor = 8;
                    }
                }
                KeyCode::Right if market_focus == 2 => {
                    market_focus = 3;
                    market_property_cursor = 9;
                }
                KeyCode::Esc => {
                    market_focus = match market_focus {
                        2 | 3 => 1,
                        1 => 0,
                        _ => 0,
                    };
                }
                KeyCode::Up | KeyCode::Down if market_focus == 0 => {
                    if move_selection(
                        &mut market_selected,
                        key_event.code == KeyCode::Down,
                        market_count,
                    ) {
                        market_property_cursor = 0;
                        market_profile_cursor = 0;
                        market_artifact_cursor = 0;
                    }
                }
                KeyCode::Up if market_focus == 1 => {
                    let previous = market_property_cursor;
                    market_property_cursor = match market_property_cursor {
                        9 => 8,
                        8 => 6,
                        cursor => cursor.saturating_sub(1),
                    };
                    if previous != market_property_cursor {
                        market_profile_cursor = 0;
                        market_artifact_cursor = 0;
                    }
                }
                KeyCode::Down if market_focus == 1 => {
                    let previous = market_property_cursor;
                    market_property_cursor = match market_property_cursor {
                        6 => 8,
                        8 => 9,
                        9 => 9,
                        cursor => (cursor + 1).min(6),
                    };
                    if previous != market_property_cursor {
                        market_profile_cursor = 0;
                        market_artifact_cursor = 0;
                    }
                }
                KeyCode::Up if market_focus == 2 => {
                    market_profile_cursor = market_profile_cursor.saturating_sub(1)
                }
                KeyCode::Down if market_focus == 2 => {
                    let count = infos
                        .get(market_selected)
                        .map_or(0, |info| info.profiles.len());
                    market_profile_cursor =
                        (market_profile_cursor + 1).min(count.saturating_sub(1));
                }
                KeyCode::Up if market_focus == 3 => {
                    market_artifact_cursor = market_artifact_cursor.saturating_sub(1)
                }
                KeyCode::Down if market_focus == 3 => {
                    let count = infos
                        .get(market_selected)
                        .map_or(0, |info| info.plugins.len() + info.skills.len());
                    market_artifact_cursor =
                        (market_artifact_cursor + 1).min(count.saturating_sub(1));
                }
                KeyCode::F(7) if market_focus < 2 => {
                    if let Some(entries) =
                        get_mut(&mut yaml, "marketplaces").and_then(Value::as_sequence_mut)
                    {
                        entries.push(template("marketplaces"));
                        market_selected = entries.len() - 1;
                        fill_optional(&mut entries[market_selected], "marketplaces");
                    }
                    market_focus = 1;
                    market_property_cursor = 0;
                    inspector = InspectorState::Choice(ChoiceState {
                        target: ChoiceTarget::MarketplaceType(market_selected),
                        selected: 0,
                        options: vec!["github".into(), "remote".into(), "local".into()],
                    });
                    continue;
                }
                KeyCode::F(8) if market_focus < 2 && market_count > 0 => {
                    if let Some(entries) =
                        get_mut(&mut yaml, "marketplaces").and_then(Value::as_sequence_mut)
                    {
                        if market_selected < entries.len() {
                            entries.remove(market_selected);
                        }
                    }
                    market_selected = market_selected.min(market_count.saturating_sub(2));
                    market_focus = 0;
                    infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                }
                KeyCode::Enter | KeyCode::Right if market_focus == 0 && market_count > 0 => {
                    market_focus = 1;
                    market_property_cursor = 0;
                }
                KeyCode::Enter | KeyCode::Right
                    if market_focus == 1 && market_count > 0 && market_property_cursor == 8 =>
                {
                    market_focus = 2;
                }
                KeyCode::Enter | KeyCode::Right
                    if market_focus == 1 && market_count > 0 && market_property_cursor == 9 =>
                {
                    market_focus = 3;
                }
                KeyCode::Enter | KeyCode::Right if market_focus == 1 && market_count > 0 => {
                    let entry = get(&yaml, "marketplaces")
                        .and_then(Value::as_sequence)
                        .and_then(|entries| entries.get(market_selected));
                    if let Some(entry) = entry {
                        match market_property_cursor {
                            1 => {
                                let (kind, source, _) = marketplace_parts(entry);
                                if kind == "local" {
                                    let existing = PathBuf::from(&source);
                                    let start = if existing.is_absolute() {
                                        existing
                                    } else {
                                        root.join(existing)
                                    };
                                    let start = if start.is_dir() {
                                        start
                                    } else {
                                        root.to_path_buf()
                                    };
                                    inspector = InspectorState::Browser(BrowserState {
                                        target: BrowserTarget::MarketplaceSource(market_selected),
                                        current: start,
                                        root_limit: None,
                                        selected: 0,
                                        creating_directory: false,
                                        directory_name: TextBuffer::default(),
                                    });
                                } else {
                                    inspector = InspectorState::Input(InputForm::scalar(
                                        FormTarget::Marketplace(market_selected, "source".into()),
                                        "Source",
                                        get(entry, "source").map(string).unwrap_or_default(),
                                    ));
                                }
                            }
                            0 => {
                                let current = get(entry, "type")
                                    .map(string)
                                    .unwrap_or_else(|| "github".into());
                                let options =
                                    vec!["github".into(), "remote".into(), "local".into()];
                                inspector = InspectorState::Choice(ChoiceState {
                                    target: ChoiceTarget::MarketplaceType(market_selected),
                                    selected: options
                                        .iter()
                                        .position(|option| option == &current)
                                        .unwrap_or(0),
                                    options,
                                });
                            }
                            2 | 3 => {
                                let field = if market_property_cursor == 2 {
                                    "ref"
                                } else {
                                    "sparse"
                                };
                                inspector = InspectorState::Input(InputForm::scalar(
                                    FormTarget::Marketplace(market_selected, field.into()),
                                    if field == "ref" { "Ref" } else { "Sparse" },
                                    get(entry, field)
                                        .filter(|value| !value.is_null())
                                        .map(string)
                                        .unwrap_or_default(),
                                ));
                            }
                            4..=6 => {
                                let (field, label) = match market_property_cursor {
                                    4 => ("plugins", "Native plugins"),
                                    5 => ("agentenv", "AgentEnv profiles"),
                                    _ => ("trusted", "Trusted Marketplace"),
                                };
                                inspector =
                                    InspectorState::MarketplaceToggle(MarketplaceToggleState {
                                        marketplace: market_selected,
                                        field: field.into(),
                                        label: label.into(),
                                        enabled: get(entry, field)
                                            .and_then(Value::as_bool)
                                            .unwrap_or(field == "plugins"),
                                    });
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            continue;
        }

        if active_tab == 2 && matches!(inspector, InspectorState::View) {
            let paths = project_path_rows(&yaml);
            path_selected = path_selected.min(paths.len().saturating_sub(1));
            let scope = path_selected.checked_sub(1);
            let skills = path_skill_entries(&yaml, scope);
            let plugins = plugin_options(&infos);
            let selected_profile = profile_catalog.get(path_profile_cursor);
            let (available_hooks, hooks_locked, hook_scope) =
                scoped_hook_rows(&yaml, selected_profile, scope, &choices);
            match key_event.code {
                KeyCode::F(5) | KeyCode::F(6) if path_focus == 2 && path_field_cursor == 6 => {
                    if let Some(index) = project_mcp_entries(&yaml, &plugins, root)
                        .get(path_rule_cursor)
                        .and_then(|entry| entry.project_index)
                    {
                        let count = project_mcp_servers(&yaml).len();
                        let next = if key_event.code == KeyCode::F(6) {
                            (index + 1).min(count.saturating_sub(1))
                        } else {
                            index.saturating_sub(1)
                        };
                        if let Some(servers) = get_mut(&mut yaml, "project")
                            .and_then(|project| get_mut(project, "mcpServers"))
                            .and_then(Value::as_sequence_mut)
                        {
                            servers.swap(index, next);
                            path_rule_cursor = next;
                        }
                    }
                }
                KeyCode::Up | KeyCode::Down
                    if path_focus == 1
                        && path_field_cursor == 5
                        && key_event.modifiers.contains(KeyModifiers::SHIFT) =>
                {
                    instructions.scroll(&current_scope_name(&yaml, scope), key_event);
                }
                KeyCode::Left => {
                    path_focus = path_focus.saturating_sub(1);
                }
                KeyCode::Esc => {
                    if path_focus > 0 {
                        path_focus = path_focus.saturating_sub(1);
                    }
                }
                KeyCode::Up | KeyCode::Down if path_focus == 0 => {
                    if move_selection(
                        &mut path_selected,
                        key_event.code == KeyCode::Down,
                        paths.len(),
                    ) {
                        path_field_cursor = 0;
                        path_profile_cursor = 0;
                        path_plugin_cursor = 0;
                        path_hook_cursor = 0;
                        path_rule_cursor = 0;
                        path_skill_cursor = 0;
                        path_skill_detail_cursor = 0;
                    }
                }
                KeyCode::Up | KeyCode::Down if path_focus == 1 => {
                    if move_scope_selection(
                        &mut path_field_cursor,
                        key_event.code == KeyCode::Down,
                        scope.is_none(),
                    ) {
                        path_profile_cursor = 0;
                        path_plugin_cursor = 0;
                        path_hook_cursor = 0;
                        path_rule_cursor = 0;
                        path_skill_cursor = 0;
                        path_skill_detail_cursor = 0;
                    }
                }
                KeyCode::Up | KeyCode::Down if path_focus == 2 && path_field_cursor == 3 => {
                    if move_selection(
                        &mut path_plugin_cursor,
                        key_event.code == KeyCode::Down,
                        plugins.len(),
                    ) {
                        path_hook_cursor = 0;
                    }
                }
                KeyCode::Up | KeyCode::Down if path_focus == 2 && path_field_cursor == 4 => {
                    move_selection(
                        &mut path_rule_cursor,
                        key_event.code == KeyCode::Down,
                        project_command_rules(&yaml).len(),
                    );
                }
                KeyCode::Up | KeyCode::Down if path_focus == 2 && path_field_cursor == 6 => {
                    move_selection(
                        &mut path_rule_cursor,
                        key_event.code == KeyCode::Down,
                        project_mcp_entries(&yaml, &plugins, root).len(),
                    );
                }
                KeyCode::Char(' ') if path_focus == 2 && path_field_cursor == 3 => {
                    if scope.is_some() {
                        notice =
                            "Plugins are configured globally and inherited by project paths".into();
                    } else if let Some(plugin) = plugins.get(path_plugin_cursor) {
                        toggle_global_plugin(&mut yaml, &plugin.id);
                        notice.clear();
                    }
                }
                KeyCode::Up | KeyCode::Down if path_focus == 2 && path_field_cursor == 1 => {
                    if move_selection(
                        &mut path_profile_cursor,
                        key_event.code == KeyCode::Down,
                        profile_catalog.len(),
                    ) {
                        path_hook_cursor = 0;
                    }
                }
                KeyCode::Up if path_focus == 3 && path_field_cursor == 1 => {
                    path_hook_cursor = path_hook_cursor.saturating_sub(1)
                }
                KeyCode::Down if path_focus == 3 && path_field_cursor == 1 => {
                    path_hook_cursor =
                        (path_hook_cursor + 1).min(available_hooks.len().saturating_sub(1))
                }
                KeyCode::Up if path_focus == 3 && path_field_cursor == 3 => {
                    path_hook_cursor = path_hook_cursor.saturating_sub(1)
                }
                KeyCode::Down if path_focus == 3 && path_field_cursor == 3 => {
                    let count = plugins
                        .get(path_plugin_cursor)
                        .map_or(0, |plugin| plugin.details.hooks.len());
                    path_hook_cursor = (path_hook_cursor + 1).min(count.saturating_sub(1));
                }
                KeyCode::Up | KeyCode::Down if path_focus == 2 && path_field_cursor == 2 => {
                    if move_selection(
                        &mut path_skill_cursor,
                        key_event.code == KeyCode::Down,
                        skills.len(),
                    ) {
                        path_skill_detail_cursor = 0;
                    }
                }
                KeyCode::Up if path_focus == 3 && path_field_cursor == 2 => {
                    path_skill_detail_cursor = path_skill_detail_cursor.saturating_sub(1)
                }
                KeyCode::Down if path_focus == 3 && path_field_cursor == 2 => {
                    let count = skills
                        .get(path_skill_cursor)
                        .map_or(0, |_| SKILL_DETAIL_FIELDS.len());
                    path_skill_detail_cursor =
                        (path_skill_detail_cursor + 1).min(count.saturating_sub(1))
                }
                KeyCode::Enter | KeyCode::Right if path_focus == 0 => path_focus = 1,
                KeyCode::Enter | KeyCode::Right if path_focus == 1 && path_field_cursor == 0 => {
                    if let Some(path_index) = scope {
                        let Some(target_root) = target.as_deref().filter(|path| path.is_dir())
                        else {
                            notice =
                                "Select a target directory before editing project paths".into();
                            continue;
                        };
                        let relative = get(&yaml, "project")
                            .and_then(|project| get(project, "paths"))
                            .and_then(Value::as_sequence)
                            .and_then(|paths| paths.get(path_index))
                            .and_then(|entry| get(entry, "path"))
                            .map(string)
                            .unwrap_or_default();
                        let current = target_root.join(relative);
                        let start = if current.is_dir() {
                            current
                        } else {
                            target_root.to_path_buf()
                        };
                        inspector = InspectorState::Browser(BrowserState {
                            target: BrowserTarget::ProjectPath(path_index),
                            current: start,
                            root_limit: Some(target_root.to_path_buf()),
                            selected: 0,
                            creating_directory: false,
                            directory_name: TextBuffer::default(),
                        });
                    } else {
                        notice = "Global represents the target root and cannot be changed".into();
                    }
                }
                KeyCode::Enter | KeyCode::Right if path_focus == 1 && path_field_cursor == 5 => {
                    if let Err(error) = instructions.start(&current_scope_name(&yaml, scope)) {
                        notice = error.message;
                    }
                }
                KeyCode::Enter | KeyCode::Right if path_focus == 1 && path_field_cursor > 0 => {
                    path_focus = 2
                }
                KeyCode::Enter | KeyCode::Right if path_focus == 2 && path_field_cursor == 6 => {
                    if let Some(index) = project_mcp_entries(&yaml, &plugins, root)
                        .get(path_rule_cursor)
                        .and_then(|entry| entry.project_index)
                    {
                        if let Some(server) = project_mcp_servers(&yaml).get(index).cloned() {
                            mcp_editor = Some(McpEditor::new(Some(index), Some(server), true));
                        }
                    }
                }
                KeyCode::Char(' ') if path_focus == 2 && path_field_cursor == 6 => {
                    let entries = project_mcp_entries(&yaml, &plugins, root);
                    if let Some(entry) = entries
                        .get(path_rule_cursor)
                        .filter(|entry| entry.plugin.is_some())
                    {
                        toggle_plugin_mcp(&mut yaml, entry);
                    } else if let Some(server) = get_mut(&mut yaml, "project")
                        .and_then(|p| get_mut(p, "mcpServers"))
                        .and_then(Value::as_sequence_mut)
                        .and_then(|list| list.get_mut(path_rule_cursor))
                        .and_then(Value::as_mapping_mut)
                    {
                        let enabled = server
                            .get(key("enabled"))
                            .and_then(Value::as_bool)
                            .unwrap_or(true);
                        server.insert(key("enabled"), Value::Bool(!enabled));
                    }
                }
                KeyCode::Enter | KeyCode::Right
                    if path_focus == 2 && path_field_cursor == 4 && scope.is_some() =>
                {
                    notice = "Command rules apply project-wide. Edit them under Global.".into();
                }
                KeyCode::Enter | KeyCode::Right if path_focus == 2 && path_field_cursor == 4 => {
                    if let Some(rule) = project_command_rules(&yaml).get(path_rule_cursor).cloned()
                    {
                        rule_editor =
                            Some(CommandRuleEditor::new(Some(path_rule_cursor), Some(rule)));
                    }
                }
                KeyCode::Enter | KeyCode::Right if path_focus == 2 && path_field_cursor == 1 => {
                    path_focus = 3
                }
                KeyCode::Enter | KeyCode::Right
                    if path_focus == 2
                        && path_field_cursor == 3
                        && plugins
                            .get(path_plugin_cursor)
                            .is_some_and(|plugin| !plugin.details.hooks.is_empty()) =>
                {
                    path_focus = 3
                }
                KeyCode::Enter | KeyCode::Right
                    if path_focus == 2
                        && path_field_cursor == 2
                        && !skills.get(path_skill_cursor).is_some_and(|skill| {
                            skill.inherited || is_marketplace_skill(&yaml, skill)
                        }) =>
                {
                    path_focus = 3
                }
                KeyCode::Enter | KeyCode::Right
                    if path_focus == 2
                        && path_field_cursor == 2
                        && skills
                            .get(path_skill_cursor)
                            .is_some_and(|skill| is_marketplace_skill(&yaml, skill)) =>
                {
                    notice =
                        "Marketplace skills are read-only. Remove with x and add again with a."
                            .into();
                }
                KeyCode::Enter | KeyCode::Right if path_focus == 3 && path_field_cursor == 2 => {
                    if let Some(skill) = skills
                        .get(path_skill_cursor)
                        .filter(|skill| !skill.inherited)
                    {
                        let field = SKILL_DETAIL_FIELDS
                            [path_skill_detail_cursor.min(SKILL_DETAIL_FIELDS.len() - 1)];
                        if field == "sparse" && !skill_supports_sparse(&yaml, skill) {
                            notice = "Sparse is available for GitHub and remote skills.".into();
                            continue;
                        }
                        if field == "type" {
                            let current = skill_list_mut_ref(&yaml, skill.scope)
                                .and_then(|items| items.get(skill.index))
                                .and_then(|entry| get(entry, "type"))
                                .and_then(Value::as_str)
                                .unwrap_or("local");
                            let options = vec![
                                "github".into(),
                                "remote".into(),
                                "local".into(),
                                "marketplace".into(),
                            ];
                            inspector = InspectorState::Choice(ChoiceState {
                                target: ChoiceTarget::SkillType(skill.scope, skill.index),
                                selected: options
                                    .iter()
                                    .position(|option| option == current)
                                    .unwrap_or(0),
                                options,
                            });
                        } else {
                            let value = skill_list_mut_ref(&yaml, skill.scope)
                                .and_then(|items| items.get(skill.index))
                                .and_then(|entry| get(entry, field))
                                .filter(|value| !value.is_null())
                                .map(string)
                                .unwrap_or_default();
                            inspector = InspectorState::Input(InputForm::scalar(
                                FormTarget::PathSkill(skill.scope, skill.index, field.into()),
                                if field == "sparse" {
                                    "Sparse · repository-relative directory"
                                } else {
                                    field
                                },
                                value,
                            ));
                        }
                    }
                }
                KeyCode::F(7) if path_focus == 0 => {
                    let Some(target_root) = target.as_deref().filter(|path| path.is_dir()) else {
                        notice = "Select a target directory before adding a project path".into();
                        continue;
                    };
                    let Some(entries) = get_mut(&mut yaml, "project")
                        .and_then(|project| get_mut(project, "paths"))
                        .and_then(Value::as_sequence_mut)
                    else {
                        continue;
                    };
                    entries.push(template("paths"));
                    let index = entries.len() - 1;
                    path_selected = index + 1;
                    path_field_cursor = 0;
                    path_focus = 1;
                    inspector = InspectorState::Browser(BrowserState {
                        target: BrowserTarget::ProjectPath(index),
                        current: target_root.to_path_buf(),
                        root_limit: Some(target_root.to_path_buf()),
                        selected: 0,
                        creating_directory: false,
                        directory_name: TextBuffer::default(),
                    });
                }
                KeyCode::F(8) if path_focus == 0 && path_selected > 0 => {
                    instructions.discard_scope(&current_scope_name(&yaml, scope));
                    if let Some(paths) = get_mut(&mut yaml, "project")
                        .and_then(|project| get_mut(project, "paths"))
                        .and_then(Value::as_sequence_mut)
                    {
                        paths.remove(path_selected - 1);
                    }
                    path_selected = path_selected.saturating_sub(1);
                    path_focus = 0;
                    configure_profiles = true;
                }
                KeyCode::F(8) if path_focus == 0 && path_selected == 0 => {
                    notice = "The Global scope cannot be removed".into()
                }
                KeyCode::F(7) if path_field_cursor == 2 && path_focus >= 2 => {
                    let Some(entries) = skill_list_mut(&mut yaml, scope) else {
                        continue;
                    };
                    entries.push(template("skills"));
                    let index = entries.len() - 1;
                    path_skill_cursor = path_skill_entries(&yaml, scope).len().saturating_sub(1);
                    path_skill_detail_cursor = 0;
                    path_focus = 3;
                    inspector = InspectorState::Choice(ChoiceState {
                        target: ChoiceTarget::SkillType(scope, index),
                        options: vec![
                            "github".into(),
                            "remote".into(),
                            "local".into(),
                            "marketplace".into(),
                        ],
                        selected: 2,
                    });
                }
                KeyCode::F(7) if path_field_cursor == 4 && path_focus == 2 && scope.is_none() => {
                    rule_editor = Some(CommandRuleEditor::new(None, None));
                }
                KeyCode::F(7) if path_field_cursor == 6 && path_focus == 2 && scope.is_none() => {
                    mcp_editor = Some(McpEditor::new(None, None, true));
                }
                KeyCode::F(8) if path_field_cursor == 6 && path_focus == 2 && scope.is_none() => {
                    if let Some(index) = project_mcp_entries(&yaml, &plugins, root)
                        .get(path_rule_cursor)
                        .and_then(|entry| entry.project_index)
                    {
                        remove_mcp_server(&mut yaml, index);
                        path_rule_cursor = path_rule_cursor.min(
                            project_mcp_entries(&yaml, &plugins, root)
                                .len()
                                .saturating_sub(1),
                        );
                    }
                }
                KeyCode::F(8) if path_field_cursor == 4 && path_focus == 2 && scope.is_none() => {
                    remove_command_rule(&mut yaml, path_rule_cursor);
                    path_rule_cursor =
                        path_rule_cursor.min(project_command_rules(&yaml).len().saturating_sub(1));
                }
                KeyCode::F(8) if path_field_cursor == 2 && path_focus >= 2 => {
                    if let Some(skill) = skills
                        .get(path_skill_cursor)
                        .filter(|skill| !skill.inherited)
                    {
                        if let Some(entries) = skill_list_mut(&mut yaml, skill.scope) {
                            entries.remove(skill.index);
                        }
                        path_skill_cursor = path_skill_cursor
                            .min(path_skill_entries(&yaml, scope).len().saturating_sub(1));
                    }
                }
                KeyCode::Char(' ') if path_focus == 2 && path_field_cursor == 1 => {
                    if let Some(profile) = selected_profile {
                        let scopes = profile_scopes(&yaml, &profile.id);
                        if profile.forced {
                            notice = "This profile is required globally".into();
                        } else if let Some(path_index) = scope {
                            if scopes.contains(&0) {
                                notice =
                                    "This profile is active globally and locked for paths".into();
                            } else {
                                let mut next = scopes;
                                let disabling = next.contains(&(path_index + 1));
                                if disabling {
                                    next.retain(|entry| *entry != path_index + 1);
                                } else {
                                    next.push(path_index + 1);
                                }
                                if disabling {
                                    choices.remove(&(
                                        profile.id.clone(),
                                        current_scope_name(&yaml, scope),
                                    ));
                                }
                                set_profile_scopes(&mut yaml, &profile.id, &next);
                                configure_profiles = true;
                            }
                        } else if scopes.contains(&0) {
                            choices.retain(|(id, _), _| id != &profile.id);
                            set_profile_scopes(&mut yaml, &profile.id, &[]);
                            configure_profiles = true;
                        } else {
                            choices.retain(|(id, scope), _| id != &profile.id || scope == ".");
                            set_profile_scopes(&mut yaml, &profile.id, &[0]);
                            configure_profiles = true;
                        }
                    }
                }
                KeyCode::Char(' ') if path_focus == 3 && path_field_cursor == 1 => {
                    let hook_count = selected_profile.map_or(0, |profile| {
                        profile
                            .hooks
                            .iter()
                            .filter(|(id, _)| scope.is_none() || !id.starts_with("git:"))
                            .count()
                    });
                    if hooks_locked {
                        notice =
                            "Enable this profile in the current scope before changing items".into();
                    } else if let Some(profile) = selected_profile {
                        let key = (profile.id.clone(), hook_scope.clone());
                        if scope.is_none() && path_hook_cursor >= hook_count + profile.rules.len() {
                            if let Some(server) = profile
                                .mcp_servers
                                .get(path_hook_cursor - hook_count - profile.rules.len())
                            {
                                let selection = choices.entry(key).or_insert_with(|| {
                                    crate::profiles::Selection::new(
                                        profile.source.clone(),
                                        profile.id.split('@').next().unwrap_or_default().into(),
                                        hook_scope.clone(),
                                    )
                                });
                                if !selection.mcp_selected(server, profile.trusted) {
                                    let details = vec![
                                        format!("Profile: {}", profile.id),
                                        format!("MCP: {}", server.id),
                                        format!("Type: {:?}", server.transport),
                                        format!(
                                            "Command / URL: {}",
                                            server
                                                .command
                                                .as_ref()
                                                .or(server.url.as_ref())
                                                .map_or("", String::as_str)
                                        ),
                                    ];
                                    if !tui.config_preview(
                                        "Review MCP server",
                                        "MCP",
                                        &details,
                                        "Enter Select · Esc Cancel",
                                    )? {
                                        continue;
                                    }
                                }
                                selection.toggle_mcp(server, profile.trusted);
                                configure_profiles = true;
                            }
                        } else if path_hook_cursor >= hook_count {
                            if let Some(rule) = profile.rules.get(path_hook_cursor - hook_count) {
                                let selection = choices.entry(key).or_insert_with(|| {
                                    crate::profiles::Selection::new(
                                        profile.source.clone(),
                                        profile.id.split('@').next().unwrap_or_default().into(),
                                        hook_scope.clone(),
                                    )
                                });
                                if !selection.rule_selected(rule, profile.trusted) {
                                    let details = vec![
                                        format!("Profile: {}", profile.id),
                                        format!("Command prefix: {}", rule.command),
                                        format!("Decision: {}", decision_label(rule.decision)),
                                        format!(
                                            "Agents: {}",
                                            rule.agents.as_ref().map_or_else(
                                                || "all configured".into(),
                                                |agents| agents.join(", ")
                                            )
                                        ),
                                        format!(
                                            "Justification: {}",
                                            rule.justification.as_deref().unwrap_or("None")
                                        ),
                                        format!("Registration: project root ({hook_scope})"),
                                    ];
                                    if !tui.config_preview(
                                        "Review command rule",
                                        "Command rules",
                                        &details,
                                        "Enter Select · Esc Cancel",
                                    )? {
                                        continue;
                                    }
                                }
                                selection.toggle_rule(rule, profile.trusted);
                                configure_profiles = true;
                                notice.clear();
                            }
                        } else if let Some((id, _)) = profile
                            .hooks
                            .iter()
                            .filter(|(id, _)| scope.is_none() || !id.starts_with("git:"))
                            .nth(path_hook_cursor)
                        {
                            let selection = choices.entry(key).or_insert_with(|| {
                                crate::profiles::Selection::new(
                                    profile.source.clone(),
                                    profile.id.split('@').next().unwrap_or_default().into(),
                                    hook_scope.clone(),
                                )
                            });
                            selection.toggle_hook(id, profile.trusted);
                            configure_profiles = true;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        match key_event.code {
            KeyCode::Esc if column_focus == 0 => {}
            KeyCode::Esc if column_focus == 1 => column_focus = 0,
            KeyCode::Up | KeyCode::Down if column_focus == 0 && active_tab == 0 => {
                let mut next_section = section_index;
                if move_selection(
                    &mut next_section,
                    key_event.code == KeyCode::Down,
                    section_order.len(),
                ) {
                    selected_section = section_order[next_section];
                    field_cursor = 0;
                }
            }
            KeyCode::Up if column_focus == 1 && active_tab == 0 => {
                field_cursor = field_cursor.saturating_sub(1)
            }
            KeyCode::Down if column_focus == 1 && active_tab == 0 => {
                field_cursor = (field_cursor + 1).min(field_rows.len().saturating_sub(1))
            }
            KeyCode::Enter | KeyCode::Right
                if column_focus == 0 && active_tab == 0 && selected_section == 1 =>
            {
                agents.open_at(0);
            }
            KeyCode::Right if column_focus == 0 && active_tab == 0 => {
                column_focus = 1;
                field_cursor = 0;
            }
            KeyCode::Left if column_focus == 1 && active_tab == 0 => column_focus = 0,
            KeyCode::Enter if column_focus == 0 && active_tab == 0 => {
                column_focus = 1;
                field_cursor = 0;
            }
            KeyCode::Enter | KeyCode::Right if column_focus == 1 && active_tab == 0 => {
                notice.clear();
                match selected_section {
                    0 if field_cursor == 3 && !layout_locked => {
                        inspector = InspectorState::Choice(ChoiceState {
                            target: ChoiceTarget::ProjectLayout,
                            options: vec!["Single Repository".into(), "Dual Repository".into()],
                            selected: usize::from(!single_repository(&yaml)),
                        });
                    }
                    0 if field_cursor == 3 => {
                        notice = "Project Layout is fixed after setup. See the manual repository migration procedure.".into();
                    }
                    0 if field_cursor < 3 => {
                        let field = ["id", "name", "version"][field_cursor];
                        let initial = get(&yaml, field).map(string).unwrap_or_default();
                        inspector = InspectorState::Input(InputForm::scalar(
                            FormTarget::Information(field.into()),
                            field,
                            initial,
                        ));
                    }
                    1 => agents.open_at(field_cursor),
                    0 => {}
                    2 => {
                        let count = get(&yaml, "project")
                            .and_then(|project| get(project, "environmentVariables"))
                            .and_then(Value::as_sequence)
                            .map_or(0, Vec::len);
                        if field_cursor >= count {
                            inspector = InspectorState::Input(InputForm::environment(
                                count,
                                String::new(),
                                String::new(),
                            ));
                        } else {
                            let entry = get(&yaml, "project")
                                .and_then(|project| get(project, "environmentVariables"))
                                .and_then(Value::as_sequence)
                                .and_then(|entries| entries.get(field_cursor));
                            inspector = InspectorState::Input(InputForm::environment(
                                field_cursor,
                                entry
                                    .and_then(|value| get(value, "key"))
                                    .map(string)
                                    .unwrap_or_default(),
                                entry
                                    .and_then(|value| get(value, "value"))
                                    .map(string)
                                    .unwrap_or_default(),
                            ));
                        }
                    }
                    3 => match specification_entry(field_cursor, single_repository(&yaml)) {
                        Some(SpecificationEntry::Location) => {
                            inspector = InspectorState::Choice(ChoiceState {
                                target: ChoiceTarget::SpecificationLocation,
                                options: vec!["Config".into(), "Code".into()],
                                selected: usize::from(specification_in_code(&yaml)),
                            });
                        }
                        Some(SpecificationEntry::Framework) => {
                            let framework = specification_framework(&yaml);
                            let options = vec!["None".into(), "openspec".into(), "spec-kit".into()];
                            inspector = InspectorState::Choice(ChoiceState {
                                target: ChoiceTarget::SpecificationFramework,
                                selected: options
                                    .iter()
                                    .position(|option: &String| option == framework)
                                    .unwrap_or(0),
                                options,
                            });
                        }
                        Some(SpecificationEntry::Document(group)) => {
                            let current = get(&yaml, "project")
                                .and_then(|p| get(p, "documentation"))
                                .and_then(|docs| get(docs, group))
                                .and_then(|doc| get(doc, "path"));
                            let owner =
                                match specification_root_for_editor(root, &yaml, target.as_deref())
                                {
                                    Ok(owner) => owner,
                                    Err(error) => {
                                        notice = error.message;
                                        continue;
                                    }
                                };
                            let start = current
                                .and_then(Value::as_str)
                                .and_then(|relative| config::canonical(&owner.join(relative)).ok())
                                .filter(|candidate| {
                                    candidate.is_dir() && config::inside(candidate, &owner)
                                })
                                .unwrap_or_else(|| owner.clone());
                            inspector = InspectorState::Browser(BrowserState {
                                target: BrowserTarget::Specification(group.into()),
                                current: start,
                                root_limit: Some(owner),
                                selected: 0,
                                creating_directory: false,
                                directory_name: TextBuffer::default(),
                            });
                        }
                        None => {}
                    },
                    _ => match field_cursor.min(3) {
                        0 => {
                            let current = get(&yaml, "project")
                                .and_then(|project| get(project, "repository"))
                                .and_then(|repo| get(repo, "type"))
                                .and_then(Value::as_str)
                                .unwrap_or("github");
                            let options = vec!["github".into(), "remote".into(), "local".into()];
                            inspector = InspectorState::Choice(ChoiceState {
                                target: ChoiceTarget::RepositoryType,
                                selected: options
                                    .iter()
                                    .position(|option| option == current)
                                    .unwrap_or(0),
                                options,
                            });
                        }
                        2 if repository_is_local(&yaml) => {
                            notice = "Target directory follows the local repository source".into();
                        }
                        1 | 2 => {
                            let field = if field_cursor == 1 { "source" } else { "ref" };
                            let repository_type = get(&yaml, "project")
                                .and_then(|project| get(project, "repository"))
                                .and_then(|repository| get(repository, "type"))
                                .and_then(Value::as_str)
                                .unwrap_or("github");
                            if field == "source" && repository_type == "local" {
                                let start = target
                                    .clone()
                                    .or_else(|| root.parent().map(Path::to_path_buf))
                                    .unwrap_or_else(|| root.to_path_buf());
                                inspector = InspectorState::Browser(BrowserState {
                                    target: BrowserTarget::RepositorySource,
                                    current: start,
                                    root_limit: None,
                                    selected: 0,
                                    creating_directory: false,
                                    directory_name: TextBuffer::default(),
                                });
                                continue;
                            }
                            let initial = get(&yaml, "project")
                                .and_then(|project| get(project, "repository"))
                                .and_then(|repo| get(repo, field))
                                .filter(|value| !value.is_null())
                                .map(string)
                                .unwrap_or_default();
                            inspector = InspectorState::Input(InputForm::scalar(
                                FormTarget::Repository(field.into()),
                                field,
                                initial,
                            ));
                        }
                        _ => {
                            let start = root.parent().unwrap_or(root).to_path_buf();
                            inspector = InspectorState::Browser(BrowserState {
                                target: BrowserTarget::TargetDirectory,
                                current: start,
                                root_limit: None,
                                selected: 0,
                                creating_directory: false,
                                directory_name: TextBuffer::default(),
                            });
                        }
                    },
                }
            }
            KeyCode::Char(' ') if column_focus == 1 && active_tab == 0 && selected_section == 1 => {
                agents.toggle_at(field_cursor, &mut yaml);
            }
            KeyCode::Char(' ') if column_focus == 1 && active_tab == 0 && selected_section == 3 => {
                if let Some(entry) = specification_entry(field_cursor, single_repository(&yaml)) {
                    toggle_specification_entry(&mut yaml, entry);
                }
            }
            KeyCode::F(7) if column_focus == 1 && active_tab == 0 && selected_section == 2 => {
                let index = get(&yaml, "project")
                    .and_then(|project| get(project, "environmentVariables"))
                    .and_then(Value::as_sequence)
                    .map_or(0, Vec::len);
                inspector = InspectorState::Input(InputForm::environment(
                    index,
                    String::new(),
                    String::new(),
                ));
            }
            KeyCode::F(8) if column_focus == 1 && active_tab == 0 && selected_section == 2 => {
                if let Some(entries) = environment_entries_mut(&mut yaml) {
                    if field_cursor < entries.len() {
                        entries.remove(field_cursor);
                        field_cursor = field_cursor.min(entries.len());
                    }
                }
            }
            _ => {}
        }
    }
}

#[allow(dead_code)]
fn run_previous(root: &Path, initial_target: Option<PathBuf>) -> Result<Option<ConfigResult>> {
    let path = config::project_manifest(root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => default_manifest(root),
        Err(e) => return Err(err(11, format!("Cannot read {}: {e}", path.display()))),
    };
    let mut yaml: Value = config::normalize_manifest(
        serde_yaml::from_str(&text)
            .map_err(|e| err(11, format!("Cannot parse {}: {e}", path.display())))?,
    );
    if let Some(map) = yaml.as_mapping_mut() {
        map.entry(key("version")).or_insert(key("0.1.0"));
        map.entry(key("marketplaces"))
            .or_insert(Value::Sequence(vec![]));
        if let Some(project) = map.get_mut(key("project")).and_then(Value::as_mapping_mut) {
            for field in ["environmentVariables", "plugins", "skills", "paths"] {
                project.entry(key(field)).or_insert(Value::Sequence(vec![]));
            }
            project.entry(key("documentation")).or_insert_with(|| serde_yaml::from_str(
                "arc42: {enabled: false, path: docs/arc42}\nadr: {enabled: false, path: docs/adr}\nproject: {enabled: true, path: docs/project}\n").expect("default documentation"));
            if let Some(spec) = project.get_mut(key("specification")) {
                fill_optional(spec, "specification");
            }
            if let Some(repository) = project.get_mut(key("repository")) {
                fill_optional(repository, "repository");
            }
        }
    }
    let mut tui = Tui::new()?;
    let mut catalogs = CatalogCache::new(root);
    let mut infos = load_marketplace_infos(root, &yaml, &mut catalogs);
    let mut target = initial_target;
    let mut checkout = false;
    let mut configure_profiles = false;
    let mut selected = 0usize;
    let mut focus_right = false;
    let mut right_cursor = 0usize;
    let mut market_focus = 0usize;
    let mut profile_cursor = 0usize;
    let mut artefact_cursor = 0usize;
    let mut last_market_cursor = usize::MAX;
    let sections = SECTIONS;
    let mut notice = String::new();
    loop {
        let page = page_for(selected);
        let visible_sections = page_sections(page);
        let section_labels = visible_sections
            .iter()
            .map(|index| sections[*index].to_owned())
            .collect::<Vec<_>>();
        let section_position = visible_sections
            .iter()
            .position(|index| *index == selected)
            .unwrap_or(0);
        let nav_refs = visible_sections
            .iter()
            .map(|index| sections[*index])
            .collect::<Vec<_>>();
        tui.pin_navigation(&nav_refs, section_position);
        let details = section_details(&yaml, selected, target.as_deref(), &infos);
        let collection = matches!(selected, 2 | 4 | 5 | 7 | 9);
        let mut rows = details.clone();
        if collection {
            rows.push(if selected == 4 {
                "＋ Add marketplace".into()
            } else if selected == 7 {
                "＋ Add project path".into()
            } else {
                "＋ Add entry".into()
            });
        }
        if rows.is_empty() {
            rows.push("No entries".into());
        }
        right_cursor = right_cursor.min(rows.len() - 1);
        if page == 1 {
            if right_cursor != last_market_cursor {
                profile_cursor = 0;
                artefact_cursor = 0;
                last_market_cursor = right_cursor;
            }
            let info = infos.get(right_cursor);
            profile_cursor =
                profile_cursor.min(info.map_or(0, |item| item.profiles.len()).saturating_sub(1));
            artefact_cursor = artefact_cursor.min(
                info.map_or(0, |item| item.plugins.len() + item.skills.len())
                    .saturating_sub(1),
            );
        }
        let summary_status = if !notice.is_empty() {
            notice.clone()
        } else {
            let count = match page {
                1 => get(&yaml, "marketplaces")
                    .and_then(Value::as_sequence)
                    .map_or(0, Vec::len),
                2 => get(&yaml, "project")
                    .and_then(|project| get(project, "paths"))
                    .and_then(Value::as_sequence)
                    .map_or(0, Vec::len),
                3 => match selected {
                    5 => get(&yaml, "plugins")
                        .and_then(Value::as_sequence)
                        .map_or(0, Vec::len),
                    8 => profile_options(&infos, &yaml).len(),
                    _ => skill_locations(&yaml).len(),
                },
                _ => 0,
            };
            match page {
                1 => format!("{count} marketplaces · Unsaved"),
                2 => format!("{count} project paths · Unsaved"),
                3 => format!("{count} entries · Unsaved"),
                _ => "Unsaved".into(),
            }
        };
        tui.draw(|frame| {
            let page_label = format!("{} / 4  ·  {}", page + 1, page_name(page));
            let question = match page {
                0 => "Choose a section to review or edit",
                1 => "Which marketplaces should this project use?",
                2 => "Which project paths belong to this target?",
                _ => "Where should plugins, profiles, and skills be active?",
            };
            let body = tui::shell(
                frame,
                "CONFIG",
                &page_label,
                question,
                if page == 1 && market_focus == 0 {
                    "Tab Pane  ·  ↑↓ Browse  ·  Enter Select  ·  e Edit  ·  a Add  ·  x Remove  ·  g AgentEnv  ·  p Plugins  ·  ←/→ Page"
                } else if page == 1 {
                    "Tab Pane  ·  ↑↓ Scroll  ·  ←/→ Page  ·  f Finish"
                } else if page == 2 {
                    "↑↓ Path  ·  Enter Select  ·  a Add  ·  x Remove  ·  ←/→ Page  ·  f Finish"
                } else if page == 3 && !focus_right {
                    "↑↓ / Tab Switch tab  ·  Enter Select  ·  ←/→ Page  ·  f Finish"
                } else if focus_right && collection {
                    "↑↓ Entry  ·  Enter Select  ·  a Add  ·  x Remove  ·  ← Back  ·  Alt+←/→ Page  ·  f Finish"
                } else if focus_right {
                    "↑↓ Field  ·  Enter Select  ·  Space Toggle  ·  ← Back  ·  Alt+←/→ Page  ·  f Finish"
                } else {
                    "↑↓ Section  ·  Enter Select  ·  ←/→ Page  ·  f Finish  ·  Esc Cancel"
                },
                get(&yaml, "id").map(string).unwrap_or_default().as_str(),
                &summary_status,
            );
            let [left, right] = tui::columns(body);
            match page {
                1 => render_marketplace(
                    frame,
                    left,
                    right,
                    &yaml,
                    &infos,
                    right_cursor,
                    market_focus,
                    profile_cursor,
                    artefact_cursor,
                ),
                2 => {
                    let paths = rows.clone();
                    let active = right_cursor.min(paths.len().saturating_sub(1));
                    let detail = paths.get(active).cloned().unwrap_or_else(|| "No project paths configured".into());
                    tui::config_list(
                        frame,
                        left,
                        "PROJECT PATHS",
                        &paths,
                        active,
                        !focus_right,
                        if focus_right { crate::ui::theme::INSPECTOR_ACCENT } else { tui::TEAL },
                    );
                    tui::config_text(frame, right, "PATH DETAILS", &[detail], crate::ui::theme::INSPECTOR_ACCENT);
                }
                3 => {
                    let top = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([Constraint::Length(3), Constraint::Min(1)])
                        .split(body);
                    let tab_spans = ACTIVATION.iter().enumerate().flat_map(|(i, index)| {
                        let label = format!("  {}  {}  ", i + 1, sections[*index].to_uppercase());
                        let style = if *index == selected {
                            ratatui::style::Style::default().fg(tui::LIME).bg(crate::ui::theme::SELECTED).add_modifier(ratatui::style::Modifier::BOLD)
                        } else {
                            ratatui::style::Style::default().fg(tui::DIM)
                        };
                        [ratatui::text::Span::styled(label, style), ratatui::text::Span::raw("  ")]
                    }).collect::<Vec<_>>();
                    frame.render_widget(ratatui::widgets::Paragraph::new(ratatui::text::Line::from(tab_spans)), top[0]);
                    let [tab_left, tab_right] = tui::config_columns(top[1]);
                    tui::config_list(frame, tab_left, "ACTIVATION AREA", &section_labels, section_position, !focus_right, if focus_right { crate::ui::theme::INSPECTOR_ACCENT } else { tui::TEAL });
                    tui::config_list(frame, tab_right, &sections[selected].to_uppercase(), &rows, right_cursor, focus_right, if focus_right { tui::TEAL } else { crate::ui::theme::INSPECTOR_ACCENT });
                }
                _ => {
                    tui::config_list(frame, left, "SECTIONS", &section_labels, section_position, !focus_right, if focus_right { crate::ui::theme::INSPECTOR_ACCENT } else { tui::TEAL });
                    if selected == 0 {
                        tui::config_information(frame, right, &[
                            ("id", get(&yaml, "id").map(string).unwrap_or_default()),
                            ("name", get(&yaml, "name").map(string).unwrap_or_default()),
                            ("version", get(&yaml, "version").map(string).unwrap_or_default()),
                        ], right_cursor, focus_right, if focus_right { tui::TEAL } else { crate::ui::theme::INSPECTOR_ACCENT });
                    } else {
                        tui::config_list(frame, right, &sections[selected].to_uppercase(), &rows, right_cursor, focus_right, if focus_right { tui::TEAL } else { crate::ui::theme::INSPECTOR_ACCENT });
                    }
                }
            }
        })?;
        let key_event = tui.key()?;
        if key_event.code == KeyCode::Null {
            continue;
        }
        if key_event.modifiers.contains(KeyModifiers::ALT)
            && matches!(key_event.code, KeyCode::Left | KeyCode::Right)
        {
            let current_page = page_for(selected);
            let next_page = if key_event.code == KeyCode::Right {
                (current_page + 1) % 4
            } else {
                (current_page + 3) % 4
            };
            selected = first_section(next_page);
            focus_right = false;
            right_cursor = 0;
            continue;
        }
        if key_event.code == KeyCode::PageDown || key_event.code == KeyCode::PageUp {
            let current_page = page_for(selected);
            let next_page = if key_event.code == KeyCode::PageDown {
                (current_page + 1) % 4
            } else {
                (current_page + 3) % 4
            };
            selected = first_section(next_page);
            focus_right = false;
            right_cursor = 0;
            continue;
        }
        match key_event.code {
            KeyCode::Tab if page == 1 => market_focus = (market_focus + 1) % 3,
            KeyCode::BackTab if page == 1 => {
                market_focus = (market_focus + 2) % 3;
            }
            KeyCode::Tab if page == 3 && !focus_right => {
                selected = ACTIVATION[(section_position + 1) % ACTIVATION.len()];
                right_cursor = 0;
            }
            KeyCode::BackTab if page == 3 && !focus_right => {
                selected = ACTIVATION[(section_position + ACTIVATION.len() - 1) % ACTIVATION.len()];
                right_cursor = 0;
            }
            KeyCode::Left if !focus_right => {
                selected = first_section((page + 3) % 4);
                right_cursor = 0;
            }
            KeyCode::Right if !focus_right => {
                selected = first_section((page + 1) % 4);
                right_cursor = 0;
            }
            KeyCode::Up if focus_right => right_cursor = right_cursor.saturating_sub(1),
            KeyCode::Down if focus_right => right_cursor = (right_cursor + 1).min(rows.len() - 1),
            KeyCode::Up if page == 1 && market_focus == 0 => {
                right_cursor = right_cursor.saturating_sub(1)
            }
            KeyCode::Down if page == 1 && market_focus == 0 => {
                right_cursor = (right_cursor + 1).min(rows.len() - 1)
            }
            KeyCode::Up if page == 1 && market_focus == 1 => {
                profile_cursor = profile_cursor.saturating_sub(1)
            }
            KeyCode::Down if page == 1 && market_focus == 1 => {
                let count = infos
                    .get(right_cursor)
                    .map_or(0, |info| info.profiles.len());
                profile_cursor = (profile_cursor + 1).min(count.saturating_sub(1));
            }
            KeyCode::Up if page == 1 && market_focus == 2 => {
                artefact_cursor = artefact_cursor.saturating_sub(1)
            }
            KeyCode::Down if page == 1 && market_focus == 2 => {
                let count = infos
                    .get(right_cursor)
                    .map_or(0, |info| info.plugins.len() + info.skills.len());
                artefact_cursor = (artefact_cursor + 1).min(count.saturating_sub(1));
            }
            KeyCode::Up if page == 2 => right_cursor = right_cursor.saturating_sub(1),
            KeyCode::Down if page == 2 => right_cursor = (right_cursor + 1).min(rows.len() - 1),
            KeyCode::Up => {
                selected = visible_sections[section_position.saturating_sub(1)];
                right_cursor = 0;
            }
            KeyCode::Down => {
                selected = visible_sections[(section_position + 1).min(visible_sections.len() - 1)];
                right_cursor = 0;
            }
            KeyCode::Left | KeyCode::Esc if focus_right => focus_right = false,
            KeyCode::Esc => return Ok(None),
            KeyCode::F(7) if collection && (page != 1 || market_focus == 0) => {
                if selected == 4 {
                    if let Some(seq) =
                        section_mut(&mut yaml, selected).and_then(Value::as_sequence_mut)
                    {
                        seq.push(template("marketplaces"));
                        right_cursor = seq.len() - 1;
                        if let Some(entry) = seq.get_mut(right_cursor) {
                            edit_node(&mut tui, entry, "marketplaces", root, target.as_deref(), 0)?;
                        }
                    }
                    infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                    continue;
                }
                if selected == 7 {
                    if let Some(seq) =
                        section_mut(&mut yaml, selected).and_then(Value::as_sequence_mut)
                    {
                        seq.push(template("paths"));
                        right_cursor = seq.len() - 1;
                        if let Some(entry) = seq.get_mut(right_cursor) {
                            edit_node(&mut tui, entry, "paths", root, target.as_deref(), 0)?;
                        }
                    }
                    continue;
                }
                if selected == 9 {
                    right_cursor = skill_locations(&yaml).len();
                    edit_skill_entry(&mut tui, &mut yaml, right_cursor, root, target.as_deref())?;
                    continue;
                }
                if let Some(seq) = section_mut(&mut yaml, selected).and_then(Value::as_sequence_mut)
                {
                    let kind = match selected {
                        2 => "environmentVariables",
                        4 => "marketplaces",
                        5 => "plugins",
                        7 => "paths",
                        _ => "skills",
                    };
                    seq.push(template(kind));
                    right_cursor = seq.len() - 1;
                    if selected == 4 {
                        infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                    }
                }
            }
            KeyCode::F(8) if collection && (page != 1 || market_focus == 0) => {
                if selected == 9 {
                    let locations = skill_locations(&yaml);
                    if let Some((scope, index, _)) = locations.get(right_cursor) {
                        if let Some(list) = skill_list_mut(&mut yaml, *scope) {
                            list.remove(*index);
                        }
                        right_cursor = right_cursor.min(skill_locations(&yaml).len());
                    }
                    continue;
                }
                if let Some(seq) = section_mut(&mut yaml, selected).and_then(Value::as_sequence_mut)
                {
                    if right_cursor < seq.len() {
                        seq.remove(right_cursor);
                        right_cursor = right_cursor.min(seq.len());
                    }
                    if selected == 4 {
                        infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                    }
                }
            }
            KeyCode::Char('e') if selected == 4 && market_focus == 0 => {
                if let Some(entry) = section_mut(&mut yaml, selected)
                    .and_then(Value::as_sequence_mut)
                    .and_then(|items| items.get_mut(right_cursor))
                {
                    edit_node(&mut tui, entry, "marketplaces", root, target.as_deref(), 0)?;
                    infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                }
            }
            KeyCode::Char('f') => {
                let choice = tui.confirm(
                    "CONFIG",
                    "Save project.yaml and apply it to the target?",
                    &["Save and apply", "Save only", "Continue editing"],
                )?;
                if let Some(choice @ (0 | 1)) = choice {
                    let serialized = serialize_project_config(&yaml, &infos)?;
                    if let Err(error) = config::validate_text(root, &serialized) {
                        let _ = tui.confirm("CONFIG", &error.message, &["Continue editing"])?;
                        notice = error.message;
                        continue;
                    }
                    if choice == 0 && target.is_none() {
                        selected = 6;
                        right_cursor = 3;
                        notice = "Select a target directory before applying".into();
                        continue;
                    }
                    return Ok(Some(ConfigResult {
                        prepared_sources: None,
                        agent_files: Vec::new(),
                        yaml: serialized,
                        target,
                        apply: choice == 0,
                        resume_tab: None,
                        checkout,
                        configure_profiles,
                        profile_hooks: Vec::new(),
                        removed_profile_hooks: Vec::new(),
                    }));
                }
            }
            KeyCode::Enter if page == 1 => {
                if market_focus == 0 {
                    if let Some(seq) =
                        section_mut(&mut yaml, selected).and_then(Value::as_sequence_mut)
                    {
                        if right_cursor >= seq.len() {
                            seq.push(template("marketplaces"));
                            right_cursor = seq.len() - 1;
                        }
                        if let Some(entry) = seq.get_mut(right_cursor) {
                            edit_node(&mut tui, entry, "marketplaces", root, target.as_deref(), 0)?;
                        }
                        infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                    }
                }
            }
            KeyCode::Enter if page == 2 => {
                if let Some(seq) = section_mut(&mut yaml, selected).and_then(Value::as_sequence_mut)
                {
                    if right_cursor >= seq.len() {
                        seq.push(template("paths"));
                        right_cursor = seq.len() - 1;
                    }
                    if let Some(entry) = seq.get_mut(right_cursor) {
                        edit_node(&mut tui, entry, "paths", root, target.as_deref(), 0)?;
                    }
                }
            }
            KeyCode::Char('g') if page == 1 && market_focus == 0 => {
                if let Some(entry) = section_mut(&mut yaml, selected)
                    .and_then(Value::as_sequence_mut)
                    .and_then(|items| items.get_mut(right_cursor))
                {
                    let value = get(entry, "agentenv")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if let Some(map) = entry.as_mapping_mut() {
                        map.insert(key("agentenv"), Value::Bool(!value));
                    }
                    configure_profiles = true;
                }
            }
            KeyCode::Char('t') if page == 1 && market_focus == 0 => {
                if let Some(entry) = section_mut(&mut yaml, selected)
                    .and_then(Value::as_sequence_mut)
                    .and_then(|items| items.get_mut(right_cursor))
                {
                    let value = get(entry, "trusted")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if let Some(map) = entry.as_mapping_mut() {
                        map.insert(key("trusted"), Value::Bool(!value));
                    }
                    configure_profiles = true;
                }
            }
            KeyCode::Char('p') if page == 1 && market_focus == 0 => {
                if let Some(entry) = section_mut(&mut yaml, selected)
                    .and_then(Value::as_sequence_mut)
                    .and_then(|items| items.get_mut(right_cursor))
                {
                    let value = get(entry, "plugins")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);
                    if let Some(map) = entry.as_mapping_mut() {
                        map.insert(key("plugins"), Value::Bool(!value));
                    }
                }
            }
            KeyCode::Enter | KeyCode::Right if !focus_right => {
                focus_right = true;
                right_cursor = 0;
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') if focus_right => {
                notice.clear();
                match selected {
                    0 => {
                        let fields = ["id", "name", "version"].map(str::to_owned);
                        if let Some(value) = get_mut(&mut yaml, &fields[right_cursor]) {
                            edit_scalar(
                                &mut tui,
                                value,
                                "information",
                                &fields[right_cursor],
                                &fields,
                                right_cursor,
                                root,
                                target.as_deref(),
                                None,
                            )?;
                        }
                    }
                    1 => {
                        if let Some(value) = get_mut(&mut yaml, "agents") {
                            edit_node(&mut tui, value, "agents", root, target.as_deref(), 0)?;
                        }
                    }
                    3 => {
                        let fields = specification_fields();
                        let context = match right_cursor {
                            0 | 1 => "arc42",
                            2 | 3 => "adr",
                            4 | 5 => "project",
                            _ => "specification",
                        };
                        let field = if right_cursor == 7 {
                            "type"
                        } else if right_cursor.is_multiple_of(2) {
                            "enabled"
                        } else {
                            "path"
                        };
                        if let Some(value) = specification_field_mut(&mut yaml, right_cursor) {
                            edit_scalar(
                                &mut tui,
                                value,
                                context,
                                field,
                                &fields,
                                right_cursor,
                                root,
                                target.as_deref(),
                                None,
                            )?;
                        }
                        if right_cursor == 7 {
                            let system = get(&yaml, "project")
                                .and_then(|p| get(p, "specification"))
                                .and_then(|s| get(s, "type"))
                                .and_then(Value::as_str)
                                .unwrap_or("openspec");
                            let path = if system == "speckit" {
                                ".specify"
                            } else {
                                "openspec"
                            };
                            fs::create_dir_all(root.join(path)).map_err(|e| {
                                err(11, format!("Cannot create specification directory: {e}"))
                            })?;
                            if let Some(spec) = get_mut(&mut yaml, "project")
                                .and_then(|p| get_mut(p, "specification"))
                            {
                                spec.as_mapping_mut()
                                    .expect("specification")
                                    .insert(key("path"), key(path));
                            }
                        }
                    }
                    6 => {
                        let repo = section_mut(&mut yaml, 6).expect("repository");
                        fill_optional(repo, "repository");
                        let map_len = repo.as_mapping().map(Mapping::len).unwrap_or(0);
                        if right_cursor >= map_len {
                            let start = target
                                .as_deref()
                                .filter(|p| p.is_dir())
                                .or_else(|| root.parent())
                                .unwrap_or(root);
                            if let Some(chosen) = tui.browse(start, "Select target directory")? {
                                target = Some(chosen);
                                checkout |= prepare_checkout(&mut tui, root, &yaml, &mut target)?;
                            }
                        } else {
                            let map = repo.as_mapping_mut().expect("repository fields");
                            let fields = labels(map);
                            let field = fields[right_cursor].clone();
                            let kind = map
                                .get(key("type"))
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            let value = map.get_mut(key(&field)).expect("field");
                            edit_scalar(
                                &mut tui,
                                value,
                                "repository",
                                &field,
                                &fields,
                                right_cursor,
                                root,
                                target.as_deref(),
                                kind.as_deref(),
                            )?;
                            if matches!(field.as_str(), "type" | "source" | "ref")
                                && target.is_some()
                            {
                                checkout |= prepare_checkout(&mut tui, root, &yaml, &mut target)?;
                            }
                        }
                    }
                    8 => {
                        let options = profile_options(&infos, &yaml);
                        if let Some(profile) =
                            options.get(right_cursor).filter(|profile| !profile.forced)
                        {
                            let levels = path_choices(&yaml);
                            let checked = profile_scopes(&yaml, &profile.id);
                            if let Some(mut choice) = tui.select_field(
                                "CONFIG",
                                std::slice::from_ref(&profile.name),
                                0,
                                &levels,
                                0,
                                true,
                                &checked,
                            )? {
                                if choice.contains(&0) {
                                    choice = vec![0];
                                }
                                set_profile_scopes(&mut yaml, &profile.id, &choice);
                                configure_profiles = true;
                            }
                        }
                    }
                    9 => {
                        edit_skill_entry(
                            &mut tui,
                            &mut yaml,
                            right_cursor,
                            root,
                            target.as_deref(),
                        )?;
                    }
                    _ => {
                        let kind = match selected {
                            2 => "environmentVariables",
                            4 => "marketplaces",
                            5 => "plugins",
                            7 => "paths",
                            _ => "paths",
                        };
                        if let Some(seq) =
                            section_mut(&mut yaml, selected).and_then(Value::as_sequence_mut)
                        {
                            if right_cursor >= seq.len() {
                                seq.push(template(kind));
                                right_cursor = seq.len() - 1;
                            }
                            if let Some(entry) = seq.get_mut(right_cursor) {
                                if selected == 5 {
                                    edit_plugin(&mut tui, entry, &infos)?;
                                } else {
                                    edit_node(&mut tui, entry, kind, root, target.as_deref(), 0)?;
                                }
                            }
                        }
                        if selected == 4 {
                            infos = load_marketplace_infos(root, &yaml, &mut catalogs);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod global_plugin_tests {
    use super::*;

    #[test]
    fn lists_plugins_from_all_marketplaces_with_native_selectors() {
        let infos = vec![
            MarketplaceInfo {
                name: Some("first".into()),
                plugins: vec![("lint".into(), "Lint".into())],
                ..Default::default()
            },
            MarketplaceInfo {
                name: Some("second".into()),
                plugins: vec![("lint".into(), "Lint".into())],
                ..Default::default()
            },
        ];
        let options = plugin_options(&infos);
        assert_eq!(
            options.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["lint@first", "lint@second"]
        );
    }

    #[test]
    fn toggles_global_plugins_without_changing_other_entries() {
        let mut yaml: Value = serde_yaml::from_str(
            "project:\n  plugins:\n    - id: existing@market\n      version: '1.0'\n      agents: [codex]\n"
        ).unwrap();
        toggle_global_plugin(&mut yaml, "new@market");
        assert!(plugin_active(&yaml, "new@market"));
        assert!(plugin_active(&yaml, "existing@market"));
        toggle_global_plugin(&mut yaml, "new@market");
        assert!(!plugin_active(&yaml, "new@market"));
        let existing = get(&yaml, "project")
            .and_then(|p| get(p, "plugins"))
            .and_then(Value::as_sequence)
            .unwrap()
            .first()
            .unwrap();
        assert_eq!(
            get(existing, "version").and_then(Value::as_str),
            Some("1.0")
        );
    }
}

#[cfg(test)]
mod skill_display_tests {
    use super::*;

    #[test]
    fn git_skill_sparse_field_round_trips_in_editor() {
        let mut yaml: Value = serde_yaml::from_str(
            "project:\n  skills:\n    - type: github\n      source: acme/skills\n      name: review\n",
        )
        .unwrap();
        let skill = &path_skill_entries(&yaml, None)[0];
        assert!(skill_supports_sparse(&yaml, skill));
        let form = InputForm::scalar(
            FormTarget::PathSkill(None, 0, "sparse".into()),
            "Sparse",
            "skills/review".into(),
        );
        apply_form(&mut yaml, &form);
        let saved = serde_yaml::to_string(&yaml).unwrap();
        let mut restored: Value = serde_yaml::from_str(&saved).unwrap();
        let skill = &path_skill_entries(&restored, None)[0];
        assert!(skill_detail_rows(&restored, skill)[3].contains("skills/review"));
        let clear = InputForm::scalar(
            FormTarget::PathSkill(None, 0, "sparse".into()),
            "Sparse",
            String::new(),
        );
        apply_form(&mut restored, &clear);
        let entry = skill_list_mut_ref(&restored, None)
            .unwrap()
            .first()
            .unwrap();
        assert!(get(entry, "sparse").is_none());
        assert_eq!(
            get(entry, "source").and_then(Value::as_str),
            Some("acme/skills")
        );
        let skill = &path_skill_entries(&restored, None)[0];
        assert!(skill_detail_rows(&restored, skill)[3].ends_with('-'));
    }

    #[test]
    fn skill_details_always_show_ref_and_sparse() {
        let yaml: Value = serde_yaml::from_str(
            "project:\n  skills:\n    - {type: local, source: skills, name: local}\n    - {type: github, source: acme/skills, ref: main, sparse: skills/review, name: review}\n    - {type: remote, source: 'https://example.com/skills.git', ref: '', sparse: null, name: remote}\n    - {type: marketplace, source: catalog, name: catalog-skill}\n",
        )
        .unwrap();
        let skills = path_skill_entries(&yaml, None);
        for (index, skill) in skills.iter().enumerate() {
            let rows = skill_detail_rows(&yaml, skill);
            assert_eq!(rows.len(), 5);
            assert!(rows[2].starts_with("Ref "));
            assert!(rows[3].starts_with("Sparse "));
            assert!(rows[4].starts_with("Name "));
            assert_eq!(skill_supports_sparse(&yaml, skill), matches!(index, 1 | 2));
            if index == 1 {
                assert!(rows[2].ends_with("main"));
                assert!(rows[3].ends_with("skills/review"));
            } else {
                assert!(rows[2].ends_with('-'));
                assert!(rows[3].ends_with('-'));
            }
        }
    }

    #[test]
    fn marketplace_sparse_keeps_full_catalog_metadata() {
        let root = tempfile::tempdir().unwrap();
        let yaml: Value = serde_yaml::from_str(
            "marketplaces:\n  - {type: github, source: acme/catalog, sparse: plugins}\n",
        )
        .unwrap();
        let source = indexable_source(&yaml["marketplaces"][0]).unwrap();
        assert!(source.sparse.is_none());
        let mut cache = CatalogCache::new(root.path());
        cache
            .refresh(&BTreeSet::from([source]), |_| {
                Ok(MarketplaceInfo {
                    name: Some("catalog".into()),
                    status: "Ready".into(),
                    ..Default::default()
                })
            })
            .unwrap();
        assert_eq!(
            load_marketplace_infos(root.path(), &yaml, &mut cache)[0]
                .name
                .as_deref(),
            Some("catalog")
        );
    }

    #[test]
    fn local_skill_details_use_frontmatter_description() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("skills/review");
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("SKILL.md"),
            "---\nname: review\ndescription: >\n  Review changes\n  carefully.\n---\n",
        )
        .unwrap();
        let yaml: Value = serde_yaml::from_str(
            "project:\n  skills:\n    - type: local\n      source: skills\n      name: review\n",
        )
        .unwrap();
        let skill = &path_skill_entries(&yaml, None)[0];
        let description = selected_skill_description(
            &yaml,
            skill,
            root.path(),
            &[],
            &mut BTreeMap::new(),
            &mut CatalogCache::new(root.path()),
            &BTreeMap::new(),
        );
        assert_eq!(description.as_deref(), Some("Review changes carefully.\n"));
        let rows = skill_detail_rows(&yaml, skill);
        assert!(rows[2].ends_with('-'));
    }

    #[test]
    fn shortens_source_by_characters() {
        assert_eq!(shorten_source("short"), "short");
        let source = "ä".repeat(26);
        let shortened = shorten_source(&source);
        assert_eq!(shortened.chars().count(), 25);
        assert!(shortened.ends_with('…'));
    }

    #[test]
    fn global_skills_are_read_only_in_path_scope() {
        let yaml: Value = serde_yaml::from_str(
            "project:\n  skills: [{name: global}]\n  paths: [{path: src, skills: [{name: local}]}]\n"
        ).unwrap();
        let skills = path_skill_entries(&yaml, Some(0));
        assert_eq!(skills.len(), 2);
        assert!(skills[0].inherited);
        assert!(!skills[1].inherited);
        assert_eq!(skills[1].scope, Some(0));
    }
}

#[cfg(test)]
mod menu_navigation_tests {
    use super::move_selection;

    #[test]
    fn reports_only_actual_menu_changes() {
        let mut selected = 0;
        assert!(!move_selection(&mut selected, false, 3));
        assert!(move_selection(&mut selected, true, 3));
        assert_eq!(selected, 1);
        assert!(move_selection(&mut selected, true, 3));
        assert!(!move_selection(&mut selected, true, 3));
        assert!(move_selection(&mut selected, false, 3));
        assert_eq!(selected, 1);
    }

    #[test]
    fn empty_menu_stays_at_first_position() {
        let mut selected = 0;
        assert!(!move_selection(&mut selected, true, 0));
        assert_eq!(selected, 0);
    }
}

#[cfg(test)]
mod scope_menu_tests {
    use super::TreeRow;
    use super::{move_scope_selection, scope_fields};

    #[test]
    fn only_selected_path_expands_and_collapses_on_return() {
        let yaml =
            serde_yaml::from_str("project:\n  paths:\n    - path: frontend\n    - path: backend\n")
                .unwrap();
        let (rows, selected) = super::path_navigation_rows(&yaml, 1, 1, true);
        assert!(!rows.iter().any(|row| row.label() == "Path Settings"));
        assert_eq!(rows[selected], TreeRow::branch("Profiles", &[], false));
        assert!(rows
            .iter()
            .any(|row| row == &TreeRow::branch("Skills", &[], true)));
        assert!(rows
            .iter()
            .any(|row| row == &TreeRow::Expanded("frontend/".into())));

        let (global_rows, _) = super::path_navigation_rows(&yaml, 0, 3, true);
        assert!(global_rows
            .iter()
            .any(|row| row == &TreeRow::branch("Plugins", &[], false)));
        assert!(global_rows
            .iter()
            .any(|row| row == &TreeRow::branch("Skills", &[], true)));

        let (rows, selected) = super::path_navigation_rows(&yaml, 1, 0, false);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[selected], TreeRow::Root("frontend/".into()));

        let (rows, selected) = super::path_navigation_rows(&yaml, 2, 0, true);
        assert!(rows[selected].label().contains("Relative Path"));
        assert!(rows
            .iter()
            .any(|row| row == &TreeRow::Expanded("backend/".into())));
        assert!(!rows
            .iter()
            .any(|row| row == &TreeRow::Expanded("frontend/".into())));
    }

    #[test]
    fn command_rules_and_plugins_are_global_and_follow_relative_path() {
        let mut selected = 0;
        assert!(move_scope_selection(&mut selected, true, true));
        assert_eq!(selected, 5);
        assert!(move_scope_selection(&mut selected, true, true));
        assert_eq!(selected, 4);
        assert!(move_scope_selection(&mut selected, true, true));
        assert_eq!(selected, 3);
        assert!(move_scope_selection(&mut selected, true, true));
        assert_eq!(selected, 6);
        assert!(move_scope_selection(&mut selected, true, true));
        assert_eq!(selected, 1);
        assert!(scope_fields(false).iter().all(|(id, _)| *id != 3));
        selected = 0;
        assert!(move_scope_selection(&mut selected, true, false));
        assert_eq!(selected, 5);
        assert!(move_scope_selection(&mut selected, true, false));
        assert_eq!(selected, 4);
        assert!(move_scope_selection(&mut selected, true, false));
        assert_eq!(selected, 1);
    }
}

#[cfg(test)]
mod command_rule_view_tests {
    use super::*;

    #[test]
    fn remote_marketplace_labels_and_profile_selectors_hide_credentials() {
        let source = "https://alice:password@host/team/repo.git?token=hidden";
        assert_eq!(marketplace_source_label(source), "https://host/…");
        let info = MarketplaceInfo {
            signature: format!("remote|{source}||"),
            profiles: vec![("review".into(), "Review".into(), "general".into(), false)],
            ..Default::default()
        };
        let profiles = profile_options(&[info], &Value::Null);
        assert_eq!(profiles[0].id, "review@repo");
        assert_eq!(profiles[0].market, "https://host/…");
    }

    #[test]
    fn profile_rule_choices_are_scoped_and_source_bound() {
        let rule: CommandRule =
            serde_yaml::from_str("command: git commit *\ndecision: deny").unwrap();
        let info = MarketplaceInfo {
            signature: "local|../market|||".into(),
            profiles: vec![(
                "contributor".into(),
                "Contributor".into(),
                "general".into(),
                false,
            )],
            profile_rules: [("contributor".into(), vec![rule.clone()])]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        let yaml: Value = serde_yaml::from_str(
            "project:\n  profiles: [{id: contributor@market}]\n  paths: [{path: frontend}]",
        )
        .unwrap();
        let profiles = profile_options(&[info], &yaml);
        let mut choices = ProfileChoices::new();
        prepare_profile_choices(&yaml, &profiles, &mut choices);
        let (rows, _, _) = scoped_hook_rows(&yaml, profiles.first(), None, &choices);
        assert!(!rows[0].0 && !rows[0].1);
        choices
            .get_mut(&("contributor@market".into(), ".".into()))
            .unwrap()
            .toggle_rule(&rule, false);
        let (rows, _, _) = scoped_hook_rows(&yaml, profiles.first(), Some(0), &choices);
        assert!(rows[0].0 && rows[0].1);
        choices.clear();
        let (rows, _, _) = scoped_hook_rows(&yaml, profiles.first(), None, &choices);
        assert!(!rows[0].0);
    }
}

#[cfg(test)]
mod project_settings_form_tests {
    use super::*;

    #[test]
    fn specification_rows_route_to_their_own_actions_in_both_layouts() {
        for single in [false, true] {
            let offset = usize::from(!single);
            if !single {
                assert_eq!(
                    specification_entry(0, single),
                    Some(SpecificationEntry::Location)
                );
            }
            for (index, group) in ["arc42", "adr", "project"].into_iter().enumerate() {
                assert_eq!(
                    specification_entry(index + offset, single),
                    Some(SpecificationEntry::Document(group))
                );
            }
            assert_eq!(
                specification_entry(3 + offset, single),
                Some(SpecificationEntry::Framework)
            );
            assert_eq!(specification_entry(4 + offset, single), None);
        }
    }

    #[test]
    fn project_and_framework_toggles_are_independent() {
        let mut yaml: Value = serde_yaml::from_str(
            "project:\n  documentation:\n    project: {enabled: true, path: docs/project}\n  specification: {enabled: true, type: openspec}\n",
        ).unwrap();
        toggle_specification_entry(&mut yaml, SpecificationEntry::Document("project"));
        assert_eq!(
            yaml["project"]["documentation"]["project"]["enabled"].as_bool(),
            Some(false)
        );
        assert_eq!(
            yaml["project"]["specification"]["enabled"].as_bool(),
            Some(true)
        );
        toggle_specification_entry(&mut yaml, SpecificationEntry::Framework);
        assert_eq!(
            yaml["project"]["specification"]["enabled"].as_bool(),
            Some(false)
        );
    }

    #[test]
    fn portable_relative_paths_preserve_components_and_parent_segments() {
        let path = Path::new("..").join("Ordner ä").join("api");
        assert_eq!(portable_relative_path(&path), "../Ordner ä/api");
        assert_eq!(portable_relative_path(Path::new(".")), ".");
        assert_eq!(portable_relative_path(Path::new("")), "");
    }

    #[cfg(windows)]
    #[test]
    fn windows_relative_paths_use_forward_slashes() {
        assert_eq!(
            portable_relative_path(Path::new(r"src\api\v1")),
            "src/api/v1"
        );
        assert_eq!(portable_relative_path(Path::new(r"..\market")), "../market");
    }

    #[test]
    fn relative_and_bounded_directories_handle_roots_siblings_and_missing_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        let nested = root.join("src").join("api");
        let sibling = temp.path().join("repo-other");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&sibling).unwrap();

        assert_eq!(
            portable_relative_path(&relative_directory(&root, &root).unwrap()),
            "."
        );
        assert_eq!(
            portable_relative_path(&relative_directory(&root, &nested).unwrap()),
            "src/api"
        );
        assert_eq!(
            portable_relative_path(&relative_directory(&root, &sibling).unwrap()),
            "../repo-other"
        );
        assert!(bounded_directory(&root, &root)
            .unwrap()
            .as_os_str()
            .is_empty());
        assert_eq!(
            portable_relative_path(&bounded_directory(&root, &nested).unwrap()),
            "src/api"
        );
        assert!(bounded_directory(&root, &sibling).is_none());
        assert!(bounded_directory(&root, &root.join("missing")).is_none());
        assert!(relative_directory(&root, &root.join("missing")).is_none());
    }

    #[test]
    fn forms_show_values_next_to_settings() {
        let yaml: Value = serde_yaml::from_str(
            "id: demo\nproject:\n  repository: {type: github, source: org/repo}\n  environmentVariables: [{key: MODE, value: dev}]\n  documentation:\n    arc42: {enabled: true, path: docs/arc42}\n    adr: {enabled: false, path: docs/adr}\n  specification: {enabled: true, type: openspec}\n",
        )
        .unwrap();
        let repository = project_settings_form_rows(&yaml, 4, Some(Path::new("/repo")));
        assert!(repository[1].contains("org/repo"));
        assert!(repository[2].ends_with('-'));
        assert!(repository[3].is_empty());
        assert!(repository[4].contains(
            &resolved_target_location(Some(Path::new("/repo")))
                .unwrap()
                .display()
                .to_string()
        ));
        let environment = project_settings_form_rows(&yaml, 2, None);
        assert!(environment[0].contains("MODE"));
        assert!(environment[0].contains("dev"));
        let specification = project_settings_form_rows(&yaml, 3, None);
        assert!(specification[0].contains("Config"));
        assert!(specification[1].contains("docs/arc42"));
        assert!(specification[2].contains("docs/adr"));
        assert!(specification[3].contains("docs/project"));
        assert!(specification[4].contains("openspec"));
    }

    #[test]
    fn specification_choices_have_fixed_display_paths_and_round_trip() {
        let root = tempfile::tempdir().unwrap();
        let mut yaml: Value = serde_yaml::from_str(
            "apiVersion: uae@v2\nid: demo\nname: Demo\nversion: 0.1.0\nprojectLayout: single\nagents: [codex]\nproject:\n  specification: {enabled: true, type: openspec, path: openspec}\n  documentation:\n    arc42: {enabled: true, path: docs/architecture}\n    adr: {enabled: false, path: docs/decisions}\n",
        ).unwrap();
        for (framework, display_path, system, internal_path) in [
            (
                "openspec",
                "openspec",
                config::SpecSystem::Openspec,
                "openspec",
            ),
            ("spec-kit", "specs", config::SpecSystem::Speckit, ".specify"),
            ("None", "—", config::SpecSystem::Openspec, "openspec"),
        ] {
            set_specification_framework(&mut yaml, framework);
            assert_eq!(specification_framework(&yaml), framework);
            let rows = specification_table_rows(&yaml);
            assert_eq!(rows[0][1], "docs/architecture");
            assert_eq!(rows[1][1], "docs/decisions");
            assert_eq!(rows[2][1], "docs/project");
            assert_eq!(rows[3][1], display_path);
            let text = serialize_project_config(&yaml, &[]).unwrap();
            let parsed = config::validate_text(root.path(), &text).unwrap();
            let spec = &parsed.manifest.project.specification;
            assert_eq!(spec.system, system);
            assert_eq!(spec.path, internal_path);
            assert_eq!(spec.enabled, framework != "None");
            if framework == "None" {
                assert!(!text.contains("framework:"));
                assert!(specification_table_rows(&config::normalize_manifest(
                    serde_yaml::from_str(&text).unwrap()
                ))[3][0]
                    .contains("None"));
            }
        }
    }

    #[test]
    fn settings_order_and_environment_columns_follow_layout() {
        let mut yaml: Value = serde_yaml::from_str(
            "projectLayout: dual\nproject:\n  environmentVariables: [{key: MODE, value: dev}]\n",
        )
        .unwrap();
        assert_eq!(project_setting_sections(&yaml), &[0, 4, 3, 2]);
        assert_eq!(
            environment_table_rows(&yaml),
            [["MODE".to_owned(), "dev".to_owned()]]
        );
        yaml[key("projectLayout")] = key("single");
        assert_eq!(project_setting_sections(&yaml), &[0, 3, 2]);
        assert_eq!(setting_section_rows(&yaml, 3, None).len(), 4);
    }

    #[test]
    fn project_browser_displays_paths_relative_to_target() {
        let target = tempfile::tempdir().unwrap();
        let nested = target.path().join("src").join("api");
        fs::create_dir_all(&nested).unwrap();
        let browser = BrowserState {
            target: BrowserTarget::ProjectPath(0),
            current: nested.clone(),
            root_limit: Some(target.path().to_path_buf()),
            selected: 0,
            creating_directory: false,
            directory_name: TextBuffer::default(),
        };
        assert_eq!(browser_location(&browser, target.path()), "src/api");
        assert_eq!(
            resolved_target_location(Some(target.path())),
            Some(config::canonical(target.path()).unwrap())
        );
        assert_eq!(resolved_target_location(None), None);
        assert!(resolved_target_location(Some(Path::new("missing-target")))
            .unwrap()
            .is_absolute());
    }

    #[test]
    fn resolved_location_includes_the_selected_project_directory() {
        let target = tempfile::tempdir().unwrap();
        let relative = Path::new("src").join("api");
        let selected = target.path().join(&relative);
        fs::create_dir_all(&selected).unwrap();
        let root = config::canonical(target.path()).unwrap();
        assert_eq!(
            resolved_project_path(Some(target.path()), "."),
            Some(root.clone())
        );
        assert_eq!(
            resolved_project_path(Some(target.path()), &relative.to_string_lossy()),
            Some(config::canonical(&selected).unwrap())
        );
        assert_eq!(
            resolved_project_path(Some(target.path()), "future"),
            Some(root.join("future"))
        );
        assert_eq!(resolved_project_path(None, "src/api"), None);
    }

    #[test]
    fn settings_padding_keeps_keyboard_rows_aligned() {
        let yaml: Value =
            serde_yaml::from_str("id: demo\nname: Demo\nversion: 2.0.0\nprojectLayout: single\n")
                .unwrap();
        let rows = project_settings_form_rows(&yaml, 0, None);
        assert!(rows[2].starts_with("Version"));
        assert!(rows[3].is_empty());
        assert!(rows[4].starts_with("Project Layout"));
        assert_eq!(setting_display_row(0, 3, 5), 4);
        assert_eq!(setting_display_row(0, 4, 5), 5);
        assert_eq!(setting_display_row(4, 2, 4), 2);
        assert_eq!(setting_display_row(4, 3, 4), 4);
    }

    #[test]
    fn browser_locations_use_the_context_root_and_actions_follow_directories() {
        let root = tempfile::tempdir().unwrap();
        let config_root = root.path().join("config");
        let target = root.path().join("code");
        let market = root.path().join("market");
        let nested = target.join("src").join("api");
        for directory in [&config_root, &market, &nested] {
            fs::create_dir_all(directory).unwrap();
        }
        let mut browser = BrowserState {
            target: BrowserTarget::TargetDirectory,
            current: target.clone(),
            root_limit: None,
            selected: 0,
            creating_directory: false,
            directory_name: TextBuffer::default(),
        };
        assert_eq!(
            browser_location(&browser, &config_root),
            config::canonical(&target).unwrap().display().to_string()
        );
        browser.target = BrowserTarget::MarketplaceSource(0);
        browser.current = market;
        assert_eq!(browser_location(&browser, &config_root), "../market");
        browser.target = BrowserTarget::Specification("arc42".into());
        browser.root_limit = Some(target.clone());
        browser.current = nested;
        assert_eq!(browser_location(&browser, &config_root), "src/api");
        browser.current = target;
        let (rows, _, parent_allowed) = directory_rows(&browser);
        assert!(!parent_allowed);
        assert_eq!(rows.first().unwrap(), "Use this directory");
        assert_eq!(rows.last().unwrap(), "+ New Directory");
        assert!(rows.iter().any(|row| row == "▸ src/"));
        assert_eq!(
            bounded_directory(browser.root_limit.as_ref().unwrap(), &config_root),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn bounded_browser_hides_symlinks_outside_the_root() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).unwrap();
        let browser = BrowserState {
            target: BrowserTarget::ProjectPath(0),
            current: root.path().to_path_buf(),
            root_limit: Some(root.path().to_path_buf()),
            selected: 0,
            creating_directory: false,
            directory_name: TextBuffer::default(),
        };
        let (rows, _, _) = directory_rows(&browser);
        assert!(!rows.iter().any(|row| row.contains("escape")));
    }
}

#[cfg(test)]
mod marketplace_selection_tests {
    use super::*;

    #[test]
    fn refresh_groups_marketplaces_and_skills_by_source_and_ref() {
        let yaml = serde_yaml::from_str(
            "marketplaces:
  - {type: github, source: team/catalog, ref: main, agentenv: true}
  - {type: local, source: ./market}
project:
  skills:
    - {type: remote, source: 'https://github.com/team/catalog.git#main', name: review}
    - {type: marketplace, source: catalog, name: deploy}
  paths:
    - path: backend
      skills:
        - {type: github, source: team/catalog, ref: release, name: review}
        - {type: remote, source: 'https://example.invalid/team/other.git', name: audit}
",
        )
        .unwrap();
        let sources = catalog_sources(&yaml);
        assert_eq!(sources.len(), 4);
        assert!(sources.contains(&catalog_source(&yaml["marketplaces"][0]).fetch_key()));
        assert!(sources
            .iter()
            .any(|source| source.reference.as_deref() == Some("release")));
        assert!(sources.iter().any(|source| source.kind == "remote"));
    }

    #[test]
    fn offline_save_preserves_artefacts_for_the_existing_source() {
        let root = tempfile::tempdir().unwrap();
        let mut yaml: Value = serde_yaml::from_str(
            "marketplaces:\n  - {type: github, source: team/catalog, artefacts: [skills]}",
        )
        .unwrap();
        let mut cache = CatalogCache::new(root.path());
        let infos = load_marketplace_infos(root.path(), &yaml, &mut cache);
        assert_eq!(infos[0].status, NOT_INDEXED);
        assert!(serialize_project_config(&yaml, &infos)
            .unwrap()
            .contains("artefacts: [skills]"));

        set_marketplace_source_field(&mut yaml["marketplaces"][0], "ref", "other");
        let infos = load_marketplace_infos(root.path(), &yaml, &mut cache);
        assert!(!serialize_project_config(&yaml, &infos)
            .unwrap()
            .contains("artefacts:"));
    }

    #[test]
    fn skill_description_uses_installed_metadata_before_the_first_refresh() {
        let root = tempfile::tempdir().unwrap();
        let yaml = serde_yaml::from_str(
            "project:\n  skills:\n    - {type: github, source: team/catalog, name: review}",
        )
        .unwrap();
        let entry = skill_list_mut_ref(&yaml, None).unwrap().first().unwrap();
        let skill = &path_skill_entries(&yaml, None)[0];
        let installed = BTreeMap::from([(
            (None, catalog_source(entry), "review".into()),
            "Installed description".into(),
        )]);
        assert_eq!(
            selected_skill_description(
                &yaml,
                skill,
                root.path(),
                &[],
                &mut BTreeMap::new(),
                &mut CatalogCache::new(root.path()),
                &installed,
            )
            .as_deref(),
            Some("Installed description")
        );
    }

    #[test]
    fn saving_only_includes_resolved_artefacts_for_the_current_source() {
        let yaml: Value = serde_yaml::from_str(
            "marketplaces:\n  - type: local\n    source: ./market\n    artefacts: [agents, mcp]\n",
        )
        .unwrap();
        let entry = &yaml["marketplaces"][0];
        let mut info = MarketplaceInfo {
            signature: marketplace_signature(entry),
            status: "Ready".into(),
            artefacts: vec!["plugins".into(), "skills".into()],
            ..Default::default()
        };
        let text = serialize_project_config(&yaml, &[info.clone()]).unwrap();
        assert!(text.contains("artefacts: [plugins, skills]"), "{text}");
        info.signature = "old source".into();
        let text = serialize_project_config(&yaml, &[info]).unwrap();
        assert!(!text.contains("artefacts:"), "{text}");
    }

    #[test]
    fn catalog_respects_marketplace_capabilities() {
        let entry: Value = serde_yaml::from_str("agentenv: true\nplugins: false\n").unwrap();
        let mut info = MarketplaceInfo {
            profiles: vec![("base".into(), "Base".into(), "".into(), false)],
            plugins: vec![("tool".into(), "Tool".into())],
            skills: vec!["review".into()],
            ..Default::default()
        };
        filter_marketplace_catalog(&mut info, &entry);
        assert_eq!(info.profiles.len(), 1);
        assert!(info.plugins.is_empty());
        assert_eq!(info.skills, vec!["review"]);

        let entry: Value = serde_yaml::from_str("agentenv: false\nplugins: true\n").unwrap();
        filter_marketplace_catalog(&mut info, &entry);
        assert!(info.profiles.is_empty());
        assert!(info.skills.is_empty());
    }

    #[test]
    fn marketplace_properties_follow_requested_order() {
        let entry: Value = serde_yaml::from_str("type: local\nsource: market\n").unwrap();
        let rows = marketplace_properties(&entry);
        assert!(rows[2].starts_with("Ref "));
        assert!(rows[3].starts_with("Sparse "));
        assert!(rows[4].starts_with("Native plugins "));
        assert!(rows[5].starts_with("AgentEnv profiles "));
        assert!(rows[6].starts_with("Trusted "));
        assert_eq!(rows.len(), 7);
    }
}

#[cfg(test)]
mod local_repository_target_tests {
    use super::*;

    #[test]
    fn selecting_local_source_replaces_previous_target() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        let mut yaml: Value =
            serde_yaml::from_str("project:\n  repository:\n    type: local\n    source: ./first\n")
                .unwrap();
        let mut target = Some(first);

        set_repository_source(&mut yaml, "./second".into(), root.path(), &mut target);
        let expected = config::canonical(&second).unwrap();
        #[cfg(windows)]
        assert!(!expected.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(target.as_ref(), Some(&expected));
        assert_eq!(setting_section_rows(&yaml, 6, target.as_deref()).len(), 3);
        let (_, preview) = setting_value_preview(&yaml, 6, 2, target.as_deref());
        assert_eq!(preview, vec![expected.display().to_string()]);

        set_repository_source(&mut yaml, "./missing".into(), root.path(), &mut target);
        assert!(target.is_none());
    }
}

#[cfg(test)]
mod agent_file_save_tests {
    use super::*;

    #[test]
    fn saving_removes_empty_instruction_templates() {
        let temp = tempfile::tempdir().unwrap();
        let root = config::canonical(temp.path()).unwrap();
        let shared = root.join(".agentenv/agents/AGENTS.md");
        let scoped = root.join(".agentenv/agents/paths/frontend/AGENTS.md");
        let kept = root.join(".agentenv/agents/paths/backend/AGENTS.md");
        for path in [&scoped, &kept] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        fs::write(&shared, "Old shared instructions\n").unwrap();
        fs::write(&scoped, "\u{2003}\n").unwrap();
        fs::write(&kept, " \n").unwrap();
        let result = ConfigResult {
            prepared_sources: None,
            yaml: "apiVersion: uae@v2\nid: demo\nname: Demo\nversion: 0.1.0\nprojectLayout: single\nagents: [codex]\nproject:\n  specification: {enabled: true, type: openspec, path: openspec}\n".into(),
            target: None,
            apply: false,
            resume_tab: None,
            checkout: false,
            configure_profiles: false,
            profile_hooks: vec![],
            removed_profile_hooks: vec![],
            agent_files: vec![
                AgentFileEdit {
                    path: shared.clone(),
                    original: Some("Old shared instructions\n".into()),
                    text: "\t \n".into(),
                },
                AgentFileEdit {
                    path: kept.clone(),
                    original: Some(" \n".into()),
                    text: "New instructions\n".into(),
                },
            ],
        };
        result.save(&root).unwrap();
        assert!(!shared.exists());
        assert!(!scoped.exists());
        assert_eq!(fs::read_to_string(kept).unwrap(), "New instructions\n");
    }

    #[test]
    fn failed_save_restores_existing_files_and_removes_new_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = config::canonical(temp.path()).unwrap();
        let manifest = config::project_manifest(&root);
        let instructions = root.join(".agentenv/agents/codex/AGENTS.md");
        let settings = root.join(".agentenv/agents/codex/config.toml");
        fs::create_dir_all(instructions.parent().unwrap()).unwrap();
        fs::write(&manifest, "initial manifest\n").unwrap();
        fs::write(&instructions, "original rules\n").unwrap();
        let result = ConfigResult {
            prepared_sources: None,
            yaml: "kind: [".into(),
            target: None,
            apply: false,
            resume_tab: None,
            checkout: false,
            configure_profiles: false,
            profile_hooks: vec![],
            removed_profile_hooks: vec![],
            agent_files: vec![
                AgentFileEdit {
                    path: instructions.clone(),
                    original: Some("original rules\n".into()),
                    text: "edited rules\n".into(),
                },
                AgentFileEdit {
                    path: settings.clone(),
                    original: None,
                    text: "[features]\ndaemon_auto_start = false\n".into(),
                },
            ],
        };

        assert!(result.save(&root).is_err());
        assert_eq!(fs::read_to_string(&manifest).unwrap(), "initial manifest\n");
        assert_eq!(
            fs::read_to_string(&instructions).unwrap(),
            "original rules\n"
        );
        assert!(!settings.exists());

        fs::write(&settings, "# written outside config\n").unwrap();
        let error = result.save(&root).unwrap_err();
        assert!(error.message.contains("changed during editing"));
        assert_eq!(fs::read_to_string(manifest).unwrap(), "initial manifest\n");
        assert_eq!(
            fs::read_to_string(instructions).unwrap(),
            "original rules\n"
        );
        assert_eq!(
            fs::read_to_string(settings).unwrap(),
            "# written outside config\n"
        );
    }
}

#[cfg(test)]
mod layout_design_tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn screen(terminal: &Terminal<TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn project_rules_can_be_saved_edited_removed_and_serialized() {
        let mut yaml: Value =
            serde_yaml::from_str(&default_manifest(Path::new("example"))).unwrap();
        yaml = config::normalize_manifest(yaml);
        let rule = CommandRule {
            command: "git status *".into(),
            decision: Decision::Allow,
            agents: Some(vec!["codex".into()]),
            justification: Some("Read-only".into()),
        };
        let mut cursor = 0;
        let mut editor = Some(CommandRuleEditor::new(None, Some(rule.clone())));
        assert!(save_command_rule(&mut editor, &mut yaml, &mut cursor));
        assert!(editor.is_none());
        assert_eq!(project_command_rules(&yaml), vec![rule.clone()]);

        let serialized = serialize_project_config(&yaml, &[]).unwrap();
        let reloaded = config::normalize_manifest(serde_yaml::from_str(&serialized).unwrap());
        assert_eq!(project_command_rules(&reloaded), vec![rule.clone()]);

        let mut replacement = rule;
        replacement.decision = Decision::Deny;
        editor = Some(CommandRuleEditor::new(Some(0), Some(replacement.clone())));
        assert!(save_command_rule(&mut editor, &mut yaml, &mut cursor));
        assert_eq!(project_command_rules(&yaml), vec![replacement]);

        let before = yaml.clone();
        editor = Some(CommandRuleEditor::new(None, None));
        assert!(!save_command_rule(&mut editor, &mut yaml, &mut cursor));
        assert_eq!(yaml, before);
        assert!(editor.is_some());
        remove_command_rule(&mut yaml, 0);
        assert!(project_command_rules(&yaml).is_empty());
        assert!(get(&yaml, "project")
            .and_then(|project| get(project, "commandRules"))
            .is_none());
    }

    #[test]
    fn stale_rule_edits_do_not_modify_the_manifest() {
        let mut yaml: Value = serde_yaml::from_str("project: {}").unwrap();
        let rule = CommandRule {
            command: "git status".into(),
            decision: Decision::Ask,
            agents: None,
            justification: None,
        };
        let mut cursor = 7;
        let mut editor = Some(CommandRuleEditor::new(Some(0), Some(rule.clone())));
        let before = yaml.clone();
        assert!(!save_command_rule(&mut editor, &mut yaml, &mut cursor));
        assert_eq!(yaml, before);
        assert_eq!(cursor, 7);
        assert!(editor.is_some());

        editor = Some(CommandRuleEditor::new(None, Some(rule.clone())));
        assert!(save_command_rule(&mut editor, &mut yaml, &mut cursor));
        editor = Some(CommandRuleEditor::new(None, Some(rule.clone())));
        assert!(save_command_rule(&mut editor, &mut yaml, &mut cursor));
        assert_eq!(cursor, 1);
        let before = yaml.clone();
        editor = Some(CommandRuleEditor::new(Some(2), Some(rule.clone())));
        assert!(!save_command_rule(&mut editor, &mut yaml, &mut cursor));
        remove_command_rule(&mut yaml, 9);
        assert_eq!(yaml, before);
        remove_command_rule(&mut yaml, 0);
        assert_eq!(project_command_rules(&yaml), vec![rule]);
    }

    #[test]
    fn global_command_rules_show_the_list_and_editor() {
        let yaml: Value = serde_yaml::from_str(
            "project:\n  commandRules: [{command: 'git status *', decision: allow}]\n  paths: [{path: src}]\n",
        ).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        let hooks = BTreeMap::new();
        let mut editor = CommandRuleEditor::new(Some(0), project_command_rules(&yaml).pop());
        for editing in [false, true] {
            terminal
                .draw(|frame| {
                    render_project_paths(
                        frame,
                        frame.area(),
                        &yaml,
                        Path::new("."),
                        None,
                        &[],
                        &[],
                        0,
                        0,
                        2,
                        4,
                        0,
                        0,
                        0,
                        0,
                        0,
                        None,
                        &hooks,
                        &InspectorState::View,
                        &mut Instructions::load(Path::new(".")).unwrap(),
                        editing.then_some(&mut editor),
                    );
                })
                .unwrap();
            let rendered = screen(&terminal);
            assert!(rendered.contains("Command Rules"));
            if editing {
                assert!(rendered.contains("Save rule"));
                assert!(rendered.contains("RULE EDITOR"));
            } else {
                assert!(rendered.contains("COMMAND RULES"));
                assert!(rendered.contains("RULE DETAILS"));
                assert!(rendered.contains("git status *"));
            }
        }
    }

    #[test]
    fn scoped_instructions_use_the_details_pane_and_open_directly() {
        let temp = tempfile::tempdir().unwrap();
        let root = config::canonical(temp.path()).unwrap();
        let template = root.join(".agentenv/agents/paths/frontend/AGENTS.md");
        fs::create_dir_all(template.parent().unwrap()).unwrap();
        fs::write(&template, "Frontend guidance\n").unwrap();
        let yaml: Value = serde_yaml::from_str("project: {paths: [{path: frontend}]}").unwrap();
        let mut instructions = Instructions::load(&root).unwrap();
        instructions.ensure("frontend").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();

        for editing in [false, true] {
            if editing {
                instructions.start("frontend").unwrap();
            }
            terminal
                .draw(|frame| {
                    render_project_paths(
                        frame,
                        frame.area(),
                        &yaml,
                        &root,
                        None,
                        &[],
                        &[],
                        0,
                        1,
                        1,
                        5,
                        0,
                        0,
                        0,
                        0,
                        0,
                        None,
                        &BTreeMap::new(),
                        &InspectorState::View,
                        &mut instructions,
                        None,
                    );
                })
                .unwrap();
            let rendered = screen(&terminal);
            let relative = rendered.find("Relative Path").unwrap();
            let instructions = rendered.find("Instructions").unwrap();
            let rules = rendered.find("Command Rules").unwrap();
            assert!(relative < instructions && instructions < rules);
            assert!(rendered.contains("Frontend guidance"));
            assert!(
                rendered.contains(if editing {
                    "EDIT AGENTS.MD"
                } else {
                    "AGENTS.MD · SHIFT+"
                }),
                "{rendered}"
            );
        }
    }

    #[test]
    fn marketplace_browse_counts_align_in_the_fixed_header() {
        let yaml: Value =
            serde_yaml::from_str("marketplaces: [{type: local, source: market}]").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        terminal
            .draw(|frame| {
                render_marketplace_config(
                    frame,
                    frame.area(),
                    &yaml,
                    Path::new("."),
                    &[],
                    0,
                    1,
                    8,
                    0,
                    0,
                    &InspectorState::View,
                );
            })
            .unwrap();
        let rendered = screen(&terminal);
        let profiles = rendered
            .lines()
            .find(|line| line.contains("Browse Profiles"))
            .unwrap();
        let artefacts = rendered
            .lines()
            .find(|line| line.contains("Browse Artefacts"))
            .unwrap();
        assert!(profiles.contains("Browse Profiles   0"));
        assert!(artefacts.contains("Browse Artefacts  0"));
        assert_eq!(
            profiles.chars().position(|ch| ch == '0'),
            artefacts.chars().position(|ch| ch == '0')
        );
    }

    #[test]
    fn plugin_hooks_replace_the_list_only_when_opened() {
        let yaml: Value = serde_yaml::from_str("project: {}\n").unwrap();
        let plugins = [PluginOption {
            id: "review@market".into(),
            market: "market".into(),
            name: "review".into(),
            details: PluginDetails {
                description: "Review changes".into(),
                version: "1.0".into(),
                hooks: vec![("BeforeEdit".into(), "check".into())],
                ..PluginDetails::default()
            },
        }];
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        let hooks = BTreeMap::new();
        for focus in [2, 3] {
            terminal
                .draw(|frame| {
                    render_project_paths(
                        frame,
                        frame.area(),
                        &yaml,
                        Path::new("."),
                        None,
                        &[],
                        &plugins,
                        0,
                        0,
                        focus,
                        3,
                        0,
                        0,
                        0,
                        0,
                        0,
                        None,
                        &hooks,
                        &InspectorState::View,
                        &mut Instructions::load(Path::new(".")).unwrap(),
                        None,
                    );
                })
                .unwrap();
            let rendered = screen(&terminal);
            if focus == 2 {
                assert!(rendered.contains("PLUGINS"));
                assert!(!rendered.contains("PLUGIN HOOKS"));
                assert_eq!(
                    rendered
                        .lines()
                        .position(|line| line.contains("PLUGIN DETAILS")),
                    Some(24)
                );
            } else {
                assert!(rendered.contains("PLUGIN HOOKS"));
                assert!(!rendered.contains("PLUGIN DETAILS"));
                assert_eq!(
                    rendered
                        .lines()
                        .position(|line| line.contains("HOOK DETAILS")),
                    Some(24)
                );
                assert!(rendered.contains("BeforeEdit"));
                assert!(rendered.contains("check"));
            }
        }
    }

    #[test]
    fn profiles_show_hooks_only_when_opened_and_skills_share_a_table() {
        let yaml: Value = serde_yaml::from_str(
            "project:\n  skills: [{name: global, type: local, source: skills}]\n  paths: [{path: src, skills: [{name: local, type: local, source: skills}]}]",
        ).unwrap();
        let profiles = [ProfileOption {
            id: "review@market".into(),
            name: "review".into(),
            category: "quality".into(),
            description: "Review changes".into(),
            market: "market".into(),
            source: "market".into(),
            forced: false,
            declared_forced: false,
            trusted: false,
            mcp_servers: Vec::new(),
            hooks: vec![("hook-id".into(), "BeforeEdit".into())],
            hook_details: BTreeMap::new(),
            agents: Vec::new(),
            rules: vec![],
        }];
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        let hooks = BTreeMap::new();
        for (focus, field, scope) in [(2, 1, 0), (3, 1, 0), (2, 2, 1)] {
            terminal
                .draw(|frame| {
                    render_project_paths(
                        frame,
                        frame.area(),
                        &yaml,
                        Path::new("."),
                        None,
                        &profiles,
                        &[],
                        0,
                        scope,
                        focus,
                        field,
                        0,
                        0,
                        0,
                        usize::from(field == 2),
                        0,
                        None,
                        &hooks,
                        &InspectorState::View,
                        &mut Instructions::load(Path::new(".")).unwrap(),
                        None,
                    );
                })
                .unwrap();
            let rendered = screen(&terminal);
            match (focus, field) {
                (2, 1) => {
                    assert!(rendered.contains("PROFILES"));
                    assert!(rendered.contains("PROFILE DETAILS"));
                    assert!(!rendered.contains("HOOKS / COMMAND RULES"));
                }
                (3, 1) => {
                    assert!(rendered.contains("PROFILE CONFIGURATION"));
                    assert!(rendered.contains("HOOK DETAILS"));
                    assert!(!rendered.contains("PROFILE DETAILS"));
                }
                _ => {
                    assert!(rendered.contains("[G]"));
                    assert!(rendered.contains("[P]"));
                    assert!(rendered.contains("SKILL DETAILS"));
                    assert!(!rendered.contains("GLOBAL SKILLS"));
                    assert!(!rendered.contains("PATH SKILLS"));
                }
            }
        }
    }

    #[test]
    fn skill_details_reserve_space_for_sparse_and_description() {
        let yaml: Value = serde_yaml::from_str(
            "project: {skills: [{type: local, source: skills, name: review}]}",
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        terminal
            .draw(|frame| {
                render_project_paths(
                    frame,
                    frame.area(),
                    &yaml,
                    Path::new("."),
                    None,
                    &[],
                    &[],
                    0,
                    0,
                    3,
                    2,
                    0,
                    0,
                    0,
                    0,
                    3,
                    Some("First line\nSecond line\nThird line"),
                    &BTreeMap::new(),
                    &InspectorState::View,
                    &mut Instructions::load(Path::new(".")).unwrap(),
                    None,
                );
            })
            .unwrap();
        let rendered = screen(&terminal);
        assert_eq!(
            rendered
                .lines()
                .position(|line| line.contains("SKILL DETAILS")),
            Some(18)
        );
        assert!(rendered
            .lines()
            .any(|line| line.contains("▸ Sparse") && line.trim_end().ends_with('-')));
        assert!(rendered.contains("Third line"));
    }
}

#[cfg(test)]
mod hook_view_tests {
    use super::*;

    #[test]
    fn toggle_legend_follows_editable_profiles_hooks_and_plugins() {
        let yaml: Value = serde_yaml::from_str(
            "project:\n  profiles: [{id: review@market}]\n  paths: [{path: frontend}]\n",
        )
        .unwrap();
        let profile = ProfileOption {
            id: "review@market".into(),
            name: "Review".into(),
            category: String::new(),
            description: String::new(),
            market: "market".into(),
            source: "market".into(),
            forced: false,
            declared_forced: false,
            trusted: false,
            mcp_servers: Vec::new(),
            hooks: vec![("ai:audit".into(), "PreToolUse".into())],
            hook_details: BTreeMap::new(),
            agents: Vec::new(),
            rules: Vec::new(),
        };
        let choices = ProfileChoices::new();
        let can_toggle = |scope, focus, cursor, plugin| {
            path_can_toggle(
                &yaml,
                Some(&profile),
                scope,
                focus,
                cursor,
                plugin,
                &choices,
            )
        };
        for enabled in [
            can_toggle(None, (2, 1), 0, false),
            can_toggle(None, (3, 1), 0, false),
            can_toggle(None, (2, 3), 0, true),
        ] {
            assert!(enabled);
            let actions = AvailableActions {
                toggle: enabled,
                ..Default::default()
            };
            let legend = project_legend(&actions, false, false);
            assert!(legend.contains("Enter Select  ·  Space Toggle  ·  F2 Save"));
            assert!(project_legend(&actions, true, false)
                .starts_with("Esc Back  ·  Enter Select  ·  Space Toggle"));
        }
        assert!(!can_toggle(Some(0), (2, 1), 0, false));
        assert!(!can_toggle(Some(0), (3, 1), 0, false));
        assert!(!can_toggle(None, (3, 1), 1, false));
        assert!(!can_toggle(None, (2, 3), 0, false));
        let scoped: Value = serde_yaml::from_str(
            "project:\n  profiles: []\n  paths: [{path: frontend, profiles: [{id: review@market}]}]\n",
        ).unwrap();
        assert!(path_can_toggle(
            &scoped,
            Some(&profile),
            Some(0),
            (3, 1),
            0,
            false,
            &choices
        ));
        assert!(!path_can_toggle(
            &scoped,
            Some(&profile),
            None,
            (3, 1),
            0,
            false,
            &choices
        ));
        let forced = ProfileOption {
            forced: true,
            ..profile.clone()
        };
        assert!(!path_can_toggle(
            &yaml,
            Some(&forced),
            None,
            (2, 1),
            0,
            false,
            &choices
        ));
        assert!(path_can_toggle(
            &yaml,
            Some(&forced),
            None,
            (3, 1),
            0,
            false,
            &choices
        ));
        let legend = project_legend(&AvailableActions::default(), false, false);
        assert!(!legend.contains("Space Toggle"));
    }

    #[test]
    fn hook_view_resolves_configured_marketplace_and_hook_agents() {
        let yaml: Value =
            serde_yaml::from_str("agents: [codex, claude-code]\nproject: {}\n").unwrap();
        let hook: crate::profiles::AiHook = serde_yaml::from_str(
            "id: audit\nevent: PreToolUse\ncommand: check\nmatcher: Bash\nagents: [claude-code]\n",
        )
        .unwrap();
        let profile = ProfileOption {
            id: "base@market".into(),
            name: "Base".into(),
            category: String::new(),
            description: String::new(),
            market: "market".into(),
            source: "market".into(),
            forced: true,
            declared_forced: true,
            trusted: true,
            mcp_servers: Vec::new(),
            hooks: vec![("ai:audit".into(), "PreToolUse".into())],
            hook_details: BTreeMap::from([("ai:audit".into(), hook.clone())]),
            agents: vec!["codex".into(), "claude-code".into()],
            rules: Vec::new(),
        };
        assert_eq!(
            effective_hook_agents(&yaml, &profile, &hook),
            ["claude-code"]
        );
        let mut choices = ProfileChoices::new();
        prepare_profile_choices(&yaml, std::slice::from_ref(&profile), &mut choices);
        let (rows, locked, scope) = scoped_hook_rows(&yaml, Some(&profile), None, &choices);
        assert!(!locked && rows[0].0);
        assert!(rows[0].2.contains("claude-code"));
        assert!(!rows[0].2.contains("codex"));
        assert_eq!(scope, ".");
        let mut restricted = profile.clone();
        restricted.agents = vec!["codex".into()];
        assert!(effective_hook_agents(&yaml, &restricted, &hook).is_empty());
        assert!(!crate::profiles::supports_hook_matcher(
            "codex",
            "Interrupt"
        ));
        assert!(crate::profiles::supports_hook_matcher(
            "claude-code",
            "Interrupt"
        ));
    }
}

#[cfg(test)]
mod profile_trust_view_tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn source_revision_changes_clear_trust_and_bound_choices() {
        let mut yaml: Value = serde_yaml::from_str(
            "marketplaces: [{type: remote, source: 'https://example.test/team.git', ref: main, agentenv: true, trusted: true}]\nproject: {profiles: [{id: base@team}], paths: [{path: src, profiles: [{id: other@team}]}]}",
        ).unwrap();
        let mut previous = marketplace_entries(&yaml)
            .iter()
            .map(catalog_source)
            .collect();
        let mut choices = ProfileChoices::from([(
            ("base@team".into(), ".".into()),
            crate::profiles::Selection::new(
                "https://example.test/team.git".into(),
                "base".into(),
                ".".into(),
            ),
        )]);
        set_marketplace_source_field(&mut yaml["marketplaces"][0], "ref", "release");
        assert!(reconcile_marketplace_changes(
            &mut yaml,
            &mut choices,
            &mut previous
        ));
        assert_eq!(yaml["marketplaces"][0]["trusted"].as_bool(), Some(false));
        assert!(choices.is_empty());
        assert!(yaml["project"]["profiles"]
            .as_sequence()
            .unwrap()
            .is_empty());
        assert!(yaml["project"]["paths"][0]["profiles"]
            .as_sequence()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn path_notice_wraps_in_red_and_global_view_omits_it() {
        let mut terminal = Terminal::new(TestBackend::new(42, 18)).unwrap();
        let notice = "Hooks and command rules are registered at project root. AI hooks run in the selected path. Command rules apply project-wide.";
        for path in [false, true] {
            terminal
                .draw(|frame| {
                    tui::config_activation_table_notice(
                        frame,
                        frame.area(),
                        "HOOKS / COMMAND RULES",
                        ["STATUS", "EVENT", "COMMAND"],
                        &[],
                        0,
                        true,
                        tui::TEAL,
                        path.then_some(notice),
                    )
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let lines: Vec<String> = (0..buffer.area.height)
                .map(|y| {
                    (0..buffer.area.width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect()
                })
                .collect();
            let rendered = lines.join("\n");
            assert!(rendered.contains("HOOKS / COMMAND RULES"));
            assert_eq!(rendered.contains("project-wide."), path);
            if path {
                let last_notice_line = lines
                    .iter()
                    .position(|line| line.contains("project-wide."))
                    .unwrap();
                let header_line = lines
                    .iter()
                    .position(|line| line.contains("STATUS"))
                    .unwrap();
                assert_eq!(header_line, last_notice_line + 2);
                let red = (0..buffer.area.height)
                    .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
                    .any(|position| {
                        buffer[position].symbol() == "H" && buffer[position].fg == tui::RED
                    });
                assert!(red);
            }
        }
    }
}
