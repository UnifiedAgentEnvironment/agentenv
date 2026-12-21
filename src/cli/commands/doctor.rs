use super::super::progress::Progress;
use super::super::*;

pub(crate) fn run(args: &Args) -> Result<i32> {
    if args.command.len() != 1 {
        return Err(err(2, "Usage: agentenv doctor"));
    }
    let workspace = selected()?;
    let mut progress = Progress::start(
        args,
        "DOCTOR",
        &workspace.project_id,
        Some(&console::tui::config_id(
            &workspace.config_root,
            Some(&workspace.project_id),
        )),
        &workspace::DOCTOR_PHASES,
        false,
    )?;
    let result = workspace::doctor_reporting(&workspace, &mut |update| {
        if let Some(view) = &mut progress {
            view.report(update)?;
        }
        Ok(())
    });
    let (checks, code) = Progress::show_error(progress.as_mut(), result)?;
    if let Some(view) = &mut progress {
        let failed = checks.iter().filter(|c| c.status == "FAIL").count();
        let streamed = view.streamed();
        for check in checks.iter().filter(|check| {
            check.status == "FAIL"
                || check.status == "INFO"
                || (streamed && check.status == "SKIP")
                || check.id.starts_with("marketplace.agentenv.")
        }) {
            if check.status == "FAIL" {
                view.failed_check(check)?;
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
            view.finish(status)?;
        } else {
            view.fail(status)?;
        }
    }
    let streamed = progress.as_ref().is_some_and(Progress::streamed);
    drop(progress);
    presentation::emit_process(
        args,
        "doctor",
        json!({"workspace": workspace.project_id,
                "status": if code == 0 { "valid" } else { "drift" }, "checks": checks}),
        code,
        streamed,
    );
    Ok(code)
}
