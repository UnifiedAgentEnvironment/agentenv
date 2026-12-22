//! Shared terminal surface for interactive AgentEnv commands.
use super::directory_browser;
use super::selection::{self, checkbox, ChoiceAction};
use super::table_layout::{aligned_rows, key_column_width, pad_label};
pub use super::tables::{
    config_activation_table, config_activation_table_notice, config_grid_table,
    config_key_value_table, config_profile_table, config_readonly_hooks,
    config_scrolling_grid_table, config_settings_table, config_table, ActivationTableRow,
};
use super::text_input::TextBuffer;
use super::tree::TreeRow;
use crate::progress::Update;
use crate::ui::theme;
use crate::{err, Result};
use crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::{cursor, execute};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Gauge, List, ListItem, ListState, Padding, Paragraph,
    Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};
use ratatui::{Frame, Terminal};
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(super) fn wrap_diagnostic(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut result = Vec::new();
    for line in text.split('\n') {
        let mut current = String::new();
        for word in line.split_whitespace() {
            if !current.is_empty() && Span::raw(format!("{current} {word}")).width() > width {
                result.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            for ch in word.chars() {
                let next_width = Span::raw(format!("{current}{ch}")).width();
                if !current.is_empty() && next_width > width {
                    result.push(std::mem::take(&mut current));
                }
                current.push(ch);
            }
        }
        result.push(current);
    }
    result
}

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub const BG: Color = Color::Black;
pub const PANEL: Color = theme::PANEL;
pub const DETAIL_PANEL: Color = theme::PANEL;
pub const LINE: Color = theme::BORDER;
pub const TEXT: Color = theme::TEXT;
pub const DIM: Color = theme::MUTED;
pub const TEAL: Color = theme::FOCUSED_BORDER;
pub const LIME: Color = theme::LIME;
pub const ACCENT: Color = theme::FOCUSED_BORDER;
pub const RED: Color = theme::ERROR;
pub const HEADER: Color = theme::PANEL;
pub const FOOTER: Color = theme::PANEL;
pub const FOCUS: Color = theme::SELECTED;
pub const CHROME: Color = Color::Rgb(18, 50, 60);

type Backend = CrosstermBackend<io::Stderr>;

pub fn available() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

pub struct Tui {
    terminal: Terminal<Backend>,
    pinned_navigation: Option<(Vec<String>, usize)>,
    bracketed_paste: bool,
}

pub(super) enum Input {
    Key(KeyEvent),
    Paste(String),
}

// A resize wakes the caller's render loop without changing its input state.
fn actionable_key(event: Event) -> Option<KeyEvent> {
    match event {
        Event::Key(mut key) if key.kind == KeyEventKind::Press => {
            if matches!(key.code, KeyCode::Char('s' | 'S'))
                && key.modifiers == KeyModifiers::CONTROL
            {
                key.code = KeyCode::F(2);
                key.modifiers = KeyModifiers::NONE;
            }
            Some(key)
        }
        Event::Resize(_, _) => Some(KeyEvent::new(KeyCode::Null, KeyModifiers::NONE)),
        _ => None,
    }
}

impl Tui {
    pub fn new() -> Result<Self> {
        if !available() {
            return Err(err(2, "An interactive terminal is required."));
        }
        enable_raw_mode().map_err(|e| err(2, format!("Cannot enable terminal input: {e}")))?;
        if let Err(e) = execute!(io::stderr(), EnterAlternateScreen, cursor::Hide) {
            let _ = disable_raw_mode();
            return Err(err(2, format!("Cannot open terminal screen: {e}")));
        }
        let terminal = Terminal::new(CrosstermBackend::new(io::stderr())).map_err(|e| {
            let _ = execute!(io::stderr(), LeaveAlternateScreen, cursor::Show);
            let _ = disable_raw_mode();
            err(2, format!("Cannot initialize terminal screen: {e}"))
        })?;
        ACTIVE.store(true, Ordering::Relaxed);
        Ok(Self {
            terminal,
            pinned_navigation: None,
            bracketed_paste: false,
        })
    }

    pub fn pin_navigation(&mut self, sections: &[&str], selected: usize) {
        self.pinned_navigation =
            Some((sections.iter().map(|s| (*s).to_owned()).collect(), selected));
    }

    pub fn draw(&mut self, render: impl FnOnce(&mut Frame<'_>)) -> Result<()> {
        self.terminal
            .draw(render)
            .map(|_| ())
            .map_err(|e| err(2, format!("Cannot draw terminal screen: {e}")))
    }

    pub fn key(&self) -> Result<KeyEvent> {
        loop {
            if let Input::Key(key) = self.input()? {
                return Ok(key);
            }
        }
    }

    pub(super) fn input(&self) -> Result<Input> {
        loop {
            let event =
                event::read().map_err(|e| err(2, format!("Cannot read terminal key: {e}")))?;
            if let Event::Paste(text) = event {
                return Ok(Input::Paste(text));
            }
            if let Some(key) = actionable_key(event) {
                return Ok(Input::Key(key));
            }
        }
    }

    pub(super) fn bracketed_paste(&mut self, enabled: bool) -> Result<()> {
        if self.bracketed_paste != enabled {
            if enabled {
                execute!(io::stderr(), EnableBracketedPaste)
            } else {
                execute!(io::stderr(), DisableBracketedPaste)
            }
            .map_err(|e| err(2, format!("Cannot change terminal paste mode: {e}")))?;
            self.bracketed_paste = enabled;
        }
        Ok(())
    }

    pub fn edit_field(
        &mut self,
        section: &str,
        labels: &[String],
        selected: usize,
        initial: &str,
    ) -> Result<Option<String>> {
        let mut buffer = TextBuffer::new(initial);
        let pinned = self.pinned_navigation.clone();
        loop {
            let row = buffer.shown();
            self.draw(|frame| {
                let body = shell(
                    frame,
                    section,
                    "EDIT FIELD",
                    &labels[selected],
                    "Esc / ← Back  ·  Enter Select  ·  Backspace Delete",
                    "Project configuration",
                    "Editing",
                );
                let [left, right] = columns(body);
                if let Some((sections, index)) = &pinned {
                    list_focus(frame, left, "SECTIONS", sections, *index, TEAL, false);
                    let areas = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([Constraint::Percentage(45), Constraint::Min(6)])
                        .split(right);
                    list_focus(frame, areas[0], "FIELDS", labels, selected, TEAL, false);
                    list_focus(frame, areas[1], "VALUE", &[row], 0, ACCENT, true);
                } else {
                    list_focus(frame, left, "FIELDS", labels, selected, TEAL, false);
                    list_focus(frame, right, "VALUE", &[row], 0, ACCENT, true);
                }
            })?;
            match self.input()? {
                Input::Key(key) if key.code == KeyCode::Enter => {
                    return Ok(Some(buffer.value().trim().to_owned()));
                }
                Input::Key(key) if key.code == KeyCode::Esc => return Ok(None),
                Input::Key(key) if key.code == KeyCode::Left && buffer.at_start() => {
                    return Ok(None)
                }
                input => buffer.input(input),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn select_field(
        &mut self,
        section: &str,
        labels: &[String],
        selected: usize,
        choices: &[String],
        current: usize,
        multi: bool,
        checked: &[usize],
    ) -> Result<Option<Vec<usize>>> {
        let mut cursor = current.min(choices.len().saturating_sub(1));
        let mut active = checked.to_vec();
        let pinned = self.pinned_navigation.clone();
        loop {
            let rows = choices
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let mark = if multi {
                        if active.contains(&i) {
                            "[✓]"
                        } else {
                            "[ ]"
                        }
                    } else if active.contains(&i) {
                        "●"
                    } else {
                        "○"
                    };
                    format!("{mark} {v}")
                })
                .collect::<Vec<_>>();
            self.draw(|frame| {
                let body = shell(
                    frame,
                    section,
                    "SELECT OPTION",
                    &labels[selected],
                    if multi {
                        "↑↓ Move  ·  Enter Select  ·  Space Toggle  ·  Esc / ← Back"
                    } else {
                        "↑↓ Move  ·  Enter Select  ·  Esc / ← Back"
                    },
                    "Project configuration",
                    "Selecting",
                );
                let [left, right] = columns(body);
                if let Some((sections, index)) = &pinned {
                    list_focus(frame, left, "SECTIONS", sections, *index, TEAL, false);
                    let areas = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([Constraint::Percentage(40), Constraint::Min(6)])
                        .split(right);
                    list_focus(frame, areas[0], "FIELDS", labels, selected, TEAL, false);
                    list_focus(frame, areas[1], "OPTIONS", &rows, cursor, ACCENT, true);
                } else {
                    list_focus(frame, left, "FIELDS", labels, selected, TEAL, false);
                    list_focus(frame, right, "OPTIONS", &rows, cursor, ACCENT, true);
                }
            })?;
            match selection::choice(self.key()?.code, &mut cursor, choices.len()) {
                ChoiceAction::Toggle if multi => {
                    if active.contains(&cursor) {
                        active.retain(|i| *i != cursor);
                    } else {
                        active.push(cursor);
                    }
                }
                ChoiceAction::Accept => return Ok(Some(if multi { active } else { vec![cursor] })),
                ChoiceAction::Cancel => return Ok(None),
                _ => {}
            }
        }
    }

    pub fn confirm(
        &mut self,
        section: &str,
        question: &str,
        choices: &[&str],
    ) -> Result<Option<usize>> {
        let mut cursor = 0;
        loop {
            self.draw(|frame| {
                let body = config_shell(
                    frame,
                    "config",
                    "Enter Select  ·  Esc Back",
                    section,
                    "",
                    "Review",
                );
                choice_dialog(frame, body, " CONFIRM ", question, choices, cursor);
            })?;
            match selection::choice(self.key()?.code, &mut cursor, choices.len()) {
                ChoiceAction::Accept => return Ok(Some(cursor)),
                ChoiceAction::Cancel => return Ok(None),
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Present validation diagnostics until the user returns to editing.
    pub fn validation_error(
        &mut self,
        error: &crate::AppError,
        tabs: &[&str],
        active_tab: usize,
        workspace: &str,
        config_dir: &str,
    ) -> Result<()> {
        let mut lines = vec![error.message.clone()];
        let fields = super::format::error_context_fields(error);
        if !fields.is_empty() {
            lines.push(String::new());
            lines.extend(
                fields
                    .into_iter()
                    .map(|(label, value)| format!("{label}: {value}")),
            );
        }
        let text = lines.join("\n");
        let mut scroll = 0u16;
        loop {
            let mut max_scroll = 0u16;
            self.draw(|frame| {
                let body = config_shell(
                    frame,
                    "CONFIG",
                    "Enter Select  ·  Esc Back",
                    workspace,
                    config_dir,
                    "Configuration was not saved",
                );
                let content = config_tabs(frame, body, tabs, active_tab);
                let block = theme::config_panel(theme::ERROR);
                let inner = block.inner(content);
                frame.render_widget(block, content);
                let regions = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(2), Constraint::Min(1)])
                    .split(inner);
                config_heading(
                    frame,
                    regions[0],
                    error
                        .title
                        .as_deref()
                        .unwrap_or("Configuration validation failed"),
                );
                let width = regions[1].width.max(1) as usize;
                let height = regions[1].height as usize;
                let wrapped = wrap_diagnostic(&text, width);
                max_scroll = wrapped.len().saturating_sub(height).min(u16::MAX as usize) as u16;
                render_text_viewport(
                    frame,
                    content,
                    regions[1],
                    wrapped.into_iter().map(Line::raw).collect(),
                    usize::from(scroll),
                );
            })?;
            match self.key()?.code {
                KeyCode::Enter | KeyCode::Esc => return Ok(()),
                KeyCode::Up => scroll = scroll.saturating_sub(1),
                KeyCode::Down => scroll = scroll.saturating_add(1).min(max_scroll),
                KeyCode::PageUp => scroll = scroll.saturating_sub(10),
                KeyCode::PageDown => scroll = scroll.saturating_add(10).min(max_scroll),
                KeyCode::Home => scroll = 0,
                KeyCode::End => scroll = max_scroll,
                _ => {}
            }
        }
    }

    pub(super) fn confirm_specification_move(&mut self, preview: &[String]) -> Result<bool> {
        if !self.config_preview(
            "Specification Move Preview",
            "Specifications",
            preview,
            "Enter Select  ·  Esc Cancel",
        )? {
            return Ok(false);
        }
        Ok(self.confirm(
            "CONFIG",
            "Move the listed specification files and update the workspace?",
            &["Cancel", "Move specifications"],
        )? == Some(1))
    }

    pub(super) fn config_preview(
        &mut self,
        title: &str,
        context: &str,
        lines: &[String],
        controls: &str,
    ) -> Result<bool> {
        self.config_preview_with_accent(title, context, lines, controls, TEAL)
    }

    pub(super) fn config_preview_with_accent(
        &mut self,
        title: &str,
        context: &str,
        lines: &[String],
        controls: &str,
        accent: Color,
    ) -> Result<bool> {
        let text = lines.join("\n");
        let controls = format!("↑/↓ Scroll  ·  PgUp/PgDn Page  ·  {controls}");
        let mut scroll = 0u16;
        loop {
            let mut max_scroll = 0u16;
            self.draw(|frame| {
                let body = config_shell(frame, "CONFIG", &controls, context, "", title);
                let block = theme::config_panel(accent);
                let inner = block.inner(body);
                frame.render_widget(block, body);
                let regions = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(2), Constraint::Min(1)])
                    .split(inner);
                config_heading(frame, regions[0], title);
                let lines = wrap_diagnostic(&text, regions[1].width.max(1) as usize);
                max_scroll = lines
                    .len()
                    .saturating_sub(regions[1].height as usize)
                    .min(u16::MAX as usize) as u16;
                render_text_viewport(
                    frame,
                    body,
                    regions[1],
                    lines.into_iter().map(Line::raw).collect(),
                    usize::from(scroll),
                );
            })?;
            match self.key()?.code {
                KeyCode::Esc => return Ok(false),
                KeyCode::Enter => return Ok(true),
                KeyCode::Up => scroll = scroll.saturating_sub(1),
                KeyCode::Down => scroll = scroll.saturating_add(1).min(max_scroll),
                KeyCode::PageUp => scroll = scroll.saturating_sub(10),
                KeyCode::PageDown => scroll = scroll.saturating_add(10).min(max_scroll),
                KeyCode::Home => scroll = 0,
                KeyCode::End => scroll = max_scroll,
                _ => {}
            }
        }
    }

    pub fn confirm_config_exit(
        &mut self,
        tabs: &[&str],
        active_tab: usize,
        choices: &[&str],
        workspace: &str,
        config_dir: &str,
        status: &str,
    ) -> Result<Option<usize>> {
        let mut cursor = 0;
        loop {
            self.draw(|frame| {
                let body = config_shell(
                    frame,
                    "config",
                    "Enter Select  ·  Esc Back",
                    workspace,
                    config_dir,
                    status,
                );
                let content = config_tabs(frame, body, tabs, active_tab);
                choice_dialog(frame, content, " EXIT ", "Exit options", choices, cursor);
            })?;
            match selection::choice(self.key()?.code, &mut cursor, choices.len()) {
                ChoiceAction::Accept => return Ok(Some(cursor)),
                ChoiceAction::Cancel => return Ok(None),
                _ => {}
            }
        }
    }

    pub fn prompt(&mut self, label: &str, initial: &str) -> Result<Option<String>> {
        let mut buffer = TextBuffer::new(initial);
        loop {
            self.draw(|frame| {
                let body = shell(
                    frame,
                    "INPUT",
                    "",
                    label,
                    "Type value  ·  Backspace Delete  ·  Enter Select  ·  Esc Cancel",
                    "Current project",
                    "Editing",
                );
                let [left, right] = columns(body);
                list(frame, left, "FIELD", &[label.to_owned()], 0, TEAL);
                let value = config_panel_body(frame, right, "VALUE", TEAL);
                super::field_panel::render_input(frame, value, &buffer);
            })?;
            match self.input()? {
                Input::Key(key) if key.code == KeyCode::Enter => {
                    return Ok(Some(buffer.value().trim().to_owned()));
                }
                Input::Key(key) if key.code == KeyCode::Esc => return Ok(None),
                input => buffer.input(input),
            }
        }
    }

    pub fn browse(&mut self, start: &Path, question: &str) -> Result<Option<PathBuf>> {
        let mut current = start.to_path_buf();
        let mut cursor = 0usize;
        let mut notice: Option<String> = None;
        loop {
            let dirs = directory_browser::directories(&current, None, true)
                .map_err(|e| err(10, format!("Cannot list {}: {e}", current.display())))?;
            let parent_allowed = current.parent().is_some();
            let rows = directory_browser::rows(&dirs, parent_allowed, None);
            cursor = cursor.min(rows.len() - 1);
            let selected_path = match cursor {
                1 if parent_allowed => current.parent().unwrap_or(&current).to_path_buf(),
                i if i > 0 && i < rows.len() - 1 => {
                    dirs[i - 1 - usize::from(parent_allowed)].clone()
                }
                _ => current.clone(),
            };
            let kind = if selected_path.join(".git").exists() {
                "Git checkout"
            } else {
                "Directory"
            };
            self.draw(|frame| {
                let body = shell(
                    frame,
                    "BROWSE",
                    "",
                    question,
                    "↑↓ Directory  ·  Enter Select  ·  ← Parent  ·  n New  ·  Esc Back",
                    &current.display().to_string(),
                    "Browsing",
                );
                let [left, right] = columns(body);
                config_browser(
                    frame,
                    left,
                    &current.display().to_string(),
                    &rows,
                    cursor,
                    true,
                    TEAL,
                );
                let path = selected_path.display().to_string();
                let mut lines = aligned_rows(&[("Path", path.as_str()), ("Type", kind)]);
                lines.push(format!("{} folders", dirs.len()));
                if let Some(message) = &notice {
                    lines.push(String::new());
                    lines.push(message.clone());
                }
                details(frame, right, "DIRECTORY DETAILS", &lines);
            })?;
            let key = self.key()?.code;
            match directory_browser::navigate(key, &mut current, &mut cursor, &dirs, parent_allowed)
            {
                directory_browser::Action::Cancel => return Ok(None),
                directory_browser::Action::Select => return Ok(Some(current)),
                directory_browser::Action::Create => {
                    self.bracketed_paste(true)?;
                    let name = self.prompt("New directory name", "");
                    self.bracketed_paste(false)?;
                    if let Some(name) = name? {
                        match directory_browser::create(&current, None, &name) {
                            Ok(path) => {
                                current = path;
                                cursor = 0;
                                notice = None;
                            }
                            Err(error) => notice = Some(error),
                        }
                    }
                }
                directory_browser::Action::Stay => {}
            }
        }
    }

    pub fn choose(
        &mut self,
        title: &str,
        rows: &[String],
        multi: bool,
        defaults: &[usize],
    ) -> Result<Option<Vec<usize>>> {
        if rows.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let mut cursor = defaults.first().copied().unwrap_or(0).min(rows.len() - 1);
        let mut selected = (0..rows.len())
            .map(|i| defaults.contains(&i))
            .collect::<Vec<_>>();
        loop {
            let display = rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    if multi {
                        format!("{} {row}", checkbox(selected[i]))
                    } else {
                        row.clone()
                    }
                })
                .collect::<Vec<_>>();
            self.draw(|frame| {
                let body = shell(
                    frame,
                    "SELECT",
                    "",
                    title,
                    if multi {
                        "↑↓ Move  ·  Enter Select  ·  Space Toggle  ·  Esc Back"
                    } else {
                        "↑↓ Move  ·  Enter Select  ·  Esc Back"
                    },
                    "Current project",
                    &format!("{} options", rows.len()),
                );
                let [left, right] = columns(body);
                list(frame, left, "OPTIONS", &display, cursor, TEAL);
                details(frame, right, "SELECTED", &[rows[cursor].clone()]);
            })?;
            match selection::choice(self.key()?.code, &mut cursor, rows.len()) {
                ChoiceAction::Toggle if multi => selected[cursor] = !selected[cursor],
                ChoiceAction::Accept => {
                    return Ok(Some(if multi {
                        selected
                            .iter()
                            .enumerate()
                            .filter_map(|(i, v)| v.then_some(i))
                            .collect()
                    } else {
                        vec![cursor]
                    }))
                }
                ChoiceAction::Cancel => return Ok(None),
                _ => {}
            }
        }
    }
}

impl Drop for Tui {
    fn drop(&mut self) {
        let _ = self.bracketed_paste(false);
        let _ = self.terminal.show_cursor();
        let _ = execute!(io::stderr(), LeaveAlternateScreen, cursor::Show);
        let _ = disable_raw_mode();
        ACTIVE.store(false, Ordering::Relaxed);
    }
}

pub struct Progress {
    tui: Tui,
    section: String,
    workspace: String,
    config_dir: Option<String>,
    steps: Vec<ProgressPhase>,
    current: usize,
    substeps: (usize, usize),
    inspected: Option<usize>,
    activity: ProgressActivity,
    finished: Option<String>,
    failed: bool,
    markers: std::collections::BTreeMap<usize, (usize, Option<usize>)>,
    inspected_task: Option<usize>,
}

pub const FINISHED_PROMPT: &str = "Finished. Press Enter to close.";

struct ProgressPhase {
    label: String,
    tasks: Vec<String>,
}

fn progress_rows(
    steps: &[ProgressPhase],
    current: usize,
    inspected: Option<usize>,
    failed: bool,
) -> (Vec<TreeRow>, usize) {
    let expanded = inspected.unwrap_or_else(|| current.min(steps.len().saturating_sub(1)));
    let mut rows = Vec::new();
    let mut selected = 0;
    for (index, phase) in steps.iter().enumerate() {
        let label = format!(
            "{} {}",
            if index < current {
                "✓"
            } else if index == current {
                if failed {
                    "✗"
                } else {
                    "●"
                }
            } else {
                "○"
            },
            phase.label
        );
        if index != expanded {
            rows.push(TreeRow::Root(label));
            continue;
        }
        selected = rows.len();
        if phase.tasks.is_empty() {
            rows.push(TreeRow::Root(label));
            continue;
        }
        rows.push(TreeRow::Expanded(label));
        for (task, name) in phase.tasks.iter().enumerate() {
            let last = task + 1 == phase.tasks.len();
            let active = index == current && last;
            if active {
                selected = rows.len();
            }
            let marker = if active {
                if failed {
                    "✗"
                } else {
                    "●"
                }
            } else {
                "✓"
            };
            rows.push(TreeRow::branch(&format!("{marker} {name}"), &[], last));
        }
    }
    (rows, selected)
}

#[derive(Default)]
struct ProgressActivity {
    messages: Vec<(ActivityLevel, String)>,
    rows: Vec<ActivityRow>,
    width: usize,
    offset: Option<usize>,
    last_offset: usize,
    phase: Option<usize>,
    task: Option<usize>,
    phase_warned: bool,
    jump_to: Option<usize>,
}

struct ActivityRow {
    message_index: usize,
    first: bool,
    text: String,
}

const ACTIVITY_STATUS_WIDTH: usize = 8; // [ERROR] and one space

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivityLevel {
    Plain,
    Info,
    Work,
    Done,
    Warning,
    Error,
}

impl ActivityLevel {
    fn status(self) -> (&'static str, Style) {
        let (label, color) = match self {
            Self::Plain => ("", TEXT),
            Self::Info => ("INFO", DIM),
            Self::Work => ("WORK", TEAL),
            Self::Done => ("DONE", LIME),
            Self::Warning => ("WARN", theme::STATUS_YELLOW),
            Self::Error => ("ERROR", RED),
        };
        (
            label,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )
    }

    fn message_style(self) -> Style {
        match self {
            Self::Warning | Self::Error => self.status().1,
            _ => Style::default().fg(TEXT),
        }
    }
}

fn activity_rows(
    index: usize,
    level: ActivityLevel,
    message: &str,
    width: usize,
) -> impl Iterator<Item = ActivityRow> {
    let indent = activity_indent(level, width);
    wrap_diagnostic(message, width - indent)
        .into_iter()
        .enumerate()
        .map(move |(row, text)| ActivityRow {
            message_index: index,
            first: row == 0,
            text,
        })
}

fn activity_indent(level: ActivityLevel, width: usize) -> usize {
    if level != ActivityLevel::Plain && width > ACTIVITY_STATUS_WIDTH {
        ACTIVITY_STATUS_WIDTH
    } else {
        0
    }
}

impl ProgressActivity {
    fn push(&mut self, message: impl Into<String>) {
        self.push_with_level(ActivityLevel::Info, message);
    }

    fn push_with_level(&mut self, level: ActivityLevel, message: impl Into<String>) -> usize {
        let index = self.messages.len();
        let message = message.into();
        if self.width > 0 {
            self.rows
                .extend(activity_rows(index, level, &message, self.width));
        }
        self.messages.push((level, message));
        index
    }

    fn start_phase(&mut self, label: &str) {
        self.finish_phase(ActivityLevel::Done);
        self.phase = Some(self.push_with_level(ActivityLevel::Work, label));
    }

    fn start_task(&mut self, message: &str) {
        self.finish_task(ActivityLevel::Done);
        self.task = Some(self.push_with_level(ActivityLevel::Work, message));
    }

    fn finish_task(&mut self, level: ActivityLevel) {
        if let Some(task) = self.task.take() {
            self.messages[task].0 = level;
        }
    }

    fn finish_phase(&mut self, level: ActivityLevel) {
        self.finish_task(level);
        if let Some(phase) = self.phase.take() {
            self.messages[phase].0 = if self.phase_warned && level == ActivityLevel::Done {
                ActivityLevel::Warning
            } else {
                level
            };
        }
        self.phase_warned = false;
    }

    fn warning(&mut self, message: &str) {
        self.phase_warned = true;
        self.push_with_level(ActivityLevel::Warning, message);
    }

    fn scroll(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        let current = self.offset.unwrap_or(self.last_offset);
        let next = match key.code {
            KeyCode::Up => current.saturating_sub(1),
            KeyCode::Down => current.saturating_add(1),
            _ => return false,
        };
        self.offset = (next < self.last_offset).then_some(next);
        self.jump_to = None;
        true
    }

    fn jump_to_message(&mut self, index: usize) {
        self.jump_to = Some(index);
    }

    fn render(&mut self, frame: &mut Frame<'_>, panel: Rect, content: Rect) {
        if content.width == 0 || content.height == 0 {
            return;
        }
        let width = usize::from(content.width);
        if width != self.width {
            self.width = width;
            self.rows = self
                .messages
                .iter()
                .enumerate()
                .flat_map(|(index, (level, message))| activity_rows(index, *level, message, width))
                .collect();
        }
        let height = usize::from(content.height);
        self.last_offset = self.rows.len().saturating_sub(height);
        if let Some(index) = self.jump_to.take() {
            if let Some(row) = self.rows.iter().position(|row| row.message_index == index) {
                self.offset = Some(row.min(self.last_offset));
            }
        }
        let offset = self
            .offset
            .unwrap_or(self.last_offset)
            .min(self.last_offset);
        self.offset = (offset < self.last_offset).then_some(offset);
        let lines: Vec<_> = self
            .rows
            .iter()
            .skip(offset)
            .take(height)
            .map(|row| {
                let level = self.messages[row.message_index].0;
                let indent = activity_indent(level, width);
                let message = Span::styled(row.text.as_str(), level.message_style());
                if indent == 0 {
                    return Line::from(message);
                }
                let (label, style) = level.status();
                let status = if row.first {
                    format!("[{label:<5}] ")
                } else {
                    " ".repeat(indent)
                };
                Line::from(vec![Span::styled(status, style), message])
            })
            .collect();
        frame.render_widget(
            Paragraph::new(lines).style(Style::default().fg(TEXT)),
            content,
        );
        if self.last_offset > 0 {
            config_scrollbar(frame, panel, content, self.rows.len(), offset, height);
        }
    }
}

impl Progress {
    pub fn start(section: &str, workspace: &str, steps: &[&str]) -> Result<Option<Self>> {
        Self::start_inner(section, workspace, None, steps)
    }

    pub fn start_with_config(
        section: &str,
        workspace: &str,
        config_dir: &str,
        steps: &[&str],
    ) -> Result<Option<Self>> {
        Self::start_inner(section, workspace, Some(config_dir), steps)
    }

    fn start_inner(
        section: &str,
        workspace: &str,
        config_dir: Option<&str>,
        steps: &[&str],
    ) -> Result<Option<Self>> {
        if !available() {
            return Ok(None);
        }
        let mut progress = Self {
            tui: Tui::new()?,
            section: section.to_owned(),
            workspace: workspace.to_owned(),
            config_dir: config_dir.map(str::to_owned),
            steps: steps
                .iter()
                .map(|label| ProgressPhase {
                    label: (*label).into(),
                    tasks: Vec::new(),
                })
                .collect(),
            current: 0,
            substeps: (0, 0),
            inspected: None,
            activity: ProgressActivity::default(),
            finished: None,
            failed: false,
            markers: Default::default(),
            inspected_task: None,
        };
        if let Some(phase) = progress.steps.first() {
            progress.activity.start_phase(&phase.label);
            if let Some(marker) = progress.activity.phase {
                progress.markers.insert(marker, (0, None));
            }
        }
        progress.draw()?;
        Ok(Some(progress))
    }

    fn draw(&mut self) -> Result<()> {
        if self.finished.is_none() {
            // Process scrolling at each live progress update without blocking the command.
            while event::poll(Duration::ZERO)
                .map_err(|error| err(2, format!("Cannot poll terminal input: {error}")))?
            {
                if let Event::Key(key) = event::read()
                    .map_err(|error| err(2, format!("Cannot read terminal key: {error}")))?
                {
                    if self.activity.scroll(key) {
                        self.follow_log_position();
                    }
                }
            }
            if self.activity.offset.is_none() {
                self.inspected = None;
                self.inspected_task = None;
            }
        }
        let section = self.section.clone();
        let workspace = self.workspace.clone();
        let config_dir = self.config_dir.clone();
        let total = self.steps.len();
        let percent =
            crate::progress::percentage(self.current, total, self.substeps.0, self.substeps.1);
        let (rows, mut selected) =
            progress_rows(&self.steps, self.current, self.inspected, self.failed);
        if let (Some(phase), Some(task)) = (self.inspected, self.inspected_task) {
            selected = self.steps[..phase].iter().map(|_| 1usize).sum::<usize>() + 1 + task;
        }
        let current = self.current;
        let activity = &mut self.activity;
        let finished = self.finished.clone();
        let keys = if finished.is_some() {
            "↑/↓ Scroll  ·  Enter Select"
        } else {
            "↑/↓ Scroll"
        };
        let failed = self.failed;
        self.tui.draw(|frame| {
            if let Some(config_dir) = config_dir {
                let status = finished
                    .as_deref()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{current} / {total} complete"));
                let body = config_shell(frame, &section, keys, &workspace, &config_dir, &status);
                render_progress_columns(
                    frame,
                    progress_body(body),
                    &rows,
                    selected,
                    percent,
                    activity,
                    failed,
                );
                return;
            }
            let body = shell(
                frame,
                &section,
                if failed {
                    "ATTENTION"
                } else if finished.is_some() {
                    "COMPLETE"
                } else {
                    "IN PROGRESS"
                },
                &format!(
                    "{}{}",
                    section.to_lowercase(),
                    if finished.is_some() {
                        " complete"
                    } else {
                        " in progress"
                    }
                ),
                keys,
                &workspace,
                finished
                    .as_deref()
                    .unwrap_or(&format!("{current} / {total} complete")),
            );
            render_progress_columns(frame, body, &rows, selected, percent, activity, failed);
        })
    }

    pub fn note(&mut self, message: impl Into<String>) -> Result<()> {
        self.activity.push(message);
        self.draw()
    }

    pub fn warning(&mut self, message: &str) -> Result<()> {
        self.activity.warning(message);
        self.draw()
    }

    pub fn failed_check(&mut self, check: &crate::Check) {
        let marker = self.activity.push_with_level(
            ActivityLevel::Error,
            format!("[{}] {}", check.id, check.message),
        );
        if let Some(phase) = check
            .phase
            .and_then(|label| self.steps.iter().position(|step| step.label == label))
        {
            let task = check.task.as_ref().and_then(|label| {
                self.steps[phase]
                    .tasks
                    .iter()
                    .position(|task| task == label)
            });
            self.markers.insert(marker, (phase, task));
        }
    }

    pub fn show_error<T>(view: Option<&mut Self>, result: Result<T>) -> Result<T> {
        if let (Some(view), Err(error)) = (view, &result) {
            view.activity.push_with_level(
                ActivityLevel::Error,
                match &error.title {
                    Some(title) => format!("{title}\n{}", error.message),
                    None => error.message.clone(),
                },
            );
            for (label, value) in super::format::error_context_fields(error) {
                view.activity
                    .push_with_level(ActivityLevel::Error, format!("{label}: {value}"));
            }
            // Preserve the command error even if the terminal can no longer display it.
            let _ = view.fail_and_wait(format!("{} failed", view.section));
        }
        result
    }

    pub fn report(&mut self, update: Update<'_>) -> Result<()> {
        match update {
            Update::Phase(label) => {
                if let Some(index) = self.steps.iter().position(|phase| phase.label == label) {
                    self.select_phase(index);
                } else {
                    self.activity.push(label);
                }
            }
            Update::Task { label, message } => {
                if let Some(phase) = self.steps.get_mut(self.current) {
                    if phase.tasks.last().is_none_or(|last| last != label) {
                        phase.tasks.push(label.into());
                    }
                }
                self.activity.start_task(message);
                if let (Some(phase), Some(marker)) =
                    (self.steps.get(self.current), self.activity.task)
                {
                    if let Some(task) = phase.tasks.len().checked_sub(1) {
                        self.markers.insert(marker, (self.current, Some(task)));
                    }
                }
            }
            Update::TaskFinished {
                warning: Some(message),
            } => {
                self.activity.finish_task(ActivityLevel::Warning);
                self.activity.warning(message);
            }
            Update::TaskFinished { warning: None } => {
                self.activity.finish_task(ActivityLevel::Done);
            }
            Update::Substeps { completed, total } => {
                self.substeps = (completed.min(total), total);
            }
            Update::Warning(message) => self.activity.warning(message),
            Update::Detail(message) => self.activity.push(message),
            Update::Done(message) => {
                self.activity.push_with_level(ActivityLevel::Done, message);
            }
            Update::Finding(check) => {
                if check.status == "FAIL" {
                    self.failed_check(check);
                } else if check.status == "INFO" || check.id.starts_with("marketplace.agentenv.") {
                    self.activity
                        .push(format!("{} {} · {}", check.status, check.id, check.message));
                }
            }
        }
        self.draw()
    }

    pub fn advance(&mut self) -> Result<()> {
        self.select_phase((self.current + 1).min(self.steps.len()));
        self.draw()
    }

    fn select_phase(&mut self, index: usize) {
        if self.current == index {
            return;
        }
        self.current = index;
        self.substeps = (0, 0);
        if let Some(phase) = self.steps.get(index) {
            self.activity.start_phase(&phase.label);
            if let Some(marker) = self.activity.phase {
                self.markers.insert(marker, (index, None));
            }
        } else {
            self.activity.finish_phase(ActivityLevel::Done);
        }
    }

    pub fn finish_and_wait(&mut self, status: impl Into<String>) -> Result<()> {
        self.select_phase(self.steps.len());
        self.wait_for_close(status)
    }

    pub fn fail_and_wait(&mut self, status: impl Into<String>) -> Result<()> {
        self.failed = true;
        if let Some(marker) = self
            .activity
            .messages
            .iter()
            .position(|(level, _)| *level == ActivityLevel::Error)
        {
            self.activity.jump_to_message(marker);
            if let Some(&(phase, task)) = self.markers.get(&marker) {
                self.inspected = Some(phase);
                self.inspected_task = task;
            }
        }
        self.activity.finish_phase(ActivityLevel::Error);
        self.wait_for_close(status)
    }

    fn wait_for_close(&mut self, status: impl Into<String>) -> Result<()> {
        self.finished = Some(status.into());
        self.activity.push_with_level(ActivityLevel::Plain, "");
        self.activity
            .push_with_level(ActivityLevel::Plain, FINISHED_PROMPT);
        self.draw()?;
        loop {
            match event::read()
                .map_err(|error| err(2, format!("Cannot read terminal key: {error}")))?
            {
                Event::Key(key)
                    if key.code == KeyCode::Enter && key.kind == KeyEventKind::Press =>
                {
                    return Ok(())
                }
                Event::Key(key) if self.activity.scroll(key) => {
                    self.follow_log_position();
                    self.draw()?;
                }
                Event::Resize(_, _) => self.draw()?,
                _ => {}
            }
        }
    }

    fn follow_log_position(&mut self) {
        let offset = self.activity.offset.unwrap_or(self.activity.last_offset);
        let Some(row) = self.activity.rows.get(offset) else {
            return;
        };
        if let Some((_, &(phase, task))) = self.markers.range(..=row.message_index).next_back() {
            self.inspected = Some(phase);
            self.inspected_task = task;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_progress_columns(
    frame: &mut Frame<'_>,
    area: Rect,
    rows: &[TreeRow],
    selected: usize,
    percent: u16,
    activity: &mut ProgressActivity,
    failed: bool,
) {
    let [panels, _, indicator, _] = progress_regions(area);
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(30),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(panels);
    config_tree_list(
        frame,
        columns[0],
        "STEPS",
        rows,
        selected,
        true,
        if failed { RED } else { TEAL },
    );
    render_activity_panel(frame, columns[2], activity, failed);
    render_progress_indicator(frame, indicator, percent, failed);
}

pub(super) fn render_source_progress(
    frame: &mut Frame<'_>,
    area: Rect,
    current: usize,
    subjects: &[Vec<String>],
    messages: &[String],
) {
    let total = subjects.len();
    let mut rows = Vec::new();
    let mut selected = None;
    for (heading, prefix) in [
        ("Marketplaces", "marketplace "),
        ("Skills", "skill "),
        ("Other sources", ""),
    ] {
        let mut entries = Vec::new();
        for (index, labels) in subjects.iter().enumerate() {
            for label in labels {
                let name = if prefix.is_empty() {
                    if label.starts_with("marketplace ") || label.starts_with("skill ") {
                        None
                    } else {
                        Some(label.as_str())
                    }
                } else {
                    label.strip_prefix(prefix)
                };
                if let Some(name) = name {
                    entries.push((index, name));
                }
            }
        }
        if entries.is_empty() {
            continue;
        }
        rows.push(TreeRow::Expanded(heading.into()));
        for (position, (index, name)) in entries.iter().enumerate() {
            let marker = if index + 1 < current {
                "✓"
            } else if index + 1 == current {
                "●"
            } else {
                "○"
            };
            if index + 1 == current && selected.is_none() {
                selected = Some(rows.len());
            }
            rows.push(TreeRow::branch(
                &format!("{marker} {name}"),
                &[],
                position + 1 == entries.len(),
            ));
        }
    }
    let mut activity = ProgressActivity::default();
    for (heading, prefix) in [
        ("Marketplaces", "marketplace "),
        ("Skills", "skill "),
        ("Other sources", ""),
    ] {
        let indices: Vec<_> = subjects
            .iter()
            .enumerate()
            .filter_map(|(index, labels)| {
                labels
                    .iter()
                    .any(|label| {
                        if prefix.is_empty() {
                            !label.starts_with("marketplace ") && !label.starts_with("skill ")
                        } else {
                            label.starts_with(prefix)
                        }
                    })
                    .then_some(index)
            })
            .collect();
        if indices.is_empty() {
            continue;
        }
        let level = if indices.iter().all(|index| index + 1 < current) {
            ActivityLevel::Done
        } else if indices.iter().any(|index| *index < current) {
            ActivityLevel::Work
        } else {
            ActivityLevel::Info
        };
        activity.push_with_level(level, format!("Refresh {heading}"));
    }
    for (index, message) in messages.iter().enumerate() {
        activity.push_with_level(
            if index + 1 == current {
                ActivityLevel::Work
            } else {
                ActivityLevel::Done
            },
            message,
        );
    }
    render_progress_columns(
        frame,
        area,
        &rows,
        selected.unwrap_or(0),
        crate::progress::percentage(current.saturating_sub(1), total, 0, 0),
        &mut activity,
        false,
    );
}

fn progress_regions(area: Rect) -> [Rect; 4] {
    Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area)
}

// The progress layout includes the separator immediately above the footer.
pub(super) fn progress_body(area: Rect) -> Rect {
    Rect::new(area.x, area.y, area.width, area.height.saturating_add(1))
}

fn render_progress_indicator(frame: &mut Frame<'_>, area: Rect, percent: u16, failed: bool) {
    frame.render_widget(
        Gauge::default()
            .gauge_style(
                Style::default()
                    .fg(if failed { RED } else { LIME })
                    .bg(FOCUS),
            )
            .percent(percent),
        area,
    );
}

fn render_activity_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    activity: &mut ProgressActivity,
    failed: bool,
) {
    let panel = theme::config_panel(if failed { RED } else { theme::FOCUSED_BORDER });
    let inner = panel.inner(area);
    frame.render_widget(panel, area);
    let [heading, content] =
        Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).areas(inner);
    config_heading(frame, heading, "ACTIVITY");
    activity.render(frame, area, content);
}

#[cfg(test)]
fn render_progress_output(
    frame: &mut Frame<'_>,
    area: Rect,
    steps: usize,
    current: usize,
    activity: &mut ProgressActivity,
    failed: bool,
) {
    let [panels, _, indicator, _] = progress_regions(area);
    render_activity_panel(frame, panels, activity, failed);
    render_progress_indicator(
        frame,
        indicator,
        crate::progress::percentage(current, steps, 0, 0),
        failed,
    );
}

fn rule_text(character: char, width: u16) -> String {
    let symbol = character.to_string();
    let symbol_width = Span::raw(symbol.as_str()).width().max(1);
    let width = width as usize;
    format!(
        "{}{}",
        symbol.repeat(width / symbol_width),
        " ".repeat(width % symbol_width)
    )
}

fn chrome_background(frame: &mut Frame<'_>, area: Rect, background: Color, header: bool) {
    frame.render_widget(
        Block::default().style(Style::default().bg(background)),
        area,
    );
    if area.height > 0 {
        let y = if header { area.bottom() - 1 } else { area.y };
        let rule = Rect::new(area.x, y, area.width, 1);
        frame.render_widget(
            Paragraph::new(rule_text(if header { '▁' } else { '▔' }, area.width))
                .style(Style::default().fg(LIME).bg(background)),
            rule,
        );
    }
}

fn below_top_edge(area: Rect) -> Rect {
    Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    )
}

pub fn shell(
    frame: &mut Frame<'_>,
    section: &str,
    step: &str,
    question: &str,
    keys: &str,
    workspace: &str,
    status: &str,
) -> Rect {
    let keys = selection::prioritize_escape(keys);
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(2),
            Constraint::Min(5),
            Constraint::Length(4),
        ])
        .split(area);
    let inner = vertical[0];
    let header_inner = Rect::new(
        inner.x,
        inner.y.saturating_add(1),
        inner.width,
        1.min(inner.height.saturating_sub(1)),
    );
    chrome_background(frame, vertical[0], HEADER, true);
    let head_row = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(68), Constraint::Min(1)])
        .split(header_inner);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                "  ◆  ",
                Style::default().fg(LIME).add_modifier(Modifier::BOLD),
            ),
            Span::styled("│  ", Style::default().fg(LINE)),
            Span::styled(
                "agentenv  ",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                concat!("·  version: ", env!("CARGO_PKG_VERSION"), "  "),
                Style::default().fg(DIM),
            ),
            Span::styled(format!("·  ● {status}  "), Style::default().fg(TEAL)),
            theme::badge(section.to_uppercase()),
        ]))
        .style(Style::default().bg(HEADER)),
        head_row[0],
    );
    frame.render_widget(
        Paragraph::new(step.to_owned())
            .alignment(ratatui::layout::Alignment::Right)
            .style(Style::default().fg(DIM).bg(HEADER)),
        head_row[1],
    );
    frame.render_widget(
        Paragraph::new(format!("  {question}"))
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(LINE)),
            )
            .style(
                Style::default()
                    .fg(TEXT)
                    .bg(BG)
                    .add_modifier(Modifier::BOLD),
            ),
        vertical[1],
    );
    let footer_inner = below_top_edge(vertical[3]);
    chrome_background(frame, vertical[3], FOOTER, false);
    let [context, legend] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(footer_inner);
    frame.render_widget(
        Paragraph::new(format!("Workspace  {workspace}"))
            .style(Style::default().fg(TEXT).bg(FOOTER)),
        context,
    );
    frame.render_widget(
        Paragraph::new(footer_legend_text(&keys, legend.width))
            .wrap(Wrap { trim: true })
            .style(Style::default().bg(FOOTER)),
        legend,
    );
    vertical[2]
}

fn footer_legend(keys: &str) -> Line<'_> {
    footer_legend_hints(keys.split('·').map(str::trim).filter(|s| !s.is_empty()))
}

fn footer_legend_hints<'a>(labels: impl IntoIterator<Item = &'a str>) -> Line<'a> {
    let mut hints = Vec::new();
    for (i, hint) in labels.into_iter().enumerate() {
        if i > 0 {
            hints.push(Span::styled("  ·  ", Style::default().fg(DIM)));
        }
        let (key, action) = hint.split_once(' ').unwrap_or((hint, ""));
        hints.push(Span::styled(key, Style::default().fg(TEXT)));
        let underline = (key == "F2" && action == "Save")
            || (key == "F11" && action == "Refresh Metadata")
            || (key == "F7" && action == "Add")
            || (key == "F8" && action == "Delete");
        hints.push(Span::styled(" ", Style::default().fg(DIM)));
        if underline {
            let (initial, rest) = action.split_at(1);
            hints.push(Span::styled(
                initial,
                Style::default().fg(DIM).add_modifier(Modifier::UNDERLINED),
            ));
            hints.push(Span::styled(rest, Style::default().fg(DIM)));
        } else {
            hints.push(Span::styled(action, Style::default().fg(DIM)));
        }
    }
    Line::from(hints)
}

fn footer_legend_text(keys: &str, width: u16) -> Text<'_> {
    if keys.contains("Space Toggle") {
        let mut lines = Vec::new();
        let mut hints = Vec::new();
        let mut used = 0;
        for hint in keys
            .split('·')
            .map(str::trim)
            .filter(|hint| !hint.is_empty())
        {
            let hint_width = Span::raw(hint).width();
            let next_width = used + usize::from(!hints.is_empty()) * 5 + hint_width;
            if !hints.is_empty() && next_width > usize::from(width) {
                lines.push(footer_legend_hints(hints.drain(..)));
                used = 0;
            }
            used += usize::from(!hints.is_empty()) * 5 + hint_width;
            hints.push(hint);
        }
        lines.push(footer_legend_hints(hints));
        return Text::from(lines);
    }
    Text::from(footer_legend(keys))
}

pub fn config_id(root: &Path, id: Option<&str>) -> String {
    id.filter(|id| !id.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            root.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "new-project".into())
        })
}

pub fn config_shell(
    frame: &mut Frame<'_>,
    tool: &str,
    keys: &str,
    workspace: &str,
    config_id: &str,
    status: &str,
) -> Rect {
    config_shell_with_metadata(frame, tool, keys, workspace, config_id, status, None)
}

pub(super) struct MetadataFooter<'a> {
    pub updated: &'a str,
    pub can_refresh: bool,
}

pub(super) fn config_shell_with_metadata(
    frame: &mut Frame<'_>,
    tool: &str,
    keys: &str,
    workspace: &str,
    config_id: &str,
    status: &str,
    metadata: Option<MetadataFooter<'_>>,
) -> Rect {
    let keys = selection::prioritize_escape(keys);
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);
    let regions = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(5),
        ])
        .split(area.inner(ratatui::layout::Margin::new(1, 1)));

    let inner = regions[0].inner(ratatui::layout::Margin::new(1, 0));
    let header_inner = Rect::new(
        inner.x,
        inner.y,
        inner.width,
        3.min(inner.height.saturating_sub(1)),
    );
    chrome_background(frame, regions[0], CHROME, true);
    let header_parts = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(2),
            Constraint::Length(
                (tool
                    .chars()
                    .count()
                    .saturating_add(4)
                    .max(if header_inner.width < 72 { 8 } else { 14 }) as u16)
                    .min(header_inner.width.saturating_sub(3)),
            ),
        ])
        .split(header_inner);
    let compact_header = header_parts[0].width < 45;
    let mut branding = Vec::new();
    if !compact_header {
        branding.extend([
            Span::styled(
                ">_ ",
                Style::default().fg(LIME).add_modifier(Modifier::BOLD),
            ),
            Span::styled("│", Style::default().fg(LINE)),
            Span::raw("  "),
        ]);
    }
    branding.extend([
        Span::styled(
            "agentenv",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            if compact_header {
                concat!(" · version: ", env!("CARGO_PKG_VERSION"))
            } else {
                concat!("  ·  version: ", env!("CARGO_PKG_VERSION"))
            },
            Style::default().fg(DIM),
        ),
        Span::styled(
            if compact_header {
                format!(" · ● {status}")
            } else {
                format!("  ·  ● {status}")
            },
            Style::default().fg(TEAL),
        ),
    ]);
    frame.render_widget(
        Paragraph::new(Line::from(branding)).style(Style::default().bg(CHROME)),
        Rect::new(
            header_parts[0].x,
            header_parts[0].y.saturating_add(1),
            header_parts[0].width,
            1.min(header_parts[0].height),
        ),
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            tool.to_owned(),
            Style::default()
                .fg(theme::FOCUSED_BORDER)
                .add_modifier(Modifier::BOLD),
        )))
        .alignment(ratatui::layout::Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme::FOCUSED_BORDER)),
        )
        .style(Style::default().bg(CHROME)),
        header_parts[2],
    );

    let footer_inner = below_top_edge(regions[4]).inner(ratatui::layout::Margin::new(1, 0));
    chrome_background(frame, regions[4], CHROME, false);
    let footer_rows: [Rect; 3] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(footer_inner);
    let mut context = Vec::new();
    if !workspace.is_empty() {
        context.push(Span::styled("Workspace  ", Style::default().fg(DIM)));
        context.push(Span::styled(
            workspace.to_owned(),
            Style::default().fg(TEXT),
        ));
    }
    if !config_id.is_empty() {
        if !context.is_empty() {
            context.push(Span::styled("  ·  ", Style::default().fg(DIM)));
        }
        context.push(Span::styled("Config  ", Style::default().fg(DIM)));
        context.push(Span::styled(
            config_id.to_owned(),
            Style::default().fg(TEXT),
        ));
    }
    let mut context_area = footer_rows[0];
    let mut legend_area = footer_rows[2];
    if let Some(metadata) = metadata {
        let updated = Line::styled(metadata.updated, Style::default().fg(DIM));
        let width = (updated.width() as u16).min(context_area.width);
        let updated_area = Rect::new(
            context_area.right().saturating_sub(width),
            context_area.y,
            width,
            context_area.height,
        );
        context_area.width = context_area.width.saturating_sub(width + 1);
        frame.render_widget(
            Paragraph::new(updated)
                .alignment(ratatui::layout::Alignment::Right)
                .style(Style::default().bg(CHROME)),
            updated_area,
        );
        let refresh_label = "F11 Refresh Metadata";
        let shortcut = if metadata.can_refresh {
            footer_legend(refresh_label)
        } else {
            Line::styled(refresh_label, Style::default().fg(DIM))
        };
        let toggle_needs_space = keys.split_once("Space Toggle").is_some_and(|(prefix, _)| {
            Span::raw(format!("{prefix}Space Toggle")).width()
                > usize::from(legend_area.width).saturating_sub(shortcut.width() + 1)
        });
        let shortcut_row = if toggle_needs_space {
            footer_rows[1]
        } else {
            legend_area
        };
        let width = (shortcut.width() as u16).min(shortcut_row.width);
        let shortcut_area = Rect::new(
            shortcut_row.right().saturating_sub(width),
            shortcut_row.y,
            width,
            1.min(shortcut_row.height),
        );
        if !toggle_needs_space {
            legend_area.width = legend_area.width.saturating_sub(width + 1);
        }
        frame.render_widget(
            Paragraph::new(shortcut)
                .alignment(ratatui::layout::Alignment::Right)
                .style(Style::default().bg(CHROME)),
            shortcut_area,
        );
    }
    frame.render_widget(
        Paragraph::new(Line::from(context)).style(Style::default().bg(CHROME)),
        context_area,
    );
    frame.render_widget(
        Paragraph::new(footer_legend_text(&keys, legend_area.width))
            .wrap(Wrap { trim: true })
            .style(Style::default().bg(CHROME)),
        legend_area,
    );
    regions[2]
}

pub fn config_tabs(frame: &mut Frame<'_>, area: Rect, tabs: &[&str], selected: usize) -> Rect {
    let [tab_row, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(area)
        .as_ref()
        .try_into()
        .expect("tab row and content");
    let widths = vec![Constraint::Ratio(1, tabs.len() as u32); tabs.len()];
    let tab_areas = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(widths)
        .split(tab_row);
    for (index, (tab, tab_area)) in tabs.iter().zip(tab_areas.iter()).enumerate() {
        let active = index == selected;
        let label = Span::styled(
            if active {
                format!("  {tab}  ")
            } else {
                format!(" {tab} ")
            },
            Style::default()
                .fg(if active { LIME } else { DIM })
                .add_modifier(if active {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        );
        let tab_widget = if active {
            Paragraph::new(Text::from(vec![Line::default(), Line::from(label)]))
                .style(Style::default().bg(FOCUS))
        } else {
            Paragraph::new(Line::from(label))
                .block(
                    Block::default()
                        .borders(Borders::LEFT | Borders::TOP | Borders::RIGHT)
                        .border_style(Style::default().fg(FOCUS)),
                )
                .style(Style::default().bg(BG))
        };
        frame.render_widget(tab_widget, *tab_area);
    }
    frame.render_widget(Block::default().style(Style::default().bg(FOCUS)), content);
    content.inner(ratatui::layout::Margin {
        horizontal: 1,
        vertical: 1,
    })
}

pub fn columns(area: Rect) -> [Rect; 2] {
    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(38),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(area);
    [panes[0], panes[2]]
}

pub fn config_columns(area: Rect) -> [Rect; 2] {
    config_navigation_columns(area)
}

pub fn config_navigation_columns(area: Rect) -> [Rect; 2] {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(40),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(area);
    [columns[0], columns[2]]
}

pub(super) fn config_heading(frame: &mut Frame<'_>, area: Rect, title: &str) {
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            crate::git_url::redact(title).to_uppercase(),
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )))
        .style(Style::default().bg(PANEL)),
        area,
    );
}

fn choice_dialog(
    frame: &mut Frame<'_>,
    content: Rect,
    title: &str,
    question: &str,
    choices: &[&str],
    cursor: usize,
) {
    frame.render_widget(Clear, content);
    frame.render_widget(Block::default().style(Style::default().bg(BG)), content);
    let width = 72.min(content.width.saturating_sub(4)).min(content.width);
    let question_rows = wrap_diagnostic(question, usize::from(width.saturating_sub(4)))
        .len()
        .min(u16::MAX as usize) as u16;
    let height = (u16::try_from(choices.len().saturating_add(5))
        .unwrap_or(u16::MAX)
        .saturating_add(question_rows))
    .min(content.height.saturating_sub(2))
    .min(content.height);
    let dialog = Rect::new(
        content.x + content.width.saturating_sub(width) / 2,
        content.y + content.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(TEAL))
        .padding(Padding::new(1, 1, 1, 1))
        .style(Style::default().fg(TEXT).bg(PANEL));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let content_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(question_rows.max(2)),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(inner);
    frame.render_widget(
        Paragraph::new(question)
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(TEXT).bg(PANEL)),
        content_rows[0],
    );
    let items = choices
        .iter()
        .copied()
        .map(ListItem::new)
        .collect::<Vec<_>>();
    let mut state = ListState::default();
    state.select(Some(cursor));
    frame.render_stateful_widget(
        List::new(items)
            .highlight_symbol("▸ ")
            .highlight_style(Style::default().fg(LIME).add_modifier(Modifier::BOLD))
            .style(Style::default().fg(TEXT).bg(PANEL)),
        content_rows[2],
        &mut state,
    );
}

pub(super) fn config_panel_body(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    accent: Color,
) -> Rect {
    let block = theme::config_panel(accent);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [heading, content] =
        Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).areas(inner);
    config_heading(frame, heading, title);
    content
}

pub fn config_list(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    items: &[String],
    selected: usize,
    focused: bool,
    accent: Color,
) {
    render_config_list(
        frame,
        area,
        title,
        items
            .iter()
            .map(|item| (item.as_str(), String::new(), true)),
        selected,
        focused,
        accent,
    );
}

pub fn config_workspace_list(
    frame: &mut Frame<'_>,
    area: Rect,
    entries: &[(String, String, bool)],
    selected: usize,
) {
    let mut rows = Vec::new();
    let mut selected_row = usize::MAX;
    for (index, (name, id, active)) in entries.iter().enumerate() {
        if index == selected {
            selected_row = rows.len();
        }
        rows.push((name.clone(), true));
        rows.push((format!("  ({id})"), false));
        if *active && index + 1 < entries.len() {
            rows.push((String::new(), false));
        }
    }
    render_config_list(
        frame,
        area,
        "WORKSPACES",
        rows.iter()
            .map(|(label, marker)| (label.as_str(), String::new(), *marker)),
        selected_row,
        true,
        TEAL,
    );
}

pub fn config_scrolled_details(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    fields: &[(String, String)],
    offset: usize,
) -> usize {
    let content = config_panel_body(frame, area, title, theme::INSPECTOR_ACCENT);
    let width = usize::from(content.width.saturating_sub(1)).max(1);
    let lines = fields
        .iter()
        .flat_map(|(label, value)| {
            if label.is_empty() {
                vec![Line::default()]
            } else {
                let label_width = key_column_width(fields).min(width / 2);
                let prefix = format!("{} ", pad_label(label, label_width));
                let value_width = width
                    .saturating_sub(Span::raw(prefix.as_str()).width())
                    .max(1);
                wrap_diagnostic(if value.is_empty() { "—" } else { value }, value_width)
                    .into_iter()
                    .enumerate()
                    .map(|(index, part)| {
                        Line::from(vec![
                            Span::styled(
                                if index == 0 {
                                    prefix.clone()
                                } else {
                                    " ".repeat(Span::raw(prefix.as_str()).width())
                                },
                                Style::default().fg(DIM),
                            ),
                            Span::styled(part, Style::default().fg(TEXT)),
                        ])
                    })
                    .collect()
            }
        })
        .collect::<Vec<_>>();
    let max_offset = lines.len().saturating_sub(usize::from(content.height));
    super::tui::render_text_viewport(frame, area, content, lines, offset);
    max_offset
}

pub(super) fn config_tree_list(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    items: &[TreeRow],
    selected: usize,
    focused: bool,
    accent: Color,
) {
    render_config_list(
        frame,
        area,
        title,
        items.iter().map(|item| {
            (
                item.label(),
                item.prefix(),
                !matches!(item, TreeRow::Expanded(_) | TreeRow::Separator),
            )
        }),
        selected,
        focused,
        accent,
    );
}

fn render_config_list<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    items: impl Iterator<Item = (&'a str, String, bool)>,
    selected: usize,
    focused: bool,
    accent: Color,
) {
    let content = config_panel_body(frame, area, title, accent);
    let rows = items
        .enumerate()
        .map(|(index, (item, prefix, show_marker))| {
            let item = crate::git_url::redact(item);
            let item = item.as_str();
            let selected_row = index == selected;
            let active = focused && selected_row;
            let color = if selected_row {
                TEXT
            } else {
                theme::CONFIG_MUTED
            };
            let text_style = Style::default().fg(color).add_modifier(if selected_row {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
            let mut spans = Vec::new();
            if !prefix.is_empty() {
                spans.push(Span::styled(prefix, text_style));
            }
            if show_marker {
                spans.push(Span::styled(
                    if active { "▸ " } else { "  " },
                    Style::default().fg(if active { LIME } else { PANEL }),
                ));
            }
            if let Some((prefix, marker, suffix)) = ["[✓]", "[ ]"]
                .iter()
                .find_map(|marker| item.split_once(marker).map(|(a, b)| (a, *marker, b)))
            {
                spans.push(Span::styled(prefix.to_owned(), text_style));
                spans.push(Span::styled(
                    marker,
                    Style::default().fg(if marker == "[✓]" {
                        LIME
                    } else {
                        theme::CONFIG_MUTED
                    }),
                ));
                spans.push(Span::styled(suffix.to_owned(), text_style));
            } else {
                spans.push(Span::styled(item.to_owned(), text_style));
            }
            ListItem::new(Line::from(spans)).style(if selected_row {
                Style::default().fg(color).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::CONFIG_MUTED).bg(PANEL)
            })
        })
        .collect::<Vec<_>>();
    let mut state =
        ListState::default().with_selected((selected != usize::MAX).then_some(selected));
    let count = rows.len();
    frame.render_stateful_widget(
        List::new(rows).style(Style::default().bg(PANEL)),
        content,
        &mut state,
    );
    if count > usize::from(content.height) {
        config_scrollbar(
            frame,
            area,
            content,
            count,
            state.offset(),
            usize::from(content.height),
        );
    }
}

pub fn config_skill_details(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    fields: &[String],
    selected: usize,
    focused: bool,
    description: Option<&str>,
) {
    let accent = if focused {
        TEAL
    } else {
        theme::INSPECTOR_ACCENT
    };
    let content = config_panel_body(frame, area, title, accent);
    let mut lines = fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let active = focused && index == selected;
            Line::styled(
                format!("{}{}", if active { "▸ " } else { "  " }, field),
                Style::default()
                    .fg(if active { TEXT } else { theme::CONFIG_MUTED })
                    .add_modifier(if active {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            )
        })
        .collect::<Vec<_>>();
    lines.push(Line::default());
    lines.push(Line::styled(
        "  Description",
        Style::default().fg(DIM).add_modifier(Modifier::BOLD),
    ));
    if let Some(description) = description.filter(|text| !text.trim().is_empty()) {
        lines.extend(
            wrap_diagnostic(description, content.width.saturating_sub(2) as usize)
                .into_iter()
                .take(3)
                .map(|line| {
                    Line::styled(
                        format!("  {line}"),
                        Style::default().fg(theme::CONFIG_MUTED),
                    )
                }),
        );
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(PANEL)),
        content,
    );
}

pub fn config_detail_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    rows: &[(String, String)],
) {
    let width = usize::from(area.width.saturating_sub(2));
    super::field_panel::DetailFields::new(rows, width, false, None)
        .render(frame, area, title, None);
}

/// Draw the scrollbar in the panel's right padding.
pub fn config_scrollbar(
    frame: &mut Frame<'_>,
    panel: Rect,
    content: Rect,
    length: usize,
    position: usize,
    viewport: usize,
) {
    if panel.width == 0 || content.height < 3 {
        return;
    }
    let area = Rect::new(panel.right() - 1, content.y, 1, content.height);
    let thumb_style = Style::default().fg(Color::Rgb(128, 128, 128)).bg(PANEL);
    let track_style = Style::default().fg(Color::Rgb(64, 64, 64)).bg(PANEL);
    let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(Some("↑"))
        .end_symbol(Some("↓"))
        .track_symbol(Some("│"))
        .thumb_symbol("█")
        .track_style(track_style)
        .thumb_style(thumb_style)
        .begin_style(thumb_style)
        .end_style(thumb_style);
    let positions = length.saturating_sub(viewport) + 1;
    let mut state = ScrollbarState::new(positions)
        .position(position.min(positions - 1))
        .viewport_content_length(viewport.max(1));
    frame.render_stateful_widget(scrollbar, area, &mut state);
}

pub(super) fn render_text_viewport(
    frame: &mut Frame<'_>,
    panel: Rect,
    content: Rect,
    lines: Vec<Line<'_>>,
    offset: usize,
) {
    let count = lines.len();
    let height = usize::from(content.height);
    let offset = offset.min(count.saturating_sub(height));
    frame.render_widget(
        Paragraph::new(
            lines
                .into_iter()
                .skip(offset)
                .take(height)
                .collect::<Vec<_>>(),
        )
        .style(Style::default().fg(TEXT).bg(PANEL)),
        content,
    );
    if count > height {
        config_scrollbar(frame, panel, content, count, offset, height);
    }
}

pub fn config_path_settings(frame: &mut Frame<'_>, area: Rect, relative: &str, resolved: &str) {
    let block = theme::config_panel(theme::INSPECTOR_ACCENT);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [heading, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(0)])
        .areas(inner);
    config_heading(frame, heading, "PATH SETTINGS");
    let lines = vec![
        Line::from(vec![
            Span::styled("Relative Path  ", Style::default().fg(TEXT)),
            Span::raw(relative.to_owned()),
        ]),
        Line::default(),
        Line::styled("Resolved location", Style::default().fg(DIM)),
        Line::raw(resolved.to_owned()),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL)),
        content,
    );
}

pub fn config_text(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    lines: &[String],
    accent: Color,
) {
    let content = config_panel_body(frame, area, title, accent);
    frame.render_widget(
        Paragraph::new(crate::git_url::redact(&lines.join("\n")))
            .wrap(ratatui::widgets::Wrap { trim: false })
            .style(Style::default().fg(TEXT).bg(PANEL)),
        content,
    );
}

pub fn config_browser(
    frame: &mut Frame<'_>,
    area: Rect,
    path: &str,
    items: &[String],
    selected: usize,
    focused: bool,
    accent: Color,
) {
    let block = theme::config_panel(accent);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let current = format!("Current: {path}");
    let path_height = Span::raw(&current)
        .width()
        .div_ceil(inner.width.max(1) as usize)
        .clamp(1, usize::from(inner.height.saturating_sub(4).max(1))) as u16;
    let [heading, current_path, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Length(path_height + 1),
            Constraint::Min(1),
        ])
        .split(inner)
        .as_ref()
        .try_into()
        .expect("browser sections");
    config_heading(frame, heading, "BROWSE DIRECTORIES");
    frame.render_widget(
        Paragraph::new(current)
            .wrap(Wrap { trim: false })
            .style(Style::default().fg(TEXT).bg(PANEL)),
        current_path,
    );
    let mut rows = Vec::new();
    let mut selected_row = 0;
    for (index, item) in items.iter().enumerate() {
        if index == 1 || item.starts_with("+ New Directory") {
            rows.push(ListItem::new(""));
        }
        if index == selected {
            selected_row = rows.len();
        }
        let active = focused && index == selected;
        rows.push(
            ListItem::new(Line::from(vec![
                Span::styled(
                    if active { "▸ " } else { "  " },
                    Style::default().fg(if active { LIME } else { PANEL }),
                ),
                Span::styled(
                    item.as_str(),
                    Style::default()
                        .fg(if active { TEXT } else { theme::CONFIG_MUTED })
                        .add_modifier(if active {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
            ]))
            .style(if active {
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::CONFIG_MUTED).bg(PANEL)
            }),
        );
    }
    let mut state = ListState::default().with_selected(focused.then_some(selected_row));
    let count = rows.len();
    frame.render_stateful_widget(
        List::new(rows).style(Style::default().bg(PANEL)),
        content,
        &mut state,
    );
    if count > usize::from(content.height) {
        config_scrollbar(
            frame,
            area,
            content,
            count,
            state.offset(),
            usize::from(content.height),
        );
    }
}

pub fn config_information(
    frame: &mut Frame<'_>,
    area: Rect,
    fields: &[(&str, String)],
    selected: usize,
    focused: bool,
    accent: Color,
) {
    let block = theme::config_panel(accent);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [heading, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner)
        .as_ref()
        .try_into()
        .expect("two regions");
    config_heading(frame, heading, "INFORMATION");
    let label_width = key_column_width(fields);
    let rows = fields
        .iter()
        .enumerate()
        .map(|(index, (key, value))| {
            let active = focused && index == selected;
            let mut lines = vec![Line::from(vec![
                Span::styled(if active { "▸ " } else { "  " }, Style::default().fg(LIME)),
                Span::styled(
                    format!("{} ", pad_label(key, label_width)),
                    Style::default().fg(if active { TEXT } else { DIM }),
                ),
                Span::styled(value.as_str(), Style::default().fg(TEXT)),
            ])];
            if index + 1 < fields.len() {
                lines.push(Line::default());
            }
            ListItem::new(Text::from(lines)).style(if active {
                theme::selected_style()
            } else {
                Style::default()
            })
        })
        .collect::<Vec<_>>();
    let mut state = ListState::default().with_selected(focused.then_some(selected));
    frame.render_stateful_widget(
        List::new(rows).style(Style::default().fg(TEXT).bg(PANEL)),
        content,
        &mut state,
    );
}

pub fn box_block(title: &str, color: Color) -> Block<'_> {
    theme::panel(title, color == TEAL || color == ACCENT).padding(Padding::new(1, 1, 1, 1))
}

pub fn list(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    items: &[String],
    selected: usize,
    color: Color,
) {
    list_focus(frame, area, title, items, selected, color, true);
}

pub fn list_focus(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    items: &[String],
    selected: usize,
    _color: Color,
    focused: bool,
) {
    let navigation = area.x < frame.area().x + frame.area().width / 3;
    let rows = items
        .iter()
        .enumerate()
        .map(|(i, s)| theme::item(crate::git_url::redact(s), focused && i == selected))
        .collect::<Vec<_>>();
    let mut state = ListState::default().with_selected(focused.then_some(selected));
    frame.render_stateful_widget(
        List::new(rows)
            .block(theme::panel_with_accent(
                title,
                focused,
                PANEL,
                if navigation {
                    if focused {
                        TEAL
                    } else {
                        LINE
                    }
                } else {
                    theme::INSPECTOR_ACCENT
                },
            ))
            .highlight_style(Style::default().add_modifier(Modifier::BOLD))
            .highlight_symbol(""),
        area,
        &mut state,
    );
}

pub fn details(frame: &mut Frame<'_>, area: Rect, title: &str, lines: &[String]) {
    frame.render_widget(
        Paragraph::new(crate::git_url::redact(&lines.join("\n")))
            .block(theme::inspector(title))
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub fn status_control(frame: &mut Frame<'_>, area: Rect, title: &str, enabled: bool) {
    let block = theme::config_panel(TEAL);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [heading, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner)
        .as_ref()
        .try_into()
        .expect("two regions");
    config_heading(frame, heading, title);
    frame.render_widget(
        Paragraph::new(Line::from(theme::state_badge(enabled)))
            .alignment(ratatui::layout::Alignment::Center)
            .style(Style::default().bg(PANEL)),
        content,
    );
}

pub fn overlay(frame: &mut Frame<'_>, title: &str, content: &str) {
    let area = frame.area();
    let width = area.width.saturating_sub(8).min(86);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + area.height / 3,
        width,
        7.min(area.height),
    );
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(content)
            .block(box_block(title, TEAL))
            .wrap(Wrap { trim: false }),
        rect,
    );
}

#[cfg(test)]
mod grid_alignment_tests {
    use super::*;
    use ratatui::backend::TestBackend;

    #[test]
    fn selected_rows_keep_the_panel_background() {
        fn check(draw: impl FnOnce(&mut Frame<'_>), label: &str) {
            let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
            terminal.draw(draw).unwrap();
            let buffer = terminal.backend().buffer();
            let y = (0..buffer.area.height)
                .find(|&y| {
                    (0..buffer.area.width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .contains(label)
                })
                .expect("selected row");
            for x in 2..78 {
                assert_eq!(buffer[(x, y)].bg, PANEL, "{label} at {x},{y}");
            }
            assert!((2..78).any(|x| buffer[(x, y)].modifier.contains(Modifier::BOLD)));
        }

        let items = ["First".into(), "Second".into()];
        check(
            |f| config_list(f, f.area(), "List", &items, 1, true, TEAL),
            "Second",
        );
        check(
            |f| list_focus(f, f.area(), "List", &items, 1, TEAL, true),
            "Second",
        );
        check(
            |f| config_browser(f, f.area(), ".", &items, 1, true, TEAL),
            "Second",
        );
        check(
            |f| {
                config_information(
                    f,
                    f.area(),
                    &[("First", "a".into()), ("Second", "b".into())],
                    1,
                    true,
                    TEAL,
                )
            },
            "Second",
        );
        check(
            |f| {
                config_settings_table(
                    f,
                    f.area(),
                    "Settings",
                    ["Key", "Value"],
                    &[["First".into(), "a".into()], ["Second".into(), "b".into()]],
                    None,
                    None,
                    1,
                    true,
                )
            },
            "Second",
        );
        check(
            |f| {
                config_grid_table(
                    f,
                    f.area(),
                    "Grid",
                    ["A", "B", "C"],
                    &[
                        ["First".into(), "a".into(), "b".into()],
                        ["Second".into(), "c".into(), "d".into()],
                    ],
                    1,
                    true,
                    TEAL,
                )
            },
            "Second",
        );
        check(
            |f| {
                config_profile_table(
                    f,
                    f.area(),
                    "Profiles",
                    &[
                        (true, false, "market".into(), "First".into()),
                        (false, false, "market".into(), "Second".into()),
                    ],
                    1,
                    true,
                    TEAL,
                )
            },
            "Second",
        );
        check(
            |f| config_skill_details(f, f.area(), "Skill", &items, 1, true, None),
            "Second",
        );
    }

    #[test]
    fn project_settings_navigation_has_fixed_width() {
        for width in [100, 140, 200] {
            let [navigation, _] = config_navigation_columns(Rect::new(0, 0, width, 20));
            assert_eq!(navigation.width, 40);
        }
    }

    #[test]
    fn path_columns_have_fixed_widths() {
        for width in [100, 140, 200] {
            let [paths, details] = config_navigation_columns(Rect::new(0, 0, width, 20));
            assert_eq!(paths.width, 40);
            assert_eq!(details.width, width - 42);
        }
    }

    fn render_grid(focused: bool, selected: usize) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(90, 12)).unwrap();
        terminal
            .draw(|frame| {
                let rows = vec![
                    ["Alpha".into(), "local".into(), "source-a".into()],
                    ["Beta".into(), "remote".into(), "source-b".into()],
                ];
                config_grid_table(
                    frame,
                    frame.area(),
                    "SKILLS",
                    ["NAME", "TYPE", "SOURCE"],
                    &rows,
                    selected,
                    focused,
                    TEAL,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn grid_columns_do_not_shift_when_selection_changes() {
        let focused = render_grid(true, 0);
        let unselected = render_grid(false, usize::MAX);
        for label in ["NAME", "TYPE", "SOURCE", "Alpha", "Beta"] {
            let position = |lines: &[String]| {
                lines
                    .iter()
                    .enumerate()
                    .find_map(|(y, line)| line.find(label).map(|x| (x, y)))
                    .unwrap()
            };
            assert_eq!(position(&focused), position(&unselected), "{label}");
        }
    }
}

#[cfg(test)]
mod validation_display_tests {
    use super::wrap_diagnostic;

    #[test]
    fn wraps_long_diagnostics_without_losing_content() {
        let lines = wrap_diagnostic("Field: project.repository.source\n\nCorrect this value", 12);
        assert!(lines.iter().all(|line| line.chars().count() <= 12));
        assert!(lines.iter().any(String::is_empty));
        assert_eq!(
            lines.join("").replace(' ', ""),
            "Field:project.repository.sourceCorrectthisvalue"
        );
    }
}

#[cfg(test)]
mod terminal_event_tests {
    use super::*;

    #[test]
    fn resize_wakes_the_render_loop() {
        assert_eq!(
            actionable_key(Event::Resize(120, 40)).map(|key| key.code),
            Some(KeyCode::Null)
        );
        assert_eq!(
            actionable_key(Event::Key(KeyEvent::new(
                KeyCode::Enter,
                KeyModifiers::NONE
            )))
            .map(|key| key.code),
            Some(KeyCode::Enter)
        );
    }

    #[test]
    fn save_shortcut_and_legend_use_the_same_action() {
        let key = actionable_key(Event::Key(KeyEvent::new(
            KeyCode::Char('s'),
            KeyModifiers::CONTROL,
        )))
        .unwrap();
        assert_eq!(key.code, KeyCode::F(2));
        assert_eq!(key.modifiers, KeyModifiers::NONE);
        for (hint, initial) in [
            ("F2 Save", "S"),
            ("F11 Refresh Metadata", "R"),
            ("F7 Add", "A"),
            ("F8 Delete", "D"),
        ] {
            let legend = footer_legend(hint);
            assert!(legend.spans.iter().any(|span| span.content == initial
                && span.style.add_modifier.contains(Modifier::UNDERLINED)));
        }
    }
}

#[cfg(test)]
mod settings_layout_tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn lines(terminal: &Terminal<TestBackend>) -> Vec<String> {
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    fn row_with(lines: &[String], text: &str) -> usize {
        lines.iter().position(|line| line.contains(text)).unwrap()
    }

    #[test]
    fn progress_expands_the_active_phase_and_keeps_its_current_task_selected() {
        let steps = [
            ProgressPhase {
                label: "Refresh sources".into(),
                tasks: vec!["marketplace Team Tools".into(), "skill review".into()],
            },
            ProgressPhase {
                label: "Configure agents".into(),
                tasks: vec!["Prepare Codex".into()],
            },
        ];
        let (rows, selected) = progress_rows(&steps, 0, None, false);
        assert_eq!(selected, 2);
        assert!(matches!(&rows[0], TreeRow::Expanded(label) if label == "● Refresh sources"));
        assert_eq!(
            rows[1],
            TreeRow::branch("✓ marketplace Team Tools", &[], false)
        );
        assert_eq!(rows[selected], TreeRow::branch("● skill review", &[], true));
        assert_eq!(rows[3].label(), "○ Configure agents");

        let (rows, selected) = progress_rows(&steps, steps.len(), Some(0), false);
        assert_eq!(selected, 0);
        assert_eq!(rows[2].label(), "✓ skill review");
        assert_eq!(rows[3].label(), "✓ Configure agents");

        let (rows, selected) = progress_rows(&steps, 0, None, true);
        assert_eq!(rows[0].label(), "✗ Refresh sources");
        assert_eq!(rows[selected].label(), "✗ skill review");
        assert_eq!(rows[3].label(), "○ Configure agents");
    }

    #[test]
    fn progress_indicator_spans_both_panels_with_one_row_of_padding() {
        let [panels, above, indicator, below] = progress_regions(Rect::new(2, 4, 100, 20));
        assert_eq!(panels, Rect::new(2, 4, 100, 17));
        assert_eq!(above, Rect::new(2, 21, 100, 1));
        assert_eq!(indicator, Rect::new(2, 22, 100, 1));
        assert_eq!(below, Rect::new(2, 23, 100, 1));
    }

    #[test]
    fn progress_scrolls_logs_with_or_without_shift() {
        let mut activity = ProgressActivity::default();
        for i in 0..20 {
            activity.push(format!("Activity {i}"));
        }
        let mut terminal = Terminal::new(TestBackend::new(40, 9)).unwrap();
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 1, 0, &mut activity, false))
            .unwrap();
        assert!(activity.scroll(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        let first = activity.offset;
        assert!(activity.scroll(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)));
        assert_eq!(activity.offset, first.map(|offset| offset - 1));
        assert!(activity.scroll(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert!(!activity.scroll(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
    }

    #[test]
    fn progress_jumps_to_message_after_wrapping() {
        let mut activity = ProgressActivity::default();
        for i in 0..15 {
            activity.push(format!("Activity {i}"));
        }
        let error = activity.push_with_level(ActivityLevel::Error, "Codex failure");
        for i in 0..15 {
            activity.push(format!("Later {i}"));
        }
        activity.jump_to_message(error);
        let mut terminal = Terminal::new(TestBackend::new(40, 11)).unwrap();
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 1, 1, &mut activity, true))
            .unwrap();
        assert!(lines(&terminal)[3].contains("Codex failure"));
    }

    #[test]
    fn progress_renders_errors_and_warnings_with_distinct_severity() {
        let mut activity = ProgressActivity::default();
        activity.warning("Cached source used");
        activity.push_with_level(ActivityLevel::Error, "Source unavailable");
        activity.push_with_level(ActivityLevel::Error, "Next: Verify the configured source");
        let mut terminal = Terminal::new(TestBackend::new(50, 11)).unwrap();
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 2, 1, &mut activity, true))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(2, 3)].fg, theme::STATUS_YELLOW);
        assert_eq!(buffer[(2, 4)].fg, RED);
        assert!(buffer[(2, 5)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn progress_updates_status_in_place_and_aligns_wrapped_messages() {
        let mut activity = ProgressActivity::default();
        let mut terminal = Terminal::new(TestBackend::new(50, 16)).unwrap();
        let render = |terminal: &mut Terminal<TestBackend>, activity: &mut ProgressActivity| {
            terminal
                .draw(|frame| render_progress_output(frame, frame.area(), 2, 0, activity, false))
                .unwrap();
            lines(terminal)
        };
        activity.start_phase("Refresh sources");
        activity.start_task("Fetch marketplace");
        let working = render(&mut terminal, &mut activity);
        assert_eq!(
            working[3].trim_matches([' ', '│']),
            "[WORK ] Refresh sources"
        );
        assert_eq!(
            working[4].trim_matches([' ', '│']),
            "[WORK ] Fetch marketplace"
        );

        activity.finish_task(ActivityLevel::Done);
        activity.start_task("Fetch skill");
        activity.finish_task(ActivityLevel::Warning);
        activity.warning("Cached source used\nNext: Check the configured Git reference.");
        activity.start_phase("Verify workspace");
        activity.start_task("Check generated settings");
        activity.finish_phase(ActivityLevel::Error);
        let finished = render(&mut terminal, &mut activity);
        assert!(finished[3].contains("[WARN ] Refresh sources"));
        assert!(finished[4].contains("[DONE ] Fetch marketplace"));
        assert!(finished[5].contains("[WARN ] Fetch skill"));
        assert!(finished[6].contains("[WARN ] Cached source used"));
        assert_eq!(finished[6].find("Cached"), finished[7].find("Next:"));
        assert!(!finished[7].contains("[WARN ]"));
        assert!(finished
            .iter()
            .any(|row| row.contains("[ERROR] Verify workspace")));
        assert!(finished
            .iter()
            .any(|row| row.contains("[ERROR] Check generated settings")));
        assert!(finished.iter().all(|row| !row.contains("[WORK ]")));
    }

    #[test]
    fn finished_progress_scrolls_through_all_activity_and_back_to_the_prompt() {
        let mut activity = ProgressActivity::default();
        for i in 1..=24 {
            activity.push(format!("Activity {i}"));
        }
        activity.push_with_level(ActivityLevel::Plain, "");
        activity.push_with_level(ActivityLevel::Plain, FINISHED_PROMPT);
        let mut terminal = Terminal::new(TestBackend::new(40, 11)).unwrap();
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 1, 1, &mut activity, false))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(39, 3)].symbol(), "↑");
        assert_eq!(buffer[(39, 6)].symbol(), "↓");
        let rows = lines(&terminal);
        assert!(rows[4].contains("Activity 24"));
        assert!(rows[5][..39].trim().is_empty());
        assert!(rows[6].contains(FINISHED_PROMPT));

        assert!(activity.scroll(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        for _ in 0..24 {
            assert!(activity.scroll(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)));
        }
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 1, 1, &mut activity, false))
            .unwrap();
        let rows = lines(&terminal);
        assert!(rows[3].contains("Activity 1"));
        assert!(rows[6].contains("Activity 4"));

        for _ in 0..24 {
            assert!(activity.scroll(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT)));
        }
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 1, 1, &mut activity, false))
            .unwrap();
        assert!(lines(&terminal)[6].contains(FINISHED_PROMPT));
    }

    #[test]
    fn progress_output_uses_the_inner_width_and_keeps_a_scrolled_view_on_new_output() {
        let mut activity = ProgressActivity::default();
        activity.push("x".repeat(37 - ACTIVITY_STATUS_WIDTH));
        for i in 2..=6 {
            activity.push(format!("Activity {i}"));
        }
        let mut terminal = Terminal::new(TestBackend::new(40, 11)).unwrap();
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 1, 0, &mut activity, false))
            .unwrap();
        assert!(lines(&terminal)[6].contains("Activity 6"));

        for _ in 0..2 {
            activity.scroll(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        }
        activity.push("New output");
        terminal
            .draw(|frame| render_progress_output(frame, frame.area(), 1, 0, &mut activity, false))
            .unwrap();
        let rows = lines(&terminal);
        assert_eq!(rows[3].matches('x').count(), 37 - ACTIVITY_STATUS_WIDTH);
        assert!(rows[4].contains("Activity 2"));
        assert!(rows[6].contains("Activity 4"));
    }

    fn assert_compact_table(
        draw: impl Fn(&mut Frame<'_>),
        headers: &[&str],
        cells: &[&str],
        column_widths: &[usize],
        spacing: usize,
    ) {
        for width in [80, 140] {
            let mut terminal = Terminal::new(TestBackend::new(width, 16)).unwrap();
            terminal.draw(&draw).unwrap();
            let screen = lines(&terminal);
            let header_line = screen
                .iter()
                .find(|line| line.contains(headers[0]) && line.contains(headers[1]))
                .unwrap();
            let cell_line = screen
                .iter()
                .find(|line| line.contains(cells[0]) && line.contains(cells[1]))
                .unwrap();
            let position = |line: &str, text: &str| {
                let byte = line
                    .find(text)
                    .unwrap_or_else(|| panic!("missing {text:?}"));
                line[..byte].chars().count()
            };
            let positions = headers
                .iter()
                .map(|header| position(header_line, header))
                .collect::<Vec<_>>();
            for (index, cell) in cells.iter().enumerate() {
                assert_eq!(
                    positions[index],
                    position(cell_line, cell),
                    "{cell} in {headers:?} at width {width}\n{}",
                    screen.join("\n")
                );
            }
            for (index, expected) in column_widths.iter().enumerate() {
                assert_eq!(
                    positions[index + 1] - positions[index],
                    expected + 1 + spacing
                );
            }
        }
    }

    #[test]
    fn all_table_widgets_use_content_widths() {
        let triples = [("long-key".into(), "category".into(), "last-value".into())];
        let activation = [(true, false, "category".into(), "last-value".into())];
        let grid = [["long-key".into(), "category".into(), "last-value".into()]];
        assert_compact_table(
            |frame: &mut Frame<'_>| {
                config_table(
                    frame,
                    frame.area(),
                    "Table",
                    ["KEY", "TYPE", "VALUE"],
                    &triples,
                    0,
                    true,
                    TEAL,
                )
            },
            &["KEY", "TYPE", "VALUE"],
            &["long-key", "category", "last-value"],
            &[8, 8],
            2,
        );
        assert_compact_table(
            |frame: &mut Frame<'_>| {
                config_activation_table(
                    frame,
                    frame.area(),
                    "Table",
                    ["STATUS", "TYPE", "VALUE"],
                    &activation,
                    0,
                    true,
                    TEAL,
                )
            },
            &["STATUS", "TYPE", "VALUE"],
            &["[✓]", "category", "last-value"],
            &[6, 8],
            2,
        );
        assert_compact_table(
            |frame: &mut Frame<'_>| {
                config_grid_table(
                    frame,
                    frame.area(),
                    "Table",
                    ["KEY", "TYPE", "VALUE"],
                    &grid,
                    0,
                    true,
                    TEAL,
                )
            },
            &["KEY", "TYPE", "VALUE"],
            &["long-key", "category", "last-value"],
            &[8, 8],
            2,
        );
        assert_compact_table(
            |frame: &mut Frame<'_>| {
                config_profile_table(frame, frame.area(), "Table", &activation, 0, true, TEAL)
            },
            &["STATUS", "MARKETPLACE", "NAME"],
            &["[✓]", "category", "last-value"],
            &[6, 11],
            1,
        );
        let pairs = [("long-key".into(), "last-value".into())];
        assert_compact_table(
            |frame: &mut Frame<'_>| config_readonly_hooks(frame, frame.area(), &pairs, 0, true),
            &["EVENT", "HOOK"],
            &["long-key", "last-value"],
            &[8],
            2,
        );
        assert_compact_table(
            |frame: &mut Frame<'_>| {
                config_key_value_table(frame, frame.area(), "Table", &pairs, TEAL)
            },
            &["SETTING", "VALUE"],
            &["long-key", "last-value"],
            &[8],
            2,
        );
        let settings = [["long-key".into(), "last-value".into()]];
        assert_compact_table(
            |frame: &mut Frame<'_>| {
                config_settings_table(
                    frame,
                    frame.area(),
                    "Table",
                    ["Key", "Value"],
                    &settings,
                    None,
                    None,
                    0,
                    true,
                )
            },
            &["Key", "Value"],
            &["long-key", "last-value"],
            &[8],
            2,
        );
    }

    #[test]
    fn browser_separates_current_selection_and_new_directory() {
        let mut terminal = Terminal::new(TestBackend::new(90, 20)).unwrap();
        terminal
            .draw(|frame| {
                config_browser(
                    frame,
                    frame.area(),
                    "src/api",
                    &[
                        "Use this directory".into(),
                        "▸ nested/".into(),
                        "+ New Directory".into(),
                    ],
                    2,
                    true,
                    TEAL,
                );
            })
            .unwrap();
        let screen = lines(&terminal);
        let current = row_with(&screen, "Current: src/api");
        let use_directory = row_with(&screen, "Use this directory");
        let nested = row_with(&screen, "nested/");
        let new_directory = row_with(&screen, "+ New Directory");
        assert_eq!(use_directory, current + 2);
        assert_eq!(nested, use_directory + 2);
        assert_eq!(new_directory, nested + 2);
        assert!(screen[new_directory].contains('▸'));
    }

    #[test]
    fn settings_tables_separate_location_and_add_action() {
        let mut terminal = Terminal::new(TestBackend::new(90, 20)).unwrap();
        terminal
            .draw(|frame| {
                config_settings_table(
                    frame,
                    frame.area(),
                    "Specification",
                    ["Specification", "Path"],
                    &[
                        ["Arc42".into(), "docs/arc42".into()],
                        ["ADR".into(), "docs/adr".into()],
                        ["Spec-Driven".into(), "specs".into()],
                    ],
                    Some(("Specification Location", "Code")),
                    None,
                    1,
                    true,
                );
            })
            .unwrap();
        let screen = lines(&terminal);
        let location = row_with(&screen, "Specification Location");
        let header = screen
            .iter()
            .position(|line| line.contains("Path"))
            .unwrap();
        assert_eq!(header, location + 2);
        assert!(row_with(&screen, "docs/arc42") < row_with(&screen, "specs"));

        terminal
            .draw(|frame| {
                config_settings_table(
                    frame,
                    frame.area(),
                    "Environment variables",
                    ["Key", "Value"],
                    &[["MODE".into(), "dev".into()]],
                    None,
                    Some("+ Add variable"),
                    1,
                    true,
                );
            })
            .unwrap();
        let screen = lines(&terminal);
        assert!(row_with(&screen, "Key") < row_with(&screen, "MODE"));
        assert!(row_with(&screen, "MODE") < row_with(&screen, "+ Add variable"));
    }

    #[test]
    fn marketplace_tables_show_scroll_arrows() {
        let mut terminal = Terminal::new(TestBackend::new(80, 14)).unwrap();
        let rows = (0..30)
            .map(|index| (format!("p{index}"), "market".into(), "name".into()))
            .collect::<Vec<_>>();
        terminal
            .draw(|frame| {
                config_table(
                    frame,
                    frame.area(),
                    "Profiles",
                    ["ACT", "PROFILE", "TAGS"],
                    &rows,
                    29,
                    true,
                    TEAL,
                )
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(79, 3)].symbol(), "↑");
        assert_eq!(buffer[(79, 12)].symbol(), "↓");
        assert!(lines(&terminal).iter().any(|line| line.contains("p29")));
    }

    #[test]
    fn scrollbars_are_neutral_gray_in_both_focus_states() {
        let rows = (0..30)
            .map(|index| (format!("p{index}"), "market".into(), "name".into()))
            .collect::<Vec<_>>();
        let mut terminal = Terminal::new(TestBackend::new(80, 14)).unwrap();
        for focused in [false, true] {
            terminal
                .draw(|frame| {
                    config_table(
                        frame,
                        frame.area(),
                        "Profiles",
                        ["ACT", "PROFILE", "TAGS"],
                        &rows,
                        0,
                        focused,
                        TEAL,
                    );
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let gray = Color::Rgb(128, 128, 128);
            assert_eq!(buffer[(79, 3)].fg, gray);
            assert_eq!(buffer[(79, 12)].fg, gray);
            let thumb = (4..12).find(|&y| buffer[(79, y)].symbol() == "█").unwrap();
            assert_eq!(buffer[(79, thumb)].fg, gray);
            let track = (4..12).find(|&y| buffer[(79, y)].symbol() == "│").unwrap();
            assert_eq!(buffer[(79, track)].fg, Color::Rgb(64, 64, 64));
        }
    }

    #[test]
    fn skill_description_is_separated_from_fields() {
        let mut terminal = Terminal::new(TestBackend::new(70, 16)).unwrap();
        terminal
            .draw(|frame| {
                config_skill_details(
                    frame,
                    frame.area(),
                    "Skill details",
                    &["Name     review".into()],
                    0,
                    true,
                    Some("Review changes."),
                )
            })
            .unwrap();
        let screen = lines(&terminal);
        assert_eq!(
            row_with(&screen, "Description"),
            row_with(&screen, "review") + 2
        );
        assert_eq!(
            row_with(&screen, "Review changes."),
            row_with(&screen, "Description") + 1
        );
    }
}

#[cfg(test)]
mod chrome_border_tests {
    use super::*;
    use ratatui::backend::TestBackend;

    #[test]
    fn toggle_hints_remain_visible_on_narrow_terminals() {
        let keys =
            "Tab Pages  ·  Enter Select  ·  Space Toggle  ·  F2 Save  ·  Esc Back  ·  F10 Exit";
        for width in [40, 50, 60, 80, 100] {
            for metadata in [false, true] {
                let mut terminal = Terminal::new(TestBackend::new(width, 30)).unwrap();
                terminal
                    .draw(|frame| {
                        config_shell_with_metadata(
                            frame,
                            "config",
                            keys,
                            "Workspace",
                            "sample",
                            "Ready",
                            metadata.then_some(MetadataFooter {
                                updated: "Updated",
                                can_refresh: true,
                            }),
                        );
                    })
                    .unwrap();
                let buffer = terminal.backend().buffer();
                let rows = (0..30)
                    .map(|y| {
                        (0..width)
                            .map(|x| buffer[(x, y)].symbol())
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>();
                assert!(
                    rows.iter().any(|row| row.contains("Space Toggle")),
                    "width {width}, metadata {metadata}"
                );
                assert!(
                    rows.iter()
                        .any(|row| row.trim_start().starts_with("Esc Back")),
                    "width {width}, metadata {metadata}"
                );
                if metadata {
                    assert!(rows.iter().any(|row| row.contains("F11 Refresh Metadata")));
                }
            }
            let mut terminal = Terminal::new(TestBackend::new(width, 30)).unwrap();
            terminal
                .draw(|frame| {
                    shell(frame, "SELECT", "", "Options", keys, "Workspace", "Ready");
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            assert!(
                (0..30).any(|y| {
                    (0..width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .contains("Space Toggle")
                }),
                "shell width {width}"
            );
            assert!(
                (0..30).any(|y| {
                    (0..width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .trim_start()
                        .starts_with("Esc Back")
                }),
                "shell width {width}"
            );
        }
    }

    #[test]
    fn tree_selection_stays_in_the_first_position() {
        let mut terminal = Terminal::new(TestBackend::new(50, 12)).unwrap();
        terminal
            .draw(|frame| {
                config_tree_list(
                    frame,
                    frame.area(),
                    "PROJECT PATHS",
                    &[
                        TreeRow::Expanded("frontend/".into()),
                        TreeRow::branch("Profiles", &[], false),
                        TreeRow::branch("Skills", &[], true),
                    ],
                    1,
                    true,
                    TEAL,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(2, 3)].symbol(), "▾");
        assert_eq!(buffer[(2, 4)].symbol(), "├");
        assert_eq!(buffer[(4, 4)].symbol(), "▸");
        assert_eq!(buffer[(2, 5)].symbol(), "└");
    }

    #[test]
    fn panel_edges_and_checkboxes_keep_their_colors() {
        let mut terminal = Terminal::new(TestBackend::new(50, 10)).unwrap();
        terminal
            .draw(|frame| {
                config_list(
                    frame,
                    frame.area(),
                    "SKILLS",
                    &["[✓]  Enabled".into(), "[ ]  Disabled".into()],
                    0,
                    true,
                    TEAL,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let panel = theme::config_panel(TEAL);
        let inner = panel.inner(Rect::new(0, 0, 50, 10));
        assert_eq!(inner.x, 2);
        assert_eq!(inner.right(), 49);
        for y in 0..10 {
            assert_eq!(buffer[(0, y)].symbol(), " ");
            assert_ne!(buffer[(49, y)].symbol(), "▕");
            assert_eq!(buffer[(0, y)].bg, LIME);
        }
        let check = buffer
            .content()
            .iter()
            .find(|cell| cell.symbol() == "✓")
            .unwrap();
        assert_eq!(check.fg, LIME);
    }

    #[test]
    fn selected_profile_preserves_locked_checkbox_color() {
        let mut terminal = Terminal::new(TestBackend::new(70, 10)).unwrap();
        terminal
            .draw(|frame| {
                config_profile_table(
                    frame,
                    frame.area(),
                    "PROFILES",
                    &[(true, true, "market".into(), "base".into())],
                    0,
                    false,
                    theme::INSPECTOR_ACCENT,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let check = buffer
            .content()
            .iter()
            .find(|cell| cell.symbol() == "✓")
            .unwrap();
        assert_eq!(check.fg, theme::ERROR);
        assert_eq!(buffer[(0, 0)].bg, theme::INSPECTOR_ACCENT);
    }

    #[test]
    fn tabs_use_active_card_background_throughout_content() {
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        terminal
            .draw(|frame| {
                config_tabs(frame, frame.area(), &["Active", "Inactive"], 0);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(2, 1)].fg, LIME);
        assert_eq!(buffer[(20, 0)].bg, Color::Black);
        assert_eq!(buffer[(20, 0)].symbol(), "┌");
        assert_eq!(buffer[(21, 0)].symbol(), "─");
        assert_eq!(buffer[(20, 0)].fg, FOCUS);
        assert_eq!(buffer[(39, 0)].symbol(), "┐");
        assert_eq!(buffer[(20, 1)].symbol(), "│");
        assert_eq!(buffer[(20, 1)].fg, FOCUS);
        assert_eq!(buffer[(39, 1)].symbol(), "│");
        assert_eq!(buffer[(39, 1)].fg, FOCUS);
        assert_eq!(buffer[(0, 2)].bg, FOCUS);
        assert_eq!(buffer[(39, 7)].bg, FOCUS);
        assert_eq!(buffer[(0, 0)].bg, FOCUS);
    }

    #[test]
    fn refresh_and_updated_timestamp_share_the_right_edge_of_the_footer() {
        let updated = "Updated: 2024-01-02 03:04:05 UTC";
        let shortcut = "F11 Refresh Metadata";
        for (width, can_refresh) in [(100, true), (50, false)] {
            let mut terminal = Terminal::new(TestBackend::new(width, 30)).unwrap();
            terminal
                .draw(|frame| {
                    config_shell_with_metadata(
                        frame,
                        "config",
                        "Tab Pages  ·  Enter Select  ·  F2 Save  ·  F10 Exit",
                        "Workspace",
                        "sample",
                        "Ready",
                        Some(MetadataFooter {
                            updated,
                            can_refresh,
                        }),
                    );
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let row = |y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            };
            for (y, label) in [(27, shortcut), (25, updated)] {
                let rendered = row(y);
                let position = rendered
                    .find(label)
                    .map(|offset| rendered[..offset].chars().count());
                assert_eq!(position, Some(usize::from(width) - 2 - label.len()));
                assert!(rendered.trim_end().ends_with(label));
            }
            assert!(row(27).trim_start().starts_with("Tab Pages"));
            assert!(row(25).contains("Workspace"));
            assert!(row(2).contains("version:"), "{}", row(2));
            if width >= 100 {
                assert!(row(2).contains("● Ready"), "{}", row(2));
            }
        }
    }

    #[test]
    fn source_refresh_shows_all_planned_sources_and_current_step() {
        let subjects = vec![
            vec!["marketplace tools".into()],
            vec!["skill review".into()],
            vec!["skill testing".into()],
        ];
        let mut terminal = Terminal::new(TestBackend::new(120, 20)).unwrap();
        terminal
            .draw(|frame| {
                render_source_progress(
                    frame,
                    frame.area(),
                    2,
                    &subjects,
                    &[
                        "Inspect marketplace tools".into(),
                        "Fetch skill review".into(),
                    ],
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let screen: String = (0..20)
            .flat_map(|y| (0..120).map(move |x| (x, y)))
            .map(|(x, y)| buffer[(x, y)].symbol())
            .collect();
        assert!(screen.contains("Marketplaces"));
        assert!(screen.contains("Skills"));
        assert!(screen.contains("[DONE ] Refresh Marketplaces"));
        assert!(screen.contains("[WORK ] Refresh Skills"));
        assert!(screen.contains("✓ tools"));
        assert!(screen.contains("● review"));
        assert!(screen.contains("○ testing"));
        assert!(screen.contains("Inspect marketplace tools"));
        assert!(screen.contains("Fetch skill review"));
        assert!(!screen.contains("Source 2 of 3"));
    }

    #[test]
    fn workspace_load_header_is_boxed_at_right_without_footer_context() {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal
            .draw(|frame| {
                config_shell(frame, "WORKSPACE LOAD", "Esc Exit", "", "", "2 workspaces");
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (0..30)
            .map(|y| (0..100).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        assert!(rows.iter().any(
            |row| row.find("WORKSPACE LOAD").is_some_and(|index| index > 75) && row.contains('│')
        ));
        assert!(!rows
            .iter()
            .any(|row| row.contains("Workspace  ") || row.contains("Config  ")));
    }

    #[test]
    fn config_header_and_footer_use_green_block_edges() {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal
            .draw(|frame| {
                config_shell(
                    frame,
                    "config",
                    "Enter Select",
                    "workspace",
                    "config",
                    "Ready",
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        for x in 1..99 {
            assert_eq!(buffer[(x, 4)].symbol(), "▁");
            assert_eq!(buffer[(x, 4)].fg, LIME);
            assert_eq!(buffer[(x, 24)].symbol(), "▔");
            assert_eq!(buffer[(x, 24)].fg, LIME);
        }
        assert_eq!(buffer[(0, 4)].bg, Color::Black);
        assert_eq!(buffer[(99, 24)].bg, Color::Black);
        assert_eq!(rule_text('▁', 5), "▁▁▁▁▁");
        assert_eq!(rule_text('▔', 5), "▔▔▔▔▔");
        assert_ne!(buffer[(0, 0)].symbol(), "╭");
        assert_ne!(buffer[(0, 29)].symbol(), "╰");
    }
}
