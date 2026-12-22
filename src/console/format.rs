use crate::AppError;
use std::io::{self, IsTerminal};

#[derive(Clone, Copy)]
pub enum Tone {
    Heading,
    Info,
    Success,
    Warning,
    Error,
    Muted,
    Brand,
    Badge,
    Strong,
    Bold,
    LightGray,
}

fn color_enabled(stderr: bool) -> bool {
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    if std::env::var_os("CLICOLOR_FORCE").is_some_and(|value| value != "0") {
        return true;
    }
    if std::env::var("TERM").is_ok_and(|value| value == "dumb") {
        return false;
    }
    if stderr {
        io::stderr().is_terminal()
    } else {
        io::stdout().is_terminal()
    }
}

pub fn paint(value: &str, tone: Tone, stderr: bool) -> String {
    let value = crate::git_url::redact(value);
    if !color_enabled(stderr) {
        return value;
    }
    let code = match tone {
        Tone::Heading => "1;36",
        Tone::Info => "38;2;45;168;179",
        Tone::Success => "1;32",
        Tone::Warning => "1;33",
        Tone::Error => "1;31",
        Tone::Muted => "2",
        Tone::Brand => "1;38;2;163;230;53",
        Tone::Badge => "1;38;2;45;168;179",
        Tone::Strong => "1;37",
        Tone::Bold => "1",
        Tone::LightGray => "38;5;250",
    };
    format!("\x1b[{code}m{value}\x1b[0m")
}

pub fn heading(value: &str) {
    println!("\n{}", paint(value, Tone::Heading, false));
}

pub fn info(value: impl AsRef<str>) {
    if super::tui::active() {
        return;
    }
    eprintln!(
        "  {} {}",
        paint("›", Tone::Info, true),
        crate::git_url::redact(value.as_ref())
    );
}

pub fn success(value: impl AsRef<str>) {
    println!(
        "  {} {}",
        paint("✓", Tone::Success, false),
        crate::git_url::redact(value.as_ref())
    );
}

pub fn warning(value: impl AsRef<str>) {
    println!(
        "  {} {}",
        paint("!", Tone::Warning, false),
        crate::git_url::redact(value.as_ref())
    );
}

pub fn prompt(value: &str) -> String {
    paint(value, Tone::Heading, false)
}

pub fn labeled(label: &str, value: &str, stderr: bool) {
    let value = crate::git_url::redact(value);
    let label = paint(&format!("{label:<10}"), Tone::Muted, stderr);
    if stderr {
        eprintln!("  {label} {value}");
    } else {
        println!("  {label} {value}");
    }
}

pub fn error_title<'a>(error: &'a AppError, command: Option<&str>) -> &'a str {
    error.title.as_deref().unwrap_or(match command {
        Some("start") => "Agent start error",
        Some("doctor") => "Workspace diagnostics error",
        Some("workspace") => "Workspace error",
        _ if error.code == 2 => "Command usage error",
        _ => "AgentEnv error",
    })
}

pub fn error_context_fields(error: &AppError) -> Vec<(&'static str, String)> {
    let Some(context) = &error.context else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    if let Some(file) = &context.file {
        let location = match context.line {
            Some(line) => format!("{}:{line}", file.display()),
            None => file.display().to_string(),
        };
        fields.push(("Location", location));
    }
    fields.extend(
        [
            ("Field", &context.field),
            ("Expected", &context.expected),
            ("Found", &context.found),
            ("Next", &context.help),
        ]
        .into_iter()
        .filter_map(|(label, value)| value.as_ref().map(|value| (label, value.clone()))),
    );
    fields
}

pub fn render_error(error: &AppError, command: Option<&str>) {
    let title = error_title(error, command);
    eprintln!("{}", paint(title, Tone::Error, true));
    eprintln!();
    for (index, line) in error.message.lines().enumerate() {
        if index == 0 {
            labeled("Details", line, true);
        } else {
            eprintln!("             {line}");
        }
    }
    if let Some(context) = &error.context {
        eprintln!();
        if let Some(file) = &context.file {
            let location = match context.line {
                Some(line) => format!("{}:{line}", file.display()),
                None => file.display().to_string(),
            };
            labeled("Location", &location, true);
        }
        if let Some(field) = &context.field {
            labeled("Field", field, true);
        }
        if let Some(expected) = &context.expected {
            labeled("Expected", expected, true);
        }
        if let Some(found) = &context.found {
            labeled("Found", found, true);
        }
        if let Some(help) = &context.help {
            labeled("Fix", help, true);
        }
    }
    eprintln!();
}
