use super::{canonical, safe_relative, Config, SpecSystem};
use crate::{err, Result};
use std::fs;
use std::path::{Component, Path};

/// Recreate directories omitted by Git without adding files to the private project.
pub fn prepare_private_directories(config: &Config) -> Result<()> {
    let spec = &config.manifest.project.specification;
    if spec.enabled {
        ensure_directory(&config.root, &spec.path)?;
        match spec.system {
            SpecSystem::Openspec => {
                ensure_directory(&config.root, &format!("{}/specs", spec.path))?
            }
            SpecSystem::Speckit => ensure_directory(&config.root, "specs")?,
        }
    }
    if let Some(docs) = &config.manifest.project.documentation {
        for document in [&docs.arc42, &docs.adr] {
            if document.enabled {
                ensure_directory(&config.root, &document.path)?;
            }
        }
    }
    Ok(())
}

fn ensure_directory(root: &Path, relative: &str) -> Result<()> {
    let relative = safe_relative(relative, "private directory")?;
    let mut directory = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            continue;
        };
        directory.push(name);
        match fs::symlink_metadata(&directory) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&directory).map_err(|error| {
                    err(
                        11,
                        format!("Cannot create {}: {error}", directory.display()),
                    )
                })?;
            }
            Err(error) => {
                return Err(err(
                    11,
                    format!("Cannot inspect {}: {error}", directory.display()),
                ));
            }
        }
        let resolved = canonical(&directory)?;
        if !resolved.starts_with(root) || !resolved.is_dir() {
            return Err(err(
                11,
                format!(
                    "Private directory {} is not a directory inside the project",
                    directory.display()
                ),
            ));
        }
        directory = resolved;
    }
    Ok(())
}
