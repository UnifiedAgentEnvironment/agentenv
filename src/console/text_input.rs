use super::tui::{self, Input};
use crate::ui::theme;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::Frame;
use std::ops::Range;

#[derive(Default)]
pub(super) struct TextBuffer {
    chars: Vec<char>,
    cursor: usize,
}

impl TextBuffer {
    pub fn new(text: &str) -> Self {
        let chars = text.chars().collect::<Vec<_>>();
        let cursor = chars.len();
        Self { chars, cursor }
    }

    pub fn value(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn shown(&self) -> String {
        let mut chars = self.chars.clone();
        chars.insert(self.cursor, '▏');
        chars.iter().collect()
    }

    pub fn masked(&self) -> Self {
        Self {
            chars: vec!['*'; self.chars.len()],
            cursor: self.cursor,
        }
    }

    pub fn at_start(&self) -> bool {
        self.cursor == 0
    }

    pub fn cursor_column(&self) -> usize {
        let before: String = self.chars[..self.cursor].iter().collect();
        Span::raw(before).width()
    }

    pub fn paste(&mut self, text: &str) {
        let chars: Vec<_> = text.chars().filter(|c| !c.is_control()).collect();
        self.insert(chars);
    }

    fn insert(&mut self, chars: Vec<char>) {
        let count = chars.len();
        self.chars.splice(self.cursor..self.cursor, chars);
        self.cursor += count;
    }

    pub fn input(&mut self, input: Input) {
        match input {
            Input::Paste(text) => self.paste(&text),
            Input::Key(key) => self.key(key),
        }
    }

    pub fn key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.chars.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.chars.len(),
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.chars.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.chars.len() => {
                self.chars.remove(self.cursor);
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.chars.clear();
                self.cursor = 0;
            }
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.chars.insert(self.cursor, c);
                self.cursor += 1;
            }
            _ => {}
        }
    }
}

pub(super) struct CommandInput {
    buffer: TextBuffer,
    width: usize,
    offset: usize,
}

impl CommandInput {
    pub fn new(command: &str) -> Self {
        Self {
            buffer: TextBuffer::new(&single_line(command)),
            width: 1,
            offset: 0,
        }
    }

    pub fn value(&self) -> String {
        self.buffer.value()
    }

    pub fn input(&mut self, input: Input) {
        match input {
            Input::Key(key) => self.key(key),
            Input::Paste(text) => self.paste(&text),
        }
    }

    pub fn paste(&mut self, text: &str) {
        let text = text.trim_end_matches(line_break);
        self.buffer.insert(
            single_line(text)
                .chars()
                .filter(|ch| !ch.is_control() || *ch == '\t')
                .collect(),
        );
    }

    pub fn key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Down => self.move_vertically(key.code == KeyCode::Down),
            KeyCode::Char(ch) if ch.is_control() || line_break(ch) => {}
            _ => self.buffer.key(key),
        }
    }

    fn move_vertically(&mut self, down: bool) {
        let rows = self.rows(self.width);
        let current = self.cursor_row(&rows);
        let target = if down {
            current + 1
        } else {
            current.saturating_sub(1)
        };
        if target == current || target >= rows.len() {
            return;
        }
        let column = self.columns(rows[current].start..self.buffer.cursor);
        let next = &rows[target];
        let mut cursor = next.start;
        let mut used = 0;
        for ch in &self.buffer.chars[next.clone()] {
            used += command_cell_width(*ch);
            if used > column || (cursor + 1 == next.end && target + 1 < rows.len()) {
                break;
            }
            cursor += 1;
        }
        self.buffer.cursor = cursor;
    }

    fn rows(&self, width: usize) -> Vec<Range<usize>> {
        let mut rows = Vec::new();
        let mut start = 0;
        let mut used = 0;
        for (index, ch) in self.buffer.chars.iter().enumerate() {
            let size = command_cell_width(*ch);
            if used > 0 && used + size > width {
                rows.push(start..index);
                start = index;
                used = 0;
            }
            used += size;
        }
        let end = self.buffer.chars.len();
        rows.push(start..end);
        if used >= width {
            rows.push(end..end);
        }
        rows
    }

    fn cursor_row(&self, rows: &[Range<usize>]) -> usize {
        rows.partition_point(|row| row.start <= self.buffer.cursor) - 1
    }

    fn columns(&self, range: Range<usize>) -> usize {
        self.buffer.chars[range]
            .iter()
            .copied()
            .map(command_cell_width)
            .sum()
    }

    pub fn height(&self, area: Rect) -> u16 {
        let width = theme::config_panel(tui::TEAL).inner(area).width;
        self.rows(usize::from(width.max(1)))
            .len()
            .saturating_add(4)
            .min(u16::MAX as usize) as u16
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, area: Rect, label: &str) {
        let content = tui::config_panel_body(frame, area, &format!("Edit {label}"), tui::TEAL);
        if content.width == 0 || content.height == 0 {
            return;
        }
        self.width = usize::from(content.width);
        let rows = self.rows(self.width);
        let row = self.cursor_row(&rows);
        let column = self.columns(rows[row].start..self.buffer.cursor);
        let height = usize::from(content.height);
        self.offset = self
            .offset
            .min(row)
            .max(row.saturating_sub(height - 1))
            .min(rows.len().saturating_sub(height));
        let lines = rows
            .iter()
            .map(|range| {
                Line::from(
                    self.buffer.chars[range.clone()]
                        .iter()
                        .map(|&ch| if ch == '\t' { ' ' } else { ch })
                        .collect::<String>(),
                )
            })
            .collect();
        tui::render_text_viewport(frame, area, content, lines, self.offset);
        frame.set_cursor_position((
            content.x + column.min(self.width - 1) as u16,
            content.y + (row - self.offset) as u16,
        ));
    }
}

fn line_break(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}')
}

fn single_line(text: &str) -> String {
    text.replace("\r\n", " ")
        .chars()
        .map(|ch| if line_break(ch) { ' ' } else { ch })
        .collect()
}

fn command_cell_width(ch: char) -> usize {
    let mut bytes = [0; 4];
    Span::raw(if ch == '\t' {
        " "
    } else {
        ch.encode_utf8(&mut bytes)
    })
    .width()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn paste_keeps_unicode_and_inserts_at_the_cursor_without_newlines() {
        let mut buffer = TextBuffer::new("界ab");
        buffer.key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        buffer.paste("ä\r\n\t");
        assert_eq!(buffer.shown(), "界aä▏b");
        assert_eq!(buffer.cursor_column(), 4);
        buffer.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(buffer.value(), "界ab");
    }

    #[test]
    fn command_input_moves_between_visual_rows_and_follows_the_cursor() {
        let value = "123456界789abcdef ghijklmnopqrstuvwxyz";
        let mut editor = CommandInput::new(value);
        let mut terminal = Terminal::new(TestBackend::new(12, 6)).unwrap();
        terminal
            .draw(|frame| editor.render(frame, frame.area(), "Command"))
            .unwrap();
        let cursor = terminal.backend().cursor_position();
        assert_eq!(cursor.y, 4);
        assert!(editor.offset > 0);

        editor.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert!(editor.buffer.cursor < value.chars().count());
        terminal
            .draw(|frame| editor.render(frame, frame.area(), "Command"))
            .unwrap();
        assert_eq!(terminal.backend().cursor_position().y, cursor.y - 1);

        editor.key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        terminal
            .draw(|frame| editor.render(frame, frame.area(), "Command"))
            .unwrap();
        assert_eq!(editor.offset, 0);
        assert_eq!(terminal.backend().buffer()[(8, 3)].symbol(), "界");
        assert_eq!(editor.value(), value);
    }

    #[test]
    fn command_input_paste_keeps_one_line() {
        let mut editor = CommandInput::new("echo");
        editor.paste(" first\r\nsecond\u{2028}third\n");
        editor.key(KeyEvent::new(KeyCode::Char('\n'), KeyModifiers::NONE));
        assert_eq!(editor.value(), "echo first second third");
    }
}
