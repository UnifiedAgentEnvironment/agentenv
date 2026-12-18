use agentenv::{config, console, workspace, workspace::Workspace, Result};
use crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Direction, Layout};

pub(super) fn loadable() -> Result<Vec<Workspace>> {
    let mut entries = workspace::list()?
        .into_iter()
        .filter(|entry| entry.target_root.is_some())
        .filter(|entry| {
            workspace::path_status(entry)
                .is_ok_and(|status| status.private_exists && status.checkout_exists == Some(true))
        })
        .collect::<Vec<_>>();
    let current_id = std::env::var("AGENTENV_WORKSPACE_ID").ok();
    let current_dir = std::env::current_dir()
        .ok()
        .and_then(|path| config::canonical(&path).ok());
    entries.sort_by_key(|entry| {
        let current = current_id.as_deref() == Some(&entry.id)
            || (current_id.is_none()
                && current_dir.as_ref().is_some_and(|path| {
                    path.starts_with(&entry.config_root)
                        || entry
                            .target_root
                            .as_ref()
                            .is_some_and(|root| path.starts_with(root))
                }));
        (
            !current,
            entry.project_id.to_lowercase(),
            entry.config_root.clone(),
        )
    });
    Ok(entries)
}

pub(super) fn pick(entries: &[Workspace]) -> Result<Option<usize>> {
    let mut tui = console::tui::Tui::new()?;
    let mut cursor = 0usize;
    loop {
        let rows = entries
            .iter()
            .map(|entry| entry.project_id.clone())
            .collect::<Vec<_>>();
        let selected = entries.get(cursor);
        let declared = selected.and_then(|entry| config::load(&entry.config_root).ok());
        let fields = selected.map(|selected| {
            vec![
                ("ID".into(), selected.project_id.clone()),
                (
                    "Name".into(),
                    declared
                        .as_ref()
                        .map(|config| config.manifest.name.clone())
                        .unwrap_or_else(|| "Unavailable".into()),
                ),
                (
                    "Config directory".into(),
                    selected.config_root.display().to_string(),
                ),
                ("Repository".into(), selected.repository_source.clone()),
                (
                    "Target directory".into(),
                    selected
                        .target_root
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                ),
                (
                    "Agents".into(),
                    declared
                        .as_ref()
                        .map(|c| c.manifest.agents.join(", "))
                        .unwrap_or_else(|| "Unavailable".into()),
                ),
                (
                    "Specification".into(),
                    declared
                        .as_ref()
                        .map(|c| match c.manifest.project.specification.system {
                            config::SpecSystem::Openspec => "openspec",
                            config::SpecSystem::Speckit => "speckit",
                        })
                        .unwrap_or("Unavailable")
                        .into(),
                ),
                (
                    "Project paths".into(),
                    selected.project_roots.len().saturating_sub(1).to_string(),
                ),
            ]
        });
        let title = selected
            .map(|entry| entry.project_id.to_uppercase())
            .unwrap_or_else(|| "WORKSPACE DETAILS".into());
        tui.draw(|frame| {
            let body = console::tui::shell(
                frame,
                "WORKSPACE LOAD",
                "SELECT WORKSPACE",
                "Which workspace do you want to load?",
                "↑↓ Navigate  ·  Enter Load  ·  F10 / Esc Exit",
                selected
                    .map(|entry| entry.project_id.as_str())
                    .unwrap_or("No workspace"),
                &format!("{} workspaces", entries.len()),
            );
            let panes = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(30),
                    Constraint::Length(1),
                    Constraint::Min(1),
                ])
                .split(body);
            let [left, right] = [panes[0], panes[2]];
            console::tui::config_list(
                frame,
                left,
                "WORKSPACES",
                &rows,
                cursor,
                true,
                console::tui::TEAL,
            );
            if let Some(fields) = &fields {
                console::tui::config_detail_table(frame, right, &title, fields);
            } else {
                console::tui::config_text(
                    frame,
                    right,
                    &title,
                    &[
                        "No loadable workspaces are registered.".into(),
                        "Run agentenv apply to set one up.".into(),
                    ],
                    console::tui::LINE,
                );
            }
        })?;
        match tui.key()?.code {
            KeyCode::Up => cursor = cursor.saturating_sub(1),
            KeyCode::Down => cursor = (cursor + 1).min(entries.len().saturating_sub(1)),
            KeyCode::Enter if !entries.is_empty() => return Ok(Some(cursor)),
            KeyCode::Esc | KeyCode::F(10) => return Ok(None),
            _ => {}
        }
    }
}
