use super::tui::{self, Tui};
use crate::config::canonical;
use crate::{err, Result};
use std::path::{Path, PathBuf};

pub fn browse_private(start: &Path) -> Result<PathBuf> {
    if !tui::available() {
        return Err(err(
            2,
            "Private project selection needs a terminal. Pass PROJECT_CONFIG_DIR explicitly.",
        ));
    }
    let mut tui = Tui::new()?;
    tui.browse(
        &canonical(start)?,
        "Select the project configuration directory",
    )?
    .ok_or_else(|| err(2, "Directory selection cancelled."))
}

pub fn browse_target(private_root: &Path, _repository: &str) -> Result<PathBuf> {
    if !tui::available() {
        return Err(err(2, "Setup needs a target directory, but this terminal is not interactive. Rerun with --target /absolute/path/to/code-checkout."));
    }
    let mut tui = Tui::new()?;
    let start = canonical(private_root.parent().unwrap_or(private_root))?;
    tui.browse(&start, "Select the target directory")?
        .ok_or_else(|| err(2, "Directory selection cancelled."))
}
