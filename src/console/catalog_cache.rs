//! Machine-local catalog snapshots used by the project configuration editor.
use super::catalog::{self, MarketplaceInfo};
use crate::config::MarketplaceType;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const NOT_INDEXED: &str = "Metadata not cached · F11 Refresh Metadata";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(super) struct CatalogSource {
    pub kind: String,
    pub source: String,
    pub reference: Option<String>,
    pub sparse: Option<String>,
}

impl CatalogSource {
    pub fn fetch(&self, root: &Path) -> MarketplaceInfo {
        if self.kind == "local" {
            return catalog::fetch(
                root,
                &self.kind,
                &self.source,
                self.reference.as_deref(),
                self.sparse.as_deref(),
            );
        }
        let kind = if self.kind == "github" {
            MarketplaceType::Github
        } else {
            MarketplaceType::Remote
        };
        match crate::sources::SourceKey::new(&kind, &self.source, self.reference.as_deref())
            .and_then(|key| key.with_sparse(self.sparse.as_deref()))
            .and_then(|key| crate::sources::fetch_for_catalog(root, &key))
        {
            Ok((snapshot, filter_limited)) => {
                let mut info = match self.sparse.as_deref().map_or_else(
                    || Ok(snapshot.directory.clone()),
                    |path| crate::sources::sparse_directory(&snapshot.directory, path),
                ) {
                    Ok(directory) => catalog::inspect(&directory, String::new()),
                    Err(error) => MarketplaceInfo {
                        status: error.message,
                        ..Default::default()
                    },
                };
                if filter_limited {
                    info.output
                        .push(crate::sources::SPARSE_FILTER_WARNING.into());
                }
                info
            }
            Err(error) => MarketplaceInfo {
                status: error.message,
                ..Default::default()
            },
        }
    }

    pub fn fetch_key(&self) -> Self {
        if self.kind == "local" {
            return self.clone();
        }
        let Ok((source, reference)) =
            catalog::remote_location(&self.kind, &self.source, self.reference.as_deref())
        else {
            return self.clone();
        };
        Self {
            kind: "remote".into(),
            source,
            reference: Some(reference),
            sparse: self.sparse.clone(),
        }
    }

    fn snapshot_path(&self, directory: &Path) -> PathBuf {
        let bytes = serde_json::to_vec(self).expect("catalog source contains only strings");
        directory.join(format!("{:x}.json", Sha256::digest(bytes)))
    }
}

#[derive(Deserialize, Serialize)]
struct Snapshot {
    #[serde(default)]
    refreshed_at: Option<i64>,
    #[serde(flatten)]
    info: MarketplaceInfo,
}

impl Snapshot {
    fn new(info: MarketplaceInfo) -> Self {
        Self {
            refreshed_at: unix_seconds(SystemTime::now()),
            info,
        }
    }

    fn read(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let mut snapshot: Self = serde_json::from_slice(&bytes).ok()?;
        if snapshot.info.status != "Ready" {
            return None;
        }
        // Snapshots written before the timestamp field used the file's modification time.
        if snapshot.refreshed_at.is_none() {
            snapshot.refreshed_at = fs::metadata(path)
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(unix_seconds);
        }
        Some(snapshot)
    }
}

fn unix_seconds(time: SystemTime) -> Option<i64> {
    i64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()
}

pub(super) fn format_last_refresh(timestamp: Option<i64>) -> String {
    let Some(date) =
        timestamp.and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
    else {
        return "Updated: never".into();
    };
    format!(
        "Updated: {} {:02}:{:02}:{:02} UTC",
        date.date(),
        date.hour(),
        date.minute(),
        date.second(),
    )
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct CatalogRequest {
    pub source: CatalogSource,
    pub skill: Option<String>,
}

impl From<CatalogSource> for CatalogRequest {
    fn from(source: CatalogSource) -> Self {
        Self {
            source,
            skill: None,
        }
    }
}

pub(super) struct CatalogCache {
    directory: Option<PathBuf>,
    legacy_directory: Option<PathBuf>,
    snapshots: BTreeMap<CatalogSource, Option<Snapshot>>,
}

pub(super) struct RefreshReport {
    pub refreshed: usize,
    pub errors: Vec<String>,
    pub filter_limited: bool,
}

impl RefreshReport {
    pub fn summary(&self, total: usize) -> String {
        if total == 0 {
            return "No catalog sources to refresh".into();
        }
        let mut summary = format!("Refreshed {} of {total} sources", self.refreshed);
        if self.filter_limited {
            summary.push_str(" · ");
            summary.push_str(crate::sources::SPARSE_FILTER_WARNING);
        }
        summary
    }
}

fn marketplace_label(cache: &mut CatalogCache, market: &crate::config::Marketplace) -> String {
    let kind = match market.source_type {
        MarketplaceType::Local => "local",
        MarketplaceType::Github => "github",
        _ => "remote",
    };
    let source = CatalogSource {
        kind: kind.into(),
        source: market.source.clone(),
        reference: market.reference.clone(),
        sparse: None,
    }
    .fetch_key();
    cache
        .cached(&source)
        .and_then(|info| info.name.as_ref().or(info.id.as_ref()))
        .cloned()
        .unwrap_or_else(|| crate::sources::marketplace_name(&market.source, &market.source_type))
}

pub(super) fn metadata_plan(config: &crate::config::Config) -> crate::Result<Vec<Vec<String>>> {
    let mut cache = CatalogCache::new(&config.root);
    Ok(
        crate::sources::configured(config, |market| marketplace_label(&mut cache, market))?
            .into_values()
            .map(|subjects| subjects.into_iter().collect())
            .collect(),
    )
}

pub fn refresh_metadata_for_apply(
    config: &crate::config::Config,
    mut progress: impl FnMut(usize, usize, crate::progress::Update<'_>) -> crate::Result<()>,
) -> crate::Result<crate::sources::PreparedSources> {
    let source_for =
        |kind: &MarketplaceType, source: &str, reference: Option<&str>, sparse: Option<&str>| {
            let source_key = crate::sources::SourceKey::new(kind, source, reference)
                .and_then(|key| key.with_sparse(sparse));
            let kind = match kind {
                MarketplaceType::Local => "local",
                MarketplaceType::Github => "github",
                MarketplaceType::Remote => "remote",
                MarketplaceType::Marketplace => return None,
            };
            Some((
                CatalogSource {
                    kind: kind.into(),
                    source: source.into(),
                    reference: reference.map(str::to_owned),
                    sparse: sparse.map(str::to_owned),
                }
                .fetch_key(),
                source_key,
            ))
        };
    let project = &config.manifest.project;
    let sources: BTreeMap<_, _> = config
        .manifest
        .marketplaces
        .iter()
        .filter_map(|entry| {
            source_for(
                &entry.source_type,
                &entry.source,
                entry.reference.as_deref(),
                None,
            )
        })
        .chain(
            project
                .skills
                .iter()
                .chain(project.paths.iter().flat_map(|path| &path.skills))
                .filter_map(|entry| {
                    source_for(
                        &entry.source_type,
                        &entry.source,
                        entry.reference.as_deref(),
                        entry.sparse.as_deref(),
                    )
                }),
        )
        .collect();

    let mut cache = CatalogCache::new(&config.root);
    let mut prepared = crate::sources::PreparedSources::prepare_reporting(
        config,
        |market| marketplace_label(&mut cache, market),
        &mut progress,
    )?;
    let total = sources.len();
    for (source, key) in sources {
        let key = key?;
        if prepared.refreshed(&key) {
            let snapshot = prepared.snapshot_for(&key)?;
            let directory = source.sparse.as_deref().map_or_else(
                || Ok(snapshot.directory.clone()),
                |path| crate::sources::sparse_directory(&snapshot.directory, path),
            );
            let Ok(directory) = directory else { continue };
            let info = catalog::inspect(&directory, String::new());
            if info.status == "Ready" {
                if let Err(error) = cache.persist(&source, &Snapshot::new(info)) {
                    let warning = format!(
                        "Could not update editor metadata for {}: {error}",
                        source.source
                    );
                    progress(total, total, crate::progress::Update::Warning(&warning))?;
                    prepared.warnings.push(warning);
                }
            }
        }
    }
    Ok(prepared)
}

impl CatalogCache {
    pub fn new(root: &Path) -> Self {
        let locations = crate::home().ok().zip(crate::workspace::id(root).ok());
        Self {
            directory: locations.as_ref().map(|(home, id)| {
                home.join(".agentenv/workspaces")
                    .join(id)
                    .join("config-catalogs-v1")
            }),
            legacy_directory: locations
                .map(|(home, id)| home.join(".agentenv/config-catalogs-v1").join(id)),
            snapshots: BTreeMap::new(),
        }
    }

    pub fn cached(&mut self, source: &CatalogSource) -> Option<&MarketplaceInfo> {
        let source = source.fetch_key();
        self.snapshots
            .entry(source.clone())
            .or_insert_with(|| {
                [self.directory.as_deref(), self.legacy_directory.as_deref()]
                    .into_iter()
                    .flatten()
                    .find_map(|dir| Snapshot::read(&source.snapshot_path(dir)))
            })
            .as_ref()
            .map(|entry| &entry.info)
    }

    pub fn get(&mut self, root: &Path, source: &CatalogSource) -> Option<&MarketplaceInfo> {
        if self.cached(source).is_none() && source.kind == "local" {
            let key = source.fetch_key();
            let info = source.fetch(root);
            let mut snapshot = Snapshot::new(info);
            if snapshot.info.status == "Ready" {
                let _ = self.persist(&key, &snapshot);
            } else {
                snapshot.refreshed_at = None;
            }
            self.snapshots.insert(key, Some(snapshot));
        }
        self.cached(source)
    }

    pub fn last_refresh(&mut self, sources: &BTreeSet<CatalogSource>) -> Option<i64> {
        sources
            .iter()
            .filter_map(|source| {
                self.cached(source);
                self.snapshots
                    .get(&source.fetch_key())?
                    .as_ref()?
                    .refreshed_at
            })
            .max()
    }

    pub fn missing_sources(
        &mut self,
        requests: BTreeSet<CatalogRequest>,
    ) -> BTreeSet<CatalogSource> {
        requests
            .into_iter()
            .filter_map(|request| {
                let present = self.cached(&request.source).is_some_and(|info| {
                    info.status == "Ready"
                        && request
                            .skill
                            .as_ref()
                            .is_none_or(|name| info.skills.contains(name))
                });
                (!present).then_some(request.source)
            })
            .collect()
    }

    /// Refresh each distinct source once and keep the last successful snapshot on failure.
    pub fn refresh(
        &mut self,
        sources: &BTreeSet<CatalogSource>,
        mut fetch: impl FnMut(&CatalogSource) -> crate::Result<MarketplaceInfo>,
    ) -> crate::Result<RefreshReport> {
        let mut report = RefreshReport {
            refreshed: 0,
            errors: Vec::new(),
            filter_limited: false,
        };
        for source in sources {
            let mut info = fetch(source)?;
            if info.status != "Ready" {
                let help = if source.kind == "local" {
                    crate::sources::LOCAL_SOURCE_HELP
                } else {
                    crate::sources::REMOTE_SOURCE_HELP
                };
                report.errors.push(format!(
                    "ERROR: Could not refresh {}.\n{}\nNext: {help}",
                    source.source, info.status,
                ));
                continue;
            }

            report.refreshed += 1;
            report.filter_limited |= info
                .output
                .iter()
                .any(|line| line == crate::sources::SPARSE_FILTER_WARNING);
            // Command output belongs to the current session and can include credentials.
            info.output.clear();
            info.signature.clear();
            let snapshot = Snapshot::new(info);
            if let Err(error) = self.persist(source, &snapshot) {
                report
                    .errors
                    .push(format!("ERROR: Could not cache {}: {error}\nNext: Check that the local AgentEnv workspace cache is writable and has free space, then refresh again.", source.source));
            }
            self.snapshots.insert(source.clone(), Some(snapshot));
        }
        Ok(report)
    }

    fn persist(&self, source: &CatalogSource, snapshot: &Snapshot) -> io::Result<()> {
        let directory = self
            .directory
            .as_deref()
            .ok_or_else(|| io::Error::other("Local cache directory unavailable"))?;
        fs::create_dir_all(directory)?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut temporary, snapshot)?;
        temporary
            .persist(source.snapshot_path(directory))
            .map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_reports_sparse_filter_limit_without_persisting_output() {
        let directory = tempfile::tempdir().unwrap();
        let mut catalogs = cache(directory.path());
        let source = remote();
        let report = catalogs
            .refresh(&BTreeSet::from([source.clone()]), |_| {
                Ok(MarketplaceInfo {
                    status: "Ready".into(),
                    output: vec![crate::sources::SPARSE_FILTER_WARNING.into()],
                    ..Default::default()
                })
            })
            .unwrap();
        assert!(report.summary(1).contains("did not support blob filtering"));
        assert!(cache(directory.path())
            .cached(&source)
            .unwrap()
            .output
            .is_empty());
    }

    fn cache(directory: &Path) -> CatalogCache {
        CatalogCache {
            directory: Some(directory.to_path_buf()),
            legacy_directory: None,
            snapshots: BTreeMap::new(),
        }
    }

    fn remote() -> CatalogSource {
        CatalogSource {
            kind: "remote".into(),
            source: "https://example.invalid/team/skills.git".into(),
            reference: Some("main".into()),
            sparse: None,
        }
    }

    #[test]
    fn cold_remote_cache_stays_empty_until_refresh_and_survives_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let mut first = cache(directory.path());
        let source = remote();
        assert!(first.get(directory.path(), &source).is_none());
        assert!(first.get(directory.path(), &source).is_none());
        let mut fetches = 0;
        let report = first
            .refresh(&BTreeSet::from([source.clone()]), |_| {
                fetches += 1;
                Ok(MarketplaceInfo {
                    status: "Ready".into(),
                    output: vec!["fetch output".into()],
                    skill_descriptions: BTreeMap::from([("review".into(), "Review code".into())]),
                    ..Default::default()
                })
            })
            .unwrap();
        assert_eq!(fetches, 1);
        assert!(report.errors.is_empty());
        let mut reopened = cache(directory.path());
        let info = reopened.get(directory.path(), &source).unwrap();
        assert_eq!(info.skill_descriptions["review"], "Review code");
        assert!(info.output.is_empty());
        let other_ref = CatalogSource {
            reference: Some("other".into()),
            ..source
        };
        assert!(reopened.get(directory.path(), &other_ref).is_none());
    }

    #[test]
    fn refresh_time_survives_reopen_and_legacy_snapshots_have_a_time() {
        let directory = tempfile::tempdir().unwrap();
        let source = remote();
        let sources = BTreeSet::from([source.clone()]);
        let path = source.snapshot_path(directory.path());
        fs::write(
            &path,
            serde_json::to_vec(&MarketplaceInfo {
                status: "Ready".into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .unwrap();
        assert!(cache(directory.path()).last_refresh(&sources).is_some());

        let mut first = cache(directory.path());
        first
            .refresh(&sources, |_| {
                Ok(MarketplaceInfo {
                    status: "Ready".into(),
                    ..Default::default()
                })
            })
            .unwrap();
        let stamp = first.last_refresh(&sources).unwrap();
        assert_eq!(cache(directory.path()).last_refresh(&sources), Some(stamp));
        assert_eq!(
            format_last_refresh(Some(1_704_164_645)),
            "Updated: 2024-01-02 03:04:05 UTC"
        );
    }

    #[test]
    fn editing_a_source_fetches_only_uncached_metadata_or_unknown_skills() {
        let directory = tempfile::tempdir().unwrap();
        let mut cache = cache(directory.path());
        let source = remote();
        cache
            .refresh(&BTreeSet::from([source.clone()]), |_| {
                Ok(MarketplaceInfo {
                    status: "Ready".into(),
                    skills: vec!["review".into()],
                    ..Default::default()
                })
            })
            .unwrap();
        let other_ref = CatalogSource {
            reference: Some("release".into()),
            ..source.clone()
        };
        assert_eq!(
            cache.missing_sources(BTreeSet::from([
                CatalogRequest::from(source.clone()),
                CatalogRequest {
                    source: source.clone(),
                    skill: Some("review".into())
                },
                CatalogRequest::from(other_ref.clone()),
            ])),
            BTreeSet::from([other_ref])
        );
        assert_eq!(
            cache.missing_sources(BTreeSet::from([CatalogRequest {
                source: source.clone(),
                skill: Some("new-skill".into())
            },])),
            BTreeSet::from([source])
        );
    }

    #[test]
    fn failed_refresh_preserves_the_last_successful_snapshot() {
        let directory = tempfile::tempdir().unwrap();
        let source = remote();
        let sources = BTreeSet::from([source.clone()]);
        let mut cache = cache(directory.path());
        cache
            .refresh(&sources, |_| {
                Ok(MarketplaceInfo {
                    status: "Ready".into(),
                    id: Some("catalog".into()),
                    ..Default::default()
                })
            })
            .unwrap();
        let original = fs::read(source.snapshot_path(directory.path())).unwrap();
        let report = cache
            .refresh(&sources, |_| {
                Ok(MarketplaceInfo {
                    status: "Offline".into(),
                    ..Default::default()
                })
            })
            .unwrap();
        assert_eq!(report.refreshed, 0);
        assert!(report.errors[0].contains("Offline"));
        assert_eq!(
            cache.get(directory.path(), &source).unwrap().id.as_deref(),
            Some("catalog")
        );
        assert_eq!(
            fs::read(source.snapshot_path(directory.path())).unwrap(),
            original
        );
    }
}
