use super::super::*;
use super::apply;
use serde_yaml::Value;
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

fn prepare_specification_root(root: &Path, text: &str) -> Result<()> {
    let parsed = serde_yaml::from_str::<Value>(text)
        .map_err(|error| err(11, format!("Cannot parse project.yaml: {error}")))?;
    let normalized = config::normalize_manifest(parsed);
    let Some(specification) = normalized
        .as_mapping()
        .and_then(|root| root.get(Value::String("project".into())))
        .and_then(Value::as_mapping)
        .and_then(|project| project.get(Value::String("specification".into())))
        .and_then(Value::as_mapping)
    else {
        return Ok(());
    };
    if specification
        .get(Value::String("enabled".into()))
        .and_then(Value::as_bool)
        == Some(false)
    {
        return Ok(());
    }
    let path = specification
        .get(Value::String("path".into()))
        .and_then(Value::as_str)
        .unwrap_or("openspec");
    let directory = root.join(config::safe_relative(path, "specification path")?);
    fs::create_dir_all(&directory).map_err(|error| {
        err(
            11,
            format!("Cannot create {}: {error}", directory.display()),
        )
    })?;
    let system = specification
        .get(Value::String("type".into()))
        .and_then(Value::as_str)
        .unwrap_or("openspec");
    if system == "openspec" {
        fs::create_dir_all(directory.join("specs")).map_err(|error| {
            err(
                11,
                format!(
                    "Cannot create {}: {error}",
                    directory.join("specs").display()
                ),
            )
        })?;
        let config_file = directory.join("config.yaml");
        if !config_file.exists() {
            fs::write(&config_file, "schema: spec-driven\n").map_err(|error| {
                err(
                    11,
                    format!("Cannot create {}: {error}", config_file.display()),
                )
            })?;
        }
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
    for relative in ["instructions", "skills"] {
        fs::create_dir_all(root.join(relative))
            .map_err(|e| err(11, format!("Cannot create default {relative}: {e}")))?;
    }
    let instructions = root.join("instructions/AGENTS.md");
    if !instructions.exists() {
        fs::write(&instructions, "# Project instructions\n")
            .map_err(|e| err(11, format!("Cannot create {}: {e}", instructions.display())))?;
    }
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
        prepare_specification_root(&root, &result.yaml)?;
        let proposed = config::validate_text(&root, &result.yaml)?;
        if let Some(documentation) = &proposed.manifest.project.documentation {
            prepare_documentation(&root, documentation)?;
        }
        let manifest = root.join("project.yaml");
        let original = fs::read(&manifest).ok();
        let tmp = manifest.with_extension("yaml.agentenv-new");
        fs::write(&tmp, &result.yaml)
            .map_err(|e| err(11, format!("Cannot write {}: {e}", tmp.display())))?;
        if let Err(error) = fs::rename(&tmp, &manifest) {
            // Windows cannot replace an existing file with rename.
            fs::write(&manifest, &result.yaml).map_err(|e| {
                err(
                    11,
                    format!("Cannot save {}: {e} ({error})", manifest.display()),
                )
            })?;
            let _ = fs::remove_file(&tmp);
        }
        if let Err(error) = config::load(&root) {
            if let Some(original) = original {
                let _ = fs::write(&manifest, original);
            } else {
                let _ = fs::remove_file(&manifest);
            }
            return Err(error);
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
            let target = result
                .target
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
