use super::guidance::{self, read_optional};
use super::skills;
use super::state::{get, lock, save, validate_binding, CopyRecord, Link, Workspace};
use crate::config::{
    canonical, git_source, inside, load, repository_source, Config, ProjectLayout, SpecSystem,
};
use crate::{err, progress::Update, Result};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git_config(target: &Path, args: &[&str]) -> Result<Option<String>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(target)
        .arg("config")
        .args(args)
        .output()
        .map_err(|e| err(14, format!("Cannot inspect Git hook configuration: {e}")))?;
    match output.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )),
        Some(1) => Ok(None),
        _ => Err(err(
            14,
            format!(
                "Git config failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        )),
    }
}

fn git_hooks_preflight(
    target: &Path,
    previous: Option<&Path>,
    desired: Option<&Path>,
) -> Result<()> {
    if previous.is_none() && desired.is_none() {
        return Ok(());
    }
    let current = git_config(target, &["--get", "core.hooksPath"])?;
    if current
        .as_deref()
        .is_some_and(|path| Some(Path::new(path)) != previous)
    {
        return Err(err(14, format!("Checkout {} already has an unmanaged core.hooksPath. Preserve or remove that Git configuration before enabling AgentEnv hooks.", target.display())));
    }
    if desired.is_some() && previous.is_none() {
        let output = Command::new("git")
            .arg("-C")
            .arg(target)
            .args(["rev-parse", "--git-path", "hooks"])
            .output()
            .map_err(|e| err(14, e.to_string()))?;
        if output.status.success() {
            let value = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
            let directory = if value.is_absolute() {
                value
            } else {
                target.join(value)
            };
            if directory.is_dir()
                && fs::read_dir(&directory)
                    .map_err(|e| err(14, e.to_string()))?
                    .filter_map(std::result::Result::ok)
                    .any(|entry| {
                        entry
                            .file_type()
                            .is_ok_and(|kind| kind.is_file() || kind.is_symlink())
                            && !entry.file_name().to_string_lossy().ends_with(".sample")
                    })
            {
                return Err(err(14, format!("Checkout {} has existing Git hook scripts. Move or merge them before AgentEnv enables its hook path.", target.display())));
            }
        }
    }
    Ok(())
}

fn git_hooks_apply(target: &Path, previous: Option<&Path>, desired: Option<&Path>) -> Result<()> {
    if previous.is_none() && desired.is_none() {
        return Ok(());
    }
    if git_config(target, &["--get", "core.hooksPath"])?.as_deref()
        == desired.and_then(Path::to_str)
    {
        return Ok(());
    }
    let output = Command::new("git")
        .arg("-C")
        .arg(target)
        .args(["config", "--local", "extensions.worktreeConfig", "true"])
        .output()
        .map_err(|e| err(14, e.to_string()))?;
    if !output.status.success() {
        return Err(err(
            14,
            format!(
                "Cannot enable worktree Git config: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    let mut command = Command::new("git");
    command.arg("-C").arg(target).args(["config", "--worktree"]);
    if let Some(path) = desired {
        command.arg("core.hooksPath").arg(path);
    } else {
        command.args(["--unset", "core.hooksPath"]);
    }
    let output = command.output().map_err(|e| err(14, e.to_string()))?;
    if !output.status.success() && !(desired.is_none() && output.status.code() == Some(5)) {
        return Err(err(
            14,
            format!(
                "Cannot set worktree Git hooks: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    Ok(())
}

/// Resolve an implied or explicitly chosen target without preparing a checkout.
pub fn resolve_target(
    config: &Config,
    workspace: Option<&Workspace>,
    requested: Option<&Path>,
) -> Result<Option<PathBuf>> {
    let bound = workspace.and_then(|workspace| workspace.target_root.as_deref());
    let target = if config.manifest.layout == ProjectLayout::Single {
        if let Some(requested) = requested {
            if canonical(requested).ok().as_ref() != Some(&config.root) {
                return Err(err(
                    11,
                    format!(
                        "Single Repository target is the config directory {}.",
                        config.root.display()
                    ),
                ));
            }
        }
        Some(config.root.clone())
    } else {
        crate::config::local_repository(config)?.or_else(|| {
            requested
                .or(bound)
                .map(|path| canonical(path).unwrap_or_else(|_| path.to_path_buf()))
        })
    };
    if let Some(workspace) = workspace {
        validate_binding(config, workspace, target.as_deref())?;
    }
    if config.manifest.layout == ProjectLayout::Dual && target.as_ref() == Some(&config.root) {
        return Err(err(
            11,
            "Dual Repository requires a target separate from the config directory.",
        ));
    }
    if let Some(repository) = &config.manifest.project.repository {
        if repository.source_type != crate::config::MarketplaceType::Local
            && git_directory(&config.root, "--git-common-dir")?.is_some()
        {
            if let Some(origin) = git_config(&config.root, &["--get", "remote.origin.url"])? {
                if same_origin(&origin, &repository.source) {
                    return Err(err(11, "Dual Repository requires separate Git repositories. The configuration checkout has the declared code origin."));
                }
            }
        }
    }
    Ok(target)
}

fn git_directory(path: &Path, arg: &str) -> Result<Option<PathBuf>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--path-format=absolute", arg])
        .output()
        .map_err(|e| err(11, format!("Cannot run Git: {e}")))?;
    if !output.status.success() {
        return Ok(None);
    }
    canonical(Path::new(String::from_utf8_lossy(&output.stdout).trim())).map(Some)
}

pub fn validate_checkout(config: &Config, target: &Path) -> Result<()> {
    validate_target(config, target).map(|_| ())
}

fn git_worktree(path: &Path) -> Result<Option<PathBuf>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--show-toplevel"])
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| err(11, format!("Cannot run Git: {error}")))?;
    if output.status.success() {
        let value = String::from_utf8_lossy(&output.stdout);
        return canonical(Path::new(value.trim_end_matches(['\r', '\n']))).map(Some);
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    if detail.starts_with("fatal: not a git repository") && !exists(&path.join(".git"))? {
        return Ok(None);
    }
    Err(err(
        11,
        format!(
            "Cannot find the Git worktree for {}: {}",
            path.display(),
            detail.trim()
        ),
    ))
}

/// A local target may be a regular directory. Git-backed sources still require a worktree root.
pub(super) fn validate_target(config: &Config, target: &Path) -> Result<bool> {
    if !target.is_dir() {
        return Err(err(
            11,
            format!("Setup target {} must be a directory", target.display()),
        ));
    }
    let worktree = git_worktree(target)?;
    let local = crate::config::local_repository(config)?;
    let git = worktree.is_some();
    if worktree.as_deref().is_some_and(|root| root != target)
        || (!git && config.manifest.layout != ProjectLayout::Single && local.is_none())
    {
        return Err(err(
            11,
            format!(
                "{} must be the root of an existing Git worktree.",
                target.display()
            ),
        ));
    }
    repository_matches(target, config, git, local.as_deref())?;
    Ok(git)
}

fn repository_matches(
    target: &Path,
    config: &Config,
    git: bool,
    local: Option<&Path>,
) -> Result<()> {
    if config.manifest.layout == ProjectLayout::Single {
        return if target == config.root {
            Ok(())
        } else {
            Err(err(
                11,
                format!(
                    "Single Repository target must match config directory {}.",
                    config.root.display()
                ),
            ))
        };
    }
    if target == config.root {
        return Err(err(
            11,
            "Dual Repository requires a target separate from the config directory.",
        ));
    }
    if let Some(config_git) = if git {
        git_directory(&config.root, "--git-common-dir")?
    } else {
        None
    } {
        if git_directory(target, "--git-common-dir")?.as_ref() == Some(&config_git) {
            return Err(err(11, "Dual Repository requires separate Git repositories. Config and target share a Git common directory."));
        }
        if let (Some(config_origin), Some(target_origin)) = (
            git_config(&config.root, &["--get", "remote.origin.url"])?,
            git_config(target, &["--get", "remote.origin.url"])?,
        ) {
            if same_origin(&config_origin, &target_origin) {
                return Err(err(11, "Dual Repository requires separate Git repositories. Config and target have the same origin."));
            }
        }
    }
    if let Some(local) = local {
        if target != local {
            return Err(err(
                11,
                "Target does not match the configured local repository",
            ));
        }
        Ok(())
    } else {
        remote_matches(target, &repository_source(config)?)
    }
}

fn same_origin(a: &str, b: &str) -> bool {
    a == b
        || git_source(a)
            .ok()
            .zip(git_source(b).ok())
            .is_some_and(|(a, b)| a.repository == b.repository)
}

pub(super) fn ignored_specification_paths(config: &Config, target: &Path) -> Result<Vec<String>> {
    if !config.manifest.specification_in_checkout() {
        return Ok(Vec::new());
    }
    let mut ignored = Vec::new();
    for (_, relative) in crate::config::specification_trees(config) {
        let output = Command::new("git")
            .arg("--no-optional-locks")
            .arg("-C")
            .arg(target)
            .args(["check-ignore", "--no-index", "--", &format!("{relative}/")])
            .output()
            .map_err(|error| {
                err(
                    11,
                    format!("Cannot inspect specification exclusions: {error}"),
                )
            })?;
        match output.status.code() {
            Some(0) if !ignored.iter().any(|entry| entry == relative) => {
                ignored.push(relative.to_owned())
            }
            Some(0 | 1) => {}
            _ => {
                return Err(err(
                    11,
                    format!(
                        "Cannot inspect specification exclusion for {relative}: {}",
                        String::from_utf8_lossy(&output.stderr).trim()
                    ),
                ))
            }
        }
    }
    Ok(ignored)
}

pub(super) fn remote_matches(target: &Path, expected: &str) -> Result<()> {
    let output = Command::new("git")
        .arg("-C")
        .arg(target)
        .args(["remote", "get-url", "origin"])
        .output()
        .map_err(|e| {
            err(
                11,
                format!("Cannot run Git: {e}. Install Git and ensure it is on PATH."),
            )
        })?;
    if !output.status.success() {
        return Err(err(11, format!("Git checkout {} has no origin remote. Add one with 'git -C {} remote add origin {expected}' or choose the correct checkout.", target.display(), target.display())));
    }
    let actual = String::from_utf8(output.stdout)
        .map_err(|e| err(11, format!("Invalid Git remote output: {e}")))?;
    let expected = git_source(expected)?;
    let actual = git_source(actual.trim())?;
    if expected.repository != actual.repository {
        return Err(err(
            11,
            format!(
                "Git checkout {} has origin '{}', but project.yaml declares '{}'. Correct project.repository or select the matching checkout.",
                target.display(), crate::git_url::redact(&actual.source), crate::git_url::redact(&expected.source)
            ),
        ));
    }
    Ok(())
}

pub(super) fn project_roots(config: &Config, target: &Path) -> Result<Vec<PathBuf>> {
    let mut roots = vec![target.to_path_buf()];
    let mut seen = BTreeSet::from([target.to_path_buf()]);
    if !config.manifest.project.paths.is_empty() {
        for project in &config.manifest.project.paths {
            let relative = crate::config::safe_relative(&project.path, "project path")?;
            let root = canonical(&target.join(relative)).map_err(|e| err(11, format!("Project path '{}' is not available in checkout {}: {} Create the directory or remove the path from project.yaml.", project.path, target.display(), e.message)))?;
            if !inside(&root, target) || !root.is_dir() || !seen.insert(root.clone()) {
                return Err(err(
                    11,
                    format!("Project path '{}' is duplicated, not a directory, or escapes checkout {}. Correct project.paths[].path.", project.path, target.display()),
                ));
            }
            roots.push(root);
        }
    }
    Ok(roots)
}

pub(super) fn specification_links(config: &Config, roots: &[PathBuf], target: &Path) -> Vec<Link> {
    let mut result = Vec::new();
    if config.manifest.specification_in_checkout() {
        return result;
    }
    if config.manifest.project.specification.enabled
        && config.manifest.project.specification.system == SpecSystem::Openspec
    {
        for root in roots {
            result.push(Link::new(
                config
                    .root
                    .join(&config.manifest.project.specification.path),
                root.join(&config.manifest.project.specification.path),
                target,
                true,
                false,
            ));
        }
    }
    if let Some(documentation) = &config.manifest.project.documentation {
        for document in [
            &documentation.arc42,
            &documentation.adr,
            &documentation.project,
        ] {
            if !document.enabled {
                continue;
            }
            let source = config.root.join(&document.path);
            for root in roots {
                result.push(Link::new(
                    source.clone(),
                    root.join(&document.path),
                    target,
                    true,
                    false,
                ));
            }
        }
    }
    result
        .iter()
        .enumerate()
        .filter(|(index, link)| {
            !result.iter().enumerate().any(|(other, parent)| {
                link.target
                    .strip_prefix(&parent.target)
                    .is_ok_and(|suffix| {
                        parent.source.join(suffix) == link.source
                            && (parent.target != link.target || other < *index)
                    })
            })
        })
        .map(|(_, link)| link.clone())
        .collect()
}

pub(super) fn tracked(target: &Path, relative: &Path) -> Result<bool> {
    let name = relative
        .to_str()
        .ok_or_else(|| err(11, "Git path is not UTF-8"))?
        .replace('\\', "/");
    let output = Command::new("git")
        .arg("--literal-pathspecs")
        .arg("-C")
        .arg(target)
        .args(["ls-files", "--error-unmatch", "--"])
        .arg(name)
        .output()
        .map_err(|e| err(11, format!("Cannot run git: {e}")))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(err(
            14,
            format!(
                "Cannot check Git tracking for {}: {}",
                relative.display(),
                String::from_utf8_lossy(&output.stderr).trim(),
            ),
        )),
    }
}

pub(super) fn exclude_path(target: &Path) -> Result<PathBuf> {
    let output = Command::new("git")
        .arg("-C")
        .arg(target)
        .args(["rev-parse", "--git-path", "info/exclude"])
        .output()
        .map_err(|e| err(11, format!("Cannot run git: {e}")))?;
    if !output.status.success() {
        return Err(err(11, "Target is not a Git worktree"));
    }
    let value = String::from_utf8(output.stdout).map_err(|e| err(11, e.to_string()))?;
    let path = PathBuf::from(value.trim());
    Ok(if path.is_absolute() {
        path
    } else {
        target.join(path)
    })
}

pub(super) fn exclusion(relative: &Path) -> Result<String> {
    let path = relative
        .to_str()
        .ok_or_else(|| err(11, "Git exclusion path is not UTF-8"))?;
    let mut output = String::from("/");
    for c in path.replace('\\', "/").chars() {
        if matches!(c, '#' | '!' | '[' | ']' | '*' | '?' | '\\' | ' ') {
            output.push('\\');
        }
        output.push(c);
    }
    Ok(output)
}

pub(super) fn exclusion_for_copy(relative: &Path) -> Result<String> {
    let parts: Vec<_> = relative.components().collect();
    for (index, part) in parts.iter().enumerate() {
        if part.as_os_str() == ".agentenv" {
            if let Some(next) = parts
                .get(index + 1)
                .and_then(|part| part.as_os_str().to_str())
            {
                if matches!(next, "profile-assets" | "git-hooks") {
                    let mut directory = PathBuf::new();
                    for component in &parts[..=index + 1] {
                        directory.push(component.as_os_str());
                    }
                    return Ok(format!("{}/", exclusion(&directory)?));
                }
            }
        }
        if matches!(part.as_os_str().to_str(), Some(".agents" | ".claude"))
            && parts
                .get(index + 1)
                .and_then(|part| part.as_os_str().to_str())
                == Some("skills")
            && parts.len() > index + 3
        {
            let mut skill_directory = PathBuf::new();
            for component in &parts[..=index + 2] {
                skill_directory.push(component.as_os_str());
            }
            return Ok(format!("{}/", exclusion(&skill_directory)?));
        }
    }
    exclusion(relative)
}

pub(super) fn excluded(path: &Path, entry: &str) -> Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    let text = fs::read_to_string(path)
        .map_err(|e| err(17, format!("Cannot read Git exclusions: {e}")))?;
    Ok(text.lines().any(|line| line == entry))
}

pub(crate) fn exclude_agent_homes(config_root: &Path) -> Result<()> {
    let Some(root) = git_worktree(config_root)? else {
        return Ok(());
    };
    let relative = config_root.strip_prefix(&root).map_err(|_| {
        err(
            11,
            format!(
                "{} is outside Git worktree {}",
                config_root.display(),
                root.display()
            ),
        )
    })?;
    let desired = BTreeSet::from([
        format!("{}/", exclusion(&relative.join(".agentenv/.homedirs"))?),
        format!("{}/", exclusion(&relative.join(".agentenv/.states"))?),
    ]);
    let marker = config_root.join(".agentenv/.states/.git-exclusions.json");
    let previous: BTreeSet<String> = match fs::symlink_metadata(&marker) {
        Ok(metadata) if metadata.is_file() => serde_json::from_slice(
            &fs::read(&marker)
                .map_err(|error| err(11, format!("Cannot read {}: {error}", marker.display())))?,
        )
        .map_err(|error| {
            err(
                11,
                format!(
                    "Invalid exclusion ownership state {}: {error}",
                    marker.display()
                ),
            )
        })?,
        Ok(_) => {
            return Err(err(
                11,
                format!("Unsafe exclusion ownership state {}.", marker.display()),
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
        Err(error) => {
            return Err(err(
                11,
                format!("Cannot inspect {}: {error}", marker.display()),
            ))
        }
    };
    let exclude = exclude_path(&root)?;
    let (edit, owned) = updated_exclusions(&exclude, &desired, &previous, false, &mut Vec::new())?;
    if let Some(next) = edit
        .next
        .filter(|next| Some(next) != edit.previous.as_ref())
    {
        write_copy(
            &exclude,
            next.as_bytes(),
            edit.previous.as_deref().map(str::as_bytes),
        )?;
    }
    if owned != previous {
        crate::runtime::write_runtime_state(&marker, &owned)?;
    }
    Ok(())
}

pub fn agent_home_excluded(config_root: &Path) -> Result<bool> {
    let Some(root) = git_worktree(config_root)? else {
        return Ok(true);
    };
    let relative = config_root
        .strip_prefix(&root)
        .map_err(|_| err(11, "Configuration directory is outside its Git worktree"))?;
    let exclude = exclude_path(&root)?;
    for directory in [".agentenv/.homedirs", ".agentenv/.states"] {
        let required = format!("{}/", exclusion(&relative.join(directory))?);
        if !excluded(&exclude, &required)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn shared_exclusions(target: &Path) -> bool {
    let output = Command::new("git")
        .arg("-C")
        .arg(target)
        .args(["worktree", "list", "--porcelain"])
        .output();
    !output.is_ok_and(|output| {
        output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter(|line| line.starts_with("worktree "))
                .count()
                == 1
    })
}

pub(super) fn updated_exclusions(
    path: &Path,
    desired: &BTreeSet<String>,
    previous: &BTreeSet<String>,
    preserve_stale: bool,
    changes: &mut Vec<String>,
) -> Result<(FileEdit, BTreeSet<String>)> {
    let original = read_optional(path)?;
    let mut next = String::new();
    let mut seen = BTreeSet::new();
    // Only remove an exact line previously added by AgentEnv.
    for line in original
        .as_deref()
        .unwrap_or_default()
        .split_inclusive('\n')
    {
        let entry = line.trim_end_matches(['\r', '\n']);
        if !preserve_stale
            && previous.contains(entry)
            && !desired.contains(entry)
            && seen.insert(entry)
        {
            changes.push(format!("Remove stale Git exclusion {entry}"));
            continue;
        }
        next.push_str(line);
    }
    let mut owned = if preserve_stale {
        previous.difference(desired).cloned().collect()
    } else {
        BTreeSet::new()
    };
    let present: BTreeSet<_> = next.lines().map(str::to_owned).collect();
    for entry in desired {
        if !present.contains(entry) {
            if !next.is_empty() && !next.ends_with('\n') {
                next.push('\n');
            }
            next.push_str(entry);
            next.push('\n');
            changes.push(format!("exclude {entry}"));
            owned.insert(entry.clone());
        } else if previous.contains(entry) {
            owned.insert(entry.clone());
        }
    }
    let next = if next.is_empty() && original.is_none() {
        None
    } else {
        Some(next)
    };
    Ok((
        FileEdit {
            path: path.to_path_buf(),
            previous: original,
            next,
        },
        owned,
    ))
}

fn symlink_destination(link: &Link) -> PathBuf {
    if !link.relative_symlink {
        return link.source.clone();
    }
    let parent = link.target.parent().expect("link parent");
    let source: Vec<_> = link.source.components().collect();
    let destination: Vec<_> = parent.components().collect();
    let common = source
        .iter()
        .zip(&destination)
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return link.source.clone();
    }
    let mut relative = PathBuf::new();
    for _ in common..destination.len() {
        relative.push("..");
    }
    for component in &source[common..] {
        relative.push(component);
    }
    relative
}

pub(super) fn link_matches(link: &Link) -> bool {
    fs::read_link(&link.target).is_ok_and(|value| value == symlink_destination(link))
}

pub(super) fn link_valid(link: &Link) -> bool {
    link_matches(link) && link.target.exists()
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(err(14, format!("Cannot inspect {}: {e}", path.display()))),
    }
}

pub(crate) fn validate_parent(path: &Path, root: &Path) -> Result<()> {
    let relative = path.strip_prefix(root).map_err(|_| {
        err(
            14,
            format!("{} escapes {}.", path.display(), root.display()),
        )
    })?;
    let mut directory = root.to_path_buf();
    for component in relative.parent().expect("relative parent").components() {
        directory.push(component);
        match fs::symlink_metadata(&directory) {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            _ => return Err(err(14, format!("Destination parent {} is not a real directory. Review it before rerunning agentenv apply.", directory.display()))),
        }
    }
    Ok(())
}

pub(super) fn validate_checkout_path(
    path: &Path,
    relative: &Path,
    target: &Path,
    git: bool,
) -> Result<()> {
    validate_parent(path, target)?;
    if git && tracked(target, relative)? {
        return Err(err(
            14,
            format!(
                "Destination {} is tracked by Git. Relocate the project-owned file before running agentenv apply.",
                path.display()
            ),
        ));
    }
    Ok(())
}

fn validate_link(link: &Link, old: &[Link], target: &Path, git: bool) -> Result<()> {
    validate_checkout_path(&link.target, &link.relative, target, git)?;
    if exists(&link.target)?
        && !old
            .iter()
            .any(|prior| prior.target == link.target && link_matches(prior))
    {
        return Err(err(14, format!("Destination {} exists and is unowned or its symlink was changed. Review it and remove it manually before rerunning agentenv apply.", link.target.display())));
    }
    Ok(())
}

fn ensure_parent(path: &Path) -> Result<()> {
    fs::create_dir_all(path.parent().expect("destination parent"))
        .map_err(|e| err(14, format!("Cannot prepare {}: {e}", path.display())))
}

pub(super) fn create_link(link: &Link) -> Result<()> {
    ensure_parent(&link.target)?;
    let source = symlink_destination(link);
    #[cfg(unix)]
    let outcome = std::os::unix::fs::symlink(&source, &link.target);
    #[cfg(windows)]
    let outcome = if link.directory {
        std::os::windows::fs::symlink_dir(&source, &link.target)
    } else {
        std::os::windows::fs::symlink_file(&source, &link.target)
    };
    outcome.map_err(|e| {
        err(
            14,
            format!(
                "Cannot create {} -> {}: {e}. Enable symlink support and privileges, then retry.",
                link.target.display(),
                link.source.display()
            ),
        )
    })
}

pub(crate) fn read_copy(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => fs::read(path)
            .map(Some)
            .map_err(|e| err(14, format!("Cannot read {}: {e}", path.display()))),
        Ok(_) => Err(err(
            14,
            format!(
                "{} exists and is not a regular file. Review this destination before running agentenv apply.",
                path.display()
            ),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(14, format!("Cannot inspect {}: {e}", path.display()))),
    }
}

pub(crate) fn write_copy(path: &Path, value: &[u8], previous: Option<&[u8]>) -> Result<()> {
    ensure_parent(path)?;
    let error = |e| err(14, format!("Cannot update {}: {e}", path.display()));
    let mut temporary = tempfile::NamedTempFile::new_in(path.parent().expect("destination parent"))
        .map_err(error)?;
    temporary.write_all(value).map_err(error)?;
    if previous.is_some() {
        temporary
            .as_file()
            .set_permissions(fs::metadata(path).map_err(error)?.permissions())
            .map_err(error)?;
    }
    if read_copy(path)?.as_deref() != previous {
        return Err(err(
            14,
            format!(
                "{} changed during an update. Review it and retry.",
                path.display()
            ),
        ));
    }
    if previous.is_some() {
        temporary.persist(path).map_err(|e| error(e.error))?;
    } else {
        temporary
            .persist_noclobber(path)
            .map_err(|e| error(e.error))?;
    }
    Ok(())
}

pub(crate) fn remove_copy(path: &Path, previous: &[u8]) -> Result<()> {
    if read_copy(path)?.as_deref() != Some(previous) {
        return Err(err(
            14,
            format!(
                "{} changed during an update. Review it and retry.",
                path.display()
            ),
        ));
    }
    fs::remove_file(path)
        .map_err(|error| err(14, format!("Cannot remove {}: {error}", path.display())))
}

pub(super) fn remove_link(link: &Link) -> Result<()> {
    #[cfg(unix)]
    let result = fs::remove_file(&link.target);
    #[cfg(windows)]
    let result = if link.directory {
        fs::remove_dir(&link.target)
    } else {
        fs::remove_file(&link.target)
    };
    result.map_err(|e| {
        err(
            14,
            format!("Cannot remove stale link {}: {e}", link.target.display()),
        )
    })
}

pub(super) struct FileEdit {
    pub path: PathBuf,
    pub previous: Option<String>,
    pub next: Option<String>,
}

struct CopyEdit {
    path: PathBuf,
    previous: Option<Vec<u8>>,
    next: Option<Vec<u8>>,
}

fn remove_empty_skill_folders(path: &Path, target: &Path) {
    let relative = path.strip_prefix(target).expect("checkout copy");
    let parts: Vec<_> = relative.components().collect();
    if let Some(index) = parts.windows(2).position(|pair| {
        matches!(pair[0].as_os_str().to_str(), Some(".agents" | ".claude"))
            && pair[1].as_os_str() == "skills"
    }) {
        let minimum = target.components().count() + index + 3;
        let mut current = path.parent();
        while let Some(directory) =
            current.filter(|directory| directory.components().count() >= minimum)
        {
            if fs::remove_dir(directory).is_err() {
                break;
            }
            current = directory.parent();
        }
    }
}

pub fn apply(
    workspace: &Workspace,
    target: &Path,
    dry_run: bool,
) -> Result<(Workspace, Vec<String>)> {
    apply_with_progress(workspace, target, dry_run, &mut |_| Ok(()))
}

pub fn apply_with_progress(
    workspace: &Workspace,
    target: &Path,
    dry_run: bool,
    progress: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<(Workspace, Vec<String>)> {
    apply_with_sources(workspace, target, dry_run, None, progress)
}

pub fn apply_with_sources(
    workspace: &Workspace,
    target: &Path,
    dry_run: bool,
    sources: Option<&crate::sources::PreparedSources>,
    progress: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<(Workspace, Vec<String>)> {
    apply_reporting(workspace, target, dry_run, sources, &mut |update| {
        progress(update.message())
    })
}

pub fn apply_reporting(
    workspace: &Workspace,
    target: &Path,
    dry_run: bool,
    sources: Option<&crate::sources::PreparedSources>,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<(Workspace, Vec<String>)> {
    let total_steps = if dry_run { 7 } else { 8 };
    progress(Update::task(
        "Validate configuration",
        "Load project configuration and validate the workspace target",
    ))?;
    let config = load(&workspace.config_root)?;
    let target = canonical(target)?;
    validate_binding(&config, workspace, Some(&target))?;
    let git = validate_target(&config, &target)?;
    let _guard = if dry_run {
        None
    } else {
        Some(lock(workspace)?)
    };
    let latest = get(&config.root)?;
    let workspace = latest.as_ref().unwrap_or(workspace);
    validate_binding(&config, workspace, Some(&target))?;
    let specification_root = config.specification_root(&target);
    let directories = crate::config::specification_directory_plan(&config, specification_root)?;
    let mut changes = Vec::new();
    let empty_templates = super::guidance::empty_instruction_templates(&config.root)?;
    for (path, _) in &empty_templates {
        changes.push(format!(
            "Remove empty instruction template {}",
            path.display()
        ));
    }
    if dry_run {
        changes.push(format!(
            "Project layout: {:?}; specification root: {}",
            config.manifest.layout,
            specification_root.display()
        ));
    }
    for directory in &directories {
        changes.push(format!(
            "Create specification directory {}",
            directory.display()
        ));
    }
    if git {
        for path in ignored_specification_paths(&config, &target)? {
            changes.push(format!(
                "Git excludes the repository-owned specification path {path}"
            ));
        }
    } else {
        changes.push(format!("Warning: Could not add generated files to exclusion info. No Git repository found at {}.", target.display()));
    }
    progress(Update::substeps(1, total_steps))?;
    progress(Update::task(
        "Resolve project paths",
        "Resolve configured project paths",
    ))?;
    let roots = project_roots(&config, &target)?;
    let owned_sources;
    let sources = if dry_run {
        None
    } else if let Some(sources) = sources {
        if !sources.matches(&config) {
            return Err(err(
                11,
                "Project sources changed during Apply. Run Apply again.",
            ));
        }
        Some(sources)
    } else {
        owned_sources = crate::sources::PreparedSources::prepare_reporting(
            &config,
            |market| crate::sources::marketplace_name(&market.source, &market.source_type),
            |_, _, update| progress(update),
        )?;
        crate::runtime::preflight_marketplace_sources(&config, &owned_sources)?;
        changes.extend(
            owned_sources
                .warnings
                .iter()
                .map(|message| format!("Warning: {message}")),
        );
        Some(&owned_sources)
    };
    let mode = sources.map_or(skills::ResolveMode::Preview, skills::ResolveMode::Setup);
    progress(Update::substeps(2, total_steps))?;
    let available = super::available_config(&config);
    progress(Update::task(
        "Resolve skills",
        "Resolve standalone and Marketplace skills for each scope",
    ))?;
    let resolved = if available.manifest.agents.is_empty() {
        skills::empty(&roots)
    } else {
        skills::resolve(&config, &roots, mode, progress)?
    };
    progress(Update::substeps(3, total_steps))?;
    let active_profiles = if available.manifest.agents.is_empty() {
        Vec::new()
    } else {
        progress(Update::task(
            "Resolve profiles and hooks",
            "Resolve enabled Marketplace profiles, hooks and command rules",
        ))?;
        let catalog = crate::profiles::catalog_reporting(&config, sources, progress)?;
        changes.extend(
            crate::profiles::selection_warnings(&config, &catalog)?
                .into_iter()
                .map(|message| format!("Warning: {message}")),
        );
        super::available_profiles(&available, crate::profiles::activate(&config, &catalog)?)
    };
    progress(Update::substeps(4, total_steps))?;
    progress(Update::task(
        "Plan changes",
        "Plan changes to managed files, links and native hook settings",
    ))?;
    let mut planned = guidance::plan(&available, &roots, &resolved, &active_profiles, git)?;
    let paths = crate::placeholders::RepositoryPaths::new(&config.root, &target)?;
    paths.render_files(&mut planned)?;
    let native_plan =
        super::hook_settings::plan(&available, &target, &active_profiles, workspace, git)?;
    crate::runtime::preflight_hooks(&config, &target, &active_profiles)?;
    let hooks_path = planned
        .keys()
        .any(|path| path.starts_with(target.join(".agentenv/git-hooks")))
        .then(|| target.join(".agentenv/git-hooks"));
    if git {
        git_hooks_preflight(
            &target,
            workspace.git_hooks_path.as_deref(),
            hooks_path.as_deref(),
        )?;
    } else if active_profiles
        .iter()
        .any(|profile| profile.hooks.iter().any(|hook| hook.starts_with("git:")))
    {
        changes.push(
            "Warning: Skipped configured Git hooks because the target has no Git repository."
                .into(),
        );
    }
    let desired = specification_links(&config, &roots, &target);
    if dry_run {
        for scope in &resolved.selections {
            changes.push(format!(
                "Resolved {}: skills [{}]",
                scope.path,
                scope.skills.keys().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    let mut exclusions = BTreeSet::new();
    for relative in &native_plan.exclusions {
        exclusions.insert(exclusion_for_copy(relative)?);
    }
    progress(Update::substeps(5, total_steps))?;
    progress(Update::task(
        "Compare links",
        "Compare existing links with the desired specification and documentation links",
    ))?;
    for link in &desired {
        validate_link(link, &workspace.links, &target, git)?;
        if git {
            exclusions.insert(exclusion(&link.relative)?);
        }
        if !link_valid(link) {
            changes.push(format!(
                "link {} -> {}",
                link.target.display(),
                link.source.display()
            ));
        }
    }
    let stale_links: Vec<_> = workspace
        .links
        .iter()
        .filter(|old| !desired.contains(old))
        .collect();
    for link in &stale_links {
        validate_link(link, &workspace.links, &target, git)?;
        if exists(&link.target)? {
            changes.push(format!(
                "Remove stale managed link {}",
                link.target.display()
            ));
        }
    }
    progress(Update::substeps(6, total_steps))?;

    let mut edits = Vec::new();
    let mut copies = Vec::new();
    progress(Update::task(
        "Compare files",
        "Check file ownership and compare generated content",
    ))?;
    for (path, next) in &planned {
        progress(Update::Detail(&format!(
            "Check managed file {}",
            path.display()
        )))?;
        let relative = path.strip_prefix(&target).expect("checkout copy");
        if desired
            .iter()
            .any(|link| path.starts_with(&link.target) || link.target.starts_with(path))
        {
            return Err(err(
                14,
                format!(
                    "Copied file {} conflicts with the specification mapping.",
                    path.display()
                ),
            ));
        }
        let replacing_link = stale_links
            .iter()
            .any(|link| path.starts_with(&link.target) && link_matches(link));
        let previous = if replacing_link {
            if git && tracked(&target, relative)? {
                return Err(err(
                    14,
                    format!("Destination {} is tracked by Git.", path.display()),
                ));
            }
            None
        } else {
            validate_checkout_path(path, relative, &target, git)?;
            read_copy(path)?
        };
        if let Some(data) = &previous {
            if !workspace
                .copies
                .iter()
                .any(|record| record.path == *path && record.matches(data))
            {
                return Err(err(14, format!("Destination {} is unowned or its contents changed. Review it before rerunning agentenv apply.", path.display())));
            }
        }
        copies.push(CopyRecord::new(path.clone(), next));
        if previous.as_deref() != Some(next.as_slice()) {
            changes.push(format!("Copy {}", path.display()));
            edits.push(CopyEdit {
                path: path.clone(),
                previous,
                next: Some(next.clone()),
            });
        }
        #[cfg(unix)]
        if (relative.starts_with(".agentenv/git-hooks")
            || relative.starts_with(".agentenv/profile-assets"))
            && path.exists()
            && fs::metadata(path).is_ok_and(|meta| {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o111 == 0
            })
        {
            changes.push(format!("Restore executable permission {}", path.display()));
        }
        if git {
            exclusions.insert(exclusion_for_copy(relative)?);
        }
    }
    for file in &native_plan.files {
        if desired
            .iter()
            .any(|link| file.path.starts_with(&link.target) || link.target.starts_with(&file.path))
        {
            return Err(err(
                14,
                format!(
                    "Native settings {} conflicts with the specification mapping.",
                    file.path.display()
                ),
            ));
        }
        if file.before != file.after {
            changes.push(format!(
                "Update native hook settings {}",
                file.path.display()
            ));
            edits.push(CopyEdit {
                path: file.path.clone(),
                previous: file.before.clone(),
                next: file.after.clone(),
            });
        }
    }
    let stale_files = workspace
        .copies
        .iter()
        .filter(|record| {
            !planned.contains_key(&record.path) && native_plan.legacy.as_ref() != Some(&record.path)
        })
        .cloned()
        .chain(
            workspace
                .generated
                .iter()
                .filter(|old| old.path.starts_with(&target))
                .map(|old| CopyRecord::new(old.path.clone(), old.content.as_bytes())),
        );
    for stale in stale_files {
        progress(Update::Detail(&format!(
            "Check stale managed file {}",
            stale.path.display()
        )))?;
        let relative = stale
            .path
            .strip_prefix(&target)
            .map_err(|_| err(14, "Recorded copy escapes checkout."))?;
        validate_checkout_path(&stale.path, relative, &target, git)?;
        let previous = read_copy(&stale.path)?;
        if let Some(data) = &previous {
            if !stale.matches(data) {
                return Err(err(
                    14,
                    format!(
                        "Stale managed file {} was modified. Review it before rerunning agentenv apply.",
                        stale.path.display()
                    ),
                ));
            }
            changes.push(format!(
                "Remove stale managed copy {}",
                stale.path.display()
            ));
            edits.push(CopyEdit {
                path: stale.path,
                previous,
                next: None,
            });
        }
    }
    let (exclude_edit, owned_exclusions) = if git {
        let exclude = exclude_path(&target)?;
        let preserve_stale =
            !workspace.exclusions.is_subset(&exclusions) && shared_exclusions(&target);
        let (edit, owned) = updated_exclusions(
            &exclude,
            &exclusions,
            &workspace.exclusions,
            preserve_stale,
            &mut changes,
        )?;
        (Some(edit), owned)
    } else {
        (None, BTreeSet::new())
    };

    let mut updated = workspace.clone();
    updated.repository_source = repository_source(&config)?;
    updated.project_layout = config.manifest.layout;
    updated.specification_location = (updated.project_layout == ProjectLayout::Dual)
        .then(|| config.manifest.specification_location());
    updated.manifest_digest = config.digest.clone();
    updated.target_root = Some(target.clone());
    updated.project_roots = roots;
    updated.links = desired;
    updated.generated.clear();
    updated.copies = copies;
    updated.hook_settings = native_plan.ownership.clone();
    updated.selections = resolved.selections;
    updated.exclusions = owned_exclusions;
    updated.git_hooks_path = hooks_path;
    updated.active_profiles = active_profiles;
    updated.profile_selection_digest = crate::profiles::selection_digest(&config)?;
    progress(Update::substeps(7, total_steps))?;
    if dry_run {
        return Ok((updated, changes));
    }

    crate::config::prepare_specification_directories(&config, specification_root)?;
    // Record completed ownership changes as they happen so interrupted update can be retried.
    let mut applied = workspace.clone();
    applied.target_root = Some(target.clone());
    progress(Update::task(
        "Remove stale links",
        "Reconcile obsolete specification and documentation links",
    ))?;
    for stale in stale_links {
        progress(Update::Detail(&format!(
            "Remove stale managed link {}",
            stale.target.display()
        )))?;
        validate_link(stale, &workspace.links, &target, git)?;
        if link_matches(stale) {
            remove_link(stale)?;
        }
        applied.links.retain(|owned| owned != stale);
        save(&applied)?;
    }
    if !edits.is_empty() {
        progress(Update::task(
            "Update managed files",
            "Write changed files and remove obsolete managed copies",
        ))?;
    }
    for edit in edits {
        progress(Update::Detail(&format!(
            "{} {}",
            if edit.next.is_some() {
                "Writing"
            } else {
                "Removing"
            },
            edit.path.display()
        )))?;
        let relative = edit.path.strip_prefix(&target).expect("checkout copy");
        if native_plan.files.iter().any(|file| file.path == edit.path) {
            validate_parent(&edit.path, &target)?;
        } else {
            validate_checkout_path(&edit.path, relative, &target, git)?;
        }
        if let Some(next) = &edit.next {
            write_copy(&edit.path, next, edit.previous.as_deref())?;
            #[cfg(unix)]
            if edit.path.starts_with(target.join(".agentenv/git-hooks"))
                || edit
                    .path
                    .starts_with(target.join(".agentenv/profile-assets"))
            {
                use std::os::unix::fs::PermissionsExt;
                let mut permissions = fs::metadata(&edit.path)
                    .map_err(|e| err(14, e.to_string()))?
                    .permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(&edit.path, permissions).map_err(|e| err(14, e.to_string()))?;
            }
        } else {
            if read_copy(&edit.path)? != edit.previous {
                return Err(err(
                    14,
                    format!(
                        "{} changed during an update. Review it and retry.",
                        edit.path.display()
                    ),
                ));
            }
            fs::remove_file(&edit.path)
                .map_err(|e| err(14, format!("Cannot remove {}: {e}", edit.path.display())))?;
            remove_empty_skill_folders(&edit.path, &target);
        }
        applied.generated.retain(|owned| owned.path != edit.path);
        applied.copies.retain(|owned| owned.path != edit.path);
        if edit.path == target.join(".claude/settings.json") {
            applied.hook_settings.claude = updated.hook_settings.claude.clone();
            applied.hook_settings.claude_created = updated.hook_settings.claude_created;
        } else if edit.path == target.join(".codex/config.toml") {
            applied.hook_settings.codex = updated.hook_settings.codex.clone();
            applied.hook_settings.codex_created = updated.hook_settings.codex_created;
        }
        if let Some(copy) = updated.copies.iter().find(|copy| copy.path == edit.path) {
            applied.copies.push(copy.clone());
        }
        save(&applied)?;
    }
    #[cfg(unix)]
    for path in planned.keys().filter(|path| {
        path.starts_with(target.join(".agentenv/git-hooks"))
            || path.starts_with(target.join(".agentenv/profile-assets"))
    }) {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)
            .map_err(|e| err(14, e.to_string()))?
            .permissions();
        if permissions.mode() & 0o111 == 0 {
            permissions.set_mode(permissions.mode() | 0o111);
            fs::set_permissions(path, permissions).map_err(|e| err(14, e.to_string()))?;
        }
    }
    for link in &updated.links {
        if !link_valid(link) {
            progress(Update::task(
                "Create managed links",
                &format!(
                    "Link {} to {}",
                    link.target.display(),
                    link.source.display()
                ),
            ))?;
            create_link(link)?;
            applied.links.push(link.clone());
            save(&applied)?;
        }
    }
    if let Some(edit) = exclude_edit {
        if edit.next != edit.previous {
            progress(Update::task(
                "Update Git exclusions",
                "Update local .git/info/exclude entries for managed files",
            ))?;
            if let Some(next) = &edit.next {
                write_copy(
                    &edit.path,
                    next.as_bytes(),
                    edit.previous.as_deref().map(str::as_bytes),
                )?;
            }
        }
    }
    if git {
        progress(Update::task(
            "Configure Git hooks",
            "Reconcile Git hook configuration for the target worktree",
        ))?;
        git_hooks_apply(
            &target,
            workspace.git_hooks_path.as_deref(),
            updated.git_hooks_path.as_deref(),
        )?;
    }
    for (path, contents) in empty_templates {
        validate_parent(&path, &config.root)?;
        remove_copy(&path, &contents)?;
    }
    save(&updated)?;
    progress(Update::substeps(8, total_steps))?;
    Ok((updated, changes))
}
