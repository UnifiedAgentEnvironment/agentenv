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
    let claude = root.join(".claude/settings.json");
    let codex = root.join(".codex/config.toml");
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
