use super::home::agent_home;
use crate::{config::Config, Check};
use std::path::Path;
use std::process::{Command, Stdio};

/// Include the native diagnostic report as information for the workspace doctor.
pub(crate) fn agent_doctor(
    native: &str,
    executable: &Path,
    target: &Path,
    config: &Config,
) -> Check {
    let home = agent_home(native, &config.root);
    let mut command = Command::new(executable);
    command
        .arg("doctor")
        .current_dir(target)
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null());
    if native == "codex" {
        command.env("CODEX_HOME", home);
    } else {
        command
            .env("CLAUDE_CONFIG_DIR", home)
            .env("ENABLE_CLAUDEAI_MCP_SERVERS", "false")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    let message = match command.output() {
        Ok(output) => {
            let mut report = vec![format!(
                "Native {native} doctor exited with {}.",
                output.status
            )];
            for (label, bytes) in [("stdout", output.stdout), ("stderr", output.stderr)] {
                let text = String::from_utf8_lossy(&bytes);
                let text = text.trim();
                if !text.is_empty() {
                    report.push(format!("{label}:\n{text}"));
                }
            }
            report.join("\n")
        }
        Err(error) => format!("Cannot run native {native} doctor: {error}"),
    };
    Check::info(format!("doctor.{native}"), message)
}
