use super::super::*;

use agentenv::sources::PreparedSources;

pub(crate) fn run(args: &Args) -> Result<i32> {
    run_with_prepared_sources(args, None)
}

pub(super) fn run_with_prepared_sources(
    args: &Args,
    prepared: Option<&PreparedSources>,
) -> Result<i32> {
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
    let config = config::load(&private)?;
    let registered = workspace::get(&config.root)?;
    let target = workspace::resolve_target(&config, registered.as_ref(), target_arg.as_deref())?;
    let target =
        match target {
            Some(path) => path,
            None if args.json => return Err(err(
                2,
                "JSON apply requires a registered workspace or --target PROJECT_REPOSITORY_DIR.",
            )),
            None if dry_run => {
                return Err(err(
                    2,
                    "Dry run requires an existing --target PROJECT_REPOSITORY_DIR.",
                ))
            }
            None => console::browse_target(&config.root, &config::repository_source(&config)?)?,
        };
    if registered
        .as_ref()
        .and_then(|workspace| workspace.target_root.as_ref())
        .is_some()
        && !target.exists()
    {
        return Err(err(
            10,
            format!(
                "Registered checkout {} is missing. Restore it before applying.",
                target.display()
            ),
        ));
    }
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
                    "Refresh source metadata",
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
    let mut warnings = Vec::new();
    let owned_sources;
    let prepared = if dry_run {
        None
    } else {
        let sources = if let Some(prepared) = prepared.filter(|prepared| prepared.matches(&config))
        {
            prepared
        } else {
            owned_sources = console::refresh_metadata_for_apply(&config, |current, total| {
                if let Some(view) = &mut progress {
                    view.note(format!("Refreshing source {current} of {total}"))?;
                }
                Ok(())
            })?;
            &owned_sources
        };
        runtime::preflight_marketplace_sources(&config, sources)?;
        warnings.clone_from(&sources.warnings);
        for warning in &warnings {
            if let Some(view) = &mut progress {
                view.note(format!("Warning: {warning}"))?;
            } else if !args.json && !args.quiet {
                eprintln!("Warning: {warning}");
            }
        }
        if let Some(view) = &mut progress {
            view.advance()?;
        }
        Some(sources)
    };
    let (target, mut changes) = if config.manifest.layout == config::ProjectLayout::Single
        || config::local_repository(&config)?.is_some()
    {
        (target, Vec::new())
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
    workspace::validate_checkout(&config, &target)?;
    let current = workspace::preview(&config.root)?;
    if let Some(view) = &mut progress {
        view.note("Reconciling managed files and links")?;
    }
    let (updated, copy_changes) =
        workspace::apply_with_sources(&current, &target, dry_run, prepared, &mut |message| {
            match &mut progress {
                Some(view) => view.note(message),
                None => Ok(()),
            }
        })?;
    record_changes(
        args,
        &mut progress,
        copy_changes,
        &mut changes,
        &mut warnings,
    )?;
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
        changes.extend(runtime::preview_command_rules(&updated, &config)?);
        changes.extend(runtime::preview_hooks(&updated, &config)?);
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
        let runtime_changes =
            runtime::prepare_workspace_with_sources(&updated, &config, true, prepared)?;
        record_changes(
            args,
            &mut progress,
            runtime_changes,
            &mut changes,
            &mut warnings,
        )?;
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
        "projectLayout": updated.project_layout, "specificationLocation": updated.specification_location,
        "specificationRoot": config.specification_root(&target), "dryRun": dry_run, "changes": changes, "warnings": warnings}),
        0,
    );
    Ok(0)
}

fn record_changes(
    args: &Args,
    progress: &mut Option<console::tui::Progress>,
    entries: Vec<String>,
    changes: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    for entry in entries {
        if let Some(warning) = entry.strip_prefix("Warning: ") {
            if let Some(view) = progress {
                view.note(entry.clone())?;
            } else if !args.json && !args.quiet {
                eprintln!("{entry}");
            }
            warnings.push(warning.to_owned());
        } else {
            changes.push(entry);
        }
    }
    Ok(())
}
