pub mod command_rules;
pub mod config;
pub mod console;
pub mod git_url;
mod hook_settings;
pub mod mcp;
mod placeholders;
pub mod profiles;
pub mod progress;
pub mod project;
pub mod runtime;
pub mod sources;
pub mod ui;
pub mod workspace;

use serde::Serialize;
use std::fmt;
use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, AppError>;

#[derive(Debug)]
pub struct AppError {
    pub code: i32,
    pub message: String,
    pub title: Option<String>,
    pub context: Option<Box<ErrorContext>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ErrorContext {
    pub file: Option<PathBuf>,
    pub line: Option<usize>,
    pub field: Option<String>,
    pub expected: Option<String>,
    pub found: Option<String>,
    pub help: Option<String>,
}

impl AppError {
    pub fn titled(mut self, title: impl Into<String>) -> Self {
        self.title = Some(git_url::redact(&title.into()));
        self
    }

    pub fn with_context(mut self, mut context: ErrorContext) -> Self {
        for value in [
            &mut context.field,
            &mut context.expected,
            &mut context.found,
            &mut context.help,
        ]
        .into_iter()
        .flatten()
        {
            *value = git_url::redact(value);
        }
        self.context = Some(Box::new(context));
        self
    }
}
impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for AppError {}

pub fn err(code: i32, message: impl Into<String>) -> AppError {
    AppError {
        code,
        message: git_url::redact(&message.into()),
        title: None,
        context: None,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: String,
    pub status: String,
    pub mandatory: bool,
    pub message: String,
    #[serde(skip)]
    pub phase: Option<&'static str>,
    #[serde(skip)]
    pub task: Option<String>,
}
impl Check {
    pub fn in_phase(mut self, phase: &'static str) -> Self {
        self.phase = Some(phase);
        self
    }
    pub fn new(id: impl Into<String>, passed: bool, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            status: if passed { "PASS" } else { "FAIL" }.into(),
            mandatory: true,
            message: git_url::redact(&message.into()),
            phase: None,
            task: None,
        }
    }
    pub fn fail(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(id, false, message)
    }
    pub fn info(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            status: "INFO".into(),
            mandatory: false,
            message: git_url::redact(&message.into()),
            phase: None,
            task: None,
        }
    }
    pub fn skip(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            status: "SKIP".into(),
            mandatory: false,
            message: git_url::redact(&message.into()),
            phase: None,
            task: None,
        }
    }
}

pub fn home() -> Result<PathBuf> {
    std::env::var_os("AGENTENV_USER_HOME")
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .ok_or_else(|| err(1, "Cannot determine user home directory"))
}

pub fn find_executable(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    #[cfg(windows)]
    let extensions: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or(".EXE;.CMD;.BAT".into())
        .split(';')
        .map(str::to_string)
        .collect();
    for directory in std::env::split_paths(&path) {
        #[cfg(windows)]
        {
            for extension in &extensions {
                let candidate = directory.join(format!("{name}{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let candidate = directory.join(name);
            if let Ok(metadata) = candidate.metadata() {
                if metadata.is_file() && metadata.permissions().mode() & 0o111 != 0 {
                    return Some(candidate);
                }
            }
        }
    }
    None
}
