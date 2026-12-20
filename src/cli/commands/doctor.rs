use super::super::*;

pub(crate) fn run(args: &Args) -> Result<i32> {
    if args.command.len() != 1 {
        return Err(err(2, "Usage: agentenv doctor"));
    }
    let workspace = selected()?;
    let mut progress = if !args.json && !args.quiet {
        console::tui::Progress::start_with_config(
            "DOCTOR",
            &workspace.project_id,
            &console::tui::config_id(&workspace.config_root, Some(&workspace.project_id)),
            &[
                "Validate project configuration",
                "Check repository and workspace state",
                "Resolve profiles and skills",
                "Compare managed files and links",
                "Check native agent registrations",
                "Summarize findings",
            ],
        )?
    } else {
        None
    };
    let mut stage = 0usize;
    let (checks, code) = workspace::doctor_with_progress(&workspace, &mut |message| {
        if let Some(view) = &mut progress {
            if stage > 0 {
                view.advance()?;
            }
            view.note(message)?;
        }
        stage += 1;
        Ok(())
    })?;
    if let Some(view) = &mut progress {
        let failed = checks.iter().filter(|c| c.status == "FAIL").count();
        for check in checks
            .iter()
            .filter(|check| check.status == "FAIL" || check.id.starts_with("marketplace.agentenv."))
        {
            view.note(format!("{} {} · {}", check.status, check.id, check.message))?;
        }
        let status = if failed == 0 {
            format!("{} checks · all passed", checks.len())
        } else {
            format!("{} checks · {} failed", checks.len(), failed)
        };
        view.note(status.clone())?;
        view.finish_and_wait(status)?;
    }
    drop(progress);
    emit(
        args,
        "doctor",
        json!({"workspace": workspace.project_id,
                "status": if code == 0 { "valid" } else { "drift" }, "checks": checks}),
        code,
    );
    Ok(code)
}
