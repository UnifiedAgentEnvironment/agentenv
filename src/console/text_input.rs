use super::tui::Input;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::Span;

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

    pub fn at_start(&self) -> bool {
        self.cursor == 0
    }

    pub fn cursor_column(&self) -> usize {
        let before: String = self.chars[..self.cursor].iter().collect();
        Span::raw(before).width()
    }

    pub fn paste(&mut self, text: &str) {
        let chars: Vec<_> = text.chars().filter(|c| !c.is_control()).collect();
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
