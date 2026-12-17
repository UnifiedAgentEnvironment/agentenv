use super::super::*;
use super::apply;
use std::fs;
use std::path::Path;

fn prepare_documentation(root: &Path, documentation: &config::Documentation) -> Result<()> {
    for document in [&documentation.arc42, &documentation.adr] {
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
    let mut values = args.command[1..].iter();
    while let Some(value) = values.next() {
        match value.as_str() {
            "--target" => {
                target = Some(PathBuf::from(
                    values
                        .next()
                        .ok_or_else(|| err(2, "--target needs a path"))?,
                ))
            }
            other if other.starts_with('-') => {
                return Err(err(2, format!("Unknown config option '{other}'")))
            }
            other if root.is_none() => root = Some(PathBuf::from(other)),
            _ => {
                return Err(err(
                    2,
                    "Usage: agentenv config [PROJECT_CONFIG_DIR] [--target DIR]",
                ))
            }
        }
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
        let Some(result) = console::config_screen::run(&root, target.clone(), active_tab)? else {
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
        let manifest = root.join(config::PROJECT_MANIFEST);
        result.save(&root)?;
        if proposed.manifest.specification_location() == config::SpecificationLocation::Config {
            prepare_specification_root(&proposed)?;
        }
        if result.configure_profiles || !result.profile_hooks.is_empty() {
            let current = config::load(&root)?;
            if result.configure_profiles {
                agentenv::profiles::sync_manifest_selections(&current)?;
            }
            if !result.profile_hooks.is_empty() {
                let mut selections = agentenv::profiles::selections(&current)?;
                for update in &result.profile_hooks {
                    let Some((profile_id, marketplace_id)) = update.profile.split_once('@') else {
                        continue;
                    };
                    let Some(marketplace) = current.manifest.marketplaces.iter().find(|market| {
                        market
                            .source
                            .rsplit('/')
                            .next()
                            .unwrap_or(&market.source)
                            .trim_end_matches(".git")
                            == marketplace_id
                    }) else {
                        continue;
                    };
                    if let Some(selection) = selections.iter_mut().find(|selection| {
                        selection.scope == update.scope
                            && selection.profile == profile_id
                            && selection.marketplace == marketplace.source
                    }) {
                        selection.hooks = update.hooks.clone();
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
            apply::run(&apply_args)?;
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
            };
            prepare_documentation(&config::canonical(root.path()).unwrap(), &documentation)
                .unwrap();
            assert_eq!(root.path().join("docs/arc42").is_dir(), arc42);
            assert_eq!(root.path().join("docs/adr").is_dir(), adr);
        }
    }
}
