use super::table_layout::{key_column_width, pad_label};
use super::text_input::TextBuffer;
use super::tui;
use crate::ui::theme;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

pub(super) fn render_fields(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    fields: &[(String, String)],
    selected: usize,
    focused: bool,
    edit: Option<&TextBuffer>,
) {
    let accent = if focused || edit.is_some() {
        tui::TEAL
    } else {
        tui::LINE
    };
    let content = tui::config_panel_body(frame, area, title, accent);
    if content.height == 0 || content.width == 0 {
        return;
    }

    let label_width = key_column_width(fields).min(usize::from(content.width.saturating_sub(3)));
    let prefix_width = (label_width + 3).min(usize::from(content.width)) as u16;
    let scroll = if focused || edit.is_some() {
        selected
            .saturating_add(1)
            .saturating_sub(usize::from(content.height))
    } else {
        0
    };
    for (index, (key, value)) in fields
        .iter()
        .enumerate()
        .skip(scroll)
        .take(usize::from(content.height))
    {
        let y = content.y + (index - scroll) as u16;
        if key.is_empty() {
            continue;
        }
        let active = (focused || edit.is_some()) && index == selected;
        let prefix = format!("{} ", pad_label(key, label_width));
        let label = Line::from(vec![
            Span::styled(
                if active { "▸ " } else { "  " },
                Style::default().fg(tui::LIME),
            ),
            Span::styled(
                prefix,
                Style::default().fg(if active { tui::TEXT } else { tui::DIM }),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(label),
            Rect::new(content.x, y, prefix_width, 1),
        );
        let value_area = Rect::new(
            content.x + prefix_width,
            y,
            content.width.saturating_sub(prefix_width),
            1,
        );
        if value_area.width == 0 {
            continue;
        }
        if let Some(input) = edit.filter(|_| active) {
            render_input(frame, value_area, input);
        } else {
            frame.render_widget(
                Paragraph::new(crate::git_url::redact(value)).style(
                    Style::default().fg(tui::TEXT).add_modifier(if active {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
                ),
                value_area,
            );
        }
    }
    if fields.len() > usize::from(content.height) {
        tui::config_scrollbar(
            frame,
            area,
            content,
            fields.len(),
            scroll,
            usize::from(content.height),
        );
    }
}

pub(super) fn render_input(frame: &mut Frame<'_>, area: Rect, input: &TextBuffer) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let value = input.value();
    if value.contains("://") || value.contains("git@") {
        frame.render_widget(
            Paragraph::new("[URL hidden while editing]")
                .style(Style::default().fg(tui::TEXT).bg(tui::PANEL)),
            area,
        );
        return;
    }
    let scroll = input
        .cursor_column()
        .saturating_sub(usize::from(area.width.saturating_sub(1)));
    frame.render_widget(
        Paragraph::new(input.shown())
            .style(Style::default().fg(tui::TEXT).bg(tui::PANEL))
            .scroll((0, scroll.min(u16::MAX as usize) as u16)),
        area,
    );
}

// Keep whitespace intact when a command wraps, including while editing it.
fn wrap_detail(value: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for ch in value.chars() {
        if ch == '\n' {
            lines.push(std::mem::take(&mut line));
            used = 0;
            continue;
        }
        let ch_width = Span::raw(ch.to_string()).width();
        if used > 0 && used + ch_width > width {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        line.push(ch);
        used += ch_width;
    }
    lines.push(line);
    lines
}

pub(super) struct DetailFields {
    lines: Vec<Line<'static>>,
    starts: Vec<usize>,
    field_end: usize,
}

impl DetailFields {
    pub fn new(
        fields: &[(String, String)],
        width: usize,
        editable: bool,
        error: Option<&str>,
    ) -> Self {
        let marker_width = if editable { 2 } else { 0 };
        let label_width = key_column_width(fields).min(width.saturating_sub(5) / 2);
        let value_width = width.saturating_sub(label_width + marker_width + 1).max(1);
        let mut lines = Vec::new();
        let mut starts = Vec::with_capacity(fields.len());
        for (label, value) in fields {
            starts.push(lines.len());
            if label.is_empty() {
                lines.push(Line::default());
                continue;
            }
            let value = crate::git_url::redact(value);
            let value = if value.is_empty() { "—" } else { &value };
            let parts = if editable {
                wrap_detail(value, value_width)
            } else {
                tui::wrap_diagnostic(value, value_width)
            };
            for (index, part) in parts.into_iter().enumerate() {
                let mut spans = Vec::new();
                if editable {
                    spans.push(Span::styled("  ", Style::default().fg(tui::LIME)));
                }
                let label = if index == 0 { label.as_str() } else { "" };
                spans.push(Span::styled(
                    format!("{} ", pad_label(label, label_width)),
                    Style::default().fg(if editable { tui::DIM } else { tui::TEXT }),
                ));
                spans.push(Span::styled(part, Style::default().fg(tui::TEXT)));
                lines.push(Line::from(spans));
            }
        }
        let field_end = lines.len();
        if let Some(error) = error {
            lines.push(Line::styled(
                error.to_owned(),
                Style::default().fg(tui::RED),
            ));
        }
        Self {
            lines,
            starts,
            field_end,
        }
    }

    pub fn height(&self) -> u16 {
        self.lines.len().saturating_add(4).min(u16::MAX as usize) as u16
    }

    pub fn render(
        mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        title: &str,
        selected: Option<usize>,
    ) {
        let accent = if selected.is_some() {
            tui::TEAL
        } else {
            theme::INSPECTOR_ACCENT
        };
        let content = tui::config_panel_body(frame, area, title, accent);
        let mut offset = 0;
        if let Some(field) = selected.filter(|i| *i < self.starts.len()) {
            let start = self.starts[field];
            let end = self
                .starts
                .get(field + 1)
                .copied()
                .unwrap_or(self.field_end);
            let cursor = (start..end)
                .find(|i| {
                    self.lines[*i]
                        .spans
                        .iter()
                        .any(|span| span.content.contains('▏'))
                })
                .unwrap_or(start);
            offset = cursor.saturating_sub(usize::from(content.height).saturating_sub(1));
            if let Some(line) = self.lines.get_mut(start) {
                if let Some(marker) = line.spans.first_mut() {
                    marker.content = "▸ ".into();
                }
                if let Some(label) = line.spans.get_mut(1) {
                    label.style = theme::selected_style();
                }
            }
        }
        tui::render_text_viewport(frame, area, content, self.lines, offset);
    }
}

pub(super) fn agent_controls<K: AsRef<str>, V: AsRef<str>>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    fields: &[(K, V)],
    selected: usize,
    focused: bool,
) -> Rect {
    use ratatui::layout::{Constraint, Layout};

    let [controls, _, preview] = Layout::vertical([
        Constraint::Length(10),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(area);
    let mut rows = super::table_layout::aligned_rows(fields);
    rows.insert(1, String::new());
    tui::config_list(
        frame,
        controls,
        title,
        &rows,
        selected + usize::from(selected > 0),
        focused,
        if focused {
            tui::TEAL
        } else {
            theme::INSPECTOR_ACCENT
        },
    );
    preview
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn inline_editor_keeps_the_value_cursor_visible_beside_its_label() {
        let mut terminal = Terminal::new(TestBackend::new(22, 8)).unwrap();
        let text = TextBuffer::new("long界-long界-long界-end");
        terminal
            .draw(|frame| {
                render_fields(
                    frame,
                    frame.area(),
                    "Information",
                    &[
                        ("Name".into(), "original".into()),
                        ("Version".into(), "2.0".into()),
                    ],
                    0,
                    true,
                    Some(&text),
                );
            })
            .unwrap();
        let cells = terminal.backend().buffer();
        assert_eq!(cells[(4, 3)].symbol(), "N");
        assert!(cells.content().iter().any(|cell| cell.symbol() == "▏"));
        assert!(cells.content().iter().any(|cell| cell.symbol() == "2"));
    }
}
