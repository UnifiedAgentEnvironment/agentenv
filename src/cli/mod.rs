use agentenv::{config, console, err, project, runtime, workspace, Result};
use serde_json::json;
use std::path::PathBuf;

#[derive(Clone, Copy, Default)]
enum ProgressMode {
    #[default]
    Console,
    Gui,
}

struct Args {
    json: bool,
    quiet: bool,
    progress_mode: ProgressMode,
    command: Vec<String>,
}

fn print_help() {
    use agentenv::console::format::{self, Tone};
    const COMMAND_WIDTH: usize = 43;
    fn command(name: &str, description: &str) {
        use agentenv::console::format::{self, Tone};
        println!(
            "  {} {description}",
            format::paint(&format!("{name:<COMMAND_WIDTH$}"), Tone::Info, false)
        );
    }
    presentation::banner("HELP");
    println!("  Manage project configurations and launch isolated coding agents.");
    format::heading("Usage");
    println!(
        "  {}",
        format::paint("agentenv [OPTIONS] <COMMAND>", Tone::Info, false)
    );
    format::heading("Project Configuration");
    command(
        "config [PROJECT_CONFIG_DIR] [--target DIR]",
        "Create or edit project configuration and optionally apply it",
    );
    command(
        "config --marketplace DIR",
        "Edit a local Marketplace and its profiles",
    );
    command(
        "apply [PROJECT_CONFIG_DIR] [--target DIR]",
        "Apply project configuration to a checkout",
    );
    command("doctor", "Check workspace configuration and managed files");
    format::heading("Workspaces");
    command(
        "start <codex|claude> [ARGS...]",
        "Launch an agent in the loaded or selected workspace target",
    );
    command(
        "workspace [COMMAND]",
        "Load, migrate, unload, clean up, or initialize shell integration",
    );
    command(
        "workspace migrate [CONFIG_DIR] [OPTIONS]",
        "Review and migrate registered workspaces",
    );
    format::heading("Tools");
    command(
        "upgrade [--tag TAG]",
        "Install the latest AgentEnv release or a selected tag",
    );
    format::heading("Options");
    for (option, description) in [
        ("--gui", "Show the full-screen progress view"),
        ("--console", "Use scrollable terminal progress (default)"),
        ("--json", "Print machine-readable JSON"),
        ("--quiet", "Suppress AgentEnv progress and results"),
        ("--help", "Show this help"),
        ("--version", "Show AgentEnv version"),
    ] {
        println!(
            "  {} {description}",
            format::paint(&format!("{option:<COMMAND_WIDTH$}"), Tone::Info, false)
        );
    }
    println!("\n  Without --target, apply opens a terminal directory browser. Use --target in scripts.\n");
}

fn parse() -> Result<Args> {
    let mut raw = std::env::args().skip(1).peekable();
    let mut json = false;
    let mut quiet = false;
    let mut build_run = None;
    let mut gui = false;
    let mut console = false;
    while let Some(value) = raw.peek() {
        match value.as_str() {
            "--gui" => {
                gui = true;
                raw.next();
            }
            "--console" => {
                console = true;
                raw.next();
            }
            "--json" => {
                json = true;
                raw.next();
            }
            "--quiet" => {
                quiet = true;
                raw.next();
            }
            "--build" => {
                raw.next();
                let run_id = raw
                    .next()
                    .ok_or_else(|| err(2, "--build needs a GitHub Actions run ID"))?;
                build_run = Some(run_id);
            }
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--version" => {
                println!(
                    "{} - hash: {}",
                    env!("CARGO_PKG_VERSION"),
                    env!("AGENTENV_BUILD_HASH")
                );
                std::process::exit(0);
            }
            _ => break,
        }
    }
    let mut command: Vec<String> = raw.collect();
    if let Some(run_id) = build_run {
        if command.is_empty() {
            command.push("upgrade".into());
        }
        if command[0] != "upgrade" {
            return Err(err(
                2,
                "--build can only be used to select an upgrade build",
            ));
        }
        command.splice(1..1, ["--build".to_owned(), run_id]);
    }
    if command.is_empty() {
        print_help();
        std::process::exit(0);
    }
    if command[0] != "start" {
        command.retain(|value| {
            if value == "--json" {
                json = true;
                false
            } else if value == "--quiet" {
                quiet = true;
                false
            } else {
                true
            }
        });
    }
    if matches!(
        command[0].as_str(),
        "apply" | "doctor" | "workspace" | "config"
    ) {
        command.retain(|value| match value.as_str() {
            "--gui" => {
                gui = true;
                false
            }
            "--console" => {
                console = true;
                false
            }
            _ => true,
        });
    } else if gui || console {
        return Err(err(2, "--gui and --console select the progress display for apply, doctor, workspace, or apply from config"));
    }
    let progress_mode = match (gui, console) {
        (true, true) => return Err(err(2, "Use either --gui or --console")),
        (true, false) => ProgressMode::Gui,
        (false, true) => ProgressMode::Console,
        (false, false) => ProgressMode::default(),
    };
    Ok(Args {
        json,
        quiet,
        progress_mode,
        command,
    })
}

use presentation::emit;

fn cwd() -> Result<PathBuf> {
    std::env::current_dir().map_err(|e| err(10, format!("Cannot read current directory: {e}")))
}

fn selected() -> Result<workspace::Workspace> {
    workspace::discover(&cwd()?)
}

mod commands;
mod presentation;
mod progress;

fn run(args: &Args) -> Result<i32> {
    match args.command[0].as_str() {
        "config" => commands::config::run(args),
        "apply" => commands::apply::run(args),
        "upgrade" => commands::upgrade::run(args),
        "start" => commands::start::run(args),
        "doctor" => commands::doctor::run(args),
        "workspace" => commands::workspace::run(args),
        "_profile-hook" if args.command.len() >= 2 => {
            agentenv::profiles::execute(&args.command[1], &args.command[2..])
        }
        cmd => Err(err(
            2,
            format!("Unknown command '{cmd}'. Run 'agentenv --help' to see available commands."),
        )),
    }
}

pub fn main() {
    let args = match parse() {
        Ok(args) => args,
        Err(error) => {
            let json_mode = std::env::args().any(|arg| arg == "--json");
            presentation::error(&error, None, json_mode);
            std::process::exit(error.code);
        }
    };
    match run(&args) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            presentation::error(&error, args.command.first().map(String::as_str), args.json);
            std::process::exit(error.code);
        }
    }
}
