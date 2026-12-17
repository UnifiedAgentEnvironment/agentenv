use super::mapping::{
    create_link, exclude_path, exclusion, link_matches, project_roots, read_copy, remove_link,
    shared_exclusions, specification_links, updated_exclusions, validate_checkout, validate_parent,
    write_copy,
};
use super::state::{
    encode, get, lock, recovery_dir, state_path, validate_binding, Link, Workspace,
};
use crate::config::{
    load, safe_relative, specification_trees, Config, ProjectLayout, SpecificationLocation,
};
use crate::{err, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Directory {
        permissions: fs::Permissions,
    },
    File {
        digest: String,
        permissions: fs::Permissions,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecificationMove {
    workspace: Workspace,
    from: PathBuf,
    to: PathBuf,
    location: SpecificationLocation,
    trees: Vec<PathBuf>,
    entries: BTreeMap<PathBuf, Entry>,
    links: Vec<Link>,
    empty_destinations: Vec<PathBuf>,
    target_exclude: PathBuf,
    before_exclude: Option<String>,
    after_exclude: Option<String>,
    exclusions: BTreeSet<String>,
    manifest_before: Vec<u8>,
    manifest_after: Vec<u8>,
    state_before: Vec<u8>,
    tracked_deletions: BTreeSet<PathBuf>,
}

impl SpecificationMove {
    pub fn preview(&self) -> Vec<String> {
        let mut lines = vec![
            format!("Move specification location to {:?}", self.location),
            format!("From {}", self.from.display()),
            format!("To {}", self.to.display()),
        ];
        for (path, entry) in &self.entries {
            if matches!(entry, Entry::File { .. }) {
                lines.push(format!("Move {path:?}"));
            }
        }
        for directory in &self.trees {
            if !self.entries.iter().any(|(path, entry)| {
                path.starts_with(directory) && matches!(entry, Entry::File { .. })
            }) {
                lines.push(format!("Move directory {directory:?}"));
            }
        }
        for link in &self.workspace.links {
            lines.push(format!("Retire managed link {:?}", link.target));
        }
        for link in &self.links {
            lines.push(format!("Create managed link {:?}", link.target));
        }
        let before: BTreeSet<_> = self
            .before_exclude
            .as_deref()
            .unwrap_or("")
            .lines()
            .collect();
        let after: BTreeSet<_> = self
            .after_exclude
            .as_deref()
            .unwrap_or("")
            .lines()
            .collect();
        lines.extend(
            before
                .difference(&after)
                .map(|line| format!("Remove Git exclusion {line}")),
        );
        lines.extend(
            after
                .difference(&before)
                .map(|line| format!("Add Git exclusion {line}")),
        );
        if self.location == SpecificationLocation::Code {
            lines.push("Review the files entering the code checkout before confirming.".into());
        }
        lines.extend(self.pending_code_deletions());
        lines.push("Update specificationLocation in .agentenv/project.yaml and the workspace registration.".into());
        lines
    }

    pub fn pending_code_deletions(&self) -> Vec<String> {
        if self.tracked_deletions.is_empty() {
            return Vec::new();
        }
        let mut lines = vec![
            "The Git index stays unchanged. After the move, review and stage these code checkout deletions:".into(),
        ];
        lines.extend(
            self.tracked_deletions
                .iter()
                .map(|path| format!("  {path:?}")),
        );
        lines
    }
}

fn file_error(path: &Path, error: impl std::fmt::Display) -> crate::AppError {
    err(
        14,
        format!("Specification relocation at {}: {error}", path.display()),
    )
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(file_error(path, error)),
    }
}

fn file_digest(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path).map_err(|error| file_error(path, error))?;
    let mut hash = Sha256::new();
    let mut bytes = [0; 32 * 1024];
    loop {
        let count = file
            .read(&mut bytes)
            .map_err(|error| file_error(path, error))?;
        if count == 0 {
            return Ok(format!("{:x}", hash.finalize()));
        }
        hash.update(&bytes[..count]);
    }
}

fn tree_inventory(root: &Path, trees: &[PathBuf]) -> Result<BTreeMap<PathBuf, Entry>> {
    let mut pending = trees.to_vec();
    let mut entries = BTreeMap::new();
    while let Some(relative) = pending.pop() {
        let path = root.join(&relative);
        if relative
            .components()
            .any(|component| component.as_os_str() == ".git")
        {
            return Err(file_error(
                &path,
                "nested Git metadata is outside the specification move",
            ));
        }
        let meta = fs::symlink_metadata(&path).map_err(|error| file_error(&path, error))?;
        let entry = if meta.is_dir() {
            for entry in fs::read_dir(&path).map_err(|error| file_error(&path, error))? {
                let entry = entry.map_err(|error| file_error(&path, error))?;
                pending.push(relative.join(entry.file_name()));
            }
            Entry::Directory {
                permissions: meta.permissions(),
            }
        } else if meta.is_file() && !trees.contains(&relative) {
            Entry::File {
                digest: file_digest(&path)?,
                permissions: meta.permissions(),
            }
        } else {
            return Err(file_error(&path, "expected a real directory or regular file; review symlinks and special files manually"));
        };
        entries.insert(relative, entry);
    }
    Ok(entries)
}

fn git(root: &Path, args: &[&str]) -> Result<std::process::Output> {
    Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|error| file_error(root, error))
}

fn clean_worktree(root: &Path) -> Result<()> {
    let output = git(root, &["rev-parse", "--show-toplevel"])?;
    if !output.status.success() {
        return Err(file_error(
            root,
            "a Git worktree is required for specification relocation",
        ));
    }
    let status = git(root, &["status", "--porcelain=v1", "--untracked-files=all"])?;
    if !status.status.success() {
        return Err(file_error(
            root,
            String::from_utf8_lossy(&status.stderr).trim(),
        ));
    }
    if !status.stdout.is_empty() {
        return Err(file_error(
            root,
            format!(
                "the worktree must be clean before moving specifications.\n{}",
                String::from_utf8_lossy(&status.stdout).trim()
            ),
        ));
    }
    Ok(())
}

fn tracked_paths(root: &Path) -> Result<BTreeSet<PathBuf>> {
    let output = git(root, &["ls-files", "-z"])?;
    if !output.status.success() {
        return Err(file_error(
            root,
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|error| file_error(root, error))?;
    Ok(text.split_terminator('\0').map(PathBuf::from).collect())
}

fn relocated_manifest(
    config: &Config,
    before: &[u8],
    location: SpecificationLocation,
) -> Result<Vec<u8>> {
    let path = config.root.join(crate::config::PROJECT_MANIFEST);
    let original = std::str::from_utf8(before).map_err(|error| file_error(&path, error))?;
    let mut wanted: serde_yaml::Value =
        serde_yaml::from_slice(before).map_err(|error| file_error(&path, error))?;
    let location = match location {
        SpecificationLocation::Config => "config",
        SpecificationLocation::Code => "code",
    };
    wanted["specificationLocation"] = serde_yaml::Value::String(location.into());
    // Keep the normal editor-produced YAML and its comments intact.
    let mut lines = original
        .split_inclusive('\n')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if let Some(line) = lines
        .iter_mut()
        .find(|line| line.starts_with("specificationLocation:"))
    {
        let comment = line
            .trim_end_matches(['\r', '\n'])
            .split_once('#')
            .map_or_else(String::new, |(_, comment)| format!(" #{comment}"));
        let ending = if line.ends_with("\r\n") {
            "\r\n"
        } else if line.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        *line = format!("specificationLocation: {location}{comment}{ending}");
    } else {
        let ending = if original.ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let separator = if original.ends_with('\n') { "" } else { ending };
        lines.push(format!(
            "{separator}specificationLocation: {location}{ending}"
        ));
    }
    let candidate = lines.concat();
    if serde_yaml::from_str::<serde_yaml::Value>(&candidate).is_ok_and(|value| value == wanted) {
        Ok(candidate.into_bytes())
    } else {
        serde_yaml::to_string(&wanted)
            .map(String::into_bytes)
            .map_err(|error| file_error(&path, error))
    }
}

/// Evaluate Git rules against the future tree without editing either checkout.
fn check_code_ignores(plan: &SpecificationMove, target: &Path) -> Result<()> {
    if plan.location != SpecificationLocation::Code {
        return Ok(());
    }
    let scratch = tempfile::tempdir().map_err(|error| file_error(target, error))?;
    let simulated = scratch.path();
    let init = git(simulated, &["init", "--quiet", "--template="])?;
    if !init.status.success() {
        return Err(file_error(
            target,
            String::from_utf8_lossy(&init.stderr).trim(),
        ));
    }
    let info = simulated.join(".git/info");
    fs::create_dir_all(&info).map_err(|error| file_error(&info, error))?;
    fs::write(
        info.join("exclude"),
        plan.after_exclude.as_deref().unwrap_or_default(),
    )
    .map_err(|error| file_error(&info, error))?;
    let mut rules = BTreeSet::from([PathBuf::from(".gitignore")]);
    for path in plan.entries.keys() {
        if let Some(parent) = path.parent() {
            for ancestor in parent.ancestors() {
                rules.insert(ancestor.join(".gitignore"));
            }
        }
        if matches!(plan.entries.get(path), Some(Entry::Directory { .. })) {
            let directory = simulated.join(path);
            fs::create_dir_all(&directory).map_err(|error| file_error(&directory, error))?;
        }
    }
    for rule in rules {
        let checkout = if plan.trees.iter().any(|tree| rule.starts_with(tree)) {
            &plan.from
        } else {
            target
        };
        let input = checkout.join(&rule);
        if !metadata(&input)?.is_some_and(|meta| meta.is_file()) {
            continue;
        }
        let output = simulated.join(&rule);
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent).map_err(|error| file_error(parent, error))?;
        }
        fs::copy(&input, &output).map_err(|error| file_error(&input, error))?;
    }
    let mut command = Command::new("git");
    command.arg("--no-optional-locks").arg("-C").arg(simulated);
    for setting in ["core.excludesFile", "core.ignoreCase"] {
        let output = git(target, &["config", "--path", "--get", setting])?;
        if output.status.success() {
            command.arg("-c").arg(format!(
                "{setting}={}",
                String::from_utf8_lossy(&output.stdout).trim()
            ));
        }
    }
    check_ignored_inventory(command, plan, target)
}

fn check_ignored_inventory(
    mut command: Command,
    plan: &SpecificationMove,
    target: &Path,
) -> Result<()> {
    // A temporary input file avoids pipe deadlock for large specification trees.
    let mut input = tempfile::tempfile().map_err(|error| file_error(target, error))?;
    for (path, entry) in &plan.entries {
        let path = path
            .to_str()
            .ok_or_else(|| file_error(path, "Git paths must be UTF-8"))?
            .replace('\\', "/");
        write!(
            input,
            "{path}{}\0",
            if matches!(entry, Entry::Directory { .. }) {
                "/"
            } else {
                ""
            }
        )
        .map_err(|error| file_error(target, error))?;
    }
    use std::io::Seek;
    input.rewind().map_err(|error| file_error(target, error))?;
    let output = command
        .args(["check-ignore", "--no-index", "-z", "--stdin"])
        .stdin(Stdio::from(input))
        .output()
        .map_err(|error| file_error(target, error))?;
    match output.status.code() {
        Some(1) => Ok(()),
        Some(0) => {
            let ignored = String::from_utf8_lossy(&output.stdout);
            Err(file_error(
                target,
                format!(
                    "a Git exclusion would hide the relocated path {:?}",
                    ignored.split('\0').next().unwrap_or("")
                ),
            ))
        }
        _ => Err(file_error(
            target,
            String::from_utf8_lossy(&output.stderr).trim(),
        )),
    }
}

pub fn plan_specification_move(
    root: &Path,
    location: SpecificationLocation,
) -> Result<SpecificationMove> {
    let config = load(root)?;
    let workspace = get(&config.root)?.ok_or_else(|| {
        file_error(
            root,
            "apply the current project before moving specifications",
        )
    })?;
    let target = workspace
        .target_root
        .as_deref()
        .ok_or_else(|| file_error(root, "a registered target checkout is required"))?;
    validate_binding(&config, &workspace, Some(target))?;
    if config.manifest.layout != ProjectLayout::Dual
        || location == config.manifest.specification_location()
    {
        return Err(file_error(
            root,
            "choose the other specification location in a Dual Repository project",
        ));
    }
    validate_checkout(&config, target)?;
    if workspace.manifest_digest != config.digest {
        return Err(file_error(
            root,
            "apply the saved manifest before moving its specifications",
        ));
    }
    clean_worktree(&config.root)?;
    clean_worktree(target)?;
    let (from, to) = if location == SpecificationLocation::Code {
        (config.root.as_path(), target)
    } else {
        (target, config.root.as_path())
    };
    let roots = project_roots(&config, target)?;
    let mut desired_config = config.clone();
    desired_config.manifest.specification_location = Some(location);
    let old = specification_links(&config, &roots, target);
    let links = specification_links(&desired_config, &roots, target);
    if workspace.links != old {
        return Err(file_error(
            target,
            "registered specification links have drifted; run apply before moving",
        ));
    }
    for link in &old {
        validate_parent(&link.target, target)?;
        if !link_matches(link) {
            return Err(file_error(
                &link.target,
                "the recorded projection link is missing or changed; review it before moving",
            ));
        }
    }
    let mut trees = Vec::<PathBuf>::new();
    let mut relative_paths = specification_trees(&config)
        .into_iter()
        .map(|(field, path)| safe_relative(path, field))
        .collect::<Result<Vec<_>>>()?;
    relative_paths.sort_by_key(|path| path.components().count());
    for path in relative_paths {
        if [".git", ".agentenv", ".agents", ".claude"]
            .iter()
            .any(|reserved| path.starts_with(reserved))
            || roots.iter().skip(1).any(|scope| {
                scope
                    .strip_prefix(target)
                    .is_ok_and(|scope| scope.starts_with(&path))
            })
        {
            return Err(file_error(
                &path,
                "specification tree overlaps project or agent infrastructure",
            ));
        }
        if !trees.iter().any(|parent| path.starts_with(parent)) {
            validate_parent(&from.join(&path), from)?;
            trees.push(path);
        }
    }
    let entries = tree_inventory(from, &trees)?;
    let code_index = tracked_paths(target)?;
    let mut tracked_deletions = BTreeSet::new();
    let mut empty_destinations = Vec::new();
    for tree in &trees {
        let path = to.join(tree);
        validate_parent(&path, to)?;
        if let Some(meta) = metadata(&path)? {
            if old
                .iter()
                .any(|link| link.target == path && link_matches(link))
            {
                // Already checked against workspace ownership.
            } else if meta.is_dir()
                && fs::read_dir(&path)
                    .map_err(|error| file_error(&path, error))?
                    .next()
                    .is_none()
            {
                empty_destinations.push(path);
            } else {
                return Err(file_error(
                    &path,
                    "destination is occupied by unrelated content",
                ));
            }
        }
        for entry in code_index.iter().filter(|entry| entry.starts_with(tree)) {
            if location == SpecificationLocation::Code
                || !matches!(entries.get(entry), Some(Entry::File { .. }))
            {
                return Err(file_error(
                    &target.join(entry),
                    "tracked path conflicts with the relocation inventory",
                ));
            }
            tracked_deletions.insert(entry.clone());
        }
    }
    for link in &links {
        let relative = &link.relative;
        validate_parent(&link.target, target)?;
        if code_index
            .iter()
            .any(|entry| entry.starts_with(relative) && !tracked_deletions.contains(entry))
        {
            return Err(file_error(
                &link.target,
                "projection would cover an unrelated tracked path",
            ));
        }
        if metadata(&link.target)?.is_some() && !entries.contains_key(relative) {
            return Err(file_error(
                &link.target,
                "projection destination is occupied",
            ));
        }
        if matches!(entries.get(relative), Some(Entry::File { .. })) {
            return Err(file_error(&link.target, "projection would replace a file"));
        }
    }
    let retired: BTreeSet<_> = old
        .iter()
        .map(|link| exclusion(&link.relative))
        .collect::<Result<_>>()?;
    let mut desired: BTreeSet<_> = workspace.exclusions.difference(&retired).cloned().collect();
    desired.extend(
        links
            .iter()
            .map(|link| exclusion(&link.relative))
            .collect::<Result<Vec<_>>>()?,
    );
    let target_exclude = exclude_path(target)?;
    let (edit, exclusions) = updated_exclusions(
        &target_exclude,
        &desired,
        &workspace.exclusions,
        shared_exclusions(target),
        &mut Vec::new(),
    )?;
    let manifest_before = fs::read(config.root.join(crate::config::PROJECT_MANIFEST))
        .map_err(|error| file_error(root, error))?;
    if format!("{:x}", Sha256::digest(&manifest_before)) != config.digest {
        return Err(file_error(
            root,
            "the manifest changed during move planning",
        ));
    }
    let manifest_after = relocated_manifest(&config, &manifest_before, location)?;
    let state_before =
        fs::read(state_path(&workspace)?).map_err(|error| file_error(root, error))?;
    if serde_json::from_slice::<Workspace>(&state_before)
        .ok()
        .as_ref()
        != Some(&workspace)
    {
        return Err(file_error(
            root,
            "the workspace registration changed during move planning",
        ));
    }
    let plan = SpecificationMove {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        workspace,
        location,
        trees,
        entries,
        links,
        empty_destinations,
        target_exclude,
        before_exclude: edit.previous,
        after_exclude: edit.next,
        exclusions,
        manifest_before,
        manifest_after,
        state_before,
        tracked_deletions,
    };
    check_code_ignores(&plan, target_for(&plan))?;
    Ok(plan)
}

fn target_for(plan: &SpecificationMove) -> &Path {
    plan.workspace
        .target_root
        .as_deref()
        .expect("registered move target")
}

#[derive(Debug, Serialize)]
#[serde(tag = "operation", rename_all = "camelCase")]
enum Step {
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Directory {
        path: PathBuf,
    },
    Projection {
        link: Link,
        install: bool,
    },
    File {
        path: PathBuf,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    },
}

impl Step {
    fn perform(&self, reverse: bool) -> Result<()> {
        match self {
            Self::Rename { from, to } => {
                let (from, to) = if reverse { (to, from) } else { (from, to) };
                if metadata(to)?.is_some() {
                    return Err(file_error(to, "rename destination is occupied"));
                }
                fs::rename(from, to).map_err(|error| file_error(from, error))
            }
            Self::Directory { path } => {
                let result = if reverse {
                    fs::remove_dir(path)
                } else {
                    fs::create_dir(path)
                };
                result.map_err(|error| file_error(path, error))
            }
            Self::Projection { link, install } => {
                if *install != reverse {
                    if metadata(&link.target)?.is_some() {
                        return Err(file_error(
                            &link.target,
                            "projection destination is occupied",
                        ));
                    }
                    create_link(link)
                } else if link_matches(link) {
                    remove_link(link)
                } else {
                    Err(file_error(
                        &link.target,
                        "the projection no longer matches its recorded source",
                    ))
                }
            }
            Self::File {
                path,
                before,
                after,
            } => {
                let (expected, desired) = if reverse {
                    (after, before)
                } else {
                    (before, after)
                };
                if let Some(desired) = desired {
                    write_copy(path, desired, expected.as_deref())
                } else if read_copy(path)? != *expected {
                    Err(file_error(path, "file changed after preview"))
                } else if expected.is_some() {
                    fs::remove_file(path).map_err(|error| file_error(path, error))
                } else {
                    Ok(())
                }
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Journal<'a> {
    /// Completed steps can be reversed. Inspect both paths of an interrupted step.
    completed: usize,
    in_flight: Option<usize>,
    committed: bool,
    source_backup: &'a Path,
    destination_stage: &'a Path,
    steps: &'a [Step],
}

fn write_journal(directory: &Path, journal: &Journal<'_>) -> Result<()> {
    let path = directory.join("recovery.json");
    let mut temporary =
        tempfile::NamedTempFile::new_in(directory).map_err(|error| file_error(&path, error))?;
    let bytes = serde_json::to_vec_pretty(journal).map_err(|error| file_error(&path, error))?;
    temporary
        .write_all(&bytes)
        .map_err(|error| file_error(&path, error))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| file_error(&path, error))?;
    temporary
        .persist(&path)
        .map_err(|error| file_error(&path, error.error))?;
    Ok(())
}

fn add_parents(
    path: &Path,
    root: &Path,
    planned: &mut BTreeSet<PathBuf>,
    steps: &mut Vec<Step>,
) -> Result<()> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| file_error(path, "destination escapes its root"))?;
    let mut parent = root.to_path_buf();
    for component in relative.parent().into_iter().flat_map(Path::components) {
        parent.push(component);
        if !planned.contains(&parent) && metadata(&parent)?.is_none() {
            planned.insert(parent.clone());
            steps.push(Step::Directory {
                path: parent.clone(),
            });
        }
    }
    Ok(())
}

fn prepare_stage(plan: &SpecificationMove, stage: &Path) -> Result<PathBuf> {
    let content = stage.join("content");
    for (relative, entry) in &plan.entries {
        let path = content.join(relative);
        match entry {
            Entry::Directory { .. } => {
                fs::create_dir_all(&path).map_err(|error| file_error(&path, error))?
            }
            Entry::File { .. } => {
                fs::copy(plan.from.join(relative), &path)
                    .map_err(|error| file_error(&path, error))?;
            }
        }
    }
    for (relative, entry) in plan.entries.iter().rev() {
        if let Entry::Directory { permissions } = entry {
            let path = content.join(relative);
            fs::set_permissions(&path, permissions.clone())
                .map_err(|error| file_error(&path, error))?;
        }
    }
    if tree_inventory(&content, &plan.trees)? != plan.entries
        || tree_inventory(&plan.from, &plan.trees)? != plan.entries
    {
        return Err(file_error(
            &plan.from,
            "the staged or source contents changed during preparation",
        ));
    }
    Ok(content)
}

fn move_steps(
    plan: &SpecificationMove,
    backup: &Path,
    stage: &Path,
    content: &Path,
) -> Result<Vec<Step>> {
    let mut steps = Vec::new();
    for link in &plan.workspace.links {
        steps.push(Step::Projection {
            link: link.clone(),
            install: false,
        });
    }
    for (index, directory) in plan.empty_destinations.iter().enumerate() {
        steps.push(Step::Rename {
            from: directory.clone(),
            to: stage.join(format!("empty-{index}")),
        });
    }
    let mut parents = BTreeSet::new();
    for relative in &plan.trees {
        let destination = plan.to.join(relative);
        validate_parent(&destination, &plan.to)?;
        add_parents(&destination, &plan.to, &mut parents, &mut steps)?;
        steps.push(Step::Rename {
            from: content.join(relative),
            to: destination,
        });
    }
    // Every destination tree is now available before the source is retired.
    for (index, relative) in plan.trees.iter().enumerate() {
        steps.push(Step::Rename {
            from: plan.from.join(relative),
            to: backup.join(format!("source-{index}")),
        });
    }
    for link in &plan.links {
        let target = target_for(plan);
        validate_parent(&link.target, target)?;
        add_parents(&link.target, target, &mut parents, &mut steps)?;
        steps.push(Step::Projection {
            link: link.clone(),
            install: true,
        });
    }
    if plan.before_exclude != plan.after_exclude {
        steps.push(Step::File {
            path: plan.target_exclude.clone(),
            before: plan
                .before_exclude
                .as_ref()
                .map(|text| text.as_bytes().to_vec()),
            after: plan
                .after_exclude
                .as_ref()
                .map(|text| text.as_bytes().to_vec()),
        });
    }
    let mut workspace = plan.workspace.clone();
    workspace.specification_location = Some(plan.location);
    workspace.manifest_digest = format!("{:x}", Sha256::digest(&plan.manifest_after));
    workspace.links.clone_from(&plan.links);
    workspace.exclusions.clone_from(&plan.exclusions);
    steps.push(Step::File {
        path: plan
            .workspace
            .config_root
            .join(crate::config::PROJECT_MANIFEST),
        before: Some(plan.manifest_before.clone()),
        after: Some(plan.manifest_after.clone()),
    });
    steps.push(Step::File {
        path: state_path(&workspace)?,
        before: Some(plan.state_before.clone()),
        after: Some(encode(&workspace)?),
    });
    Ok(steps)
}

fn run_steps(
    directory: &Path,
    journal: &mut Journal<'_>,
    mut before_step: impl FnMut(usize) -> Result<()>,
) -> Result<()> {
    let result: Result<()> = (|| {
        for (index, step) in journal.steps.iter().enumerate() {
            before_step(index)?;
            journal.in_flight = Some(index);
            write_journal(directory, journal)?;
            step.perform(false)?;
            journal.completed += 1;
            journal.in_flight = None;
            write_journal(directory, journal)?;
        }
        journal.committed = true;
        write_journal(directory, journal)
    })();
    if let Err(mut original) = result {
        journal.committed = false;
        journal.in_flight = None;
        while journal.completed > 0 {
            let index = journal.completed - 1;
            if let Err(rollback) = journal.steps[index].perform(true) {
                original.message.push_str(&format!(" Rollback stopped at step {index}: {rollback}. Review {} and the retained copies.", directory.join("recovery.json").display()));
                return Err(original);
            }
            journal.completed -= 1;
            if let Err(error) = write_journal(directory, journal) {
                original
                    .message
                    .push_str(&format!(" Cannot update the recovery record: {error}."));
                return Err(original);
            }
        }
        return Err(original);
    }
    Ok(())
}

fn check_live_code_ignores(plan: &SpecificationMove) -> Result<()> {
    let mut command = Command::new("git");
    command.arg("--no-optional-locks").arg("-C").arg(&plan.to);
    check_ignored_inventory(command, plan, &plan.to)
}

pub fn execute_specification_move(preview: &SpecificationMove) -> Result<()> {
    let _guard = lock(&preview.workspace)?;
    let plan = plan_specification_move(&preview.workspace.config_root, preview.location)?;
    if &plan != preview {
        return Err(file_error(
            &plan.from,
            "the move plan changed; open a new preview",
        ));
    }
    let backup = tempfile::Builder::new()
        .prefix(".agentenv-spec-backup-")
        .tempdir_in(&plan.from)
        .map_err(|error| file_error(&plan.from, error))?;
    let stage = tempfile::Builder::new()
        .prefix(".agentenv-spec-stage-")
        .tempdir_in(&plan.to)
        .map_err(|error| file_error(&plan.to, error))?;
    let content = prepare_stage(&plan, stage.path())?;
    let steps = move_steps(&plan, backup.path(), stage.path(), &content)?;
    let directory = recovery_dir(&plan.workspace)?;
    fs::create_dir(&directory).map_err(|error| file_error(&directory, error))?;
    let backup_path = backup.path().to_path_buf();
    let stage_path = stage.path().to_path_buf();
    let mut journal = Journal {
        completed: 0,
        in_flight: None,
        committed: false,
        source_backup: &backup_path,
        destination_stage: &stage_path,
        steps: &steps,
    };
    // Persist the full recovery instructions before the first change to either tree.
    if let Err(error) = write_journal(&directory, &journal) {
        let _ = fs::remove_dir(&directory);
        return Err(error);
    }
    // Keep recovery files through unwinding or interruption once checkout changes begin.
    let backup = backup.keep();
    let stage = stage.keep();
    let result = run_steps(&directory, &mut journal, |index| {
        if matches!(&steps[index], Step::File { path, .. } if path == &plan.workspace.config_root.join(crate::config::PROJECT_MANIFEST))
        {
            let mut original = BTreeMap::new();
            for (tree_index, tree) in plan.trees.iter().enumerate() {
                let name = PathBuf::from(format!("source-{tree_index}"));
                for (relative, entry) in tree_inventory(&backup, std::slice::from_ref(&name))? {
                    original.insert(
                        tree.join(relative.strip_prefix(&name).expect("backup tree")),
                        entry,
                    );
                }
            }
            if original != plan.entries || tree_inventory(&plan.to, &plan.trees)? != plan.entries {
                return Err(file_error(
                    &plan.from,
                    "specification content changed during relocation",
                ));
            }
            if plan.location == SpecificationLocation::Code {
                check_live_code_ignores(&plan)?;
            }
        }
        Ok(())
    });
    if result.is_err() && journal.completed > 0 {
        return result;
    }
    for scratch in [backup, stage] {
        fs::remove_dir_all(&scratch).map_err(|error| {
            let status = if journal.committed {
                "Move committed"
            } else {
                "Move rolled back"
            };
            file_error(
                &scratch,
                format!(
                    "{status}, but cannot remove scratch data: {error}. Review {}.",
                    directory.join("recovery.json").display()
                ),
            )
        })?;
    }
    fs::remove_dir_all(&directory).map_err(|error| {
        file_error(
            &directory,
            format!("cannot retire recovery record: {error}"),
        )
    })?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_after_renaming_a_source_rolls_back() {
        let temp = tempfile::tempdir().unwrap();
        let recording = temp.path().join("journal");
        let source = temp.path().join("specifications");
        let backup = temp.path().join("backup");
        fs::create_dir(&recording).unwrap();
        fs::create_dir(&source).unwrap();
        fs::write(source.join("document"), "original").unwrap();
        let steps = [
            Step::Rename {
                from: source.clone(),
                to: backup.clone(),
            },
            Step::Directory {
                path: temp.path().join("next"),
            },
        ];
        let mut journal = Journal {
            completed: 0,
            in_flight: None,
            committed: false,
            source_backup: &backup,
            destination_stage: temp.path(),
            steps: &steps,
        };
        let result = run_steps(&recording, &mut journal, |index| {
            if index == 1 {
                Err(err(14, "injected finalization error"))
            } else {
                Ok(())
            }
        });
        assert!(result
            .unwrap_err()
            .message
            .contains("injected finalization error"));
        assert_eq!(
            fs::read_to_string(source.join("document")).unwrap(),
            "original"
        );
        assert!(!backup.exists());
        assert_eq!(journal.completed, 0);
    }

    #[test]
    fn rollback_conflict_preserves_backup_and_journal() {
        let temp = tempfile::tempdir().unwrap();
        let recording = temp.path().join("journal");
        let source = temp.path().join("specifications");
        let backup = temp.path().join("backup");
        fs::create_dir(&recording).unwrap();
        fs::create_dir(&source).unwrap();
        fs::write(source.join("document"), "original").unwrap();
        let steps = [
            Step::Rename {
                from: source.clone(),
                to: backup.clone(),
            },
            Step::Directory {
                path: temp.path().join("next"),
            },
        ];
        let mut journal = Journal {
            completed: 0,
            in_flight: None,
            committed: false,
            source_backup: &backup,
            destination_stage: temp.path(),
            steps: &steps,
        };
        let result = run_steps(&recording, &mut journal, |index| {
            if index == 1 {
                fs::create_dir(&source).unwrap();
                fs::write(source.join("concurrent"), "keep this too").unwrap();
                return Err(err(14, "injected error"));
            }
            Ok(())
        });
        assert!(result.unwrap_err().message.contains("Rollback stopped"));
        assert_eq!(
            fs::read_to_string(backup.join("document")).unwrap(),
            "original"
        );
        assert_eq!(
            fs::read_to_string(source.join("concurrent")).unwrap(),
            "keep this too"
        );
        assert!(recording.join("recovery.json").is_file());
        assert_eq!(journal.completed, 1);
    }
}
