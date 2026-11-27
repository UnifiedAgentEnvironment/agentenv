use super::tui;

pub fn is_interactive() -> bool {
    tui::available()
}
