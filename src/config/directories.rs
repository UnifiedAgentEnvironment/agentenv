use super::{safe_relative, Config, SpecSystem};
use crate::{err, ErrorContext, Result};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Enabled repository-relative roots. Spec Kit has two trees under the same owner.
pub(crate) fn specification_trees(config: &Config) -> Vec<(&str, &str)> {
    let mut trees = Vec::new();
    let spec = &config.manifest.project.specification;
    if spec.enabled {
        trees.push(("project.specification.path", spec.path.as_str()));
        if spec.system == SpecSystem::Speckit {
            trees.push(("project.specification.path", "specs"));
        }
    }
    if let Some(docs) = &config.manifest.project.documentation {
        for (field, entry) in [
            ("project.documentation.arc42.path", &docs.arc42),
            ("project.documentation.adr.path", &docs.adr),
            ("project.documentation.project.path", &docs.project),
        ] {
            if entry.enabled {
                trees.push((field, entry.path.as_str()));
            }
        }
    }
    trees
}

/// Validate all paths before making changes and return the missing directories.
pub fn specification_directory_plan(config: &Config, root: &Path) -> Result<Vec<PathBuf>> {
    let mut trees: Vec<_> = specification_trees(config)
        .into_iter()
        .map(|(field, path)| (field, path.to_owned()))
        .collect();
    let spec = &config.manifest.project.specification;
    if spec.enabled && spec.system == SpecSystem::Openspec {
        trees.push(("project.specification.path", format!("{}/specs", spec.path)));
    }
    let mut missing = Vec::new();
    for (field, relative) in trees {
        let path = safe_relative(&relative, field)?;
        let mut current = root.to_path_buf();
        for component in path.components() {
            let Component::Normal(name) = component else {
                continue;
            };
            current.push(name);
            match fs::symlink_metadata(&current) {
                Ok(metadata) if metadata.is_dir() => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    if !missing.contains(&current) {
                        missing.push(current.clone());
                    }
                }
                outcome => {
                    let reason = outcome.err().map_or_else(
                        || "expected a real directory".to_owned(),
                        |error| error.to_string(),
                    );
                    return Err(err(11, format!("Invalid specification path {} under {}: {reason}.", current.display(), root.display()))
                        .titled("Project configuration error")
                        .with_context(ErrorContext {
                            file: Some(super::project_manifest(&config.root)),
                            line: None,
                            field: Some(field.into()),
                            expected: Some(format!("a directory within {}", root.display())),
                            found: Some(relative),
                            help: Some("Choose an existing real directory or a new path within the specification root.".into()),
                        }));
                }
            }
        }
    }
    Ok(missing)
}

pub fn prepare_specification_directories(config: &Config, root: &Path) -> Result<()> {
    for directory in specification_directory_plan(config, root)? {
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&directory).is_ok_and(|metadata| metadata.is_dir()) => {
            }
            Err(error) => {
                return Err(err(
                    11,
                    format!("Cannot create {}: {error}", directory.display()),
                ));
            }
        }
    }
    Ok(())
}
