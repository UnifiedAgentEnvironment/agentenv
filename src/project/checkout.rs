use crate::config::{canonical, git_source};
use crate::{err, progress::Update, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn ensure_checkout(target: &Path, repository: &str) -> Result<(PathBuf, Vec<String>)> {
    ensure_checkout_reporting(target, repository, &mut |update| {
        if let Update::Task {
            label: "Clone project repository",
            message,
        } = update
        {
            crate::console::format::info(message);
        }
        Ok(())
    })
}

pub fn ensure_checkout_reporting(
    target: &Path,
    repository: &str,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<(PathBuf, Vec<String>)> {
    let parsed = git_source(repository)?;
    if target.exists() {
        if !target.is_dir() {
            return Err(err(
                11,
                format!(
                    "Checkout target {} is a file. Choose a directory instead.",
                    target.display()
                ),
            ));
        }
        progress(Update::task(
            "Check existing checkout",
            &format!(
                "Inspect the existing target directory at {} for a Git checkout",
                target.display()
            ),
        ))?;
        let result = Command::new("git")
            .arg("-C")
            .arg(target)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|e| err(11, format!("Cannot run Git: {e}. Install Git and retry.")))?;
        if !result.status.success() {
            let empty = fs::read_dir(target)
                .map_err(|e| {
                    err(
                        11,
                        format!("Cannot inspect checkout target {}: {e}", target.display()),
                    )
                })?
                .next()
                .is_none();
            if !empty {
                return Err(err(11, format!("{} exists but is neither a Git checkout nor an empty directory. Choose a new or empty target directory.", target.display())));
            }
        } else {
            return Ok((canonical(target)?, Vec::new()));
        }
    }
    let parent = target
        .parent()
        .ok_or_else(|| err(11, "Checkout target needs a parent directory"))?;
    fs::create_dir_all(parent).map_err(|e| {
        err(
            11,
            format!(
                "Cannot create checkout parent {}: {e}. Check permissions.",
                parent.display()
            ),
        )
    })?;
    let url = if parsed.source.contains("://") || parsed.source.starts_with("git@") {
        parsed.source
    } else {
        format!("https://github.com/{}.git", parsed.source)
    };
    let display_url = crate::git_url::redact(&url);
    progress(Update::task(
        "Clone project repository",
        &format!("Clone {display_url} into {}...", target.display()),
    ))?;
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("clone")
        .arg("--")
        .arg(&url)
        .arg(target)
        .output()
        .map_err(|e| {
            err(
                11,
                format!("Cannot run Git clone: {e}. Install Git and retry."),
            )
        })?;
    if !output.status.success() {
        return Err(err(11, format!("Git clone failed for {display_url} into {} ({}). Check the URL, network and Git credential helper, then retry.", target.display(), output.status)));
    }
    let mut changes = vec![format!("Cloned {display_url} into {}", target.display())];
    if let Some(reference) = parsed.reference {
        progress(Update::task(
            "Check out project revision",
            &format!("Check out the project revision in {}...", target.display()),
        ))?;
        let checkout = Command::new("git")
            .arg("-C")
            .arg(target)
            .arg("checkout")
            .arg(&reference)
            .output()
            .map_err(|e| err(11, format!("Cannot run Git checkout: {e}")))?;
        if !checkout.status.success() {
            return Err(err(11, format!("Repository cloned, but the requested ref could not be checked out ({}). The checkout remains at {}; inspect it and rerun agentenv apply.", checkout.status, target.display())));
        }
        changes.push("Checked out the requested Git ref".into());
    }
    Ok((canonical(target)?, changes))
}

pub fn project_root(directory: &Path) -> Result<(PathBuf, String)> {
    let cwd = canonical(directory)?;
    if let Ok(output) = Command::new("git")
        .arg("-C")
        .arg(&cwd)
        .args(["rev-parse", "--show-toplevel"])
        .output()
    {
        if output.status.success() {
            let root = canonical(Path::new(String::from_utf8_lossy(&output.stdout).trim()))?;
            return Ok((root, "Git worktree root".into()));
        }
    }
    let mut path = cwd.clone();
    loop {
        if path.join("AGENTS.md").is_file() || path.join("CLAUDE.md").is_file() {
            return Ok((
                path,
                "nearest instructions directory (no Git worktree found)".into(),
            ));
        }
        if !path.pop() {
            break;
        }
    }
    Ok((
        cwd,
        "current directory (no Git worktree or instruction root found)".into(),
    ))
}
