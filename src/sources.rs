//! Verified, ref-specific source snapshots used by an Apply operation.
use crate::config::{canonical, git_source, Config, MarketplaceType};
use crate::{err, home, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize)]
pub(crate) enum SourceKey {
    Local(String),
    Git { remote: String, reference: String },
}

impl SourceKey {
    pub fn new(kind: &MarketplaceType, source: &str, reference: Option<&str>) -> Result<Self> {
        match kind {
            MarketplaceType::Local => return Ok(Self::Local(source.into())),
            MarketplaceType::Marketplace => {
                return Err(err(11, "A Marketplace skill needs its catalog source"))
            }
            _ => {}
        }
        let parsed = git_source(source)?;
        let remote = if *kind == MarketplaceType::Github {
            format!(
                "https://github.com/{}.git",
                parsed.source.trim_end_matches(".git")
            )
        } else {
            parsed.source
        };
        let reference = reference
            .map(str::to_owned)
            .or(parsed.reference)
            .unwrap_or_else(|| "HEAD".into());
        Ok(Self::Git { remote, reference })
    }
}

fn configured(config: &Config) -> Result<BTreeSet<SourceKey>> {
    let project = &config.manifest.project;
    config
        .manifest
        .marketplaces
        .iter()
        .map(|market| {
            SourceKey::new(
                &market.source_type,
                &market.source,
                market.reference.as_deref(),
            )
        })
        .chain(
            project
                .skills
                .iter()
                .chain(project.paths.iter().flat_map(|path| &path.skills))
                .filter(|skill| skill.source_type != MarketplaceType::Marketplace)
                .map(|skill| {
                    SourceKey::new(
                        &skill.source_type,
                        &skill.source,
                        skill.reference.as_deref(),
                    )
                }),
        )
        .collect()
}

pub(crate) fn fetch_for_catalog(root: &Path, key: &SourceKey) -> Result<SourceSnapshot> {
    let SourceKey::Git { remote, reference } = key else {
        return Err(err(11, "Expected a Git source"));
    };
    refresh_git(&source_directory(root, key)?, remote, reference)
}

pub(crate) fn local_directory(root: &Path, source: &str) -> Result<PathBuf> {
    let path = if source == "~" {
        home()?
    } else if let Some(path) = source.strip_prefix("~/") {
        home()?.join(path)
    } else {
        root.join(source)
    };
    if !path.is_dir() {
        return Err(err(
            11,
            format!(
                "Local source {} is missing or is not a directory.",
                path.display()
            ),
        ));
    }
    canonical(&path)
}

pub(crate) struct SourceSnapshot {
    pub directory: PathBuf,
    pub commit: Option<String>,
    pub refreshed: bool,
}

pub struct PreparedSources {
    root: PathBuf,
    keys: BTreeSet<SourceKey>,
    entries: BTreeMap<SourceKey, SourceSnapshot>,
    pub warnings: Vec<String>,
}

impl PreparedSources {
    pub fn prepare(
        config: &Config,
        mut progress: impl FnMut(usize, usize) -> Result<()>,
    ) -> Result<Self> {
        let keys = configured(config)?;
        let mut prepared = Self {
            root: config.root.clone(),
            keys: keys.clone(),
            entries: BTreeMap::new(),
            warnings: Vec::new(),
        };
        for (index, key) in keys.iter().enumerate() {
            progress(index + 1, keys.len())?;
            let snapshot = match key {
                SourceKey::Local(path) => SourceSnapshot {
                    directory: local_directory(&config.root, path)?,
                    commit: None,
                    refreshed: true,
                },
                SourceKey::Git { remote, reference } => {
                    let directory = source_directory(&config.root, key)?;
                    match refresh_git(&directory, remote, reference) {
                        Ok(snapshot) => snapshot,
                        Err(refresh_error) => {
                            let cached = cached_git(&directory).or_else(|cache_error| {
                                crate::workspace::previous_skill_source(config, key)
                                    .ok_or(cache_error)
                            });
                            let snapshot = match cached {
                                Ok(snapshot) => snapshot,
                                Err(_) if native_only(config, key)
                                    && crate::runtime::cached_native_source(config, key) =>
                                {
                                    prepared.warnings.push(format!(
                                        "Could not refresh {remote} at {reference}. Using local native Marketplace registrations. {refresh_error}"
                                    ));
                                    continue;
                                }
                                Err(cache_error) => return Err(err(11, format!(
                                    "Apply blocked. No verified local source for {remote} at {reference}. Refresh failed: {refresh_error}. {cache_error}"
                                ))),
                            };
                            prepared.warnings.push(format!(
                                "Could not refresh {remote} at {reference}. Using local revision {}. {refresh_error}",
                                snapshot.commit.as_deref().unwrap_or_default()
                            ));
                            snapshot
                        }
                    }
                }
            };
            prepared.entries.insert(key.clone(), snapshot);
        }
        Ok(prepared)
    }

    pub fn matches(&self, config: &Config) -> bool {
        self.root == config.root
            && configured(config).is_ok_and(|sources| sources == self.keys)
            && self
                .keys
                .iter()
                .all(|key| self.entries.contains_key(key) || native_only(config, key))
    }

    pub(crate) fn snapshot(
        &self,
        kind: &MarketplaceType,
        source: &str,
        reference: Option<&str>,
    ) -> Result<&SourceSnapshot> {
        self.snapshot_for(&SourceKey::new(kind, source, reference)?)
    }

    pub(crate) fn snapshot_for(&self, key: &SourceKey) -> Result<&SourceSnapshot> {
        self.entries
            .get(key)
            .ok_or_else(|| err(11, "Source was not checked before Apply"))
    }

    pub(crate) fn refreshed(&self, key: &SourceKey) -> bool {
        self.entries
            .get(key)
            .is_some_and(|snapshot| snapshot.refreshed)
    }

    pub(crate) fn marketplace_refreshed(&self, entry: &crate::config::Marketplace) -> Result<bool> {
        Ok(self.refreshed(&SourceKey::new(
            &entry.source_type,
            &entry.source,
            entry.reference.as_deref(),
        )?))
    }

    pub(crate) fn marketplace(
        &self,
        entry: &crate::config::Marketplace,
    ) -> Result<&SourceSnapshot> {
        self.snapshot(
            &entry.source_type,
            &entry.source,
            entry.reference.as_deref(),
        )
    }
}

fn native_only(config: &Config, key: &SourceKey) -> bool {
    let project = &config.manifest.project;
    !config.manifest.marketplaces.iter().any(|entry| {
        entry.agentenv
            && SourceKey::new(
                &entry.source_type,
                &entry.source,
                entry.reference.as_deref(),
            )
            .is_ok_and(|candidate| candidate == *key)
    }) && !project
        .skills
        .iter()
        .chain(project.paths.iter().flat_map(|path| &path.skills))
        .any(|entry| {
            SourceKey::new(
                &entry.source_type,
                &entry.source,
                entry.reference.as_deref(),
            )
            .is_ok_and(|candidate| candidate == *key)
        })
}

fn source_directory(root: &Path, key: &SourceKey) -> Result<PathBuf> {
    let bytes = serde_json::to_vec(key).expect("source key contains only strings");
    Ok(home()?
        .join(".agentenv/workspaces")
        .join(crate::workspace::id(root)?)
        .join("git-sources-v1")
        .join(format!("{:x}", Sha256::digest(bytes))))
}

fn git(directory: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(args)
        .output()
        .map_err(|error| err(11, format!("Cannot run Git: {error}")))?;
    if !output.status.success() {
        return Err(err(
            11,
            format!(
                "Git {} failed: {}",
                args[0],
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

fn io_error(error: std::io::Error) -> crate::AppError {
    err(11, format!("Cannot maintain local source cache: {error}"))
}

fn checked_git(directory: &Path, commit: &str) -> Result<PathBuf> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(err(11, "Invalid revision in source cache"));
    }
    let checkout = canonical(&directory.join(commit))?;
    if git(&checkout, &["rev-parse", "HEAD"])? != commit
        || !git(
            &checkout,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignored",
            ],
        )?
        .is_empty()
    {
        return Err(err(
            11,
            format!("Local source at {} was modified", checkout.display()),
        ));
    }
    Ok(checkout)
}

fn refresh_git(directory: &Path, remote: &str, reference: &str) -> Result<SourceSnapshot> {
    fs::create_dir_all(directory).map_err(io_error)?;
    let staging = tempfile::tempdir_in(directory).map_err(io_error)?;
    git(staging.path(), &["init", "--quiet"])?;
    git(
        staging.path(),
        &[
            "fetch",
            "--quiet",
            "--depth",
            "1",
            "--no-tags",
            "--",
            remote,
            reference,
        ],
    )?;
    let commit = git(staging.path(), &["rev-parse", "FETCH_HEAD^{commit}"])?;
    let checkout = directory.join(&commit);
    if !checkout.exists() {
        git(
            staging.path(),
            &["checkout", "--quiet", "--detach", &commit],
        )?;
        match fs::rename(staging.path(), &checkout) {
            Ok(()) => {}
            Err(_) if checkout.is_dir() => {} // A concurrent refresh published the same commit.
            Err(error) => return Err(io_error(error)),
        }
    }
    let checkout = checked_git(directory, &commit)?;
    let mut revision = tempfile::NamedTempFile::new_in(directory).map_err(io_error)?;
    revision.write_all(commit.as_bytes()).map_err(io_error)?;
    revision
        .persist(directory.join("revision"))
        .map_err(|error| io_error(error.error))?;
    Ok(SourceSnapshot {
        directory: checkout,
        commit: Some(commit),
        refreshed: true,
    })
}

fn cached_git(directory: &Path) -> Result<SourceSnapshot> {
    let commit = fs::read_to_string(directory.join("revision")).map_err(io_error)?;
    Ok(SourceSnapshot {
        directory: checked_git(directory, &commit)?,
        commit: Some(commit),
        refreshed: false,
    })
}
