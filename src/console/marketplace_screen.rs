use super::command_rule_editor::{agents_label, decision_label, CommandRuleEditor, EditorAction};
use super::marketplace_draft::MarketplaceDraft;
use super::table_layout::aligned_rows;
use super::text_editor::{render_text_panel, TextEditor};
use super::tui::{self, Input, Tui};
use crate::profiles::{
    agent_filenames, validate_native_settings, validate_profile, Activation, AiHook, GitHook,
    ProfileAgentFiles, ProfileFile, ProfileTags, AI_EVENTS, GIT_EVENTS,
};
use crate::Result;
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::Frame;
use std::path::Path;

const TABS: [&str; 2] = ["Marketplace Settings", "Profiles"];
const AGENTS: [&str; 2] = ["codex", "claude-code"];
const AGENT_LABELS: [&str; 2] = ["OpenAI Codex", "Claude Code"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Node {
    Catalog,
    Profile(usize),
    Path(usize),
    Information(usize),
    Agents(usize),
    Agent(usize, usize),
    Rules(usize),
    Ai(usize),
    Git(usize),
}

#[derive(Default)]
struct Navigation {
    tab: usize,
    expanded: Option<usize>,
    agents_expanded: bool,
    cursor: usize,
    detail: bool,
    row: usize,
}

impl Navigation {
    fn nodes(&self, draft: &MarketplaceDraft) -> Vec<Node> {
        if self.tab == 0 {
            return vec![Node::Catalog];
        }
        let mut nodes = Vec::new();
        for index in 0..draft.profiles.len() {
            nodes.push(Node::Profile(index));
            if self.expanded == Some(index) {
                nodes.extend([
                    Node::Path(index),
                    Node::Information(index),
                    Node::Agents(index),
                ]);
                if self.agents_expanded {
                    nodes.extend([Node::Agent(index, 0), Node::Agent(index, 1)]);
                }
                nodes.extend([Node::Rules(index), Node::Ai(index), Node::Git(index)]);
            }
        }
        nodes
    }

    fn select(&mut self, node: Node, draft: &MarketplaceDraft) {
        self.cursor = self
            .nodes(draft)
            .iter()
            .position(|n| *n == node)
            .unwrap_or(0);
        self.detail = false;
        self.row = 0;
    }

    fn open(&mut self, node: Node, draft: &MarketplaceDraft) {
        match node {
            Node::Profile(index) => {
                self.expanded = Some(index);
                self.agents_expanded = false;
                self.select(Node::Path(index), draft);
            }
            Node::Agents(index) => {
                self.agents_expanded = true;
                self.select(Node::Agent(index, 0), draft);
            }
            _ => {
                self.detail = true;
                self.row = 0;
            }
        }
    }

    fn back(&mut self, node: Option<Node>, draft: &MarketplaceDraft) -> bool {
        if self.detail {
            self.detail = false;
            self.row = 0;
            return true;
        }
        match node {
            Some(Node::Agent(index, _)) => {
                self.agents_expanded = false;
                self.select(Node::Agents(index), draft);
            }
            Some(
                Node::Path(i)
                | Node::Information(i)
                | Node::Agents(i)
                | Node::Rules(i)
                | Node::Ai(i)
                | Node::Git(i),
            ) => {
                self.expanded = None;
                self.agents_expanded = false;
                self.select(Node::Profile(i), draft);
            }
            _ => return false,
        }
        true
    }
}

fn node_label(node: Node, draft: &MarketplaceDraft, nav: &Navigation) -> String {
    match node {
        Node::Catalog => "Information".into(),
        Node::Profile(i) => format!(
            "{} {}",
            if nav.expanded == Some(i) {
                "▾"
            } else {
                "▸"
            },
            draft.profiles[i].file.id
        ),
        Node::Path(_) => "  ├─ Relative Path".into(),
        Node::Information(_) => "  ├─ Information".into(),
        Node::Agents(_) => format!(
            "  ├─ {} Agents",
            if nav.agents_expanded { "▾" } else { "▸" }
        ),
        Node::Agent(_, a) => format!("       └─ {}", AGENT_LABELS[a]),
        Node::Rules(_) => "  ├─ Command Rules".into(),
        Node::Ai(_) => "  ├─ AI Hooks".into(),
        Node::Git(_) => "  └─ Git Hooks".into(),
    }
}

fn tags(file: &ProfileFile) -> String {
    match &file.tags {
        Some(ProfileTags::One(tag)) => tag.clone(),
        Some(ProfileTags::Many(tags)) => tags.join(", "),
        None => String::new(),
    }
}

fn activation(value: &Activation) -> &'static str {
    match value {
        Activation::Forced => "forced",
        Activation::Optional => "optional",
    }
}

fn rows(node: Node, draft: &MarketplaceDraft) -> Vec<(String, String)> {
    let pair = |a: &str, b: String| (a.to_owned(), b);
    match node {
        Node::Catalog => vec![
            pair("ID", draft.catalog.id.clone()),
            pair(
                "Name",
                if draft.catalog.name.is_empty() {
                    draft.catalog.id.clone()
                } else {
                    draft.catalog.name.clone()
                },
            ),
            pair("API Version", draft.catalog.api_version.clone()),
        ],
        Node::Profile(i) => vec![
            pair("ID", draft.profiles[i].file.id.clone()),
            pair("Name", draft.profiles[i].file.name.clone()),
        ],
        Node::Path(i) => {
            let path = draft.catalog.profiles[i].parts().1;
            vec![pair(
                "Relative Path",
                path.parent()
                    .unwrap_or(Path::new("."))
                    .display()
                    .to_string()
                    .replace('\\', "/"),
            )]
        }
        Node::Information(i) => {
            let f = &draft.profiles[i].file;
            vec![
                pair("ID", f.id.clone()),
                pair("Name", f.name.clone()),
                pair("Description", f.description.replace('\n', " ")),
                pair("Tags", tags(f)),
                pair("Activation", activation(&f.activation).into()),
            ]
        }
        Node::Agents(_) => AGENTS
            .iter()
            .enumerate()
            .map(|(i, a)| pair(AGENT_LABELS[i], (*a).into()))
            .collect(),
        Node::Agent(i, a) => {
            let files = draft.profiles[i].agents.get(AGENTS[a]);
            let (instructions, settings) = agent_filenames(AGENTS[a]).expect("supported agent");
            vec![
                pair(
                    "Activate",
                    if files.is_some() { "[✓]" } else { "[ ]" }.into(),
                ),
                pair("Instructions", instructions.into()),
                pair("Settings", settings.into()),
            ]
        }
        Node::Rules(i) => draft.profiles[i]
            .file
            .command_rules
            .iter()
            .map(|r| {
                pair(
                    &r.command,
                    format!(
                        "{} · {}",
                        decision_label(r.decision),
                        agents_label(r.agents.as_deref())
                    ),
                )
            })
            .collect(),
        Node::Ai(i) => draft.profiles[i]
            .file
            .ai_hooks
            .iter()
            .map(|h| pair(&h.id, h.event.clone()))
            .collect(),
        Node::Git(i) => draft.profiles[i]
            .file
            .git_hooks
            .iter()
            .map(|h| pair(&h.id, h.event.clone()))
            .collect(),
    }
}

fn title(node: Node) -> &'static str {
    match node {
        Node::Catalog | Node::Information(_) => "Information",
        Node::Profile(_) => "Profile",
        Node::Path(_) => "Relative Path",
        Node::Agents(_) => "Agents",
        Node::Agent(_, a) => AGENT_LABELS[a],
        Node::Rules(_) => "Command Rules",
        Node::Ai(_) => "AI Hooks",
        Node::Git(_) => "Git Hooks",
    }
}

fn render(
    frame: &mut Frame<'_>,
    draft: &MarketplaceDraft,
    nav: &Navigation,
    root: &str,
    status: &str,
    offset: &mut usize,
) {
    let body = tui::config_shell(frame, "config", "Tab Pages  ·  Enter Select  ·  F7 Add  ·  F8 Delete  ·  F5/F6 Reorder  ·  F2 Save  ·  F10 Exit", "Marketplace configuration", root, status);
    let content = tui::config_tabs(frame, body, &TABS, nav.tab);
    let [left, right] = tui::config_navigation_columns(content);
    let nodes = nav.nodes(draft);
    let labels = nodes
        .iter()
        .map(|n| node_label(*n, draft, nav))
        .collect::<Vec<_>>();
    tui::config_tree_list(
        frame,
        left,
        if nav.tab == 0 {
            "Marketplace Settings"
        } else {
            "Profiles"
        },
        &labels,
        nav.cursor,
        !nav.detail,
        tui::TEAL,
    );
    let Some(node) = nodes.get(nav.cursor).copied() else {
        tui::config_text(
            frame,
            right,
            "Profiles",
            &["Press F7 to add a profile.".into()],
            tui::TEAL,
        );
        return;
    };
    let data = rows(node, draft);
    let display = aligned_rows(&data);
    if let Node::Agent(i, a) = node {
        let [top, bottom] = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(8), Constraint::Min(1)])
            .areas(right);
        tui::config_list(
            frame,
            top,
            title(node),
            &display,
            nav.row,
            nav.detail,
            tui::TEAL,
        );
        let (instructions, settings) = agent_filenames(AGENTS[a]).expect("supported agent");
        let files = draft.profiles[i].agents.get(AGENTS[a]);
        let (name, text) = if nav.row == 2 {
            (
                settings,
                files
                    .and_then(|f| f.settings.as_deref())
                    .unwrap_or_default(),
            )
        } else {
            (
                instructions,
                files
                    .and_then(|f| f.instructions.as_deref())
                    .unwrap_or_default(),
            )
        };
        render_text_panel(frame, bottom, name, text, offset, None);
    } else {
        tui::config_list(
            frame,
            right,
            title(node),
            &display,
            nav.row,
            nav.detail,
            tui::TEAL,
        );
    }
}

fn edit_document(
    tui: &mut Tui,
    title: &str,
    initial: &str,
    agent_settings: Option<&str>,
) -> Result<Option<String>> {
    let mut editor = TextEditor::new(initial);
    let mut offset = 0;
    let mut status = "Editing".to_owned();
    tui.bracketed_paste(true)?;
    let result = (|| loop {
        tui.draw(|frame| {
            let body = tui::config_shell(
                frame,
                "config",
                "F2 Apply to draft  ·  Esc Cancel",
                "Marketplace configuration",
                title,
                &status,
            );
            render_text_panel(frame, body, title, "", &mut offset, Some(&mut editor));
        })?;
        match tui.input()? {
            Input::Paste(text) => editor.paste(&text),
            Input::Key(key) => match key.code {
                KeyCode::Esc => return Ok(None),
                KeyCode::F(2) => {
                    let text = editor.text();
                    if let Some(agent) = agent_settings {
                        if let Err(error) = validate_native_settings(agent, &text) {
                            status = format!("Invalid settings: {error}");
                            continue;
                        }
                    }
                    return Ok(Some(text));
                }
                _ => editor.key(key),
            },
        }
    })();
    tui.bracketed_paste(false)?;
    result
}

fn edit_rule(
    tui: &mut Tui,
    index: Option<usize>,
    rule: Option<crate::command_rules::CommandRule>,
) -> Result<Option<crate::command_rules::CommandRule>> {
    let mut editor = CommandRuleEditor::new(index, rule);
    tui.bracketed_paste(true)?;
    let result = (|| loop {
        tui.draw(|frame| {
            let body = tui::config_shell(
                frame,
                "config",
                "Enter Edit/Select  ·  F2 Accept  ·  Esc Back",
                "Marketplace configuration",
                "Command Rules",
                "Editing",
            );
            editor.render(frame, body);
        })?;
        let action = match tui.input()? {
            Input::Paste(text) => {
                editor.paste(&text);
                EditorAction::Stay
            }
            Input::Key(key) if key.code == KeyCode::F(2) => EditorAction::Save,
            Input::Key(key) => editor.key(key),
        };
        match action {
            EditorAction::Cancel => return Ok(None),
            EditorAction::Save => match editor.finish() {
                Ok(rule) => return Ok(Some(rule)),
                Err(error) => editor.set_error(error),
            },
            EditorAction::Stay => {}
        }
    })();
    tui.bracketed_paste(false)?;
    result
}

#[derive(Clone)]
enum Hook {
    Ai(AiHook),
    Git(GitHook),
}

impl Hook {
    fn new(ai: bool) -> Self {
        if ai {
            Self::Ai(AiHook {
                id: String::new(),
                event: AI_EVENTS[0].into(),
                command: String::new(),
                command_windows: None,
                matcher: None,
                agents: Vec::new(),
            })
        } else {
            Self::Git(GitHook {
                id: String::new(),
                event: GIT_EVENTS[0].into(),
                command: String::new(),
                command_windows: None,
            })
        }
    }

    fn rows(&self) -> Vec<(String, String)> {
        let (id, event, command, windows) = match self {
            Self::Ai(h) => (&h.id, &h.event, &h.command, &h.command_windows),
            Self::Git(h) => (&h.id, &h.event, &h.command, &h.command_windows),
        };
        let mut rows = vec![
            ("ID".into(), id.clone()),
            ("Event".into(), event.clone()),
            ("Command".into(), command.clone()),
            (
                "Windows Command".into(),
                windows.clone().unwrap_or_default(),
            ),
        ];
        if let Self::Ai(h) = self {
            rows.push(("Matcher".into(), h.matcher.clone().unwrap_or_default()));
            rows.push((
                "Agents".into(),
                if h.agents.is_empty() {
                    "All".into()
                } else {
                    h.agents.join(", ")
                },
            ));
        }
        rows
    }

    fn apply(&self, file: &mut ProfileFile, index: Option<usize>) {
        match self {
            Self::Ai(h) => {
                if let Some(i) = index {
                    file.ai_hooks[i] = h.clone();
                } else {
                    file.ai_hooks.push(h.clone());
                }
            }
            Self::Git(h) => {
                if let Some(i) = index {
                    file.git_hooks[i] = h.clone();
                } else {
                    file.git_hooks.push(h.clone());
                }
            }
        }
    }

    fn set_text(&mut self, row: usize, value: String) {
        let optional = (!value.is_empty()).then_some(value.clone());
        match self {
            Self::Ai(h) => match row {
                0 => h.id = value,
                2 => h.command = value,
                3 => h.command_windows = optional,
                4 => h.matcher = optional,
                _ => {}
            },
            Self::Git(h) => match row {
                0 => h.id = value,
                2 => h.command = value,
                3 => h.command_windows = optional,
                _ => {}
            },
        }
    }
}

fn edit_hook(
    tui: &mut Tui,
    mut hook: Hook,
    file: &ProfileFile,
    index: Option<usize>,
) -> Result<Option<Hook>> {
    let mut cursor = 0;
    let mut status = "Editing".to_owned();
    loop {
        let data = hook.rows();
        let mut display = aligned_rows(&data);
        display.push("Save hook".into());
        tui.draw(|frame| {
            let body = tui::config_shell(
                frame,
                "config",
                "↑↓ Move  ·  Enter Edit  ·  F2 Accept  ·  Esc Cancel",
                "Marketplace configuration",
                "Hook",
                &status,
            );
            let [left, right] = tui::config_navigation_columns(body);
            tui::config_list(frame, left, "Hook", &display, cursor, true, tui::TEAL);
            tui::config_detail_table(frame, right, "Values", &data);
        })?;
        match tui.key()?.code {
            KeyCode::Esc => return Ok(None),
            KeyCode::Up => cursor = cursor.saturating_sub(1),
            KeyCode::Down => cursor = (cursor + 1).min(data.len()),
            KeyCode::F(2) => {
                let mut candidate = file.clone();
                hook.apply(&mut candidate, index);
                if let Err(e) =
                    validate_profile(&candidate, &candidate.id, Path::new("profile.yaml"))
                {
                    status = e.message;
                } else {
                    return Ok(Some(hook));
                }
            }
            KeyCode::Enter | KeyCode::Right if cursor == data.len() => {
                let mut candidate = file.clone();
                hook.apply(&mut candidate, index);
                if let Err(e) =
                    validate_profile(&candidate, &candidate.id, Path::new("profile.yaml"))
                {
                    status = e.message;
                } else {
                    return Ok(Some(hook));
                }
            }
            KeyCode::Enter | KeyCode::Right if cursor == 1 => {
                let (events, current) = match &hook {
                    Hook::Ai(h) => (AI_EVENTS, h.event.as_str()),
                    Hook::Git(h) => (GIT_EVENTS, h.event.as_str()),
                };
                let choices = events.iter().map(|s| (*s).into()).collect::<Vec<_>>();
                let selected = events.iter().position(|e| *e == current).unwrap_or(0);
                if let Some(choice) = tui
                    .choose("Hook event", &choices, false, &[selected])?
                    .and_then(|v| v.first().copied())
                {
                    match &mut hook {
                        Hook::Ai(h) => h.event = choices[choice].clone(),
                        Hook::Git(h) => h.event = choices[choice].clone(),
                    }
                }
            }
            KeyCode::Enter | KeyCode::Right if cursor == 5 => {
                if let Hook::Ai(h) = &mut hook {
                    let choices = AGENT_LABELS.iter().map(|s| (*s).into()).collect::<Vec<_>>();
                    let selected = AGENTS
                        .iter()
                        .enumerate()
                        .filter_map(|(i, a)| h.agents.iter().any(|v| v == a).then_some(i))
                        .collect::<Vec<_>>();
                    if let Some(chosen) = tui.choose("Hook agents", &choices, true, &selected)? {
                        h.agents = chosen.into_iter().map(|i| AGENTS[i].into()).collect();
                    }
                }
            }
            KeyCode::Enter | KeyCode::Right => {
                let labels = data.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
                if let Some(value) = tui.edit_field("Hook", &labels, cursor, &data[cursor].1)? {
                    hook.set_text(cursor, value);
                }
            }
            _ => {}
        }
    }
}

fn edit_node(tui: &mut Tui, draft: &mut MarketplaceDraft, node: Node, row: usize) -> Result<()> {
    let data = rows(node, draft);
    let labels = data
        .iter()
        .map(|(label, _)| label.clone())
        .collect::<Vec<_>>();
    match node {
        Node::Catalog if row < 2 => {
            if let Some(value) =
                tui.edit_field("Marketplace Settings", &labels, row, &data[row].1)?
            {
                if row == 0 {
                    draft.catalog.id = value;
                } else {
                    draft.catalog.name = value;
                }
            }
        }
        Node::Path(i) => {
            if let Some(value) = tui.edit_field("Relative Path", &labels, 0, &data[0].1)? {
                draft.change_path(i, &value)?;
            }
        }
        Node::Information(i) => match row {
            0 | 1 | 3 => {
                if let Some(value) = tui.edit_field("Information", &labels, row, &data[row].1)? {
                    match row {
                        0 => draft.rename_profile(i, value),
                        1 => draft.profiles[i].file.name = value,
                        _ => {
                            draft.profiles[i].file.tags = Some(ProfileTags::Many(
                                value
                                    .split(',')
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_owned)
                                    .collect(),
                            ))
                        }
                    }
                }
            }
            2 => {
                if let Some(value) = edit_document(
                    tui,
                    "Description",
                    &draft.profiles[i].file.description,
                    None,
                )? {
                    draft.profiles[i].file.description = value;
                }
            }
            4 => {
                let choices = vec!["forced".into(), "optional".into()];
                let selected =
                    usize::from(draft.profiles[i].file.activation == Activation::Optional);
                if let Some(choice) = tui
                    .choose("Activation", &choices, false, &[selected])?
                    .and_then(|v| v.first().copied())
                {
                    draft.profiles[i].file.activation = if choice == 0 {
                        Activation::Forced
                    } else {
                        Activation::Optional
                    };
                }
            }
            _ => {}
        },
        Node::Agent(i, a) => {
            let agent = AGENTS[a];
            let profile = &mut draft.profiles[i];
            if row == 0 {
                if profile.agents.contains_key(agent) {
                    if tui.confirm(
                        "Agents",
                        "Remove this profile's instruction and settings files on save?",
                        &["Remove files", "Cancel"],
                    )? == Some(0)
                    {
                        profile.agents.remove(agent);
                    }
                } else {
                    profile.agents.insert(
                        agent.into(),
                        ProfileAgentFiles {
                            instructions: Some(String::new()),
                            settings: Some(if agent == "codex" {
                                String::new()
                            } else {
                                "{}\n".into()
                            }),
                        },
                    );
                }
            } else if let Some(files) = profile.agents.get_mut(agent) {
                let (instructions, settings) = agent_filenames(agent).expect("supported agent");
                let (name, value, validation) = if row == 1 {
                    (instructions, &mut files.instructions, None)
                } else {
                    (settings, &mut files.settings, Some(agent))
                };
                if let Some(text) =
                    edit_document(tui, name, value.as_deref().unwrap_or_default(), validation)?
                {
                    *value = Some(text);
                }
            }
        }
        Node::Rules(i) => {
            let rules = &mut draft.profiles[i].file.command_rules;
            if let Some(rule) = rules.get(row).cloned() {
                if let Some(edited) = edit_rule(tui, Some(row), Some(rule))? {
                    rules[row] = edited;
                }
            }
        }
        Node::Ai(i) => {
            let file = &mut draft.profiles[i].file;
            if let Some(hook) = file.ai_hooks.get(row).cloned() {
                if let Some(edited) = edit_hook(tui, Hook::Ai(hook), file, Some(row))? {
                    edited.apply(file, Some(row));
                }
            }
        }
        Node::Git(i) => {
            let file = &mut draft.profiles[i].file;
            if let Some(hook) = file.git_hooks.get(row).cloned() {
                if let Some(edited) = edit_hook(tui, Hook::Git(hook), file, Some(row))? {
                    edited.apply(file, Some(row));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn profile_index(node: Node) -> Option<usize> {
    match node {
        Node::Catalog => None,
        Node::Profile(i)
        | Node::Path(i)
        | Node::Information(i)
        | Node::Agents(i)
        | Node::Agent(i, _)
        | Node::Rules(i)
        | Node::Ai(i)
        | Node::Git(i) => Some(i),
    }
}

fn add_entry(
    tui: &mut Tui,
    draft: &mut MarketplaceDraft,
    nav: &mut Navigation,
    node: Option<Node>,
) -> Result<()> {
    match node {
        Some(Node::Rules(i)) => {
            if let Some(rule) = edit_rule(tui, None, None)? {
                draft.profiles[i].file.command_rules.push(rule);
                nav.detail = true;
                nav.row = draft.profiles[i].file.command_rules.len() - 1;
            }
        }
        Some(Node::Ai(i) | Node::Git(i)) => {
            let ai = matches!(node, Some(Node::Ai(_)));
            let file = &mut draft.profiles[i].file;
            if let Some(hook) = edit_hook(tui, Hook::new(ai), file, None)? {
                hook.apply(file, None);
                nav.detail = true;
                nav.row = if ai {
                    file.ai_hooks.len() - 1
                } else {
                    file.git_hooks.len() - 1
                };
            }
        }
        _ if nav.tab == 1 && (node.is_none() || matches!(node, Some(Node::Profile(_)))) => {
            if let Some(id) = tui.prompt("New profile ID", "")? {
                draft.add_profile(&id)?;
                let index = draft.profiles.len() - 1;
                nav.expanded = None;
                nav.agents_expanded = false;
                nav.select(Node::Profile(index), draft);
                nav.open(Node::Profile(index), draft);
            }
        }
        _ => {}
    }
    Ok(())
}

fn remove_entry(
    tui: &mut Tui,
    draft: &mut MarketplaceDraft,
    nav: &mut Navigation,
    node: Option<Node>,
) -> Result<()> {
    match node {
        Some(Node::Profile(i)) if !nav.detail => {
            if tui.confirm(
                "Profiles",
                "Remove this catalog entry? Its files will be kept.",
                &["Remove entry", "Cancel"],
            )? == Some(0)
            {
                draft.remove_profile(i);
                nav.expanded = None;
                nav.agents_expanded = false;
                nav.cursor = 0;
            }
        }
        Some(Node::Rules(i) | Node::Ai(i) | Node::Git(i)) => {
            let file = &mut draft.profiles[i].file;
            let length = match node {
                Some(Node::Rules(_)) => file.command_rules.len(),
                Some(Node::Ai(_)) => file.ai_hooks.len(),
                _ => file.git_hooks.len(),
            };
            if nav.row < length
                && tui.confirm("Profile", "Remove this entry?", &["Remove", "Cancel"])? == Some(0)
            {
                match node {
                    Some(Node::Rules(_)) => {
                        file.command_rules.remove(nav.row);
                    }
                    Some(Node::Ai(_)) => {
                        file.ai_hooks.remove(nav.row);
                    }
                    _ => {
                        file.git_hooks.remove(nav.row);
                    }
                }
                nav.row = nav.row.min(length.saturating_sub(2));
            }
        }
        _ => {}
    }
    Ok(())
}

fn save(tui: &mut Tui, draft: &MarketplaceDraft, nav: &Navigation, root: &str) -> Result<bool> {
    if draft.id_warnings()
        && tui.confirm(
            "Marketplace",
            "An existing ID changed. Project references may need updating. Save?",
            &["Save", "Continue editing"],
        )? != Some(0)
    {
        return Ok(false);
    }
    match draft.save() {
        Ok(()) => Ok(true),
        Err(error) => {
            tui.validation_error(&error, &TABS, nav.tab, "Marketplace configuration", root)?;
            Ok(false)
        }
    }
}

pub fn run(root: &Path) -> Result<()> {
    let mut draft = MarketplaceDraft::load(root)?;
    let mut tui = Tui::new()?;
    let root = root.display().to_string();
    let mut nav = Navigation::default();
    let mut status = "Editing".to_owned();
    let mut offset = 0;
    loop {
        tui.draw(|frame| render(frame, &draft, &nav, &root, &status, &mut offset))?;
        let key = tui.key()?;
        let nodes = nav.nodes(&draft);
        let node = nodes.get(nav.cursor).copied();
        status = "Editing".into();
        match key.code {
            KeyCode::F(2) => {
                if save(&mut tui, &draft, &nav, &root)? {
                    return Ok(());
                }
            }
            KeyCode::F(10) | KeyCode::Char('c')
                if key.code == KeyCode::F(10) || key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                match tui.confirm(
                    "Marketplace",
                    "Exit the Marketplace editor?",
                    &["Save & Exit", "Exit without Saving", "Continue Editing"],
                )? {
                    Some(0) => {
                        if save(&mut tui, &draft, &nav, &root)? {
                            return Ok(());
                        }
                    }
                    Some(1) => return Ok(()),
                    _ => {}
                }
            }
            KeyCode::Tab | KeyCode::BackTab => {
                nav.tab = 1 - nav.tab;
                nav.cursor = 0;
                nav.detail = false;
                nav.row = 0;
                offset = 0;
            }
            KeyCode::Up | KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
                if key.code == KeyCode::Up {
                    offset = offset.saturating_sub(1);
                } else {
                    offset = offset.saturating_add(1);
                }
            }
            KeyCode::F(5) | KeyCode::F(6) if nav.tab == 1 && !nav.detail => {
                if let Some(i) = node.and_then(profile_index) {
                    let next = if key.code == KeyCode::F(5) {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(draft.profiles.len() - 1)
                    };
                    if i != next {
                        draft.move_profile(i, next);
                        nav.expanded = None;
                        nav.agents_expanded = false;
                        nav.select(Node::Profile(next), &draft);
                    }
                }
            }
            KeyCode::F(7) => {
                if let Err(error) = add_entry(&mut tui, &mut draft, &mut nav, node) {
                    status = error.message;
                }
            }
            KeyCode::F(8) => {
                if let Err(error) = remove_entry(&mut tui, &mut draft, &mut nav, node) {
                    status = error.message;
                }
            }
            KeyCode::Up | KeyCode::Down => {
                let length = if nav.detail {
                    node.map(|n| rows(n, &draft).len()).unwrap_or(0)
                } else {
                    nodes.len()
                };
                let cursor = if nav.detail {
                    &mut nav.row
                } else {
                    &mut nav.cursor
                };
                if key.code == KeyCode::Up {
                    *cursor = cursor.saturating_sub(1);
                } else {
                    *cursor = (*cursor + 1).min(length.saturating_sub(1));
                }
                offset = 0;
            }
            KeyCode::Left | KeyCode::Esc => {
                if !nav.back(node, &draft) && key.code == KeyCode::Esc {
                    match tui.confirm(
                        "Marketplace",
                        "Exit the Marketplace editor?",
                        &["Save & Exit", "Exit without Saving", "Continue Editing"],
                    )? {
                        Some(0) => {
                            if save(&mut tui, &draft, &nav, &root)? {
                                return Ok(());
                            }
                        }
                        Some(1) => return Ok(()),
                        _ => {}
                    }
                }
                offset = 0;
            }
            KeyCode::Enter | KeyCode::Right => {
                if let Some(node) = node {
                    if nav.detail {
                        if nav.row < rows(node, &draft).len() {
                            if let Err(error) = edit_node(&mut tui, &mut draft, node, nav.row) {
                                status = error.message;
                            }
                        }
                    } else {
                        nav.open(node, &draft);
                    }
                    offset = 0;
                }
            }
            KeyCode::Char(' ')
                if nav.detail && nav.row == 0 && matches!(node, Some(Node::Agent(_, _))) =>
            {
                if let Some(node) = node {
                    if let Err(error) = edit_node(&mut tui, &mut draft, node, 0) {
                        status = error.message;
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn tree_opens_agents_and_back_restores_the_parent() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join(".agentenv");
        fs::create_dir_all(base.join("profiles/one")).unwrap();
        fs::write(
            base.join("marketplace.yaml"),
            "apiVersion: uae@v2\nid: market\nprofiles: [one]\n",
        )
        .unwrap();
        fs::write(
            base.join("profiles/one/profile.yaml"),
            "apiVersion: uae@v2\nid: one\nname: One\nactivation: optional\n",
        )
        .unwrap();
        let draft = MarketplaceDraft::load(root.path()).unwrap();
        let mut nav = Navigation {
            tab: 1,
            ..Navigation::default()
        };
        assert_eq!(nav.nodes(&draft), [Node::Profile(0)]);
        nav.open(Node::Profile(0), &draft);
        assert_eq!(nav.nodes(&draft)[nav.cursor], Node::Path(0));
        nav.open(Node::Agents(0), &draft);
        assert_eq!(nav.nodes(&draft)[nav.cursor], Node::Agent(0, 0));
        nav.open(Node::Agent(0, 0), &draft);
        assert!(nav.detail);
        assert!(nav.back(Some(Node::Agent(0, 0)), &draft));
        assert!(nav.back(Some(Node::Agent(0, 0)), &draft));
        assert_eq!(nav.nodes(&draft)[nav.cursor], Node::Agents(0));
        assert!(nav.back(Some(Node::Agents(0)), &draft));
        assert_eq!(nav.nodes(&draft), [Node::Profile(0)]);
    }

    #[test]
    fn metadata_and_hook_fields_are_visible() {
        let ai = Hook::new(true);
        assert_eq!(ai.rows().len(), 6);
        assert_eq!(Hook::new(false).rows().len(), 4);
        assert_eq!(activation(&Activation::Forced), "forced");
    }
}
