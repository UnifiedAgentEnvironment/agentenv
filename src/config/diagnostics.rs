use crate::{err, AppError, ErrorContext};
use std::path::Path;

pub(crate) struct ConfigSource<'a> {
    path: &'a Path,
    text: &'a str,
}

impl<'a> ConfigSource<'a> {
    pub(crate) fn new(path: &'a Path, text: &'a str) -> Self {
        Self { path, text }
    }

    pub(crate) fn issue(
        &self,
        field: &str,
        found: impl Into<String>,
        expected: impl Into<String>,
        message: impl Into<String>,
        help: impl Into<String>,
    ) -> AppError {
        let found = found.into();
        err(11, message)
            .titled("Project configuration error")
            .with_context(ErrorContext {
                file: Some(self.path.to_path_buf()),
                line: self.line_for(field),
                field: Some(field.to_string()),
                expected: Some(expected.into()),
                found: Some(found),
                help: Some(help.into()),
            })
    }

    pub(crate) fn syntax(&self, error: serde_yaml::Error) -> AppError {
        let detail = error.to_string();
        let line = error.location().map(|location| location.line());
        let missing = detail
            .split("missing field `")
            .nth(1)
            .and_then(|part| part.split('`').next());
        let found = if missing.is_some() {
            "(missing)"
        } else {
            line.and_then(|line| self.text.lines().nth(line.saturating_sub(1)))
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .unwrap_or("unreadable YAML value")
        };
        let expected = if let Some(field) = missing {
            format!("required field {field}")
        } else if let Some((_, rest)) = detail.split_once("expected ") {
            rest.split(" at line").next().unwrap_or(rest).to_string()
        } else {
            "valid project.yaml syntax and supported fields".into()
        };
        let field = detail.split_once(':').and_then(|(candidate, _)| {
            (!candidate.is_empty()
                && candidate
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '[' | ']')))
            .then(|| candidate.to_string())
        });
        err(11, detail)
            .titled("Project configuration error")
            .with_context(ErrorContext {
                file: Some(self.path.to_path_buf()),
                line,
                field,
                expected: Some(expected),
                found: Some(found.into()),
                help: Some("Correct the marked YAML line and rerun the command.".into()),
            })
    }

    fn line_for(&self, field: &str) -> Option<usize> {
        let lines: Vec<_> = self.text.lines().collect();
        let mut start = 0;
        let mut end = lines.len();
        let mut parent_line = None;
        let segments: Vec<_> = field.split('.').collect();
        for (position, segment) in segments.iter().enumerate() {
            let (key, index) = match segment.split_once('[') {
                Some((key, suffix)) => (key, suffix.trim_end_matches(']').parse::<usize>().ok()),
                None => (*segment, None),
            };
            let candidate = (start..end).find(|&line| yaml_value(lines[line], key).is_some());
            let Some(line) = candidate else {
                return parent_line;
            };
            parent_line = Some(line + 1);
            let indent = indentation(lines[line]);
            let section_end = (line + 1..end)
                .find(|&next| {
                    let value = lines[next].trim();
                    !value.is_empty()
                        && !value.starts_with('#')
                        && indentation(lines[next]) <= indent
                })
                .unwrap_or(end);
            start = line + 1;
            end = section_end;
            if let Some(index) = index {
                let Some(item_indent) = (start..end)
                    .filter(|&item| lines[item].trim_start().starts_with("- "))
                    .map(|item| indentation(lines[item]))
                    .min()
                else {
                    return parent_line;
                };
                let items: Vec<_> = (start..end)
                    .filter(|&item| {
                        indentation(lines[item]) == item_indent
                            && lines[item].trim_start().starts_with("- ")
                    })
                    .collect();
                let Some(&item) = items.get(index) else {
                    return parent_line;
                };
                start = item;
                end = items.get(index + 1).copied().unwrap_or(end);
                parent_line = Some(item + 1);
            }
            if position == segments.len() - 1 {
                return parent_line;
            }
        }
        parent_line
    }
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn yaml_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let trimmed = line.trim_start();
    let trimmed = trimmed.strip_prefix("- ").unwrap_or(trimmed);
    trimmed.strip_prefix(key)?.strip_prefix(':')
}
