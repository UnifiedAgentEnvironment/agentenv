use super::super::*;
use super::apply;
use std::fs;
use std::path::Path;

fn prepare_documentation(root: &Path, documentation: &config::Documentation) -> Result<()> {
    for document in [
        &documentation.arc42,
        &documentation.adr,
        &documentation.project,
    ] {
        if !document.enabled {
            continue;
        }
        let directory = root.join(config::safe_relative(&document.path, "documentation path")?);
        fs::create_dir_all(&directory)
            .map_err(|e| err(11, format!("Cannot create {}: {e}", directory.display())))?;
        let marker = directory.join(".gitkeep");
        if !marker.exists() {
            fs::write(&marker, "")
                .map_err(|e| err(11, format!("Cannot create {}: {e}", marker.display())))?;
        }
        if !config::inside(&config::canonical(&directory)?, root) {
            return Err(err(
                11,
                format!(
                    "Documentation path {} escapes the private project",
                    directory.display()
                ),
            ));
        }
    }
    Ok(())
}

fn prepare_specification_root(config: &config::Config) -> Result<()> {
    config::prepare_specification_directories(config, &config.root)?;
    let spec = &config.manifest.project.specification;
    if spec.enabled && spec.system == config::SpecSystem::Openspec {
        let path = config.root.join(&spec.path).join("config.yaml");
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(b"schema: spec-driven\n").map_err(|error| {
                    err(11, format!("Cannot write {}: {error}", path.display()))
                })?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(err(
                    11,
                    format!("Cannot create {}: {error}", path.display()),
                ))
            }
        }
    }
    if let Some(documentation) = &config.manifest.project.documentation {
        prepare_documentation(&config.root, documentation)?;
    }
    Ok(())
}

pub(crate) fn run(args: &Args) -> Result<i32> {
    let mut root = None;
    let mut target = None;
    let mut marketplace = None;
    let mut values = args.command[1..].iter();
    while let Some(value) = values.next() {
        match value.as_str() {
            "--target" | "--marketplace" => {
                let path = values.next().filter(|path| !path.starts_with('-'))
                    .ok_or_else(|| err(2, format!("{value} needs a path")))?;
                let slot = if value == "--target" { &mut target } else { &mut marketplace };
                if slot.replace(PathBuf::from(path)).is_some() {
                    return Err(err(2, format!("{value} may only be specified once")));
                }
            }
            other if other.starts_with('-') => {
                return Err(err(2, format!("Unknown config option '{other}'")))
            }
            other if root.is_none() => root = Some(PathBuf::from(other)),
            _ => {
                return Err(err(
                    2,
                    "Usage: agentenv config [PROJECT_CONFIG_DIR] [--target DIR] | agentenv config --marketplace DIR",
                ))
            }
        }
    }
    if let Some(marketplace) = marketplace {
        if root.is_some() || target.is_some() {
            return Err(err(
                2,
                "--marketplace cannot be combined with a project directory or --target",
            ));
        }
        if !marketplace.is_dir() {
            return Err(err(
                2,
                format!(
                    "Marketplace directory does not exist or is not a directory: {}",
                    marketplace.display()
                ),
            ));
        }
        if args.json || !console::is_interactive() {
            return Err(err(2, "agentenv config requires an interactive terminal."));
        }
        let marketplace = config::canonical(&marketplace)?;
        console::marketplace_screen::run(&marketplace)?;
        return Ok(0);
    }
    if args.json || !console::is_interactive() {
        return Err(err(2, "agentenv config requires an interactive terminal."));
    }
    let root = root
        .or_else(|| selected().ok().map(|w| w.config_root))
        .unwrap_or(cwd()?);
    if !root.exists() {
        fs::create_dir_all(&root)
            .map_err(|e| err(11, format!("Cannot create {}: {e}", root.display())))?;
    }
    let root = config::canonical(&root)?;
    let skills = root.join("skills");
    fs::create_dir_all(&skills)
        .map_err(|e| err(11, format!("Cannot create {}: {e}", skills.display())))?;
    let mut target = target.or_else(|| {
        workspace::get(&root)
            .ok()
            .flatten()
            .and_then(|w| w.target_root)
    });
    let mut active_tab = 0;
    loop {
        let Some(mut result) = console::config_screen::run(&root, target.clone(), active_tab)?
        else {
            return Ok(0);
        };
        let proposed = config::validate_text(&root, &result.yaml)?;
        let current = workspace::get(&root)?;
        let effective_target =
            workspace::resolve_target(&proposed, current.as_ref(), result.target.as_deref())?;
        if result.apply {
            if let Some(target) = &effective_target {
                if target.is_dir()
                    && (proposed.manifest.layout == config::ProjectLayout::Single
                        || config::local_repository(&proposed)?.is_some()
                        || fs::read_dir(target).is_ok_and(|mut entries| entries.next().is_some()))
                {
                    workspace::validate_checkout(&proposed, target)?;
                    config::specification_directory_plan(
                        &proposed,
                        proposed.specification_root(target),
                    )?;
                }
            }
        }
        let mut prepared_sources = result.prepared_sources.take();
        if result.apply
            && !prepared_sources
                .as_ref()
                .is_some_and(|prepared| prepared.matches(&proposed))
        {
            let prepared = console::refresh_metadata_for_apply(&proposed, |_, _, _| Ok(()))?;
            runtime::preflight_marketplace_sources(&proposed, &prepared)?;
            prepared_sources = Some(prepared);
        }
        let manifest = config::project_manifest(&root);
        let previous = config::load(&root).ok();
        result.save(&root)?;
        if proposed.manifest.specification_location() == config::SpecificationLocation::Config {
            prepare_specification_root(&proposed)?;
        }
        if result.configure_profiles
            || !result.profile_hooks.is_empty()
            || !result.removed_profile_hooks.is_empty()
        {
            let current = config::load(&root)?;
            if let Some(previous) = &previous {
                let changed: std::collections::BTreeSet<_> = previous
                    .manifest
                    .marketplaces
                    .iter()
                    .filter(|old| {
                        !current.manifest.marketplaces.iter().any(|new| {
                            old.source == new.source
                                && old.source_type == new.source_type
                                && old.reference == new.reference
                                && old.sparse == new.sparse
                        })
                    })
                    .map(|market| market.source.as_str())
                    .collect();
                if !changed.is_empty() {
                    let mut selections = agentenv::profiles::selections(&current)?;
                    selections
                        .retain(|selection| !changed.contains(selection.marketplace.as_str()));
                    agentenv::profiles::save_selections(&current, &selections)?;
                }
            }
            if result.configure_profiles {
                agentenv::profiles::sync_manifest_selections(&current)?;
            }
            if !result.profile_hooks.is_empty() || !result.removed_profile_hooks.is_empty() {
                let mut selections = agentenv::profiles::selections(&current)?;
                selections.retain(|selection| {
                    !result.removed_profile_hooks.iter().any(|removed| {
                        selection.marketplace == removed.marketplace
                            && selection.profile == removed.profile
                            && selection.scope == removed.scope
                    })
                });
                for update in &result.profile_hooks {
                    if let Some(selection) = selections.iter_mut().find(|selection| {
                        selection.scope == update.scope
                            && selection.profile == update.profile
                            && selection.marketplace == update.marketplace
                    }) {
                        *selection = update.clone();
                    } else {
                        selections.push(update.clone());
                    }
                }
                agentenv::profiles::save_selections(&current, &selections)?;
            }
        }
        if let Some(tab) = result.resume_tab {
            active_tab = tab;
            target = result.target.clone();
            continue;
        }
        if result.apply {
            let target = effective_target
                .as_ref()
                .ok_or_else(|| err(2, "Select a target directory before applying"))?;
            let apply_args = Args {
                json: false,
                quiet: args.quiet,
                progress_mode: args.progress_mode,
                command: vec![
                    "apply".into(),
                    root.display().to_string(),
                    "--target".into(),
                    target.display().to_string(),
                ],
            };
            emit(
                args,
                "config",
                json!({
                    "project": proposed.manifest.id, "directory": root, "target": result.target,
                    "applied": true, "checkoutPrepared": result.checkout,
                    "changes": [format!("Saved {}", manifest.display())]
                }),
                0,
            );
            apply::run_with_prepared_sources(&apply_args, prepared_sources.as_ref())?;
            return Ok(0);
        }
        emit(
            args,
            "config",
            json!({
                "directory": root,
                "project": proposed.manifest.id,
                "target": result.target,
                "applied": result.apply,
                "checkoutPrepared": result.checkout,
                "changes": [format!("Saved {}", manifest.display())]
            }),
            0,
        );
        return Ok(0);
    }
}

#[cfg(test)]
mod documentation_tests {
    use super::*;

    #[test]
    fn creates_only_enabled_documentation() {
        for (arc42, adr) in [(false, false), (true, false), (false, true), (true, true)] {
            let root = tempfile::tempdir().unwrap();
            let documentation = config::Documentation {
                arc42: config::DocumentSource {
                    enabled: arc42,
                    path: "docs/arc42".into(),
                },
                adr: config::DocumentSource {
                    enabled: adr,
                    path: "docs/adr".into(),
                },
                project: config::DocumentSource {
                    enabled: false,
                    path: "docs/project".into(),
                },
            };
            prepare_documentation(&config::canonical(root.path()).unwrap(), &documentation)
                .unwrap();
            assert_eq!(root.path().join("docs/arc42").is_dir(), arc42);
            assert_eq!(root.path().join("docs/adr").is_dir(), adr);
        }
    }
}
