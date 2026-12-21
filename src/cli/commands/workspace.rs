use super::super::*;
use super::{apply, workspace_selector, workspace_shell};

fn shell_arg(args: &Args, start: usize) -> Result<(Vec<&str>, workspace_shell::Shell)> {
    let tail = &args.command[start..];
    let Some(index) = tail.iter().position(|part| part == "--shell") else {
        return Err(err(2, "Workspace load and unload need shell integration. Run 'agentenv workspace shell-init' for command instructions."));
    };
    if index + 2 != tail.len() {
        return Err(err(
            2,
            "Usage: agentenv workspace load [DIRECTORY] --shell bash|zsh|powershell",
        ));
    }
    let shell = workspace_shell::Shell::parse(&tail[index + 1])?;
    Ok((tail[..index].iter().map(String::as_str).collect(), shell))
}

fn load(args: &Args) -> Result<i32> {
    if args.json {
        return Err(err(2, "Workspace load emits shell commands. Use the shell-init integration instead of --json."));
    }
    let (names, shell) = shell_arg(
        args,
        if args.command.get(1).is_some_and(|s| s == "load") {
            2
        } else {
            1
        },
    )?;
    if names.len() > 1 {
        return Err(err(2, "Usage: agentenv workspace load [DIRECTORY]"));
    }
    let entries = workspace_selector::loadable()?;
    let requested = names.first().copied();
    let requested_index = requested.and_then(|name| {
        workspace::discover(std::path::Path::new(name))
            .ok()
            .and_then(|workspace| entries.iter().position(|entry| entry.id == workspace.id))
            .or_else(|| {
                entries
                    .iter()
                    .position(|entry| entry.project_id == name || entry.id == name)
            })
    });
    let index = if console::is_interactive() {
        match workspace_selector::pick(&entries, requested_index)? {
            Some(index) => index,
            None => return Ok(0),
        }
    } else {
        match (requested, requested_index) {
            (_, Some(index)) => index,
            (Some(name), None) => {
                return Err(err(10, format!("No loadable workspace matches '{name}'.")));
            }
            (None, None) => {
                return Err(err(2, "Workspace selection requires an interactive terminal. In scripts, run 'agentenv workspace load DIRECTORY' with a directory or project ID."));
            }
        }
    };
    let selected = &entries[index];
    let checkout = selected.target_root.as_ref().expect("loadable checkout");
    let mut progress = if args.quiet {
        None
    } else {
        let mut steps = apply::APPLY_PHASES.to_vec();
        steps.push("Prepare shell environment");
        console::tui::Progress::start_with_config(
            "LOAD",
            &selected.project_id,
            &console::tui::config_id(&selected.config_root, Some(&selected.project_id)),
            &steps,
        )?
    };
    let apply_args = Args {
        json: false,
        quiet: true,
        command: vec![
            "apply".into(),
            selected.config_root.display().to_string(),
            "--target".into(),
            checkout.display().to_string(),
        ],
    };
    let result = prepare_shell_load(&apply_args, selected, checkout, shell, progress.as_mut());
    let (refreshed, mut shell_code) =
        console::tui::Progress::show_error(progress.as_mut(), result)?;
    if let Some(view) = &mut progress {
        view.note("Shell environment prepared")?;
        view.finish_and_wait("Workspace ready to load")?;
    }
    drop(progress);
    if !args.quiet {
        let report = super::super::presentation::render_report(
            "LOAD",
            &[
                ("Resolved workspace", true),
                ("Refreshed project configuration", true),
                ("Applied shell environment", true),
            ],
            &[],
            "Workspace loaded",
            &[
                ("Project".into(), refreshed.project_id),
                ("Target".into(), checkout.display().to_string()),
            ],
            true,
        );
        workspace_shell::append_report(shell, &mut shell_code, &report);
    }
    print!("{shell_code}");
    Ok(0)
}

fn prepare_shell_load(
    args: &Args,
    selected: &workspace::Workspace,
    checkout: &std::path::Path,
    shell: workspace_shell::Shell,
    mut progress: Option<&mut console::tui::Progress>,
) -> Result<(workspace::Workspace, String)> {
    apply::run_reporting(args, None, progress.as_deref_mut())?;
    if let Some(view) = progress {
        view.advance()?;
        view.report(agentenv::progress::Update::task(
            "Generate shell commands",
            "Prepare environment variables and the target working directory for the calling shell",
        ))?;
    }
    let config = config::load(&selected.config_root)?;
    let refreshed = workspace::get(&selected.config_root)?
        .ok_or_else(|| err(10, "Workspace registration disappeared during apply. Run 'agentenv workspace' to find the current registration, or rerun apply to register the project."))?;
    let shell_code = workspace_shell::load(shell, &refreshed, &config, checkout)?;
    Ok((refreshed, shell_code))
}

fn unload(args: &Args) -> Result<i32> {
    if args.json {
        return Err(err(2, "Workspace unload emits shell commands. Use the shell-init integration instead of --json."));
    }
    let (names, shell) = shell_arg(args, 2)?;
    if !names.is_empty() {
        return Err(err(2, "Usage: agentenv workspace unload"));
    }
    let mut code = workspace_shell::unload(shell)?;
    if !args.quiet {
        let project = std::env::var("AGENTENV_WORKSPACE_NAME").unwrap_or_else(|_| "unknown".into());
        let report = super::super::presentation::render_report(
            "UNLOAD",
            &[
                ("Resolved loaded workspace", true),
                ("Restored shell environment", true),
            ],
            &[],
            "Workspace unloaded",
            &[("Project".into(), project)],
            true,
        );
        workspace_shell::append_report(shell, &mut code, &report);
        workspace_shell::append_completion(shell, &mut code);
    }
    print!("{code}");
    Ok(0)
}

pub(crate) fn run(args: &Args) -> Result<i32> {
    match args.command.get(1).map(String::as_str) {
        None if args.command.len() == 1 => load(args),
        Some("--shell") => load(args),
        Some("shell-init") if args.command.len() == 2 && !args.json => {
            if !args.quiet {
                super::super::presentation::report("SHELL", &[("Prepared integration instructions", true)],
                    &[], "Workspace shell integration", &[], false);
            }
            print!("{}", workspace_shell::instructions());
            Ok(0)
        }
        Some("shell-init") if args.command.len() == 3 && !args.json => {
            let shell = workspace_shell::Shell::parse(&args.command[2])?;
            print!("{}", workspace_shell::init(shell));
            Ok(0)
        }
        Some("load") => load(args),
        Some("unload") => unload(args),
        Some("cleanup")
            if args.command.len() == 2
                || (args.command.len() == 3 && args.command[2] == "--dry-run") =>
        {
            let dry_run = args.command.len() == 3;
            let mut progress = if !args.json && !args.quiet {
                console::tui::Progress::start(
                    "WORKSPACE CLEANUP",
                    "Local registry",
                    &workspace::CLEANUP_PHASES,
                )?
            } else {
                None
            };
            let result = workspace::cleanup_reporting(dry_run, &mut |update| {
                if let Some(view) = &mut progress {
                    view.report(update)?;
                }
                Ok(())
            });
            let removed = console::tui::Progress::show_error(progress.as_mut(), result)?;
            let changes = removed
                .iter()
                .map(|entry| {
                    let action = if dry_run { "Would remove" } else { "Removed" };
                    format!(
                        "{action} stale workspace registration '{}' (private: {}; checkout: {})",
                        entry.project_id,
                        entry.config_root.display(),
                        entry
                            .target_root
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| "not set up".to_owned())
                    )
                })
                .collect::<Vec<_>>();
            if let Some(view) = &mut progress {
                for change in &changes {
                    view.note(change.clone())?;
                }
                let status = if removed.is_empty() {
                    "No stale registrations".to_owned()
                } else if dry_run {
                    format!("{} stale registrations found", removed.len())
                } else {
                    format!("{} registrations removed", removed.len())
                };
                view.note(status.clone())?;
                view.finish_and_wait(status)?;
            }
            drop(progress);
            emit(
                args,
                "workspace cleanup",
                json!({"dryRun": dry_run, "changes": changes, "workspaces": removed}),
                0,
            );
            Ok(0)
        }
        _ => Err(err(
            2,
            "Use 'agentenv workspace' to load a workspace, or 'agentenv workspace cleanup|unload|shell-init'.",
        )),
    }
}
