//! Content-based column sizing for terminal tables and aligned text rows.

use ratatui::layout::Constraint;
use ratatui::style::Style;
use ratatui::text::Span;

pub(super) const COLUMN_PADDING: usize = 1;

fn display_width(text: &str) -> usize {
    text.split('\n')
        .map(|line| Span::raw(line).width())
        .max()
        .unwrap_or(0)
}

/// Size fixed columns to their widest header or cell plus one blank cell.
/// The last column fills the remaining width.
pub(super) fn column_widths<'a, R>(
    headers: &[&str],
    rows: impl IntoIterator<Item = R>,
) -> Vec<Constraint>
where
    R: IntoIterator<Item = &'a str>,
{
    let Some((_, fixed_headers)) = headers.split_last() else {
        return Vec::new();
    };
    let mut widths: Vec<_> = fixed_headers
        .iter()
        .map(|header| display_width(header))
        .collect();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(display_width(cell));
        }
    }
    widths
        .iter()
        .map(|&width| {
            Constraint::Length(width.saturating_add(COLUMN_PADDING).min(u16::MAX as usize) as u16)
        })
        .chain(std::iter::once(Constraint::Fill(1)))
        .collect()
}

/// Format two-column rows for text widgets using the same sizing rules.
pub(super) fn aligned_rows<K: AsRef<str>, V: AsRef<str>>(rows: &[(K, V)]) -> Vec<String> {
    let key_width = key_column_width(rows);
    rows.iter()
        .map(|(key, value)| format!("{} {}", pad_label(key.as_ref(), key_width), value.as_ref()))
        .collect()
}

/// Return the width of the first column in a two-column table.
pub(super) fn key_column_width<K: AsRef<str>, V: AsRef<str>>(rows: &[(K, V)]) -> usize {
    let widths = column_widths(
        &["", ""],
        rows.iter()
            .map(|(key, value)| [key.as_ref(), value.as_ref()]),
    );
    let Constraint::Length(key_width) = widths[0] else {
        unreachable!("two-column tables have a fixed first column");
    };
    key_width as usize
}

pub(super) fn pad_label(label: &str, width: usize) -> String {
    let mut result = String::new();
    let mut used = 0;
    let span = Span::raw(label);
    for grapheme in span.styled_graphemes(Style::default()) {
        let next = Span::raw(grapheme.symbol).width();
        if used + next > width {
            break;
        }
        result.push_str(grapheme.symbol);
        used += next;
    }
    result.push_str(&" ".repeat(width - used));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_headers_and_all_rows_in_terminal_cells() {
        let rows = [
            ["界界", "e\u{301}", "ignored"],
            ["a", "long\nline", "also ignored"],
        ];
        assert_eq!(
            column_widths(&["Key", "Value", "Last"], rows),
            vec![
                Constraint::Length(5),
                Constraint::Length(6),
                Constraint::Fill(1)
            ]
        );
    }

    #[test]
    fn handles_empty_and_single_column_tables() {
        assert!(column_widths(&[], std::iter::empty::<[&str; 0]>()).is_empty());
        assert_eq!(column_widths(&["Only"], [["a"]]), vec![Constraint::Fill(1)]);
        assert_eq!(
            column_widths(&["Header", "Value"], std::iter::empty::<[&str; 2]>()),
            vec![Constraint::Length(7), Constraint::Fill(1)]
        );
    }

    #[test]
    fn text_rows_align_by_display_width() {
        assert_eq!(
            aligned_rows(&[("界", "one"), ("abc", "two")]),
            ["界   one", "abc  two"]
        );
        assert_eq!(pad_label("界e\u{301}x", 3), "界e\u{301}");
        assert_eq!(pad_label("界", 1), " ");
    }
}
