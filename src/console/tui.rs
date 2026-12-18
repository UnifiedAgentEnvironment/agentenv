//! Shared terminal surface for interactive AgentEnv commands.
use super::table_layout::{aligned_rows, column_widths, key_column_width, pad_label};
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
    Block, BorderType, Borders, Cell, Clear, Gauge, List, ListItem, ListState, Padding, Paragraph,
    Row, Scrollbar, ScrollbarOrientation, ScrollbarState, Table, TableState, Wrap,
};
use ratatui::{Frame, Terminal};
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

fn wrap_diagnostic(text: &str, width: usize) -> Vec<String> {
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

pub type ActivationTableRow = (bool, bool, String, String);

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
        Event::Key(key) if key.kind == KeyEventKind::Press => Some(key),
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
        let mut value = initial.chars().collect::<Vec<_>>();
        let mut cursor = value.len();
        let pinned = self.pinned_navigation.clone();
        loop {
            let mut shown = value.clone();
            shown.insert(cursor, '▌');
            let row = shown.iter().collect::<String>();
            self.draw(|frame| {
                let body = shell(
                    frame,
                    section,
                    "EDIT FIELD",
                    &labels[selected],
                    "← / Esc Back  ·  Enter Save  ·  Backspace Delete",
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
            let key = self.key()?;
            match key.code {
                KeyCode::Enter => {
                    return Ok(Some(value.iter().collect::<String>().trim().to_owned()))
                }
                KeyCode::Esc => return Ok(None),
                KeyCode::Left if cursor == 0 => return Ok(None),
                KeyCode::Left => cursor -= 1,
                KeyCode::Right => cursor = (cursor + 1).min(value.len()),
                KeyCode::Home => cursor = 0,
                KeyCode::End => cursor = value.len(),
                KeyCode::Backspace if cursor > 0 => {
                    value.remove(cursor - 1);
                    cursor -= 1;
                }
                KeyCode::Delete if cursor < value.len() => {
                    value.remove(cursor);
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    value.clear();
                    cursor = 0;
                }
                KeyCode::Char(c)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    value.insert(cursor, c);
                    cursor += 1;
                }
                _ => {}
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
                        "↑↓ Move  ·  Space Toggle  ·  Enter Save  ·  ← / Esc Back"
                    } else {
                        "↑↓ Move  ·  Enter Select  ·  ← / Esc Back"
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
            match self.key()?.code {
                KeyCode::Up => cursor = cursor.saturating_sub(1),
                KeyCode::Down => cursor = (cursor + 1).min(choices.len().saturating_sub(1)),
                KeyCode::Char(' ') if multi => {
                    if active.contains(&cursor) {
                        active.retain(|i| *i != cursor);
                    } else {
                        active.push(cursor);
                    }
                }
                KeyCode::Enter | KeyCode::Right => {
                    return Ok(Some(if multi { active } else { vec![cursor] }))
                }
                KeyCode::Left | KeyCode::Esc => return Ok(None),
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
        let options = choices.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut cursor = 0;
        loop {
            self.draw(|frame| {
                let body = shell(
                    frame,
                    section,
                    "CONFIRM",
                    question,
                    "↑↓ Move  ·  Enter Confirm  ·  ← / Esc Back",
                    "Project configuration",
                    "Review",
                );
                let [left, right] = columns(body);
                details(frame, left, "SUMMARY", &[question.to_owned()]);
                list(frame, right, "CHOOSE AN ACTION", &options, cursor, ACCENT);
            })?;
            match self.key()?.code {
                KeyCode::Up => cursor = cursor.saturating_sub(1),
                KeyCode::Down => cursor = (cursor + 1).min(options.len().saturating_sub(1)),
                KeyCode::Enter | KeyCode::Right => return Ok(Some(cursor)),
                KeyCode::Left | KeyCode::Esc => return Ok(None),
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
        if let Some(context) = &error.context {
            lines.push(String::new());
            if let Some(file) = &context.file {
                let location = match context.line {
                    Some(line) => format!("{} · line {line}", file.display()),
                    None => file.display().to_string(),
                };
                lines.push(format!("File: {location}"));
            }
            if let Some(field) = &context.field {
                lines.push(format!("Field: {field}"));
            }
            if let Some(expected) = &context.expected {
                lines.push(format!("Expected: {expected}"));
            }
            if let Some(found) = &context.found {
                lines.push(format!("Found: {found}"));
            }
            if let Some(help) = &context.help {
                lines.push(String::new());
                lines.push(format!("How to fix: {help}"));
            }
        }
        let text = lines.join("\n");
        let mut scroll = 0u16;
        loop {
            let mut max_scroll = 0u16;
            self.draw(|frame| {
                let body = config_shell(
                    frame,
                    "CONFIG",
                    "Enter / Esc Continue Editing",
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
                frame.render_widget(
                    Paragraph::new(wrapped.join("\n"))
                        .scroll((scroll.min(max_scroll), 0))
                        .style(Style::default().fg(TEXT).bg(PANEL)),
                    regions[1],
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
            "Enter Continue  ·  Esc Cancel",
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
        let text = lines.join("\n");
        let controls = format!("↑/↓ Scroll  ·  PgUp/PgDn Page  ·  {controls}");
        let mut scroll = 0u16;
        loop {
            let mut max_scroll = 0u16;
            self.draw(|frame| {
                let body = config_shell(frame, "CONFIG", &controls, context, "", title);
                let block = theme::config_panel(TEAL);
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
                frame.render_widget(
                    Paragraph::new(lines.join("\n"))
                        .scroll((scroll.min(max_scroll), 0))
                        .style(Style::default().fg(TEXT).bg(PANEL)),
                    regions[1],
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
        let options = choices
            .iter()
            .map(|choice| (*choice).to_owned())
            .collect::<Vec<_>>();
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
                frame.render_widget(Clear, content);
                frame.render_widget(Block::default().style(Style::default().bg(BG)), content);

                let width = 72.min(content.width.saturating_sub(4)).max(1);
                let height = (options.len() as u16 + 7)
                    .min(content.height.saturating_sub(2))
                    .max(1);
                let dialog = Rect::new(
                    content.x + content.width.saturating_sub(width) / 2,
                    content.y + content.height.saturating_sub(height) / 2,
                    width,
                    height,
                );
                let block = Block::default()
                    .title(" EXIT ")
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
                        Constraint::Length(2),
                        Constraint::Length(1),
                        Constraint::Min(1),
                    ])
                    .split(inner);
                frame.render_widget(
                    Paragraph::new("Exit options")
                        .wrap(Wrap { trim: true })
                        .style(Style::default().fg(TEXT).bg(PANEL)),
                    content_rows[0],
                );
                let items = options
                    .iter()
                    .cloned()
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
            })?;
            match self.key()?.code {
                KeyCode::Up => cursor = cursor.saturating_sub(1),
                KeyCode::Down => cursor = (cursor + 1).min(options.len().saturating_sub(1)),
                KeyCode::Enter | KeyCode::Right => return Ok(Some(cursor)),
                KeyCode::Left | KeyCode::Esc => return Ok(None),
                _ => {}
            }
        }
    }

    pub fn prompt(&mut self, label: &str, initial: &str) -> Result<Option<String>> {
        let mut value = initial.chars().collect::<Vec<_>>();
        let mut cursor = value.len();
        loop {
            let mut shown = value.clone();
            shown.insert(cursor, '▌');
            let shown = shown.iter().collect::<String>();
            self.draw(|frame| {
                let body = shell(
                    frame,
                    "INPUT",
                    "",
                    label,
                    "Type value  ·  Backspace Delete  ·  Enter Confirm  ·  Esc Cancel",
                    "Current project",
                    "Editing",
                );
                let [left, right] = columns(body);
                list(frame, left, "FIELD", &[label.to_owned()], 0, TEAL);
                details(frame, right, "VALUE", &[shown]);
            })?;
            let key = self.key()?;
            match key.code {
                KeyCode::Enter => {
                    return Ok(Some(value.iter().collect::<String>().trim().to_owned()))
                }
                KeyCode::Esc => return Ok(None),
                KeyCode::Left => cursor = cursor.saturating_sub(1),
                KeyCode::Right => cursor = (cursor + 1).min(value.len()),
                KeyCode::Home => cursor = 0,
                KeyCode::End => cursor = value.len(),
                KeyCode::Backspace if cursor > 0 => {
                    value.remove(cursor - 1);
                    cursor -= 1;
                }
                KeyCode::Delete if cursor < value.len() => {
                    value.remove(cursor);
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    value.clear();
                    cursor = 0;
                }
                KeyCode::Char(c)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    value.insert(cursor, c);
                    cursor += 1;
                }
                _ => {}
            }
        }
    }

    pub fn browse(&mut self, start: &Path, question: &str) -> Result<Option<PathBuf>> {
        let mut current = start.to_path_buf();
        let mut cursor = 0usize;
        let mut notice: Option<String> = None;
        loop {
            let mut dirs = std::fs::read_dir(&current)
                .map_err(|e| err(10, format!("Cannot list {}: {e}", current.display())))?
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| path.is_dir() && path.file_name().is_none_or(|name| name != ".git"))
                .collect::<Vec<_>>();
            dirs.sort();
            let parent_allowed = current.parent().is_some();
            let mut rows = vec!["Use this directory".to_owned()];
            if parent_allowed {
                rows.push("..  Parent directory".to_owned());
            }
            rows.extend(
                dirs.iter()
                    .map(|p| format!("{}/", p.file_name().unwrap_or_default().to_string_lossy())),
            );
            rows.push("+ New Directory".to_owned());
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
                    "↑↓ Directory  ·  Enter Open/Select  ·  ← Parent  ·  n New  ·  Esc Back",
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
            match key {
                KeyCode::Up => cursor = cursor.saturating_sub(1),
                KeyCode::Down => cursor = (cursor + 1).min(rows.len() - 1),
                KeyCode::Esc => return Ok(None),
                KeyCode::Left => {
                    current.pop();
                    cursor = 0;
                }
                KeyCode::Char('n') | KeyCode::Enter | KeyCode::Right
                    if key == KeyCode::Char('n') || cursor == rows.len() - 1 =>
                {
                    if let Some(name) = self.prompt("New directory name", "")? {
                        let relative = crate::config::safe_relative(&name, "directory name");
                        if relative
                            .as_ref()
                            .map_or(true, |p| p.components().count() != 1)
                            || name == "."
                        {
                            notice = Some("Enter one valid directory name.".into());
                            continue;
                        }
                        let new_path = current.join(name);
                        if let Err(e) = std::fs::create_dir(&new_path) {
                            notice = Some(format!("Cannot create directory: {e}"));
                            continue;
                        }
                        current = new_path;
                        cursor = 0;
                        notice = None;
                    }
                }
                KeyCode::Enter | KeyCode::Right => match cursor {
                    0 => return Ok(Some(current)),
                    1 if parent_allowed => {
                        current.pop();
                        cursor = 0;
                    }
                    i => {
                        current = dirs[i - 1 - usize::from(parent_allowed)].clone();
                        cursor = 0;
                    }
                },
                _ => {}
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
                        format!("{} {row}", if selected[i] { "[✓]" } else { "[ ]" })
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
                        "↑↓ Move  ·  Space Toggle  ·  Enter Confirm  ·  Esc Back"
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
            match self.key()?.code {
                KeyCode::Up => cursor = cursor.saturating_sub(1),
                KeyCode::Down => cursor = (cursor + 1).min(rows.len() - 1),
                KeyCode::Char(' ') if multi => selected[cursor] = !selected[cursor],
                KeyCode::Enter | KeyCode::Right => {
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
                KeyCode::Esc => return Ok(None),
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
    steps: Vec<String>,
    current: usize,
    activity: Vec<String>,
    finished: Option<String>,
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
            steps: steps.iter().map(|s| (*s).to_owned()).collect(),
            current: 0,
            activity: Vec::new(),
            finished: None,
        };
        progress.draw()?;
        Ok(Some(progress))
    }

    fn draw(&mut self) -> Result<()> {
        let section = self.section.clone();
        let workspace = self.workspace.clone();
        let config_dir = self.config_dir.clone();
        let steps = self.steps.clone();
        let current = self.current;
        let activity = self.activity.clone();
        let finished = self.finished.clone();
        self.tui.draw(|frame| {
            if let Some(config_dir) = config_dir {
                let status = finished
                    .as_deref()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{} / {} complete", current, steps.len()));
                let body = config_shell(
                    frame,
                    &section,
                    if finished.is_some() {
                        "F10 Exit"
                    } else {
                        "Progress updates automatically"
                    },
                    &workspace,
                    &config_dir,
                    &status,
                );
                render_config_progress(frame, body, &steps, current, &activity);
                return;
            }
            let needs_attention = finished
                .as_deref()
                .is_some_and(|status| status.contains("failed") || status.contains("failure"));
            let body = shell(
                frame,
                &section,
                if needs_attention {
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
                if finished.is_some() {
                    "F10 Exit"
                } else {
                    "Progress updates automatically"
                },
                &workspace,
                finished
                    .as_deref()
                    .unwrap_or(&format!("{} / {} complete", current, steps.len())),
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
            let rows = steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    format!(
                        "{} {s}",
                        if i < current {
                            "✓"
                        } else if i == current {
                            "●"
                        } else {
                            "○"
                        }
                    )
                })
                .collect::<Vec<_>>();
            list_focus(
                frame,
                left,
                "STEPS",
                &rows,
                current.min(rows.len().saturating_sub(1)),
                TEAL,
                false,
            );
            let right_rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(5), Constraint::Min(1)])
                .split(right);
            frame.render_widget(
                Gauge::default()
                    .block(theme::panel("PROGRESS", false))
                    .gauge_style(Style::default().fg(LIME).bg(FOCUS))
                    .percent(if steps.is_empty() {
                        100
                    } else {
                        (current * 100 / steps.len()) as u16
                    }),
                right_rows[0],
            );
            details(frame, right_rows[1], "ACTIVITY", &activity);
        })
    }

    pub fn note(&mut self, message: impl Into<String>) -> Result<()> {
        self.activity.push(message.into());
        if self.activity.len() > 18 {
            self.activity.remove(0);
        }
        self.draw()
    }

    pub fn advance(&mut self) -> Result<()> {
        self.current = (self.current + 1).min(self.steps.len());
        self.draw()
    }

    pub fn complete(&mut self) -> Result<()> {
        self.current = self.steps.len();
        self.draw()
    }

    pub fn finish_and_wait(&mut self, status: impl Into<String>) -> Result<()> {
        self.current = self.steps.len();
        self.finished = Some(status.into());
        self.draw()?;
        loop {
            match self.tui.key()?.code {
                KeyCode::F(10) => return Ok(()),
                KeyCode::Null => self.draw()?,
                _ => {}
            }
        }
    }
}

fn config_progress_panel(frame: &mut Frame<'_>, area: Rect, title: &str, accent: Color) -> Rect {
    let panel = theme::config_panel(accent);
    let inner = panel.inner(area);
    frame.render_widget(panel, area);
    let [heading, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner)
        .as_ref()
        .try_into()
        .expect("two progress panel regions");
    frame.render_widget(
        Paragraph::new(title).style(Style::default().fg(TEAL).add_modifier(Modifier::BOLD)),
        heading,
    );
    content
}

fn render_config_progress(
    frame: &mut Frame<'_>,
    area: Rect,
    steps: &[String],
    current: usize,
    activity: &[String],
) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(30),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(area);
    let left = config_progress_panel(frame, columns[0], "STEPS", TEAL);
    let rows = steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            theme::item(
                format!(
                    "{} {step}",
                    if index < current {
                        "✓"
                    } else if index == current {
                        "●"
                    } else {
                        "○"
                    }
                ),
                false,
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(List::new(rows), left);

    let right_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(columns[2]);
    let progress_area = config_progress_panel(frame, right_rows[0], "PROGRESS", TEAL);
    frame.render_widget(
        Gauge::default()
            .gauge_style(Style::default().fg(LIME).bg(FOCUS))
            .percent(if steps.is_empty() {
                100
            } else {
                (current * 100 / steps.len()) as u16
            }),
        progress_area,
    );
    let activity_area =
        config_progress_panel(frame, right_rows[2], "ACTIVITY", theme::FOCUSED_BORDER);
    frame.render_widget(
        Paragraph::new(activity.join("\n"))
            .style(Style::default().fg(TEXT))
            .wrap(Wrap { trim: false }),
        activity_area,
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
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(2),
            Constraint::Min(5),
            Constraint::Length(3),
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
    let foot_row = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Min(1)])
        .split(footer_inner);
    frame.render_widget(
        Paragraph::new(footer_legend(keys)).style(Style::default().bg(FOOTER)),
        foot_row[0],
    );
    frame.render_widget(
        Paragraph::new(format!("● {workspace}  ·  {status}"))
            .alignment(ratatui::layout::Alignment::Right)
            .style(Style::default().fg(TEAL).bg(FOOTER)),
        foot_row[1],
    );
    vertical[2]
}

fn footer_legend(keys: &str) -> Line<'_> {
    let mut hints = Vec::new();
    for (i, hint) in keys
        .split('·')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        if i > 0 {
            hints.push(Span::styled("  ·  ", Style::default().fg(DIM)));
        }
        let (key, action) = hint.split_once(' ').unwrap_or((hint, ""));
        hints.push(Span::styled(key, Style::default().fg(TEXT)));
        hints.push(Span::styled(format!(" {action}"), Style::default().fg(DIM)));
    }
    Line::from(hints)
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
            Constraint::Length(14),
        ])
        .split(header_inner);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                ">_ ",
                Style::default().fg(LIME).add_modifier(Modifier::BOLD),
            ),
            Span::styled("│", Style::default().fg(LINE)),
            Span::raw("  "),
            Span::styled(
                "agentenv",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                concat!("  ·  version: ", env!("CARGO_PKG_VERSION")),
                Style::default().fg(DIM),
            ),
        ]))
        .style(Style::default().bg(CHROME)),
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
    let footer_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(footer_inner);
    frame.render_widget(
        Paragraph::new(footer_legend(keys)).style(Style::default().bg(CHROME)),
        footer_rows[0],
    );
    let footer_parts = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(
                (status.chars().count().saturating_add(3).min(48) as u16)
                    .min(footer_inner.width / 2),
            ),
        ])
        .split(footer_rows[2]);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("Workspace  ", Style::default().fg(DIM)),
            Span::styled(workspace.to_owned(), Style::default().fg(TEXT)),
            Span::styled("  ·  Config  ", Style::default().fg(DIM)),
            Span::styled(config_id.to_owned(), Style::default().fg(TEXT)),
        ]))
        .style(Style::default().bg(CHROME)),
        footer_parts[0],
    );
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("● ", Style::default().fg(TEAL)),
            Span::styled(status.to_owned(), Style::default().fg(TEAL)),
        ]))
        .alignment(ratatui::layout::Alignment::Right)
        .style(Style::default().bg(CHROME)),
        footer_parts[1],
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
            title.to_uppercase(),
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )))
        .style(Style::default().bg(PANEL)),
        area,
    );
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
    config_list_with_tree(frame, area, title, items, selected, focused, accent, false);
}

pub fn config_tree_list(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    items: &[String],
    selected: usize,
    focused: bool,
    accent: Color,
) {
    config_list_with_tree(frame, area, title, items, selected, focused, accent, true);
}

#[allow(clippy::too_many_arguments)]
fn config_list_with_tree(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    items: &[String],
    selected: usize,
    focused: bool,
    accent: Color,
    tree: bool,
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
    config_heading(frame, heading, title);
    let rows = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let selected_row = index == selected;
            let active = focused && selected_row;
            let color = if selected_row {
                TEXT
            } else {
                theme::CONFIG_MUTED
            };
            let branch = tree
                .then(|| {
                    ["  ├─ ", "  └─ ", "  │  ├─ ", "  │  └─ "]
                        .iter()
                        .find_map(|prefix| item.strip_prefix(prefix).map(|name| (*prefix, name)))
                })
                .flatten();
            let mut spans = vec![Span::styled(
                if tree && item.starts_with("▾ ") {
                    ""
                } else if active {
                    "▸ "
                } else {
                    "  "
                },
                Style::default().fg(if active { LIME } else { PANEL }),
            )];
            let text_style = Style::default().fg(color).add_modifier(if selected_row {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
            if let Some((prefix, name)) = branch {
                spans.clear();
                spans.push(Span::styled(prefix.trim(), text_style));
                spans.push(Span::styled(
                    if active { "▸ " } else { "  " },
                    Style::default().fg(if active { LIME } else { PANEL }),
                ));
                spans.push(Span::styled(name, text_style));
            } else if let Some((prefix, marker, suffix)) = ["[✓]", "[ ]"]
                .iter()
                .find_map(|marker| item.split_once(marker).map(|(a, b)| (a, *marker, b)))
            {
                spans.push(Span::styled(prefix, text_style));
                spans.push(Span::styled(
                    marker,
                    Style::default().fg(if marker == "[✓]" {
                        LIME
                    } else {
                        theme::CONFIG_MUTED
                    }),
                ));
                spans.push(Span::styled(suffix, text_style));
            } else {
                spans.push(Span::styled(item.as_str(), text_style));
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
    frame.render_stateful_widget(
        List::new(rows).style(Style::default().bg(PANEL)),
        content,
        &mut state,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn config_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; 3],
    rows: &[(String, String, String)],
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
    config_heading(frame, heading, title);

    let widths = column_widths(
        &headers,
        rows.iter().map(|(name, category, activation)| {
            [name.as_str(), category.as_str(), activation.as_str()]
        }),
    );
    let row_count = rows.len();
    let rows = rows
        .iter()
        .map(|(name, category, activation)| {
            Row::new([
                Cell::from(name.as_str()),
                Cell::from(category.as_str()),
                Cell::from(activation.as_str()),
            ])
            .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL))
        })
        .collect::<Vec<_>>();
    let header = Row::new(headers)
        .style(
            Style::default()
                .fg(theme::TEXT)
                .bg(PANEL)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(2)
        .highlight_symbol(if focused { "▸ " } else { "  " })
        .row_highlight_style(Style::default().fg(TEXT).add_modifier(Modifier::BOLD))
        .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL));
    let mut state =
        TableState::default().with_selected((selected != usize::MAX).then_some(selected));
    frame.render_stateful_widget(table, content, &mut state);
    let viewport = content.height.saturating_sub(2) as usize;
    config_scrollbar(
        frame,
        area,
        content,
        row_count.saturating_sub(viewport) + 1,
        state.offset(),
        viewport,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn config_activation_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; 3],
    rows: &[ActivationTableRow],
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
    config_heading(frame, heading, title);

    let widths = column_widths(
        &headers,
        rows.iter().map(|(active, _, second, third)| {
            [
                if *active { "[✓]" } else { "[ ]" },
                second.as_str(),
                third.as_str(),
            ]
        }),
    );
    let rows = rows
        .iter()
        .enumerate()
        .map(|(index, (active, locked, second, third))| {
            let status = if *active { "[✓]" } else { "[ ]" };
            let status_color = if *active && *locked {
                theme::ERROR
            } else if *active {
                LIME
            } else {
                theme::CONFIG_MUTED
            };
            Row::new([
                Cell::from(status).style(Style::default().fg(status_color).bg(PANEL)),
                Cell::from(second.as_str()),
                Cell::from(third.as_str()),
            ])
            .style(
                Style::default()
                    .fg(if index == selected {
                        TEXT
                    } else {
                        theme::CONFIG_MUTED
                    })
                    .bg(PANEL),
            )
        })
        .collect::<Vec<_>>();
    let header = Row::new(headers)
        .style(
            Style::default()
                .fg(theme::TEXT)
                .bg(PANEL)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(2)
        .highlight_symbol(if focused { "▸ " } else { "  " })
        .row_highlight_style(Style::default().add_modifier(Modifier::BOLD))
        .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL));
    let mut state =
        TableState::default().with_selected((selected != usize::MAX).then_some(selected));
    frame.render_stateful_widget(table, content, &mut state);
}

#[allow(clippy::too_many_arguments)]
pub fn config_grid_table<const N: usize>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; N],
    rows: &[[String; N]],
    selected: usize,
    focused: bool,
    accent: Color,
) {
    render_config_grid_table(
        frame, area, title, headers, rows, selected, focused, accent, false,
    );
}

/// Render a bounded table with a scrollbar and keep the selected row visible.
#[allow(clippy::too_many_arguments)]
pub fn config_scrolling_grid_table<const N: usize>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; N],
    rows: &[[String; N]],
    selected: usize,
    focused: bool,
    accent: Color,
) {
    render_config_grid_table(
        frame, area, title, headers, rows, selected, focused, accent, true,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_config_grid_table<const N: usize>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; N],
    rows: &[[String; N]],
    selected: usize,
    focused: bool,
    accent: Color,
    scrolling: bool,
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
    config_heading(frame, heading, title);
    let mut headers = headers.map(str::to_owned);
    headers[0] = format!("  {}", headers[0]);
    let cells = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut cells = row.clone();
            cells[0] = format!(
                "{}{}",
                if focused && index == selected {
                    "▸ "
                } else {
                    "  "
                },
                cells[0]
            );
            cells
        })
        .collect::<Vec<_>>();
    let mut widths = column_widths(
        &headers.each_ref().map(String::as_str),
        cells.iter().map(|row| row.each_ref().map(String::as_str)),
    );
    if scrolling && N > 1 {
        // Leave room for every header and the flexible final column on narrow terminals.
        let spacing = 2usize.saturating_mul(N - 1);
        let minimums: Vec<_> = headers
            .iter()
            .map(|h| Span::raw(h.as_str()).width())
            .collect();
        let mut remaining =
            usize::from(content.width).saturating_sub(spacing + minimums[N - 1].min(12));
        for i in 0..N - 1 {
            let reserve: usize = minimums[i + 1..N - 1].iter().sum();
            let desired = match widths[i] {
                Constraint::Length(width) => usize::from(width),
                _ => 0,
            };
            let width = desired.min(remaining.saturating_sub(reserve));
            widths[i] = Constraint::Length(width.min(u16::MAX as usize) as u16);
            remaining = remaining.saturating_sub(width);
        }
    }
    let header = Row::new(headers)
        .style(
            Style::default()
                .fg(theme::TEXT)
                .bg(PANEL)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);
    let cells_len = cells.len();
    let rows = cells
        .into_iter()
        .enumerate()
        .map(|(index, cells)| {
            let row = Row::new(cells);
            if focused && index == selected {
                row.style(Style::default().fg(TEXT).add_modifier(Modifier::BOLD))
            } else {
                row
            }
        })
        .collect::<Vec<_>>();
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(2)
        .row_highlight_style(Style::default().fg(TEXT).add_modifier(Modifier::BOLD))
        .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL));
    let visible = content.height.saturating_sub(2) as usize;
    let offset = if selected == usize::MAX {
        0
    } else {
        selected.saturating_add(1).saturating_sub(visible.max(1))
    };
    let mut state = TableState::default().with_offset(offset);
    frame.render_stateful_widget(table, content, &mut state);
    if scrolling {
        config_scrollbar(frame, area, content, cells_len, offset, visible);
    }
}

pub fn config_profile_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    rows: &[ActivationTableRow],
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
    config_heading(frame, heading, title);
    let widths = column_widths(
        &["STATUS", "MARKETPLACE", "NAME"],
        rows.iter().map(|(active, _, market, name)| {
            [
                if *active { "[✓]" } else { "[ ]" },
                market.as_str(),
                name.as_str(),
            ]
        }),
    );
    let header = Row::new(["STATUS", "MARKETPLACE", "NAME"])
        .style(
            Style::default()
                .fg(theme::TEXT)
                .bg(PANEL)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);
    let rows = rows
        .iter()
        .enumerate()
        .map(|(index, (active, locked, market, name))| {
            let status = if *active { "[✓]" } else { "[ ]" };
            let color = if *active && *locked {
                theme::ERROR
            } else if *active {
                LIME
            } else {
                theme::CONFIG_MUTED
            };
            Row::new([
                Cell::from(status).style(Style::default().fg(color).bg(PANEL)),
                Cell::from(market.as_str()),
                Cell::from(name.as_str()),
            ])
            .style(
                Style::default()
                    .fg(if index == selected {
                        TEXT
                    } else {
                        theme::CONFIG_MUTED
                    })
                    .bg(PANEL),
            )
        })
        .collect::<Vec<_>>();
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(1)
        .highlight_symbol(if focused { "▸ " } else { "  " })
        .row_highlight_style(Style::default().add_modifier(Modifier::BOLD))
        .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL));
    let mut state =
        TableState::default().with_selected((selected != usize::MAX).then_some(selected));
    frame.render_stateful_widget(table, content, &mut state);
}

fn detail_label_width(rows: &[(String, String)], width: usize) -> usize {
    key_column_width(rows).min(width.saturating_sub(2))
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
    let block = theme::config_panel(accent);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [heading, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(0)])
        .areas(inner);
    config_heading(frame, heading, title);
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

pub fn config_readonly_hooks(
    frame: &mut Frame<'_>,
    area: Rect,
    rows: &[(String, String)],
    selected: usize,
    focused: bool,
) {
    let accent = if focused {
        TEAL
    } else {
        theme::INSPECTOR_ACCENT
    };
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
    config_heading(frame, heading, "PLUGIN HOOKS");
    let widths = column_widths(
        &["EVENT", "HOOK"],
        rows.iter()
            .map(|(event, hook)| [event.as_str(), hook.as_str()]),
    );
    let header = Row::new(["EVENT", "HOOK"])
        .style(
            Style::default()
                .fg(theme::TEXT)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);
    let table = Table::new(
        rows.iter()
            .map(|(event, hook)| Row::new([event.as_str(), hook.as_str()])),
        widths,
    )
    .header(header)
    .column_spacing(2)
    .highlight_symbol(if focused { "▸ " } else { "  " })
    .row_highlight_style(Style::default().fg(TEXT).add_modifier(Modifier::BOLD))
    .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL));
    let mut state =
        TableState::default().with_selected((selected != usize::MAX).then_some(selected));
    frame.render_stateful_widget(table, content, &mut state);
}

pub fn config_detail_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    rows: &[(String, String)],
) {
    let block = theme::config_panel(theme::INSPECTOR_ACCENT);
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
    let label_width = detail_label_width(rows, content.width as usize);
    let value_width = (content.width as usize)
        .saturating_sub(label_width + 1)
        .max(1);
    let mut lines = Vec::new();
    for (key, value) in rows {
        let wrapped = wrap_diagnostic(if value.is_empty() { "—" } else { value }, value_width);
        for (index, line) in wrapped.into_iter().enumerate() {
            let label = if index == 0 { key.as_str() } else { "" };
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{} ", pad_label(label, label_width)),
                    Style::default().fg(theme::TEXT),
                ),
                Span::raw(line),
            ]));
        }
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL)),
        content,
    );
}

pub fn config_key_value_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    rows: &[(String, String)],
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
    config_heading(frame, heading, title);
    let widths = column_widths(
        &["SETTING", "VALUE"],
        rows.iter()
            .map(|(key, value)| [key.as_str(), value.as_str()]),
    );
    let header = Row::new(["SETTING", "VALUE"])
        .style(
            Style::default()
                .fg(theme::TEXT)
                .bg(PANEL)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);
    let rows = rows
        .iter()
        .map(|(key, value)| Row::new([key.as_str(), value.as_str()]))
        .collect::<Vec<_>>();
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(2)
        .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL));
    frame.render_widget(table, content);
}

/// Render a settings form with an optional leading setting and an add action.
#[allow(clippy::too_many_arguments)]
pub fn config_settings_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; 2],
    rows: &[[String; 2]],
    leading: Option<(&str, &str)>,
    add_action: Option<&str>,
    selected: usize,
    focused: bool,
) {
    let accent = if focused {
        TEAL
    } else {
        theme::INSPECTOR_ACCENT
    };
    let block = theme::config_panel(accent);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [heading, content] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(0)])
        .areas(inner);
    config_heading(frame, heading, title);
    let leading_count = usize::from(leading.is_some());
    let leading_height = if leading.is_some() { 2 } else { 0 };
    let action_height = if add_action.is_some() { 2 } else { 0 };
    let table_height = (rows.len() + 2).min(u16::MAX as usize) as u16;
    let available = content
        .height
        .saturating_sub(leading_height + action_height);
    let [lead, table_area, action_area] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(leading_height),
            Constraint::Length(table_height.min(available)),
            Constraint::Min(0),
        ])
        .areas(content);
    let selected_style = theme::selected_style();
    if let Some((label, value)) = leading {
        let active = focused && selected == 0;
        let line = Line::from(vec![
            Span::raw(if active { "▸ " } else { "  " }),
            Span::raw(aligned_rows(&[(label, value)]).remove(0)),
        ]);
        frame.render_widget(
            Paragraph::new(line).style(if active {
                selected_style
            } else {
                Style::default().fg(theme::CONFIG_MUTED).bg(PANEL)
            }),
            lead,
        );
    }
    let row_index = selected.checked_sub(leading_count);
    let cells = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let active = focused && row_index == Some(index);
            [
                format!("{}{}", if active { "▸ " } else { "  " }, row[0]),
                row[1].clone(),
            ]
        })
        .collect::<Vec<_>>();
    let headers = [format!("  {}", headers[0]), headers[1].to_owned()];
    let widths = column_widths(
        &headers.each_ref().map(String::as_str),
        cells.iter().map(|row| row.each_ref().map(String::as_str)),
    );
    let table_rows = cells
        .into_iter()
        .enumerate()
        .map(|(index, cells)| {
            Row::new(cells).style(if focused && row_index == Some(index) {
                selected_style
            } else {
                Style::default().fg(theme::CONFIG_MUTED).bg(PANEL)
            })
        })
        .collect::<Vec<_>>();
    let header = Row::new(headers)
        .style(
            Style::default()
                .fg(TEXT)
                .bg(PANEL)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);
    let table = Table::new(table_rows, widths)
        .header(header)
        .column_spacing(2)
        .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL));
    let visible = table_area.height.saturating_sub(2) as usize;
    let offset = row_index.map_or(0, |index| {
        index
            .saturating_add(1)
            .saturating_sub(visible.max(1))
            .min(rows.len().saturating_sub(visible))
    });
    let mut state = TableState::default().with_offset(offset);
    frame.render_stateful_widget(table, table_area, &mut state);
    if let Some(action) = add_action {
        if action_area.height > 1 {
            let active = focused && selected == rows.len() + leading_count;
            let line = format!("{}{}", if active { "▸ " } else { "  " }, action);
            let line_area = Rect::new(action_area.x, action_area.y + 1, action_area.width, 1);
            frame.render_widget(
                Paragraph::new(line).style(if active {
                    selected_style
                } else {
                    Style::default().fg(theme::CONFIG_MUTED).bg(PANEL)
                }),
                line_area,
            );
        }
    }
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
    let mut state = ScrollbarState::new(length.max(1))
        .position(position.min(length.saturating_sub(1)))
        .viewport_content_length(viewport.max(1));
    frame.render_stateful_widget(scrollbar, area, &mut state);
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
    config_heading(frame, heading, title);
    frame.render_widget(
        Paragraph::new(lines.join("\n"))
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
    frame.render_stateful_widget(
        List::new(rows).style(Style::default().bg(PANEL)),
        content,
        &mut state,
    );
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
        .map(|(i, s)| theme::item(s.clone(), focused && i == selected))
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
        Paragraph::new(lines.join("\n"))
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
                assert_eq!(positions[index + 1] - positions[index], expected + spacing);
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
    fn tree_selection_stays_in_the_first_position() {
        let mut terminal = Terminal::new(TestBackend::new(50, 12)).unwrap();
        terminal
            .draw(|frame| {
                config_tree_list(
                    frame,
                    frame.area(),
                    "PROJECT PATHS",
                    &[
                        "▾ frontend/".into(),
                        "  ├─ Profiles".into(),
                        "  └─ Skills".into(),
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
