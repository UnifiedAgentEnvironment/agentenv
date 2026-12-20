use super::guidance;
use super::mapping::{
    exclude_path, excluded, exclusion, exclusion_for_copy, ignored_specification_paths, link_valid,
    project_roots, read_copy, specification_links, validate_checkout_path, validate_target,
};
use super::skills;
use super::state::{CopyRecord, Workspace};
use crate::config::{load, repository_source};
use crate::{command_rules, profiles};
use crate::{Check, Result};

pub fn doctor(workspace: &Workspace) -> Result<(Vec<Check>, i32)> {
    check_workspace(workspace, skills::ResolveMode::Preview, &mut |_| Ok(()))
}

pub fn doctor_with_progress(
    workspace: &Workspace,
    progress: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<(Vec<Check>, i32)> {
    check_workspace(workspace, skills::ResolveMode::Preview, progress)
}

pub fn doctor_installed(workspace: &Workspace) -> Result<(Vec<Check>, i32)> {
    check_workspace(
        workspace,
        skills::ResolveMode::Installed(&workspace.selections),
        &mut |_| Ok(()),
    )
}

pub(crate) fn check_installed(workspace: &Workspace) -> Result<i32> {
    let (_, code) = check_workspace(
        workspace,
        skills::ResolveMode::Installed(&workspace.selections),
        &mut |_| Ok(()),
    )?;
    Ok(code)
}

fn check_workspace(
    workspace: &Workspace,
    mode: skills::ResolveMode<'_>,
    progress: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<(Vec<Check>, i32)> {
    progress("Validate project configuration")?;
    let config = load(&workspace.config_root).map_err(|mut error| {
        error.code = 17;
        error
    })?;
    let mut checks = Vec::new();
    let Some(target) = &workspace.target_root else {
        return Ok((
            vec![Check::fail(
                "workspace.target",
                "Run agentenv apply --target <repo>",
            )],
            17,
        ));
    };
    if let Err(error) = super::validate_binding(&config, workspace, Some(target)) {
        return Ok((vec![Check::fail("workspace.binding", error.message)], 17));
    }
    let git = match validate_target(&config, target) {
        Ok(git) => git,
        Err(error) => return Ok((vec![Check::fail("repository.origin", error.message)], 17)),
    };
    let specification_root = config.specification_root(target);
    let specification_error =
        crate::config::specification_directory_plan(&config, specification_root);
    let specification_ok = specification_error.as_ref().is_ok_and(Vec::is_empty);
    let specification_message = match specification_error {
        Ok(missing) if !missing.is_empty() => format!(
            "Missing specification directories under {}. Run agentenv apply.",
            specification_root.display()
        ),
        Ok(_) => format!("Specification root: {}", specification_root.display()),
        Err(error) => error.message,
    };
    checks.push(Check::new(
        "specification.root",
        specification_ok,
        specification_message,
    ));
    let exclude = if git {
        Some(exclude_path(target)?)
    } else {
        None
    };
    if git {
        let paths = ignored_specification_paths(&config, target)?;
        if !paths.is_empty() {
            checks.push(Check::skip(
                "specification.gitExclusions",
                format!("Git excludes repository-owned specification paths: {}. Review the matching ignore rules.", paths.join(", ")),
            ));
        }
    } else {
        checks.push(Check::skip(
            "repository.gitExclusions",
            format!(
                "No Git repository found at {}. Git exclusion checks skipped.",
                target.display()
            ),
        ));
    }
    progress("Check repository and workspace state")?;
    checks.push(Check::new(
        "workspace.source",
        repository_source(&config)? == workspace.repository_source,
        "Repository source matches workspace state. Run agentenv apply after correcting the checkout origin or project.repository.",
    ));
    checks.push(Check::new(
        "workspace.manifest",
        config.digest == workspace.manifest_digest && profiles::selection_digest(&config)? == workspace.profile_selection_digest,
        "Project manifest and private profile selection match installed state. Run agentenv apply after editing private configuration.",
    ));
    checks.push(Check::new(
        "repository.origin",
        true,
        if git {
            "Target Git worktree matches the project configuration."
        } else {
            "Target directory matches the project configuration."
        },
    ));
    let roots = match project_roots(&config, target) {
        Ok(roots) => roots,
        Err(error) => {
            checks.push(Check::fail("workspace.layout", error.message));
            return Ok((checks, 17));
        }
    };
    progress("Resolve profiles and skills")?;
    let available = super::available_config(&config);
    let resolved = if available.manifest.agents.is_empty() {
        skills::empty(&roots)
    } else {
        skills::resolve(&config, &roots, mode).map_err(|mut error| {
            error.code = 17;
            error
        })?
    };
    let active_profiles = if matches!(mode, skills::ResolveMode::Installed(_)) {
        workspace.active_profiles.clone()
    } else {
        let catalog = profiles::catalog_with_sources(&config, None)?;
        for (index, marketplace) in catalog.skipped_marketplaces.iter().enumerate() {
            checks.push(Check::skip(
                format!("marketplace.agentenv.{index}"),
                format!(
                    "Marketplace does not contain AgentEnv configuration, skipped: {marketplace}"
                ),
            ));
        }
        if available.manifest.agents.is_empty() {
            Vec::new()
        } else {
            super::available_profiles(&available, profiles::activate(&config, &catalog)?)
        }
    };
    let planned = guidance::plan(&available, &roots, &resolved, &active_profiles, git).map_err(
        |mut error| {
            error.code = 17;
            error
        },
    )?;
    match super::hook_settings::plan(&available, target, &active_profiles, workspace, git) {
        Ok(plan) => {
            let mut current = plan.ownership == workspace.hook_settings
                && plan.legacy.is_none()
                && plan.files.iter().all(|file| file.before == file.after);
            if let Some(exclude) = &exclude {
                for relative in &plan.exclusions {
                    current &= excluded(exclude, &exclusion_for_copy(relative)?)?;
                }
            }
            checks.push(Check::new("hooks.settings", current, "Native project hook settings match the selection. Run agentenv apply to reconcile drift."));
        }
        Err(error) => checks.push(Check::fail("hooks.settings", error.message)),
    }
    let expected = specification_links(&config, &roots, target);
    let copies: Vec<_> = planned
        .iter()
        .map(|(path, bytes)| CopyRecord::new(path.clone(), bytes))
        .collect();
    checks.push(Check::new(
        "workspace.layout",
        roots == workspace.project_roots && expected == workspace.links && copies == workspace.copies
            && resolved.selections == workspace.selections && active_profiles == workspace.active_profiles && workspace.generated.is_empty(),
        "Project paths, standalone skills, copied files, and specification links match workspace state. Run agentenv apply after changes.",
    ));
    for selection in &resolved.selections {
        let recorded = workspace
            .selections
            .iter()
            .find(|prior| selection.path == prior.path);
        for skill in selection.skills.values() {
            checks.push(Check::new(
                format!("skills.{}.{}", selection.path, skill.name),
                recorded.and_then(|prior| prior.skills.get(&skill.name)) == Some(skill),
                format!("Skill {} in {} matches {}. Review source changes and run agentenv apply if this fails.", skill.name, selection.path, skill.source.display()),
            ));
        }
    }
    progress("Compare managed files and links")?;
    for link in &expected {
        let mut ok = link_valid(link)
            && validate_checkout_path(&link.target, &link.relative, target, git).is_ok();
        if let Some(exclude) = &exclude {
            ok &= excluded(exclude, &exclusion(&link.relative)?)?;
        }
        checks.push(Check::new(
            format!("link.{}", link.relative.display()),
            ok,
            format!(
                "Managed link {} points to {}. Run agentenv apply if it fails.",
                link.target.display(),
                link.source.display()
            ),
        ));
    }
    for file in &copies {
        let relative = file.path.strip_prefix(target).expect("checkout copy");
        #[cfg(unix)]
        let executable = {
            use std::os::unix::fs::PermissionsExt;
            if relative.starts_with(".agentenv/git-hooks")
                || relative.starts_with(".agentenv/profile-assets")
            {
                std::fs::metadata(&file.path)
                    .is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
            } else {
                true
            }
        };
        #[cfg(not(unix))]
        let executable = true;
        let mut ok = validate_checkout_path(&file.path, relative, target, git).is_ok()
            && read_copy(&file.path)
                .ok()
                .flatten()
                .is_some_and(|bytes| file.matches(&bytes))
            && executable;
        if let Some(exclude) = &exclude {
            ok &= excluded(exclude, &exclusion_for_copy(relative)?)?;
        }
        checks.push(Check::new(
            format!("copy.{}", relative.display()), ok,
            format!("Managed copy {} matches its source. Review the file and run agentenv apply if it fails.", file.path.display()),
        ));
    }
    if let Some(hooks_path) = workspace.git_hooks_path.as_ref().filter(|_| git) {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(target)
            .args(["config", "--get", "core.hooksPath"])
            .output();
        let current = output
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
        checks.push(Check::new(
            "git.hooksPath",
            current.as_deref() == hooks_path.to_str(),
            "Git worktree uses the AgentEnv hook directory. Run agentenv apply to restore it.",
        ));
    }
    progress("Check native agent registrations")?;
    for agent in &config.manifest.agents {
        let native = if agent == "claude-code" {
            "claude"
        } else {
            "codex"
        };
        if crate::find_executable(native).is_none() {
            checks.push(Check::skip(
                format!("agent.{native}"),
                format!("Native {native} CLI is not available on PATH. Install it, then run 'agentenv apply' to configure {agent}."),
            ));
            continue;
        }
        checks.push(Check::new(
            format!("marketplace.{native}"),
            crate::runtime::marketplaces_current(native, target, &config),
            format!("Configured {native} marketplaces are registered for {}. Review native Marketplace state and run agentenv apply if this fails.", target.display()),
        ));
        checks.push(Check::new(
            format!("plugins.{native}"),
            crate::runtime::plugins_current(native, target, &config),
            format!("Configured project-wide {native} plugins are installed for {}. Review native plugin state and version constraints, then run agentenv apply if this fails.", target.display()),
        ));
        let resolution = command_rules::resolve(&config, &active_profiles, agent);
        for (index, reason) in resolution.skipped.into_iter().enumerate() {
            checks.push(Check::skip(
                format!("commandRules.{native}.skipped.{index}"),
                reason,
            ));
        }
        let (current, detail) = match crate::runtime::command_rules_current(agent, &config, &resolution.rules) {
            Ok(current) => (current, format!("Managed {native} command rules match the project. Run agentenv apply to reconcile drift.")),
            Err(error) => (false, format!("Cannot check {native} command rules: {}", error.message)),
        };
        checks.push(Check::new(
            format!("commandRules.{native}"),
            current,
            detail,
        ));
        if native == "codex" {
            let (current, detail) =
                match crate::runtime::codex_hooks_enabled(&config, target, &active_profiles) {
                    Ok(current) => (
                        current,
                        "Codex hooks are enabled in the effective configuration.".to_owned(),
                    ),
                    Err(error) => (false, error.message),
                };
            checks.push(Check::new("hooks.codex", current, detail));
        }
        if native == "claude" {
            let (current, detail) = match crate::runtime::claude_hooks_current(workspace, &config) {
                Ok(current) => (current, "Managed Claude hooks match project selections. Run agentenv apply to reconcile drift.".to_owned()),
                Err(error) => (false, error.message),
            };
            checks.push(Check::new("hooks.claude", current, detail));
            checks.push(Check::new(
                "claude.settings",
                crate::runtime::claude_home_clean(&config),
                format!("Managed Claude settings are clean for {}. Remove unexpected settings if this fails.", target.display()),
            ));
        }
    }
    checks.push(Check::new(
        "skills.behavior",
        true,
        "AGENTS.md and skill descriptions guide model behavior. Hard path boundaries require a separately constrained execution environment. Native personal skills are outside the project selection.",
    ));
    progress("Summarize findings")?;
    let code = if checks
        .iter()
        .all(|c| matches!(c.status.as_str(), "PASS" | "SKIP"))
    {
        0
    } else {
        17
    };
    Ok((checks, code))
}
