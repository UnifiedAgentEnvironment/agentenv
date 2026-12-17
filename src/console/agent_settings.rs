use super::table_layout::aligned_rows;
use super::text_editor::{render_text_panel, TextEditor};
use super::tui;
use crate::config::{agent_directory, read_agent_file};
use crate::{err, Result};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::Frame;
use serde_yaml::Value;
use std::path::{Path, PathBuf};

trait AgentHandler {
    const ID: &'static str;
    const LABEL: &'static str;
    const INSTRUCTIONS: &'static str;
    const SETTINGS: &'static str;
    fn validate_settings(text: &str) -> std::result::Result<(), String>;
}

struct Codex;
impl AgentHandler for Codex {
    const ID: &'static str = "codex";
    const LABEL: &'static str = "OpenAI Codex";
    const INSTRUCTIONS: &'static str = "AGENTS.md";
    const SETTINGS: &'static str = "config.toml";

    fn validate_settings(text: &str) -> std::result::Result<(), String> {
        text.parse::<toml_edit::DocumentMut>()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

struct ClaudeCode;
impl AgentHandler for ClaudeCode {
    const ID: &'static str = "claude-code";
    const LABEL: &'static str = "Claude Code";
    const INSTRUCTIONS: &'static str = "CLAUDE.md";
    const SETTINGS: &'static str = "settings.json";

    fn validate_settings(text: &str) -> std::result::Result<(), String> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|error| error.to_string())?;
        if value.is_object() {
            Ok(())
        } else {
            Err("Claude Code settings must contain a JSON object".into())
        }
    }
}

#[derive(Clone, Copy)]
enum Field {
    Activate,
    Instructions,
    Settings,
}

impl Field {
    const ALL: [Self; 3] = [Self::Activate, Self::Instructions, Self::Settings];

    fn document(self) -> Option<usize> {
        match self {
            Self::Activate => None,
            Self::Instructions => Some(0),
            Self::Settings => Some(1),
        }
    }
}

struct Draft {
    path: PathBuf,
    filename: &'static str,
    original: Option<String>,
    text: String,
}

impl Draft {
    fn load(root: &Path, id: &str, filename: &'static str) -> Result<Self> {
        let path = agent_directory(root, id).join(filename);
        let original = read_agent_file(root, id, filename)?.map(|(_, text)| text);
        let text = original.clone().unwrap_or_default();
        Ok(Self {
            path,
            filename,
            original,
            text,
        })
    }

    fn changed(&self) -> bool {
        self.original.as_deref().unwrap_or_default() != self.text
    }
}

struct AgentDraft {
    id: &'static str,
    label: &'static str,
    documents: [Draft; 2],
    validate_settings: fn(&str) -> std::result::Result<(), String>,
}

impl AgentDraft {
    fn load<A: AgentHandler>(root: &Path) -> Result<Self> {
        Ok(Self {
            id: A::ID,
            label: A::LABEL,
            documents: [
                Draft::load(root, A::ID, A::INSTRUCTIONS)?,
                Draft::load(root, A::ID, A::SETTINGS)?,
            ],
            validate_settings: A::validate_settings,
        })
    }

    fn active(&self, yaml: &Value) -> bool {
        yaml.get("agents")
            .and_then(Value::as_sequence)
            .is_some_and(|agents| agents.iter().any(|entry| entry.as_str() == Some(self.id)))
    }

    fn toggle(&self, yaml: &mut Value) {
        let Some(agents) = yaml.get_mut("agents").and_then(Value::as_sequence_mut) else {
            return;
        };
        if let Some(position) = agents
            .iter()
            .position(|entry| entry.as_str() == Some(self.id))
        {
            agents.remove(position);
        } else {
            agents.push(Value::String(self.id.into()));
        }
    }
}

pub struct AgentFileEdit {
    pub(super) path: PathBuf,
    pub(super) original: Option<String>,
    pub(super) text: String,
}

#[derive(Default)]
struct Menu {
    selected: usize,
    fields_focused: bool,
    field: usize,
    document: usize,
    offset: usize,
    editor: Option<TextEditor>,
}

pub(super) struct AgentSettings {
    drafts: [AgentDraft; 2],
    menu: Option<Menu>,
}

impl AgentSettings {
    pub fn load(root: &Path) -> Result<Self> {
        Ok(Self {
            drafts: [
                AgentDraft::load::<Codex>(root)?,
                AgentDraft::load::<ClaudeCode>(root)?,
            ],
            menu: None,
        })
    }

    pub fn open_at(&mut self, selected: usize) {
        self.menu = Some(Menu {
            selected: selected.min(self.drafts.len() - 1),
            ..Menu::default()
        });
    }

    pub fn close(&mut self) {
        self.menu = None;
    }

    pub fn is_open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn editing(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.editor.is_some())
    }

    pub fn can_toggle(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| {
            menu.editor.is_none()
                && (!menu.fields_focused || matches!(Field::ALL[menu.field], Field::Activate))
        })
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(editor) = self.menu.as_mut().and_then(|menu| menu.editor.as_mut()) {
            editor.paste(text);
        }
    }

    pub fn table_rows(&self, yaml: &Value) -> Vec<[String; 2]> {
        self.drafts
            .iter()
            .map(|draft| {
                [
                    draft.label.to_owned(),
                    if draft.active(yaml) { "[✓]" } else { "[ ]" }.into(),
                ]
            })
            .collect()
    }

    pub fn toggle_at(&self, index: usize, yaml: &mut Value) {
        if let Some(draft) = self.drafts.get(index) {
            draft.toggle(yaml);
        }
    }

    pub fn changed(&self) -> bool {
        self.drafts
            .iter()
            .any(|draft| draft.documents.iter().any(Draft::changed))
            || self.menu.as_ref().is_some_and(|menu| {
                menu.editor
                    .as_ref()
                    .is_some_and(|editor| editor.text() != self.preview(menu))
            })
    }

    fn preview(&self, menu: &Menu) -> &str {
        &self.drafts[menu.selected].documents[menu.document].text
    }

    pub fn finish_edit(&mut self) {
        if let Some(menu) = &mut self.menu {
            if let Some(editor) = menu.editor.take() {
                let draft = &mut self.drafts[menu.selected].documents[menu.document];
                draft.text = editor.text();
                menu.offset = 0;
            }
        }
    }

    pub fn edits(&self) -> Result<Vec<AgentFileEdit>> {
        let mut edits = Vec::new();
        for agent in &self.drafts {
            let settings = &agent.documents[1];
            if settings.changed() {
                (agent.validate_settings)(&settings.text).map_err(|error| {
                    err(11, format!("Invalid {}: {error}", settings.path.display()))
                })?;
            }
            edits.extend(
                agent
                    .documents
                    .iter()
                    .filter(|draft| draft.changed())
                    .map(|draft| AgentFileEdit {
                        path: draft.path.clone(),
                        original: draft.original.clone(),
                        text: draft.text.clone(),
                    }),
            );
        }
        Ok(edits)
    }

    pub fn key(&mut self, key: KeyEvent, yaml: &mut Value) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        if let Some(editor) = &mut menu.editor {
            if key.code == KeyCode::Esc {
                self.finish_edit();
            } else {
                editor.key(key);
            }
            return;
        }
        let field = Field::ALL[menu.field];
        match key.code {
            KeyCode::Up if key.modifiers.contains(KeyModifiers::SHIFT) => {
                menu.offset = menu.offset.saturating_sub(1);
            }
            KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
                menu.offset = menu.offset.saturating_add(1);
            }
            KeyCode::Esc | KeyCode::Left if menu.fields_focused => menu.fields_focused = false,
            KeyCode::Esc | KeyCode::Left => self.close(),
            KeyCode::Up | KeyCode::Down => {
                let (index, count) = if menu.fields_focused {
                    (&mut menu.field, Field::ALL.len())
                } else {
                    (&mut menu.selected, self.drafts.len())
                };
                *index = if key.code == KeyCode::Down {
                    (*index + 1).min(count - 1)
                } else {
                    index.saturating_sub(1)
                };
                if !menu.fields_focused {
                    menu.field = 0;
                    menu.document = 0;
                } else if let Some(document) = Field::ALL[menu.field].document() {
                    menu.document = document;
                }
                menu.offset = 0;
            }
            KeyCode::Enter | KeyCode::Right if !menu.fields_focused => menu.fields_focused = true,
            KeyCode::Char(' ') if !menu.fields_focused => self.drafts[menu.selected].toggle(yaml),
            KeyCode::Char(' ') | KeyCode::Enter | KeyCode::Right
                if matches!(field, Field::Activate) =>
            {
                self.drafts[menu.selected].toggle(yaml);
            }
            KeyCode::Enter | KeyCode::Right if menu.fields_focused => {
                menu.editor = Some(TextEditor::new(
                    &self.drafts[menu.selected].documents[menu.document].text,
                ));
            }
            _ => {}
        }
    }

    pub fn render(
        &mut self,
        frame: &mut Frame<'_>,
        areas: [Rect; 2],
        sections: &[&str],
        yaml: &Value,
    ) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let [navigation, detail] = areas;
        let mut rows: Vec<_> = sections
            .iter()
            .map(|section| (*section).to_owned())
            .collect();
        let agents_row = sections
            .iter()
            .position(|label| *label == "Agents")
            .expect("Agents section");
        rows[agents_row] = "▾ Agents".into();
        for (index, agent) in self.drafts.iter().enumerate() {
            let branch = if index + 1 == self.drafts.len() {
                "└─"
            } else {
                "├─"
            };
            rows.insert(
                agents_row + 1 + index,
                format!("  {branch} {}", agent.label),
            );
        }
        tui::config_tree_list(
            frame,
            navigation,
            "PROJECT SETTINGS",
            &rows,
            agents_row + 1 + menu.selected,
            !menu.fields_focused && menu.editor.is_none(),
            if !menu.fields_focused && menu.editor.is_none() {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
        let agent = &self.drafts[menu.selected];
        let fields = aligned_rows(&[
            (
                "Activate",
                if agent.active(yaml) { "[✓]" } else { "[ ]" }.to_owned(),
            ),
            ("Instructions", agent.documents[0].filename.to_string()),
            ("Settings", agent.documents[1].filename.to_string()),
        ]);
        let rows = [
            fields[0].clone(),
            String::new(),
            fields[1].clone(),
            fields[2].clone(),
        ];
        let areas = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(10),
                Constraint::Length(1),
                Constraint::Min(1),
            ])
            .split(detail);
        tui::config_list(
            frame,
            areas[0],
            agent.label,
            &rows,
            menu.field + usize::from(menu.field > 0),
            menu.fields_focused && menu.editor.is_none(),
            if menu.fields_focused && menu.editor.is_none() {
                tui::TEAL
            } else {
                crate::ui::theme::INSPECTOR_ACCENT
            },
        );
        let document = &agent.documents[menu.document];
        render_text_panel(
            frame,
            areas[2],
            document.filename,
            &document.text,
            &mut menu.offset,
            menu.editor.as_mut(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use std::fs;

    #[test]
    fn opening_agents_selects_the_first_agent_and_allows_toggling() {
        let root = tempfile::tempdir().unwrap();
        let mut settings = AgentSettings::load(root.path()).unwrap();
        let mut yaml: Value = serde_yaml::from_str("agents: [codex]").unwrap();
        settings.open_at(0);
        let menu = settings.menu.as_ref().unwrap();
        assert_eq!(menu.selected, 0);
        assert!(!menu.fields_focused);
        assert!(settings.can_toggle());
        settings.key(
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
            &mut yaml,
        );
        assert_eq!(settings.table_rows(&yaml)[0][1], "[ ]");
        settings.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut yaml);
        assert!(settings.can_toggle());
        settings.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut yaml);
        assert_eq!(settings.table_rows(&yaml)[0][1], "[✓]");
        settings.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &mut yaml);
        assert!(!settings.can_toggle());
    }

    #[test]
    fn agent_detail_shows_activation_and_spaces_the_file_panel() {
        let root = tempfile::tempdir().unwrap();
        let mut settings = AgentSettings::load(root.path()).unwrap();
        settings.open_at(0);
        let yaml: Value = serde_yaml::from_str("agents: [codex]").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 25)).unwrap();
        terminal
            .draw(|frame| {
                settings.render(
                    frame,
                    [Rect::new(0, 0, 50, 25), Rect::new(50, 0, 70, 25)],
                    &["Information", "Agents", "Specification"],
                    &yaml,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let lines = (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        let instructions = lines
            .iter()
            .position(|line| line.contains("Instructions"))
            .unwrap();
        let settings = lines
            .iter()
            .position(|line| line.contains("Settings "))
            .unwrap();
        assert_eq!(settings, instructions + 1);
        assert!(lines.iter().any(|line| line.contains("OpenAI Codex")));
        assert!(lines
            .iter()
            .any(|line| line.contains("Activate") && line.contains("[✓]")));
        assert_ne!(buffer[(50, 10)].bg, crate::ui::theme::PANEL);
        assert_eq!(buffer[(50, 11)].bg, crate::ui::theme::INSPECTOR_ACCENT);
    }

    #[test]
    fn file_editor_focus_leaves_the_upper_panel_inactive() {
        let root = tempfile::tempdir().unwrap();
        let mut settings = AgentSettings::load(root.path()).unwrap();
        let mut yaml: Value = serde_yaml::from_str("agents: [claude-code]").unwrap();
        settings.open_at(1);
        let mut terminal = Terminal::new(TestBackend::new(120, 25)).unwrap();
        terminal
            .draw(|frame| {
                settings.render(
                    frame,
                    [Rect::new(0, 0, 50, 25), Rect::new(50, 0, 70, 25)],
                    &["Agents"],
                    &yaml,
                );
            })
            .unwrap();
        assert_eq!(
            terminal.backend().buffer()[(0, 0)].bg,
            crate::ui::theme::LIME
        );
        for code in [KeyCode::Enter, KeyCode::Down] {
            settings.key(KeyEvent::new(code, KeyModifiers::NONE), &mut yaml);
        }
        terminal
            .draw(|frame| {
                settings.render(
                    frame,
                    [Rect::new(0, 0, 50, 25), Rect::new(50, 0, 70, 25)],
                    &["Agents"],
                    &yaml,
                );
            })
            .unwrap();
        assert_eq!(
            terminal.backend().buffer()[(50, 0)].bg,
            crate::ui::theme::LIME
        );
        assert_eq!(
            terminal.backend().buffer()[(0, 0)].bg,
            crate::ui::theme::INSPECTOR_ACCENT
        );
        settings.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut yaml);
        assert!(settings.editing());
        terminal
            .draw(|frame| {
                settings.render(
                    frame,
                    [Rect::new(0, 0, 50, 25), Rect::new(50, 0, 70, 25)],
                    &["Agents"],
                    &yaml,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(50, 0)].bg, crate::ui::theme::INSPECTOR_ACCENT);
        assert_eq!(buffer[(50, 11)].bg, crate::ui::theme::LIME);
        settings.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut yaml);
        assert!(!settings.editing());
        settings.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut yaml);
        terminal
            .draw(|frame| {
                settings.render(
                    frame,
                    [Rect::new(0, 0, 50, 25), Rect::new(50, 0, 70, 25)],
                    &["Agents"],
                    &yaml,
                );
            })
            .unwrap();
        assert_eq!(
            terminal.backend().buffer()[(0, 0)].bg,
            crate::ui::theme::LIME
        );
    }

    #[test]
    fn shifted_arrows_scroll_the_preview_without_changing_the_menu() {
        let root = tempfile::tempdir().unwrap();
        let mut settings = AgentSettings::load(root.path()).unwrap();
        let mut yaml: Value = serde_yaml::from_str("agents: [codex, claude-code]").unwrap();
        settings.open_at(0);
        settings.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut yaml);
        settings.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT), &mut yaml);
        let menu = settings.menu.as_ref().unwrap();
        assert_eq!((menu.selected, menu.field, menu.offset), (0, 0, 1));
        settings.key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT), &mut yaml);
        assert_eq!(settings.menu.as_ref().unwrap().offset, 0);
        settings.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &mut yaml);
        let menu = settings.menu.as_ref().unwrap();
        assert_eq!((menu.selected, menu.field), (0, 1));
    }

    #[test]
    fn native_file_edits_remain_drafts_and_agent_activation_uses_manifest_ids() {
        let root = tempfile::tempdir().unwrap();
        let root = crate::config::canonical(root.path()).unwrap();
        let path = agent_directory(&root, "codex").join("AGENTS.md");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "Original\n").unwrap();
        let mut settings = AgentSettings::load(&root).unwrap();
        let mut yaml: Value = serde_yaml::from_str("agents: [codex, claude-code]").unwrap();
        settings.toggle_at(0, &mut yaml);
        settings.open_at(0);
        for code in [KeyCode::Enter, KeyCode::Down, KeyCode::Enter] {
            settings.key(KeyEvent::new(code, KeyModifiers::NONE), &mut yaml);
        }
        settings.paste("New heading\n\n");
        assert!(settings.changed());
        assert_eq!(
            settings.table_rows(&yaml),
            [
                [String::from("OpenAI Codex"), String::from("[ ]")],
                [String::from("Claude Code"), String::from("[✓]")]
            ]
        );
        settings.finish_edit();
        let edits = settings.edits().unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].path, path);
        assert_eq!(edits[0].text, "New heading\n\nOriginal\n");
        assert_eq!(fs::read_to_string(path).unwrap(), "Original\n");
    }

    #[test]
    fn changed_settings_use_the_native_agent_validator() {
        let root = tempfile::tempdir().unwrap();
        let mut settings = AgentSettings::load(root.path()).unwrap();
        settings.drafts[0].documents[1].text = "[features".into();
        assert!(settings
            .edits()
            .err()
            .unwrap()
            .message
            .contains("config.toml"));
        settings.drafts[0].documents[1].text = "[features]\ndaemon_auto_start = false".into();
        settings.drafts[1].documents[1].text = "[]".into();
        assert!(settings
            .edits()
            .err()
            .unwrap()
            .message
            .contains("settings.json"));
        settings.drafts[1].documents[1].text = "{}".into();
        assert_eq!(settings.edits().unwrap().len(), 2);
    }
}
