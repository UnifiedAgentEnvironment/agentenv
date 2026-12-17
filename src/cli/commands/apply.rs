use super::super::*;

pub(crate) fn run(args: &Args) -> Result<i32> {
    let mut dry_run = false;
    let mut private = None;
    let mut target_arg = None;
    let mut values = args.command[1..].iter();
    while let Some(value) = values.next() {
        match value.as_str() {
            "--dry-run" => dry_run = true,
            "--target" => {
                target_arg = Some(PathBuf::from(
                    values
                        .next()
                        .ok_or_else(|| err(2, "--target needs a path"))?,
                ))
            }
            value if value.starts_with('-') => {
                return Err(err(2, format!("Unknown apply option {value}")))
            }
            value if private.is_none() => private = Some(PathBuf::from(value)),
            _ => {
                return Err(err(
                    2,
                    "Usage: agentenv apply [PROJECT_CONFIG_DIR] [--target PROJECT_REPOSITORY_DIR] [--dry-run]",
                ))
            }
        }
    }
    let registered = if private.is_none() {
        selected().ok()
    } else {
        None
    };
    let private = private
        .or_else(|| registered.as_ref().map(|w| w.config_root.clone()))
        .unwrap_or(cwd()?);
    let config = if dry_run {
        config::load(&private)?
    } else {
        config::load_for_apply(&private)?
    };
    let local = config::local_repository(&config)?;
    let target_arg = local
        .clone()
        .or(target_arg)
        .or_else(|| registered.as_ref().and_then(|w| w.target_root.clone()));
    if args.json && target_arg.is_none() {
        return Err(err(
            2,
            "JSON apply requires a registered workspace or --target PROJECT_REPOSITORY_DIR.",
        ));
    }
    let target = match target_arg {
        Some(path) => path,
        None => console::browse_target(&config.root, &config::repository_source(&config)?)?,
    };
    let config = if dry_run {
        config
    } else {
        config::prepare_private_directories(&config)?;
        config::load(&config.root)?
    };
    let mut progress = if !args.json && !args.quiet {
        console::tui::Progress::start_with_config(
            "APPLY",
            &config.manifest.id,
            &console::tui::config_id(&config.root, Some(&config.manifest.id)),
            if dry_run {
                &[
                    "Validate target directory",
                    "Preview managed files",
                    "Preview marketplaces and plugins",
                    "Summarize preview",
                ]
            } else {
                &[
                    "Prepare target directory",
                    "Reconcile managed files",
                    "Refresh agent homes and marketplaces",
                    "Verify workspace",
                ]
            },
        )?
    } else {
        None
    };
    let (target, mut changes) = if let Some(local) = local {
        (local, Vec::new())
    } else if dry_run {
        if !target.exists() {
            return Err(err(11, "Apply dry run requires an existing checkout."));
        }
        (config::canonical(&target)?, Vec::new())
    } else {
        project::checkout::ensure_checkout(&target, &config::repository_source(&config)?)?
    };
    if let Some(view) = &mut progress {
        view.note(format!("Target: {}", target.display()))?;
        view.advance()?;
    }
    let current = workspace::preview(&config.root)?;
    if let Some(view) = &mut progress {
        view.note("Reconciling managed files and links")?;
    }
    let (updated, copy_changes) =
        workspace::apply_with_progress(&current, &target, dry_run, &mut |message| {
            match &mut progress {
                Some(view) => view.note(message),
                None => Ok(()),
            }
        })?;
    changes.extend(copy_changes);
    if let Some(view) = &mut progress {
        view.note(format!("{} managed changes", changes.len()))?;
        view.advance()?;
    }
    if dry_run {
        for marketplace in config
            .manifest
            .marketplaces
            .iter()
            .filter(|entry| entry.plugin_enabled())
        {
            changes.push(format!(
                "Would reconcile native Marketplace source '{}' for {} (refresh unpinned Git registrations)",
                marketplace.source,
                target.display()
            ));
        }
        for marketplace in config
            .manifest
            .marketplaces
            .iter()
            .filter(|entry| entry.agentenv)
        {
            changes.push(format!(
                "Would merge agent defaults from Marketplace '{}' into local agent homes",
                marketplace.source
            ));
        }
        changes.extend(runtime::preview_project_settings(&config)?);
        for plugin in &config.manifest.project.plugins {
            changes.push(format!(
                "Would install or verify project-wide plugin '{}'",
                plugin.id
            ));
        }
        if let Some(view) = &mut progress {
            view.note(format!("{} planned changes", changes.len()))?;
            view.advance()?;
        }
    } else {
        changes.extend(runtime::prepare_workspace(&updated, &config, true)?);
        if let Some(view) = &mut progress {
            view.note("Agent homes and marketplaces refreshed")?;
            view.advance()?;
        }
        let (checks, code) = workspace::doctor_installed(&updated)?;
        if code != 0 {
            let failed = checks
                .iter()
                .filter(|check| check.status == "FAIL")
                .map(|check| check.id.as_str())
                .collect::<Vec<_>>();
            if let Some(view) = &mut progress {
                for check in checks.iter().filter(|check| check.status == "FAIL") {
                    view.note(format!("FAIL {} · {}", check.id, check.message))?;
                }
                view.finish_and_wait(format!("{} diagnostic failures", failed.len()))?;
            }
            return Err(err(code, format!("Apply completed with diagnostic failures: {}. Run 'agentenv doctor' for details.",
                failed.join(", "))));
        }
        if let Some(view) = &mut progress {
            view.note(format!("{} diagnostic checks passed", checks.len()))?;
        }
    }
    if let Some(view) = &mut progress {
        let visible_changes = 10;
        for change in changes.iter().take(visible_changes) {
            view.note(change.clone())?;
        }
        if changes.len() > visible_changes {
            view.note(format!(
                "… and {} more changes",
                changes.len() - visible_changes
            ))?;
        }
        view.finish_and_wait(if dry_run {
            "Preview complete"
        } else {
            "Changes applied"
        })?;
    }
    drop(progress);
    emit(
        args,
        "apply",
        json!({"workspace": updated.project_id, "target": updated.target_root,
        "dryRun": dry_run, "changes": changes}),
        0,
    );
    Ok(0)
}
