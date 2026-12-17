use super::tui;
use crate::ui::theme;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

pub(super) struct TextEditor {
    chars: Vec<char>,
    cursor: usize,
    row_offset: usize,
    column_offset: usize,
    crlf: bool,
    manual_scroll: bool,
}

impl TextEditor {
    pub fn new(text: &str) -> Self {
        Self {
            chars: text.replace("\r\n", "\n").chars().collect(),
            cursor: 0,
            row_offset: 0,
            column_offset: 0,
            crlf: text.contains("\r\n"),
            manual_scroll: false,
        }
    }

    pub fn text(&self) -> String {
        let text = self.chars.iter().collect::<String>();
        if self.crlf {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.manual_scroll = false;
        let inserted: Vec<char> = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
            .collect();
        let count = inserted.len();
        self.chars.splice(self.cursor..self.cursor, inserted);
        self.cursor += count;
    }

    fn line_start(&self) -> usize {
        self.chars[..self.cursor]
            .iter()
            .rposition(|ch| *ch == '\n')
            .map_or(0, |index| index + 1)
    }

    fn line_end(&self) -> usize {
        self.chars[self.cursor..]
            .iter()
            .position(|ch| *ch == '\n')
            .map_or(self.chars.len(), |index| self.cursor + index)
    }

    fn move_vertically(&mut self, down: bool) {
        let start = self.line_start();
        let column = self.cursor - start;
        if down {
            let end = self.line_end();
            if end < self.chars.len() {
                self.cursor = end + 1;
                self.cursor = (self.cursor + column).min(self.line_end());
            }
        } else if start > 0 {
            self.cursor = start - 1;
            self.cursor = (self.line_start() + column).min(self.cursor);
        }
    }

    pub fn key(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::Up | KeyCode::Down)
        {
            self.manual_scroll = true;
            self.row_offset = if key.code == KeyCode::Down {
                self.row_offset.saturating_add(1)
            } else {
                self.row_offset.saturating_sub(1)
            };
            return;
        }
        self.manual_scroll = false;
        match key.code {
            KeyCode::Up => self.move_vertically(false),
            KeyCode::Down => self.move_vertically(true),
            KeyCode::PageUp | KeyCode::PageDown => {
                for _ in 0..10 {
                    self.move_vertically(key.code == KeyCode::PageDown);
                }
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.chars.len()),
            KeyCode::Home => self.cursor = if control { 0 } else { self.line_start() },
            KeyCode::End => {
                self.cursor = if control {
                    self.chars.len()
                } else {
                    self.line_end()
                }
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.chars.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.chars.len() => {
                self.chars.remove(self.cursor);
            }
            KeyCode::Char('u') if control => {
                self.chars.clear();
                self.cursor = 0;
            }
            KeyCode::Enter => self.paste("\n"),
            KeyCode::Tab => self.paste("    "),
            KeyCode::Char(ch) if !control && !key.modifiers.contains(KeyModifiers::ALT) => {
                self.chars.insert(self.cursor, ch);
                self.cursor += 1;
            }
            _ => {}
        }
    }

    fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let before = self.chars[..self.cursor].iter().collect::<String>();
        let row = before.bytes().filter(|byte| *byte == b'\n').count();
        let column =
            Line::from(display_line(before.rsplit('\n').next().unwrap_or_default())).width();
        let line_count = self.chars.iter().filter(|ch| **ch == '\n').count() + 1;
        if !self.manual_scroll {
            self.row_offset = keep_visible(self.row_offset, row, area.height as usize);
        }
        self.row_offset = self
            .row_offset
            .min(line_count.saturating_sub(area.height as usize));
        self.column_offset = keep_visible(self.column_offset, column, area.width as usize);
        let text = self.chars.iter().collect::<String>();
        let rows: Vec<Line<'_>> = text
            .split('\n')
            .skip(self.row_offset)
            .take(area.height as usize)
            .map(|line| Line::from(display_line(line)))
            .collect();
        frame.render_widget(
            Paragraph::new(rows)
                .style(Style::default().fg(tui::TEXT).bg(tui::PANEL))
                .scroll((0, self.column_offset.min(u16::MAX as usize) as u16)),
            area,
        );
        if area.width > 0
            && area.height > 0
            && row >= self.row_offset
            && row < self.row_offset + area.height as usize
        {
            frame.set_cursor_position((
                area.x + (column - self.column_offset) as u16,
                area.y + (row - self.row_offset) as u16,
            ));
        }
    }
}

fn keep_visible(offset: usize, position: usize, size: usize) -> usize {
    offset
        .min(position)
        .max(position.saturating_sub(size.saturating_sub(1)))
}

fn display_line(line: &str) -> String {
    line.replace('\t', "    ")
        .chars()
        .filter(|ch| !ch.is_control())
        .collect()
}

fn wrap_preview(text: &str, width: u16) -> Vec<Line<'static>> {
    let width = usize::from(width.max(1));
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let mut row = String::new();
        let mut occupied = 0;
        for ch in display_line(line).chars() {
            let ch_width = Span::raw(ch.to_string()).width();
            if !row.is_empty() && occupied + ch_width > width {
                rows.push(Line::from(std::mem::take(&mut row)));
                occupied = 0;
            }
            row.push(ch);
            occupied += ch_width;
        }
        rows.push(Line::from(row));
    }
    rows
}

pub(super) fn render_text_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    filename: &str,
    text: &str,
    offset: &mut usize,
    editor: Option<&mut TextEditor>,
) {
    let block = theme::config_panel(if editor.is_some() {
        tui::TEAL
    } else {
        theme::INSPECTOR_ACCENT
    });
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let heading = Rect::new(inner.x, inner.y, inner.width, inner.height.min(2));
    let body = Rect::new(
        inner.x,
        heading.bottom(),
        inner.width,
        inner.height.saturating_sub(2),
    );
    if let Some(editor) = editor {
        tui::config_heading(frame, heading, &format!("Edit {filename}"));
        editor.render(frame, body);
        let length = editor.chars.iter().filter(|ch| **ch == '\n').count() + 1;
        tui::config_scrollbar(
            frame,
            area,
            body,
            length.saturating_sub(body.height as usize) + 1,
            editor.row_offset,
            body.height as usize,
            true,
        );
    } else {
        tui::config_heading(frame, heading, &format!("{filename} · Shift+↑/↓ scroll"));
        let rows = wrap_preview(if text.is_empty() { "Empty" } else { text }, body.width);
        let height = body.height as usize;
        *offset = (*offset).min(rows.len().saturating_sub(height));
        let scroll_length = rows.len().saturating_sub(height) + 1;
        let visible: Vec<_> = rows.into_iter().skip(*offset).take(height).collect();
        frame.render_widget(
            Paragraph::new(visible).style(Style::default().fg(theme::CONFIG_MUTED).bg(tui::PANEL)),
            body,
        );
        tui::config_scrollbar(frame, area, body, scroll_length, *offset, height, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn shifted_arrows_scroll_without_moving_the_edit_cursor() {
        let mut editor = TextEditor::new("one\ntwo\nthree\nfour\nfive\nsix\nseven");
        let mut terminal = Terminal::new(TestBackend::new(30, 3)).unwrap();
        editor.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        terminal
            .draw(|frame| editor.render(frame, frame.area()))
            .unwrap();
        assert_eq!(editor.cursor, 0);
        assert_eq!(editor.row_offset, 1);
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "t");
        editor.key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        terminal
            .draw(|frame| editor.render(frame, frame.area()))
            .unwrap();
        assert_eq!(editor.row_offset, 0);
        editor.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert!(editor.cursor > 0);
        assert!(!editor.manual_scroll);
    }
}
