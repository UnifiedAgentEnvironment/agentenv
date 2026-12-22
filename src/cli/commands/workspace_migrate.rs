use super::super::*;
use super::apply;
use serde::Serialize;
use std::io::{self, Write};
use std::path::Path;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Migration {
    project: String,
    config_dir: PathBuf,
    target: Option<PathBuf>,
    status: &'static str,
    reason: Option<String>,
}

fn inspect(workspace: &workspace::Workspace) -> Result<Option<Migration>> {
    let config = config::load(&workspace.config_root)?;
    let pending = workspace::migration_pending(workspace)?;
    let storage = runtime::validate_storage_migration(&config.root);
    let missing_storage =
        workspace.target_root.is_some() && !runtime::storage_structure_current(&config.root);
    if !pending
        && !missing_storage
        && !runtime::project_migration_needed(&config)
        && storage.is_ok()
    {
        return Ok(None);
    }
    let validation = (|| {
        storage?;
        let target = workspace.target_root.as_deref().ok_or_else(|| {
            err(
                10,
                "Workspace has no registered target. Restore or configure it before migrating.",
            )
        })?;
        workspace::validate_binding(&config, workspace, Some(target))?;
        workspace::validate_checkout(&config, target)?;
        for agent in &config.manifest.agents {
            let executable = if agent == "claude-code" {
                "claude"
            } else {
                "codex"
            };
            if agentenv::find_executable(executable).is_none() {
                return Err(err(
                    15,
                    format!("Install {executable} before migrating this workspace."),
                ));
            }
        }
        Ok(())
    })();
    Ok(Some(Migration {
        project: workspace.project_id.clone(),
        config_dir: workspace.config_root.clone(),
        target: workspace.target_root.clone(),
        status: if validation.is_ok() {
            "ready"
        } else {
            "blocked"
        },
        reason: validation.err().map(|error| error.message),
    }))
}

fn consent() -> Result<bool> {
    eprint!("Migrate and reapply these workspaces? [y/N] ");
    io::stderr()
        .flush()
        .map_err(|error| err(1, error.to_string()))?;
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|error| err(1, error.to_string()))?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

pub(crate) fn run(args: &Args) -> Result<i32> {
    let mut dry_run = false;
    let mut yes = false;
    let mut requested = None;
    for arg in &args.command[2..] {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--yes" => yes = true,
            value if value.starts_with('-') => {
                return Err(err(2, format!("Unknown migration option {value}")))
            }
            value if requested.is_none() => requested = Some(config::canonical(Path::new(value))?),
            _ => {
                return Err(err(
                    2,
                    "Usage: agentenv workspace migrate [CONFIG_DIR] [--dry-run|--yes]",
                ))
            }
        }
    }
    let mut entries = workspace::list()?;
    if let Some(root) = &requested {
        entries.retain(|entry| &entry.config_root == root);
        if entries.is_empty() {
            return Err(err(
                10,
                format!("No registered workspace for {}.", root.display()),
            ));
        }
    }
    let mut plans = Vec::new();
    let mut ready = Vec::new();
    for entry in entries {
        match inspect(&entry) {
            Ok(Some(plan)) => {
                if plan.status == "ready" {
                    ready.push(entry);
                }
                plans.push(plan);
            }
            Ok(None) => {}
            Err(error) => plans.push(Migration {
                project: entry.project_id,
                config_dir: entry.config_root,
                target: entry.target_root,
                status: "blocked",
                reason: Some(error.message),
            }),
        }
    }
    if !args.json && !args.quiet {
        for plan in &plans {
            eprintln!(
                "{} · {} · {}{}",
                plan.status,
                plan.project,
                plan.config_dir.display(),
                plan.reason
                    .as_ref()
                    .map(|reason| format!(" · {reason}"))
                    .unwrap_or_default()
            );
        }
    }
    let approved = if dry_run || ready.is_empty() {
        false
    } else if yes {
        true
    } else if !args.json && !args.quiet && console::is_interactive() {
        consent()?
    } else {
        false
    };
    let mut results = Vec::new();
    let mut failed = plans.iter().any(|plan| plan.status == "blocked");
    if approved {
        for entry in ready {
            let result = (|| {
                workspace::begin_migration(&entry)?;
                let target = entry
                    .target_root
                    .as_ref()
                    .ok_or_else(|| err(10, "Workspace target is missing."))?;
                let apply_args = Args {
                    json: false,
                    quiet: args.json || args.quiet,
                    progress_mode: args.progress_mode,
                    command: vec![
                        "apply".into(),
                        entry.config_root.display().to_string(),
                        "--target".into(),
                        target.display().to_string(),
                    ],
                };
                let code = apply::run(&apply_args)?;
                if code != 0 {
                    return Err(err(code, "Workspace apply failed."));
                }
                let config = config::load(&entry.config_root)?;
                if runtime::project_migration_needed(&config)
                    || !runtime::storage_structure_current(&config.root)
                {
                    return Err(err(
                        15,
                        "Legacy configuration remains after apply. Review the workspace and retry.",
                    ));
                }
                workspace::finish_migration(&entry)
            })();
            let (status, reason) = match result {
                Ok(()) => ("migrated", None),
                Err(error) => {
                    failed = true;
                    ("failed", Some(error.message))
                }
            };
            if !args.json && !args.quiet {
                eprintln!(
                    "{status} · {}{}",
                    entry.project_id,
                    reason
                        .as_ref()
                        .map(|text| format!(" · {text}"))
                        .unwrap_or_default()
                );
            }
            results.push(json!({"project": entry.project_id, "configDir": entry.config_root, "status": status, "reason": reason}));
        }
    } else if !dry_run && !ready.is_empty() && !args.json && !args.quiet {
        eprintln!("No workspaces changed. Run 'agentenv workspace migrate' to migrate later.");
    }
    if plans.is_empty() && !args.json && !args.quiet {
        eprintln!("No workspace migrations needed.");
    }
    let code = i32::from(failed && !dry_run);
    if args.json {
        presentation::emit(
            args,
            "workspace migrate",
            json!({
                "dryRun": dry_run, "approved": approved, "consentRequired": !dry_run && !yes && !approved && plans.iter().any(|plan| plan.status == "ready"),
                "workspaces": plans, "results": results
            }),
            code,
        );
    }
    Ok(code)
}
