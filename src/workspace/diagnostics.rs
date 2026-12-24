use super::guidance;
use super::mapping::{
    exclude_path, excluded, exclusion, exclusion_for_copy, ignored_specification_paths, link_valid,
    project_roots, read_copy, specification_links, validate_checkout_path, validate_target,
};
use super::skills;
use super::state::{CopyRecord, Workspace};
use crate::config::{load, repository_source};
use crate::{command_rules, profiles};
use crate::{progress::Update, Check, Result};

pub const DOCTOR_PHASES: [&str; 6] = [
    "Validate project configuration",
    "Check repository and workspace state",
    "Resolve profiles and skills",
    "Compare managed files and links",
    "Check native agent registrations",
    "Summarize findings",
];

pub fn doctor(workspace: &Workspace) -> Result<(Vec<Check>, i32)> {
    check_workspace(workspace, skills::ResolveMode::Preview, &mut |_| Ok(()))
}

pub fn doctor_with_progress(
    workspace: &Workspace,
    progress: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<(Vec<Check>, i32)> {
    doctor_reporting(workspace, &mut |update| match update {
        Update::Phase(label) => progress(label),
        _ => Ok(()),
    })
}

pub fn doctor_reporting(
    workspace: &Workspace,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<(Vec<Check>, i32)> {
    check_workspace(workspace, skills::ResolveMode::Preview, progress)
}

pub fn doctor_installed(workspace: &Workspace) -> Result<(Vec<Check>, i32)> {
    doctor_installed_reporting(workspace, &mut |_| Ok(()))
}

pub fn doctor_installed_reporting(
    workspace: &Workspace,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<(Vec<Check>, i32)> {
    check_workspace(
        workspace,
        skills::ResolveMode::Installed(&workspace.selections),
        progress,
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

fn comparison(id: impl Into<String>, current: bool, success: &str, failure: &str) -> Check {
    Check::new(id, current, if current { success } else { failure })
}

fn failed_diagnostic(
    check: Check,
    phase: &'static str,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<(Vec<Check>, i32)> {
    let check = check.in_phase(phase);
    progress(Update::Finding(&check))?;
    Ok((vec![check], 17))
}

fn check_workspace(
    workspace: &Workspace,
    mode: skills::ResolveMode<'_>,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<(Vec<Check>, i32)> {
    let [configuration, repository, sources, files, registrations, summary] = DOCTOR_PHASES;
    let mut checks: Vec<Check> = Vec::new();
    let mut phase = configuration;
    let mut phase_start = 0;
    // Keep diagnostic output associated with the phase that produced it.
    macro_rules! enter_phase {
        ($next:expr) => {{
            for check in &mut checks[phase_start..] {
                check.phase = Some(phase);
                progress(Update::Finding(check))?;
            }
            phase_start = checks.len();
            phase = $next;
            progress(Update::Phase(phase))?;
        }};
    }
    progress(Update::Phase(phase))?;
    progress(Update::task(
        "Read project manifest",
        &format!(
            "Read project configuration from {}",
            workspace.config_root.display()
        ),
    ))?;
    let config = load(&workspace.config_root).map_err(|mut error| {
        error.code = 17;
        error
    })?;
    progress(Update::substeps(1, 3))?;
    let Some(target) = &workspace.target_root else {
        return failed_diagnostic(
            Check::fail("workspace.target", "Run agentenv apply --target <repo>"),
            phase,
            progress,
        );
    };
    progress(Update::task(
        "Validate target",
        &format!("Validate the registered target at {}", target.display()),
    ))?;
    if let Err(error) = super::validate_binding(&config, workspace, Some(target)) {
        return failed_diagnostic(
            Check::fail("workspace.binding", error.message),
            phase,
            progress,
        );
    }
    let git = match validate_target(&config, target) {
        Ok(git) => git,
        Err(error) => {
            return failed_diagnostic(
                Check::fail("repository.origin", error.message),
                phase,
                progress,
            );
        }
    };
    progress(Update::substeps(2, 3))?;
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
    progress(Update::substeps(3, 3))?;
    enter_phase!(repository);
    progress(Update::task("Validate workspace state", "Compare the project manifest, profile selections and repository source with the workspace registration"))?;
    checks.push(comparison(
        "workspace.source",
        repository_source(&config)? == workspace.repository_source,
        "Repository source matches workspace state.",
            "Repository source differs from workspace state. Check the checkout origin and project.repository, then run agentenv apply.",
    ));
    checks.push(comparison(
        "workspace.manifest",
        config.digest == workspace.manifest_digest && profiles::selection_digest(&config)? == workspace.profile_selection_digest,
        "Project manifest and private profile selection match installed state.",
            "Project manifest or private profile selection differs from installed state. Run agentenv apply.",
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
    progress(Update::substeps(1, 2))?;
    let roots = match project_roots(&config, target) {
        Ok(roots) => roots,
        Err(error) => {
            checks.push(Check::fail("workspace.layout", error.message));
            for check in &mut checks[phase_start..] {
                check.phase = Some(phase);
                progress(Update::Finding(check))?;
            }
            return Ok((checks, 17));
        }
    };
    progress(Update::substeps(2, 2))?;
    enter_phase!(sources);
    progress(Update::task(
        "Resolve skills",
        "Resolve standalone and Marketplace skills for each configured path",
    ))?;
    let available = super::available_config(&config);
    let resolved = if available.manifest.agents.is_empty() {
        skills::empty(&roots)
    } else {
        skills::resolve(&config, &roots, mode, progress).map_err(|mut error| {
            error.code = 17;
            error
        })?
    };
    progress(Update::substeps(1, 2))?;
    progress(Update::task(
        "Check profiles and hooks",
        "Resolve the active profiles and their enabled hooks",
    ))?;
    let active_profiles = if matches!(mode, skills::ResolveMode::Installed(_)) {
        workspace.active_profiles.clone()
    } else {
        let catalog = profiles::catalog_reporting(&config, None, progress)?;
        for (index, marketplace) in catalog.skipped_marketplaces.iter().enumerate() {
            checks.push(Check::skip(
                format!("marketplace.agentenv.{index}"),
                format!(
                    "Marketplace does not contain AgentEnv configuration, skipped: {marketplace}"
                ),
            ));
        }
        for (index, message) in profiles::selection_warnings(&config, &catalog)?
            .into_iter()
            .enumerate()
        {
            checks.push(Check::skip(format!("profiles.selection.{index}"), message));
        }
        if available.manifest.agents.is_empty() {
            Vec::new()
        } else {
            super::available_profiles(&available, profiles::activate(&config, &catalog)?)
        }
    };
    progress(Update::substeps(2, 2))?;
    enter_phase!(files);
    progress(Update::task("Compare desired state", "Compare managed copies, links, skill selections and native hook settings with their sources"))?;
    let mut planned = guidance::plan(&available, &roots, &resolved, &active_profiles, git)
        .map_err(|mut error| {
            error.code = 17;
            error
        })?;
    crate::placeholders::RepositoryPaths::new(&config.root, target)?.render_files(&mut planned)?;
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
            checks.push(comparison(
                "hooks.settings",
                current,
                "Native project hook settings match the selection.",
                "Native project hook settings differ from the selection. Run agentenv apply.",
            ));
        }
        Err(error) => checks.push(Check::fail("hooks.settings", error.message)),
    }
    let expected = specification_links(&config, &roots, target);
    let copies: Vec<_> = planned
        .iter()
        .map(|(path, bytes)| CopyRecord::new(path.clone(), bytes))
        .collect();
    checks.push(comparison(
        "workspace.layout",
        roots == workspace.project_roots && expected == workspace.links && copies == workspace.copies
            && resolved.selections == workspace.selections && active_profiles == workspace.active_profiles && workspace.generated.is_empty(),
        "Project paths, standalone skills, copied files, and specification links match workspace state.",
            "Project paths, skills, copies, links, or profiles differ from workspace state. Run agentenv apply.",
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
                format!(
                    "Skill {} in {} compared with {}",
                    skill.name,
                    selection.path,
                    skill.source.display()
                ),
            ));
        }
    }
    progress(Update::substeps(1, 2))?;
    progress(Update::task(
        "Inspect checkout files",
        "Verify managed links and generated files in the target directory",
    ))?;
    for link in &expected {
        let mut failure = validate_checkout_path(&link.target, &link.relative, target, git)
            .err()
            .map(|error| error.message);
        if failure.is_none() && !link_valid(link) {
            failure = Some(format!("Managed link {} is missing, broken or points elsewhere. Expected {}. Check the source and preserve any unrelated file at the destination before rerunning agentenv apply.", link.target.display(), link.source.display()));
        }
        if let Some(exclude) = &exclude {
            if failure.is_none() && !excluded(exclude, &exclusion(&link.relative)?)? {
                failure = Some(missing_exclusion(&link.target, exclude));
            }
        }
        checks.push(Check::new(
            format!("link.{}", link.relative.display()),
            failure.is_none(),
            failure.unwrap_or_else(|| {
                format!(
                    "Managed link {} points to {}.",
                    link.target.display(),
                    link.source.display()
                )
            }),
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
        let mut failure = match validate_checkout_path(&file.path, relative, target, git) {
            Err(error) => Some(error.message),
            Ok(()) => match read_copy(&file.path) {
                Err(error) => Some(error.message),
                Ok(None) => Some(format!("Managed file {} is missing. Run agentenv apply to regenerate it.", file.path.display())),
                Ok(Some(bytes)) if !file.matches(&bytes) => Some(format!("Managed file {} differs from its generated content. Review and preserve local edits before running agentenv apply.", file.path.display())),
                _ if !executable => Some(format!("Managed file {} is not executable. Run agentenv apply to restore its executable permission.", file.path.display())),
                _ => None,
            },
        };
        if let Some(exclude) = &exclude {
            if failure.is_none() && !excluded(exclude, &exclusion_for_copy(relative)?)? {
                failure = Some(missing_exclusion(&file.path, exclude));
            }
        }
        checks.push(Check::new(
            format!("copy.{}", relative.display()),
            failure.is_none(),
            failure.unwrap_or_else(|| {
                format!("Managed copy {} matches its source.", file.path.display())
            }),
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
        checks.push(comparison(
            "git.hooksPath",
            current.as_deref() == hooks_path.to_str(),
            "Git worktree uses the AgentEnv hook directory.",
            "Git worktree does not use the AgentEnv hook directory. Run agentenv apply to restore it.",
        ));
    }
    progress(Update::substeps(2, 2))?;
    enter_phase!(registrations);
    match super::mapping::agent_home_excluded(&config.root) {
        Ok(current) => checks.push(comparison(
            "agentHomes.gitExclusions",
            current,
            "Managed agent homes are excluded locally.",
            "Managed agent homes are missing Git exclusions. Run agentenv apply to restore them.",
        )),
        Err(error) => checks.push(Check::new("agentHomes.gitExclusions", false, error.message)),
    }
    for (native, id) in [("codex", "codex"), ("claude", "claude-code")] {
        if !config.manifest.agents.iter().any(|agent| agent == id) {
            match crate::runtime::plugin_preview(native, target, &config) {
                Ok(pending) if pending.is_empty() => (),
                Ok(pending) => checks.push(Check::new(
                    format!("plugins.{native}.cleanup"),
                    false,
                    format!("{}. Run agentenv apply.", pending.join(". ")),
                )),
                Err(error) => checks.push(Check::new(
                    format!("plugins.{native}.cleanup"),
                    false,
                    error.message,
                )),
            }
        }
    }

    let native_steps = if matches!(mode, skills::ResolveMode::Preview) {
        2
    } else {
        1
    };
    let registration_steps = config.manifest.agents.len() * native_steps + 2;
    progress(Update::substeps(1, registration_steps))?;
    for (agent_index, agent) in config.manifest.agents.iter().enumerate() {
        let first_check = checks.len();
        progress(Update::task(agent, &format!("Check native Marketplace registrations, plugins, command rules and hooks for {agent}")))?;
        let native = if agent == "claude-code" {
            "claude"
        } else {
            "codex"
        };
        let Some(executable) = crate::find_executable(native) else {
            match crate::runtime::pending_plugin_cleanup(native, &config) {
                Ok(false) => checks.push(Check::skip(
                    format!("agent.{native}"),
                    format!("Native {native} CLI is not available on PATH. Install it, then run 'agentenv apply' to configure {agent}."),
                )),
                Ok(true) => checks.push(Check::new(format!("agent.{native}"), false,
                    format!("Native {native} CLI is unavailable with pending plugin cleanup. Install it and run agentenv apply."))),
                Err(error) => checks.push(Check::new(format!("agent.{native}"), false, error.message)),
            }
            checks[first_check..]
                .iter_mut()
                .for_each(|check| check.task = Some(agent.clone()));
            progress(Update::substeps(
                (agent_index + 1) * native_steps + 1,
                registration_steps,
            ))?;
            continue;
        };
        checks.push(Check::new(
            format!("marketplace.{native}"),
            crate::runtime::marketplaces_current(native, target, &config),
            format!(
                "Configured {native} Marketplace registrations for {}",
                target.display()
            ),
        ));
        match crate::runtime::plugin_preview(native, target, &config) {
            Ok(pending) => checks.push(Check::new(
                format!("plugins.{native}"),
                pending.is_empty(),
                if pending.is_empty() {
                    format!("Managed {native} plugins match the project.")
                } else {
                    format!("{}. Run agentenv apply.", pending.join(". "))
                },
            )),
            Err(error) => checks.push(Check::new(
                format!("plugins.{native}"),
                false,
                error.message,
            )),
        }
        match crate::runtime::preview_mcp(native, target, &config, &active_profiles) {
            Ok(pending) => checks.push(Check::new(
                format!("mcp.{native}"),
                pending.is_empty(),
                if pending.is_empty() {
                    format!("Managed {native} MCP configuration is current.")
                } else {
                    format!("{}. Run agentenv apply.", pending.join(". "))
                },
            )),
            Err(error) => checks.push(Check::new(format!("mcp.{native}"), false, error.message)),
        }
        if let Err(error) = crate::runtime::marketplace_preview(native, target, &config) {
            checks.push(Check::new(
                format!("marketplace.{native}.reconciliation"),
                false,
                error.message,
            ));
        }
        let resolution = command_rules::resolve(&config, &active_profiles, agent);
        for (index, message) in resolution.activated_at_root.iter().enumerate() {
            checks.push(Check::info(
                format!("commandRules.{native}.root.{index}"),
                message,
            ));
        }
        for (index, reason) in resolution.skipped.into_iter().enumerate() {
            checks.push(Check::skip(
                format!("commandRules.{native}.skipped.{index}"),
                reason,
            ));
        }
        let (current, detail) =
            match crate::runtime::command_rules_current(agent, target, &resolution.rules) {
                Ok(current) => (
                    current,
                    format!(
                        "Managed {native} command rules compared with the project configuration."
                    ),
                ),
                Err(error) => (
                    false,
                    format!("Cannot check {native} command rules: {}", error.message),
                ),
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
            if let Some(executable) = crate::find_executable("claude") {
                let version = std::process::Command::new(executable)
                    .arg("--version")
                    .output()
                    .ok()
                    .filter(|output| output.status.success())
                    .and_then(|output| {
                        parse_claude_version(&String::from_utf8_lossy(&output.stdout))
                    });
                match version {
                    Some(version) if version < (2, 1, 277) => checks.push(Check::fail(
                        "claude.instructions.version",
                        "Claude Code requires version 2.1.277 or newer to read AGENTS.md. Update Claude Code.",
                    )),
                    Some(version) if version < (2, 1, 281) => checks.push(Check::info(
                        "claude.instructions.version",
                        "Some Claude sessions require version 2.1.281 or newer to read AGENTS.md. Verify Project instructions in Claude's /config.",
                    )),
                    Some(_) => checks.push(Check::new(
                        "claude.instructions.version", true,
                        "Claude Code supports AGENTS.md. Verify the Project instructions setting in /config.",
                    )),
                    None => checks.push(Check::info(
                        "claude.instructions.version",
                        "Could not determine the Claude Code version. Verify AGENTS.md support and Project instructions in /config.",
                    )),
                }
            }
            let mut seen = std::collections::BTreeSet::new();
            for root in &roots {
                for directory in root.ancestors().take_while(|path| path.starts_with(target)) {
                    for filename in ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md"] {
                        let path = directory.join(filename);
                        if path.is_file() && seen.insert(path.clone()) {
                            checks.push(Check::info(
                                format!("claude.instructions.conflict.{}", seen.len()),
                                format!("{} can take precedence over AGENTS.md in Claude Code. Review this project-owned file and Claude's Project instructions setting.", path.display()),
                            ));
                        }
                    }
                }
            }
            let (current, detail) = match crate::runtime::claude_hooks_current(workspace, &config) {
                Ok(current) => (
                    current,
                    "Managed Claude hooks compared with project selections.".to_owned(),
                ),
                Err(error) => (false, error.message),
            };
            checks.push(Check::new("hooks.claude", current, detail));
            let settings_current = crate::runtime::claude_settings_clean(target);
            checks.push(Check::new(
                "claude.settings",
                settings_current,
                if settings_current {
                    format!("Managed Claude settings inspected for {}", target.display())
                } else {
                    "Managed Claude settings or ownership records are unreadable. Review them before running agentenv apply.".to_owned()
                },
            ));
        }
        if matches!(mode, skills::ResolveMode::Preview) {
            progress(Update::substeps(
                agent_index * native_steps + 2,
                registration_steps,
            ))?;
            progress(Update::task(
                &format!("Native {native} doctor"),
                &format!("Collect the native {native} diagnostic report"),
            ))?;
            checks.push(crate::runtime::agent_doctor(
                native,
                &executable,
                target,
                &config,
            ));
        }
        for check in &mut checks[first_check..] {
            check.task = Some(agent.clone());
        }
        progress(Update::substeps(
            (agent_index + 1) * native_steps + 1,
            registration_steps,
        ))?;
    }
    checks.push(Check::new(
        "skills.behavior",
        true,
        "AGENTS.md and skill descriptions guide model behavior. Hard path boundaries require a separately constrained execution environment. Native personal skills are outside the project selection.",
    ));
    progress(Update::substeps(registration_steps, registration_steps))?;
    enter_phase!(summary);
    for check in &mut checks[phase_start..] {
        check.phase = Some(phase);
    }
    let code = if checks
        .iter()
        .all(|c| matches!(c.status.as_str(), "PASS" | "SKIP" | "INFO"))
    {
        0
    } else {
        17
    };
    progress(Update::substeps(1, 1))?;
    Ok((checks, code))
}

fn missing_exclusion(file: &std::path::Path, exclude: &std::path::Path) -> String {
    format!(
        "{} is missing its managed Git exclusion in {}. Run agentenv apply to restore the entry.",
        file.display(),
        exclude.display()
    )
}

fn parse_claude_version(output: &str) -> Option<(u32, u32, u32)> {
    output.split_whitespace().find_map(|token| {
        let mut parts = token.split('.');
        let version = (
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        );
        parts.next().is_none().then_some(version)
    })
}

#[cfg(test)]
mod claude_version_tests {
    use super::parse_claude_version;

    #[test]
    fn parses_native_versions() {
        assert_eq!(
            parse_claude_version("2.1.277 (Claude Code)"),
            Some((2, 1, 277))
        );
        assert_eq!(parse_claude_version("unknown"), None);
    }
}
