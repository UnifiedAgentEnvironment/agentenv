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
            &workspace::DOCTOR_PHASES,
        )?
    } else {
        None
    };
    let result = workspace::doctor_reporting(&workspace, &mut |update| {
        if let Some(view) = &mut progress {
            view.report(update)?;
        }
        Ok(())
    });
    let (checks, code) = console::tui::Progress::show_error(progress.as_mut(), result)?;
    if let Some(view) = &mut progress {
        let failed = checks.iter().filter(|c| c.status == "FAIL").count();
        for check in checks.iter().filter(|check| {
            check.status == "FAIL"
                || check.status == "INFO"
                || check.id.starts_with("marketplace.agentenv.")
        }) {
            if check.status == "FAIL" {
                view.failed_check(check);
            } else {
                view.note(format!("{} {} · {}", check.status, check.id, check.message))?;
            }
        }
        let status = if failed == 0 {
            format!("{} checks · all passed", checks.len())
        } else {
            format!("{} checks · {} failed", checks.len(), failed)
        };
        view.note(status.clone())?;
        if code == 0 {
            view.finish_and_wait(status)?;
        } else {
            view.fail_and_wait(status)?;
        }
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
