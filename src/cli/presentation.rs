use super::Args;
use agentenv::console::format::{self, Tone};
use agentenv::AppError;
use serde_json::{json, Value};

pub(super) fn detail(args: &Args, message: impl AsRef<str>) {
    if !args.json && !args.quiet && !agentenv::console::tui::active() {
        format::info(message);
    }
}

pub(super) fn emit(args: &Args, command: &str, data: Value, code: i32) {
    if args.json {
        let mut result = json!({"schemaVersion": "1.0.0", "command": command, "exitCode": code});
        result
            .as_object_mut()
            .expect("object")
            .extend(data.as_object().expect("object").clone());
        println!(
            "{}",
            serde_json::to_string_pretty(&result).expect("serialize output")
        );
        return;
    }
    if args.quiet {
        return;
    }
    match command {
        "config" | "apply" | "workspace cleanup" => changes(command, &data),
        "doctor" => doctor(&data),
        _ => println!(
            "{}",
            serde_json::to_string_pretty(&data).expect("serialize output")
        ),
    }
}

fn changes(command: &str, data: &Value) {
    let title = match (command, data["dryRun"].as_bool()) {
        ("config", _) => "Project configuration saved",
        ("apply", Some(true)) => "Workspace apply preview",
        ("apply", _) => "Workspace apply complete",
        ("workspace cleanup", Some(true)) => "Workspace cleanup preview",
        ("workspace cleanup", _) => "Workspace cleanup complete",
        _ => "Workspace apply complete",
    };
    format::heading(title);
    if let Some(directory) = data["directory"].as_str().or(data["target"].as_str()) {
        format::labeled("Location", directory, false);
    }
    println!();
    let changes = data["changes"].as_array().expect("changes");
    if changes.is_empty() {
        format::success("Already up to date.");
    }
    for change in changes {
        let value = change.as_str().unwrap_or("");
        if value.starts_with("Would ") || value.starts_with("Skipped ") {
            format::warning(value);
        } else if let Some(next) = value.strip_prefix("Next: ") {
            println!();
            format::labeled("Next", next, false);
        } else if let Some(link) = value.strip_prefix("link ") {
            format::success(format!("Linked {link}"));
        } else if let Some(path) = value.strip_prefix("exclude ") {
            format::success(format!("Added Git exclusion {path}"));
        } else {
            format::success(value);
        }
    }
    println!();
}

fn doctor(data: &Value) {
    format::heading("Workspace diagnostics");
    format::labeled(
        "Workspace",
        data["workspace"].as_str().unwrap_or("unknown"),
        false,
    );
    println!();
    let checks = data["checks"].as_array().expect("checks");
    let mut failures = 0;
    for check in checks {
        let status = check["status"].as_str().unwrap_or("?");
        if status == "FAIL" {
            failures += 1;
        }
        let tone = match status {
            "PASS" => Tone::Success,
            "SKIP" => Tone::Warning,
            _ => Tone::Error,
        };
        println!(
            "  {}  {}",
            format::paint(status, tone, false),
            check["id"].as_str().unwrap_or("?")
        );
        if status != "PASS" {
            println!("        {}", check["message"].as_str().unwrap_or(""));
        }
    }
    println!();
    format::labeled(
        "Checks",
        &format!("{} total, {failures} failed", checks.len()),
        false,
    );
    let valid = data["status"].as_str() == Some("valid");
    let result = if valid {
        "Workspace is valid"
    } else {
        "Workspace needs attention"
    };
    println!(
        "  {}",
        format::paint(
            result,
            if valid { Tone::Success } else { Tone::Error },
            false
        )
    );
    println!();
}

pub(super) fn error(error: &AppError, command: Option<&str>, json_mode: bool) {
    if json_mode {
        let mut result = json!({
            "schemaVersion": "1.0.0",
            "command": command,
            "exitCode": error.code,
            "status": "error",
            "message": error.message,
            "title": format::error_title(error, command),
        });
        if let Some(context) = &error.context {
            result.as_object_mut().expect("object").insert(
                "context".into(),
                serde_json::to_value(context).expect("serialize error context"),
            );
        }
        println!("{result}");
    } else {
        format::render_error(error, command);
    }
}
