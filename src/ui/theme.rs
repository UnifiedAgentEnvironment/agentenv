use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, ListItem, Padding, Widget};

pub const CANVAS: Color = Color::Rgb(7, 25, 31);
pub const PANEL: Color = Color::Rgb(12, 37, 45);
pub const BORDER: Color = Color::Rgb(29, 77, 88);
pub const FOCUSED_BORDER: Color = Color::Rgb(45, 168, 179);
pub const LIME: Color = Color::Rgb(163, 230, 53);
pub const TEXT: Color = Color::Rgb(226, 241, 244);
pub const MUTED: Color = Color::Rgb(124, 158, 168);
pub const SELECTED: Color = Color::Rgb(20, 58, 69);
pub const ERROR: Color = Color::Rgb(238, 116, 121);
pub const INSPECTOR_ACCENT: Color = Color::Rgb(38, 147, 160);
pub const CONFIG_MUTED: Color = Color::Rgb(150, 180, 188);
pub const STATUS_YELLOW: Color = Color::Rgb(234, 179, 8);

pub fn panel(title: &str, focused: bool) -> Block<'static> {
    panel_with_background(title, focused, PANEL)
}

pub fn panel_with_background(title: &str, focused: bool, background: Color) -> Block<'static> {
    panel_with_accent(
        title,
        focused,
        background,
        if focused { LIME } else { INSPECTOR_ACCENT },
    )
}

pub fn panel_with_accent(
    title: &str,
    _focused: bool,
    background: Color,
    accent: Color,
) -> Block<'static> {
    Block::default()
        .title(title.to_owned())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(accent))
        .padding(Padding::new(2, 2, 1, 1))
        .style(Style::default().bg(background).fg(TEXT))
}

pub fn inspector(title: &str) -> Block<'static> {
    Block::default()
        .title(title.to_owned())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(INSPECTOR_ACCENT))
        .padding(Padding::new(2, 2, 1, 1))
        .style(Style::default().bg(PANEL).fg(TEXT))
}

pub struct ConfigPanel {
    block: Block<'static>,
    accent: Color,
}

impl ConfigPanel {
    pub fn inner(&self, area: Rect) -> Rect {
        self.block.inner(area)
    }
}

impl Widget for ConfigPanel {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        self.block.render(area, buffer);
        if area.width == 0 {
            return;
        }
        for y in area.y..area.bottom() {
            buffer[(area.x, y)].set_symbol(" ").set_bg(self.accent);
        }
    }
}

pub fn config_panel(accent: Color) -> ConfigPanel {
    let accent = if accent == FOCUSED_BORDER {
        LIME
    } else {
        accent
    };
    let block = Block::default()
        .borders(Borders::LEFT)
        .padding(Padding::new(1, 1, 1, 1))
        .style(Style::default().bg(PANEL).fg(TEXT));
    ConfigPanel { block, accent }
}

pub fn badge(label: impl Into<String>) -> Span<'static> {
    Span::styled(
        format!(" {} ", label.into()),
        Style::default()
            .fg(FOCUSED_BORDER)
            .bg(SELECTED)
            .add_modifier(Modifier::BOLD),
    )
}

pub fn key_badge(label: impl Into<String>) -> Span<'static> {
    Span::styled(
        format!(" {} ", label.into()),
        Style::default()
            .fg(TEXT)
            .bg(SELECTED)
            .add_modifier(Modifier::BOLD),
    )
}

pub fn state_badge(enabled: bool) -> Span<'static> {
    let (label, foreground) = if enabled {
        (" ✓ Enabled ", LIME)
    } else {
        (" · Disabled ", MUTED)
    };
    Span::styled(
        label,
        Style::default()
            .fg(foreground)
            .bg(SELECTED)
            .add_modifier(Modifier::BOLD),
    )
}

pub fn item(label: impl Into<String>, active: bool) -> ListItem<'static> {
    ListItem::new(Line::from(vec![
        Span::styled(
            if active { "▸ " } else { "  " },
            Style::default().fg(if active { LIME } else { PANEL }),
        ),
        Span::styled(
            label.into(),
            Style::default()
                .fg(if active { TEXT } else { MUTED })
                .add_modifier(if active {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
    ]))
    .style(if active {
        Style::default().bg(SELECTED)
    } else {
        Style::default()
    })
}

pub fn selected_style() -> Style {
    Style::default()
        .bg(SELECTED)
        .fg(TEXT)
        .add_modifier(Modifier::BOLD)
}
