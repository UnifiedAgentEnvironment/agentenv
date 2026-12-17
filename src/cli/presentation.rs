use super::Args;
use agentenv::console::format::{self, Tone};
use agentenv::AppError;
use serde_json::{json, Value};
use std::io::{self, IsTerminal};

const OUTPUT_SCHEMA_VERSION: &str = "2.0.0";

fn report_width(stderr: bool) -> usize {
    let terminal = if stderr {
        io::stderr().is_terminal()
    } else {
        io::stdout().is_terminal()
    };
    terminal
        .then(crossterm::terminal::size)
        .and_then(Result::ok)
        .map(|(width, _)| width as usize)
        .or_else(|| std::env::var("COLUMNS").ok()?.parse().ok())
        .filter(|width| *width > 0)
        .unwrap_or(80)
}

fn report_rule(stderr: bool) -> String {
    format::paint(&"─".repeat(report_width(stderr)), Tone::Brand, stderr)
}

fn banner_text(operation: &str, stderr: bool) -> String {
    let paint = |text: &str, tone| format::paint(text, tone, stderr);
    let version = concat!("  ·  version: ", env!("CARGO_PKG_VERSION"));
    let left_width = ">_ │  agentenv".chars().count() + version.chars().count();
    let gap = report_width(stderr).saturating_sub(left_width + operation.chars().count());
    format!(
        "{} {}  {}{}{}{}\n{}\n\n",
        paint(">_", Tone::Brand),
        paint("│", Tone::Muted),
        paint("agentenv", Tone::Strong),
        paint(version, Tone::Muted),
        " ".repeat(gap),
        paint(operation, Tone::Info),
        report_rule(stderr),
    )
}

pub(super) fn banner(operation: &str) {
    print!("{}", banner_text(operation, false));
}

/// Render a complete report after leaving the alternate screen. Shell commands
/// use stderr so stdout remains safe to evaluate.
pub(super) fn report(
    operation: &str,
    steps: &[(&str, bool)],
    details: &[String],
    title: &str,
    fields: &[(String, String)],
    stderr: bool,
) {
    let output = render_report(operation, steps, details, title, fields, stderr);
    if stderr {
        eprint!("{output}");
    } else {
        print!("{output}");
    }
}

pub(super) fn render_report(
    operation: &str,
    steps: &[(&str, bool)],
    details: &[String],
    title: &str,
    fields: &[(String, String)],
    stderr: bool,
) -> String {
    let paint = |text: &str, tone| format::paint(text, tone, stderr);
    let mut output = banner_text(operation, stderr);
    for (step, ok) in steps {
        let marker = if *ok {
            paint("✓", Tone::Brand)
        } else {
            paint("✗", Tone::Error)
        };
        output.push_str(&format!("  {marker}  {step}\n"));
    }
    if !details.is_empty() {
        output.push_str(&format!("\n  {}\n", paint("Details", Tone::Muted)));
        for detail in details {
            output.push_str(&format!("     {detail}\n"));
        }
    }
    output.push_str(&format!("\n{}\n\n", report_rule(stderr)));
    let title_tone = if steps.iter().any(|(_, ok)| !ok) {
        Tone::Error
    } else {
        Tone::Strong
    };
    output.push_str(&format!("  {}\n\n", paint(title, title_tone)));
    for (label, value) in fields {
        output.push_str(&format!(
            "  {} {}\n",
            paint(&format!("{label:<11}"), Tone::Muted),
            value
        ));
    }
    output.push('\n');
    output
}

fn field(label: &str, value: impl ToString) -> (String, String) {
    (label.into(), value.to_string())
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

pub(super) fn emit(args: &Args, command: &str, data: Value, code: i32) {
    if args.json {
        let mut result =
            json!({"schemaVersion": OUTPUT_SCHEMA_VERSION, "command": command, "exitCode": code});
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
    let changes = data["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(string)
        .collect::<Vec<_>>();
    match command {
        "config" => {
            let mut fields = vec![];
            if let Some(project) = string(&data["project"]) {
                fields.push(field("Project", project));
            }
            if let Some(directory) = string(&data["directory"]) {
                fields.push(field(
                    "Manifest",
                    std::path::Path::new(&directory)
                        .join(agentenv::config::PROJECT_MANIFEST)
                        .display(),
                ));
            }
            report(
                "CONFIG",
                &[
                    ("Validated configuration", true),
                    ("Saved project manifest", true),
                ],
                &[],
                "Configuration saved",
                &fields,
                false,
            );
        }
        "apply" => {
            let preview = data["dryRun"].as_bool() == Some(true);
            let mut fields = vec![];
            if let Some(project) = string(&data["workspace"]) {
                fields.push(field("Project", project));
            }
            if let Some(target) = string(&data["target"]) {
                fields.push(field("Target", target));
            }
            fields.push(field(
                if preview { "Planned" } else { "Changes" },
                changes.len(),
            ));
            let steps: &[(&str, bool)] = if preview {
                &[
                    ("Validated configuration", true),
                    ("Calculated planned changes", true),
                ]
            } else {
                &[
                    ("Prepared repository", true),
                    ("Reconciled project configuration", true),
                    ("Verified workspace", true),
                ]
            };
            report(
                if preview { "PREVIEW" } else { "APPLY" },
                steps,
                &changes,
                if preview {
                    "Apply preview"
                } else {
                    "Apply complete"
                },
                &fields,
                false,
            );
        }
        "workspace cleanup" => {
            let preview = data["dryRun"].as_bool() == Some(true);
            let fields = vec![field(
                if preview { "Candidates" } else { "Removed" },
                changes.len(),
            )];
            report(
                "CLEANUP",
                &[
                    ("Scanned workspace registrations", true),
                    ("Identified stale registrations", true),
                    (
                        if preview {
                            "Prepared cleanup preview"
                        } else {
                            "Removed stale registrations"
                        },
                        true,
                    ),
                ],
                &changes,
                if preview {
                    "Cleanup preview"
                } else {
                    "Cleanup complete"
                },
                &fields,
                false,
            );
        }
        "doctor" => doctor(&data),
        _ => println!(
            "{}",
            serde_json::to_string_pretty(&data).expect("serialize output")
        ),
    }
}

fn doctor(data: &Value) {
    let checks = data["checks"].as_array().expect("checks");
    let count = |status| {
        checks
            .iter()
            .filter(|check| check["status"].as_str() == Some(status))
            .count()
    };
    let failed = count("FAIL");
    let details = checks
        .iter()
        .filter(|check| check["status"].as_str() != Some("PASS"))
        .map(|check| {
            format!(
                "{} · {} · {}",
                check["status"].as_str().unwrap_or("?"),
                check["id"].as_str().unwrap_or("?"),
                check["message"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>();
    report(
        "DOCTOR",
        &[
            ("Validated project configuration", true),
            ("Checked managed files and agent state", true),
            ("Completed diagnostics", true),
        ],
        &details,
        if failed == 0 {
            "Workspace healthy"
        } else {
            "Workspace needs attention"
        },
        &[
            field("Project", data["workspace"].as_str().unwrap_or("unknown")),
            field(
                "Checks",
                format!(
                    "{} passed · {failed} failed · {} skipped",
                    count("PASS"),
                    count("SKIP")
                ),
            ),
        ],
        false,
    );
}

pub(super) fn error(error: &AppError, command: Option<&str>, json_mode: bool) {
    if json_mode {
        let mut result = json!({
            "schemaVersion": OUTPUT_SCHEMA_VERSION, "command": command, "exitCode": error.code,
            "status": "error", "message": error.message, "title": format::error_title(error, command),
        });
        if let Some(context) = &error.context {
            result.as_object_mut().expect("object").insert(
                "context".into(),
                serde_json::to_value(context).expect("serialize error context"),
            );
        }
        println!("{result}");
        return;
    }
    let operation = match command {
        Some("config") => "CONFIG",
        Some("apply") => "APPLY",
        Some("doctor") => "DOCTOR",
        Some("workspace") => "WORKSPACE",
        Some("start") => "START",
        Some("upgrade") => "UPGRADE",
        _ => "AGENTENV",
    };
    let mut fields = vec![field("Reason", &error.message)];
    if let Some(context) = &error.context {
        if let Some(file) = &context.file {
            fields.push(field(
                "Location",
                match context.line {
                    Some(line) => format!("{}:{line}", file.display()),
                    None => file.display().to_string(),
                },
            ));
        }
        for (label, value) in [
            ("Field", &context.field),
            ("Expected", &context.expected),
            ("Found", &context.found),
            ("Next", &context.help),
        ] {
            if let Some(value) = value {
                fields.push(field(label, value));
            }
        }
    }
    report(
        operation,
        &[("Operation failed", false)],
        &[],
        format::error_title(error, command),
        &fields,
        true,
    );
}
