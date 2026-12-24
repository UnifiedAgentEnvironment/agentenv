//! Selection of the agents used by a project. Native settings are managed by AgentEnv.
use super::{selection::checkbox, tree::TreeRow, tui};
use crate::Result;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{layout::Rect, Frame};
use serde_yaml::Value;
use std::path::{Path, PathBuf};

const AGENTS: [(&str, &str); 2] = [("codex", "OpenAI Codex"), ("claude-code", "Claude Code")];

pub struct AgentFileEdit {
    pub(super) path: PathBuf,
    pub(super) original: Option<String>,
    pub(super) text: String,
}

#[derive(Default)]
pub(super) struct AgentSettings {
    selected: Option<usize>,
}

fn active(yaml: &Value, id: &str) -> bool {
    yaml.get("agents")
        .and_then(Value::as_sequence)
        .is_some_and(|agents| agents.iter().any(|entry| entry.as_str() == Some(id)))
}

impl AgentSettings {
    pub fn load(_root: &Path) -> Result<Self> {
        Ok(Self::default())
    }

    pub fn open_at(&mut self, selected: usize) {
        self.selected = Some(selected.min(AGENTS.len() - 1));
    }

    pub fn close(&mut self) {
        self.selected = None;
    }

    pub fn is_open(&self) -> bool {
        self.selected.is_some()
    }

    pub fn can_toggle(&self) -> bool {
        self.is_open()
    }

    pub fn table_rows(&self, yaml: &Value) -> Vec<[String; 2]> {
        AGENTS
            .iter()
            .map(|(id, label)| [(*label).into(), checkbox(active(yaml, id)).into()])
            .collect()
    }

    pub fn toggle_at(&self, index: usize, yaml: &mut Value) {
        let Some((id, _)) = AGENTS.get(index) else {
            return;
        };
        let Some(agents) = yaml.get_mut("agents").and_then(Value::as_sequence_mut) else {
            return;
        };
        if let Some(position) = agents.iter().position(|entry| entry.as_str() == Some(id)) {
            agents.remove(position);
        } else {
            agents.push(Value::String((*id).into()));
        }
    }

    pub fn key(&mut self, key: KeyEvent, yaml: &mut Value) {
        let Some(selected) = self.selected else {
            return;
        };
        match key.code {
            KeyCode::Esc | KeyCode::Left => self.close(),
            KeyCode::Up => self.selected = Some(selected.saturating_sub(1)),
            KeyCode::Down => self.selected = Some((selected + 1).min(AGENTS.len() - 1)),
            KeyCode::Char(' ') | KeyCode::Enter => self.toggle_at(selected, yaml),
            _ => {}
        }
    }

    pub fn render(&self, frame: &mut Frame<'_>, areas: [Rect; 2], sections: &[&str], yaml: &Value) {
        let Some(selected) = self.selected else {
            return;
        };
        let [navigation, detail] = areas;
        let mut rows: Vec<_> = sections
            .iter()
            .map(|section| TreeRow::Root((*section).into()))
            .collect();
        if let Some(index) = sections.iter().position(|section| *section == "Agents") {
            rows[index] = TreeRow::Expanded("Agents".into());
            for (position, (_, label)) in AGENTS.iter().enumerate() {
                rows.insert(
                    index + 1 + position,
                    TreeRow::branch(label, &[], position + 1 == AGENTS.len()),
                );
            }
            tui::config_tree_list(
                frame,
                navigation,
                "PROJECT SETTINGS",
                &rows,
                index + 1 + selected,
                true,
                tui::TEAL,
            );
        }
        let (id, label) = AGENTS[selected];
        tui::config_detail_table(
            frame,
            detail,
            label,
            &[
                (
                    "Status".into(),
                    if active(yaml, id) {
                        "Enabled"
                    } else {
                        "Disabled"
                    }
                    .into(),
                ),
                ("Settings".into(), "Managed by AgentEnv".into()),
                ("Controls".into(), "Space toggles activation".into()),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    #[test]
    fn selection_toggles_manifest_agents() {
        let mut settings = AgentSettings::default();
        let mut yaml: Value = serde_yaml::from_str("agents: [codex]").unwrap();
        settings.open_at(0);
        settings.key(
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
            &mut yaml,
        );
        assert!(!active(&yaml, "codex"));
        settings.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &mut yaml);
        settings.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut yaml);
        assert!(active(&yaml, "claude-code"));
        settings.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut yaml);
        assert!(!settings.is_open());
    }
}
