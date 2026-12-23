use super::mapping::validate_parent;
use super::skills::{Resolved, Selection};
use crate::config::{agent_directory, Config};
use crate::profiles;
use crate::{err, Result};
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn is_instruction_template(root: &Path, path: &Path) -> bool {
    let agents = agent_directory(root, "");
    path == agents.join("AGENTS.md")
        || (path.starts_with(agents.join("paths"))
            && path.file_name().is_some_and(|name| name == "AGENTS.md"))
}

/// Find empty private templates, including templates for paths no longer selected.
pub(crate) fn empty_instruction_templates(root: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let agents = agent_directory(root, "");
    let shared = agents.join("AGENTS.md");
    validate_parent(&shared, root)?;
    let mut candidates = vec![shared];
    let mut directories = vec![agents.join("paths")];
    while let Some(directory) = directories.pop() {
        match fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(err(
                    14,
                    format!("Cannot inspect {}: {error}", directory.display()),
                ))
            }
        }
        let entries = fs::read_dir(&directory)
            .map_err(|error| err(14, format!("Cannot read {}: {error}", directory.display())))?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                err(14, format!("Cannot read {}: {error}", directory.display()))
            })?;
            let kind = entry.file_type().map_err(|error| {
                err(
                    14,
                    format!("Cannot inspect {}: {error}", entry.path().display()),
                )
            })?;
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() && entry.file_name() == "AGENTS.md" {
                candidates.push(entry.path());
            }
        }
    }

    let mut empty = Vec::new();
    for path in candidates {
        validate_parent(&path, root)?;
        // Never follow or remove a symbolic link.
        if fs::symlink_metadata(&path).is_ok_and(|metadata| !metadata.is_file()) {
            continue;
        }
        if let Some(bytes) = super::mapping::read_copy(&path)? {
            if std::str::from_utf8(&bytes).is_ok_and(|text| text.trim().is_empty()) {
                empty.push((path, bytes));
            }
        }
    }
    empty.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(empty)
}

pub(super) fn read_optional(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => fs::read_to_string(path)
            .map(Some)
            .map_err(|e| err(14, format!("Cannot read {}: {e}", path.display()))),
        Ok(_) => Err(err(14, format!("{} already exists and is not a regular file. Review this destination before running agentenv apply.", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(14, format!("Cannot inspect {}: {e}", path.display()))),
    }
}

fn contents(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => fs::read(path)
            .map(Some)
            .map_err(|e| err(14, format!("Cannot read template {}: {e}", path.display()))),
        Ok(_) => Err(err(
            14,
            format!(
                "Instruction template {} must be a regular file.",
                path.display()
            ),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(
            14,
            format!("Cannot inspect template {}: {e}", path.display()),
        )),
    }
}

fn table_value(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('`', "\\`")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn markdown_path(path: &str) -> String {
    let mut encoded = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            use std::fmt::Write;
            write!(encoded, "%{byte:02X}").expect("writing to a string");
        }
    }
    encoded
}

fn project_path_guidance(
    resolved: &Resolved,
    roots: &[PathBuf],
    artifacts: &BTreeMap<PathBuf, Vec<u8>>,
) -> String {
    let paths = resolved
        .selections
        .iter()
        .zip(roots)
        .filter(|(selection, _)| selection.path != ".")
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return String::new();
    }
    let mut text = String::from("## Project paths\n\nWhere a path has an instruction file, read it before changing files there. It can include additional project instructions, profile guidance and skill rules. Selected command rules are registered at project root.\n\n");
    for (selection, root) in paths {
        let label = selection
            .path
            .replace('\\', "\\\\")
            .replace('[', "\\[")
            .replace(']', "\\]");
        if artifacts.contains_key(&root.join("AGENTS.md")) {
            let destination = markdown_path(&format!("{}/AGENTS.md", selection.path));
            text.push_str(&format!("- [{label}]({destination})\n"));
        } else {
            text.push_str(&format!("- {label}\n"));
        }
    }
    text.push('\n');
    text
}

fn guidance(config: &Config, selection: &Selection, resolved: &Resolved) -> String {
    let scope = if selection.path == "." {
        "the repository root".to_owned()
    } else {
        format!("`{}/`", selection.path)
    };
    let mut table = String::new();
    table.push_str(&format!(
        "## Skill rules and scope (required)\n\nFor tasks affecting files in {scope}, use only skills from the allowed root plugins and standalone skills listed below. Do not use any other skill, including personal skills or skills from another project path, even if your agent has loaded them. A plugin-bundled skill is allowed only if its root plugin is listed below and installed for your agent. Read the relevant `SKILL.md` before using an allowed skill. If a selected path skill is not in your automatically loaded skill list, read its `<declared-scope>/.agents/skills/<skill-name>/SKILL.md` (Codex) or `<declared-scope>/.claude/skills/<skill-name>/SKILL.md` (Claude Code) directly. For repository-wide skills, omit `<declared-scope>/`.\n\n### Allowed root plugins\n\n| Plugin | Agents |\n| --- | --- |\n"
    ));
    if config.manifest.project.plugins.is_empty() {
        table.push_str("| None | — |\n");
    }
    for plugin in &config.manifest.project.plugins {
        let agents = if plugin.agents.is_empty() {
            config.manifest.agents.join(", ")
        } else {
            plugin.agents.join(", ")
        };
        table.push_str(&format!(
            "| {} | {} |\n",
            table_value(&plugin.id),
            table_value(&agents)
        ));
    }
    table.push_str("\n### Allowed standalone skills\n\n| Skill | Description | Declared scope | Source |\n| --- | --- | --- | --- |\n");
    if selection.skills.is_empty() {
        table.push_str("| None | — | — | — |\n");
    }
    for skill in selection.skills.values() {
        let scope = if skill.scope == "." {
            "Repository-wide"
        } else {
            &skill.scope
        };
        table.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            table_value(&skill.name),
            table_value(&skill.description),
            table_value(scope),
            table_value(&format!(
                "{}: {}",
                skill.source_kind, skill.source_reference
            )),
        ));
    }
    let mut forbidden = BTreeSet::new();
    for other in &resolved.selections {
        for skill in other.skills.values() {
            if skill.scope != "." && !selection.skills.contains_key(&skill.name) {
                forbidden.insert((skill.name.as_str(), skill.scope.as_str()));
            }
        }
    }
    table.push_str("\n### Skills from other paths: do not use here\n\nThese skills are excluded for this scope, even if they are visible or automatically loaded.\n\n| Skill | Declared scope |\n| --- | --- |\n");
    if forbidden.is_empty() {
        table.push_str("| None | — |\n");
    }
    for (name, scope) in forbidden {
        table.push_str(&format!(
            "| {} | {} |\n",
            table_value(name),
            table_value(scope)
        ));
    }
    table
}

fn documentation_guidance(config: &Config) -> String {
    let Some(documentation) = &config.manifest.project.documentation else {
        return String::new();
    };
    if !documentation.arc42.enabled && !documentation.adr.enabled && !documentation.project.enabled
    {
        return String::new();
    }
    let mut text = String::from("## Architecture and specification sources\n\nBefore changing behavior or architecture, consult the relevant sources:\n\n");
    if documentation.adr.enabled {
        text.push_str(&format!(
            "- ADRs: `{}` (decisions and their rationale).\n",
            documentation.adr.path
        ));
    }
    if documentation.arc42.enabled {
        text.push_str(&format!(
            "- Arc42: `{}` (architecture overview and constraints).\n",
            documentation.arc42.path
        ));
    }
    if documentation.project.enabled {
        text.push_str(&format!(
            "- Project documentation: `{}` (additional project context).\n",
            documentation.project.path
        ));
    }
    if config.manifest.project.specification.enabled {
        text.push_str(&format!(
            "- Specifications: `{}` (required behavior and workflows).\n",
            config.manifest.project.specification.path
        ));
    }
    text.push_str("\nWhen these sources conflict, follow ADRs first, then Arc42, then specifications. Surface unresolved conflicts before making a change.\n\n");
    text
}

fn with_base(base: Option<&str>, instructions: &str) -> Option<Vec<u8>> {
    let mut result = base.unwrap_or_default().to_owned();
    if !result.is_empty() && !instructions.is_empty() {
        if !result.ends_with('\n') {
            result.push('\n');
        }
        if !result.ends_with("\n\n") {
            result.push('\n');
        }
    }
    result.push_str(instructions);
    (!result.trim().is_empty()).then(|| result.into_bytes())
}

fn load_templates(
    config_root: &Path,
    target: &Path,
    scope: &str,
    agent_id: &str,
    filename: &str,
    artifacts: &mut BTreeMap<PathBuf, Vec<u8>>,
) -> Result<Option<String>> {
    let directory = agent_directory(config_root, agent_id);
    let directory = if scope == "." {
        directory
    } else {
        directory.join("paths").join(scope)
    };
    let template = directory.join(filename);
    validate_parent(&template, config_root)?;
    let base = read_optional(&template)?;
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(base),
        Err(e) => {
            return Err(err(
                14,
                format!(
                    "Cannot read template directory {}: {e}",
                    directory.display()
                ),
            ))
        }
    };
    for entry in entries {
        let entry =
            entry.map_err(|e| err(14, format!("Cannot read {}: {e}", directory.display())))?;
        let name = entry.file_name();
        let path = entry.path();
        if name == "AGENTS.md"
            || name == "CLAUDE.md"
            || path.extension().is_none_or(|ext| ext != "md")
        {
            continue;
        }
        let Some(bytes) = contents(&path)? else {
            continue;
        };
        match artifacts.entry(target.join(name)) {
            Entry::Vacant(entry) => {
                entry.insert(bytes);
            }
            Entry::Occupied(entry) if entry.get() == &bytes => {}
            Entry::Occupied(entry) => {
                return Err(err(
                    14,
                    format!("Agent templates differ for {}.", entry.key().display()),
                ));
            }
        }
    }
    Ok(base)
}

pub(super) fn plan(
    config: &Config,
    roots: &[PathBuf],
    resolved: &Resolved,
    active_profiles: &[profiles::ActiveProfile],
    git: bool,
) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut artifacts = BTreeMap::new();
    if config.manifest.agents.is_empty()
        && !config
            .manifest
            .project
            .documentation
            .as_ref()
            .is_some_and(|docs| docs.arc42.enabled || docs.adr.enabled)
    {
        return Ok(artifacts);
    }
    let codex = config.manifest.agents.iter().any(|agent| agent == "codex");
    let claude = config
        .manifest
        .agents
        .iter()
        .any(|agent| agent == "claude-code");
    let documentation = documentation_guidance(config);
    // Generate scoped files first so the root overview only links to files
    // that will actually be present.
    for (root, selection) in roots.iter().zip(&resolved.selections).rev() {
        let base = load_templates(
            &config.root,
            root,
            &selection.path,
            "",
            "AGENTS.md",
            &mut artifacts,
        )?;
        let template = if selection.path == "." {
            config.root.join(".agentenv/agents/AGENTS.md")
        } else {
            config
                .root
                .join(".agentenv/agents/paths")
                .join(&selection.path)
                .join("AGENTS.md")
        };
        // Preserve supplemental Markdown while requiring an explicit migration
        // of old instruction templates.
        for (enabled, agent, filename) in [
            (codex, "codex", "AGENTS.md"),
            (claude, "claude-code", "CLAUDE.md"),
        ] {
            if !enabled {
                continue;
            }
            let legacy = load_templates(
                &config.root,
                root,
                &selection.path,
                agent,
                filename,
                &mut artifacts,
            )?;
            if let Some(text) = legacy {
                let import_only = text.lines().all(|line| {
                    line.trim().is_empty()
                        || (agent == "claude-code"
                            && matches!(line.trim(), "@AGENTS.md" | "@./AGENTS.md"))
                });
                if !import_only && base.as_deref() != Some(text.as_str()) {
                    let directory = agent_directory(&config.root, agent);
                    let directory = if selection.path == "." {
                        directory
                    } else {
                        directory.join("paths").join(&selection.path)
                    };
                    return Err(err(
                        14,
                        format!(
                            "Move legacy {agent} instructions in scope {} from {} to {} before applying.",
                            selection.path,
                            directory.join(filename).display(),
                            template.display()
                        ),
                    ));
                }
            }
        }
        let is_root = selection.path == ".";
        let mut profile_text = String::new();
        for profile in active_profiles.iter().filter(|p| p.scope == selection.path) {
            if let Some(instructions) = profile
                .profile
                .instructions
                .as_deref()
                .filter(|instructions| !instructions.trim().is_empty())
            {
                profile_text.push_str(&format!(
                    "\n## Profile: {}\n\n{}\n",
                    profile.profile.name, instructions
                ));
            }
        }
        let common_needed = !selection.skills.is_empty()
            || (is_root && !config.manifest.project.plugins.is_empty())
            || (is_root && !documentation.is_empty())
            || (is_root && resolved.selections.len() > 1)
            || resolved
                .selections
                .iter()
                .any(|scope| !scope.skills.is_empty())
            || base.as_deref().is_some_and(|text| !text.trim().is_empty())
            || !profile_text.is_empty();
        if common_needed && (codex || claude || !documentation.is_empty()) {
            let mut common = String::new();
            if is_root {
                common.push_str(&project_path_guidance(resolved, roots, &artifacts));
                common.push_str(&documentation);
            }
            common.push_str(&profile_text);
            common.push_str(&guidance(config, selection, resolved));
            let base = base.as_deref().filter(|text| !text.trim().is_empty());
            if let Some(contents) = with_base(base, &common) {
                artifacts.insert(root.join("AGENTS.md"), contents);
            }
        }
        for skill in selection
            .skills
            .values()
            .filter(|skill| skill.scope == selection.path)
        {
            for (enabled, directory) in [(codex, ".agents/skills"), (claude, ".claude/skills")] {
                if enabled {
                    for (file, bytes) in &resolved.files[&skill.identity] {
                        artifacts.insert(
                            root.join(directory).join(&skill.name).join(file),
                            bytes.clone(),
                        );
                    }
                }
            }
        }
    }
    let git_hooks = roots[0].join(".agentenv/git-hooks");
    for (path, bytes) in profiles::hook_artifacts(config, roots, active_profiles)? {
        if !git && path.starts_with(&git_hooks) {
            continue;
        }
        if artifacts.insert(path.clone(), bytes).is_some() {
            return Err(err(
                14,
                format!(
                    "Profile hook output conflicts with another managed file: {}",
                    path.display()
                ),
            ));
        }
    }
    Ok(artifacts)
}
