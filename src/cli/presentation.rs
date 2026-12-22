use super::Args;
use agentenv::console::format::{self, Tone};
use agentenv::AppError;
use ratatui::text::Span;
use serde_json::{json, Value};
use std::io::{self, IsTerminal};

const OUTPUT_SCHEMA_VERSION: &str = "2.0.0";

fn redact_json(value: &mut Value) {
    match value {
        Value::String(text) => *text = agentenv::git_url::redact(text),
        Value::Array(values) => values.iter_mut().for_each(redact_json),
        Value::Object(fields) => {
            for value in fields.values_mut() {
                redact_json(value);
            }
        }
        _ => {}
    }
}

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

pub(super) fn banner_text(operation: &str, stderr: bool) -> String {
    let paint = |text: &str, tone| format::paint(text, tone, stderr);
    let version = concat!("  ·  version: ", env!("CARGO_PKG_VERSION"));
    let width = report_width(stderr);
    let operation_width = Span::raw(operation).width();
    let left_width = Span::raw(">_ │  agentenv").width();
    let (left, gap) = if left_width + Span::raw(version).width() + operation_width < width {
        (
            format!(
                "{} {}  {}{}",
                paint(">_", Tone::Brand),
                paint("│", Tone::Muted),
                paint("agentenv", Tone::Strong),
                paint(version, Tone::Muted),
            ),
            width - left_width - Span::raw(version).width() - operation_width,
        )
    } else if left_width + operation_width < width {
        (
            format!(
                "{} {}  {}",
                paint(">_", Tone::Brand),
                paint("│", Tone::Muted),
                paint("agentenv", Tone::Strong),
            ),
            width - left_width - operation_width,
        )
    } else {
        return format!(
            "{} {}\n{}\n{}\n\n",
            paint(">_", Tone::Brand),
            paint("agentenv", Tone::Strong),
            paint(operation, Tone::Info),
            report_rule(stderr),
        );
    };
    format!(
        "{left}{}{}\n{}\n\n",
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
    let title_tone = if steps.iter().any(|(_, ok)| !ok) {
        Tone::Error
    } else {
        Tone::Strong
    };
    output.push_str(&render_summary(title, fields, stderr, title_tone));
    agentenv::git_url::redact(&output)
}

pub(super) fn render_summary(
    title: &str,
    fields: &[(String, String)],
    stderr: bool,
    tone: Tone,
) -> String {
    let paint = |text: &str, tone| format::paint(text, tone, stderr);
    let mut output = format!("\n{}\n\n  {}\n\n", report_rule(stderr), paint(title, tone));
    for (label, value) in fields {
        output.push_str(&format!(
            "  {} {}\n",
            paint(&format!("{label:<11}"), Tone::Muted),
            value
        ));
    }
    output.push('\n');
    agentenv::git_url::redact(&output)
}

fn field(label: &str, value: impl ToString) -> (String, String) {
    (label.into(), value.to_string())
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

pub(super) fn emit(args: &Args, command: &str, data: Value, code: i32) {
    emit_process(args, command, data, code, false);
}

pub(super) fn emit_process(args: &Args, command: &str, data: Value, code: i32, streamed: bool) {
    if args.json {
        let mut result =
            json!({"schemaVersion": OUTPUT_SCHEMA_VERSION, "command": command, "exitCode": code});
        result
            .as_object_mut()
            .expect("object")
            .extend(data.as_object().expect("object").clone());
        redact_json(&mut result);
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
    let process_report =
        |operation: &str, steps: &[(&str, bool)], details: &[String], title: &str, fields: &[_]| {
            if streamed {
                print!(
                    "{}",
                    render_summary(
                        title,
                        fields,
                        false,
                        if code == 0 { Tone::Strong } else { Tone::Error }
                    )
                );
            } else {
                report(operation, steps, details, title, fields, false);
            }
        };
    match command {
        "config" => {
            let mut fields = vec![];
            if let Some(project) = string(&data["project"]) {
                fields.push(field("Project", project));
            }
            if let Some(directory) = string(&data["directory"]) {
                fields.push(field(
                    "Manifest",
                    agentenv::config::project_manifest(std::path::Path::new(&directory)).display(),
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
            process_report(
                if preview { "PREVIEW" } else { "APPLY" },
                steps,
                &changes,
                if preview {
                    "Apply preview"
                } else {
                    "Apply complete"
                },
                &fields,
            );
        }
        "workspace cleanup" => {
            let preview = data["dryRun"].as_bool() == Some(true);
            let fields = vec![field(
                if preview { "Candidates" } else { "Removed" },
                changes.len(),
            )];
            process_report(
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
            );
        }
        "doctor" => doctor(&data, process_report),
        _ => {
            let mut data = data;
            redact_json(&mut data);
            println!(
                "{}",
                serde_json::to_string_pretty(&data).expect("serialize output")
            );
        }
    }
}

fn doctor(
    data: &Value,
    report: impl FnOnce(&str, &[(&str, bool)], &[String], &str, &[(String, String)]),
) {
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
                    "{} passed · {failed} failed · {} skipped · {} info",
                    count("PASS"),
                    count("SKIP"),
                    count("INFO")
                ),
            ),
        ],
    );
    print!("{}", doctor_findings_summary(checks));
}

fn doctor_findings_summary(checks: &[Value]) -> String {
    let mut output = format!(
        "  {}\n",
        format::paint("Findings summary", Tone::Strong, false)
    );
    let mut found = false;
    for (status, marker, tone) in [
        ("FAIL", "[ERROR]", Tone::Error),
        ("INFO", "[INFO] ", Tone::Info),
    ] {
        for check in checks
            .iter()
            .filter(|check| check["status"].as_str() == Some(status))
        {
            found = true;
            let id = check["id"].as_str().unwrap_or("?");
            let mut lines = check["message"]
                .as_str()
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty());
            let message = lines.next().unwrap_or_default();
            let continuation = if lines.next().is_some() {
                " … (details above)"
            } else {
                ""
            };
            output.push_str(&format!(
                "  {} {id} · {message}{continuation}\n",
                format::paint(marker, tone, false)
            ));
        }
    }
    if !found {
        output.push_str("  No errors or informational findings.\n");
    }
    output.push('\n');
    agentenv::git_url::redact(&output)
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
        redact_json(&mut result);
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
    fields.extend(
        format::error_context_fields(error)
            .into_iter()
            .map(|(label, value)| field(label, value)),
    );
    report(
        operation,
        &[("Operation failed", false)],
        &[],
        format::error_title(error, command),
        &fields,
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_summary_lists_failures_and_info_compactly() {
        let checks = [
            json!({"status": "INFO", "id": "doctor.codex", "message": "Native doctor completed.\nLong report"}),
            json!({"status": "PASS", "id": "passing", "message": "ok"}),
            json!({"status": "SKIP", "id": "skipped", "message": "unavailable"}),
            json!({"status": "FAIL", "id": "copy.AGENTS.md", "message": "Run agentenv apply."}),
            json!({"status": "INFO", "id": "source", "message": "See https://user:secret@example.com/path"}),
        ];
        let summary = doctor_findings_summary(&checks);
        assert!(summary.find("copy.AGENTS.md").unwrap() < summary.find("doctor.codex").unwrap());
        assert!(summary.contains("Run agentenv apply."));
        assert!(summary.contains("Native doctor completed. … (details above)"));
        assert!(summary.contains("source"));
        assert!(!summary.contains("Long report"));
        assert!(!summary.contains("passing"));
        assert!(!summary.contains("skipped"));
        assert!(!summary.contains("secret"));
    }

    #[test]
    fn doctor_summary_reports_no_findings() {
        let summary =
            doctor_findings_summary(&[json!({"status": "PASS"}), json!({"status": "SKIP"})]);
        assert!(summary.contains("No errors or informational findings."));
    }
}
