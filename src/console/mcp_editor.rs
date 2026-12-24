use super::text_input::TextBuffer;
use super::{selection, tui};
use crate::mcp::{format_args_line, parse_args_line, Server};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    widgets::{Clear, Paragraph},
    Frame,
};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    OAuth,
    Claude,
    Codex,
    Tools,
    Permissions,
    Env,
    Headers,
    Approvals,
    Pair(Pairs),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pairs {
    Env,
    Headers,
    Approvals,
}

impl Pairs {
    fn path(self) -> &'static [&'static str] {
        match self {
            Self::Env => &["env"],
            Self::Headers => &["headers"],
            Self::Approvals => &["codex", "tools", "approvalByTool"],
        }
    }
}

struct PageState {
    page: Page,
    row: usize,
}

enum Edit {
    Text {
        buffer: TextBuffer,
        target: &'static str,
        number: bool,
        list: bool,
        secret: bool,
    },
    Choice {
        target: &'static str,
        options: &'static [&'static str],
        selected: usize,
    },
}

struct PairDraft {
    kind: Pairs,
    original: Option<String>,
    key: String,
    value: String,
}

pub(super) struct McpEditor {
    pub index: Option<usize>,
    draft: Value,
    pages: Vec<PageState>,
    pair: Option<PairDraft>,
    edit: Option<Edit>,
    error: Option<String>,
}

fn at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(value, |value, key| value.get(*key))
}

fn put(value: &mut Value, path: &[&str], replacement: Option<Value>) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut current = value;
    for key in parents {
        if !current.is_object() {
            *current = json!({});
        }
        current = &mut current[*key];
    }
    if !current.is_object() {
        *current = json!({});
    }
    if let Some(replacement) = replacement {
        current[*last] = replacement;
    } else if let Some(object) = current.as_object_mut() {
        object.remove(*last);
    }
}

impl McpEditor {
    pub fn new(index: Option<usize>, server: Option<Server>, _project: bool) -> Self {
        let draft = serde_json::to_value(server.unwrap_or_default()).unwrap_or_else(|_| json!({}));
        Self {
            index,
            draft,
            pages: vec![PageState {
                page: Page::Main,
                row: 0,
            }],
            pair: None,
            edit: None,
            error: None,
        }
    }

    fn page(&self) -> Page {
        self.pages.last().map_or(Page::Main, |page| page.page)
    }
    fn row(&self) -> usize {
        self.pages.last().map_or(0, |page| page.row)
    }
    fn set_row(&mut self, row: usize) {
        if let Some(page) = self.pages.last_mut() {
            page.row = row;
        }
    }

    fn path(&self) -> &'static [&'static str] {
        match self.page() {
            Page::OAuth => &["oauth"],
            Page::Claude => &["claude"],
            Page::Codex => &["codex"],
            Page::Tools => &["codex", "tools"],
            Page::Permissions => &["permissions"],
            Page::Env => Pairs::Env.path(),
            Page::Headers => Pairs::Headers.path(),
            Page::Approvals => Pairs::Approvals.path(),
            _ => &[],
        }
    }

    fn fields(&self) -> Vec<&'static str> {
        match self.page() {
            Page::Main => {
                let mut fields = vec!["type", "id"];
                if self.draft["type"] == "http" {
                    fields.extend(["url", "headers", "headersHelper", "oauth"]);
                } else {
                    fields.extend(["command", "args", "cwd", "env"]);
                }
                fields.extend(["toolTimeoutMs", "permissions", "claude", "codex"]);
                fields
            }
            Page::OAuth => vec!["clientId", "clientSecret", "callbackPort", "scopes"],
            Page::Claude => vec!["alwaysLoad"],
            Page::Codex => {
                let mut fields = vec![];
                if self.draft["type"] == "http" {
                    fields.push("auth");
                }
                fields.extend(["required", "startupTimeoutMs", "startupReadiness", "tools"]);
                fields
            }
            Page::Tools => vec!["approvalByTool"],
            Page::Permissions => vec!["allow", "deny", "defaultApproval"],
            Page::Env | Page::Headers | Page::Approvals => {
                // Pair lists are rendered separately.
                vec![]
            }
            Page::Pair(_) => vec!["key", "value"],
        }
    }

    fn pairs(&self) -> Option<Pairs> {
        match self.page() {
            Page::Env => Some(Pairs::Env),
            Page::Headers => Some(Pairs::Headers),
            Page::Approvals => Some(Pairs::Approvals),
            _ => None,
        }
    }

    fn pair_keys(&self, kind: Pairs) -> Vec<String> {
        at(&self.draft, kind.path())
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn field_value(&self, field: &str) -> Option<&Value> {
        at(&self.draft, self.path()).and_then(|v| v.get(field))
    }

    fn push(&mut self, page: Page) {
        self.pages.push(PageState { page, row: 0 });
        self.error = None;
    }

    fn update(&mut self, field: &str, value: Option<Value>) {
        if matches!(self.page(), Page::Pair(_)) {
            if let Some(pair) = &mut self.pair {
                let text = value
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                if field == "key" {
                    pair.key = text;
                } else {
                    pair.value = text;
                }
            }
        } else {
            let mut path = self.path().to_vec();
            path.push(field);
            put(&mut self.draft, &path, value);
        }
    }

    fn choice_options(&self, field: &str) -> Option<&'static [&'static str]> {
        match field {
            "type" => Some(&["stdio", "http"]),
            "alwaysLoad" | "required" => Some(&["default", "true", "false"]),
            "auth" => Some(&["default", "oauth", "chatgpt"]),
            "startupReadiness" => Some(&["default", "connection", "catalog"]),
            "defaultApproval" => Some(&["default", "auto", "prompt", "writes", "approve"]),
            "value"
                if self
                    .pair
                    .as_ref()
                    .is_some_and(|p| p.kind == Pairs::Approvals) =>
            {
                Some(&["auto", "prompt", "writes", "approve"])
            }
            _ => None,
        }
    }

    fn displayed(&self, field: &str) -> String {
        if let Page::Pair(_) = self.page() {
            return self.pair.as_ref().map_or_else(String::new, |p| {
                if field == "key" {
                    p.key.clone()
                } else if sensitive(&p.key) {
                    if p.value.is_empty() {
                        String::new()
                    } else {
                        "[redacted]".into()
                    }
                } else {
                    p.value.clone()
                }
            });
        }
        let Some(value) = self.field_value(field) else {
            return String::new();
        };
        match value {
            Value::String(_) if field == "clientSecret" => "[redacted]".into(),
            Value::String(s) => s.clone(),
            Value::Array(values) => format_args_line(
                &values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ),
            Value::Object(map) if matches!(field, "env" | "headers" | "approvalByTool") => {
                format!("{} entries", map.len())
            }
            Value::Object(_) => "Configured".into(),
            _ => value.to_string(),
        }
    }

    fn open_field(&mut self, field: &'static str) {
        let subpage = match field {
            "oauth" => Some(Page::OAuth),
            "claude" => Some(Page::Claude),
            "codex" => Some(Page::Codex),
            "tools" => Some(Page::Tools),
            "permissions" => Some(Page::Permissions),
            "env" => Some(Page::Env),
            "headers" => Some(Page::Headers),
            "approvalByTool" => Some(Page::Approvals),
            _ => None,
        };
        if let Some(page) = subpage {
            self.push(page);
            return;
        }
        let raw = if let Page::Pair(_) = self.page() {
            self.pair.as_ref().map_or_else(String::new, |p| {
                if field == "key" {
                    p.key.clone()
                } else {
                    p.value.clone()
                }
            })
        } else if matches!(
            field,
            "args" | "scopes" | "enabled" | "disabled" | "allow" | "deny"
        ) {
            self.field_value(field)
                .and_then(Value::as_array)
                .map_or_else(String::new, |values| {
                    format_args_line(
                        &values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>(),
                    )
                })
        } else {
            self.field_value(field).map_or_else(String::new, |v| {
                v.as_str().map_or_else(
                    || {
                        if v.is_null() {
                            String::new()
                        } else {
                            v.to_string()
                        }
                    },
                    str::to_owned,
                )
            })
        };
        if let Some(options) = self.choice_options(field) {
            let selected = options.iter().position(|v| *v == raw).unwrap_or(0);
            self.edit = Some(Edit::Choice {
                target: field,
                options,
                selected,
            });
        } else {
            self.edit = Some(Edit::Text {
                buffer: TextBuffer::new(&raw),
                target: field,
                number: matches!(field, "callbackPort" | "toolTimeoutMs" | "startupTimeoutMs"),
                list: matches!(
                    field,
                    "args" | "scopes" | "enabled" | "disabled" | "allow" | "deny"
                ),
                secret: field == "clientSecret"
                    || (field == "value" && self.pair.as_ref().is_some_and(|p| sensitive(&p.key))),
            });
        }
    }

    fn apply_choice(&mut self, target: &'static str, choice: &str) {
        if target == "type" && self.draft["type"] != choice {
            for field in [
                "command",
                "args",
                "cwd",
                "env",
                "url",
                "headers",
                "headersHelper",
                "oauth",
            ] {
                put(&mut self.draft, &[field], None);
            }
            put(&mut self.draft, &["codex", "auth"], None);
        }
        let value = match choice {
            "default" => None,
            "true" if matches!(target, "alwaysLoad" | "required") => Some(json!(true)),
            "false" if matches!(target, "alwaysLoad" | "required") => Some(json!(false)),
            _ => Some(json!(choice)),
        };
        self.update(target, value);
    }

    fn accept_text(&mut self) -> bool {
        let Some(Edit::Text {
            buffer,
            target,
            number,
            list,
            ..
        }) = &self.edit
        else {
            return true;
        };
        let text = buffer.value();
        let value = if *number {
            if text.trim().is_empty() {
                None
            } else {
                match text.trim().parse::<u64>() {
                    Ok(n) if n > 0 && (*target != "callbackPort" || n <= u16::MAX as u64) => {
                        Some(json!(n))
                    }
                    _ => {
                        self.error = Some("Enter a positive number in range".into());
                        return false;
                    }
                }
            }
        } else if *list {
            match parse_args_line(&text) {
                Ok(items) => Some(json!(items)),
                Err(error) => {
                    self.error = Some(error);
                    return false;
                }
            }
        } else if text.is_empty() && !matches!(*target, "key" | "value") {
            None
        } else {
            Some(json!(text))
        };
        let target = *target;
        self.edit = None;
        self.update(target, value);
        self.error = None;
        true
    }

    fn open_pair(&mut self, kind: Pairs, existing: Option<String>) {
        let value = existing
            .as_deref()
            .and_then(|key| at(&self.draft, kind.path()).and_then(|v| v.get(key)))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        self.pair = Some(PairDraft {
            kind,
            key: existing.clone().unwrap_or_default(),
            original: existing,
            value,
        });
        self.push(Page::Pair(kind));
    }

    fn commit_pair(&mut self) -> bool {
        let Some(pair) = &self.pair else { return true };
        let key = pair.key.trim();
        if key.is_empty()
            || (pair.kind == Pairs::Env
                && !key.chars().enumerate().all(|(i, c)| {
                    c == '_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit())
                }))
        {
            self.error = Some("Enter a valid key".into());
            return false;
        }
        if self.pair_keys(pair.kind).iter().any(|k| {
            Some(k) != pair.original.as_ref()
                && if pair.kind == Pairs::Headers {
                    k.eq_ignore_ascii_case(key)
                } else {
                    k == key
                }
        }) {
            self.error = Some("This key already exists".into());
            return false;
        }
        let kind = pair.kind;
        let old = pair.original.clone();
        let key = key.to_owned();
        let value = if kind == Pairs::Env && pair.value.is_empty() {
            format!("${{{key}}}")
        } else {
            pair.value.clone()
        };
        if let Some(old) = old {
            let mut path = kind.path().to_vec();
            path.push(&old);
            put(&mut self.draft, &path, None);
        }
        let mut path = kind.path().to_vec();
        path.push(&key);
        put(&mut self.draft, &path, Some(json!(value)));
        self.pair = None;
        self.pages.pop();
        let index = self
            .pair_keys(kind)
            .iter()
            .position(|k| k == &key)
            .unwrap_or(0);
        self.set_row(index);
        self.error = None;
        true
    }

    pub fn finish(&mut self) -> Result<Server, String> {
        if self.pages.len() != 1 || self.edit.is_some() {
            return Err("Finish the current field or submenu first".into());
        }
        let server: Server =
            serde_json::from_value(self.draft.clone()).map_err(|e| e.to_string())?;
        server.validate()?;
        // Every standalone definition is used by both agents.
        server.codex()?;
        Ok(server)
    }

    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }
    pub fn paste(&mut self, text: &str) {
        if let Some(Edit::Text { buffer, .. }) = &mut self.edit {
            buffer.paste(text);
        }
    }

    /// Returns false when the outer editor should commit and close.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        if let Some(edit) = &mut self.edit {
            match edit {
                Edit::Text { buffer, .. } => match key.code {
                    KeyCode::Esc => {
                        self.edit = None;
                        self.error = None;
                    }
                    KeyCode::Enter => {
                        self.accept_text();
                    }
                    _ => buffer.key(key),
                },
                Edit::Choice {
                    target,
                    options,
                    selected,
                } => match key.code {
                    KeyCode::Esc | KeyCode::Left => {
                        self.edit = None;
                        self.error = None;
                    }
                    KeyCode::Up | KeyCode::Down => {
                        selection::move_selection(
                            selected,
                            key.code == KeyCode::Down,
                            options.len(),
                        );
                    }
                    KeyCode::Enter | KeyCode::Right => {
                        let target = *target;
                        let choice = options[*selected];
                        self.edit = None;
                        self.apply_choice(target, choice);
                    }
                    _ => {}
                },
            }
            return true;
        }
        if key.code == KeyCode::Esc {
            if matches!(self.page(), Page::Pair(_)) {
                self.commit_pair();
                return true;
            }
            if self.pages.len() > 1 {
                self.pages.pop();
                self.error = None;
                return true;
            }
            return false;
        }
        if let Some(kind) = self.pairs() {
            let keys = self.pair_keys(kind);
            match key.code {
                KeyCode::Up | KeyCode::Down => {
                    let mut row = self.row();
                    selection::move_selection(&mut row, key.code == KeyCode::Down, keys.len());
                    self.set_row(row);
                }
                KeyCode::F(7) => self.open_pair(kind, None),
                KeyCode::F(8) => {
                    if let Some(name) = keys.get(self.row()) {
                        let mut path = kind.path().to_vec();
                        path.push(name);
                        put(&mut self.draft, &path, None);
                        self.set_row(self.row().min(keys.len().saturating_sub(2)));
                    }
                }
                KeyCode::Enter | KeyCode::Right => {
                    if let Some(name) = keys.get(self.row()) {
                        self.open_pair(kind, Some(name.clone()));
                    }
                }
                _ => {}
            }
            return true;
        }
        let fields = self.fields();
        match key.code {
            KeyCode::Up | KeyCode::Down => {
                let mut row = self.row();
                selection::move_selection(&mut row, key.code == KeyCode::Down, fields.len());
                self.set_row(row);
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => {
                if let Some(field) = fields.get(self.row()) {
                    self.open_field(field);
                }
            }
            _ => {}
        }
        true
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        frame.render_widget(Clear, area);
        let rows: Vec<[String; 2]> = if let Some(kind) = self.pairs() {
            self.pair_keys(kind)
                .into_iter()
                .map(|key| {
                    let value = at(&self.draft, kind.path())
                        .and_then(|v| v.get(&key))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let shown = if sensitive(&key) {
                        "[redacted]".into()
                    } else {
                        value.to_owned()
                    };
                    [key, shown]
                })
                .collect()
        } else {
            self.fields()
                .into_iter()
                .map(|field| [field.to_owned(), self.displayed(field)])
                .collect()
        };
        let [table, _, detail] = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length((area.height / 3).clamp(5, 12)),
            ])
            .areas(area);
        let title = match self.page() {
            Page::Main => "MCP SERVER",
            Page::OAuth => "OAUTH",
            Page::Claude => "CLAUDE",
            Page::Codex => "CODEX",
            Page::Tools => "TOOL POLICY",
            Page::Permissions => "PERMISSIONS",
            Page::Env => "ENVIRONMENT",
            Page::Headers => "HEADERS",
            Page::Approvals => "TOOL APPROVALS",
            Page::Pair(_) => "KEY / VALUE",
        };
        tui::config_scrolling_grid_table(
            frame,
            table,
            title,
            ["Field", "Value"],
            &rows,
            self.row().min(rows.len().saturating_sub(1)),
            self.edit.is_none(),
            if self.edit.is_none() {
                tui::TEAL
            } else {
                tui::LINE
            },
        );
        match &self.edit {
            Some(Edit::Choice {
                options, selected, ..
            }) => {
                let options = options.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
                tui::config_list(
                    frame,
                    detail,
                    "Select value",
                    &options,
                    *selected,
                    true,
                    tui::TEAL,
                );
            }
            Some(Edit::Text { buffer, secret, .. }) => {
                let masked;
                let input = if *secret {
                    masked = buffer.masked();
                    &masked
                } else {
                    buffer
                };
                let content = tui::config_panel_body(
                    frame,
                    detail,
                    "Edit · Enter confirm · Esc cancel",
                    tui::TEAL,
                );
                let scroll = input
                    .cursor_column()
                    .saturating_sub(usize::from(content.width.saturating_sub(1)));
                frame.render_widget(
                    Paragraph::new(input.shown())
                        .style(Style::default().fg(tui::TEXT).bg(tui::PANEL))
                        .scroll((0, scroll.min(u16::MAX as usize) as u16)),
                    content,
                );
                if let Some(error) = &self.error {
                    if content.height > 1 {
                        frame.render_widget(
                            Paragraph::new(error.as_str())
                                .style(Style::default().fg(tui::RED).bg(tui::PANEL)),
                            Rect::new(content.x, content.y + 1, content.width, 1),
                        );
                    }
                }
            }
            None => {
                let hint = if self.pairs() == Some(Pairs::Env) {
                    "F7 Add · F8 Delete · Empty value forwards the same-name variable"
                } else if self.pairs().is_some() {
                    "F7 Add · F8 Delete"
                } else if matches!(self.page(), Page::Pair(_)) {
                    "Esc saves this pair"
                } else {
                    match self.fields().get(self.row()).copied() {
                        Some("type") => "Transport selects the fields below",
                        Some("args") => {
                            "Separate arguments with spaces. Quote arguments containing spaces."
                        }
                        Some("env") => {
                            "Key and value pairs. An empty value forwards the same-name variable."
                        }
                        Some("headers") => {
                            "Use ${NAME} to forward an environment variable as a header."
                        }
                        Some("permissions") => {
                            "Separate tool names with spaces. Codex default approval uses auto, prompt, writes or approve."
                        }
                        Some("oauth") => {
                            "Optional OAuth client settings. Discovery uses the native defaults."
                        }
                        Some("claude" | "codex") => "Options for the selected agent only",
                        _ => "Enter edit · Esc return",
                    }
                };
                let mut details = vec![("Help".into(), hint.into())];
                if let Some(error) = &self.error {
                    details.push(("Error".into(), error.clone()));
                }
                tui::config_detail_table(frame, detail, "Details", &details);
            }
        }
    }
}

fn sensitive(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "secret",
        "token",
        "password",
        "authorization",
        "api_key",
        "api-key",
    ]
    .iter()
    .any(|part| key.contains(part))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;
    use ratatui::{backend::TestBackend, Terminal};

    fn key(editor: &mut McpEditor, code: KeyCode) -> bool {
        editor.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn type_is_chosen_explicitly_and_escape_commits_a_valid_draft() {
        let mut editor = McpEditor::new(None, None, true);
        assert_eq!(editor.fields()[0], "type");
        key(&mut editor, KeyCode::Enter);
        key(&mut editor, KeyCode::Down);
        assert_eq!(editor.draft["type"], "stdio");
        key(&mut editor, KeyCode::Enter);
        assert_eq!(editor.draft["type"], "http");
        for (row, value) in [(1, "remote"), (2, "https://example.com/mcp")] {
            editor.set_row(row);
            key(&mut editor, KeyCode::Enter);
            editor.paste(value);
            key(&mut editor, KeyCode::Enter);
        }
        assert!(!key(&mut editor, KeyCode::Esc));
        assert_eq!(editor.finish().unwrap().id, "remote");
    }

    #[test]
    fn environment_pairs_forward_empty_values_and_can_be_edited() {
        let mut editor = McpEditor::new(None, None, true);
        editor.set_row(5);
        assert_eq!(editor.fields()[5], "env");
        key(&mut editor, KeyCode::Enter);
        key(&mut editor, KeyCode::F(7));
        key(&mut editor, KeyCode::Enter);
        editor.paste("API_KEY");
        key(&mut editor, KeyCode::Enter);
        key(&mut editor, KeyCode::Esc);
        assert_eq!(editor.draft["env"]["API_KEY"], "${API_KEY}");
        key(&mut editor, KeyCode::Esc);
        assert_eq!(editor.page(), Page::Main);
    }

    #[test]
    fn permission_names_are_split_and_default_approval_is_selectable() {
        let mut editor = McpEditor::new(None, None, true);
        editor.push(Page::Permissions);
        editor.open_field("allow");
        editor.paste("get_file search_components");
        assert!(editor.accept_text());
        assert_eq!(
            editor.draft["permissions"]["allow"],
            json!(["get_file", "search_components"])
        );
        editor.open_field("deny");
        editor.paste("delete_file");
        assert!(editor.accept_text());
        editor.open_field("defaultApproval");
        assert!(matches!(editor.edit, Some(Edit::Choice { .. })));
        editor.apply_choice("defaultApproval", "prompt");
        assert_eq!(editor.draft["permissions"]["defaultApproval"], "prompt");
    }

    #[test]
    fn rendering_masks_secrets_and_handles_small_panels() {
        let mut editor = McpEditor::new(None, None, true);
        editor.draft = json!({"id":"remote","type":"http","url":"https://example.com",
            "oauth":{"clientId":"client","clientSecret":"sensitive-value"}});
        editor.push(Page::OAuth);
        editor.set_row(1);
        key(&mut editor, KeyCode::Enter);
        for (width, height) in [(80, 24), (25, 10)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| editor.render(frame, frame.area()))
                .unwrap();
            let buffer = terminal.backend().buffer();
            let contents: String = buffer.content.iter().map(|cell| cell.symbol()).collect();
            assert!(!contents.contains("sensitive-value"));
        }
    }
}
