use super::defaults::sync_defaults;
use super::home::{
    claude_settings_clean, ensure_home, lock_project_home, migrate_ownership_records,
};
use super::marketplaces::{
    preflight_reconciliation_sources, recover_marketplace_intent, retire_marketplaces,
    retirement_preview, sync_marketplaces_with_sources,
};
use super::plugins::{
    has_managed_plugins, path_for, recover_pending_plugins, remove_before_marketplaces,
    sync_plugins,
};
use crate::command_rules;
use crate::config::{canonical, Config, SpecSystem};
use crate::workspace::{self, Workspace};
use crate::{err, progress::Update, Result};
use std::path::Path;
use std::process::Command;

pub fn prepare_workspace(
    workspace: &Workspace,
    config: &Config,
    refresh: bool,
) -> Result<Vec<String>> {
    prepare_workspace_with_sources(workspace, config, refresh, None)
}

pub fn prepare_workspace_with_sources(
    workspace: &Workspace,
    config: &Config,
    refresh: bool,
    sources: Option<&crate::sources::PreparedSources>,
) -> Result<Vec<String>> {
    prepare_workspace_reporting(workspace, config, refresh, sources, &mut |_| Ok(()))
}

pub fn prepare_workspace_reporting(
    workspace: &Workspace,
    config: &Config,
    refresh: bool,
    sources: Option<&crate::sources::PreparedSources>,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<Vec<String>> {
    let root = workspace.target_root.as_ref().ok_or_else(|| {
        err(
            10,
            "Workspace has no code checkout. Run agentenv apply first.",
        )
    })?;
    let _guard = lock_project_home(&config.root)?;
    migrate_ownership_records(&config.root)?;
    workspace::exclude_agent_homes(&config.root)?;
    let mut changes = super::defaults::migrate_legacy_settings(config, root)?;
    let total_steps = config.manifest.agents.len() * 3 + 2;
    let mut completed_steps = 0;
    for (native, id) in [("codex", "codex"), ("claude", "claude-code")] {
        if !config.manifest.agents.iter().any(|agent| agent == id)
            && has_managed_plugins(native, &config.root)?
        {
            changes.extend(remove_before_marketplaces(native, root, config)?);
        }
    }
    completed_steps += 1;
    progress(Update::substeps(completed_steps, total_steps))?;
    for agent in &config.manifest.agents {
        let native = if agent == "claude-code" {
            "claude"
        } else {
            "codex"
        };
        if crate::find_executable(native).is_none() {
            if super::plugins::pending_plugin_cleanup(native, config)? {
                return Err(err(12, format!("Pending {native} plugin cleanup requires the native CLI. Install it and rerun agentenv apply.")));
            }
            changes.push(format!(
                "Skipped {agent}: native {native} CLI is not available on PATH. Install it, then run 'agentenv apply' to configure this agent."
            ));
            completed_steps += 3;
            progress(Update::substeps(completed_steps, total_steps))?;
            continue;
        }
        progress(Update::task(
            &format!("Prepare {agent}"),
            &format!("Prepare the {agent} runtime and verify project Marketplace registrations"),
        ))?;
        preflight_reconciliation_sources(native, config)?;
        let migrate_plugin_mcp = super::mcp::migration_candidates(native, root, config)?;
        ensure_home(native, &config.root)?;
        changes.extend(super::managed_settings::sync(native, &config.root, root)?);
        changes.extend(sync_defaults(
            native,
            root,
            config,
            &command_rules::resolve(config, &workspace.active_profiles, agent).rules,
            &workspace.active_profiles,
        )?);
        recover_marketplace_intent(native, root, &config.root)?;
        recover_pending_plugins(native, root, &config.root)?;
        retirement_preview(native, root, config)?;
        changes.extend(remove_before_marketplaces(native, root, config)?);
        changes.extend(retire_marketplaces(native, root, config)?);
        let (names, market_changes) =
            sync_marketplaces_with_sources(native, root, config, refresh, sources, progress)?;
        changes.extend(market_changes);
        completed_steps += 1;
        progress(Update::substeps(completed_steps, total_steps))?;
        progress(Update::task(
            &format!("Plugins for {agent}"),
            &format!("Verify and install configured project plugins for {agent}"),
        ))?;
        changes.extend(sync_plugins(native, root, config, &names)?);
        changes.extend(super::mcp::sync(
            native,
            root,
            config,
            &workspace.active_profiles,
            &migrate_plugin_mcp,
        )?);
        completed_steps += 1;
        progress(Update::substeps(completed_steps, total_steps))?;
        let resolution = command_rules::resolve(config, &workspace.active_profiles, agent);
        changes.extend(
            resolution
                .activated_at_root
                .into_iter()
                .map(|message| format!("Info: {agent}: {message}")),
        );
        changes.extend(
            resolution
                .skipped
                .into_iter()
                .map(|message| format!("Skipped {agent}: {message}")),
        );
        progress(Update::task(
            &format!("Configure {agent}"),
            &format!("Project settings and command rules for {agent} are ready"),
        ))?;
        completed_steps += 1;
        progress(Update::substeps(completed_steps, total_steps))?;
    }
    if !config.manifest.agents.iter().any(|a| a == "claude-code") {
        super::defaults::cleanup_claude_hooks(root)?;
    }
    progress(Update::substeps(total_steps, total_steps))?;
    Ok(changes)
}

pub fn launch(
    agent: &str,
    args: &[String],
    project_root: &Path,
    invocation_dir: &Path,
    workspace: Option<&Workspace>,
    verbose: bool,
) -> Result<i32> {
    launch_with_report(
        agent,
        args,
        project_root,
        invocation_dir,
        workspace,
        verbose,
        || {},
    )
}

pub fn launch_with_report(
    agent: &str,
    args: &[String],
    project_root: &Path,
    invocation_dir: &Path,
    workspace: Option<&Workspace>,
    verbose: bool,
    before_launch: impl FnOnce(),
) -> Result<i32> {
    let native = match agent {
        "codex" => "codex",
        "claude" | "claude-code" => "claude",
        _ => {
            return Err(err(
                2,
                "Agent must be codex or claude. Example: agentenv start codex resume",
            ))
        }
    };
    let root = canonical(project_root)?;
    let invocation = canonical(invocation_dir)?;
    let mut config = None;
    if let Some(workspace) = workspace {
        if !workspace
            .target_root
            .as_ref()
            .is_some_and(|target| root == *target)
        {
            return Err(err(10, format!("Project root {} is not bound to the selected workspace. Run 'agentenv apply --target {}'.", root.display(), root.display())));
        }
        let loaded = crate::config::load(&workspace.config_root)?;
        workspace::validate_binding(&loaded, workspace, Some(&root))?;
        if !loaded
            .manifest
            .agents
            .iter()
            .any(|a| a == agent || (native == "claude" && a == "claude-code"))
        {
            return Err(err(15, format!("Agent {native} is not declared in {}. Add it to agents in project.yaml and run 'agentenv apply'.", loaded.root.display())));
        }
        config = Some(loaded);
    }
    let executable = crate::find_executable(native).ok_or_else(|| err(15, format!("Native {native} executable not found on PATH. Install it before running 'agentenv start {native}'.")))?;
    let config_root = config
        .as_ref()
        .map_or(root.as_path(), |config| &config.root);
    if super::home::storage_migration_pending(config_root)
        || (config.is_some() && !super::home::storage_structure_current(config_root))
        || config
            .as_ref()
            .is_some_and(super::defaults::legacy_settings_present)
        || workspace
            .map(workspace::migration_pending)
            .transpose()?
            .unwrap_or(false)
    {
        return Err(err(15, "This workspace needs a storage migration. Run 'agentenv workspace migrate' before starting."));
    }
    let guard = lock_project_home(config_root)?;
    if config
        .as_ref()
        .is_some_and(super::defaults::legacy_settings_present)
    {
        return Err(err(15, "Legacy agent settings remain in the managed home. Run agentenv apply to move them into the checkout before starting."));
    }
    workspace::exclude_agent_homes(config_root)?;
    if let Some(workspace) = workspace {
        let code = workspace::check_installed(workspace)?;
        if code != 0 {
            return Err(err(code, "Managed workspace has drift. Run 'agentenv doctor' for failing checks, then 'agentenv apply'."));
        }
    }
    if let (Some(workspace), Some(config)) = (workspace, config.as_ref()) {
        super::defaults::validate_hook_launch(native, args, workspace, config)?;
    }
    if let Some(config) = &config {
        if !super::managed_settings::managed(native, &config.root) {
            return Err(err(
                15,
                "Managed agent settings are not initialized. Run agentenv apply before starting.",
            ));
        }
        if !super::plugins::plugins_current(native, &root, config)
            || !super::marketplaces::marketplaces_current(native, &root, config)
        {
            return Err(err(15, format!("Managed {native} plugins or Marketplaces need reconciliation. Run agentenv apply before starting.")));
        }
        let active = workspace.map_or(&[][..], |workspace| workspace.active_profiles.as_slice());
        if !super::mcp::current(native, &root, config, active)? {
            return Err(err(15, "Managed MCP configuration needs reconciliation. Run agentenv apply before starting."));
        }
    }
    let managed_home = ensure_home(native, config_root)?;
    if native == "claude" && config.is_none() && managed_home.join("settings.json").exists() {
        return Err(err(15, format!("Unregistered Claude home {} contains settings.json. Remove it or register a private project that declares the required marketplace/plugins.", managed_home.display())));
    }
    if native == "claude" && config.is_some() && !claude_settings_clean(&root) {
        return Err(err(15, "Managed Claude settings or ownership records are unreadable. Review them before retrying."));
    }
    if verbose {
        crate::console::format::info(format!("Project root: {}", root.display()));
        crate::console::format::info(format!("Invocation directory: {}", invocation.display()));
        crate::console::format::info(format!("Managed {native} home: {}", managed_home.display()));
        crate::console::format::info(format!(
            "Passing {} argument(s) to native {native}",
            args.len()
        ));
        if config.is_none() {
            crate::console::format::info("No registered workspace; starting without project-specific marketplaces, plugins, or environment variables");
        }
    }
    let selected = config
        .as_ref()
        .and_then(|config| path_for(config, &root, &invocation));
    let launch_dir = root.clone();
    let mut command = Command::new(executable);
    command.current_dir(&launch_dir).env("PWD", &launch_dir);
    command.env_remove("AGENTENV_HOOK_INVOCATION_DIR");
    if invocation.starts_with(&root) {
        command.env("AGENTENV_HOOK_INVOCATION_DIR", &invocation);
    }
    if let Some(config) = &config {
        for var in &config.manifest.project.environment_variables {
            command.env(&var.key, var.string_value()?);
        }
        if let Some(project_path) = selected {
            if verbose {
                crate::console::format::info(format!(
                    "Selected project path '{}'",
                    project_path.path
                ));
            }
            for var in &project_path.environment_variables {
                command.env(&var.key, var.string_value()?);
            }
        }
        if config.manifest.project.specification.enabled
            && config.manifest.project.specification.system == SpecSystem::Speckit
        {
            command.env("SPECIFY_INIT_DIR", config.specification_root(&root));
        }
    }
    command
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR");
    if native == "codex" {
        command.env("CODEX_HOME", &managed_home).args([
            "--no-daemon",
            "--disable",
            "daemon_auto_start",
            "--disable",
            "apps",
        ]);
        if let (Some(workspace), Some(config)) = (workspace, config.as_ref()) {
            for value in
                super::defaults::codex_session_overrides(config, &root, &workspace.active_profiles)?
            {
                command.args(["-c", &value]);
            }
            if let Some(override_value) = super::defaults::codex_hook_override(workspace, config)? {
                command.args(["-c", &override_value]);
            }
        }
        command.args(args);
    } else {
        command
            .env("CLAUDE_CONFIG_DIR", managed_home)
            .env("ENABLE_CLAUDEAI_MCP_SERVERS", "false")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .args(["--strict-mcp-config", "--setting-sources", "user,project"]);
        if config.is_some() {
            command.arg("--mcp-config").arg(root.join(".mcp.json"));
        }
        command
            .args(["--settings", r#"{"disableClaudeAiConnectors": true}"#])
            .args(args);
    }
    drop(guard);
    before_launch();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let cause = command.exec();
        Err(err(
            1,
            format!("Cannot launch {native}: {cause}. Check the executable and permissions."),
        ))
    }
    #[cfg(windows)]
    {
        let status = command
            .status()
            .map_err(|e| err(1, format!("Cannot launch {native}: {e}")))?;
        Ok(status.code().unwrap_or(1))
    }
}
