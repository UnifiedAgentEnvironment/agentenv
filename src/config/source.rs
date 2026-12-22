use super::types::{Config, GitSource, Marketplace, MarketplaceType};
use crate::{err, home, Result};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// A Git sparse directory is a portable repository-relative path.
pub(crate) fn safe_git_directory(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '"'))
        && value.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.eq_ignore_ascii_case(".git")
                && part.trim() == part
        })
}

pub fn safe_relative(value: &str, label: &str) -> Result<PathBuf> {
    let path = Path::new(value);
    if value.is_empty()
        || value.chars().any(char::is_control)
        || path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(err(
            11,
            format!("{label} must be a relative path without '..': {value}"),
        ));
    }
    Ok(path.to_path_buf())
}

pub fn canonical(path: &Path) -> Result<PathBuf> {
    let resolved = fs::canonicalize(path).map_err(|e| {
        err(
            10,
            format!(
                "Cannot resolve {}: {e}. Check that the path exists.",
                path.display()
            ),
        )
    })?;
    #[cfg(windows)]
    {
        let text = resolved
            .to_str()
            .ok_or_else(|| err(10, "Canonical path is not UTF-8"))?;
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{rest}")));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(rest));
        }
    }
    Ok(resolved)
}

pub fn inside(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

pub(crate) fn agent_directory(root: &Path, agent_id: &str) -> PathBuf {
    root.join(".agentenv/agents").join(agent_id)
}

pub(crate) fn read_agent_file(
    root: &Path,
    agent_id: &str,
    filename: &str,
) -> Result<Option<(PathBuf, String)>> {
    let path = agent_directory(root, agent_id).join(filename);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() && inside(&canonical(&path)?, root) => {
            let contents = fs::read_to_string(&path)
                .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?;
            Ok(Some((path, contents)))
        }
        Ok(_) => Err(err(
            11,
            format!(
                "Agent file {} must be a regular file inside {}",
                path.display(),
                root.display()
            ),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(11, format!("Cannot inspect {}: {e}", path.display()))),
    }
}

pub fn git_source(value: &str) -> Result<GitSource> {
    if value.trim() != value || value.chars().any(char::is_control) || value.is_empty() {
        return Err(err(11, "Git source is empty or contains whitespace/control characters. Use owner/repo, https://host/owner/repo.git, or git@host:owner/repo.git."));
    }
    if value.starts_with("git@http://") || value.starts_with("git@https://") {
        return Err(err(11, "Invalid Git source: an HTTPS URL must not have an SSH user prefix. Use an HTTPS URL or an SSH Git URL."));
    }
    let (base, reference) = match value.rsplit_once('#') {
        Some((base, reference))
            if !base.is_empty() && !reference.is_empty() && !reference.contains('#') =>
        {
            (base, Some(reference.to_string()))
        }
        Some(_) => return Err(err(11, "Git source has an invalid #ref")),
        None => (value, None),
    };
    let (base, reference) =
        if reference.is_none() && !base.contains("://") && !base.starts_with("git@") {
            match base.rsplit_once('@') {
                Some((repo, r)) if !repo.is_empty() && !r.is_empty() => (repo, Some(r.to_string())),
                _ => (base, reference),
            }
        } else {
            (base, reference)
        };
    if base.contains(char::is_whitespace)
        || reference
            .as_deref()
            .is_some_and(|r| r.contains(char::is_whitespace))
    {
        return Err(err(11, "Git source contains whitespace"));
    }
    let shorthand = !base.contains("://") && !base.starts_with("git@");
    if shorthand
        && (base.split('/').count() != 2
            || base
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == ".." || p.contains('\\')))
    {
        return Err(err(11, "Use owner/repo or a Git URL for the source"));
    }
    if !shorthand
        && !(base.starts_with("https://")
            || base.starts_with("http://")
            || base.starts_with("file://")
            || base.starts_with("git@"))
    {
        return Err(err(11, "Unsupported Git URL scheme"));
    }
    let source = crate::git_url::for_transport(base);
    let repository = if shorthand {
        format!("github.com/{base}")
    } else if let Some(rest) = source
        .strip_prefix("https://")
        .or_else(|| source.strip_prefix("http://"))
    {
        rest.to_string()
    } else if source.starts_with("file://") {
        source.clone()
    } else {
        source.trim_start_matches("git@").replacen(':', "/", 1)
    };
    let repository = repository
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_ascii_lowercase();
    if !repository.contains('/') {
        return Err(err(11, "Git source must name a repository"));
    }
    Ok(GitSource {
        source,
        repository,
        reference,
    })
}

pub fn marketplace_source(config: &Config, entry: &Marketplace) -> Result<String> {
    match entry.source_type {
        MarketplaceType::Marketplace => Err(err(11, "Invalid Marketplace source type")),
        MarketplaceType::Local => {
            let path = if entry.source == "~" {
                home()?
            } else if let Some(rest) = entry.source.strip_prefix("~/") {
                home()?.join(rest)
            } else {
                let path = PathBuf::from(&entry.source);
                if path.is_absolute() {
                    path
                } else {
                    config.root.join(path)
                }
            };
            if !path.is_dir() {
                return Err(err(11, format!("Local marketplace source '{}' does not exist at {}. Create it or correct marketplaces[].source.", entry.source, path.display())));
            }
            Ok(canonical(&path)?.to_string_lossy().to_string())
        }
        MarketplaceType::Github | MarketplaceType::Remote => Ok(git_source(&entry.source)?.source),
    }
}

pub fn repository_source(config: &Config) -> Result<String> {
    let Some(repository) = &config.manifest.project.repository else {
        return Ok(String::new());
    };
    let base = match repository.source_type {
        MarketplaceType::Marketplace => return Err(err(11, "Invalid repository source type")),
        MarketplaceType::Local => {
            let path = if repository.source == "~" {
                home()?
            } else if let Some(rest) = repository.source.strip_prefix("~/") {
                home()?.join(rest)
            } else {
                let path = PathBuf::from(&repository.source);
                if path.is_absolute() {
                    path
                } else {
                    config.root.join(path)
                }
            };
            let path = canonical(&path)?;
            if !path.is_dir() {
                return Err(err(11, format!("Local repository source {} is not a directory. Correct project.repository.source.", path.display())));
            }
            let slash_path = path.to_string_lossy().replace('\\', "/");
            let slash_path = slash_path
                .bytes()
                .map(|byte| match byte {
                    b' ' | b'#' | b'%' | b'?' | 0x80..=0xff => format!("%{byte:02X}"),
                    _ => (byte as char).to_string(),
                })
                .collect::<String>();
            #[cfg(windows)]
            let url = format!("file:///{slash_path}");
            #[cfg(not(windows))]
            let url = format!("file://{slash_path}");
            url
        }
        MarketplaceType::Github | MarketplaceType::Remote => repository.source.clone(),
    };
    Ok(match &repository.reference {
        Some(reference) => format!("{base}#{reference}"),
        None => base,
    })
}

/// Resolve a local repository directly to its working directory.
pub fn local_repository(config: &Config) -> Result<Option<PathBuf>> {
    let Some(repository) = &config.manifest.project.repository else {
        return Ok(None);
    };
    if repository.source_type != MarketplaceType::Local {
        return Ok(None);
    }
    local_repository_path(&config.root, &repository.source).map(Some)
}

pub(crate) fn local_repository_path(root: &Path, source: &str) -> Result<PathBuf> {
    if source.trim().is_empty() {
        return Err(err(11, "Local repository source is empty"));
    }
    let path = if source == "~" {
        home()?
    } else if let Some(rest) = source.strip_prefix("~/") {
        home()?.join(rest)
    } else {
        root.join(source)
    };
    let path = canonical(&path)?;
    if !path.is_dir() {
        return Err(err(11, "Local repository must be a directory"));
    }
    Ok(path)
}
