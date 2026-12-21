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
    wrap_width: Option<usize>,
}

struct VisualRow {
    text: String,
    positions: Vec<(usize, usize)>,
}

impl VisualRow {
    fn start(&self) -> usize {
        self.positions[0].0
    }

    fn column(&self, cursor: usize) -> usize {
        self.positions
            .iter()
            .rev()
            .find(|(position, _)| *position <= cursor)
            .map_or(0, |(_, column)| *column)
    }

    fn cursor_at(&self, column: usize, continues: bool) -> usize {
        let positions = if continues && self.positions.len() > 1 {
            &self.positions[..self.positions.len() - 1]
        } else {
            &self.positions
        };
        positions
            .iter()
            .rev()
            .find(|(_, position)| *position <= column)
            .map_or(self.start(), |(position, _)| *position)
    }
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
            wrap_width: None,
        }
    }

    pub fn new_wrapped(text: &str) -> Self {
        Self {
            wrap_width: Some(80),
            ..Self::new(text)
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
        if let Some(width) = self.wrap_width {
            let rows = self.visual_rows(width);
            let row = rows
                .iter()
                .rposition(|row| row.start() <= self.cursor)
                .unwrap_or(0);
            let column = rows[row].column(self.cursor);
            let next = if down {
                (row + 1).min(rows.len() - 1)
            } else {
                row.saturating_sub(1)
            };
            if next != row {
                let continues = rows.get(next + 1).is_some_and(|following| {
                    rows[next]
                        .positions
                        .last()
                        .is_some_and(|(end, _)| *end == following.start())
                });
                self.cursor = rows[next].cursor_at(column, continues);
            }
            return;
        }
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

    fn render(&mut self, frame: &mut Frame<'_>, area: Rect) -> usize {
        if self.wrap_width.is_some() {
            self.wrap_width = Some(usize::from(area.width.max(1)));
            let rows = self.visual_rows(self.wrap_width.unwrap_or(1));
            let length = rows.len();
            let row = rows
                .iter()
                .rposition(|row| row.start() <= self.cursor)
                .unwrap_or(0);
            let column = rows[row].column(self.cursor);
            if !self.manual_scroll {
                self.row_offset = keep_visible(self.row_offset, row, area.height as usize);
            }
            self.row_offset = self
                .row_offset
                .min(rows.len().saturating_sub(area.height as usize));
            let lines: Vec<_> = rows
                .into_iter()
                .skip(self.row_offset)
                .take(area.height as usize)
                .map(|row| Line::from(row.text))
                .collect();
            frame.render_widget(
                Paragraph::new(lines).style(Style::default().fg(tui::TEXT).bg(tui::PANEL)),
                area,
            );
            if area.width > 0
                && area.height > 0
                && row >= self.row_offset
                && row < self.row_offset + area.height as usize
            {
                frame.set_cursor_position((
                    area.x + column.min(usize::from(area.width - 1)) as u16,
                    area.y + (row - self.row_offset) as u16,
                ));
            }
            return length;
        }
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
        line_count
    }

    fn visual_rows(&self, width: usize) -> Vec<VisualRow> {
        let width = width.max(1);
        let mut rows = Vec::new();
        let mut start = 0;
        for line in self.chars.split(|ch| *ch == '\n') {
            let raw: String = line.iter().collect();
            let shown = display_line(&raw);
            // Redact the complete logical line before wrapping. Keep source
            // positions for normal text and approximate them for redacted text.
            let glyphs: Vec<(usize, usize, String, usize, bool)> =
                if crate::git_url::redact(&raw) == raw {
                    line.iter()
                        .enumerate()
                        .map(|(index, ch)| {
                            let text = if *ch == '\t' {
                                "    ".into()
                            } else if ch.is_control() {
                                String::new()
                            } else {
                                ch.to_string()
                            };
                            let cells = Span::raw(text.as_str()).width();
                            (
                                start + index,
                                start + index + 1,
                                text,
                                cells,
                                ch.is_whitespace(),
                            )
                        })
                        .collect()
                } else {
                    let shown: Vec<_> = shown.chars().collect();
                    let count = shown.len().max(1);
                    shown
                        .iter()
                        .enumerate()
                        .map(|(index, ch)| {
                            let text = ch.to_string();
                            let cells = Span::raw(text.as_str()).width();
                            (
                                start + index * line.len() / count,
                                start + (index + 1) * line.len() / count,
                                text,
                                cells,
                                ch.is_whitespace(),
                            )
                        })
                        .collect()
                };
            if glyphs.is_empty() {
                rows.push(VisualRow {
                    text: String::new(),
                    positions: vec![(start, 0)],
                });
            }
            let mut first = 0;
            while first < glyphs.len() {
                let mut end = first;
                let mut cells = 0;
                let mut word_end = None;
                while end < glyphs.len() {
                    let glyph = &glyphs[end];
                    if end > first && cells + glyph.3 > width {
                        break;
                    }
                    cells += glyph.3;
                    end += 1;
                    if glyph.4 {
                        word_end = Some(end);
                    }
                }
                if end < glyphs.len() {
                    if let Some(boundary) = word_end {
                        end = boundary;
                    }
                }
                let mut text = String::new();
                let mut positions = vec![(glyphs[first].0, 0)];
                let mut column = 0;
                for (_, end_position, glyph, cells, _) in &glyphs[first..end] {
                    text.push_str(glyph);
                    column += cells;
                    positions.push((*end_position, column));
                }
                rows.push(VisualRow { text, positions });
                first = end;
            }
            start += line.len() + 1;
        }
        rows
    }
}

fn keep_visible(offset: usize, position: usize, size: usize) -> usize {
    offset
        .min(position)
        .max(position.saturating_sub(size.saturating_sub(1)))
}

fn display_line(line: &str) -> String {
    crate::git_url::redact(line)
        .replace('\t', "    ")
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
        let length = editor.render(frame, body);
        tui::config_scrollbar(
            frame,
            area,
            body,
            length,
            editor.row_offset,
            body.height as usize,
        );
    } else {
        tui::config_heading(frame, heading, &format!("{filename} · Shift+↑/↓ scroll"));
        let rows = wrap_preview(if text.is_empty() { "Empty" } else { text }, body.width);
        let height = body.height as usize;
        *offset = (*offset).min(rows.len().saturating_sub(height));
        tui::render_text_viewport(frame, area, body, rows, *offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn wrapped_editor_keeps_source_lines_and_moves_by_visual_rows() {
        let mut editor = TextEditor::new_wrapped("abcdefghi\r\nXY");
        let mut terminal = Terminal::new(TestBackend::new(4, 4)).unwrap();
        terminal
            .draw(|frame| {
                editor.render(frame, frame.area());
            })
            .unwrap();
        let rows = editor.visual_rows(4);
        assert_eq!(
            rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>(),
            ["abcd", "efgh", "i", "XY"]
        );
        for _ in 0..6 {
            editor.key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        }
        editor.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(editor.cursor, 9);
        editor.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(editor.cursor, 5);
        assert_eq!(editor.text(), "abcdefghi\r\nXY");
        let mut wider = Terminal::new(TestBackend::new(10, 4)).unwrap();
        wider
            .draw(|frame| {
                editor.render(frame, frame.area());
            })
            .unwrap();
        assert_eq!(editor.visual_rows(10).len(), 2);
    }

    #[test]
    fn wrapped_editor_handles_wide_characters_and_redacts_before_wrapping() {
        let editor = TextEditor::new_wrapped("界界界\nhttps://user:secret@example.com/private");
        let rows = editor.visual_rows(4);
        assert_eq!(rows[0].text, "界界");
        assert_eq!(rows[1].text, "界");
        let shown = rows.iter().map(|row| row.text.as_str()).collect::<String>();
        assert!(!shown.contains("secret"));
        assert!(!shown.contains("private"));
    }

    #[test]
    fn shifted_arrows_scroll_without_moving_the_edit_cursor() {
        let mut editor = TextEditor::new("one\ntwo\nthree\nfour\nfive\nsix\nseven");
        let mut terminal = Terminal::new(TestBackend::new(30, 3)).unwrap();
        editor.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        terminal
            .draw(|frame| {
                editor.render(frame, frame.area());
            })
            .unwrap();
        assert_eq!(editor.cursor, 0);
        assert_eq!(editor.row_offset, 1);
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "t");
        editor.key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        terminal
            .draw(|frame| {
                editor.render(frame, frame.area());
            })
            .unwrap();
        assert_eq!(editor.row_offset, 0);
        editor.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert!(editor.cursor > 0);
        assert!(!editor.manual_scroll);
    }
}
