use super::selection::{self, checkbox, ChoiceAction};
use super::text_input::{CommandInput, TextBuffer};
use super::{table_layout::aligned_rows, tui};
use crate::command_rules::{CommandRule, Decision};
use crate::ui::theme;
#[cfg(test)]
use crossterm::event::KeyModifiers;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::Frame;

const DECISIONS: [Decision; 3] = [Decision::Allow, Decision::Ask, Decision::Deny];
const AGENTS: [(&str, &str); 2] = [("codex", "OpenAI Codex"), ("claude-code", "Claude Code")];

pub(super) fn decision_label(decision: Decision) -> &'static str {
    match decision {
        Decision::Allow => "allow",
        Decision::Ask => "ask",
        Decision::Deny => "deny",
    }
}

pub(super) fn agents_label(agents: Option<&[String]>) -> String {
    agents.map_or_else(|| "All configured".into(), |agents| agents.join(", "))
}

enum Mode {
    Fields,
    Command(CommandInput),
    Text(TextBuffer),
    Decision(usize),
    Agents {
        selected: usize,
        agents: Option<Vec<String>>,
    },
}

pub(super) enum EditorAction {
    Stay,
    Cancel,
    Save,
}

pub(super) struct CommandRuleEditor {
    pub index: Option<usize>,
    rule: CommandRule,
    field: usize,
    mode: Mode,
    error: Option<String>,
    marketplace: bool,
}

impl CommandRuleEditor {
    pub fn can_toggle(&self) -> bool {
        matches!(self.mode, Mode::Agents { .. })
    }

    pub fn new(index: Option<usize>, rule: Option<CommandRule>) -> Self {
        Self {
            index,
            rule: rule.unwrap_or(CommandRule {
                command: String::new(),
                decision: Decision::Ask,
                agents: None,
                justification: None,
            }),
            field: 0,
            mode: Mode::Fields,
            error: None,
            marketplace: false,
        }
    }

    pub fn marketplace(index: Option<usize>, rule: Option<CommandRule>) -> Self {
        Self {
            marketplace: true,
            ..Self::new(index, rule)
        }
    }

    pub fn marketplace_table_row(&self) -> [String; 4] {
        [
            agents_label(self.rule.agents.as_deref()),
            self.rule.command.clone(),
            decision_label(self.rule.decision).into(),
            self.rule.justification.clone().unwrap_or_default(),
        ]
    }

    /// Fields and current selection for the marketplace details panel.
    pub fn marketplace_details(&self) -> (Vec<(String, String)>, Option<usize>, Option<&str>) {
        let mut justification = self.rule.justification.clone().unwrap_or_default();
        let mut agents = agents_label(self.rule.agents.as_deref());
        let mut decision = decision_label(self.rule.decision).to_owned();
        if let Mode::Text(buffer) = &self.mode {
            justification = buffer.shown();
        }
        if let Mode::Decision(index) = self.mode {
            decision = DECISIONS
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    if i == index {
                        format!("[{}]", decision_label(*d))
                    } else {
                        decision_label(*d).into()
                    }
                })
                .collect::<Vec<_>>()
                .join("  ");
        }
        if let Mode::Agents {
            selected,
            agents: ref values,
        } = self.mode
        {
            let mut options = vec![format!(
                "{} {}",
                if selected == 0 { "▸" } else { " " },
                if values.is_none() {
                    "[✓] All configured"
                } else {
                    "[ ] All configured"
                }
            )];
            options.extend(AGENTS.iter().enumerate().map(|(i, (id, name))| {
                let checked = values.as_ref().is_some_and(|v| v.iter().any(|a| a == id));
                format!(
                    "{} {} {name}",
                    if selected == i + 1 { "▸" } else { " " },
                    checkbox(checked)
                )
            }));
            agents = options.join("\n");
        }
        let selected = match self.field {
            2 => Some(0),
            0 => Some(1),
            1 => Some(2),
            3 => Some(3),
            _ => None,
        };
        (
            vec![
                ("Agents".into(), agents),
                ("Command".into(), self.rule.command.clone()),
                ("Decision".into(), decision),
                ("Justification".into(), justification),
            ],
            selected,
            self.error.as_deref(),
        )
    }

    pub fn command_input(&mut self) -> Option<&mut CommandInput> {
        match &mut self.mode {
            Mode::Command(command) => Some(command),
            _ => None,
        }
    }

    fn accept_mode(&mut self) {
        match std::mem::replace(&mut self.mode, Mode::Fields) {
            Mode::Command(input) => self.rule.command = input.value().trim().to_owned(),
            Mode::Text(buffer) => {
                let value = buffer.value().trim().to_owned();
                self.rule.justification = (!value.is_empty()).then_some(value);
            }
            Mode::Decision(index) => self.rule.decision = DECISIONS[index],
            Mode::Agents { agents, .. } => self.rule.agents = agents,
            Mode::Fields => {}
        }
    }

    pub fn finish(&mut self) -> Result<CommandRule, String> {
        self.accept_mode();
        self.rule.validate().inspect_err(|error| {
            self.error = Some(error.clone());
        })?;
        Ok(self.rule.clone())
    }

    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    pub fn paste(&mut self, text: &str) {
        match &mut self.mode {
            Mode::Command(input) => input.paste(text),
            Mode::Text(buffer) => buffer.paste(text),
            _ => {}
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> EditorAction {
        match &mut self.mode {
            Mode::Command(input) => match key.code {
                KeyCode::Esc => self.mode = Mode::Fields,
                KeyCode::Enter => self.accept_mode(),
                _ => input.key(key),
            },
            Mode::Text(buffer) => match key.code {
                KeyCode::Esc => self.mode = Mode::Fields,
                KeyCode::Enter => self.accept_mode(),
                _ => buffer.key(key),
            },
            Mode::Decision(index) => match selection::choice(key.code, index, DECISIONS.len()) {
                ChoiceAction::Cancel => self.mode = Mode::Fields,
                ChoiceAction::Accept => self.accept_mode(),
                _ => {}
            },
            Mode::Agents { selected, agents } => {
                match selection::choice(key.code, selected, AGENTS.len() + 1) {
                    ChoiceAction::Cancel => self.mode = Mode::Fields,
                    ChoiceAction::Accept => self.accept_mode(),
                    ChoiceAction::Toggle if *selected == 0 => *agents = None,
                    ChoiceAction::Toggle => {
                        let id = AGENTS[*selected - 1].0;
                        let values = agents.get_or_insert_with(Vec::new);
                        if let Some(position) = values.iter().position(|agent| agent == id) {
                            values.remove(position);
                        } else {
                            values.push(id.into());
                            values.sort();
                        }
                        if values.is_empty() {
                            *agents = None;
                        }
                    }
                    _ => {}
                }
            }
            Mode::Fields => match key.code {
                KeyCode::Esc => return EditorAction::Cancel,
                KeyCode::Up | KeyCode::Down if self.marketplace => {
                    let order = [2, 0, 1, 3];
                    let current = order.iter().position(|f| *f == self.field).unwrap_or(0);
                    let next = if key.code == KeyCode::Up {
                        current.saturating_sub(1)
                    } else {
                        (current + 1).min(order.len() - 1)
                    };
                    self.field = order[next];
                }
                KeyCode::Up => self.field = self.field.saturating_sub(1),
                KeyCode::Down => self.field = (self.field + 1).min(4),
                KeyCode::Enter | KeyCode::Right => {
                    self.error = None;
                    self.mode = match self.field {
                        0 => Mode::Command(CommandInput::new(&self.rule.command)),
                        3 => Mode::Text(TextBuffer::new(
                            self.rule.justification.as_deref().unwrap_or_default(),
                        )),
                        1 => Mode::Decision(
                            DECISIONS
                                .iter()
                                .position(|d| *d == self.rule.decision)
                                .unwrap_or(1),
                        ),
                        2 => Mode::Agents {
                            selected: 0,
                            agents: self.rule.agents.clone(),
                        },
                        _ => return EditorAction::Save,
                    };
                }
                _ => {}
            },
        }
        EditorAction::Stay
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let [top, _, bottom] = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length(9),
            ])
            .areas(area);
        let help = match &mut self.mode {
            Mode::Command(input) => {
                input.render(frame, top, "Command");
                "Enter accepts the command. Esc cancels the edit."
            }
            Mode::Fields | Mode::Text(_) => {
                let mut justification = self.rule.justification.clone().unwrap_or_default();
                if let Mode::Text(buffer) = &self.mode {
                    justification = buffer.shown();
                }
                let mut rows = aligned_rows(&[
                    ("Command", self.rule.command.clone()),
                    ("Decision", decision_label(self.rule.decision).into()),
                    ("Agents", agents_label(self.rule.agents.as_deref())),
                    ("Justification", justification),
                ]);
                rows.push(String::new());
                rows.push("Save rule".into());
                tui::config_list(
                    frame,
                    top,
                    "COMMAND RULE",
                    &rows,
                    self.field + usize::from(self.field == 4),
                    true,
                    tui::TEAL,
                );
                if matches!(self.mode, Mode::Text(_)) {
                    "Type a value. Enter accepts it. Esc cancels the edit."
                } else {
                    "Enter edits a field or saves the rule. Esc discards the rule."
                }
            }
            Mode::Decision(selected) => {
                let rows = DECISIONS
                    .iter()
                    .map(|d| decision_label(*d).to_owned())
                    .collect::<Vec<_>>();
                tui::config_list(frame, top, "DECISION", &rows, *selected, true, tui::TEAL);
                "Enter selects a decision. Esc cancels."
            }
            Mode::Agents { selected, agents } => {
                let mut rows = vec![format!("{}  All configured", checkbox(agents.is_none()))];
                rows.extend(AGENTS.iter().map(|(id, name)| {
                    let active = agents
                        .as_ref()
                        .is_some_and(|values| values.iter().any(|value| value == id));
                    format!("{}  {name}", checkbox(active))
                }));
                tui::config_list(frame, top, "AGENTS", &rows, *selected, true, tui::TEAL);
                "Space toggles agents. Enter accepts the selection. Esc cancels."
            }
        };
        let lines = if let Some(error) = &self.error {
            vec![format!("Invalid rule: {error}"), help.into()]
        } else {
            vec![help.into()]
        };
        tui::config_text(
            frame,
            bottom,
            "RULE EDITOR",
            &lines,
            theme::INSPECTOR_ACCENT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(editor: &mut CommandRuleEditor, code: KeyCode) -> EditorAction {
        editor.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn creates_a_rule_with_decision_agents_and_justification() {
        let mut editor = CommandRuleEditor::new(None, None);
        press(&mut editor, KeyCode::Enter);
        editor.paste("git status *");
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Up);
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Char(' '));
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Char(' '));
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Enter);
        editor.paste("Read-only status");
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Down);
        assert!(matches!(
            press(&mut editor, KeyCode::Enter),
            EditorAction::Save
        ));
        let rule = editor.finish().unwrap();
        assert_eq!(rule.command, "git status *");
        assert_eq!(rule.decision, Decision::Allow);
        assert_eq!(
            rule.agents,
            Some(vec!["claude-code".into(), "codex".into()])
        );
        assert_eq!(rule.justification.as_deref(), Some("Read-only status"));
    }

    #[test]
    fn rejects_invalid_commands_and_cancels_text_changes() {
        let mut editor = CommandRuleEditor::new(None, None);
        assert!(editor.finish().is_err());
        press(&mut editor, KeyCode::Enter);
        editor.paste("git status | cat");
        press(&mut editor, KeyCode::Enter);
        assert!(editor.finish().is_err());
        press(&mut editor, KeyCode::Enter);
        editor.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        editor.paste("git status");
        press(&mut editor, KeyCode::Esc);
        assert!(editor.finish().is_err());
        press(&mut editor, KeyCode::Enter);
        editor.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        editor.paste("git status");
        assert_eq!(editor.finish().unwrap().command, "git status");
        assert!(matches!(
            press(&mut editor, KeyCode::Esc),
            EditorAction::Cancel
        ));
    }

    #[test]
    fn cancelling_choices_preserves_the_original_rule() {
        let original = CommandRule {
            command: "git status".into(),
            decision: Decision::Ask,
            agents: Some(vec!["codex".into()]),
            justification: Some("Review first".into()),
        };
        let mut editor = CommandRuleEditor::new(Some(0), Some(original.clone()));
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Esc);
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Char(' ')); // Select all in the draft.
        press(&mut editor, KeyCode::Esc);
        assert_eq!(editor.finish().unwrap(), original);

        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Char(' '));
        press(&mut editor, KeyCode::Enter);
        let updated = editor.finish().unwrap();
        assert_eq!(updated.agents, None);
        assert_eq!(updated.decision, Decision::Ask);
        assert_eq!(updated.justification, original.justification);
    }

    #[test]
    fn text_editing_handles_unicode_cursor_and_optional_justification() {
        let mut editor = CommandRuleEditor::new(None, None);
        press(&mut editor, KeyCode::Enter);
        editor.paste("echo café");
        press(&mut editor, KeyCode::Left);
        press(&mut editor, KeyCode::Backspace);
        press(&mut editor, KeyCode::Char('f'));
        press(&mut editor, KeyCode::End);
        press(&mut editor, KeyCode::Enter);
        for _ in 0..3 {
            press(&mut editor, KeyCode::Down);
        }
        press(&mut editor, KeyCode::Enter);
        editor.paste("Reason");
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Enter);
        editor.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        press(&mut editor, KeyCode::Enter);
        let rule = editor.finish().unwrap();
        assert_eq!(rule.command, "echo café");
        assert_eq!(rule.justification, None);
    }
}
