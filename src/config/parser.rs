use super::diagnostics::ConfigSource;
use super::source::{canonical, git_source, safe_relative};
use super::types::*;
use super::version::valid_constraint;
use crate::{err, ErrorContext, Result};
use serde_yaml::{Mapping, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn yaml_key(value: &str) -> Value {
    Value::String(value.into())
}

/// Accept the current public project.yaml layout and older manifests while the
/// runtime continues to use one internal representation.
pub fn normalize_manifest(mut value: Value) -> Value {
    let Some(root) = value.as_mapping_mut() else {
        return value;
    };
    root.entry(yaml_key("agents"))
        .or_insert_with(|| Value::Sequence(vec![yaml_key("codex"), yaml_key("claude-code")]));
    if let Some(documentation) = root
        .get_mut(yaml_key("project"))
        .and_then(|project| project.get_mut(yaml_key("documentation")))
        .and_then(Value::as_mapping_mut)
    {
        if !documentation.contains_key(yaml_key("project")) {
            if let Some(custom) = documentation.remove(yaml_key("custom")) {
                documentation.insert(yaml_key("project"), custom);
            }
        }
    }
    if let Some(agents) = root
        .get_mut(yaml_key("agents"))
        .and_then(Value::as_sequence_mut)
    {
        for agent in agents {
            if let Some(id) = agent
                .as_mapping()
                .and_then(|m| m.get(yaml_key("id")))
                .cloned()
            {
                *agent = id;
            }
        }
    }
    if let Some(markets) = root
        .get_mut(yaml_key("marketplaces"))
        .and_then(Value::as_sequence_mut)
    {
        for market in markets {
            let Some(map) = market.as_mapping_mut() else {
                continue;
            };
            let Some(artifacts) = map.get(yaml_key("artefacts")).cloned() else {
                continue;
            };
            // Convert the former boolean-object representation to catalog kinds.
            if let Some(items) = artifacts.as_sequence() {
                if items.iter().any(Value::is_mapping) {
                    let mut kinds = Vec::new();
                    for item in items {
                        if let Some(fields) = item.as_mapping() {
                            for (kind, enabled) in fields {
                                if enabled.as_bool() == Some(true) {
                                    kinds.push(kind.clone());
                                } else if kind.as_str() == Some("plugins") {
                                    map.entry(yaml_key("plugins")).or_insert(Value::Bool(false));
                                }
                            }
                        } else if item.is_string() {
                            kinds.push(item.clone());
                        }
                    }
                    map.insert(yaml_key("artefacts"), Value::Sequence(kinds));
                }
            }
        }
    }
    let environment = root.remove(yaml_key("environmentVariables"));
    let plugins = root.remove(yaml_key("plugins"));
    let specification = root.remove(yaml_key("specification"));
    let Some(project) = root
        .get_mut(yaml_key("project"))
        .and_then(Value::as_mapping_mut)
    else {
        return value;
    };
    if let Some(environment) = environment {
        project.insert(yaml_key("environmentVariables"), environment);
    }
    if let Some(plugins) = plugins {
        project.insert(yaml_key("plugins"), plugins);
    }
    if let Some(specification) = specification {
        if let Some(items) = specification.as_sequence() {
            let mut documentation = Mapping::new();
            let mut spec = Mapping::new();
            let mut framework = "openspec".to_owned();
            let mut spec_enabled = true;
            for item in items {
                let Some(fields) = item.as_mapping() else {
                    continue;
                };
                for (field, name, default_path) in [
                    ("arc42", "arc42", "docs/arc42"),
                    ("adr", "adr", "docs/adr"),
                    ("adrs", "adr", "docs/adr"),
                    ("custom", "project", "docs/project"),
                    ("project", "project", "docs/project"),
                ] {
                    if let Some(enabled) = fields.get(yaml_key(field)).and_then(Value::as_bool) {
                        let mut document = Mapping::new();
                        document.insert(yaml_key("enabled"), Value::Bool(enabled));
                        document.insert(
                            yaml_key("path"),
                            fields
                                .get(yaml_key("path"))
                                .cloned()
                                .unwrap_or_else(|| yaml_key(default_path)),
                        );
                        documentation.insert(yaml_key(name), Value::Mapping(document));
                    }
                }
                if let Some(enabled) = fields.get(yaml_key("spec-driven")).and_then(Value::as_bool)
                {
                    spec_enabled = enabled;
                    framework = fields
                        .get(yaml_key("framework"))
                        .and_then(Value::as_str)
                        .unwrap_or("openspec")
                        .to_owned();
                }
            }
            spec.insert(yaml_key("enabled"), Value::Bool(spec_enabled));
            spec.insert(yaml_key("type"), yaml_key(&framework));
            spec.insert(
                yaml_key("path"),
                yaml_key(if framework == "speckit" {
                    ".specify"
                } else {
                    "openspec"
                }),
            );
            project.insert(yaml_key("specification"), Value::Mapping(spec));
            if !documentation.is_empty() {
                project.insert(yaml_key("documentation"), Value::Mapping(documentation));
            }
        }
    }
    value
}

pub fn public_manifest(value: Value) -> Value {
    let mut value = normalize_manifest(value);
    let Some(root) = value.as_mapping_mut() else {
        omit_unset_values(&mut value);
        return value;
    };
    if root
        .get(yaml_key("agents"))
        .and_then(Value::as_sequence)
        .is_some_and(|agents| {
            agents.len() == 2
                && agents.iter().any(|a| a.as_str() == Some("codex"))
                && agents.iter().any(|a| a.as_str() == Some("claude-code"))
        })
    {
        root.remove(yaml_key("agents"));
    }
    if let Some(agents) = root
        .get_mut(yaml_key("agents"))
        .and_then(Value::as_sequence_mut)
    {
        for agent in agents {
            let mut item = Mapping::new();
            item.insert(yaml_key("id"), agent.clone());
            *agent = Value::Mapping(item);
        }
    }
    let Some(project) = root
        .get_mut(yaml_key("project"))
        .and_then(Value::as_mapping_mut)
    else {
        omit_unset_values(&mut value);
        return value;
    };
    let environment = project.remove(yaml_key("environmentVariables"));
    let plugins = project.remove(yaml_key("plugins"));
    project
        .entry(yaml_key("profiles"))
        .or_insert(Value::Sequence(Vec::new()));
    let documentation = project.remove(yaml_key("documentation"));
    let specification = project.remove(yaml_key("specification"));
    let mut sections = Vec::new();
    for (name, field, default_path) in [
        ("arc42", "arc42", "docs/arc42"),
        ("adr", "adr", "docs/adr"),
        ("project", "project", "docs/project"),
    ] {
        let document = documentation.as_ref().and_then(|d| d.get(field));
        let mut item = Mapping::new();
        item.insert(
            yaml_key(name),
            document
                .and_then(|d| d.get("enabled"))
                .cloned()
                .unwrap_or(Value::Bool(documentation.is_some() || name == "project")),
        );
        item.insert(
            yaml_key("path"),
            document
                .and_then(|d| d.get("path"))
                .cloned()
                .unwrap_or_else(|| yaml_key(default_path)),
        );
        sections.push(Value::Mapping(item));
    }
    let mut item = Mapping::new();
    item.insert(
        yaml_key("spec-driven"),
        specification
            .as_ref()
            .and_then(|s| s.get("enabled"))
            .cloned()
            .unwrap_or(Value::Bool(true)),
    );
    if item.get(yaml_key("spec-driven")).and_then(Value::as_bool) != Some(false) {
        item.insert(
            yaml_key("framework"),
            specification
                .as_ref()
                .and_then(|s| s.get("type"))
                .cloned()
                .unwrap_or_else(|| yaml_key("openspec")),
        );
    }
    sections.push(Value::Mapping(item));
    root.insert(
        yaml_key("environmentVariables"),
        environment.unwrap_or_else(|| Value::Sequence(Vec::new())),
    );
    root.insert(yaml_key("specification"), Value::Sequence(sections));
    root.insert(
        yaml_key("plugins"),
        plugins.unwrap_or_else(|| Value::Sequence(Vec::new())),
    );
    let mut previous = std::mem::take(root);
    previous.remove(yaml_key("kind"));
    let mut ordered = Mapping::new();
    for field in [
        "apiVersion",
        "id",
        "name",
        "version",
        "projectLayout",
        "specificationLocation",
        "agents",
        "environmentVariables",
        "specification",
        "marketplaces",
        "plugins",
        "project",
    ] {
        if let Some(value) = previous.remove(yaml_key(field)) {
            ordered.insert(yaml_key(field), value);
        }
    }
    ordered.extend(previous);
    *root = ordered;
    omit_unset_values(&mut value);
    value
}

/// Emit mapping-owned sequences with two additional spaces of indentation.
/// libyaml normally emits these as valid but visually indentless sequences.
pub fn serialize_manifest(value: Value) -> serde_yaml::Result<String> {
    let manifest = public_manifest(value);
    let raw = serde_yaml::to_string(&manifest)?;
    let mut output = String::new();
    let mut sequence_indents = Vec::<usize>::new();
    let mut previous_key_indent = None;
    for line in raw.lines() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let is_sequence = trimmed == "-" || trimmed.starts_with("- ");
        if !trimmed.is_empty() {
            while sequence_indents
                .last()
                .is_some_and(|base| indent < *base || (indent == *base && !is_sequence))
            {
                sequence_indents.pop();
            }
            if is_sequence && previous_key_indent == Some(indent) {
                sequence_indents.push(indent);
            }
            output.push_str(&" ".repeat(sequence_indents.len() * 2));
        }
        output.push_str(line);
        output.push('\n');
        previous_key_indent = if trimmed.ends_with(':') {
            Some(indent + if is_sequence { 2 } else { 0 })
        } else {
            None
        };
    }
    let lines: Vec<_> = output.lines().collect();
    let mut formatted = String::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if line.trim_start() == "artefacts:" {
            let indent = line.len() - line.trim_start().len();
            let mut end = index + 1;
            let mut kinds = Vec::new();
            while end < lines.len() {
                let next = lines[end];
                let next_indent = next.len() - next.trim_start().len();
                let Some(kind) = next.trim_start().strip_prefix("- ") else {
                    break;
                };
                if next_indent <= indent {
                    break;
                }
                kinds.push(kind);
                end += 1;
            }
            if !kinds.is_empty()
                && kinds
                    .iter()
                    .all(|kind| matches!(*kind, "agents" | "plugins" | "mcp" | "skills"))
            {
                formatted.push_str(&format!(
                    "{}artefacts: [{}]\n",
                    " ".repeat(indent),
                    kinds.join(", ")
                ));
                index = end;
                continue;
            }
        }
        formatted.push_str(line);
        formatted.push('\n');
        index += 1;
    }
    if serde_yaml::from_str::<Value>(&formatted)? != manifest {
        return Err(serde::ser::Error::custom(
            "YAML formatting changed the manifest contents",
        ));
    }
    Ok(formatted)
}

fn omit_unset_values(value: &mut Value) {
    match value {
        Value::Mapping(map) => {
            for child in map.values_mut() {
                omit_unset_values(child);
            }
            map.retain(|_, child| !child.is_null());
        }
        Value::Sequence(items) => {
            for child in items.iter_mut() {
                omit_unset_values(child);
            }
            items.retain(|child| !child.is_null());
        }
        _ => {}
    }
}

fn validate_vars(vars: &[EnvVar], location: &str, source: &ConfigSource<'_>) -> Result<()> {
    let mut keys = BTreeSet::new();
    for (index, var) in vars.iter().enumerate() {
        let mut chars = var.key.chars();
        if !matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
            || !keys.insert(&var.key)
        {
            return Err(source.issue(
                &format!("{location}[{index}].key"),
                &var.key,
                "a unique environment variable name starting with a letter or underscore",
                format!(
                    "Invalid or duplicate environment variable key '{}' in {location}",
                    var.key
                ),
                "Rename or remove the environment variable entry.",
            ));
        }
        var.string_value().map_err(|error| {
            source.issue(
                &format!("{location}[{index}].value"),
                format!("{:?}", var.value),
                "a string, number, or boolean",
                error.message,
                "Replace the value with a YAML scalar.",
            )
        })?;
    }
    Ok(())
}

fn validate_agent_scope(
    agents: &[String],
    declared: &[String],
    label: &str,
    field: &str,
    source: &ConfigSource<'_>,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    for (index, agent) in agents.iter().enumerate() {
        if !declared.contains(agent) || !seen.insert(agent) {
            return Err(source.issue(
                &format!("{field}[{index}]"),
                agent,
                "a unique agent from the top-level agents list",
                format!("{label} names unsupported or duplicate agent '{agent}'"),
                "Use codex and/or claude-code, and avoid duplicate entries.",
            ));
        }
    }
    Ok(())
}

pub(crate) fn valid_native_name(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn validate_plugins(
    plugins: &[Plugin],
    prefix: &str,
    scope: &str,
    agents: &[String],
    source: &ConfigSource<'_>,
) -> Result<()> {
    let mut scoped_ids = BTreeSet::new();
    for (index, plugin) in plugins.iter().enumerate() {
        let plugin_prefix = format!("{prefix}[{index}]");
        let mut parts = plugin.id.split('@');
        let name = parts.next().unwrap_or("");
        let marketplace = parts.next().unwrap_or("");
        if name.is_empty()
            || marketplace.is_empty()
            || parts.next().is_some()
            || !valid_native_name(name)
            || !valid_native_name(marketplace)
        {
            return Err(source.issue(
                &format!("{plugin_prefix}.id"),
                plugin.id.as_str(),
                "plugin@native-marketplace-name",
                format!(
                    "Plugin '{}' in {scope} must use the native selector plugin@marketplace in id.",
                    plugin.id
                ),
                "Find the marketplace name with the native plugin marketplace list command.",
            ));
        }
        validate_agent_scope(
            &plugin.agents,
            agents,
            &format!("Plugin {}", plugin.id),
            &format!("{plugin_prefix}.agents"),
            source,
        )?;
        let applicable = if plugin.agents.is_empty() {
            agents
        } else {
            &plugin.agents
        };
        for agent in applicable {
            if !scoped_ids.insert((plugin.id.as_str(), agent.as_str())) {
                return Err(source.issue(
                    &format!("{plugin_prefix}.id"),
                    plugin.id.as_str(),
                    "one declaration of a plugin per applicable agent",
                    format!("Plugin '{}' already applies to {agent}", plugin.id),
                    "Merge the plugin declarations or select disjoint agents.",
                ));
            }
        }
        if let Some(version) = &plugin.version {
            if !valid_constraint(version) {
                return Err(source.issue(
                    &format!("{plugin_prefix}.version"),
                    version.as_str(),
                    "an exact or caret SemVer constraint",
                    format!("Plugin '{}' has an invalid version constraint", plugin.id),
                    "Use a version such as 1.4.0 or ^1.4.0, or remove the optional field.",
                ));
            }
        }
    }
    Ok(())
}

pub fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn validate_skills(
    skills: &[SkillDeclaration],
    prefix: &str,
    source: &ConfigSource<'_>,
) -> Result<()> {
    for (index, skill) in skills.iter().enumerate() {
        let field = format!("{prefix}.skills[{index}]");
        if let Some(sparse) = &skill.sparse {
            if !matches!(
                skill.source_type,
                MarketplaceType::Github | MarketplaceType::Remote
            ) || !super::source::safe_git_directory(sparse)
            {
                return Err(source.issue(
                    &format!("{field}.sparse"), sparse,
                    "a safe repository-relative directory for a Git skill",
                    "Invalid sparse skill directory",
                    "Use a Git source and a path such as skills/review without absolute or parent components.",
                ));
            }
        }
        if matches!(
            skill.source_type,
            MarketplaceType::Local | MarketplaceType::Marketplace
        ) && skill.reference.is_some()
        {
            return Err(source.issue(
                &format!("{field}.ref"),
                skill.reference.as_deref().unwrap_or(""),
                "no ref for a local skill",
                "Local skills cannot set ref",
                "Remove ref or use a Git source.",
            ));
        }
        if skill.reference.as_deref().is_some_and(str::is_empty)
            || (skill.reference.is_some()
                && git_source(&skill.source)
                    .ok()
                    .and_then(|v| v.reference)
                    .is_some())
        {
            return Err(source.issue(
                &format!("{field}.ref"),
                skill.reference.as_deref().unwrap_or(""),
                "one nonempty ref in source or ref",
                "Skill ref is empty or duplicated",
                "Keep one Git ref in either source or ref.",
            ));
        }
        if !valid_identifier(&skill.name) {
            return Err(source.issue(
                &format!("{field}.name"),
                &skill.name,
                "a skill name with letters, digits, hyphens or underscores",
                "Invalid skill name.",
                "Use the name from SKILL.md frontmatter.",
            ));
        }
        let valid = match skill.source_type {
            MarketplaceType::Local | MarketplaceType::Marketplace => {
                !skill.source.trim().is_empty() && !skill.source.chars().any(char::is_control)
            }
            MarketplaceType::Github | MarketplaceType::Remote => git_source(&skill.source)
                .is_ok_and(|git| {
                    let shorthand = !git.source.contains("://") && !git.source.starts_with("git@");
                    (skill.source_type == MarketplaceType::Github) == shorthand
                }),
        };
        if !valid {
            return Err(source.issue(
                &format!("{field}.source"),
                &skill.source,
                "a source matching its type",
                "Invalid skill source.",
                "Use owner/repo for github, a Git URL for remote, or a directory path for local.",
            ));
        }
    }
    Ok(())
}

fn validate_profiles(
    profiles: &[ProfileDeclaration],
    field: &str,
    source: &ConfigSource<'_>,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    for (index, profile) in profiles.iter().enumerate() {
        let Some((id, market)) = profile.id.split_once('@') else {
            return Err(source.issue(
                &format!("{field}[{index}].id"),
                &profile.id,
                "profile@marketplace",
                "Invalid profile selector",
                "Use the profile ID and Marketplace name.",
            ));
        };
        if !valid_identifier(id) || !valid_identifier(market) || !seen.insert(&profile.id) {
            return Err(source.issue(
                &format!("{field}[{index}].id"),
                &profile.id,
                "a unique profile@marketplace selector",
                "Invalid or duplicate profile selector",
                "Correct or remove the profile entry.",
            ));
        }
    }
    Ok(())
}

pub fn load(root: &Path) -> Result<Config> {
    let root = canonical(root).map_err(|error| {
        err(11, error.message)
            .titled("Project configuration error")
            .with_context(ErrorContext {
                file: Some(super::project_manifest(root)),
                line: None,
                field: None,
                expected: Some("an existing project configuration directory".into()),
                found: Some(root.display().to_string()),
                help: Some("Create the directory and run agentenv config to create a project configuration, or pass the correct project configuration path.".into()),
            })
    })?;
    let path = super::project_manifest(&root);
    let bytes = fs::read(&path).map_err(|e| {
        err(11, format!("Cannot read project.yaml: {e}."))
            .titled("Project configuration error")
            .with_context(ErrorContext {
                file: Some(path.clone()),
                line: None,
                field: None,
                expected: Some("a readable private project.yaml file".into()),
                found: Some(e.to_string()),
                help: Some(format!(
                    "Run 'agentenv config {}' to create a project configuration, or check file permissions.",
                    root.display()
                )),
            })
    })?;
    parse_bytes(root, &bytes)
}

pub fn validate_text(root: &Path, text: &str) -> Result<Config> {
    let root = canonical(root)?;
    parse_bytes(root, text.as_bytes())
}

fn parse_bytes(root: std::path::PathBuf, bytes: &[u8]) -> Result<Config> {
    let path = super::project_manifest(&root);
    let text = String::from_utf8_lossy(bytes);
    let diagnostic = ConfigSource::new(&path, &text);
    let direct = serde_yaml::from_slice::<Manifest>(bytes);
    let raw: Value = serde_yaml::from_slice(bytes).map_err(|e| {
        diagnostic.syntax(serde_yaml::from_slice::<Manifest>(bytes).err().unwrap_or(e))
    })?;
    let public_layout = raw.get("specification").is_some()
        || raw.get("environmentVariables").is_some()
        || raw.get("plugins").is_some()
        || raw
            .get("agents")
            .and_then(Value::as_sequence)
            .is_some_and(|agents| agents.iter().any(Value::is_mapping));
    let mut manifest: Manifest = if public_layout {
        serde_yaml::from_value(normalize_manifest(raw)).map_err(|e| diagnostic.syntax(e))?
    } else {
        direct.map_err(|e| diagnostic.syntax(e))?
    };
    if let Some(kind) = manifest.kind.as_deref().filter(|kind| *kind != "project") {
        return Err(diagnostic.issue(
            "kind",
            kind,
            "omitted",
            "Unsupported legacy manifest kind",
            "Remove kind from project.yaml.",
        ));
    }
    if manifest.api_version != super::API_VERSION {
        return Err(diagnostic.issue(
            "apiVersion",
            &manifest.api_version,
            super::API_VERSION,
            "project.yaml has an unsupported apiVersion",
            format!(
                "Set apiVersion: {} in {}.",
                super::API_VERSION,
                super::PROJECT_MANIFEST
            ),
        ));
    }
    if manifest.id.trim().is_empty() {
        return Err(diagnostic.issue(
            "id",
            "(empty)",
            "a nonempty project ID",
            "project.yaml requires a nonempty id",
            "Fill in id in project.yaml.",
        ));
    }
    if manifest.name.trim().is_empty() {
        manifest.name = manifest.id.clone();
    }
    if manifest.version.starts_with('^') || !valid_constraint(&manifest.version) {
        return Err(diagnostic.issue(
            "version",
            &manifest.version,
            "an exact SemVer value",
            "Invalid project version",
            "Use a value such as 0.1.0.",
        ));
    }
    if manifest.layout == ProjectLayout::Single {
        for (field, present) in [
            ("project.repository", manifest.project.repository.is_some()),
            (
                "specificationLocation",
                manifest.specification_location.is_some(),
            ),
        ] {
            if present {
                return Err(diagnostic.issue(field, "set", "omitted", format!("{field} is not available in a single repository"), format!("Remove {field}. The config directory is also the code and specification root.")));
            }
        }
    } else if manifest.project.repository.is_none() {
        return Err(diagnostic.issue(
            "project.repository",
            "(missing)",
            "a repository declaration",
            "Dual repository requires project.repository",
            "Select the repository type and source.",
        ));
    }
    if let Some(repository) = &manifest.project.repository {
        match repository.source_type {
            MarketplaceType::Marketplace => {
                return Err(crate::err(11, "Marketplace is only supported for skills"))
            }
            MarketplaceType::Local => {
                if repository.source.trim().is_empty() {
                    return Err(diagnostic.issue("project.repository.source", "(empty)", "a local directory path", "Local repository source is empty", "Set source to a path relative to the private project, an absolute path, or a home-relative path."));
                }
                if repository.reference.is_some() {
                    return Err(diagnostic.issue(
                        "project.repository.ref",
                        repository.reference.as_deref().unwrap_or(""),
                        "no ref for a local repository",
                        "Local repository cannot set ref",
                        "Remove ref or use a Git-backed repository type.",
                    ));
                }
            }
            MarketplaceType::Github | MarketplaceType::Remote => {
                let parsed = git_source(&repository.source).map_err(|e| {
                    diagnostic.issue(
                        "project.repository.source",
                        &repository.source,
                        if repository.source_type == MarketplaceType::Github {
                            "owner/repo"
                        } else {
                            "a Git URL"
                        },
                        format!("Invalid project.repository.source: {}", e.message),
                        "Set source to a valid Git source for the selected type.",
                    )
                })?;
                let shorthand =
                    !parsed.source.contains("://") && !parsed.source.starts_with("git@");
                if (repository.source_type == MarketplaceType::Github && !shorthand)
                    || (repository.source_type == MarketplaceType::Remote && shorthand)
                {
                    return Err(diagnostic.issue(
                        "project.repository.source",
                        &repository.source,
                        if repository.source_type == MarketplaceType::Github {
                            "owner/repo"
                        } else {
                            "a Git URL"
                        },
                        "Repository source does not match its type",
                        "Use type: github for owner/repo or type: remote for a Git URL.",
                    ));
                }
                if let Some(reference) = &repository.reference {
                    if reference.is_empty() || parsed.reference.is_some() {
                        return Err(diagnostic.issue(
                            "project.repository.ref",
                            reference,
                            "a nonempty Git ref specified in source or ref, but not both",
                            "Repository ref is empty or duplicated",
                            "Keep one nonempty ref in either source or ref.",
                        ));
                    }
                }
            }
        }
    }
    if manifest.agents.is_empty() {
        return Err(diagnostic.issue(
            "agents",
            "[]",
            "codex, claude-code, or both",
            "project.yaml requires at least one agent",
            "Add an agent under agents in project.yaml.",
        ));
    }
    let mut agent_ids = BTreeSet::new();
    for (index, agent) in manifest.agents.iter().enumerate() {
        if !matches!(agent.as_str(), "codex" | "claude-code") || !agent_ids.insert(agent) {
            return Err(diagnostic.issue(
                &format!("agents[{index}]"),
                agent,
                "unique codex and/or claude-code values",
                format!("Unsupported or duplicate agent '{agent}'. Use codex and/or claude-code."),
                "Correct the agents list in project.yaml.",
            ));
        }
    }
    let mut marketplace_sources = BTreeSet::new();
    for (index, entry) in manifest.marketplaces.iter().enumerate() {
        let prefix = format!("marketplaces[{index}]");
        if !entry.plugins && !entry.agentenv {
            return Err(diagnostic.issue(
                &format!("{prefix}.plugins"),
                "false",
                "plugins: true or agentenv: true",
                "Marketplace disables both plugin registration and AgentEnv profiles",
                "Enable at least one capability or remove the Marketplace entry.",
            ));
        }
        if !marketplace_sources.insert((entry.source_type.clone(), entry.source.clone())) {
            return Err(diagnostic.issue(
                &format!("{prefix}.source"),
                entry.source.as_str(),
                "a marketplace source declared only once",
                format!("Duplicate marketplace source '{}'.", entry.source),
                "Remove the duplicate marketplace entry.",
            ));
        }
        validate_agent_scope(
            &entry.agents,
            &manifest.agents,
            &format!("Marketplace {}", entry.source),
            &format!("{prefix}.agents"),
            &diagnostic,
        )?;
        match entry.source_type {
            MarketplaceType::Marketplace => {
                return Err(crate::err(11, "Nested Marketplace sources are unsupported"))
            }
            MarketplaceType::Local => {
                if entry.reference.is_some() || entry.sparse.is_some() {
                    let field = if entry.reference.is_some() {
                        "ref"
                    } else {
                        "sparse"
                    };
                    let found = entry
                        .reference
                        .as_deref()
                        .or(entry.sparse.as_deref())
                        .unwrap_or("");
                    return Err(diagnostic.issue(
                        &format!("{prefix}.{field}"),
                        found,
                        "no ref or sparse option for a local marketplace",
                        format!(
                            "Local marketplace '{}' cannot set ref or sparse",
                            entry.source
                        ),
                        "Remove ref and sparse, or use a Git-backed marketplace type.",
                    ));
                }
                if entry.source.trim().is_empty() {
                    return Err(diagnostic.issue(
                        &format!("{prefix}.source"),
                        "(empty)",
                        "a local directory path",
                        format!("Local marketplace '{}' needs a source path", entry.source),
                        "Set source to a directory in the private project or an absolute path.",
                    ));
                }
            }
            MarketplaceType::Github => {
                let parsed = git_source(&entry.source).map_err(|error| {
                    diagnostic.issue(
                        &format!("{prefix}.source"),
                        entry.source.as_str(),
                        "owner/repo",
                        error.message,
                        "Use GitHub owner/repo syntax for this marketplace.",
                    )
                })?;
                if !parsed.source.contains('/')
                    || parsed.source.contains("://")
                    || parsed.source.starts_with("git@")
                {
                    return Err(diagnostic.issue(
                        &format!("{prefix}.source"),
                        entry.source.as_str(),
                        "owner/repo",
                        format!("GitHub marketplace '{}' must use owner/repo", entry.source),
                        "Change source to a GitHub owner/repo value.",
                    ));
                }
            }
            MarketplaceType::Remote => {
                let parsed = git_source(&entry.source).map_err(|error| {
                    diagnostic.issue(
                        &format!("{prefix}.source"),
                        entry.source.as_str(),
                        "a Git URL",
                        error.message,
                        "Set source to a valid Git URL.",
                    )
                })?;
                if !parsed.source.contains("://") && !parsed.source.starts_with("git@") {
                    return Err(diagnostic.issue(
                        &format!("{prefix}.source"),
                        entry.source.as_str(),
                        "a Git URL",
                        "Remote Marketplace source must use a Git URL",
                        "Use type: github for owner/repo or provide an HTTPS, SSH, or file Git URL.",
                    ));
                }
            }
        }
        if entry.source_type != MarketplaceType::Local
            && entry.reference.is_some()
            && git_source(&entry.source)
                .expect("validated Git source")
                .reference
                .is_some()
        {
            return Err(diagnostic.issue(
                &format!("{prefix}.ref"),
                entry.reference.as_deref().unwrap_or(""),
                "a Git ref in source or ref, but not both",
                format!(
                    "Marketplace '{}' specifies a Git ref in both source and ref.",
                    entry.source
                ),
                "Keep the ref in one place.",
            ));
        }
        if entry.reference.as_deref().is_some_and(str::is_empty) {
            return Err(diagnostic.issue(
                &format!("{prefix}.ref"),
                "(empty)",
                "a branch, tag, or commit",
                format!("Marketplace '{}' has an empty ref", entry.source),
                "Fill in ref or remove it.",
            ));
        }
        if let Some(sparse) = &entry.sparse {
            safe_relative(sparse, "marketplace.sparse").map_err(|error| {
                diagnostic.issue(
                    &format!("{prefix}.sparse"),
                    sparse.as_str(),
                    "a safe repository-relative path",
                    error.message,
                    "Remove absolute or parent-directory components from sparse.",
                )
            })?;
        }
    }
    validate_vars(
        &manifest.project.environment_variables,
        "project.environmentVariables",
        &diagnostic,
    )?;
    validate_plugins(
        &manifest.project.plugins,
        "project.plugins",
        "project root",
        &manifest.agents,
        &diagnostic,
    )?;
    validate_skills(&manifest.project.skills, "project", &diagnostic)?;
    crate::mcp::validate_servers(&manifest.project.mcp_servers, true).map_err(|message| {
        diagnostic.issue(
            "project.mcpServers",
            "MCP definitions",
            "unique valid stdio or http servers",
            message,
            "Correct the MCP definitions or remove them.",
        )
    })?;
    crate::mcp::validate_plugin_servers(
        &manifest.project.plugin_mcp_servers,
        &manifest.project.plugins,
    )
    .map_err(|message| {
        diagnostic.issue(
            "project.pluginMcpServers",
            "Plugin MCP selections",
            "unique selections for configured plugins",
            message,
            "Select servers belonging to configured plugins.",
        )
    })?;
    validate_profiles(&manifest.project.profiles, "project.profiles", &diagnostic)?;
    for (index, rule) in manifest.project.command_rules.iter().enumerate() {
        rule.validate().map_err(|message| {
            diagnostic.issue(
                &format!("project.commandRules[{index}]"),
                &rule.command,
                "a literal command prefix and supported decision and agents",
                message,
                "Correct the command rule or remove it.",
            )
        })?;
    }
    let mut project_paths = BTreeSet::new();
    for (index, project_path) in manifest.project.paths.iter().enumerate() {
        let prefix = format!("project.paths[{index}]");
        let path = safe_relative(&project_path.path, "project path").map_err(|error| {
            diagnostic.issue(
                &format!("{prefix}.path"),
                project_path.path.as_str(),
                "a safe path relative to the code repository root",
                error.message,
                "Remove absolute or parent-directory components from the project path.",
            )
        })?;
        if !project_paths.insert(path) {
            return Err(diagnostic.issue(
                &format!("{prefix}.path"),
                project_path.path.as_str(),
                "a unique project path",
                format!("Duplicate project path '{}'.", project_path.path),
                "Remove or rename the duplicate project path entry.",
            ));
        }
        if safe_relative(&project_path.path, "project path")?
            .components()
            .all(|part| matches!(part, std::path::Component::CurDir))
        {
            return Err(diagnostic.issue(
                &format!("{prefix}.path"),
                ".",
                "a subdirectory of the code repository",
                "The repository root is configured through project",
                "Remove this path entry and configure the repository root under project.",
            ));
        }
        validate_vars(
            &project_path.environment_variables,
            &format!("{prefix}.environmentVariables"),
            &diagnostic,
        )?;
        validate_skills(&project_path.skills, &prefix, &diagnostic)?;
        validate_profiles(
            &project_path.profiles,
            &format!("{prefix}.profiles"),
            &diagnostic,
        )?;
    }
    let spec_path = &manifest.project.specification.path;
    let relative_spec = safe_relative(spec_path, "specification.path").map_err(|error| {
        diagnostic.issue(
            "project.specification.path",
            spec_path.as_str(),
            "one directory name relative to the specification root",
            error.message,
            "Use openspec or .specify as a single directory name.",
        )
    })?;
    if relative_spec.components().count() != 1 {
        return Err(diagnostic.issue(
            "project.specification.path",
            spec_path.as_str(),
            "one directory name relative to the specification root",
            "project.specification.path must name one directory under the specification root",
            "Use openspec or .specify as a single directory name.",
        ));
    }
    if manifest.project.specification.system == SpecSystem::Speckit && spec_path != ".specify" {
        return Err(diagnostic.issue(
            "project.specification.path",
            spec_path.as_str(),
            ".specify",
            "Spec Kit requires project.specification.path: .specify under the specification root.",
            "Set path: .specify and create that directory.",
        ));
    }
    if let Some(documentation) = &manifest.project.documentation {
        for (name, entry) in [
            ("arc42", &documentation.arc42),
            ("adr", &documentation.adr),
            ("project", &documentation.project),
        ] {
            let relative =
                safe_relative(&entry.path, &format!("project.documentation.{name}.path")).map_err(
                    |error| {
                        diagnostic.issue(
                            &format!("project.documentation.{name}.path"),
                            &entry.path,
                            "a specification-root-relative directory",
                            error.message,
                            "Choose a directory below the specification root.",
                        )
                    },
                )?;
            if relative.as_os_str().is_empty() {
                return Err(diagnostic.issue(
                    &format!("project.documentation.{name}.path"),
                    &entry.path,
                    "a nonempty directory path",
                    "Documentation path is empty",
                    "Choose a directory.",
                ));
            }
        }
    }
    let digest = format!("{:x}", Sha256::digest(bytes));
    Ok(Config {
        root,
        manifest,
        digest,
    })
}

#[cfg(test)]
mod marketplace_migration_tests {
    use super::*;

    #[test]
    fn legacy_custom_documentation_is_exported_as_project() {
        for yaml in [
            "specification:\n  - custom: false\n    path: handbook/context\nproject: {}\n",
            "project:\n  documentation:\n    custom: {enabled: false, path: handbook/context}\n",
        ] {
            let input: Value = serde_yaml::from_str(yaml).unwrap();
            let exported = public_manifest(input);
            let entries = exported["specification"].as_sequence().unwrap();
            let project = entries
                .iter()
                .find(|entry| entry.get("project").is_some())
                .unwrap();
            assert_eq!(project["project"].as_bool(), Some(false));
            assert_eq!(project["path"].as_str(), Some("handbook/context"));
            assert!(!entries.iter().any(|entry| entry.get("custom").is_some()));
        }
    }

    #[test]
    fn omitted_documentation_keeps_custom_default_without_enabling_other_sources() {
        let input: Value = serde_yaml::from_str(
            "apiVersion: uae@v2\nid: example\nprojectLayout: single\nagents: [codex]\nproject:\n  specification: {type: openspec, path: openspec}\n",
        )
        .unwrap();
        let exported = public_manifest(input.clone());
        let sections = exported["specification"].as_sequence().unwrap();
        assert_eq!(sections[0]["arc42"].as_bool(), Some(false));
        assert_eq!(sections[1]["adr"].as_bool(), Some(false));
        assert_eq!(sections[2]["project"].as_bool(), Some(true));
        let config = validate_text(
            &std::env::temp_dir(),
            &serde_yaml::to_string(&exported).unwrap(),
        )
        .unwrap();
        let docs = config.manifest.project.documentation.unwrap();
        assert!(!docs.arc42.enabled && !docs.adr.enabled && docs.project.enabled);
    }

    #[test]
    fn missing_or_blank_project_name_falls_back_to_id() {
        let root = std::env::temp_dir();
        for name in ["", "name: '  '\n"] {
            let manifest = format!(
                "apiVersion: uae@v2\nid: example\n{name}projectLayout: single\nagents: [codex]\nproject:\n  specification: {{type: openspec, path: openspec}}\n"
            );
            let config = validate_text(&root, &manifest).unwrap();
            assert_eq!(config.manifest.name, "example");
        }
    }

    #[test]
    fn legacy_artefacts_are_converted_and_plugin_setting_is_preserved() {
        let input: Value = serde_yaml::from_str(
            "marketplaces:\n  - type: local\n    source: market\n    artefacts:\n      - agents: false\n      - plugins: false\n",
        )
        .unwrap();
        let normalized = normalize_manifest(input);
        let market = &normalized["marketplaces"][0];
        assert_eq!(market["artefacts"], Value::Sequence(vec![]));
        assert_eq!(market["plugins"].as_bool(), Some(false));
    }

    #[test]
    fn public_yaml_indents_nested_sequences_and_round_trips() {
        let input: Value = serde_yaml::from_str(
            "agents: [codex, claude-code]\nmarketplaces:\n  - type: local\n    source: ./market\n    artefacts: [agents, plugins, skills]\nproject:\n  repository: {type: local, source: .}\n  paths:\n    - path: frontend\n      skills:\n        - type: local\n          source: ./skills\n          name: example\n",
        ).unwrap();
        let expected = public_manifest(input.clone());
        let text = serialize_manifest(input).unwrap();
        assert!(!text.contains("agents:"), "{text}");
        assert!(text.contains("  - type: local"), "{text}");
        assert!(
            text.contains("artefacts: [agents, plugins, skills]"),
            "{text}"
        );
        assert_eq!(serde_yaml::from_str::<Value>(&text).unwrap(), expected);
    }
}
