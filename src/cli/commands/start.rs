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
            let Some(index) = workspace_selector::pick(&entries)? else {
                return Err(err(2, "Workspace selection cancelled."));
            };
            entries[index].clone()
        }
    };
    let root = workspace.target_root.as_ref().expect("loadable checkout");
    let invocation = cwd()?;
    detail(
        args,
        format!(
            "Starting in workspace '{}' at {}",
            workspace.project_id,
            root.display()
        ),
    );
    runtime::launch(
        agent,
        &args.command[2..],
        root,
        &invocation,
        Some(&workspace),
        !args.quiet && !args.json,
    )
}
