//! Verified, ref-specific source snapshots used by an Apply operation.
use crate::config::{canonical, git_source, Config, Marketplace, MarketplaceType};
use crate::progress::Update;
use crate::{err, home, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const SPARSE_FILTER_WARNING: &str =
    "Git server did not support blob filtering; the working tree remains sparse.";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize)]
pub(crate) enum SourceKey {
    Local(String),
    Git {
        remote: String,
        reference: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        sparse: Option<String>,
    },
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
        Ok(Self::Git {
            remote,
            reference,
            sparse: None,
        })
    }

    pub fn with_sparse(mut self, directory: Option<&str>) -> Result<Self> {
        if let Some(directory) = directory {
            if !crate::config::safe_git_directory(directory) {
                return Err(err(11, "Invalid sparse Git directory"));
            }
            match &mut self {
                Self::Git { sparse, .. } => *sparse = Some(directory.to_owned()),
                Self::Local(_) => return Err(err(11, "Local sources cannot set sparse")),
            }
        }
        Ok(self)
    }

    pub fn skill(skill: &crate::config::SkillDeclaration) -> Result<Self> {
        Self::new(
            &skill.source_type,
            &skill.source,
            skill.reference.as_deref(),
        )?
        .with_sparse(skill.sparse.as_deref())
    }
}

pub(crate) fn marketplace_name(source: &str, kind: &MarketplaceType) -> String {
    if source.contains("://") || source.starts_with("git@") {
        return crate::git_url::redact(source);
    }
    let remote = if *kind == MarketplaceType::Local {
        None
    } else {
        git_source(source).ok().map(|parsed| parsed.source)
    };
    let source = remote.as_deref().unwrap_or(source);
    let path = source
        .split('?')
        .next()
        .unwrap_or_default()
        .trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\', ':'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("source")
        .trim_end_matches(".git")
        .to_owned()
}

pub(crate) fn source_action(remote: bool, subject: &str) -> String {
    if remote {
        format!("Fetch remote repository for {subject}...")
    } else {
        format!("Inspect local directory for {subject}...")
    }
}

pub(crate) const REMOTE_SOURCE_HELP: &str = "Check the configured Git URL and ref, then verify network access and your Git credentials. Retry when the source is reachable.";
pub(crate) const LOCAL_SOURCE_HELP: &str =
    "Restore the local source directory or correct its path in project.yaml.";

fn source_error(config: &Config, error: crate::AppError, help: &str) -> crate::AppError {
    error.with_context(crate::ErrorContext {
        file: Some(crate::config::project_manifest(&config.root)),
        help: Some(help.into()),
        ..Default::default()
    })
}

pub(crate) fn configured(
    config: &Config,
    mut market_name: impl FnMut(&Marketplace) -> String,
) -> Result<BTreeMap<SourceKey, BTreeSet<String>>> {
    let project = &config.manifest.project;
    let mut keys = BTreeMap::<_, BTreeSet<_>>::new();
    for market in &config.manifest.marketplaces {
        keys.entry(SourceKey::new(
            &market.source_type,
            &market.source,
            market.reference.as_deref(),
        )?)
        .or_default()
        .insert(format!("marketplace {}", market_name(market)));
    }
    for skill in project
        .skills
        .iter()
        .chain(project.paths.iter().flat_map(|path| &path.skills))
        .filter(|skill| skill.source_type != MarketplaceType::Marketplace)
    {
        keys.entry(SourceKey::skill(skill)?)
            .or_default()
            .insert(format!("skill {}", skill.name));
    }
    Ok(keys)
}

pub(crate) fn fetch_for_catalog(root: &Path, key: &SourceKey) -> Result<(SourceSnapshot, bool)> {
    let SourceKey::Git {
        remote,
        reference,
        sparse,
    } = key
    else {
        return Err(err(11, "Expected a Git source"));
    };
    refresh_git(
        &source_directory(root, key)?,
        remote,
        reference,
        sparse.as_deref(),
    )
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
        Self::prepare_reporting(
            config,
            |market| marketplace_name(&market.source, &market.source_type),
            |current, total, update| match update {
                Update::Task { .. } => progress(current, total),
                _ => Ok(()),
            },
        )
    }

    pub(crate) fn prepare_reporting(
        config: &Config,
        market_name: impl FnMut(&Marketplace) -> String,
        mut progress: impl FnMut(usize, usize, Update<'_>) -> Result<()>,
    ) -> Result<Self> {
        let keys = configured(config, market_name)?;
        let mut prepared = Self {
            root: config.root.clone(),
            keys: keys.keys().cloned().collect(),
            entries: BTreeMap::new(),
            warnings: Vec::new(),
        };
        for (index, (key, subjects)) in keys.iter().enumerate() {
            let subject = subjects
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let message = source_action(matches!(key, SourceKey::Git { .. }), &subject);
            progress(
                index + 1,
                keys.len(),
                Update::Task {
                    label: &subject,
                    message: &message,
                },
            )?;
            let warning_count = prepared.warnings.len();
            let snapshot = match key {
                SourceKey::Local(path) => Some(SourceSnapshot {
                    directory: local_directory(&config.root, path)
                        .map_err(|error| source_error(config, error, LOCAL_SOURCE_HELP))?,
                    commit: None,
                    refreshed: true,
                }),
                SourceKey::Git {
                    remote,
                    reference,
                    sparse,
                } => {
                    let directory = source_directory(&config.root, key)?;
                    match refresh_git(&directory, remote, reference, sparse.as_deref()) {
                        Ok((snapshot, filter_limited)) => {
                            if filter_limited {
                                prepared.warnings.push(format!("Git server did not support blob filtering for {subject}; the working tree remains sparse."));
                            }
                            Some(snapshot)
                        }
                        Err(refresh_error) => {
                            let cached =
                                cached_git(&directory, sparse.as_deref()).or_else(|cache_error| {
                                    crate::workspace::previous_skill_source(config, key)
                                        .ok_or(cache_error)
                                });
                            match cached {
                                Ok(snapshot) => {
                                    prepared.warnings.push(format!(
                                        "Could not refresh {subject}. Using local revision {}. {refresh_error}\nNext: {REMOTE_SOURCE_HELP}",
                                        snapshot.commit.as_deref().unwrap_or_default()
                                    ));
                                    Some(snapshot)
                                }
                                Err(_) if native_only(config, key)
                                    && crate::runtime::cached_native_source(config, key) =>
                                {
                                    prepared.warnings.push(format!(
                                        "Could not refresh {subject}. Using local native Marketplace registrations. {refresh_error}\nNext: {REMOTE_SOURCE_HELP}"
                                    ));
                                    None
                                }
                                Err(cache_error) => return Err(source_error(config, err(11, format!(
                                    "Apply blocked. No verified local source for {subject}.\nFetch: {refresh_error}\nLocal cache: {cache_error}"
                                )), REMOTE_SOURCE_HELP)),
                            }
                        }
                    }
                }
            };
            if let Some(snapshot) = snapshot {
                prepared.entries.insert(key.clone(), snapshot);
            }
            progress(
                index + 1,
                keys.len(),
                Update::TaskFinished {
                    warning: prepared.warnings.get(warning_count).map(String::as_str),
                },
            )?;
        }
        Ok(prepared)
    }

    pub fn matches(&self, config: &Config) -> bool {
        self.root == config.root
            && configured(config, |_| String::new())
                .is_ok_and(|sources| sources.keys().eq(self.keys.iter()))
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
        .any(|entry| SourceKey::skill(entry).is_ok_and(|candidate| candidate == *key))
}

fn source_directory(root: &Path, key: &SourceKey) -> Result<PathBuf> {
    let bytes = serde_json::to_vec(key).expect("source key contains only strings");
    Ok(home()?
        .join(".agentenv/workspaces")
        .join(crate::workspace::id(root)?)
        .join("git-sources-v1")
        .join(format!("{:x}", Sha256::digest(bytes))))
}

pub(crate) fn verified_snapshot(root: &Path, key: &SourceKey, commit: &str) -> Result<PathBuf> {
    let SourceKey::Git { sparse, .. } = key else {
        return Err(err(11, "Expected a Git source"));
    };
    checked_git(&source_directory(root, key)?, commit, sparse.as_deref())
}

pub(crate) fn snapshot_location(root: &Path, key: &SourceKey, commit: &str) -> Result<PathBuf> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(err(11, "Invalid revision in source cache"));
    }
    Ok(source_directory(root, key)?.join(commit))
}

/// Resolve a selected directory without following links from the checkout.
pub(crate) fn sparse_directory(root: &Path, sparse: &str) -> Result<PathBuf> {
    if !crate::config::safe_git_directory(sparse) {
        return Err(err(11, "Invalid sparse Git directory"));
    }
    let mut directory = root.to_path_buf();
    for component in sparse.split('/') {
        directory.push(component);
        if !fs::symlink_metadata(&directory).is_ok_and(|metadata| metadata.is_dir()) {
            return Err(err(
                11,
                format!(
                    "Sparse skill directory {} is missing or unsafe.",
                    directory.display()
                ),
            ));
        }
    }
    Ok(directory)
}

fn git(directory: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("-C")
        .arg(directory)
        .args(args)
        .output()
        .map_err(|error| err(11, format!("Cannot run Git: {error}")))?;
    if !output.status.success() {
        if args.first() == Some(&"fetch") {
            return Err(err(
                11,
                format!(
                    "Git fetch failed ({}). Check the remote, network and Git credential helper.",
                    output.status
                ),
            ));
        }
        return Err(err(
            11,
            format!("Git {} failed ({})", args[0], output.status),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

fn io_error(error: std::io::Error) -> crate::AppError {
    err(11, format!("Cannot maintain local source cache: {error}"))
}

fn checked_git(directory: &Path, commit: &str, sparse: Option<&str>) -> Result<PathBuf> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(err(11, "Invalid revision in source cache"));
    }
    let checkout = canonical(&directory.join(commit))?;
    if let Some(expected) = sparse {
        let actual = git(
            &checkout,
            &["-c", "core.quotePath=false", "sparse-checkout", "list"],
        )?;
        if actual != expected {
            return Err(err(
                11,
                format!(
                    "Sparse checkout at {} no longer matches {expected}.",
                    checkout.display()
                ),
            ));
        }
    }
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

/// Fetch and materialize a checkout in an empty staging directory.
pub(crate) fn fetch_checkout(
    directory: &Path,
    remote: &str,
    reference: &str,
    sparse: Option<&str>,
) -> Result<(String, bool)> {
    let (commit, filter_limited) = fetch_objects(directory, remote, reference, sparse)?;
    materialize_checkout(directory, &commit, sparse)?;
    Ok((commit, filter_limited))
}

fn fetch_objects(
    directory: &Path,
    remote: &str,
    reference: &str,
    sparse: Option<&str>,
) -> Result<(String, bool)> {
    if sparse.is_some_and(|path| !crate::config::safe_git_directory(path)) {
        return Err(err(11, "Invalid sparse Git directory"));
    }
    git(directory, &["init", "--quiet"])?;
    let mut args = vec!["fetch", "--quiet", "--depth", "1", "--no-tags"];
    if sparse.is_some() {
        args.push("--filter=blob:none");
    }
    args.extend(["--", remote, reference]);
    let fetch = |args: &[&str]| {
        Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .arg("-C")
            .arg(directory)
            .args(args)
            .output()
            .map_err(|error| err(11, format!("Cannot run Git: {error}")))
    };
    let mut output = fetch(&args)?;
    let diagnostic = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    let unsupported = sparse.is_some()
        && (diagnostic.contains("filtering not recognized")
            || (diagnostic.contains("filter")
                && (diagnostic.contains("not supported")
                    || diagnostic.contains("does not support")
                    || diagnostic.contains("unknown option"))));
    if unsupported && !output.status.success() {
        args.retain(|arg| *arg != "--filter=blob:none");
        output = fetch(&args)?;
    }
    if !output.status.success() {
        return Err(err(
            11,
            format!(
                "Git fetch failed ({}). Check the remote, network and Git credential helper.",
                output.status
            ),
        ));
    }
    let commit = git(directory, &["rev-parse", "FETCH_HEAD^{commit}"])?;
    Ok((commit, unsupported))
}

fn materialize_checkout(directory: &Path, commit: &str, sparse: Option<&str>) -> Result<()> {
    if let Some(path) = sparse {
        git(directory, &["sparse-checkout", "set", "--cone", "--", path])?;
    }
    git(directory, &["checkout", "--quiet", "--detach", commit])?;
    Ok(())
}

fn refresh_git(
    directory: &Path,
    remote: &str,
    reference: &str,
    sparse: Option<&str>,
) -> Result<(SourceSnapshot, bool)> {
    fs::create_dir_all(directory).map_err(io_error)?;
    let staging = tempfile::tempdir_in(directory).map_err(io_error)?;
    let (commit, filter_limited) = fetch_objects(staging.path(), remote, reference, sparse)?;
    let checkout = directory.join(&commit);
    if !checkout.exists() {
        materialize_checkout(staging.path(), &commit, sparse)?;
        match fs::rename(staging.path(), &checkout) {
            Ok(()) => {}
            Err(_) if checkout.is_dir() => {} // A concurrent refresh published the same commit.
            Err(error) => return Err(io_error(error)),
        }
    }
    let checkout = checked_git(directory, &commit, sparse)?;
    let mut revision = tempfile::NamedTempFile::new_in(directory).map_err(io_error)?;
    revision.write_all(commit.as_bytes()).map_err(io_error)?;
    revision
        .persist(directory.join("revision"))
        .map_err(|error| io_error(error.error))?;
    Ok((
        SourceSnapshot {
            directory: checkout,
            commit: Some(commit),
            refreshed: true,
        },
        filter_limited,
    ))
}

fn cached_git(directory: &Path, sparse: Option<&str>) -> Result<SourceSnapshot> {
    let commit = fs::read_to_string(directory.join("revision")).map_err(io_error)?;
    Ok(SourceSnapshot {
        directory: checked_git(directory, &commit, sparse)?,
        commit: Some(commit),
        refreshed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_known_marketplace_name_and_skill_before_fetching_a_shared_source() {
        let project = tempfile::tempdir().unwrap();
        let config = crate::config::validate_text(
            project.path(),
            "\
apiVersion: uae@v2
projectLayout: single
id: demo
name: Demo
agents: [codex]
marketplaces:
  - {type: github, source: team/catalog}
project:
  specification: {type: openspec, path: openspec}
  skills:
    - {type: github, source: team/catalog, name: review}
  paths: []
",
        )
        .unwrap();
        let mut updates = Vec::new();
        let result = PreparedSources::prepare_reporting(
            &config,
            |_| "Team Tools".into(),
            |current, total, update| {
                assert_eq!((current, total), (1, 1));
                let Update::Task { label, message } = update else {
                    panic!("expected a source task")
                };
                updates.push((label.to_owned(), message.to_owned()));
                Err(err(99, "Stop before running Git"))
            },
        );
        assert_eq!(result.err().unwrap().code, 99);
        assert_eq!(
            updates,
            vec![(
                "marketplace Team Tools, skill review".into(),
                "Fetch remote repository for marketplace Team Tools, skill review...".into(),
            )]
        );
        assert_eq!(
            marketplace_name("team/catalog@v1", &MarketplaceType::Github),
            "catalog"
        );
        assert_eq!(
            source_action(false, "skill review"),
            "Inspect local directory for skill review..."
        );
    }
}
