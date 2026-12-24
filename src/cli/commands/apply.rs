use super::super::progress::Progress;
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
    inherited_view: Option<&mut Progress>,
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
    let mut owned_view = if inherited_view.is_none() {
        Progress::start(
            args,
            if dry_run { "PREVIEW" } else { "APPLY" },
            workspace_label(&config.manifest.name, &config.manifest.id),
            Some(&console::tui::config_id(
                &config.root,
                Some(&config.manifest.id),
            )),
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
            false,
        )?
    } else {
        None
    };
    let owns_view = owned_view.is_some();
    let mut progress = inherited_view.or(owned_view.as_mut());
    let result = reconcile(args, &config, target, dry_run, prepared, &mut progress);
    let (updated, changes, warnings) = if owns_view {
        Progress::show_error(progress.as_deref_mut(), result)?
    } else {
        result?
    };
    let streamed = progress.as_deref().is_some_and(Progress::streamed);
    if let Some(view) = progress.filter(|_| owns_view) {
        if !streamed {
            let visible_changes = 10;
            for change in changes.iter().take(visible_changes) {
                view.note(change)?;
            }
            if changes.len() > visible_changes {
                view.note(format!(
                    "… and {} more changes",
                    changes.len() - visible_changes
                ))?;
            }
        }
        view.finish(if dry_run {
            "Preview complete"
        } else {
            "Changes applied"
        })?;
    }
    drop(owned_view);
    let target_root = updated.target_root.as_deref().expect("applied target root");
    presentation::emit_process(
        args,
        "apply",
        json!({"workspace": updated.project_id, "target": updated.target_root,
        "projectLayout": updated.project_layout, "specificationLocation": updated.specification_location,
        "specificationRoot": config.specification_root(target_root), "dryRun": dry_run, "changes": changes, "warnings": warnings}),
        0,
        streamed,
    );
    Ok(0)
}

fn reconcile(
    args: &Args,
    config: &config::Config,
    target: PathBuf,
    dry_run: bool,
    prepared: Option<&PreparedSources>,
    progress: &mut Option<&mut Progress>,
) -> Result<(workspace::Workspace, Vec<String>, Vec<String>)> {
    let mut warnings = Vec::new();
    let owned_sources;
    let prepared = if dry_run {
        None
    } else {
        let mut source_steps = 0;
        let reused = prepared.filter(|prepared| prepared.matches(config));
        let sources = if let Some(prepared) = reused {
            source_steps = 1;
            if let Some(view) = progress {
                view.note("Use source metadata prepared by the project configuration editor")?;
            }
            prepared
        } else {
            owned_sources =
                console::refresh_metadata_for_apply(config, |current, total, update| {
                    if let Update::Task { .. } = update {
                        source_steps = total;
                    }
                    if let Some(view) = progress {
                        if matches!(update, Update::Task { .. }) {
                            view.report(Update::substeps(current.saturating_sub(1), total + 1))?;
                        }
                        view.report(update)?;
                        if matches!(update, Update::TaskFinished { .. }) {
                            view.report(Update::substeps(current, total + 1))?;
                        }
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
            }
        }
        if let Some(view) = progress {
            view.report(Update::substeps(source_steps, source_steps + 1))?;
            view.report(Update::task("Check source availability", "Verify that the required Marketplace and skill sources are available before applying changes"))?;
        }
        runtime::preflight_marketplace_sources(config, sources)?;
        if let Some(view) = progress {
            view.done("Source availability checked")?;
            view.report(Update::substeps(source_steps + 1, source_steps + 1))?;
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
        view.report(Update::substeps(1, 2))?;
    }
    workspace::validate_checkout(config, &target)?;
    if let Some(view) = progress {
        for change in &changes {
            if view.streamed() {
                view.done(change)?;
            }
        }
        view.done(format!("Validated target: {}", target.display()))?;
        view.report(Update::substeps(2, 2))?;
        view.advance()?;
    }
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
    let previous_changes = changes.len();
    record_changes(args, progress, copy_changes, &mut changes, &mut warnings)?;
    if let Some(view) = progress {
        view.note(format!(
            "{} managed changes {}",
            changes.len() - previous_changes,
            if dry_run { "planned" } else { "applied" }
        ))?;
        view.advance()?;
    }
    if dry_run {
        let start = changes.len();
        if let Some(view) = progress {
            view.report(Update::task("Preview native settings", "Plan Marketplace registrations, plugin installs, native settings, command rules and hooks"))?;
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
        changes.extend(runtime::preview_defaults(&updated, config)?);
        if let Some(target) = updated.target_root.as_deref() {
            for agent in &config.manifest.agents {
                let native = if agent == "claude-code" {
                    "claude"
                } else {
                    "codex"
                };
                if agentenv::find_executable(native).is_some() {
                    changes.extend(runtime::preview_mcp(
                        native,
                        target,
                        config,
                        &updated.active_profiles,
                    )?);
                }
            }
        }
        changes.extend(runtime::preview_command_rules(&updated, config)?);
        changes.extend(runtime::preview_hooks(&updated, config)?);
        if let Some(view) = progress {
            view.report(Update::substeps(1, 3))?;
        }
        if runtime::storage_migration_pending(&config.root) {
            changes.push("Native plugin and Marketplace reconciliation will be checked after moving the existing runtime storage.".into());
        } else {
            for native in ["codex", "claude"] {
                match runtime::plugin_preview(native, &target, config) {
                    Ok(items) => {
                        changes.extend(items.into_iter().map(|item| format!("Would {item}")))
                    }
                    Err(error) => changes.push(format!("Conflict: {native}: {}", error.message)),
                }
                if config.manifest.agents.iter().any(|agent| {
                    agent
                        == if native == "claude" {
                            "claude-code"
                        } else {
                            "codex"
                        }
                }) {
                    match runtime::marketplace_preview(native, &target, config) {
                        Ok(items) => {
                            changes.extend(items.into_iter().map(|item| format!("Would {item}")))
                        }
                        Err(error) => {
                            changes.push(format!("Conflict: {native}: {}", error.message))
                        }
                    }
                }
            }
        }
        if let Some(view) = progress {
            view.report(Update::substeps(2, 3))?;
            if view.streamed() {
                for change in &changes[start..] {
                    if change.starts_with("Conflict: ") {
                        view.warning(change)?;
                    } else {
                        view.note(change)?;
                    }
                }
            }
            view.report(Update::substeps(3, 3))?;
            view.advance()?;
            view.note(format!("Planned changes: {}", changes.len()))?;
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
            view.done("Native agent configuration checked")?;
            view.advance()?;
        }
        let mut doctor_phase = 0;
        let doctor_phases = workspace::DOCTOR_PHASES.len();
        let (checks, code) = workspace::doctor_installed_reporting(&updated, &mut |update| {
            if let Some(view) = progress {
                let update = match update {
                    Update::Phase(label) => {
                        if let Some(index) = workspace::DOCTOR_PHASES
                            .iter()
                            .position(|phase| *phase == label)
                        {
                            doctor_phase = index;
                            view.report(Update::substeps(index, doctor_phases))?;
                        }
                        Update::task(label, label)
                    }
                    Update::Substeps { completed, total } if total > 0 => {
                        Update::substeps(doctor_phase * total + completed, doctor_phases * total)
                    }
                    update => update,
                };
                view.report(update)?;
            }
            Ok(())
        })?;
        if code != 0 {
            let failed = checks
                .iter()
                .filter(|check| check.status == "FAIL")
                .map(|check| check.id.as_str())
                .collect::<Vec<_>>();
            return Err(err(code, format!("Apply completed with diagnostic failures: {}. Run 'agentenv doctor' for details.",
                failed.join(", "))));
        }
        if let Some(view) = progress {
            let passed = checks.iter().filter(|check| check.status == "PASS").count();
            let skipped = checks.iter().filter(|check| check.status == "SKIP").count();
            view.done(format!(
                "Workspace verified: {passed} checks passed, {skipped} skipped"
            ))?;
        }
    }
    Ok((updated, changes, warnings))
}

fn record_changes(
    args: &Args,
    progress: &mut Option<&mut Progress>,
    entries: Vec<String>,
    changes: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    for entry in entries {
        let entry = agentenv::git_url::redact(&entry);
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
                    view.note(info)?;
                } else if !args.json && !args.quiet {
                    eprintln!("Info: {info}");
                }
            }
            if let Some(view) = progress {
                if view.streamed() && !entry.starts_with("Info: ") {
                    view.note(&entry)?;
                }
            }
            changes.push(entry);
        }
    }
    Ok(())
}
