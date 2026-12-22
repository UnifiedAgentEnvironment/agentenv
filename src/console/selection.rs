use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::borrow::Cow;

/// Keep Escape at the left edge of a shortcut legend when it is present.
pub(super) fn prioritize_escape(keys: &str) -> Cow<'_, str> {
    let mut hints = keys
        .split('·')
        .map(str::trim)
        .filter(|hint| !hint.is_empty())
        .collect::<Vec<_>>();
    let Some(index) = hints
        .iter()
        .position(|hint| *hint == "Esc" || hint.starts_with("Esc "))
    else {
        return Cow::Borrowed(keys);
    };
    if index == 0 {
        return Cow::Borrowed(keys);
    }
    let escape = hints.remove(index);
    hints.insert(0, escape);
    Cow::Owned(hints.join("  ·  "))
}

pub(super) fn collection_shortcut(mut key: KeyEvent) -> KeyEvent {
    if key.modifiers == KeyModifiers::CONTROL {
        key.code = match key.code {
            KeyCode::Char('a' | 'A') => KeyCode::F(7),
            KeyCode::Char('d' | 'D') => KeyCode::F(8),
            _ => return key,
        };
        key.modifiers = KeyModifiers::NONE;
    }
    key
}

pub(super) fn checkbox(checked: bool) -> &'static str {
    if checked {
        "[✓]"
    } else {
        "[ ]"
    }
}

pub(super) fn move_selection(selected: &mut usize, down: bool, count: usize) -> bool {
    let next = if down {
        selected.saturating_add(1).min(count.saturating_sub(1))
    } else {
        selected.saturating_sub(1)
    };
    let changed = next != *selected;
    *selected = next;
    changed
}

pub(super) enum ChoiceAction {
    Stay,
    Accept,
    Cancel,
    Toggle,
}

pub(super) fn choice(key: KeyCode, selected: &mut usize, count: usize) -> ChoiceAction {
    match key {
        KeyCode::Esc | KeyCode::Left => ChoiceAction::Cancel,
        KeyCode::Enter | KeyCode::Right if count > 0 => ChoiceAction::Accept,
        KeyCode::Char(' ') if count > 0 => ChoiceAction::Toggle,
        KeyCode::Up | KeyCode::Down => {
            move_selection(selected, key == KeyCode::Down, count);
            ChoiceAction::Stay
        }
        _ => ChoiceAction::Stay,
    }
}

pub(super) fn edit_checkbox(key: KeyCode, checked: &mut bool) -> ChoiceAction {
    match key {
        KeyCode::Esc | KeyCode::Left => ChoiceAction::Cancel,
        KeyCode::Enter | KeyCode::Right => ChoiceAction::Accept,
        KeyCode::Char(' ') => {
            *checked = !*checked;
            ChoiceAction::Toggle
        }
        _ => ChoiceAction::Stay,
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct AvailableActions {
    pub toggle: bool,
    pub add: bool,
    pub delete: bool,
    pub reorder: bool,
}

impl AvailableActions {
    pub fn edit_hints(&self, keys: &mut Vec<&'static str>) {
        if self.toggle {
            let position = keys
                .iter()
                .position(|key| key.starts_with("Enter "))
                .map_or(keys.len(), |index| index + 1);
            keys.insert(position, "Space Toggle");
        }
    }

    pub fn collection_hints(&self, keys: &mut Vec<&'static str>) {
        if self.reorder {
            keys.push("F5/F6 Reorder");
        }
        if self.add {
            keys.push("F7 Add");
        }
        if self.delete {
            keys.push("F8 Delete");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_is_first_only_when_present() {
        assert_eq!(
            prioritize_escape("Tab Pages · Enter Select · Space Toggle · Esc Back"),
            "Esc Back  ·  Tab Pages  ·  Enter Select  ·  Space Toggle"
        );
        assert_eq!(
            prioritize_escape("Enter Select · Esc / ← Back"),
            "Esc / ← Back  ·  Enter Select"
        );
        for keys in ["Esc Preview · Ctrl+U Clear", "Enter Select · Space Toggle"] {
            assert_eq!(prioritize_escape(keys), keys);
        }
    }

    #[test]
    fn collection_shortcuts_require_control() {
        for (letter, function) in [('a', KeyCode::F(7)), ('d', KeyCode::F(8))] {
            assert_eq!(
                collection_shortcut(KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL))
                    .code,
                function
            );
            assert_eq!(
                collection_shortcut(KeyEvent::new(KeyCode::Char(letter), KeyModifiers::NONE)).code,
                KeyCode::Char(letter)
            );
        }
    }
}
