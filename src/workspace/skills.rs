use crate::config::{
    canonical, git_source, Config, ConfigSource, MarketplaceType, SkillDeclaration,
};
use crate::{err, home, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub source: PathBuf,
    pub identity: String,
    pub digest: String,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub source_reference: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Selection {
    pub path: String,
    pub skills: BTreeMap<String, Skill>,
}

pub(super) struct Resolved {
    pub selections: Vec<Selection>,
    pub files: BTreeMap<String, BTreeMap<PathBuf, Vec<u8>>>,
}

pub(super) fn empty(roots: &[PathBuf]) -> Resolved {
    Resolved {
        selections: roots
            .iter()
            .map(|root| Selection {
                path: if root == &roots[0] {
                    ".".into()
                } else {
                    root.strip_prefix(&roots[0])
                        .expect("project root")
                        .to_string_lossy()
                        .into_owned()
                },
                skills: BTreeMap::new(),
            })
            .collect(),
        files: BTreeMap::new(),
    }
}

#[derive(Deserialize)]
struct Frontmatter {
    name: String,
    #[serde(default)]
    description: String,
}

pub(crate) fn skill_metadata(bytes: &[u8]) -> Option<(String, String)> {
    let metadata = frontmatter(bytes)?;
    Some((metadata.name, metadata.description))
}

pub(crate) fn description_in_source(root: &Path, name: &str) -> Option<String> {
    let mut candidates = Vec::new();
    find_candidates(root, name, &mut candidates).ok()?;
    if candidates.len() != 1 {
        return None;
    }
    let (_, metadata) = candidates.pop()?;
    (!metadata.description.trim().is_empty()).then_some(metadata.description)
}

struct Source {
    inspected: PathBuf,
    mapped: PathBuf,
    revision: String,
    _staging: Option<tempfile::TempDir>,
}

fn git(directory: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("-C")
        .arg(directory)
        .args(args)
        .output()
        .map_err(|e| err(11, format!("Cannot run Git: {e}")))?;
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
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[derive(Clone, Copy)]
pub(super) enum ResolveMode<'a> {
    Preview,
    Setup(&'a crate::sources::PreparedSources),
    Installed(&'a [Selection]),
}

fn git_cache(remote: &str, commit: &str) -> Result<PathBuf> {
    let key = format!("{:x}", Sha256::digest(remote.as_bytes()));
    Ok(home()?
        .join(".agentenv/skill-sources")
        .join(key)
        .join(commit))
}

fn verify_git_cache(path: &Path, commit: &str) -> Result<()> {
    let status = git(
        path,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignored",
        ],
    )?;
    if !status.is_empty() || git(path, &["rev-parse", "HEAD"])? != commit {
        return Err(err(11, format!("Managed skill source {} changed. Review and remove that cache entry, then rerun agentenv apply.", path.display())));
    }
    Ok(())
}

pub(crate) fn previous_skill_source(
    config: &Config,
    key: &crate::sources::SourceKey,
) -> Option<crate::sources::SourceSnapshot> {
    let crate::sources::SourceKey::Git {
        remote: expected_remote,
        ..
    } = key
    else {
        return None;
    };
    let workspace = super::get(&config.root).ok()??;
    // Older skill caches only recorded a resolved commit. The unchanged applied
    // manifest proves that the requested ref is the one previously resolved.
    if workspace.manifest_digest != config.digest {
        return None;
    }
    let project = &config.manifest.project;
    let mut matched = std::iter::once((".", &project.skills))
        .chain(
            project
                .paths
                .iter()
                .map(|path| (path.path.as_str(), &path.skills)),
        )
        .flat_map(|(scope, skills)| skills.iter().map(move |skill| (scope, skill)))
        .filter(|(_, skill)| {
            matches!(
                skill.source_type,
                MarketplaceType::Github | MarketplaceType::Remote
            )
        })
        .filter(|(_, skill)| {
            crate::sources::SourceKey::skill(skill).is_ok_and(|candidate| candidate == *key)
        })
        .map(|(scope, skill)| {
            let selected = workspace
                .selections
                .iter()
                .find(|selection| Path::new(&selection.path) == Path::new(scope))?
                .skills
                .get(&skill.name)?;
            let (remote, commit) = selected.revision.rsplit_once('#')?;
            if (remote != expected_remote
                && !(skill.source_type == MarketplaceType::Github
                    && remote == expected_remote.trim_end_matches(".git")))
                || !matches!(commit.len(), 40 | 64)
                || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return None;
            }
            let directory = if skill.sparse.is_some() {
                crate::sources::verified_snapshot(&config.root, key, commit).ok()?
            } else {
                let directory = canonical(&git_cache(remote, commit).ok()?).ok()?;
                verify_git_cache(&directory, commit).ok()?;
                directory
            };
            Some((directory, commit.to_owned()))
        });
    let (directory, commit) = matched.next()??;
    if !matched.all(|candidate| candidate.is_some_and(|(_, revision)| revision == commit)) {
        return None;
    }
    Some(crate::sources::SourceSnapshot {
        directory,
        commit: Some(commit),
        refreshed: false,
    })
}

fn source(
    config: &Config,
    entry: &SkillDeclaration,
    mode: ResolveMode<'_>,
    progress: &mut dyn FnMut(crate::progress::Update<'_>) -> Result<()>,
) -> Result<Source> {
    if entry.source_type == MarketplaceType::Marketplace {
        for market in config.manifest.marketplaces.iter().filter(|m| m.agentenv) {
            let declaration = SkillDeclaration {
                source_type: market.source_type.clone(),
                source: if market.source_type == MarketplaceType::Local
                    && !matches!(mode, ResolveMode::Setup(_))
                {
                    crate::config::marketplace_source(config, market)?
                } else {
                    market.source.clone()
                },
                name: entry.name.clone(),
                reference: market.reference.clone(),
                sparse: None,
            };
            let installed = if matches!(mode, ResolveMode::Installed(_)) {
                match source(config, &declaration, mode, progress) {
                    Ok(source) => Some(source),
                    Err(_) => continue,
                }
            } else {
                None
            };
            let staging = if matches!(mode, ResolveMode::Setup(_))
                || installed.is_some()
                || market.source_type == MarketplaceType::Local
            {
                None
            } else {
                Some(crate::profiles::git_root(market, progress)?)
            };
            let root = if let ResolveMode::Setup(sources) = mode {
                sources.marketplace(market)?.directory.clone()
            } else if let Some(installed) = &installed {
                installed.inspected.clone()
            } else if let Some(stage) = &staging {
                canonical(stage.path())?
            } else {
                PathBuf::from(&declaration.source)
            };
            let index = fs::read_to_string(root.join(crate::profiles::MARKETPLACE_CATALOG))
                .ok()
                .and_then(|s| serde_yaml::from_str::<serde_yaml::Value>(&s).ok());
            if index
                .as_ref()
                .and_then(|v| v.get("id"))
                .and_then(|v| v.as_str())
                != Some(&entry.source)
            {
                continue;
            }
            return installed.map_or_else(|| source(config, &declaration, mode, progress), Ok);
        }
        return Err(err(
            11,
            format!(
                "Unknown or disabled AgentEnv Marketplace {:?}",
                entry.source
            ),
        ));
    }
    if entry.source_type == MarketplaceType::Local {
        let root = if let ResolveMode::Setup(sources) = mode {
            sources
                .snapshot(
                    &entry.source_type,
                    &entry.source,
                    entry.reference.as_deref(),
                )?
                .directory
                .clone()
        } else {
            crate::sources::local_directory(&config.root, &entry.source)?
        };
        if !root.is_dir() {
            return Err(err(
                11,
                format!("Local skill source {} must be a directory.", root.display()),
            ));
        }
        return Ok(Source {
            inspected: root.clone(),
            mapped: root.clone(),
            revision: format!("local:{}", root.display()),
            _staging: None,
        });
    }
    let parsed = git_source(&entry.source)?;
    let reference = entry
        .reference
        .as_deref()
        .or(parsed.reference.as_deref())
        .unwrap_or("HEAD");
    let remote = if entry.source_type == MarketplaceType::Github {
        format!(
            "https://github.com/{}",
            parsed.source.trim_end_matches(".git")
        )
    } else {
        parsed.source
    };
    if let Some(sparse) = entry.sparse.as_deref() {
        let key = crate::sources::SourceKey::skill(entry)?;
        let installed_commit = |selections: &[Selection]| {
            selections.iter()
                .filter_map(|selection| selection.skills.get(&entry.name))
                .find_map(|skill| skill.revision.strip_prefix(&remote)?.strip_prefix('#'))
                .filter(|commit| matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .map(str::to_owned)
                .ok_or_else(|| err(11, format!("No installed Git revision recorded for skill {:?}. Run 'agentenv apply'.", entry.name)))
        };
        if let ResolveMode::Installed(selections) = mode {
            let commit = installed_commit(selections)?;
            let directory = crate::sources::verified_snapshot(&config.root, &key, &commit)?;
            return Ok(Source {
                inspected: directory.clone(),
                mapped: directory,
                revision: format!("{remote}#{commit}"),
                _staging: None,
            });
        }
        if let ResolveMode::Setup(sources) = mode {
            let snapshot = sources.snapshot_for(&key)?;
            let commit = snapshot.commit.as_deref().expect("Git source snapshot");
            return Ok(Source {
                inspected: snapshot.directory.clone(),
                mapped: snapshot.directory.clone(),
                revision: format!("{remote}#{commit}"),
                _staging: None,
            });
        }
        let subject = format!("skill {}", entry.name);
        progress(crate::progress::Update::task(
            &subject,
            &crate::sources::source_action(true, &subject),
        ))?;
        let staging =
            tempfile::tempdir().map_err(|e| err(11, format!("Cannot stage skill source: {e}")))?;
        let (commit, limited) =
            crate::sources::fetch_checkout(staging.path(), &remote, reference, Some(sparse))?;
        if limited {
            progress(crate::progress::Update::Warning(
                crate::sources::SPARSE_FILTER_WARNING,
            ))?;
        }
        let mapped = crate::sources::snapshot_location(&config.root, &key, &commit)?;
        if mapped.exists() {
            crate::sources::verified_snapshot(&config.root, &key, &commit)?;
        }
        return Ok(Source {
            inspected: staging.path().to_path_buf(),
            mapped,
            revision: format!("{remote}#{commit}"),
            _staging: Some(staging),
        });
    }
    if let ResolveMode::Installed(selections) = mode {
        let commit = selections
            .iter()
            .filter_map(|selection| selection.skills.get(&entry.name))
            .find_map(|skill| skill.revision.strip_prefix(&remote)?.strip_prefix('#'))
            .filter(|commit| {
                matches!(commit.len(), 40 | 64)
                    && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .ok_or_else(|| {
                err(
                    11,
                    format!(
                        "No installed Git revision recorded for skill {:?}. Run 'agentenv apply'.",
                        entry.name
                    ),
                )
            })?;
        let mapped = git_cache(&remote, commit)?;
        let inspected = canonical(&mapped).map_err(|error| {
            err(
                11,
                format!(
                    "Cannot read installed Git cache for skill {:?}: {} Run 'agentenv apply'.",
                    entry.name, error.message
                ),
            )
        })?;
        verify_git_cache(&inspected, commit)?;
        return Ok(Source {
            inspected,
            mapped,
            revision: format!("{remote}#{commit}"),
            _staging: None,
        });
    }
    if let ResolveMode::Setup(sources) = mode {
        let snapshot = sources.snapshot(
            &entry.source_type,
            &entry.source,
            entry.reference.as_deref(),
        )?;
        let commit = snapshot.commit.as_deref().expect("Git source snapshot");
        let mapped = git_cache(&remote, commit)?;
        if mapped.exists() {
            verify_git_cache(&mapped, commit)?;
        }
        return Ok(Source {
            inspected: snapshot.directory.clone(),
            mapped,
            revision: format!("{remote}#{commit}"),
            _staging: None,
        });
    }
    let subject = format!("skill {}", entry.name);
    progress(crate::progress::Update::task(
        &subject,
        &crate::sources::source_action(true, &subject),
    ))?;
    let staging = tempfile::tempdir()
        .map_err(|e| err(11, format!("Cannot stage Marketplace source: {e}")))?;
    let root = canonical(staging.path())?;
    git(&root, &["init", "--quiet"])?;
    git(
        &root,
        &[
            "fetch",
            "--quiet",
            "--depth",
            "1",
            "--no-tags",
            "--",
            &remote,
            reference,
        ],
    )?;
    let commit = git(&root, &["rev-parse", "FETCH_HEAD^{commit}"])?;
    git(&root, &["checkout", "--quiet", "--detach", &commit])?;
    let mapped = git_cache(&remote, &commit)?;
    if mapped.exists() {
        verify_git_cache(&mapped, &commit)?;
    }
    Ok(Source {
        inspected: root,
        mapped,
        revision: format!("{remote}#{commit}"),
        _staging: Some(staging),
    })
}

fn activate(source: &Source) -> Result<()> {
    if source.inspected == source.mapped || source.mapped.is_dir() {
        return Ok(());
    }
    let parent = source.mapped.parent().expect("cache parent");
    fs::create_dir_all(parent).map_err(|e| {
        err(
            14,
            format!("Cannot create skill cache {}: {e}", parent.display()),
        )
    })?;
    let destination = tempfile::tempdir_in(parent).map_err(|e| {
        err(
            14,
            format!("Cannot stage skill cache {}: {e}", parent.display()),
        )
    })?;
    let location = source
        .inspected
        .to_str()
        .ok_or_else(|| err(14, "Temporary skill cache path is not UTF-8"))?;
    git(
        destination.path(),
        &[
            "clone",
            "--quiet",
            "--local",
            "--no-hardlinks",
            "--no-checkout",
            "--",
            location,
            ".",
        ],
    )?;
    let commit = git(&source.inspected, &["rev-parse", "HEAD"])?;
    git(
        destination.path(),
        &["checkout", "--quiet", "--detach", &commit],
    )?;
    match fs::rename(destination.path(), &source.mapped) {
        Ok(()) => Ok(()),
        Err(_) if source.mapped.is_dir() => Ok(()),
        Err(e) => Err(err(
            14,
            format!(
                "Cannot activate skill cache {}: {e}",
                source.mapped.display()
            ),
        )),
    }
}

fn frontmatter(bytes: &[u8]) -> Option<Frontmatter> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    if lines.next()? != "---" {
        return None;
    }
    let mut yaml = String::new();
    for line in lines {
        if line == "---" {
            return serde_yaml::from_str(&yaml).ok();
        }
        yaml.push_str(line);
        yaml.push('\n');
    }
    None
}

fn entries(path: &Path) -> Result<Vec<fs::DirEntry>> {
    let error = |e| {
        err(
            11,
            format!("Cannot read skill source {}: {e}", path.display()),
        )
    };
    let mut entries = fs::read_dir(path)
        .map_err(error)?
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(error)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

fn find_candidates(
    directory: &Path,
    name: &str,
    candidates: &mut Vec<(PathBuf, Frontmatter)>,
) -> Result<()> {
    for entry in entries(directory)? {
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|e| err(11, format!("Cannot inspect {}: {e}", path.display())))?;
        if kind.is_dir() && entry.file_name() != ".git" {
            find_candidates(&path, name, candidates)?;
        } else if kind.is_file() && entry.file_name() == "SKILL.md" {
            let bytes = fs::read(&path)
                .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?;
            if let Some(metadata) = frontmatter(&bytes).filter(|metadata| metadata.name == name) {
                candidates.push((path, metadata));
            }
        }
    }
    Ok(())
}

fn read_files(root: &Path, directory: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) -> Result<()> {
    for entry in entries(directory)? {
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| err(11, format!("Cannot inspect {}: {e}", path.display())))?;
        if kind.is_dir() {
            read_files(root, &path, files)?;
        } else if kind.is_file() {
            let bytes = fs::read(&path)
                .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?;
            files.insert(
                path.strip_prefix(root).expect("skill asset").to_path_buf(),
                bytes,
            );
        } else {
            return Err(err(
                11,
                format!(
                    "Unsupported skill asset {}. Use regular files and directories.",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}

fn display_source(entry: &SkillDeclaration) -> String {
    fn directory_name(path: &str) -> String {
        Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("directory")
            .into()
    }
    match entry.source_type {
        MarketplaceType::Local if Path::new(&entry.source).is_absolute() => {
            directory_name(&entry.source)
        }
        MarketplaceType::Local | MarketplaceType::Github | MarketplaceType::Marketplace => {
            entry.source.clone()
        }
        MarketplaceType::Remote => crate::git_url::redact(&entry.source),
    }
}

fn read_skill(
    source: &Source,
    name: &str,
    scope: &str,
    declaration: &SkillDeclaration,
) -> Result<(Skill, BTreeMap<PathBuf, Vec<u8>>)> {
    let mut candidates = Vec::new();
    if let Some(sparse) = &declaration.sparse {
        let directory = crate::sources::sparse_directory(&source.inspected, sparse)?;
        let path = directory.join("SKILL.md");
        if !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
            return Err(err(
                11,
                format!(
                    "Sparse skill {} must contain a regular SKILL.md.",
                    directory.display()
                ),
            ));
        }
        let bytes = fs::read(&path)
            .map_err(|error| err(11, format!("Cannot read {}: {error}", path.display())))?;
        let metadata = frontmatter(&bytes)
            .filter(|metadata| metadata.name == name)
            .ok_or_else(|| {
                err(
                    11,
                    format!(
                        "Sparse skill {} must have frontmatter name {name:?}.",
                        path.display()
                    ),
                )
            })?;
        candidates.push((path, metadata));
    } else {
        find_candidates(&source.inspected, name, &mut candidates)?;
    }
    if candidates.len() > 1 {
        let paths = candidates
            .iter()
            .map(|(path, _)| {
                path.strip_prefix(&source.inspected)
                    .expect("inside source")
                    .display()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(", ");
        return Err(err(
            11,
            format!(
                "Skill {name:?} is ambiguous in {}. Matching SKILL.md files: {paths}.",
                source.revision
            ),
        ));
    }
    let (path, metadata) = candidates.pop().ok_or_else(|| {
        err(
            11,
            format!(
                "No SKILL.md with frontmatter name {name:?} in {}.",
                source.revision,
            ),
        )
    })?;
    if metadata.description.trim().is_empty() {
        return Err(err(
            11,
            format!(
                "Skill {name:?} needs a nonempty description in {}.",
                source.revision
            ),
        ));
    }
    let directory = path.parent().expect("skill directory");
    let relative = directory
        .strip_prefix(&source.inspected)
        .expect("under source");
    let mut files = BTreeMap::new();
    read_files(directory, directory, &mut files)?;
    let mut digest = Sha256::new();
    for (path, bytes) in &files {
        let encoded = path.to_str().ok_or_else(|| {
            err(
                11,
                format!("Skill asset path {} is not UTF-8.", path.display()),
            )
        })?;
        if path.components().any(|component| {
            component
                .as_os_str()
                .to_string_lossy()
                .chars()
                .any(|ch| ch.is_control() || ch == '\\')
        }) {
            return Err(err(
                11,
                format!("Skill asset has unsafe path {}.", path.display()),
            ));
        }
        digest.update((encoded.len() as u64).to_le_bytes());
        digest.update(encoded);
        digest.update(Sha256::digest(bytes));
    }
    Ok((
        Skill {
            name: name.into(),
            description: metadata.description,
            source: source.mapped.join(relative),
            identity: format!("{}/{}", source.revision, relative.display()),
            digest: format!("{:x}", digest.finalize()),
            revision: source.revision.clone(),
            scope: scope.into(),
            source_kind: match declaration.source_type {
                MarketplaceType::Github => "GitHub",
                MarketplaceType::Remote => "Remote Git",
                MarketplaceType::Local => "Local",
                MarketplaceType::Marketplace => "Marketplace",
            }
            .into(),
            source_reference: display_source(declaration),
        },
        files,
    ))
}

struct Resolver<'a> {
    config: &'a Config,
    mode: ResolveMode<'a>,
    diagnostics: ConfigSource<'a>,
    sources: BTreeMap<(MarketplaceType, String, Option<String>), Source>,
    selected: BTreeMap<String, Skill>,
    files: BTreeMap<String, BTreeMap<PathBuf, Vec<u8>>>,
}

impl Resolver<'_> {
    fn declarations(
        &mut self,
        skills: &[SkillDeclaration],
        prefix: &str,
        scope: &str,
        progress: &mut dyn FnMut(crate::progress::Update<'_>) -> Result<()>,
    ) -> Result<BTreeMap<String, Skill>> {
        let mut selected = BTreeMap::new();
        for (index, entry) in skills.iter().enumerate() {
            let field = format!("{prefix}.skills[{index}].name");
            let error = |message| {
                self.diagnostics.issue(
                    &field,
                    &entry.name,
                    "one available and unambiguous skill",
                    message,
                    "Correct the skill name or source, then rerun agentenv apply.",
                )
            };
            let key = (
                entry.source_type.clone(),
                format!(
                    "{}#{}",
                    entry.source,
                    entry.reference.as_deref().unwrap_or("")
                ),
                entry.sparse.clone(),
            );
            if !self.sources.contains_key(&key) {
                let source = source(self.config, entry, self.mode, progress).map_err(|cause| {
                    error(format!(
                        "Cannot open skill source {:?}: {}",
                        entry.source, cause.message
                    ))
                })?;
                self.sources.insert(key.clone(), source);
            }
            let (skill, files) = read_skill(&self.sources[&key], &entry.name, scope, entry)
                .map_err(|cause| error(cause.message))?;
            if let Some(previous) = self.selected.get(&entry.name) {
                if previous.identity != skill.identity || previous.digest != skill.digest {
                    return Err(error(format!(
                        "Skill name conflict for {:?} between {} and {}.",
                        skill.name, previous.identity, skill.identity
                    )));
                }
            }
            self.files.insert(skill.identity.clone(), files);
            self.selected.insert(skill.name.clone(), skill.clone());
            selected.insert(skill.name.clone(), skill);
        }
        Ok(selected)
    }
}

pub(super) fn resolve(
    config: &Config,
    roots: &[PathBuf],
    mode: ResolveMode<'_>,
    progress: &mut dyn FnMut(crate::progress::Update<'_>) -> Result<()>,
) -> Result<Resolved> {
    let manifest = crate::config::project_manifest(&config.root);
    let text = fs::read_to_string(&manifest)
        .map_err(|e| err(11, format!("Cannot read {}: {e}", manifest.display())))?;
    let mut resolver = Resolver {
        config,
        mode,
        diagnostics: ConfigSource::new(&manifest, &text),
        sources: BTreeMap::new(),
        selected: BTreeMap::new(),
        files: BTreeMap::new(),
    };
    let project = &config.manifest.project;
    let mut scoped = vec![resolver.declarations(&project.skills, "project", ".", progress)?];
    for (index, path) in project.paths.iter().enumerate() {
        scoped.push(resolver.declarations(
            &path.skills,
            &format!("project.paths[{index}]"),
            &path.path,
            progress,
        )?);
    }
    if matches!(mode, ResolveMode::Setup(_)) {
        for source in resolver.sources.values() {
            activate(source)?;
        }
    }
    let selections = scoped
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let mut ancestors: Vec<_> = (0..roots.len())
                .filter(|&ancestor| roots[index].starts_with(&roots[ancestor]))
                .collect();
            ancestors.sort_by_key(|&ancestor| roots[ancestor].components().count());
            let mut skills = BTreeMap::new();
            for ancestor in ancestors {
                for (name, skill) in &scoped[ancestor] {
                    skills.entry(name.clone()).or_insert_with(|| skill.clone());
                }
            }
            Selection {
                path: if index == 0 {
                    ".".into()
                } else {
                    project.paths[index - 1].path.clone()
                },
                skills,
            }
        })
        .collect();
    Ok(Resolved {
        selections,
        files: resolver.files,
    })
}
