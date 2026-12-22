use agentenv::{config, console, workspace, workspace::Workspace, Result};
use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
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
    let active_id = std::env::var("AGENTENV_WORKSPACE_ID").ok();
    entries.sort_by_key(|entry| {
        (
            active_id.as_deref() != Some(entry.id.as_str()),
            entry.project_id.to_lowercase(),
            entry.config_root.clone(),
        )
    });
    Ok(entries)
}

fn workspace_fields(entry: &Workspace, declared: Option<&config::Config>) -> Vec<(String, String)> {
    let Some(config) = declared else {
        return vec![
            ("ID".into(), entry.project_id.clone()),
            (
                "Config directory".into(),
                entry.config_root.display().to_string(),
            ),
            ("Project configuration".into(), "Unavailable".into()),
        ];
    };
    let manifest = &config.manifest;
    let project = &manifest.project;
    let layout = match manifest.layout {
        config::ProjectLayout::Single => "single",
        config::ProjectLayout::Dual => "dual",
    };
    let (repository_type, repository_source) = match &project.repository {
        Some(repo) => (
            match repo.source_type {
                config::MarketplaceType::Local => "local",
                config::MarketplaceType::Github => "github",
                config::MarketplaceType::Remote => "remote",
                config::MarketplaceType::Marketplace => "marketplace",
            },
            repo.source.clone(),
        ),
        None => ("local", config.root.display().to_string()),
    };
    let location = match manifest.specification_location() {
        config::SpecificationLocation::Config => "config",
        config::SpecificationLocation::Code => "code",
    };
    let target = entry.target_root.as_deref().unwrap_or(&entry.config_root);
    let specification = &project.specification;
    let resolved_spec = config.specification_root(target).join(&specification.path);
    let document = |arc42: bool| {
        let doc = project
            .documentation
            .as_ref()
            .map(|docs| if arc42 { &docs.arc42 } else { &docs.adr });
        match doc {
            Some(doc) => format!("{} / {}", doc.enabled, doc.path),
            None => "false / —".into(),
        }
    };
    let project_documentation = project
        .documentation
        .as_ref()
        .map(|doc| format!("{} / {}", doc.project.enabled, doc.project.path))
        .unwrap_or_else(|| "false / —".into());
    let standard = if !specification.enabled {
        "none"
    } else {
        match specification.system {
            config::SpecSystem::Openspec => "openspec",
            config::SpecSystem::Speckit => "spec-kit",
        }
    };
    vec![
        (
            "ID / Name".into(),
            format!("{} / {}", manifest.id, manifest.name),
        ),
        ("Version".into(), manifest.version.clone()),
        ("Project Layout".into(), layout.into()),
        (
            "Resolved Project Path".into(),
            entry.config_root.display().to_string(),
        ),
        (String::new(), String::new()),
        ("Repository Type".into(), repository_type.into()),
        ("Repository Source".into(), repository_source),
        (
            "Resolved Checkout Path".into(),
            target.display().to_string(),
        ),
        (String::new(), String::new()),
        ("Specification Location".into(), location.into()),
        (
            "Resolved Specification Path".into(),
            resolved_spec.display().to_string(),
        ),
        ("Arc42 Documentation".into(), document(true)),
        ("ADR Documentation".into(), document(false)),
        ("Project Documentation".into(), project_documentation),
        ("Spec-Driven Standard".into(), standard.into()),
        (String::new(), String::new()),
        ("Activated Agents".into(), manifest.agents.join(", ")),
        (
            "Configured Paths".into(),
            project
                .paths
                .iter()
                .map(|path| path.path.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ),
    ]
}

pub(super) fn pick(entries: &[Workspace], initial: Option<usize>) -> Result<Option<usize>> {
    let mut tui = console::tui::Tui::new()?;
    let mut cursor = initial.unwrap_or(0).min(entries.len().saturating_sub(1));
    let active_id = std::env::var("AGENTENV_WORKSPACE_ID").ok();
    // Read each local manifest once while opening the selector.
    let declared: Vec<_> = entries
        .iter()
        .map(|entry| config::load(&entry.config_root).ok())
        .collect();
    let rows: Vec<_> = entries
        .iter()
        .zip(&declared)
        .map(|(entry, config)| {
            (
                config
                    .as_ref()
                    .map(|c| c.manifest.name.clone())
                    .unwrap_or_else(|| entry.project_id.clone()),
                entry.project_id.clone(),
                active_id.as_deref() == Some(entry.id.as_str()),
            )
        })
        .collect();
    let mut offset = 0usize;
    loop {
        let selected = entries.get(cursor);
        let fields = selected.map(|entry| workspace_fields(entry, declared[cursor].as_ref()));
        let mut max_offset = 0;
        tui.draw(|frame| {
            let body = console::tui::config_shell(
                frame,
                "WORKSPACE LOAD",
                "↑↓ Navigate  ·  PgUp/PgDn Scroll  ·  Enter Select  ·  Esc Exit",
                "",
                "",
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
            console::tui::config_workspace_list(frame, panes[0], &rows, cursor);
            if let Some(fields) = &fields {
                max_offset = console::tui::config_scrolled_details(
                    frame,
                    panes[2],
                    "WORKSPACE INFORMATION",
                    fields,
                    offset,
                );
            } else {
                console::tui::config_text(
                    frame,
                    panes[2],
                    "WORKSPACE INFORMATION",
                    &[
                        "No loadable workspaces are registered.".into(),
                        "Run agentenv apply to set one up.".into(),
                    ],
                    console::tui::LINE,
                );
            }
        })?;
        offset = offset.min(max_offset);
        let key = tui.key()?;
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Up if key.modifiers.contains(KeyModifiers::SHIFT) => {
                offset = offset.saturating_sub(1)
            }
            KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
                offset = (offset + 1).min(max_offset)
            }
            KeyCode::PageUp => offset = offset.saturating_sub(10),
            KeyCode::PageDown => offset = (offset + 10).min(max_offset),
            KeyCode::Up => {
                cursor = cursor.saturating_sub(1);
                offset = 0;
            }
            KeyCode::Down => {
                cursor = (cursor + 1).min(entries.len().saturating_sub(1));
                offset = 0;
            }
            KeyCode::Enter if !entries.is_empty() => return Ok(Some(cursor)),
            KeyCode::Esc => return Ok(None),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn details_show_resolved_paths_and_configured_values() {
        let manifest: config::Manifest = serde_yaml::from_str(
            r#"
apiVersion: uae@v2
id: example
name: Example
version: 2.3.4
projectLayout: dual
specificationLocation: code
agents: [codex, claude-code]
project:
  repository:
    type: github
    source: org/repo
  specification:
    type: openspec
    path: openspec
  documentation:
    arc42:
      enabled: true
      path: docs/architecture
    adr:
      enabled: false
      path: docs/adr
  paths:
    - path: frontend
    - path: backend
"#,
        )
        .unwrap();
        let config = config::Config {
            root: PathBuf::from("/config"),
            manifest,
            digest: String::new(),
        };
        let entry: Workspace = serde_json::from_value(serde_json::json!({
            "schemaVersion": "2.0.0", "id": "workspace", "configRoot": "/config",
            "projectId": "example", "manifestDigest": "", "repositorySource": "",
            "projectLayout": "dual", "targetRoot": "/checkout", "projectRoots": [], "links": []
        }))
        .unwrap();
        let fields = workspace_fields(&entry, Some(&config));
        let value = |label: &str| {
            fields
                .iter()
                .find(|(key, _)| key == label)
                .unwrap()
                .1
                .as_str()
        };
        assert_eq!(value("ID / Name"), "example / Example");
        assert_eq!(value("Resolved Project Path"), "/config");
        assert_eq!(value("Resolved Checkout Path"), "/checkout");
        assert_eq!(
            value("Resolved Specification Path"),
            PathBuf::from("/checkout")
                .join("openspec")
                .display()
                .to_string()
        );
        assert_eq!(value("ADR Documentation"), "false / docs/adr");
        assert_eq!(value("Activated Agents"), "codex, claude-code");
        assert_eq!(value("Configured Paths"), "frontend, backend");
    }
}
