//! Shared rendering for configuration tables.
use super::selection::checkbox;
use super::table_layout::{aligned_rows, column_widths, COLUMN_PADDING};
use super::tui::{config_panel_body, config_scrollbar, wrap_diagnostic, LIME, PANEL, TEAL, TEXT};
use crate::ui::theme;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};
use ratatui::Frame;

pub type ActivationTableRow = (bool, bool, String, String);

fn table<'a>(
    rows: Vec<Row<'a>>,
    widths: Vec<Constraint>,
    header: Row<'a>,
    spacing: u16,
) -> Table<'a> {
    Table::new(rows, widths)
        .header(
            header
                .style(theme::selected_style().bg(PANEL))
                .bottom_margin(1),
        )
        .column_spacing(spacing)
        .style(Style::default().fg(theme::CONFIG_MUTED).bg(PANEL))
}

fn render_table(
    frame: &mut Frame<'_>,
    area: Rect,
    content: Rect,
    table: Table<'_>,
    count: usize,
    state: &mut TableState,
) {
    frame.render_stateful_widget(table, content, state);
    let viewport = usize::from(content.height.saturating_sub(2));
    if count > viewport {
        config_scrollbar(frame, area, content, count, state.offset(), viewport);
    }
}

fn table_offset(selected: Option<usize>, count: usize, height: u16) -> usize {
    let visible = usize::from(height.saturating_sub(2)).max(1);
    selected.map_or(0, |row| {
        row.saturating_add(1)
            .saturating_sub(visible)
            .min(count.saturating_sub(visible))
    })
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
    let content = config_panel_body(frame, area, title, accent);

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
    let header = Row::new(headers);
    let table = table(rows, widths, header, 2)
        .highlight_symbol(if focused { "▸ " } else { "  " })
        .row_highlight_style(Style::default().fg(TEXT).add_modifier(Modifier::BOLD));
    let mut state =
        TableState::default().with_selected((selected != usize::MAX).then_some(selected));
    render_table(frame, area, content, table, row_count, &mut state);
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
    render_activation_table(
        frame, area, title, headers, rows, selected, focused, accent, 2, None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn config_activation_table_notice(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; 3],
    rows: &[ActivationTableRow],
    selected: usize,
    focused: bool,
    accent: Color,
    notice: Option<&str>,
) {
    render_activation_table(
        frame, area, title, headers, rows, selected, focused, accent, 2, notice,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_activation_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; 3],
    rows: &[ActivationTableRow],
    selected: usize,
    focused: bool,
    accent: Color,
    spacing: u16,
    notice: Option<&str>,
) {
    let mut content = config_panel_body(frame, area, title, accent);
    if let Some(notice) = notice {
        let lines = wrap_diagnostic(notice, usize::from(content.width.saturating_sub(2)));
        let [message, remaining] = Layout::vertical([
            Constraint::Length(
                lines
                    .len()
                    .saturating_add(1)
                    .min(usize::from(content.height)) as u16,
            ),
            Constraint::Min(0),
        ])
        .areas(content);
        frame.render_widget(
            Paragraph::new(lines.join("\n")).style(Style::default().fg(theme::ERROR).bg(PANEL)),
            message,
        );
        content = remaining;
    }

    let widths = column_widths(
        &headers,
        rows.iter()
            .map(|(active, _, second, third)| [checkbox(*active), second.as_str(), third.as_str()]),
    );
    let count = rows.len();
    let rows = rows
        .iter()
        .enumerate()
        .map(|(index, (active, locked, second, third))| {
            let status = checkbox(*active);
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
    let header = Row::new(headers);
    let table = table(rows, widths, header, spacing)
        .highlight_symbol(if focused { "▸ " } else { "  " })
        .row_highlight_style(Style::default().add_modifier(Modifier::BOLD));
    let mut state =
        TableState::default().with_selected((selected != usize::MAX).then_some(selected));
    render_table(frame, area, content, table, count, &mut state);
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
    let content = config_panel_body(frame, area, title, accent);
    if N == 0 {
        return;
    }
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
            let reserve: usize = minimums[i + 1..N - 1]
                .iter()
                .map(|width| width + COLUMN_PADDING)
                .sum();
            let desired = match widths[i] {
                Constraint::Length(width) => usize::from(width),
                _ => 0,
            };
            let width = desired.min(remaining.saturating_sub(reserve));
            widths[i] = Constraint::Length(width.min(u16::MAX as usize) as u16);
            remaining = remaining.saturating_sub(width);
        }
    }
    let header = Row::new(headers);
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
    let table = table(rows, widths, header, 2)
        .row_highlight_style(Style::default().fg(TEXT).add_modifier(Modifier::BOLD));
    let offset = table_offset(
        (selected != usize::MAX).then_some(selected),
        cells_len,
        content.height,
    );
    let mut state = TableState::default().with_offset(offset);
    render_table(frame, area, content, table, cells_len, &mut state);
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
    render_activation_table(
        frame,
        area,
        title,
        ["STATUS", "MARKETPLACE", "NAME"],
        rows,
        selected,
        focused,
        accent,
        1,
        None,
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
    let content = config_panel_body(frame, area, "PLUGIN HOOKS", accent);
    let widths = column_widths(
        &["EVENT", "HOOK"],
        rows.iter()
            .map(|(event, hook)| [event.as_str(), hook.as_str()]),
    );
    let header = Row::new(["EVENT", "HOOK"]);
    let table = table(
        rows.iter()
            .map(|(event, hook)| Row::new([event.as_str(), hook.as_str()]))
            .collect(),
        widths,
        header,
        2,
    )
    .highlight_symbol(if focused { "▸ " } else { "  " })
    .row_highlight_style(theme::selected_style());
    let mut state =
        TableState::default().with_selected((selected != usize::MAX).then_some(selected));
    render_table(frame, area, content, table, rows.len(), &mut state);
}

pub fn config_key_value_table(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    rows: &[(String, String)],
    accent: Color,
) {
    let content = config_panel_body(frame, area, title, accent);
    let widths = column_widths(
        &["SETTING", "VALUE"],
        rows.iter()
            .map(|(key, value)| [key.as_str(), value.as_str()]),
    );
    let header = Row::new(["SETTING", "VALUE"]);
    let rows = rows
        .iter()
        .map(|(key, value)| Row::new([key.as_str(), value.as_str()]))
        .collect::<Vec<_>>();
    let table = table(rows, widths, header, 2);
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
    let content = config_panel_body(frame, area, title, accent);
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
    let header = Row::new(headers);
    let table = table(table_rows, widths, header, 2);
    let offset = table_offset(
        row_index.filter(|index| *index <= rows.len()),
        rows.len(),
        table_area.height,
    );
    let mut state = TableState::default().with_offset(offset);
    render_table(frame, area, table_area, table, rows.len(), &mut state);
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
