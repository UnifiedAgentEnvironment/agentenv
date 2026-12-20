use super::mapping::validate_parent;
use super::skills::{Resolved, Selection};
use crate::config::{agent_directory, Config};
use crate::profiles;
use crate::{err, Result};
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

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

fn guidance(config: &Config, selection: &Selection, resolved: &Resolved) -> String {
    let scope = if selection.path == "." {
        "the repository root".to_owned()
    } else {
        format!("`{}/`", selection.path)
    };
    let mut table = format!(
        "## Skill rules and scope (required)\n\nFor tasks affecting files in {scope}, use only skills from the allowed root plugins and standalone skills listed below. Do not use any other skill, including personal skills or skills from another project path, even if your agent has loaded them. A plugin-bundled skill is allowed only if its root plugin is listed below and installed for your agent. Read the relevant `SKILL.md` before using an allowed skill. If a selected path skill is not in your automatically loaded skill list, read its `<declared-scope>/.agents/skills/<skill-name>/SKILL.md` (Codex) or `<declared-scope>/.claude/skills/<skill-name>/SKILL.md` (Claude Code) directly. For repository-wide skills, omit `<declared-scope>/`.\n\n### Allowed root plugins\n\n| Plugin | Agents |\n| --- | --- |\n"
    );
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
    if !documentation.arc42.enabled && !documentation.adr.enabled {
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
    if config.manifest.project.specification.enabled {
        text.push_str(&format!(
            "- Specifications: `{}` (required behavior and workflows).\n",
            config.manifest.project.specification.path
        ));
    }
    text.push_str("\nWhen these sources conflict, follow ADRs first, then Arc42, then specifications. Surface unresolved conflicts before making a change.\n\n");
    text
}

fn with_base(base: Option<&str>, instructions: &[u8]) -> Vec<u8> {
    let mut result = base.unwrap_or_default().as_bytes().to_vec();
    if !result.is_empty() && !instructions.is_empty() {
        if !result.ends_with(b"\n") {
            result.push(b'\n');
        }
        if !result.ends_with(b"\n\n") {
            result.push(b'\n');
        }
    }
    result.extend_from_slice(instructions);
    result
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
    if config.manifest.agents.is_empty() && documentation_guidance(config).is_empty() {
        return Ok(artifacts);
    }
    let codex = config.manifest.agents.iter().any(|agent| agent == "codex");
    let claude = config
        .manifest
        .agents
        .iter()
        .any(|agent| agent == "claude-code");
    let documentation = documentation_guidance(config);
    for (root, selection) in roots.iter().zip(&resolved.selections) {
        let codex_base = if codex {
            load_templates(
                &config.root,
                root,
                &selection.path,
                "codex",
                "AGENTS.md",
                &mut artifacts,
            )?
        } else {
            None
        };
        let claude_base = if claude {
            load_templates(
                &config.root,
                root,
                &selection.path,
                "claude-code",
                "CLAUDE.md",
                &mut artifacts,
            )?
        } else {
            None
        };
        let is_root = selection.path == ".";
        let profile_instructions = |agent: &str| {
            let mut text = String::new();
            for profile in active_profiles.iter().filter(|p| {
                p.scope == selection.path
                    && (p.profile.agents.is_empty() || p.profile.agents.iter().any(|a| a == agent))
            }) {
                if let Some(instructions) = profile
                    .profile
                    .agent_files
                    .get(agent)
                    .and_then(|f| f.instructions.as_deref())
                {
                    text.push_str(&format!(
                        "\n## Profile: {}\n\n{}\n",
                        profile.profile.name, instructions
                    ));
                }
            }
            text
        };
        let codex_profiles = profile_instructions("codex");
        let claude_profiles = profile_instructions("claude-code");
        let common_needed = !selection.skills.is_empty()
            || (is_root && !config.manifest.project.plugins.is_empty())
            || (is_root && !documentation.is_empty())
            || codex_base.is_some()
            || claude_base.is_some()
            || !codex_profiles.is_empty()
            || !claude_profiles.is_empty();
        if common_needed {
            let mut common = String::new();
            if is_root {
                common.push_str(&documentation);
            }
            common.push_str(&guidance(config, selection, resolved));
            let imports_agents = claude_base.as_deref().is_some_and(|text| {
                text.lines()
                    .any(|line| matches!(line.trim(), "@AGENTS.md" | "@./AGENTS.md"))
            });
            if codex || (imports_agents && codex_profiles.is_empty() && claude_profiles.is_empty())
            {
                let instructions = format!("{codex_profiles}\n{common}");
                artifacts.insert(
                    root.join("AGENTS.md"),
                    with_base(codex_base.as_deref(), instructions.as_bytes()),
                );
            }
            if claude {
                let base = claude_base.as_deref();
                let imports_agents = base.is_some_and(|text| {
                    text.lines()
                        .any(|line| matches!(line.trim(), "@AGENTS.md" | "@./AGENTS.md"))
                });
                let instructions = format!("{claude_profiles}\n{common}");
                let output =
                    if imports_agents && codex_profiles.is_empty() && claude_profiles.is_empty() {
                        base.expect("importing template").as_bytes().to_vec()
                    } else if imports_agents {
                        // Expand the import with the shared guidance and this agent's profiles.
                        // Importing the generated Codex file would expose Codex-only profiles.
                        let imported = with_base(codex_base.as_deref(), instructions.as_bytes());
                        let imported = String::from_utf8_lossy(&imported);
                        base.expect("importing template")
                            .lines()
                            .map(|line| {
                                if matches!(line.trim(), "@AGENTS.md" | "@./AGENTS.md") {
                                    imported.as_ref()
                                } else {
                                    line
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                            .into_bytes()
                    } else if base.is_none()
                        && codex_base.is_none()
                        && codex_profiles.is_empty()
                        && claude_profiles.is_empty()
                        && codex
                    {
                        b"@AGENTS.md\n".to_vec()
                    } else {
                        with_base(base, instructions.as_bytes())
                    };
                artifacts.insert(root.join("CLAUDE.md"), output);
            }
            if !codex && !claude && !documentation.is_empty() && is_root {
                artifacts.insert(root.join("AGENTS.md"), common.into_bytes());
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
