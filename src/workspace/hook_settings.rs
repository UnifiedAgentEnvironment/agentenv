use super::mapping::{read_copy, tracked, validate_parent};
use super::state::Workspace;
use crate::config::Config;
use crate::hook_settings::{self, Ownership};
use crate::profiles::{self, ActiveProfile};
use crate::{err, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(super) struct Edit {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

pub(super) struct Plan {
    pub ownership: Ownership,
    pub files: Vec<Edit>,
    pub exclusions: Vec<PathBuf>,
    pub legacy: Option<PathBuf>,
}

pub(super) fn plan(
    config: &Config,
    root: &Path,
    active: &[ActiveProfile],
    workspace: &Workspace,
    git: bool,
) -> Result<Plan> {
    let mut ownership = workspace.hook_settings.clone();
    let mut files = Vec::new();
    let mut exclusions = Vec::new();
    // Migration backups and ownership records can contain machine-local settings.
    // Keep tracked files intact and exclude only AgentEnv's reserved paths.
    if git {
        let migrating = crate::runtime::project_migration_needed(config);
        for (agent, directory, names) in [
            (
                "codex",
                ".codex",
                &["legacy-config.toml", "legacy-managed.rules"][..],
            ),
            (
                "claude-code",
                ".claude",
                &[
                    "legacy-settings.json",
                    "command-rules.json",
                    "default-settings-keys.json",
                    "hooks.json",
                ][..],
            ),
        ] {
            // Enabled agents already exclude their ownership directory below.
            if config.manifest.agents.iter().any(|entry| entry == agent) {
                continue;
            }
            for name in names {
                let relative = Path::new(directory).join(".agentenv").join(name);
                if (migrating || root.join(&relative).exists()) && !tracked(root, &relative)? {
                    exclusions.push(relative);
                }
            }
        }
    }
    let claude = root.join(".claude/settings.json");
    let codex = root.join(".codex/config.toml");
    // Generated project settings and ownership files can contain local paths.
    // Keep newly created outputs local while preserving tracked project files.
    if git {
        let relative = Path::new(".mcp.json");
        let already_excluded = workspace
            .exclusions
            .iter()
            .any(|entry| Path::new(entry).ends_with(relative));
        if config
            .manifest
            .agents
            .iter()
            .any(|agent| agent == "claude-code")
            && (!root.join(relative).exists() || already_excluded)
            && !tracked(root, relative)?
        {
            exclusions.push(relative.to_path_buf());
        }
        for (agent, paths) in [
            (
                "claude-code",
                &[".claude/settings.json", ".claude/.agentenv"][..],
            ),
            (
                "codex",
                &[
                    ".codex/config.toml",
                    ".codex/rules/agentenv-managed.rules",
                    ".codex/.agentenv",
                ][..],
            ),
        ] {
            if !config
                .manifest
                .agents
                .iter()
                .any(|enabled| enabled == agent)
            {
                continue;
            }
            for name in paths {
                let relative = Path::new(name);
                let internal = name.ends_with("/.agentenv");
                let tracked = tracked(root, relative)?;
                if internal && tracked {
                    return Err(err(14, format!(
                        "AgentEnv ownership directory {} contains tracked files. Remove them from the Git index before applying.",
                        root.join(relative).display()
                    )));
                }
                let already_excluded = workspace
                    .exclusions
                    .iter()
                    .any(|entry| entry.ends_with(name));
                if (internal || !root.join(relative).exists() || already_excluded) && !tracked {
                    exclusions.push(relative.to_path_buf());
                }
            }
        }
    }
    let legacy = workspace
        .copies
        .iter()
        .find(|r| r.path == claude)
        .map(|r| r.path.clone());
    let claude_settings = profiles::ai_hook_settings(config, root, active, "claude-code")?;
    let codex_settings = profiles::ai_hook_settings(config, root, active, "codex")?;
    if claude_settings.is_some() || !ownership.claude.is_empty() || legacy.is_some() {
        validate_parent(&claude, root)?;
        let before = read_copy(&claude)?;
        let original: Value = match &before {
            Some(bytes) => serde_json::from_slice(bytes)
                .map_err(|e| err(14, format!("Invalid {}: {e}", claude.display())))?,
            None => serde_json::json!({}),
        };
        if let Some(record) = workspace.copies.iter().find(|r| r.path == claude) {
            if before.as_ref().is_some_and(|bytes| !record.matches(bytes)) {
                return Err(err(
                    14,
                    format!("Legacy managed file {} was modified.", claude.display()),
                ));
            }
            ownership.claude = hook_settings::groups(Some(&original));
            ownership.claude_created = true;
        }
        let desired = hook_settings::groups(claude_settings.as_ref());
        let (next, owned) =
            hook_settings::reconcile_claude(&claude, &original, &ownership.claude, &desired)?;
        let created = ownership.claude_created || before.is_none();
        let after = if created && next.as_object().is_some_and(|o| o.is_empty()) {
            None
        } else if next == original {
            before.clone()
        } else {
            let mut bytes = serde_json::to_vec_pretty(&next).map_err(|e| err(14, e.to_string()))?;
            bytes.push(b'\n');
            Some(bytes)
        };
        ownership.claude = owned;
        ownership.claude_created = created && !desired.is_empty();
        if git && ownership.claude_created && !tracked(root, Path::new(".claude/settings.json"))? {
            exclusions.push(PathBuf::from(".claude/settings.json"));
        }
        files.push(Edit {
            path: claude,
            before,
            after,
        });
    }
    let desired =
        hook_settings::codex_states(&root.join(".codex/hooks.json"), codex_settings.as_ref())?;
    if !desired.is_empty() || !ownership.codex.is_empty() {
        validate_parent(&codex, root)?;
        let before = read_copy(&codex)?;
        let original = match &before {
            Some(bytes) => std::str::from_utf8(bytes)
                .map_err(|e| err(14, format!("Invalid {}: {e}", codex.display())))?,
            None => "",
        };
        let (next, owned) =
            hook_settings::reconcile_codex(&codex, original, &ownership.codex, &desired)?;
        let created = ownership.codex_created || before.is_none();
        let empty = next
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| err(14, e.to_string()))?
            .as_table()
            .is_empty();
        let after = if created && empty {
            None
        } else if next == original {
            before.clone()
        } else {
            Some(next.into_bytes())
        };
        ownership.codex = owned;
        ownership.codex_created = created && !desired.is_empty();
        if git && ownership.codex_created && !tracked(root, Path::new(".codex/config.toml"))? {
            exclusions.push(PathBuf::from(".codex/config.toml"));
        }
        files.push(Edit {
            path: codex,
            before,
            after,
        });
    }
    Ok(Plan {
        ownership,
        files,
        exclusions,
        legacy,
    })
}
