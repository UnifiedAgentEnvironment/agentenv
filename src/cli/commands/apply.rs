use super::super::*;

use agentenv::{progress::Update, sources::PreparedSources};

pub(super) const APPLY_PHASES: &[&str] = &[
    "Refresh source metadata",
    "Prepare target directory",
    "Reconcile managed files",
    "Configure native agents",
    "Verify workspace",
];

pub(crate) fn run(args: &Args) -> Result<i32> {
    run_with_prepared_sources(args, None)
}

fn workspace_label<'a>(name: &'a str, id: &'a str) -> &'a str {
    if name.trim().is_empty() {
        id
    } else {
        name
    }
}

pub(super) fn run_with_prepared_sources(
    args: &Args,
    prepared: Option<&PreparedSources>,
) -> Result<i32> {
    run_reporting(args, prepared, None)
}

pub(super) fn run_reporting(
    args: &Args,
    prepared: Option<&PreparedSources>,
    inherited_view: Option<&mut console::tui::Progress>,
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
    let mut owned_view = if inherited_view.is_none() && !args.json && !args.quiet {
        console::tui::Progress::start_with_config(
            "APPLY",
            workspace_label(&config.manifest.name, &config.manifest.id),
            &console::tui::config_id(&config.root, Some(&config.manifest.id)),
            if dry_run {
                &[
                    "Validate target directory",
                    "Preview managed files",
                    "Preview marketplaces and plugins",
                    "Summarize preview",
                ]
            } else {
                APPLY_PHASES
            },
        )?
    } else {
        None
    };
    let owns_view = owned_view.is_some();
    let mut progress = inherited_view.or(owned_view.as_mut());
    let result = reconcile(args, &config, target, dry_run, prepared, &mut progress);
    let (updated, changes, warnings) = if owns_view {
        console::tui::Progress::show_error(progress.as_deref_mut(), result)?
    } else {
        result?
    };
    if let Some(view) = progress.filter(|_| owns_view) {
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
    drop(owned_view);
    let target_root = updated.target_root.as_deref().expect("applied target root");
    emit(
        args,
        "apply",
        json!({"workspace": updated.project_id, "target": updated.target_root,
        "projectLayout": updated.project_layout, "specificationLocation": updated.specification_location,
        "specificationRoot": config.specification_root(target_root), "dryRun": dry_run, "changes": changes, "warnings": warnings}),
        0,
    );
    Ok(0)
}

fn reconcile(
    args: &Args,
    config: &config::Config,
    target: PathBuf,
    dry_run: bool,
    prepared: Option<&PreparedSources>,
    progress: &mut Option<&mut console::tui::Progress>,
) -> Result<(workspace::Workspace, Vec<String>, Vec<String>)> {
    let mut warnings = Vec::new();
    let owned_sources;
    let prepared = if dry_run {
        None
    } else {
        let reused = prepared.filter(|prepared| prepared.matches(config));
        let sources = if let Some(prepared) = reused {
            prepared
        } else {
            owned_sources = console::refresh_metadata_for_apply(config, |_, _, update| {
                if let Some(view) = progress {
                    view.report(update)?;
                }
                Ok(())
            })?;
            &owned_sources
        };
        warnings.clone_from(&sources.warnings);
        for warning in &warnings {
            if let Some(view) = progress {
                if reused.is_some() {
                    view.warning(warning)?;
                }
            } else if !args.json && !args.quiet {
                eprintln!("Warning: {warning}");
            }
        }
        if let Some(view) = progress {
            view.report(Update::task("Check source availability", "Verify that the required Marketplace and skill sources are available before applying changes"))?;
        }
        runtime::preflight_marketplace_sources(config, sources)?;
        if let Some(view) = progress {
            view.advance()?;
        }
        Some(sources)
    };
    if let Some(view) = progress {
        view.report(Update::task(
            "Resolve target",
            &format!(
                "Validate or prepare the target directory at {}",
                target.display()
            ),
        ))?;
    }
    let (target, mut changes) = if config.manifest.layout == config::ProjectLayout::Single
        || config::local_repository(config)?.is_some()
    {
        (target, Vec::new())
    } else if dry_run {
        if !target.exists() {
            return Err(err(11, "Apply dry run requires an existing checkout."));
        }
        (config::canonical(&target)?, Vec::new())
    } else {
        project::checkout::ensure_checkout_reporting(
            &target,
            &config::repository_source(config)?,
            &mut |update| {
                if let Some(view) = progress {
                    view.report(update)?;
                }
                Ok(())
            },
        )?
    };
    if let Some(view) = progress {
        view.note(format!("Target: {}", target.display()))?;
        view.advance()?;
    }
    workspace::validate_checkout(config, &target)?;
    let current = workspace::preview(&config.root)?;
    if let Some(view) = progress {
        view.note("Reconciling managed files and links")?;
    }
    let (updated, copy_changes) =
        workspace::apply_reporting(&current, &target, dry_run, prepared, &mut |update| {
            match progress {
                Some(view) => view.report(update),
                None => Ok(()),
            }
        })?;
    record_changes(args, progress, copy_changes, &mut changes, &mut warnings)?;
    if let Some(view) = progress {
        view.note(format!("{} managed changes", changes.len()))?;
        view.advance()?;
    }
    if dry_run {
        if let Some(view) = progress {
            view.report(Update::task("Preview native settings", "Plan Marketplace registrations, plugin installs, native settings, command rules and hooks"))?;
        }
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
        changes.extend(runtime::preview_project_settings(config)?);
        changes.extend(runtime::preview_command_rules(&updated, config)?);
        changes.extend(runtime::preview_hooks(&updated, config)?);
        for plugin in &config.manifest.project.plugins {
            changes.push(format!(
                "Would install or verify project-wide plugin '{}'",
                plugin.id
            ));
        }
        if let Some(view) = progress {
            view.note(format!("{} planned changes", changes.len()))?;
            view.advance()?;
        }
    } else {
        let runtime_changes = runtime::prepare_workspace_reporting(
            &updated,
            config,
            true,
            prepared,
            &mut |update| {
                if let Some(view) = progress {
                    view.report(update)?;
                }
                Ok(())
            },
        )?;
        record_changes(args, progress, runtime_changes, &mut changes, &mut warnings)?;
        if let Some(view) = progress {
            view.note("Agent homes and marketplaces refreshed")?;
            view.advance()?;
        }
        let (checks, code) = workspace::doctor_installed_reporting(&updated, &mut |update| {
            if let Some(view) = progress {
                view.report(match update {
                    Update::Phase(label) => Update::task(label, label),
                    update => update,
                })?;
            }
            Ok(())
        })?;
        if code != 0 {
            let failed = checks
                .iter()
                .filter(|check| check.status == "FAIL")
                .map(|check| check.id.as_str())
                .collect::<Vec<_>>();
            if let Some(view) = progress {
                for check in checks.iter().filter(|check| check.status == "FAIL") {
                    view.failed_check(check);
                }
            }
            return Err(err(code, format!("Apply completed with diagnostic failures: {}. Run 'agentenv doctor' for details.",
                failed.join(", "))));
        }
        if let Some(view) = progress {
            view.note(format!("{} diagnostic checks passed", checks.len()))?;
        }
    }
    Ok((updated, changes, warnings))
}

fn record_changes(
    args: &Args,
    progress: &mut Option<&mut console::tui::Progress>,
    entries: Vec<String>,
    changes: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    for entry in entries {
        if let Some(warning) = entry.strip_prefix("Warning: ") {
            if let Some(view) = progress {
                view.warning(warning)?;
            } else if !args.json && !args.quiet {
                eprintln!("{entry}");
            }
            warnings.push(warning.to_owned());
        } else {
            if let Some(info) = entry.strip_prefix("Info: ") {
                if let Some(view) = progress {
                    view.note(info.to_owned())?;
                } else if !args.json && !args.quiet {
                    eprintln!("Info: {info}");
                }
            }
            changes.push(entry);
        }
    }
    Ok(())
}
