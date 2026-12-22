use crate::config::{
    canonical, inside, load, repository_source, Config, ProjectLayout, SpecificationLocation,
};
use crate::{err, home, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const WORKSPACE_SCHEMA_VERSION: &str = "2.0.0";

fn upgrade_schema(workspace: &mut Workspace) -> bool {
    match workspace.schema_version.as_str() {
        "1.0.0" | WORKSPACE_SCHEMA_VERSION => {
            workspace.schema_version = WORKSPACE_SCHEMA_VERSION.into();
            true
        }
        _ => false,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub source: PathBuf,
    pub target: PathBuf,
    pub directory: bool,
    pub relative: PathBuf,
    #[serde(default)]
    pub relative_symlink: bool,
}

impl Link {
    pub(super) fn new(
        source: PathBuf,
        target: PathBuf,
        root: &Path,
        directory: bool,
        relative_symlink: bool,
    ) -> Self {
        Self {
            relative: target
                .strip_prefix(root)
                .expect("inside checkout")
                .to_path_buf(),
            source,
            target,
            directory,
            relative_symlink,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Generated {
    pub path: PathBuf,
    pub content: String,
    pub block: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CopyRecord {
    pub path: PathBuf,
    pub digest: String,
}

impl CopyRecord {
    pub(super) fn new(path: PathBuf, contents: &[u8]) -> Self {
        Self {
            path,
            digest: format!("{:x}", Sha256::digest(contents)),
        }
    }

    pub(super) fn matches(&self, contents: &[u8]) -> bool {
        self.digest == format!("{:x}", Sha256::digest(contents))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub schema_version: String,
    pub id: String,
    pub config_root: PathBuf,
    pub project_id: String,
    pub manifest_digest: String,
    pub repository_source: String,
    #[serde(default)]
    pub project_layout: ProjectLayout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specification_location: Option<SpecificationLocation>,
    pub target_root: Option<PathBuf>,
    pub project_roots: Vec<PathBuf>,
    pub links: Vec<Link>,
    #[serde(default)]
    pub generated: Vec<Generated>,
    #[serde(default)]
    pub copies: Vec<CopyRecord>,
    #[serde(default)]
    pub(crate) hook_settings: crate::hook_settings::Ownership,
    #[serde(default)]
    pub selections: Vec<super::skills::Selection>,
    #[serde(default)]
    pub exclusions: BTreeSet<String>,
    #[serde(default)]
    pub git_hooks_path: Option<PathBuf>,
    #[serde(default)]
    pub active_profiles: Vec<crate::profiles::ActiveProfile>,
    #[serde(default)]
    pub profile_selection_digest: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathStatus {
    pub private_exists: bool,
    pub checkout_exists: Option<bool>,
}

fn directory_exists(path: &Path) -> Result<bool> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(err(
            10,
            format!("Cannot inspect workspace path {}: {error}", path.display()),
        )),
    }
}

pub fn path_status(workspace: &Workspace) -> Result<PathStatus> {
    Ok(PathStatus {
        private_exists: directory_exists(&workspace.config_root)?,
        checkout_exists: workspace
            .target_root
            .as_ref()
            .map(|path| directory_exists(path))
            .transpose()?,
    })
}

pub fn cleanup(dry_run: bool) -> Result<Vec<Workspace>> {
    cleanup_with_progress(dry_run, &mut |_| Ok(()))
}

pub fn cleanup_with_progress(
    dry_run: bool,
    progress: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<Vec<Workspace>> {
    cleanup_reporting(dry_run, &mut |update| match update {
        crate::progress::Update::Phase(label) => progress(label),
        _ => Ok(()),
    })
}

pub const CLEANUP_PHASES: [&str; 3] = [
    "Read workspace registry",
    "Check workspace directories",
    "Reconcile stale registrations",
];

pub fn cleanup_reporting(
    dry_run: bool,
    progress: &mut dyn FnMut(crate::progress::Update<'_>) -> Result<()>,
) -> Result<Vec<Workspace>> {
    use crate::progress::Update;
    let [registry, directories, reconcile] = CLEANUP_PHASES;
    progress(Update::Phase(registry))?;
    let candidates = list()?;
    progress(Update::Detail(&format!(
        "Registered workspaces to check: {}",
        candidates.len()
    )))?;
    for candidate in &candidates {
        progress(Update::Detail(&format!(
            "{} · config: {} · checkout: {}",
            candidate.project_id,
            candidate.config_root.display(),
            candidate.target_root.as_ref().map_or_else(
                || "not set up".to_owned(),
                |path| path.display().to_string(),
            ),
        )))?;
    }

    progress(Update::substeps(1, 1))?;
    progress(Update::Phase(directories))?;
    let mut stale = Vec::new();
    let directory_steps = candidates.len().max(1);
    let no_candidates = candidates.is_empty();
    for (index, candidate) in candidates.into_iter().enumerate() {
        progress(Update::task(
            &candidate.project_id,
            "Check the registered config and checkout directories",
        ))?;
        let status = path_status(&candidate)?;
        let is_stale = match (status.private_exists, status.checkout_exists) {
            (true, Some(true)) => {
                progress(Update::Done(&format!(
                    "{} · Config and checkout directories exist",
                    candidate.project_id
                )))?;
                false
            }
            (true, None) => {
                progress(Update::Detail(&format!(
                    "{} · Config directory exists; checkout is not registered",
                    candidate.project_id
                )))?;
                false
            }
            (false, Some(false)) => {
                progress(Update::Warning(&format!(
                    "{} · Stale registration: config and checkout directories are missing",
                    candidate.project_id
                )))?;
                true
            }
            (false, _) => {
                progress(Update::Warning(&format!(
                    "{} · Stale registration: config directory is missing",
                    candidate.project_id
                )))?;
                true
            }
            (true, Some(false)) => {
                progress(Update::Warning(&format!(
                    "{} · Stale registration: checkout directory is missing",
                    candidate.project_id
                )))?;
                true
            }
        };
        if is_stale {
            stale.push(candidate);
        }
        progress(Update::substeps(index + 1, directory_steps))?;
    }
    if no_candidates {
        progress(Update::substeps(1, 1))?;
    }
    progress(Update::Detail(&format!(
        "Stale registrations found: {}",
        stale.len()
    )))?;

    progress(Update::Phase(reconcile))?;
    let reconcile_steps = stale.len().max(1);
    if dry_run {
        for (index, candidate) in stale.iter().enumerate() {
            progress(Update::Detail(&format!(
                "Would remove stale workspace registration '{}'",
                candidate.project_id
            )))?;
            progress(Update::substeps(index + 1, reconcile_steps))?;
        }
        if stale.is_empty() {
            progress(Update::substeps(1, 1))?;
        }
        return Ok(stale);
    }

    let mut removed = Vec::new();
    let no_stale = stale.is_empty();
    for (index, candidate) in stale.into_iter().enumerate() {
        progress(Update::task(
            &candidate.project_id,
            "Recheck the registration before removal",
        ))?;
        let _guard = lock(&candidate)?;
        let path = state_path(&candidate)?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                progress(Update::Detail(&format!(
                    "{} · Registration was already removed",
                    candidate.project_id
                )))?;
                progress(Update::substeps(index + 1, reconcile_steps))?;
                continue;
            }
            Err(error) => {
                return Err(err(
                    10,
                    format!(
                        "Cannot read workspace registration {}: {error}",
                        path.display()
                    ),
                ))
            }
        };
        let current: Workspace = serde_json::from_slice(&bytes)
            .map_err(|error| err(10, format!("Invalid workspace registration: {error}")))?;
        if current.id != candidate.id || current.config_root != candidate.config_root {
            return Err(err(
                10,
                "Workspace registration changed during cleanup. Retry.",
            ));
        }
        let status = path_status(&current)?;
        if status.private_exists && status.checkout_exists != Some(false) {
            progress(Update::Detail(&format!(
                "{} · Directories are available again; kept the registration",
                current.project_id
            )))?;
            progress(Update::substeps(index + 1, reconcile_steps))?;
            continue;
        }
        fs::remove_file(&path).map_err(|error| {
            err(
                10,
                format!(
                    "Cannot remove workspace registration {}: {error}",
                    path.display()
                ),
            )
        })?;
        progress(Update::Done(&format!(
            "Removed stale workspace registration '{}'",
            current.project_id
        )))?;
        removed.push(current);
        progress(Update::substeps(index + 1, reconcile_steps))?;
    }
    if no_stale {
        progress(Update::substeps(1, 1))?;
    }
    Ok(removed)
}

pub fn id(root: &Path) -> Result<String> {
    let text = root
        .to_str()
        .ok_or_else(|| err(10, "Config path is not UTF-8"))?;
    Ok(format!("{:x}", Sha256::digest(text.as_bytes())))
}

pub fn state_dir(workspace: &Workspace) -> Result<PathBuf> {
    Ok(home()?.join(".agentenv/workspaces").join(&workspace.id))
}

fn migration_marker(workspace: &Workspace) -> Result<PathBuf> {
    Ok(state_dir(workspace)?.join("storage-migration-pending"))
}

/// A pending marker allows an interrupted migration to be retried after consent.
pub fn migration_pending(workspace: &Workspace) -> Result<bool> {
    let path = migration_marker(workspace)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(err(
            19,
            format!("Unsafe migration marker {}.", path.display()),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(err(
            19,
            format!("Cannot inspect {}: {error}", path.display()),
        )),
    }
}

pub fn begin_migration(workspace: &Workspace) -> Result<()> {
    let _guard = lock(workspace)?;
    if migration_pending(workspace)? {
        return Ok(());
    }
    let path = migration_marker(workspace)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| err(19, format!("Cannot create {}: {error}", path.display())))?;
    Ok(())
}

pub fn finish_migration(workspace: &Workspace) -> Result<()> {
    let _guard = lock(workspace)?;
    let path = migration_marker(workspace)?;
    fs::remove_file(&path)
        .map_err(|error| err(19, format!("Cannot remove {}: {error}", path.display())))
}

pub(super) fn recovery_dir(workspace: &Workspace) -> Result<PathBuf> {
    Ok(state_dir(workspace)?.join("specification-move"))
}

pub fn validate_binding(
    config: &Config,
    workspace: &Workspace,
    target: Option<&Path>,
) -> Result<()> {
    let recovery = recovery_dir(workspace)?;
    if recovery.exists() {
        return Err(err(
            19,
            format!(
                "Specification relocation requires recovery. Review the recovery record at {}.",
                recovery.display()
            ),
        ));
    }
    let Some(bound) = &workspace.target_root else {
        return Ok(());
    };
    if workspace.project_layout != config.manifest.layout {
        return Err(err(10, format!("Project layout mismatch: registered {:?}, manifest {:?}. Follow the manual repository migration procedure.", workspace.project_layout, config.manifest.layout)));
    }
    if workspace.specification_location.unwrap_or_default()
        != config.manifest.specification_location()
    {
        return Err(err(10, format!("Specification location mismatch: registered {:?}, manifest {:?}. Review the specification move and workspace registration.", workspace.specification_location.unwrap_or_default(), config.manifest.specification_location())));
    }
    if target.is_some_and(|target| target != bound) {
        return Err(err(10, format!("This private project is already bound to another checkout: {}. Use that checkout, or review the machine-local registration before rebinding.", bound.display())));
    }
    Ok(())
}

pub(super) fn state_path(workspace: &Workspace) -> Result<PathBuf> {
    Ok(state_dir(workspace)?.join("workspace.json"))
}

pub(super) fn encode(workspace: &Workspace) -> Result<Vec<u8>> {
    let mut contents = serde_json::to_vec_pretty(workspace)
        .map_err(|e| err(1, format!("Cannot serialize workspace: {e}")))?;
    contents.push(b'\n');
    Ok(contents)
}

pub(super) fn save(workspace: &Workspace) -> Result<()> {
    let path = state_path(workspace)?;
    let contents = encode(workspace)?;
    if fs::read(&path).is_ok_and(|previous| previous == contents) {
        return Ok(());
    }
    fs::create_dir_all(path.parent().expect("state parent"))
        .map_err(|e| err(1, format!("Cannot create state directory: {e}")))?;
    let mut temporary = tempfile::NamedTempFile::new_in(path.parent().expect("state parent"))
        .map_err(|e| err(1, format!("Cannot stage workspace state: {e}")))?;
    temporary
        .write_all(&contents)
        .map_err(|e| err(1, format!("Cannot write workspace: {e}")))?;
    temporary
        .persist(path)
        .map_err(|e| err(1, format!("Cannot activate workspace: {}", e.error)))?;
    Ok(())
}

pub(super) struct Lock(File);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}
pub(super) fn lock(workspace: &Workspace) -> Result<Lock> {
    let dir = state_dir(workspace)?;
    fs::create_dir_all(&dir).map_err(|e| err(19, format!("Cannot create state directory: {e}")))?;
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(dir.join("mutation.lock"))
        .map_err(|e| err(19, format!("Cannot open lock: {e}")))?;
    file.try_lock_exclusive()
        .map_err(|e| err(19, format!("Workspace is locked: {e}")))?;
    Ok(Lock(file))
}

pub fn preview(root: &Path) -> Result<Workspace> {
    let config = load(root)?;
    if let Some(existing) = get(&config.root)? {
        return Ok(existing);
    }
    let workspace = Workspace {
        schema_version: WORKSPACE_SCHEMA_VERSION.into(),
        id: id(&config.root)?,
        config_root: config.root.clone(),
        project_id: config.manifest.id.clone(),
        manifest_digest: config.digest.clone(),
        repository_source: repository_source(&config)?,
        project_layout: config.manifest.layout,
        specification_location: (config.manifest.layout == ProjectLayout::Dual)
            .then(|| config.manifest.specification_location()),
        target_root: None,
        project_roots: Vec::new(),
        links: Vec::new(),
        generated: Vec::new(),
        copies: Vec::new(),
        hook_settings: Default::default(),
        selections: Vec::new(),
        exclusions: BTreeSet::new(),
        git_hooks_path: None,
        active_profiles: Vec::new(),
        profile_selection_digest: String::new(),
    };
    Ok(workspace)
}

pub fn init(root: &Path) -> Result<Workspace> {
    let workspace = preview(root)?;
    if get(&workspace.config_root)?.is_some() {
        return Ok(workspace);
    }
    let _guard = lock(&workspace)?;
    save(&workspace)?;
    Ok(workspace)
}

pub fn get(root: &Path) -> Result<Option<Workspace>> {
    let root = canonical(root)?;
    let path = home()?
        .join(".agentenv/workspaces")
        .join(id(&root)?)
        .join("workspace.json");
    if !path.exists() {
        return Ok(None);
    }
    let mut workspace: Workspace = serde_json::from_slice(
        &fs::read(path).map_err(|e| err(10, format!("Cannot read workspace: {e}")))?,
    )
    .map_err(|e| err(10, format!("Invalid workspace state: {e}")))?;
    if !upgrade_schema(&mut workspace) || workspace.config_root != root {
        return Err(err(10, "Workspace state identity does not match"));
    }
    Ok(Some(workspace))
}

pub fn list() -> Result<Vec<Workspace>> {
    let root = home()?.join(".agentenv/workspaces");
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut values = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| err(10, format!("Cannot list workspaces: {e}")))? {
        let path = entry
            .map_err(|e| err(10, e.to_string()))?
            .path()
            .join("workspace.json");
        if let Ok(bytes) = fs::read(path) {
            if let Ok(mut workspace) = serde_json::from_slice::<Workspace>(&bytes) {
                if upgrade_schema(&mut workspace) && workspace.id == id(&workspace.config_root)? {
                    values.push(workspace);
                }
            }
        }
    }
    values.sort_by(|a, b| a.config_root.cmp(&b.config_root));
    Ok(values)
}

pub fn discover(cwd: &Path) -> Result<Workspace> {
    let cwd = canonical(cwd)?;
    let matches: Vec<_> = list()?
        .into_iter()
        .filter(|w| {
            inside(&cwd, &w.config_root)
                || w.target_root
                    .as_ref()
                    .is_some_and(|root| inside(&cwd, root))
        })
        .collect();
    match matches.len() {
        0 => Err(err(10, "No workspace associated with this directory")),
        1 => Ok(matches.into_iter().next().expect("one workspace")),
        _ => Err(err(
            10,
            "Multiple workspaces match this directory. Enter a specific checkout or project configuration directory.",
        )),
    }
}
