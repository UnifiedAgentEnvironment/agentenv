use super::super::*;
use super::workspace_selector;

pub(crate) fn run(args: &Args) -> Result<i32> {
    let agent = args.command.get(1).ok_or_else(|| {
        err(
            2,
            "Usage: agentenv start <codex|claude> [native arguments...]",
        )
    })?;
    let entries = workspace_selector::loadable()?;
    let workspace = match std::env::var("AGENTENV_WORKSPACE_ID") {
        Ok(id) => entries
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| err(10, format!("Loaded workspace {id} is not available. Run 'agentenv workspace' to choose another workspace.")))?,
        Err(_) => {
            if args.json {
                return Err(err(2, "No workspace is loaded. Select one with 'agentenv workspace' before using --json start."));
            }
            let Some(index) = workspace_selector::pick(&entries, None)? else {
                return Err(err(2, "Workspace selection cancelled."));
            };
            entries[index].clone()
        }
    };
    let root = workspace.target_root.as_ref().expect("loadable checkout");
    let invocation = cwd()?;
    runtime::launch_with_report(
        agent,
        &args.command[2..],
        root,
        &invocation,
        Some(&workspace),
        false,
        || {
            if !args.quiet && !args.json {
                super::super::presentation::report(
                    "START",
                    &[
                        ("Resolved workspace", true),
                        ("Prepared agent environment", true),
                        ("Launching native agent", true),
                    ],
                    &[],
                    "Agent session",
                    &[
                        ("Project".into(), workspace.project_id.clone()),
                        ("Agent".into(), agent.clone()),
                        ("Directory".into(), root.display().to_string()),
                    ],
                    true,
                );
            }
        },
    )
}
