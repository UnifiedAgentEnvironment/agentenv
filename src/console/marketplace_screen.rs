use super::command_rule_editor::{agents_label, decision_label, CommandRuleEditor, EditorAction};
use super::directory_browser::{self, portable_path};
use super::field_panel::{agent_controls, render_fields, render_input, DetailFields};
use super::marketplace_draft::MarketplaceDraft;
use super::mcp_editor::McpEditor;
use super::selection::{self, checkbox, AvailableActions, ChoiceAction};
use super::table_layout::aligned_rows;
use super::text_editor::{render_text_panel, TextEditor};
use super::text_input::{CommandInput, TextBuffer};
use super::tree::TreeRow;
use super::tui::{self, Input, Tui};
use crate::command_rules::CommandRule;
use crate::profiles::{
    agent_filenames, validate_native_settings, validate_profile, Activation, AiHook, GitHook,
    ProfileAgentFiles, ProfileFile, ProfileTags, AI_EVENTS, GIT_EVENTS,
};
use crate::Result;
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::Frame;
use std::path::{Path, PathBuf};

const TABS: [&str; 2] = ["Marketplace Settings", "Profiles"];
const AGENTS: [&str; 2] = ["codex", "claude-code"];
const AGENT_LABELS: [&str; 2] = ["OpenAI Codex", "Claude Code"];
const FIELDS: [&str; 5] = [
    "Information",
    "Relative Path",
    "MCP Servers",
    "Command Rules",
    "Hooks",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Node {
    Catalog,
    Profile(usize),
    Path(usize),
    Information(usize),
    Mcp(usize),
    Agent(usize, usize),
    Rules(usize),
    Hooks(usize),
}

#[derive(Default, Debug)]
struct Navigation {
    tab: usize,
    profile: usize,
    field: usize,
    // 0 selects a profile, 1 its tree entries, 2 the selected entry's fields.
    focus: usize,
    row: usize,
    agent: Option<usize>,
}

impl Navigation {
    fn node(&self, draft: &MarketplaceDraft) -> Option<Node> {
        if self.tab == 0 {
            return Some(Node::Catalog);
        }
        if self.profile >= draft.profiles.len() {
            return None;
        }
        let i = self.profile;
        Some(if self.focus == 0 {
            Node::Profile(i)
        } else {
            match self.field {
                0 => Node::Information(i),
                1 => Node::Path(i),
                2 => Node::Mcp(i),
                3 => Node::Rules(i),
                _ => Node::Hooks(i),
            }
        })
    }

    fn tree(&self, draft: &MarketplaceDraft) -> (Vec<TreeRow>, usize) {
        if self.tab == 0 {
            return (vec![TreeRow::Root("Information".into())], 0);
        }
        let mut lines = Vec::new();
        let mut selected = 0;
        for (i, profile) in draft.profiles.iter().enumerate() {
            if i == self.profile && self.focus > 0 {
                lines.push(TreeRow::Expanded(profile.file.id.clone()));
                for (field, label) in FIELDS.iter().enumerate() {
                    if field == self.field && self.agent.is_none() {
                        selected = lines.len();
                    }
                    let last = field + 1 == FIELDS.len();
                    lines.push(TreeRow::branch(label, &[], last));
                }
            } else {
                if i == self.profile {
                    selected = lines.len();
                }
                lines.push(TreeRow::Root(profile.file.id.clone()));
            }
        }
        if !lines.is_empty() {
            lines.push(TreeRow::Separator);
        }
        if self.focus == 0 && self.profile == draft.profiles.len() {
            selected = lines.len();
        }
        lines.push(TreeRow::Root("+ Add Profile".into()));
        (lines, selected)
    }

    fn enter(&mut self, draft: &MarketplaceDraft) {
        match (self.tab, self.focus, self.node(draft)) {
            (0, 0, _) => {
                self.focus = 2;
                self.row = 0;
            }
            (1, 0, Some(_)) => {
                self.focus = 1;
                self.field = 0;
                self.row = 0;
                self.agent = None;
            }
            (1, 1, Some(_)) => {
                self.focus = 2;
                self.row = 0;
            }
            _ => {}
        }
    }

    fn back(&mut self) -> bool {
        if self.focus == 0 {
            return false;
        }
        if self.focus == 1 && self.agent.is_some() {
            self.agent = None;
        } else {
            self.focus = if self.tab == 0 { 0 } else { self.focus - 1 };
        }
        true
    }

    fn move_row(&mut self, down: bool, draft: &MarketplaceDraft) {
        match self.focus {
            0 if self.tab == 1 => {
                selection::move_selection(&mut self.profile, down, draft.profiles.len() + 1);
                self.field = 0;
                self.row = 0;
                self.agent = None;
            }
            1 => {
                selection::move_selection(&mut self.field, down, FIELDS.len());
                self.row = 0;
            }
            2 => {
                let count = self.node(draft).map_or(0, |node| rows(node, draft).len());
                selection::move_selection(&mut self.row, down, count);
            }
            _ => {}
        }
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

fn relative_path(draft: &MarketplaceDraft, i: usize) -> PathBuf {
    let (_, path) = draft.catalog.profiles[i].parts();
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HookIndex {
    Ai(usize),
    Git(usize),
}

fn hook_indices(file: &ProfileFile) -> Vec<HookIndex> {
    (0..file.ai_hooks.len())
        .map(HookIndex::Ai)
        .chain((0..file.git_hooks.len()).map(HookIndex::Git))
        .collect()
}

fn hook_at(file: &ProfileFile, row: usize) -> Option<(HookIndex, Hook)> {
    match *hook_indices(file).get(row)? {
        HookIndex::Ai(i) => Some((HookIndex::Ai(i), Hook::Ai(file.ai_hooks[i].clone()))),
        HookIndex::Git(i) => Some((HookIndex::Git(i), Hook::Git(file.git_hooks[i].clone()))),
    }
}

fn profile_summary(draft: &MarketplaceDraft, i: usize) -> Vec<String> {
    let profile = &draft.profiles[i];
    let file = &profile.file;
    let mut lines = aligned_rows(&[
        ("ID / Name", format!("{} / {}", file.id, file.name)),
        ("Description", file.description.clone()),
        ("Tags", tags(file)),
        ("Activation", activation(&file.activation).into()),
        ("Relative Path", portable_path(&relative_path(draft, i))),
        ("MCP Servers", file.mcp_servers.len().to_string()),
        ("Command Rules", file.command_rules.len().to_string()),
        (
            "Hooks",
            (file.ai_hooks.len() + file.git_hooks.len()).to_string(),
        ),
    ]);
    lines.insert(2, String::new());
    lines.insert(6, String::new());
    lines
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
        ],
        Node::Profile(i) => vec![
            pair("ID", draft.profiles[i].file.id.clone()),
            pair("Name", draft.profiles[i].file.name.clone()),
        ],
        Node::Path(i) => {
            vec![pair(
                "Relative Path",
                portable_path(&relative_path(draft, i)),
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
                pair("Shared instructions", "instructions.md".into()),
            ]
        }
        Node::Mcp(i) => draft.profiles[i]
            .file
            .mcp_servers
            .iter()
            .map(|server| pair(&server.id, format!("{:?}", server.transport).to_lowercase()))
            .collect(),
        Node::Agent(i, a) => {
            let files = draft.profiles[i].agents.get(AGENTS[a]);
            let (_, settings) = agent_filenames(AGENTS[a]).expect("supported agent");
            vec![
                pair("Activate", checkbox(files.is_some()).into()),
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
        Node::Hooks(i) => {
            let file = &draft.profiles[i].file;
            file.ai_hooks
                .iter()
                .map(|h| pair(&format!("AI / {}", h.id), h.event.clone()))
                .chain(
                    file.git_hooks
                        .iter()
                        .map(|h| pair(&format!("GIT / {}", h.id), h.event.clone())),
                )
                .collect()
        }
    }
}

fn title(node: Node) -> &'static str {
    match node {
        Node::Catalog | Node::Information(_) => "Information",
        Node::Profile(_) => "Profile",
        Node::Path(_) => "Relative Path",
        Node::Mcp(_) => "MCP Servers",
        Node::Agent(_, a) => AGENT_LABELS[a],
        Node::Rules(_) => "Command Rules",
        Node::Hooks(_) => "Hooks",
    }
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

    fn table_row(&self) -> [String; 4] {
        match self {
            Self::Ai(h) => [
                "AI".into(),
                h.event.clone(),
                h.id.clone(),
                h.matcher.clone().unwrap_or_default(),
            ],
            Self::Git(h) => ["GIT".into(), h.event.clone(), h.id.clone(), String::new()],
        }
    }

    fn is_ai(&self) -> bool {
        matches!(self, Self::Ai(_))
    }

    fn detail_rows(&self) -> Vec<(String, String)> {
        let fields = self.rows();
        let mut details = vec![
            (
                "Type".into(),
                if self.is_ai() { "AI" } else { "GIT" }.into(),
            ),
            fields[1].clone(),
            fields[0].clone(),
            if self.is_ai() {
                fields[4].clone()
            } else {
                ("Matcher".into(), String::new())
            },
            (String::new(), String::new()),
            fields[2].clone(),
            fields[3].clone(),
        ];
        if self.is_ai() {
            details.push(fields[5].clone());
        }
        details
    }

    fn field_order(&self) -> Vec<usize> {
        if self.is_ai() {
            vec![1, 0, 4, 2, 3, 5, 6]
        } else {
            vec![1, 0, 2, 3, 4]
        }
    }

    fn detail_index(&self, field: usize) -> Option<usize> {
        match field {
            1 => Some(1),
            0 => Some(2),
            4 if self.is_ai() => Some(3),
            2 => Some(5),
            3 => Some(6),
            5 if self.is_ai() => Some(7),
            6 if self.is_ai() => Some(8),
            4 if !self.is_ai() => Some(7),
            _ => None,
        }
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

#[derive(Clone, Copy)]
enum TextTarget {
    NewProfile,
    CatalogId,
    CatalogName,
    ProfileId(usize),
    ProfileName(usize),
    Tags(usize),
}

impl TextTarget {
    fn label(self) -> &'static str {
        match self {
            Self::NewProfile => "New profile ID",
            Self::CatalogId | Self::ProfileId(_) => "ID",
            Self::CatalogName | Self::ProfileName(_) => "Name",
            Self::Tags(_) => "Tags",
        }
    }

    fn apply(
        self,
        value: String,
        draft: &mut MarketplaceDraft,
        nav: &mut Navigation,
    ) -> Result<()> {
        let value = value.trim().to_owned();
        match self {
            Self::NewProfile => {
                draft.add_profile(&value)?;
                nav.profile = draft.profiles.len() - 1;
                nav.focus = 0;
                nav.field = 0;
                nav.row = 0;
                nav.agent = None;
            }
            Self::CatalogId => draft.catalog.id = value,
            Self::CatalogName => draft.catalog.name = value,
            Self::ProfileId(i) => draft.rename_profile(i, value),
            Self::ProfileName(i) => draft.profiles[i].file.name = value,
            Self::Tags(i) => {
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
        Ok(())
    }
}

struct PathBrowser {
    profile: usize,
    root: PathBuf,
    current: PathBuf,
    selected: usize,
    new_directory: Option<TextBuffer>,
}

impl PathBrowser {
    fn new(draft: &MarketplaceDraft, profile: usize) -> Self {
        let root = draft.catalog_directory();
        let candidate = root.join(relative_path(draft, profile));
        let current = crate::config::canonical(&candidate)
            .ok()
            .filter(|path| path.starts_with(&root) && path.is_dir())
            .unwrap_or_else(|| root.clone());
        Self {
            profile,
            root,
            current,
            selected: 0,
            new_directory: None,
        }
    }

    fn relative(&self) -> String {
        self.current
            .strip_prefix(&self.root)
            .ok()
            .filter(|path| !path.as_os_str().is_empty())
            .map_or_else(|| ".".into(), portable_path)
    }

    fn entries(&self) -> (Vec<String>, Vec<PathBuf>, bool) {
        let directories = directory_browser::directories(&self.current, Some(&self.root), false)
            .unwrap_or_default();
        let parent = self
            .current
            .parent()
            .is_some_and(|path| directory_browser::bounded_directory(&self.root, path).is_some());
        let name = self.new_directory.as_ref().map(TextBuffer::shown);
        let labels = directory_browser::rows(&directories, parent, name.as_deref());
        (labels, directories, parent)
    }

    fn key(&mut self, input: Input, draft: &mut MarketplaceDraft, status: &mut String) -> bool {
        let code = match &input {
            Input::Key(key) => Some(key.code),
            Input::Paste(_) => None,
        };
        if let Some(name) = &mut self.new_directory {
            match code {
                Some(KeyCode::Esc) => self.new_directory = None,
                Some(KeyCode::Enter) => {
                    let name = name.value();
                    match directory_browser::create(&self.current, Some(&self.root), &name) {
                        Ok(created) => {
                            self.new_directory = None;
                            let (_, directories, parent) = self.entries();
                            if let Some(index) =
                                directories.iter().position(|path| *path == created)
                            {
                                self.selected = 1 + usize::from(parent) + index;
                            }
                            *status = format!("Created directory {}", name.trim());
                        }
                        Err(error) => *status = error,
                    }
                }
                _ => name.input(input),
            }
            return false;
        }
        let Some(code) = code else { return false };
        let (_, directories, parent) = self.entries();
        match directory_browser::navigate(
            code,
            &mut self.current,
            &mut self.selected,
            &directories,
            parent,
        ) {
            directory_browser::Action::Cancel => return true,
            directory_browser::Action::Create => self.new_directory = Some(TextBuffer::default()),
            directory_browser::Action::Select => {
                if directory_browser::bounded_directory(&self.root, &self.current).is_none() {
                    *status = "Directory is outside the Marketplace".into();
                } else {
                    match draft.change_path(self.profile, &self.relative()) {
                        Ok(()) => return true,
                        Err(error) => *status = error.message,
                    }
                }
            }
            directory_browser::Action::Stay => {}
        }
        false
    }
}

#[derive(Clone, Copy)]
enum DocumentTarget {
    Description(usize),
    Instructions(usize),
    Agent(usize, usize, bool),
}

impl DocumentTarget {
    fn creates_agent(self, draft: &MarketplaceDraft) -> bool {
        matches!(self, Self::Agent(i, a, _) if !draft.profiles[i].agents.contains_key(AGENTS[a]))
    }

    fn apply(self, text: String, draft: &mut MarketplaceDraft, validate: bool) -> Result<()> {
        match self {
            Self::Description(i) => draft.profiles[i].file.description = text,
            Self::Instructions(i) => {
                if text.is_empty() {
                    draft.profiles[i].instructions = None;
                } else {
                    draft.profiles[i].instructions = Some(text);
                }
            }
            Self::Agent(i, a, settings) => {
                if relative_path(draft, i) == Path::new(".") {
                    return Err(crate::err(11, "Profiles with agents need a subdirectory"));
                }
                if settings && validate {
                    validate_native_settings(AGENTS[a], &text).map_err(|e| crate::err(11, e))?;
                }
                let files = draft.profiles[i]
                    .agents
                    .entry(AGENTS[a].into())
                    .or_insert_with(|| default_agent_files(a));
                if settings {
                    files.settings = Some(text);
                } else {
                    files.instructions = Some(text);
                }
            }
        }
        Ok(())
    }
}

enum Mode {
    View,
    Text(TextTarget, TextBuffer),
    Document(DocumentTarget, &'static str, TextEditor, String),
    Activation(usize, usize),
    Deactivate(usize, usize, usize),
    Rule(usize, Option<usize>, CommandRuleEditor),
    Mcp(usize, McpEditor),
    Browser(PathBrowser),
    HookType(usize, usize),
    Hook(HookEditor),
}

impl Mode {
    fn editing(&self) -> bool {
        !matches!(self, Self::View)
    }
}

enum HookInput {
    Text(TextBuffer),
    Command(CommandInput),
    Event(usize),
    Agents(Vec<bool>, usize),
}

struct HookEditor {
    profile: usize,
    index: Option<usize>,
    hook: Hook,
    row: usize,
    input: Option<HookInput>,
    error: Option<String>,
}

impl HookEditor {
    fn new(profile: usize, index: Option<usize>, hook: Hook) -> Self {
        Self {
            profile,
            index,
            hook,
            row: 0,
            input: None,
            error: None,
        }
    }

    fn events(&self) -> &'static [&'static str] {
        match self.hook {
            Hook::Ai(_) => AI_EVENTS,
            Hook::Git(_) => GIT_EVENTS,
        }
    }

    fn begin(&mut self) {
        let rows = self.hook.rows();
        self.input = Some(match self.row {
            1 => {
                let current = &rows[1].1;
                HookInput::Event(
                    self.events()
                        .iter()
                        .position(|event| *event == current)
                        .unwrap_or(0),
                )
            }
            2 | 3 => HookInput::Command(CommandInput::new(&rows[self.row].1)),
            5 => {
                let selected = match &self.hook {
                    Hook::Ai(h) => AGENTS
                        .iter()
                        .map(|a| h.agents.iter().any(|id| id == a))
                        .collect(),
                    Hook::Git(_) => Vec::new(),
                };
                HookInput::Agents(selected, 0)
            }
            _ => HookInput::Text(TextBuffer::new(&rows[self.row].1)),
        });
    }

    fn input_key(&mut self, input: Input) {
        let code = match &input {
            Input::Key(key) => Some(key.code),
            Input::Paste(_) => None,
        };
        let text_input = matches!(self.input, Some(HookInput::Text(_) | HookInput::Command(_)));
        if code == Some(KeyCode::Esc) || (code == Some(KeyCode::Left) && !text_input) {
            self.input = None;
            return;
        }
        if code == Some(KeyCode::Enter) || (code == Some(KeyCode::Right) && !text_input) {
            match self.input.take() {
                Some(HookInput::Text(text)) => self.hook.set_text(self.row, text.value()),
                Some(HookInput::Command(input)) => self.hook.set_text(self.row, input.value()),
                Some(HookInput::Event(index)) => {
                    let event = self.events()[index].to_owned();
                    match &mut self.hook {
                        Hook::Ai(h) => h.event = event,
                        Hook::Git(h) => h.event = event,
                    }
                }
                Some(HookInput::Agents(selected, _)) => {
                    if let Hook::Ai(h) = &mut self.hook {
                        h.agents = selected
                            .iter()
                            .enumerate()
                            .filter(|(_, selected)| **selected)
                            .map(|(i, _)| AGENTS[i].into())
                            .collect();
                    }
                }
                None => {}
            }
            return;
        }
        match self.input.as_mut() {
            Some(HookInput::Text(text)) => text.input(input),
            Some(HookInput::Command(command)) => command.input(input),
            Some(HookInput::Event(index)) => {
                if let Some(KeyCode::Up | KeyCode::Down) = code {
                    selection::move_selection(
                        index,
                        code == Some(KeyCode::Down),
                        match self.hook {
                            Hook::Ai(_) => AI_EVENTS.len(),
                            Hook::Git(_) => GIT_EVENTS.len(),
                        },
                    );
                }
            }
            Some(HookInput::Agents(selected, index)) => {
                if let Some(code) = code {
                    if matches!(
                        selection::choice(code, index, selected.len()),
                        ChoiceAction::Toggle
                    ) {
                        selected[*index] = !selected[*index];
                    }
                }
            }
            None => {}
        }
    }

    fn valid(&self, draft: &MarketplaceDraft) -> std::result::Result<(), String> {
        let mut file = draft.profiles[self.profile].file.clone();
        self.hook.apply(&mut file, self.index);
        validate_profile(&file, &file.id, Path::new("profile.yaml")).map_err(|e| e.message)
    }

    fn details(&self) -> (Vec<(String, String)>, Option<usize>) {
        let mut details = self.hook.detail_rows();
        let selected = self.hook.detail_index(self.row);
        if let Some(index) = selected {
            if index == details.len() {
                details.push(("Save hook".into(), "F2".into()));
            }
            if let Some(input) = &self.input {
                details[index].1 = match input {
                    HookInput::Text(text) => text.shown(),
                    HookInput::Command(_) => return (details, selected),
                    HookInput::Event(selected) => self
                        .events()
                        .iter()
                        .enumerate()
                        .map(|(i, event)| {
                            if i == *selected {
                                format!("[{event}]")
                            } else {
                                (*event).into()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("  "),
                    HookInput::Agents(selected, cursor) => AGENT_LABELS
                        .iter()
                        .enumerate()
                        .map(|(i, label)| {
                            format!(
                                "{} {} {label}",
                                if i == *cursor { "▸" } else { " " },
                                checkbox(selected[i])
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
            }
        }
        (details, selected)
    }

    fn command_input(&mut self) -> Option<(&'static str, &mut CommandInput)> {
        match self.input.as_mut() {
            Some(HookInput::Command(input)) => {
                let label = if self.row == 3 {
                    "Windows Command"
                } else {
                    "Command"
                };
                Some((label, input))
            }
            _ => None,
        }
    }

    fn move_field(&mut self, down: bool) {
        let order = self.hook.field_order();
        let current = order
            .iter()
            .position(|field| *field == self.row)
            .unwrap_or(0);
        let next = if down {
            (current + 1).min(order.len() - 1)
        } else {
            current.saturating_sub(1)
        };
        self.row = order[next];
    }
}

fn render_agent_details(
    frame: &mut Frame<'_>,
    right: Rect,
    draft: &MarketplaceDraft,
    nav: &Navigation,
    i: usize,
    a: usize,
    focused: bool,
) -> Rect {
    agent_controls(
        frame,
        right,
        AGENT_LABELS[a],
        &rows(Node::Agent(i, a), draft),
        nav.row,
        focused,
    )
}

fn available_actions(nav: &Navigation, draft: &MarketplaceDraft, mode: &Mode) -> AvailableActions {
    if !matches!(mode, Mode::View) {
        return AvailableActions {
            toggle: match mode {
                Mode::Rule(_, _, editor) => editor.can_toggle(),
                Mode::Hook(editor) => matches!(editor.input, Some(HookInput::Agents(_, _))),
                _ => false,
            },
            ..AvailableActions::default()
        };
    }
    let node = nav.node(draft);
    let add = (nav.tab == 1 && nav.focus == 0)
        || matches!(node, Some(Node::Rules(_) | Node::Hooks(_) | Node::Mcp(_)));
    let delete = match (nav.focus, node) {
        (0, Some(Node::Profile(_))) => true,
        (2, Some(node @ (Node::Rules(_) | Node::Hooks(_) | Node::Mcp(_)))) => {
            nav.row < rows(node, draft).len()
        }
        _ => false,
    };
    let reorder = match (nav.focus, node) {
        (0, Some(Node::Profile(_))) => draft.profiles.len() > 1,
        (2, Some(Node::Rules(i))) => draft.profiles[i].file.command_rules.len() > 1,
        (2, Some(Node::Mcp(i))) => draft.profiles[i].file.mcp_servers.len() > 1,
        (2, Some(Node::Hooks(i))) => {
            let file = &draft.profiles[i].file;
            match hook_indices(file).get(nav.row) {
                Some(HookIndex::Ai(_)) => file.ai_hooks.len() > 1,
                Some(HookIndex::Git(_)) => file.git_hooks.len() > 1,
                None => false,
            }
        }
        _ => false,
    };
    let toggle = nav.focus == 2
        && nav.row == 0
        && matches!(node, Some(Node::Agent(i, _)) if relative_path(draft, i) != Path::new("."));
    AvailableActions {
        toggle,
        add,
        delete,
        reorder,
    }
}

fn legend(nav: &Navigation, draft: &MarketplaceDraft, mode: &Mode) -> String {
    if matches!(mode, Mode::Browser(_)) {
        return "Esc Cancel  ·  Enter Select  ·  ← Parent  ·  N New Directory".into();
    }
    if let Mode::Document(target, ..) = mode {
        let back = if target.creates_agent(draft) {
            "Esc Cancel"
        } else {
            "Esc Preview"
        };
        return format!("{back}  ·  Ctrl+U Clear  ·  F2 Apply  ·  F10 Exit");
    }
    let actions = available_actions(nav, draft, mode);
    let mut keys = if mode.editing() {
        vec!["Enter Select"]
    } else {
        vec!["Tab Pages", "Enter Select"]
    };
    actions.edit_hints(&mut keys);
    if mode.editing() {
        keys.extend(["F2 Apply", "Esc Cancel", "F10 Exit"]);
    } else {
        keys.push("F2 Save");
        actions.collection_hints(&mut keys);
        keys.push("F10 Exit");
    }
    selection::prioritize_escape(&keys.join("  ·  ")).into_owned()
}

fn rule_details(rule: &CommandRule) -> Vec<(String, String)> {
    vec![
        ("Agents".into(), agents_label(rule.agents.as_deref())),
        ("Command".into(), rule.command.clone()),
        ("Decision".into(), decision_label(rule.decision).into()),
        (
            "Justification".into(),
            rule.justification.clone().unwrap_or_default(),
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn render_resource_table<const N: usize>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    headers: [&str; N],
    rows: &[[String; N]],
    selected_row: usize,
    focused: bool,
    details: &[(String, String)],
    selected_field: Option<usize>,
    error: Option<&str>,
    command: Option<(&str, &mut CommandInput)>,
) {
    let width = usize::from(area.width.saturating_sub(2));
    let fields = command
        .is_none()
        .then(|| DetailFields::new(details, width, true, error));
    let detail_height = if let Some((_, input)) = &command {
        input.height(area).max(7)
    } else {
        fields.as_ref().map_or(0, DetailFields::height)
    }
    .min(area.height.saturating_sub(6));
    let [table_area, _, detail_area] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(detail_height),
        ])
        .areas(area);
    tui::config_scrolling_grid_table(
        frame,
        table_area,
        title,
        headers,
        rows,
        selected_row,
        focused,
        if focused { tui::TEAL } else { tui::LINE },
    );
    if detail_area.height >= 2 {
        if let Some((label, input)) = command {
            input.render(frame, detail_area, label);
        } else if let Some(fields) = fields {
            fields.render(frame, detail_area, "Details", selected_field);
        }
    }
}

fn render_rules(
    frame: &mut Frame<'_>,
    area: Rect,
    file: &ProfileFile,
    row: usize,
    focused: bool,
    editor: Option<(&mut CommandRuleEditor, Option<usize>)>,
) {
    let mut table = file
        .command_rules
        .iter()
        .map(|rule| {
            [
                agents_label(rule.agents.as_deref()),
                rule.command.clone(),
                decision_label(rule.decision).into(),
                rule.justification.clone().unwrap_or_default(),
            ]
        })
        .collect::<Vec<_>>();
    let (selected, details, field, error, command) = if let Some((editor, index)) = editor {
        let selected = index.unwrap_or(table.len());
        if selected == table.len() {
            table.push(editor.marketplace_table_row());
        } else {
            table[selected] = editor.marketplace_table_row();
        }
        let (details, field, error) = editor.marketplace_details();
        let error = error.map(str::to_owned);
        let command = editor.command_input().map(|input| ("Command", input));
        (selected, details, field, error, command)
    } else {
        (
            row,
            file.command_rules
                .get(row)
                .map(rule_details)
                .unwrap_or_default(),
            None,
            None,
            None,
        )
    };
    render_resource_table(
        frame,
        area,
        "Command Rules",
        ["Agents", "Command", "Decision", "Justification"],
        &table,
        selected,
        focused,
        &details,
        field,
        error.as_deref(),
        command,
    );
}

fn render_hooks(
    frame: &mut Frame<'_>,
    area: Rect,
    file: &ProfileFile,
    row: usize,
    focused: bool,
    editor: Option<&mut HookEditor>,
) {
    let mut hooks: Vec<_> = (0..hook_indices(file).len())
        .filter_map(|i| hook_at(file, i).map(|(_, hook)| hook))
        .collect();
    let selected = if let Some(editor) = editor.as_deref() {
        let index = if editor.hook.is_ai() {
            editor.index.unwrap_or(file.ai_hooks.len())
        } else {
            file.ai_hooks.len() + editor.index.unwrap_or(file.git_hooks.len())
        };
        if editor.index.is_some() {
            hooks[index] = match &editor.hook {
                Hook::Ai(h) => Hook::Ai(h.clone()),
                Hook::Git(h) => Hook::Git(h.clone()),
            };
        } else {
            let hook = match &editor.hook {
                Hook::Ai(h) => Hook::Ai(h.clone()),
                Hook::Git(h) => Hook::Git(h.clone()),
            };
            hooks.insert(index, hook);
        }
        index
    } else {
        row
    };
    let ai_count = hooks.iter().take_while(|hook| hook.is_ai()).count();
    let separated = ai_count > 0 && ai_count < hooks.len();
    let mut table = hooks.iter().map(Hook::table_row).collect::<Vec<_>>();
    if separated {
        table.insert(ai_count, std::array::from_fn(|_| String::new()));
    }
    let display_row = selected + usize::from(separated && selected >= ai_count);
    let (details, field) = if let Some(editor) = editor.as_deref() {
        let (details, field) = editor.details();
        (details, field)
    } else {
        (
            hooks
                .get(selected)
                .map(Hook::detail_rows)
                .unwrap_or_default(),
            None,
        )
    };
    let error = editor.as_deref().and_then(|e| e.error.clone());
    let command = editor.and_then(HookEditor::command_input);
    render_resource_table(
        frame,
        area,
        "Hooks",
        ["Type", "Event", "ID", "Matcher"],
        &table,
        display_row,
        focused,
        &details,
        field,
        error.as_deref(),
        command,
    );
}

fn render(
    frame: &mut Frame<'_>,
    draft: &MarketplaceDraft,
    nav: &Navigation,
    mode: &mut Mode,
    root: &str,
    status: &str,
    offset: &mut usize,
) {
    let keys = legend(nav, draft, mode);
    let status = match mode {
        Mode::Document(_, _, _, error) if !error.is_empty() => error.as_str(),
        _ => status,
    };
    let body = tui::config_shell(
        frame,
        "config",
        &keys,
        "Marketplace configuration",
        &draft.catalog.id,
        status,
    );
    let content = tui::config_tabs(frame, body, &TABS, nav.tab);
    let [left, right] = tui::config_navigation_columns(content);
    let (tree, selected) = nav.tree(draft);
    tui::config_tree_list(
        frame,
        left,
        if nav.tab == 0 {
            "Marketplace Settings"
        } else {
            "Profiles"
        },
        &tree,
        selected,
        nav.focus <= 1 && !mode.editing(),
        if nav.focus <= 1 && !mode.editing() {
            tui::TEAL
        } else {
            tui::LINE
        },
    );
    let node = nav.node(draft);
    if let Mode::Mcp(_, editor) = mode {
        editor.render(frame, right);
        return;
    }
    match &mut *mode {
        Mode::Browser(browser) => {
            let (entries, _, _) = browser.entries();
            tui::config_browser(
                frame,
                right,
                &browser.relative(),
                &entries,
                browser.selected.min(entries.len().saturating_sub(1)),
                true,
                tui::TEAL,
            );
            return;
        }
        Mode::Document(
            DocumentTarget::Description(i) | DocumentTarget::Instructions(i),
            filename,
            editor,
            _,
        ) => {
            let [info, _, preview] = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(9),
                    Constraint::Length(1),
                    Constraint::Min(1),
                ])
                .areas(right);
            render_fields(
                frame,
                info,
                "Information",
                &rows(Node::Information(*i), draft),
                nav.row,
                false,
                None,
            );
            render_text_panel(frame, preview, filename, "", offset, Some(editor));
            return;
        }
        Mode::Document(DocumentTarget::Agent(i, a, _), filename, editor, _) => {
            let preview = render_agent_details(frame, right, draft, nav, *i, *a, false);
            render_text_panel(frame, preview, filename, "", offset, Some(editor));
            return;
        }
        Mode::Rule(i, index, editor) => {
            render_rules(
                frame,
                right,
                &draft.profiles[*i].file,
                nav.row,
                true,
                Some((editor, *index)),
            );
            return;
        }
        Mode::Hook(editor) => {
            render_hooks(
                frame,
                right,
                &draft.profiles[editor.profile].file,
                nav.row,
                true,
                Some(editor),
            );
            return;
        }
        _ => {}
    }
    let Some(node) = node else {
        if let Mode::Text(target, input) = mode {
            let [list, _, edit] = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Fill(1),
                    Constraint::Length(1),
                    Constraint::Length(9),
                ])
                .areas(right);
            let message = if draft.profiles.is_empty() {
                "No profiles."
            } else {
                "Add a new profile."
            };
            tui::config_text(frame, list, "Profiles", &[message.into()], tui::LINE);
            let value = tui::config_panel_body(frame, edit, target.label(), tui::TEAL);
            render_input(frame, value, input);
        } else {
            tui::config_text(
                frame,
                right,
                "Profiles",
                &["Press Enter to add a profile.".into()],
                tui::TEAL,
            );
        }
        return;
    };
    match node {
        Node::Rules(i) => {
            render_rules(
                frame,
                right,
                &draft.profiles[i].file,
                nav.row,
                nav.focus == 2,
                None,
            );
            return;
        }
        Node::Hooks(i) => {
            if let Mode::HookType(_, selected) = mode {
                let [table, _, chooser] = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Fill(1),
                        Constraint::Length(1),
                        Constraint::Length(7),
                    ])
                    .areas(right);
                let file = &draft.profiles[i].file;
                let mut hooks = (0..hook_indices(file).len())
                    .filter_map(|index| hook_at(file, index).map(|(_, hook)| hook))
                    .collect::<Vec<_>>();
                let ai_count = file.ai_hooks.len();
                let separated = ai_count > 0 && ai_count < hooks.len();
                let mut table_rows = hooks
                    .drain(..)
                    .map(|hook| hook.table_row())
                    .collect::<Vec<_>>();
                if separated {
                    table_rows.insert(ai_count, std::array::from_fn(|_| String::new()));
                }
                let selected_row = nav.row + usize::from(separated && nav.row >= ai_count);
                tui::config_scrolling_grid_table(
                    frame,
                    table,
                    "Hooks",
                    ["Type", "Event", "ID", "Matcher"],
                    &table_rows,
                    selected_row,
                    false,
                    tui::LINE,
                );
                tui::config_list(
                    frame,
                    chooser,
                    "Hook type",
                    &["AI".into(), "GIT".into()],
                    *selected,
                    true,
                    tui::TEAL,
                );
            } else {
                render_hooks(
                    frame,
                    right,
                    &draft.profiles[i].file,
                    nav.row,
                    nav.focus == 2,
                    None,
                );
            }
            return;
        }
        _ => {}
    }
    if let Node::Profile(i) = node {
        if let Mode::Text(target, input) = mode {
            let [summary, _, edit] = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Fill(1),
                    Constraint::Length(1),
                    Constraint::Length(9),
                ])
                .areas(right);
            tui::config_text(
                frame,
                summary,
                "Profile",
                &profile_summary(draft, i),
                tui::LINE,
            );
            let value = tui::config_panel_body(frame, edit, target.label(), tui::TEAL);
            render_input(frame, value, input);
        } else {
            tui::config_text(
                frame,
                right,
                "Profile",
                &profile_summary(draft, i),
                tui::LINE,
            );
        }
        return;
    }
    if let Node::Path(i) = node {
        let relative = relative_path(draft, i);
        let base = Path::new(root).join(".agentenv");
        let resolved = if relative == Path::new(".") {
            base
        } else {
            base.join(&relative)
        };
        tui::config_path_settings(
            frame,
            right,
            &portable_path(&relative),
            &resolved.display().to_string(),
        );
        return;
    }
    let data = rows(node, draft);
    let row = nav.row.min(data.len().saturating_sub(1));
    if let Node::Agent(i, a) = node {
        let preview = render_agent_details(
            frame,
            right,
            draft,
            nav,
            i,
            a,
            nav.focus == 2 && !mode.editing(),
        );
        let (_, settings) = agent_filenames(AGENTS[a]).expect("supported agent");
        let text = draft.profiles[i]
            .agents
            .get(AGENTS[a])
            .and_then(|files| files.settings.as_deref())
            .unwrap_or_default();
        let name = settings;
        render_text_panel(frame, preview, name, text, offset, None);
        if let Mode::Deactivate(_, _, selected) = mode {
            let options = vec!["Remove files on save".into(), "Cancel".into()];
            tui::config_list(
                frame,
                preview,
                "Confirm deactivation",
                &options,
                *selected,
                true,
                tui::TEAL,
            );
        }
        return;
    }
    if let Node::Mcp(i) = node {
        let servers = &draft.profiles[i].file.mcp_servers;
        let table: Vec<_> = servers
            .iter()
            .map(|server| {
                [
                    server.id.clone(),
                    format!("{:?}", server.transport).to_lowercase(),
                    server
                        .command
                        .clone()
                        .or_else(|| server.url.clone())
                        .unwrap_or_default(),
                ]
            })
            .collect();
        let details = servers
            .get(row)
            .map(|server| server.details())
            .unwrap_or_default();
        render_resource_table(
            frame,
            right,
            "MCP Servers",
            ["ID", "Type", "Information"],
            &table,
            row,
            nav.focus == 2,
            &details,
            None,
            None,
            None,
        );
        return;
    }
    if matches!(node, Node::Catalog | Node::Information(_)) {
        match mode {
            Mode::Activation(_, selected) => tui::config_list(
                frame,
                right,
                "Activation",
                &["forced".into(), "optional".into()],
                *selected,
                true,
                tui::TEAL,
            ),
            Mode::Text(_, input) => {
                render_fields(frame, right, "Information", &data, row, true, Some(input))
            }
            _ => render_fields(
                frame,
                right,
                "Information",
                &data,
                row,
                nav.focus == 2,
                None,
            ),
        }
        return;
    }
    let constraints = [
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(9),
    ];
    let [top, _, bottom] = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .areas(right);
    let mut display = aligned_rows(&data);
    let display_row = if let Node::Hooks(i) = node {
        let file = &draft.profiles[i].file;
        if !file.ai_hooks.is_empty() && !file.git_hooks.is_empty() {
            display.insert(file.ai_hooks.len(), String::new());
            row + usize::from(row >= file.ai_hooks.len())
        } else {
            row
        }
    } else {
        row
    };
    let active = nav.focus == 2 && !mode.editing();
    tui::config_list(
        frame,
        top,
        title(node),
        &display,
        display_row,
        active,
        if active { tui::TEAL } else { tui::LINE },
    );
    match mode {
        Mode::Text(target, input) => {
            let value = tui::config_panel_body(frame, bottom, target.label(), tui::TEAL);
            render_input(frame, value, input);
        }
        Mode::Activation(_, selected) => {
            tui::config_list(
                frame,
                bottom,
                "Activation",
                &["forced".into(), "optional".into()],
                *selected,
                true,
                tui::TEAL,
            );
        }
        Mode::HookType(_, selected) => tui::config_list(
            frame,
            bottom,
            "Hook type",
            &["AI".into(), "GIT".into()],
            *selected,
            true,
            tui::TEAL,
        ),
        _ => {
            let details = match node {
                Node::Rules(i) => draft.profiles[i]
                    .file
                    .command_rules
                    .get(row)
                    .map(|rule| {
                        vec![
                            ("Command".into(), rule.command.clone()),
                            ("Decision".into(), decision_label(rule.decision).into()),
                            ("Agents".into(), agents_label(rule.agents.as_deref())),
                            (
                                "Justification".into(),
                                rule.justification.clone().unwrap_or_default(),
                            ),
                        ]
                    })
                    .unwrap_or_default(),
                Node::Hooks(i) => hook_at(&draft.profiles[i].file, row)
                    .map(|(_, hook)| hook.rows())
                    .unwrap_or_default(),
                _ => data
                    .get(row)
                    .map(|(key, value)| vec![(key.clone(), value.clone())])
                    .unwrap_or_default(),
            };
            tui::config_detail_table(
                frame,
                bottom,
                if matches!(node, Node::Rules(_) | Node::Hooks(_)) {
                    "Details"
                } else {
                    "Value"
                },
                &details,
            );
        }
    }
}

fn begin_edit(nav: &mut Navigation, draft: &MarketplaceDraft) -> Mode {
    let Some(node) = nav.node(draft) else {
        return Mode::View;
    };
    if let (1, Node::Path(i)) = (nav.focus, node) {
        return Mode::Browser(PathBrowser::new(draft, i));
    }
    if nav.focus < 2 {
        nav.enter(draft);
        return Mode::View;
    }
    let row = nav.row;
    let data = rows(node, draft);
    let value = |row: usize| data.get(row).map_or("", |(_, value)| value.as_str());
    match node {
        Node::Catalog => match row {
            0 => Mode::Text(TextTarget::CatalogId, TextBuffer::new(value(row))),
            1 => Mode::Text(TextTarget::CatalogName, TextBuffer::new(value(row))),
            _ => Mode::View,
        },
        Node::Path(i) => Mode::Browser(PathBrowser::new(draft, i)),
        Node::Information(i) => match row {
            0 => Mode::Text(TextTarget::ProfileId(i), TextBuffer::new(value(row))),
            1 => Mode::Text(TextTarget::ProfileName(i), TextBuffer::new(value(row))),
            2 => Mode::Document(
                DocumentTarget::Description(i),
                "Description",
                TextEditor::new(&draft.profiles[i].file.description),
                String::new(),
            ),
            3 => Mode::Text(TextTarget::Tags(i), TextBuffer::new(value(row))),
            4 => Mode::Activation(
                i,
                usize::from(draft.profiles[i].file.activation == Activation::Optional),
            ),
            5 => Mode::Document(
                DocumentTarget::Instructions(i),
                "instructions.md",
                TextEditor::new_wrapped(
                    draft.profiles[i]
                        .instructions
                        .as_deref()
                        .unwrap_or_default(),
                ),
                String::new(),
            ),
            _ => Mode::View,
        },
        Node::Agent(i, a) => {
            let files = draft.profiles[i].agents.get(AGENTS[a]);
            match nav.row {
                0 => Mode::Deactivate(i, a, 0), // Inactive agents are enabled by the caller.
                1 => {
                    let settings = true;
                    let (instructions, native) =
                        agent_filenames(AGENTS[a]).expect("supported agent");
                    let text = if settings {
                        files.and_then(|f| f.settings.as_deref())
                    } else {
                        files.and_then(|f| f.instructions.as_deref())
                    }
                    .unwrap_or(if settings && a == 1 { "{}\n" } else { "" });
                    Mode::Document(
                        DocumentTarget::Agent(i, a, settings),
                        if settings { native } else { instructions },
                        TextEditor::new(text),
                        String::new(),
                    )
                }
                _ => Mode::View,
            }
        }
        Node::Mcp(i) => draft.profiles[i]
            .file
            .mcp_servers
            .get(row)
            .cloned()
            .map_or(Mode::View, |server| {
                Mode::Mcp(i, McpEditor::new(Some(row), Some(server), false))
            }),
        Node::Rules(i) => {
            if let Some(rule) = draft.profiles[i].file.command_rules.get(row) {
                Mode::Rule(
                    i,
                    Some(row),
                    CommandRuleEditor::marketplace(Some(row), Some(rule.clone())),
                )
            } else {
                Mode::View
            }
        }
        Node::Hooks(i) => {
            hook_at(&draft.profiles[i].file, row).map_or(Mode::View, |(index, hook)| {
                let index = match index {
                    HookIndex::Ai(i) | HookIndex::Git(i) => i,
                };
                Mode::Hook(HookEditor::new(i, Some(index), hook))
            })
        }
        _ => Mode::View,
    }
}

fn default_agent_files(agent: usize) -> ProfileAgentFiles {
    ProfileAgentFiles {
        instructions: None,
        settings: Some(if agent == 0 {
            String::new()
        } else {
            "{}\n".into()
        }),
    }
}

fn activate_agent(draft: &mut MarketplaceDraft, profile: usize, agent: usize) {
    draft.profiles[profile]
        .agents
        .insert(AGENTS[agent].into(), default_agent_files(agent));
}

fn add_mode(nav: &Navigation, draft: &MarketplaceDraft) -> Mode {
    if nav.tab == 1 && nav.focus == 0 {
        return Mode::Text(TextTarget::NewProfile, TextBuffer::default());
    }
    match nav.node(draft) {
        Some(Node::Rules(i)) => Mode::Rule(i, None, CommandRuleEditor::marketplace(None, None)),
        Some(Node::Mcp(i)) => Mode::Mcp(i, McpEditor::new(None, None, false)),
        Some(Node::Hooks(i)) => Mode::HookType(i, 0),
        _ => Mode::View,
    }
}

fn remove_entry(tui: &mut Tui, nav: &mut Navigation, draft: &mut MarketplaceDraft) -> Result<()> {
    match nav.node(draft) {
        Some(Node::Profile(i)) if nav.focus == 0 => {
            if tui.confirm(
                "Profiles",
                "Remove this catalog entry? Its files will be kept.",
                &["Remove entry", "Cancel"],
            )? == Some(0)
            {
                draft.remove_profile(i);
                nav.profile = i.min(draft.profiles.len().saturating_sub(1));
            }
        }
        Some(node @ (Node::Rules(i) | Node::Hooks(i) | Node::Mcp(i))) if nav.focus == 2 => {
            let len = rows(node, draft).len();
            if nav.row < len
                && tui.confirm(title(node), "Remove this entry?", &["Remove", "Cancel"])? == Some(0)
            {
                let file = &mut draft.profiles[i].file;
                match node {
                    Node::Mcp(_) => {
                        file.mcp_servers.remove(nav.row);
                    }
                    Node::Rules(_) => {
                        file.command_rules.remove(nav.row);
                    }
                    Node::Hooks(_) => match hook_indices(file)[nav.row] {
                        HookIndex::Ai(index) => {
                            file.ai_hooks.remove(index);
                        }
                        HookIndex::Git(index) => {
                            file.git_hooks.remove(index);
                        }
                    },
                    _ => unreachable!(),
                }
                nav.row = nav.row.min(len.saturating_sub(2));
            }
        }
        _ => {}
    }
    Ok(())
}

fn reorder(nav: &mut Navigation, draft: &mut MarketplaceDraft, down: bool) {
    let step = |index: usize, count: usize| {
        if down {
            (index + 1).min(count.saturating_sub(1))
        } else {
            index.saturating_sub(1)
        }
    };
    match (nav.focus, nav.node(draft)) {
        (0, Some(Node::Profile(_))) => {
            let next = step(nav.profile, draft.profiles.len());
            draft.move_profile(nav.profile, next);
            nav.profile = next;
        }
        (2, Some(Node::Rules(i))) => {
            let rules = &mut draft.profiles[i].file.command_rules;
            if nav.row < rules.len() {
                let next = step(nav.row, rules.len());
                rules.swap(nav.row, next);
                nav.row = next;
            }
        }
        (2, Some(Node::Mcp(i))) => {
            let servers = &mut draft.profiles[i].file.mcp_servers;
            if nav.row < servers.len() {
                let next = step(nav.row, servers.len());
                servers.swap(nav.row, next);
                nav.row = next;
            }
        }
        (2, Some(Node::Hooks(i))) => {
            let file = &mut draft.profiles[i].file;
            match hook_indices(file).get(nav.row).copied() {
                Some(HookIndex::Ai(index)) => {
                    let next = step(index, file.ai_hooks.len());
                    file.ai_hooks.swap(index, next);
                    nav.row = next;
                }
                Some(HookIndex::Git(index)) => {
                    let next = step(index, file.git_hooks.len());
                    file.git_hooks.swap(index, next);
                    nav.row = file.ai_hooks.len() + next;
                }
                None => {}
            }
        }
        _ => {}
    }
}

fn edit_key(
    mode: Mode,
    input: Input,
    draft: &mut MarketplaceDraft,
    nav: &mut Navigation,
    status: &mut String,
) -> Result<Mode> {
    let code = match &input {
        Input::Key(key) => Some(key.code),
        Input::Paste(_) => None,
    };
    Ok(match mode {
        Mode::Mcp(i, mut editor) => match input {
            Input::Paste(text) => {
                editor.paste(&text);
                Mode::Mcp(i, editor)
            }
            Input::Key(key)
                if matches!(key.code, KeyCode::F(2) | KeyCode::F(10)) || !editor.key(key) =>
            {
                match editor.finish() {
                    Ok(server) => {
                        let servers = &mut draft.profiles[i].file.mcp_servers;
                        if servers.iter().enumerate().any(|(index, entry)| {
                            Some(index) != editor.index && entry.id == server.id
                        }) {
                            editor.set_error("MCP server id already exists".into());
                            Mode::Mcp(i, editor)
                        } else {
                            let index = editor.index.unwrap_or(servers.len());
                            if index < servers.len() {
                                servers[index] = server;
                            } else {
                                servers.push(server);
                            }
                            nav.row = index;
                            Mode::View
                        }
                    }
                    Err(error) => {
                        editor.set_error(error);
                        Mode::Mcp(i, editor)
                    }
                }
            }
            Input::Key(_) => Mode::Mcp(i, editor),
        },
        Mode::Browser(mut browser) => {
            if browser.key(input, draft, status) {
                Mode::View
            } else {
                Mode::Browser(browser)
            }
        }
        Mode::HookType(i, mut selected) => {
            match selection::choice(code.unwrap_or(KeyCode::Null), &mut selected, 2) {
                ChoiceAction::Cancel => Mode::View,
                action if matches!(action, ChoiceAction::Accept) || code == Some(KeyCode::F(2)) => {
                    Mode::Hook(HookEditor::new(i, None, Hook::new(selected == 0)))
                }
                _ => Mode::HookType(i, selected),
            }
        }
        Mode::Text(target, mut text) => match code {
            Some(KeyCode::Esc) => Mode::View,
            Some(KeyCode::Enter | KeyCode::F(2)) => match target.apply(text.value(), draft, nav) {
                Ok(()) => Mode::View,
                Err(error) => {
                    *status = error.message;
                    Mode::Text(target, text)
                }
            },
            _ => {
                text.input(input);
                Mode::Text(target, text)
            }
        },
        Mode::Document(target, name, mut editor, mut error) => match code {
            Some(KeyCode::Esc) if target.creates_agent(draft) => Mode::View,
            Some(KeyCode::Esc | KeyCode::F(2)) => {
                match target.apply(editor.text(), draft, code == Some(KeyCode::F(2))) {
                    Ok(()) => Mode::View,
                    Err(e) => {
                        error = e.message;
                        *status = error.clone();
                        Mode::Document(target, name, editor, error)
                    }
                }
            }
            _ => {
                error.clear();
                match input {
                    Input::Paste(text) => editor.paste(&text),
                    Input::Key(key) => editor.key(key),
                }
                Mode::Document(target, name, editor, error)
            }
        },
        Mode::Activation(i, mut selected) => {
            match selection::choice(code.unwrap_or(KeyCode::Null), &mut selected, 2) {
                ChoiceAction::Cancel => Mode::View,
                action if matches!(action, ChoiceAction::Accept) || code == Some(KeyCode::F(2)) => {
                    draft.profiles[i].file.activation = if selected == 0 {
                        Activation::Forced
                    } else {
                        Activation::Optional
                    };
                    Mode::View
                }
                _ => Mode::Activation(i, selected),
            }
        }
        Mode::Deactivate(i, a, mut selected) => {
            match selection::choice(code.unwrap_or(KeyCode::Null), &mut selected, 2) {
                ChoiceAction::Cancel => Mode::View,
                action if matches!(action, ChoiceAction::Accept) || code == Some(KeyCode::F(2)) => {
                    if selected == 0 {
                        draft.profiles[i].agents.remove(AGENTS[a]);
                    }
                    Mode::View
                }
                _ => Mode::Deactivate(i, a, selected),
            }
        }
        Mode::Rule(i, index, mut editor) => {
            let action = match input {
                Input::Paste(text) => {
                    editor.paste(&text);
                    EditorAction::Stay
                }
                Input::Key(key) if key.code == KeyCode::F(2) => EditorAction::Save,
                Input::Key(key) => editor.key(key),
            };
            match action {
                EditorAction::Cancel => Mode::View,
                EditorAction::Stay => Mode::Rule(i, index, editor),
                EditorAction::Save => match editor.finish() {
                    Ok(rule) => {
                        let rules = &mut draft.profiles[i].file.command_rules;
                        if let Some(index) = index {
                            rules[index] = rule;
                            nav.row = index;
                        } else {
                            rules.push(rule);
                            nav.row = rules.len() - 1;
                        }
                        nav.focus = 2;
                        Mode::View
                    }
                    Err(error) => {
                        editor.set_error(error);
                        Mode::Rule(i, index, editor)
                    }
                },
            }
        }
        Mode::Hook(mut editor) => {
            if editor.input.is_some() && code != Some(KeyCode::F(2)) {
                editor.input_key(input);
                Mode::Hook(editor)
            } else if code == Some(KeyCode::Esc) {
                Mode::View
            } else if code == Some(KeyCode::F(2))
                || (matches!(code, Some(KeyCode::Enter | KeyCode::Right))
                    && editor.row == editor.hook.rows().len())
            {
                if editor.input.is_some() {
                    editor.input_key(Input::Key(crossterm::event::KeyEvent::new(
                        KeyCode::Enter,
                        KeyModifiers::NONE,
                    )));
                }
                match editor.valid(draft) {
                    Ok(()) => {
                        let file = &mut draft.profiles[editor.profile].file;
                        editor.hook.apply(file, editor.index);
                        nav.row = match editor.hook {
                            Hook::Ai(_) => editor.index.unwrap_or(file.ai_hooks.len() - 1),
                            Hook::Git(_) => {
                                file.ai_hooks.len()
                                    + editor.index.unwrap_or(file.git_hooks.len() - 1)
                            }
                        };
                        nav.focus = 2;
                        Mode::View
                    }
                    Err(error) => {
                        editor.error = Some(error);
                        Mode::Hook(editor)
                    }
                }
            } else {
                match code {
                    Some(KeyCode::Up) => editor.move_field(false),
                    Some(KeyCode::Down) => editor.move_field(true),
                    Some(KeyCode::Enter | KeyCode::Right) => editor.begin(),
                    _ => {}
                }
                Mode::Hook(editor)
            }
        }
        Mode::View => Mode::View,
    })
}

fn save(tui: &mut Tui, draft: &mut MarketplaceDraft, nav: &Navigation) -> Result<bool> {
    if draft.id_warnings()
        && tui.confirm(
            "Marketplace",
            "An existing ID changed. Project references may need updating. Save?",
            &["Save", "Continue editing"],
        )? != Some(0)
    {
        return Ok(false);
    }
    match draft.save_and_reload() {
        Ok(()) => Ok(true),
        Err(error) => {
            tui.validation_error(
                &error,
                &TABS,
                nav.tab,
                "Marketplace configuration",
                &draft.catalog.id,
            )?;
            Ok(false)
        }
    }
}

fn finish_for_exit(
    mode: Mode,
    draft: &mut MarketplaceDraft,
    nav: &mut Navigation,
    status: &mut String,
) -> Result<Mode> {
    let mode = match mode {
        Mode::Browser(_) | Mode::HookType(_, _) | Mode::Deactivate(_, _, _) => {
            return Ok(Mode::View)
        }
        Mode::Hook(mut editor) => {
            if editor.input.is_some() {
                editor.input_key(Input::Key(crossterm::event::KeyEvent::new(
                    KeyCode::Enter,
                    KeyModifiers::NONE,
                )));
            }
            Mode::Hook(editor)
        }
        mode => mode,
    };
    edit_key(
        mode,
        Input::Key(crossterm::event::KeyEvent::new(
            KeyCode::F(2),
            KeyModifiers::NONE,
        )),
        draft,
        nav,
        status,
    )
}

pub fn run(root: &Path) -> Result<()> {
    let mut draft = MarketplaceDraft::load(root)?;
    let mut tui = Tui::new()?;
    tui.bracketed_paste(true)?;
    let root = crate::config::canonical(root)?.display().to_string();
    let mut nav = Navigation::default();
    let mut mode = Mode::View;
    let mut status = "Editing".to_owned();
    let mut offset = 0;
    loop {
        tui.draw(|frame| render(frame, &draft, &nav, &mut mode, &root, &status, &mut offset))?;
        let input = tui.input()?;
        if matches!(&input, Input::Key(key) if key.code == KeyCode::F(10)
            || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)))
        {
            status = "Editing".into();
            let current = std::mem::replace(&mut mode, Mode::View);
            mode = finish_for_exit(current, &mut draft, &mut nav, &mut status)?;
            let choice = tui.confirm_config_exit(
                &TABS,
                nav.tab,
                &["Save & Exit", "Exit without Saving", "Continue Editing"],
                "Marketplace configuration",
                &draft.catalog.id,
                &status,
            )?;
            match choice {
                Some(0) if !mode.editing() => {
                    if save(&mut tui, &mut draft, &nav)? {
                        return Ok(());
                    }
                }
                Some(1) => return Ok(()),
                _ => {}
            }
            continue;
        }
        if mode.editing() {
            status = "Editing".into();
            let current = std::mem::replace(&mut mode, Mode::View);
            let was_document = matches!(current, Mode::Document(..));
            mode = edit_key(current, input, &mut draft, &mut nav, &mut status)?;
            if was_document && matches!(mode, Mode::View) {
                offset = 0;
            }
            continue;
        }
        let Input::Key(key) = input else { continue };
        status = "Editing".into();
        let node = nav.node(&draft);
        let actions = available_actions(&nav, &draft, &mode);
        let code = selection::collection_shortcut(key).code;
        match code {
            KeyCode::F(2) => {
                if save(&mut tui, &mut draft, &nav)? {
                    status = "Saved".into();
                }
            }
            KeyCode::Tab | KeyCode::BackTab => {
                nav = Navigation {
                    tab: 1 - nav.tab,
                    ..Navigation::default()
                };
                offset = 0;
            }
            KeyCode::Up | KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
                if key.code == KeyCode::Up {
                    offset = offset.saturating_sub(1);
                } else {
                    offset = offset.saturating_add(1);
                }
            }
            KeyCode::F(5) | KeyCode::F(6) if actions.reorder => {
                reorder(&mut nav, &mut draft, code == KeyCode::F(6))
            }
            KeyCode::F(7) if actions.add => {
                if nav.tab == 1 && nav.focus == 0 {
                    nav.profile = draft.profiles.len();
                }
                mode = add_mode(&nav, &draft);
            }
            KeyCode::F(8) if actions.delete => remove_entry(&mut tui, &mut nav, &mut draft)?,
            KeyCode::Up | KeyCode::Down => {
                nav.move_row(key.code == KeyCode::Down, &draft);
                offset = 0;
            }
            KeyCode::Left | KeyCode::Esc => {
                nav.back();
                offset = 0;
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => {
                if key.code == KeyCode::Char(' ') && !actions.toggle {
                    continue;
                }
                if nav.focus == 0 {
                    if nav.tab == 1 && nav.profile == draft.profiles.len() {
                        mode = add_mode(&nav, &draft);
                    } else {
                        nav.enter(&draft);
                    }
                } else {
                    if nav.focus == 2 {
                        if let Some(Node::Agent(i, a)) = node {
                            if relative_path(&draft, i) == Path::new(".") {
                                status = "Profiles with agents need a subdirectory".into();
                                continue;
                            }
                            if nav.row == 0 && !draft.profiles[i].agents.contains_key(AGENTS[a]) {
                                activate_agent(&mut draft, i, a);
                                continue;
                            }
                        }
                    }
                    mode = begin_edit(&mut nav, &draft);
                }
                offset = 0;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEvent;
    use ratatui::{backend::TestBackend, Terminal};
    use std::fs;

    fn fixture() -> (tempfile::TempDir, MarketplaceDraft) {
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
        (root, draft)
    }

    fn key(code: KeyCode) -> Input {
        Input::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn screen(draft: &MarketplaceDraft, nav: &Navigation, mode: &mut Mode) -> String {
        let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
        terminal
            .draw(|frame| render(frame, draft, nav, mode, "test", "Editing", &mut 0))
            .unwrap();
        let buffer = terminal.backend().buffer();
        (7..31)
            .map(|y| {
                (0..40)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .replace('▸', " ")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn right_pane(draft: &MarketplaceDraft, nav: &Navigation, mode: &mut Mode) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
        terminal
            .draw(|frame| render(frame, draft, nav, mode, "test", "Editing", &mut 0))
            .unwrap();
        let buffer = terminal.backend().buffer();
        (7..36)
            .map(|y| (44..139).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn command_rules_show_ordered_columns_and_open_a_wrapped_command_editor() {
        use crate::command_rules::Decision;
        let (_root, mut draft) = fixture();
        draft.profiles[0].file.command_rules.push(CommandRule {
            command: "git status".into(),
            decision: Decision::Ask,
            agents: Some(vec!["codex".into()]),
            justification: Some("Review first".into()),
        });
        let mut nav = Navigation {
            tab: 1,
            focus: 2,
            field: 3,
            ..Navigation::default()
        };
        let pane = right_pane(&draft, &nav, &mut Mode::View);
        let header = pane
            .iter()
            .find(|line| line.contains("Agents") && line.contains("Command"))
            .unwrap();
        assert!(header.find("Agents") < header.find("Command"));
        assert!(header.find("Command") < header.find("Decision"));
        assert!(header.find("Decision") < header.find("Justification"));
        let details = pane
            .iter()
            .skip_while(|line| !line.contains("DETAILS"))
            .collect::<Vec<_>>();
        assert!(details[2].contains("Agents"));
        assert!(details[3].contains("Command"));
        assert!(details[4].contains("Decision"));
        assert!(details[5].contains("Justification"));

        let mut status = String::new();
        let mut mode = begin_edit(&mut nav, &draft);
        mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        mode = edit_key(
            mode,
            Input::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        let command = format!("git {}\n--short", "status ".repeat(30).trim_end());
        mode = edit_key(
            mode,
            Input::Paste(command.clone()),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        let pane = right_pane(&draft, &nav, &mut mode).join("\n");
        assert!(pane.contains("COMMAND RULES"));
        assert!(pane.contains("EDIT COMMAND"));
        assert!(
            pane.lines()
                .filter(|line| line.contains("status status"))
                .count()
                > 1
        );
        assert!(pane.matches("status").count() > 5);
        mode = edit_key(mode, key(KeyCode::F(2)), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!(
            draft.profiles[0].file.command_rules[0].command,
            command.replace('\n', " ")
        );
    }

    #[test]
    fn hooks_show_ordered_columns_scroll_and_open_both_wrapped_command_editors() {
        let (_root, mut draft) = fixture();
        for i in 0..30 {
            let Hook::Ai(mut hook) = Hook::new(true) else {
                unreachable!()
            };
            hook.id = format!("hook-{i:02}");
            hook.command = "echo test".into();
            draft.profiles[0].file.ai_hooks.push(hook);
        }
        let mut nav = Navigation {
            tab: 1,
            focus: 2,
            field: 4,
            row: 29,
            ..Navigation::default()
        };
        let pane = right_pane(&draft, &nav, &mut Mode::View);
        let header = pane
            .iter()
            .find(|line| line.contains("Type") && line.contains("Event"))
            .unwrap();
        assert!(header.find("Type") < header.find("Event"));
        assert!(header.find("Event") < header.find("ID"));
        assert!(header.find("ID") < header.find("Matcher"));
        assert!(pane.join("\n").contains("hook-29"));
        assert!(pane.join("\n").contains('↑'));
        let details = pane
            .iter()
            .skip_while(|line| !line.contains("DETAILS"))
            .collect::<Vec<_>>();
        assert!(details[2].contains("Type"));
        assert!(details[3].contains("Event"));
        assert!(details[4].contains("ID"));
        assert!(details[5].contains("Matcher"));
        assert!(details[7].contains("Command"));
        assert!(details[8].contains("Windows Command"));

        let mut mode = begin_edit(&mut nav, &draft);
        let mut status = String::new();
        for _ in 0..2 {
            mode = edit_key(mode, key(KeyCode::Down), &mut draft, &mut nav, &mut status).unwrap();
        }
        mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        let command_suffix = format!("\n{}", " --long".repeat(20).trim_start());
        mode = edit_key(
            mode,
            Input::Paste(command_suffix.clone()),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        let pane = right_pane(&draft, &nav, &mut mode).join("\n");
        assert!(pane.contains("HOOKS"));
        assert!(pane.contains("EDIT COMMAND"));
        assert!(pane.lines().filter(|line| line.contains("--long")).count() > 1);
        mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        mode = edit_key(mode, key(KeyCode::Down), &mut draft, &mut nav, &mut status).unwrap();
        mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        let windows_command = "echo windows\r\nargument ".repeat(15);
        mode = edit_key(
            mode,
            Input::Paste(windows_command.clone()),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        let pane = right_pane(&draft, &nav, &mut mode).join("\n");
        assert!(pane.contains("HOOKS"));
        assert!(pane.contains("EDIT WINDOWS COMMAND"));
        assert!(pane.lines().filter(|line| line.contains("windows")).count() > 1);
        mode = edit_key(mode, key(KeyCode::F(2)), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        let hook = &draft.profiles[0].file.ai_hooks[29];
        assert_eq!(
            hook.command,
            format!("echo test{}", command_suffix.replace('\n', " "))
        );
        assert_eq!(
            hook.command_windows,
            Some(windows_command.replace("\r\n", " "))
        );
    }

    #[test]
    fn legend_only_shows_available_actions_and_shortcuts() {
        use crate::command_rules::{CommandRule, Decision};
        let (_root, mut draft) = fixture();
        let mut nav = Navigation::default();
        let keys = legend(&nav, &draft, &Mode::View);
        assert!(!keys.contains("F7 Add"));
        assert!(!keys.contains("F8 Delete"));
        assert!(!keys.contains("Reorder"));

        nav.tab = 1;
        let keys = legend(&nav, &draft, &Mode::View);
        assert!(keys.contains("F7 Add"));
        assert!(keys.contains("F8 Delete"));
        assert!(!keys.contains("Reorder"));

        nav.focus = 2;
        nav.field = 2;
        let keys = legend(&nav, &draft, &Mode::View);
        assert!(keys.contains("Enter Select"));
        assert!(keys.contains("F7 Add"));
        assert!(!keys.contains("F8 Delete"));

        nav.field = 3;
        nav.agent = None;
        let keys = legend(&nav, &draft, &Mode::View);
        assert!(keys.contains("F7 Add"));
        assert!(!keys.contains("F8 Delete"));
        assert!(!keys.contains("Reorder"));
        for command in ["git status", "git diff"] {
            draft.profiles[0].file.command_rules.push(CommandRule {
                command: command.into(),
                decision: Decision::Ask,
                agents: None,
                justification: None,
            });
        }
        let keys = legend(&nav, &draft, &Mode::View);
        assert!(keys.contains("F5/F6 Reorder"));
        assert!(keys.contains("F8 Delete"));

        nav.field = 4;
        let Hook::Ai(ai) = Hook::new(true) else {
            unreachable!()
        };
        let Hook::Git(git) = Hook::new(false) else {
            unreachable!()
        };
        draft.profiles[0].file.ai_hooks.push(ai.clone());
        draft.profiles[0].file.git_hooks.push(git);
        assert!(!legend(&nav, &draft, &Mode::View).contains("Reorder"));
        draft.profiles[0].file.ai_hooks.push(ai);
        assert!(legend(&nav, &draft, &Mode::View).contains("Reorder"));
        nav.row = 2;
        assert!(!legend(&nav, &draft, &Mode::View).contains("Reorder"));
    }

    #[test]
    fn legend_shows_toggle_in_agent_selection_editors() {
        let (_root, draft) = fixture();
        let nav = Navigation {
            tab: 1,
            focus: 2,
            field: 4,
            ..Navigation::default()
        };
        let mut hook = HookEditor::new(0, None, Hook::new(true));
        hook.row = 5;
        hook.begin();
        let keys = legend(&nav, &draft, &Mode::Hook(hook));
        assert!(keys.contains("Enter Select  ·  Space Toggle"));
        assert!(!keys.contains("F7 Add"));

        let mut rule = CommandRuleEditor::new(None, None);
        for code in [KeyCode::Down, KeyCode::Down, KeyCode::Enter] {
            rule.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        let keys = legend(&nav, &draft, &Mode::Rule(0, None, rule));
        assert!(keys.contains("Enter Select  ·  Space Toggle"));
        assert!(legend(&nav, &draft, &Mode::Activation(0, 0))
            .starts_with("Esc Cancel  ·  Enter Select"));
    }

    #[test]
    fn marketplace_fields_are_adjacent_and_edit_inline() {
        let (_root, draft) = fixture();
        let nav = Navigation {
            focus: 2,
            ..Navigation::default()
        };
        let mut mode = Mode::View;
        let lines = right_pane(&draft, &nav, &mut mode);
        let id = lines
            .iter()
            .position(|line| line.contains("ID") && line.contains("market"))
            .unwrap();
        let name = lines
            .iter()
            .position(|line| line.contains("Name") && line.contains("market"))
            .unwrap();
        assert_eq!(name, id + 1);
        mode = Mode::Text(TextTarget::CatalogId, TextBuffer::new("edited"));
        let lines = right_pane(&draft, &nav, &mut mode);
        assert!(lines[id].contains("edited▏"));
        assert!(lines[name].contains("Name"));
    }

    #[test]
    fn profile_description_uses_a_multiline_editor_and_activation_uses_the_full_panel() {
        let (_root, mut draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            focus: 2,
            field: 0,
            row: 2,
            ..Navigation::default()
        };
        let mut mode = begin_edit(&mut nav, &draft);
        let lines = right_pane(&draft, &nav, &mut mode);
        let id = lines
            .iter()
            .position(|line| line.contains("ID") && line.contains("one"))
            .unwrap();
        let description = lines
            .iter()
            .position(|line| line.contains("Description"))
            .unwrap();
        let tags = lines.iter().position(|line| line.contains("Tags")).unwrap();
        let activation = lines
            .iter()
            .position(|line| line.contains("Activation"))
            .unwrap();
        let editor = lines
            .iter()
            .position(|line| line.contains("EDIT DESCRIPTION"))
            .unwrap();
        assert_eq!(description, id + 2);
        assert_eq!(tags, description + 1);
        assert_eq!(activation, tags + 1);
        assert!(editor > activation);
        let mut status = String::new();
        mode = edit_key(
            mode,
            Input::Paste("first\nsecond".into()),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        mode = edit_key(mode, key(KeyCode::F(2)), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!(draft.profiles[0].file.description, "first\nsecond");
        nav.row = 4;
        mode = begin_edit(&mut nav, &draft);
        let lines = right_pane(&draft, &nav, &mut mode);
        assert!(lines.iter().any(|line| line.contains("ACTIVATION")));
        assert!(lines.iter().any(|line| line.contains("forced")));
        assert!(!lines.iter().any(|line| line.contains("INFORMATION")));
    }

    #[test]
    fn add_profile_is_a_selectable_entry_after_a_blank_line() {
        let (_root, draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            ..Navigation::default()
        };
        let (tree, selected) = nav.tree(&draft);
        assert_eq!(
            tree,
            [
                TreeRow::Root("one".into()),
                TreeRow::Separator,
                TreeRow::Root("+ Add Profile".into())
            ]
        );
        assert_eq!(selected, 0);
        nav.move_row(true, &draft);
        assert_eq!(nav.node(&draft), None);
        assert_eq!(nav.tree(&draft).1, 2);
        assert!(matches!(
            add_mode(&nav, &draft),
            Mode::Text(TextTarget::NewProfile, _)
        ));
        nav.move_row(false, &draft);
        assert_eq!(nav.node(&draft), Some(Node::Profile(0)));
    }

    #[test]
    fn section_and_field_editing_keep_the_same_tree() {
        let (_root, mut draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            ..Navigation::default()
        };
        nav.enter(&draft);
        let tree = nav.tree(&draft);
        let section_screen = screen(&draft, &nav, &mut Mode::View);
        nav.enter(&draft);
        assert_eq!(nav.tree(&draft), tree);
        let mut mode = begin_edit(&mut nav, &draft);
        assert!(matches!(mode, Mode::Text(TextTarget::ProfileId(0), _)));
        assert_eq!(screen(&draft, &nav, &mut mode), section_screen);
        let mut status = String::new();
        mode = edit_key(
            mode,
            Input::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        mode = edit_key(
            mode,
            Input::Paste("renamed".into()),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        assert_eq!(screen(&draft, &nav, &mut mode), section_screen);
        mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!((nav.focus, nav.field, nav.row), (2, 0, 0));
        assert_eq!(draft.profiles[0].file.id, "renamed");
        assert!(nav.back());
        assert_eq!((nav.focus, nav.field), (1, 0));
    }

    #[test]
    fn exit_finishes_pending_input_and_keeps_invalid_edits_open() {
        let (_root, mut draft) = fixture();
        let mut nav = Navigation::default();
        let mut status = String::new();
        let mut input = TextBuffer::default();
        input.input(Input::Paste("Updated".into()));
        let mode = finish_for_exit(
            Mode::Text(TextTarget::CatalogName, input),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!(draft.catalog.name, "Updated");

        let mode = finish_for_exit(
            Mode::Document(
                DocumentTarget::Agent(0, 1, true),
                "settings.json",
                TextEditor::new("[]"),
                String::new(),
            ),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        assert!(matches!(mode, Mode::Document(_, _, _, ref error) if !error.is_empty()));
        assert!(!draft.profiles[0].agents.contains_key("claude-code"));
    }

    #[test]
    fn esc_keeps_a_document_edit_in_the_draft() {
        let (_root, mut draft) = fixture();
        let mut nav = Navigation::default();
        let mut status = String::new();
        let mode = edit_key(
            Mode::Document(
                DocumentTarget::Description(0),
                "Description",
                TextEditor::new("First line\nSecond line"),
                String::new(),
            ),
            key(KeyCode::Esc),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!(
            draft.profiles[0].file.description,
            "First line\nSecond line"
        );
    }

    #[test]
    fn relative_path_opens_in_place_from_the_tree() {
        let (_root, draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            focus: 1,
            field: 1,
            ..Navigation::default()
        };
        let mode = begin_edit(&mut nav, &draft);
        assert!(matches!(mode, Mode::Browser(_)));
        assert_eq!((nav.focus, nav.field), (1, 1));
    }

    #[test]
    fn mcp_menu_follows_the_requested_tree_order() {
        let (_root, draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            focus: 1,
            ..Navigation::default()
        };
        assert_eq!(nav.node(&draft), Some(Node::Information(0)));
        nav.move_row(true, &draft);
        assert_eq!(nav.node(&draft), Some(Node::Path(0)));
        nav.move_row(true, &draft);
        assert_eq!(nav.node(&draft), Some(Node::Mcp(0)));
        let (tree, _) = nav.tree(&draft);
        assert!(tree.iter().any(|line| line.label() == "MCP Servers"));
        assert!(!tree.iter().any(|line| line.label() == "OpenAI Codex"));
        nav.move_row(true, &draft);
        assert_eq!(nav.node(&draft), Some(Node::Rules(0)));
        nav.move_row(true, &draft);
        assert_eq!(nav.node(&draft), Some(Node::Hooks(0)));
    }

    #[test]
    fn summary_and_footer_show_profile_and_catalog_ids() {
        let (_root, draft) = fixture();
        let summary = profile_summary(&draft, 0);
        assert!(summary[0].contains("one / One"));
        assert!(summary[2].is_empty());
        assert!(summary[6].is_empty());
        assert!(summary[7].contains("MCP Servers"));
        assert!(summary[9].contains("Hooks"));
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal
            .draw(|frame| {
                render(
                    frame,
                    &draft,
                    &Navigation::default(),
                    &mut Mode::View,
                    "/private/secret-path",
                    "Editing",
                    &mut 0,
                )
            })
            .unwrap();
        let visible = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(visible.contains("Config  market"));
        assert!(!visible.contains("secret-path"));
        assert!(!visible.contains("API VERSION"));
    }

    #[test]
    fn browser_is_bounded_and_can_create_and_select_directories() {
        let (root, mut draft) = fixture();
        let mut browser = PathBrowser::new(&draft, 0);
        let mut status = String::new();
        assert_eq!(browser.relative(), "profiles/one");
        assert!(!browser.key(key(KeyCode::Left), &mut draft, &mut status));
        assert!(!browser.key(key(KeyCode::Left), &mut draft, &mut status));
        assert_eq!(browser.relative(), ".");
        assert!(browser.key(key(KeyCode::Left), &mut draft, &mut status));
        browser.key(key(KeyCode::Char('n')), &mut draft, &mut status);
        browser.key(Input::Paste("aaa".into()), &mut draft, &mut status);
        browser.key(key(KeyCode::Enter), &mut draft, &mut status);
        assert!(root.path().join(".agentenv/aaa").is_dir());
        let (_, directories, _) = browser.entries();
        assert!(directories[browser.selected - 1].ends_with("aaa"));
        assert!(!browser.key(key(KeyCode::Enter), &mut draft, &mut status));
        assert_eq!(browser.relative(), "aaa");
        assert!(browser.key(key(KeyCode::Enter), &mut draft, &mut status));
        assert_eq!(relative_path(&draft, 0), Path::new("aaa"));
    }

    #[cfg(unix)]
    #[test]
    fn browser_hides_symlinks_outside_the_marketplace() {
        use std::os::unix::fs::symlink;
        let (root, draft) = fixture();
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), root.path().join(".agentenv/outside")).unwrap();
        let mut browser = PathBrowser::new(&draft, 0);
        browser.current = browser.root.clone();
        assert!(!browser
            .entries()
            .1
            .iter()
            .any(|path| path.ends_with("outside")));
    }

    #[test]
    fn reorder_rules_and_hooks_without_crossing_hook_types() {
        use crate::command_rules::{CommandRule, Decision};
        let (_root, mut draft) = fixture();
        let file = &mut draft.profiles[0].file;
        for id in ["ai-one", "ai-two"] {
            let Hook::Ai(mut hook) = Hook::new(true) else {
                unreachable!()
            };
            hook.id = id.into();
            file.ai_hooks.push(hook);
        }
        for id in ["git-one", "git-two"] {
            let Hook::Git(mut hook) = Hook::new(false) else {
                unreachable!()
            };
            hook.id = id.into();
            file.git_hooks.push(hook);
        }
        for command in ["git status", "git diff"] {
            file.command_rules.push(CommandRule {
                command: command.into(),
                decision: Decision::Ask,
                agents: None,
                justification: None,
            });
        }
        let mut nav = Navigation {
            tab: 1,
            focus: 2,
            field: 4,
            row: 1,
            ..Navigation::default()
        };
        reorder(&mut nav, &mut draft, true);
        assert_eq!(nav.row, 1);
        assert_eq!(draft.profiles[0].file.ai_hooks[1].id, "ai-two");
        nav.row = 2;
        reorder(&mut nav, &mut draft, false);
        assert_eq!(nav.row, 2);
        reorder(&mut nav, &mut draft, true);
        assert_eq!(nav.row, 3);
        assert_eq!(draft.profiles[0].file.git_hooks[1].id, "git-one");
        nav.field = 3;
        nav.row = 0;
        reorder(&mut nav, &mut draft, true);
        assert_eq!(nav.row, 1);
        assert_eq!(
            draft.profiles[0].file.command_rules[1].command,
            "git status"
        );
    }

    #[test]
    fn new_git_hook_has_no_matcher_and_keeps_its_type() {
        let (_root, mut draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            focus: 2,
            field: 4,
            ..Navigation::default()
        };
        let mut status = String::new();
        let mode = add_mode(&nav, &draft);
        let mode = edit_key(mode, key(KeyCode::Down), &mut draft, &mut nav, &mut status).unwrap();
        let mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        let Mode::Hook(mut editor) = mode else {
            panic!("expected hook editor")
        };
        assert!(matches!(editor.hook, Hook::Git(_)));
        assert_eq!(editor.hook.rows().len(), 4);
        editor.hook.set_text(0, "check".into());
        editor.hook.set_text(2, "echo check".into());
        let mode = edit_key(
            Mode::Hook(editor),
            key(KeyCode::F(2)),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!(draft.profiles[0].file.git_hooks[0].id, "check");
        let Mode::Hook(editor) = begin_edit(&mut nav, &draft) else {
            panic!("expected hook editor")
        };
        assert!(matches!(editor.hook, Hook::Git(_)));
    }

    #[test]
    fn shared_instructions_edit_in_place_and_save_to_the_profile() {
        let (root, mut draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            field: 0,
            focus: 2,
            row: 5,
            ..Navigation::default()
        };
        let mode = begin_edit(&mut nav, &draft);
        assert!(matches!(
            mode,
            Mode::Document(DocumentTarget::Instructions(0), ..)
        ));
        let mut status = String::new();
        let mode = edit_key(
            mode,
            Input::Paste("Shared instructions".into()),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        let mode = edit_key(mode, key(KeyCode::F(2)), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        draft.save().unwrap();
        assert_eq!(
            fs::read_to_string(root.path().join(".agentenv/profiles/one/instructions.md")).unwrap(),
            "Shared instructions"
        );
    }

    #[test]
    fn escaping_a_valid_mcp_draft_saves_it_to_the_profile() {
        let (_root, mut draft) = fixture();
        let server: crate::mcp::Server = serde_json::from_value(serde_json::json!({
            "id": "local", "type": "stdio", "command": "node"
        }))
        .unwrap();
        let mut nav = Navigation::default();
        let mut status = String::new();
        let mode = Mode::Mcp(0, McpEditor::new(None, Some(server), false));
        let mode = edit_key(mode, key(KeyCode::Esc), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!(draft.profiles[0].file.mcp_servers[0].id, "local");
    }

    #[test]
    fn empty_catalog_can_add_a_profile_inline() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join(".agentenv")).unwrap();
        fs::write(
            root.path().join(".agentenv/marketplace.yaml"),
            "apiVersion: uae@v2\nid: market\nprofiles: []\n",
        )
        .unwrap();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        let mut nav = Navigation {
            tab: 1,
            ..Navigation::default()
        };
        let mut mode = add_mode(&nav, &draft);
        let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
        terminal
            .draw(|frame| render(frame, &draft, &nav, &mut mode, "test", "Editing", &mut 0))
            .unwrap();
        let visible = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(visible.contains("No profiles."));
        assert!(visible.contains("NEW PROFILE ID"));
        let mut status = String::new();
        mode = edit_key(
            mode,
            Input::Paste("new-profile".into()),
            &mut draft,
            &mut nav,
            &mut status,
        )
        .unwrap();
        mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!(draft.profiles[0].file.id, "new-profile");
        assert_eq!((nav.focus, nav.profile), (0, 0));
    }

    #[test]
    fn hooks_are_validated_and_return_to_the_section() {
        let (_root, mut draft) = fixture();
        let mut nav = Navigation {
            tab: 1,
            field: 4,
            focus: 2,
            ..Navigation::default()
        };
        let mut status = String::new();
        let mut mode = add_mode(&nav, &draft);
        assert!(matches!(mode, Mode::HookType(0, 0)));
        mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
        mode = edit_key(mode, key(KeyCode::F(2)), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(&mode, Mode::Hook(editor) if editor.error.is_some()));
        for value in ["check", "echo check"] {
            mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
            mode = edit_key(
                mode,
                Input::Paste(value.into()),
                &mut draft,
                &mut nav,
                &mut status,
            )
            .unwrap();
            mode = edit_key(mode, key(KeyCode::Enter), &mut draft, &mut nav, &mut status).unwrap();
            if value == "check" {
                mode =
                    edit_key(mode, key(KeyCode::Down), &mut draft, &mut nav, &mut status).unwrap();
                mode =
                    edit_key(mode, key(KeyCode::Down), &mut draft, &mut nav, &mut status).unwrap();
            }
        }
        for _ in 0..4 {
            mode = edit_key(mode, key(KeyCode::Down), &mut draft, &mut nav, &mut status).unwrap();
        }
        mode = edit_key(mode, key(KeyCode::Right), &mut draft, &mut nav, &mut status).unwrap();
        assert!(matches!(mode, Mode::View));
        assert_eq!((nav.focus, nav.field, nav.row), (2, 4, 0));
        assert_eq!(draft.profiles[0].file.ai_hooks[0].command, "echo check");
    }
}
