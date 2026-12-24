use crate::command_rules::CommandRule;
use crate::config::{
    canonical, git_source, marketplace_source, valid_identifier, Config, Marketplace,
    MarketplaceType, API_VERSION,
};
use crate::{err, progress::Update, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const MARKETPLACE_CATALOG: &str = ".agentenv/marketplace.yaml";

pub(crate) const AI_EVENTS: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PreCompact",
    "PostCompact",
    "SubagentStart",
    "SubagentStop",
    "Stop",
    "Interrupt",
];
pub(crate) const GIT_EVENTS: &[&str] = &[
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-push",
    "post-checkout",
    "post-merge",
    "pre-merge-commit",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct CatalogFile {
    pub api_version: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub profiles: Vec<ProfileDeclaration>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum ProfileDeclaration {
    Id(String),
    File {
        id: String,
        #[serde(with = "portable_path")]
        path: PathBuf,
    },
}

mod portable_path {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::path::{Path, PathBuf};

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&path.to_string_lossy().replace('\\', "/"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let path = String::deserialize(deserializer)?;
        Ok(PathBuf::from(path.replace('\\', "/")))
    }
}

impl ProfileDeclaration {
    pub(crate) fn parts(&self) -> (String, PathBuf) {
        match self {
            Self::Id(id) => (
                id.clone(),
                PathBuf::from("profiles").join(id).join("profile.yaml"),
            ),
            Self::File { id, path } => (id.clone(), path.clone()),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Activation {
    Forced,
    Optional,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AiHook {
    pub id: String,
    pub event: String,
    pub command: String,
    #[serde(default)]
    pub command_windows: Option<String>,
    #[serde(default)]
    pub matcher: Option<String>,
    #[serde(default)]
    pub agents: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GitHook {
    pub id: String,
    pub event: String,
    pub command: String,
    #[serde(default)]
    pub command_windows: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ProfileFile {
    pub api_version: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub tags: Option<ProfileTags>,
    #[serde(default)]
    pub description: String,
    pub activation: Activation,
    #[serde(default)]
    pub ai_hooks: Vec<AiHook>,
    #[serde(default)]
    pub git_hooks: Vec<GitHook>,
    #[serde(default)]
    pub command_rules: Vec<CommandRule>,
    #[serde(default, rename = "mcpServers")]
    pub mcp_servers: Vec<crate::mcp::Server>,
    #[serde(default)]
    pub assets: Vec<String>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum ProfileTags {
    One(String),
    Many(Vec<String>),
}

impl ProfileTags {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::One(tag) => vec![tag],
            Self::Many(tags) => tags,
        }
    }
}
fn default_category() -> String {
    "General".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileAgentFiles {
    pub instructions: Option<String>,
    pub settings: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub marketplace: String,
    #[serde(default)]
    pub agents: Vec<String>,
    pub id: String,
    pub name: String,
    #[serde(default = "default_category")]
    pub category: String,
    pub description: String,
    pub activation: Activation,
    #[serde(default)]
    pub agent_files: BTreeMap<String, ProfileAgentFiles>,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub catalog_order: usize,
    pub ai_hooks: Vec<AiHook>,
    pub git_hooks: Vec<GitHook>,
    #[serde(default)]
    pub command_rules: Vec<CommandRule>,
    #[serde(default)]
    pub mcp_servers: Vec<crate::mcp::Server>,
    pub assets: BTreeMap<PathBuf, Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Selection {
    pub marketplace: String,
    pub profile: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic_profile: bool,
    #[serde(default)]
    pub hooks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command_rules: Vec<CommandRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_hooks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_command_rules: Vec<CommandRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_hooks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_command_rules: Vec<CommandRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<crate::mcp::Server>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_mcp_servers: Vec<crate::mcp::Server>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_mcp_servers: Vec<crate::mcp::Server>,
}

impl Selection {
    pub fn new(marketplace: String, profile: String, scope: String) -> Self {
        Self {
            marketplace,
            profile,
            scope,
            automatic_profile: false,
            hooks: Vec::new(),
            command_rules: Vec::new(),
            auto_hooks: Vec::new(),
            auto_command_rules: Vec::new(),
            excluded_hooks: Vec::new(),
            excluded_command_rules: Vec::new(),
            mcp_servers: Vec::new(),
            excluded_mcp_servers: Vec::new(),
            auto_mcp_servers: Vec::new(),
        }
    }

    pub fn hook_selected(&self, id: &str, trusted: bool) -> bool {
        !self.excluded_hooks.iter().any(|hook| hook == id)
            && (self.hooks.iter().any(|hook| hook == id)
                || (trusted && self.auto_hooks.iter().any(|hook| hook == id)))
    }

    pub fn mcp_selected(&self, server: &crate::mcp::Server, trusted: bool) -> bool {
        !self
            .excluded_mcp_servers
            .iter()
            .any(|entry| entry.id == server.id)
            && (self.mcp_servers.contains(server)
                || (trusted && self.auto_mcp_servers.contains(server)))
    }

    pub fn refresh_mcp_defaults(&mut self, servers: &[crate::mcp::Server], trusted: bool) {
        let previous = std::mem::take(&mut self.auto_mcp_servers);
        self.auto_mcp_servers = servers
            .iter()
            .filter(|server| {
                trusted
                    && !self
                        .mcp_servers
                        .iter()
                        .chain(&self.excluded_mcp_servers)
                        .any(|entry| entry.id == server.id)
            })
            .map(|server| {
                previous
                    .iter()
                    .find(|old| old.id == server.id)
                    .unwrap_or(server)
                    .clone()
            })
            .collect();
    }

    pub fn toggle_mcp(&mut self, server: &crate::mcp::Server, trusted: bool) {
        let selected = self.mcp_selected(server, trusted);
        self.mcp_servers.retain(|entry| entry.id != server.id);
        self.auto_mcp_servers.retain(|entry| entry.id != server.id);
        self.excluded_mcp_servers
            .retain(|entry| entry.id != server.id);
        if selected {
            self.excluded_mcp_servers.push(server.clone());
        } else {
            self.mcp_servers.push(server.clone());
        }
    }

    pub fn rule_selected(&self, rule: &CommandRule, trusted: bool) -> bool {
        let matches = |entry: &CommandRule| entry.normalized() == rule.normalized();
        !self.excluded_command_rules.iter().any(matches)
            && (self.command_rules.iter().any(matches)
                || (trusted && self.auto_command_rules.iter().any(matches)))
    }

    pub fn refresh_defaults(&mut self, hooks: &[String], rules: &[CommandRule], trusted: bool) {
        self.auto_hooks = hooks
            .iter()
            .filter(|id| trusted && !self.hooks.contains(id) && !self.excluded_hooks.contains(id))
            .cloned()
            .collect();
        self.auto_command_rules = rules
            .iter()
            .filter(|rule| {
                trusted
                    && !self
                        .command_rules
                        .iter()
                        .chain(&self.excluded_command_rules)
                        .any(|entry| entry.normalized() == rule.normalized())
            })
            .cloned()
            .collect();
    }

    pub fn toggle_hook(&mut self, id: &str, trusted: bool) {
        let selected = self.hook_selected(id, trusted);
        self.hooks.retain(|hook| hook != id);
        self.auto_hooks.retain(|hook| hook != id);
        self.excluded_hooks.retain(|hook| hook != id);
        if selected {
            self.excluded_hooks.push(id.into());
        } else {
            self.hooks.push(id.into());
        }
    }

    pub fn toggle_rule(&mut self, rule: &CommandRule, trusted: bool) {
        let selected = self.rule_selected(rule, trusted);
        let different = |entry: &CommandRule| entry.normalized() != rule.normalized();
        self.command_rules.retain(different);
        self.auto_command_rules.retain(different);
        self.excluded_command_rules.retain(different);
        if selected {
            self.excluded_command_rules.push(rule.clone());
        } else {
            self.command_rules.push(rule.clone());
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SelectionFile {
    api_version: String,
    selections: Vec<Selection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveProfile {
    pub profile: Profile,
    pub scope: String,
    pub hooks: BTreeSet<String>,
    #[serde(default)]
    pub approved_rules: Vec<CommandRule>,
    #[serde(default)]
    pub mcp_servers: Vec<crate::mcp::Server>,
}

fn yaml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    serde_yaml::from_slice(
        &fs::read(path).map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?,
    )
    .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))
}

fn regular_file(path: &Path, root: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| err(11, format!("Cannot inspect {}: {e}", path.display())))?;
    if !meta.is_file() || meta.file_type().is_symlink() || !canonical(path)?.starts_with(root) {
        return Err(err(
            11,
            format!(
                "Profile file {} must be a regular file within the marketplace.",
                path.display()
            ),
        ));
    }
    Ok(())
}

pub(crate) fn git_root(
    entry: &Marketplace,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<tempfile::TempDir> {
    let subject = format!(
        "marketplace {}",
        crate::sources::marketplace_name(&entry.source, &entry.source_type)
    );
    progress(Update::task(
        &subject,
        &crate::sources::source_action(true, &subject),
    ))?;
    let staging =
        tempfile::tempdir().map_err(|e| err(11, format!("Cannot stage marketplace: {e}")))?;
    let parsed = git_source(&entry.source)?;
    let reference = entry
        .reference
        .as_deref()
        .or(parsed.reference.as_deref())
        .unwrap_or("HEAD");
    let source = if entry.source_type == MarketplaceType::Github {
        format!("https://github.com/{}", parsed.source)
    } else {
        parsed.source
    };
    // Keep the staging checkout separate from the native marketplace registration.
    for args in [
        vec!["init", "--quiet"],
        vec![
            "fetch",
            "--quiet",
            "--depth",
            "1",
            "--no-tags",
            "--",
            &source,
            reference,
        ],
        vec!["checkout", "--quiet", "--detach", "FETCH_HEAD"],
    ] {
        let output = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .arg("-C")
            .arg(staging.path())
            .args(&args)
            .output()
            .map_err(|e| {
                err(
                    11,
                    format!("Cannot run Git for marketplace {}: {e}", entry.source),
                )
            })?;
        if !output.status.success() {
            let help = match args[0] {
                "fetch" => crate::sources::REMOTE_SOURCE_HELP,
                "checkout" => "Check that the configured ref points to a commit and that Git can write to its temporary directory.",
                _ => "Check that Git can initialize a repository in the temporary directory.",
            };
            if args[0] == "fetch" {
                return Err(err(
                    11,
                    format!("Git fetch failed for {subject} ({}). {help}", output.status),
                ));
            }
            return Err(err(
                11,
                format!(
                    "Git {} failed for {subject} ({})\nNext: {help}",
                    args[0], output.status
                ),
            ));
        }
    }
    Ok(staging)
}

pub(crate) fn validate_profile(profile: &ProfileFile, id: &str, file: &Path) -> Result<()> {
    if profile.api_version != API_VERSION {
        return Err(err(
            11,
            format!("{} requires apiVersion: {API_VERSION}", file.display()),
        ));
    }
    if profile.id != id || profile.name.trim().is_empty() {
        return Err(err(
            11,
            format!(
                "Profile {} must declare its matching id and a name",
                file.display()
            ),
        ));
    }
    let mut hook_ids = BTreeSet::new();
    crate::mcp::validate_servers(&profile.mcp_servers, false).map_err(|message| {
        err(
            11,
            format!("Invalid mcpServers in {}: {message}", file.display()),
        )
    })?;
    for (index, rule) in profile.command_rules.iter().enumerate() {
        rule.validate().map_err(|message| {
            err(
                11,
                format!(
                    "Invalid commandRules[{index}] in {}: {message}",
                    file.display()
                ),
            )
        })?;
    }
    for hook in &profile.ai_hooks {
        if !valid_identifier(&hook.id)
            || !AI_EVENTS.contains(&hook.event.as_str())
            || hook.command.trim().is_empty()
            || !hook_ids.insert(format!("ai:{}", hook.id))
            || hook
                .agents
                .iter()
                .any(|a| !matches!(a.as_str(), "codex" | "claude-code"))
        {
            return Err(err(
                11,
                format!("Invalid AI hook {} in {}", hook.id, file.display()),
            ));
        }
    }
    for hook in &profile.git_hooks {
        if !valid_identifier(&hook.id)
            || !GIT_EVENTS.contains(&hook.event.as_str())
            || hook.command.trim().is_empty()
            || !hook_ids.insert(format!("git:{}", hook.id))
        {
            return Err(err(
                11,
                format!("Invalid Git hook {} in {}", hook.id, file.display()),
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_catalog(index: &CatalogFile, file: &Path) -> Result<()> {
    if index.api_version != API_VERSION || !valid_identifier(&index.id) {
        return Err(err(
            11,
            format!(
                "{} requires apiVersion: {API_VERSION} and a valid Marketplace id",
                file.display()
            ),
        ));
    }
    let mut ids = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for declaration in &index.profiles {
        let (id, path) = declaration.parts();
        if !valid_identifier(&id) || !ids.insert(id.clone()) {
            return Err(err(
                11,
                format!("Invalid or duplicate marketplace profile id {id:?}"),
            ));
        }
        let text = path
            .to_str()
            .ok_or_else(|| err(11, "Profile path must be UTF-8"))?;
        crate::config::safe_relative(text, "Marketplace profile path")?;
        if text.contains(':') {
            return Err(err(
                11,
                format!("Profile path must be relative: {}", path.display()),
            ));
        }
        if path.file_name().is_none() || !paths.insert(path.clone()) {
            return Err(err(
                11,
                format!("Invalid or duplicate profile path {}", path.display()),
            ));
        }
    }
    Ok(())
}

pub(crate) fn agent_filenames(agent: &str) -> Option<(&'static str, &'static str)> {
    match agent {
        "codex" => Some(("AGENTS.md", "config.toml")),
        "claude-code" => Some(("CLAUDE.md", "settings.json")),
        _ => None,
    }
}

pub(crate) fn validate_native_settings(agent: &str, text: &str) -> std::result::Result<(), String> {
    match agent {
        "codex" => text
            .parse::<toml_edit::DocumentMut>()
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "claude-code" => {
            let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
            if value.is_object() {
                Ok(())
            } else {
                Err("Claude Code settings must contain a JSON object".into())
            }
        }
        _ => Err(format!("Unsupported agent {agent}")),
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn claude_settings_accept_native_keys_and_values_without_a_schema() {
        for settings in [
            r#"{"theme":"auto"}"#,
            r#"{"theme":"dark"}"#,
            r#"{"theme":"custom:midnight"}"#,
            r#"{"cleanupPeriodDays":30}"#,
            r#"{"unknownSetting":true}"#,
            r#"{"theme":"sepia"}"#,
            r#"{"cleanupPeriodDays":0}"#,
        ] {
            assert!(
                validate_native_settings("claude-code", settings).is_ok(),
                "{settings}"
            );
        }

        for settings in ["{", "[]", "null"] {
            assert!(
                validate_native_settings("claude-code", settings).is_err(),
                "{settings}"
            );
        }
    }
}

pub(crate) fn optional_profile_file(path: &Path, root: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            regular_file(path, root)?;
            fs::read_to_string(path)
                .map(Some)
                .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(11, format!("Cannot inspect {}: {e}", path.display()))),
    }
}

pub fn catalog(config: &Config) -> Result<Vec<Profile>> {
    Ok(catalog_with_sources(config, None)?.profiles)
}

#[derive(Default)]
pub(crate) struct Catalog {
    profiles: Vec<Profile>,
    pub skipped_marketplaces: BTreeSet<String>,
}

pub(crate) fn catalog_with_sources(
    config: &Config,
    sources: Option<&crate::sources::PreparedSources>,
) -> Result<Catalog> {
    catalog_reporting(config, sources, &mut |_| Ok(()))
}

pub(crate) fn catalog_reporting(
    config: &Config,
    sources: Option<&crate::sources::PreparedSources>,
    progress: &mut dyn FnMut(Update<'_>) -> Result<()>,
) -> Result<Catalog> {
    let mut catalog = Catalog::default();
    for entry in config
        .manifest
        .marketplaces
        .iter()
        .filter(|entry| entry.agentenv)
    {
        let staging = if sources.is_some() || entry.source_type == MarketplaceType::Local {
            None
        } else {
            Some(git_root(entry, progress)?)
        };
        let root = if let Some(sources) = sources {
            sources.marketplace(entry)?.directory.clone()
        } else if let Some(staging) = &staging {
            canonical(staging.path())?
        } else {
            canonical(Path::new(&marketplace_source(config, entry)?))?
        };
        let base = root.join(".agentenv");
        let catalog_file = root.join(MARKETPLACE_CATALOG);
        let Some(text) = optional_profile_file(&catalog_file, &root)? else {
            catalog.skipped_marketplaces.insert(entry.source.clone());
            continue;
        };
        let index: CatalogFile = serde_yaml::from_str(&text)
            .map_err(|error| err(11, format!("Invalid {}: {error}", catalog_file.display())))?;
        validate_catalog(&index, &catalog_file)?;
        for agent in ["codex", "claude-code"] {
            let (instructions, settings) = agent_filenames(agent).expect("supported agent");
            for filename in [instructions, settings] {
                let legacy = base.join("agents").join(agent).join(filename);
                if optional_profile_file(&legacy, &root)?.is_some() {
                    return Err(err(11, format!("Legacy Marketplace agent file {} must be moved to each profile's agents/<agent-id>/ directory", legacy.display())));
                }
            }
        }
        let mut seen = BTreeSet::new();
        for declaration in index.profiles {
            let (id, relative_path) = declaration.parts();
            if !valid_identifier(&id) || !seen.insert(id.clone()) {
                return Err(err(
                    11,
                    format!("Invalid or duplicate marketplace profile id {id:?}"),
                ));
            }
            if relative_path.is_absolute() {
                return Err(err(
                    11,
                    format!(
                        "Marketplace profile path must be relative: {}",
                        relative_path.display()
                    ),
                ));
            }
            let file = base.join(relative_path);
            regular_file(&file, &root)?;
            let directory = file
                .parent()
                .expect("profile file path has a parent directory")
                .to_path_buf();
            let profile: ProfileFile = yaml(&file)?;
            validate_profile(&profile, &id, &file)?;
            let snippet_file = directory.join("AGENTS.md");
            if snippet_file.symlink_metadata().is_ok() {
                return Err(err(
                    11,
                    format!("Move legacy {} to instructions.md", snippet_file.display()),
                ));
            }
            let instructions = optional_profile_file(&directory.join("instructions.md"), &root)?;
            let mut agent_files = BTreeMap::new();
            for agent in ["codex", "claude-code"] {
                let (instructions, settings) = agent_filenames(agent).expect("supported agent");
                let dir = directory.join("agents").join(agent);
                let legacy = dir.join(instructions);
                if optional_profile_file(&legacy, &root)?.is_some() {
                    return Err(err(
                        11,
                        format!("Move legacy {} to shared instructions.md", legacy.display()),
                    ));
                }
                let instructions: Option<String> = None;
                let settings = optional_profile_file(&dir.join(settings), &root)?;
                if instructions.is_some() || settings.is_some() {
                    agent_files.insert(
                        agent.to_owned(),
                        ProfileAgentFiles {
                            instructions,
                            settings,
                        },
                    );
                }
            }
            let mut assets = BTreeMap::new();
            for asset in profile.assets {
                let relative = crate::config::safe_relative(&asset, "profile asset")?;
                let source = directory.join(&relative);
                regular_file(&source, &root)?;
                let bytes = fs::read(&source).map_err(|e| err(11, e.to_string()))?;
                if bytes.len() > 8 * 1024 * 1024 || assets.insert(relative, bytes).is_some() {
                    return Err(err(
                        11,
                        format!("Profile asset {asset} is duplicated or exceeds 8 MiB"),
                    ));
                }
            }
            catalog.profiles.push(Profile {
                marketplace: entry.source.clone(),
                agents: entry.agents.clone(),
                id,
                name: profile.name,
                category: profile.tags.clone().map_or_else(
                    || profile.category.clone().unwrap_or_else(default_category),
                    |tags| tags.into_vec().join(", "),
                ),
                description: profile.description,
                activation: profile.activation,
                agent_files,
                instructions,
                catalog_order: catalog.profiles.len(),
                ai_hooks: profile.ai_hooks,
                git_hooks: profile.git_hooks,
                command_rules: profile.command_rules,
                mcp_servers: profile.mcp_servers,
                assets,
            });
        }
    }
    Ok(catalog)
}

pub fn selection_path(config: &Config) -> PathBuf {
    config.root.join(".agentenv/selections.yaml")
}

pub fn selection_digest(config: &Config) -> Result<String> {
    use sha2::{Digest, Sha256};
    let bytes = match fs::read(selection_path(config)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            return Err(err(
                11,
                format!("Cannot read private profile selection: {e}"),
            ))
        }
    };
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn validate_approvals(entry: &Selection, path: &Path) -> Result<()> {
    for rule in entry
        .command_rules
        .iter()
        .chain(&entry.auto_command_rules)
        .chain(&entry.excluded_command_rules)
    {
        rule.validate().map_err(|message| {
            err(
                11,
                format!(
                    "Invalid command-rule approval in {}: {message}",
                    path.display()
                ),
            )
        })?;
    }
    Ok(())
}

pub fn selections(config: &Config) -> Result<Vec<Selection>> {
    let path = selection_path(config);
    let file = if path.exists() {
        let file: SelectionFile = yaml(&path)?;
        if file.api_version != API_VERSION {
            return Err(err(
                11,
                format!("{} requires apiVersion: {API_VERSION}", path.display()),
            ));
        }
        file.selections
    } else {
        Vec::new()
    };
    let mut seen = BTreeSet::new();
    for entry in &file {
        validate_approvals(entry, &path)?;
        if !seen.insert((
            entry.marketplace.clone(),
            entry.profile.clone(),
            entry.scope.clone(),
        )) {
            return Err(err(
                11,
                format!("Duplicate profile selection in {}", path.display()),
            ));
        }
    }
    let mut result = file;
    for (scope, profiles) in std::iter::once((".", &config.manifest.project.profiles)).chain(
        config
            .manifest
            .project
            .paths
            .iter()
            .map(|path| (path.path.as_str(), &path.profiles)),
    ) {
        for declaration in profiles {
            let (id, name) = declaration
                .id
                .split_once('@')
                .ok_or_else(|| err(11, format!("Invalid profile ID {}", declaration.id)))?;
            let market = config
                .manifest
                .marketplaces
                .iter()
                .find(|market| crate::git_url::source_selector(&market.source) == name)
                .ok_or_else(|| {
                    err(
                        11,
                        format!("Profile {} names an unknown Marketplace", declaration.id),
                    )
                })?;
            if seen.insert((market.source.clone(), id.to_owned(), scope.to_owned())) {
                result.push(Selection::new(
                    market.source.clone(),
                    id.into(),
                    scope.into(),
                ));
            }
        }
    }
    Ok(result)
}

pub fn save_selections(config: &Config, selections: &[Selection]) -> Result<()> {
    let path = selection_path(config);
    for entry in selections {
        validate_approvals(entry, &path)?;
    }
    fs::create_dir_all(path.parent().expect("selection parent"))
        .map_err(|e| err(14, e.to_string()))?;
    match fs::symlink_metadata(&path) {
        Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() => {
            return Err(err(
                14,
                format!(
                    "Private selection {} must be a regular file",
                    path.display()
                ),
            ))
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(err(14, format!("Cannot inspect {}: {e}", path.display()))),
    }
    let bytes = serde_yaml::to_string(&SelectionFile {
        api_version: API_VERSION.into(),
        selections: selections.to_vec(),
    })
    .map_err(|e| err(11, e.to_string()))?;
    let mut temporary = tempfile::NamedTempFile::new_in(path.parent().expect("selection parent"))
        .map_err(|e| err(14, format!("Cannot stage profile selection: {e}")))?;
    temporary
        .write_all(bytes.as_bytes())
        .map_err(|e| err(14, format!("Cannot write profile selection: {e}")))?;
    temporary
        .persist(&path)
        .map_err(|e| err(14, format!("Cannot save {}: {}", path.display(), e.error)))?;
    Ok(())
}

pub fn sync_manifest_selections(config: &Config) -> Result<()> {
    let current = selections(config)?;
    let mut desired = Vec::new();
    for (scope, declarations) in std::iter::once((".", &config.manifest.project.profiles)).chain(
        config
            .manifest
            .project
            .paths
            .iter()
            .map(|path| (path.path.as_str(), &path.profiles)),
    ) {
        for declaration in declarations {
            let (id, name) = declaration
                .id
                .split_once('@')
                .ok_or_else(|| err(11, format!("Invalid profile ID {}", declaration.id)))?;
            let market = config
                .manifest
                .marketplaces
                .iter()
                .find(|market| crate::git_url::source_selector(&market.source) == name)
                .ok_or_else(|| {
                    err(
                        11,
                        format!("Profile {} names an unknown Marketplace", declaration.id),
                    )
                })?;
            let mut selected = current
                .iter()
                .find(|entry| {
                    entry.scope == scope
                        && entry.profile == id
                        && entry.marketplace == market.source
                })
                .cloned()
                .unwrap_or_else(|| Selection::new(market.source.clone(), id.into(), scope.into()));
            selected.scope = scope.to_owned();
            desired.push(selected);
        }
    }
    // Keep choices for formerly automatic root profiles while trust is absent.
    // Activation still requires a trusted forced profile or a manifest selection.
    for entry in current {
        if entry.scope == "."
            && entry.automatic_profile
            && !desired.iter().any(|other| {
                other.marketplace == entry.marketplace
                    && other.profile == entry.profile
                    && other.scope == entry.scope
            })
        {
            desired.push(entry);
        }
    }
    save_selections(config, &desired)
}

pub fn marketplace_trusted(config: &Config, source: &str) -> bool {
    config
        .manifest
        .marketplaces
        .iter()
        .any(|market| market.source == source && market.agentenv && market.trusted)
}

pub(crate) fn explicitly_selected(config: &Config, profile: &Profile, scope: &str) -> bool {
    let declarations = if scope == "." {
        &config.manifest.project.profiles
    } else {
        let Some(path) = config
            .manifest
            .project
            .paths
            .iter()
            .find(|path| path.path == scope)
        else {
            return false;
        };
        &path.profiles
    };
    declarations.iter().any(|declaration| {
        declaration.id.split_once('@').is_some_and(|(id, market)| {
            id == profile.id && crate::git_url::source_selector(&profile.marketplace) == market
        })
    })
}

pub fn active(config: &Config) -> Result<Vec<ActiveProfile>> {
    active_with_sources(config, None)
}

pub(crate) fn active_with_sources(
    config: &Config,
    sources: Option<&crate::sources::PreparedSources>,
) -> Result<Vec<ActiveProfile>> {
    let catalog = catalog_with_sources(config, sources)?;
    activate(config, &catalog)
}

pub(crate) fn activate(config: &Config, catalog: &Catalog) -> Result<Vec<ActiveProfile>> {
    let selected = selections(config)?;
    let mut active = Vec::new();
    for profile in &catalog.profiles {
        let trusted = marketplace_trusted(config, &profile.marketplace);
        let forced = trusted && profile.activation == Activation::Forced;
        let mut scopes = BTreeSet::new();
        if forced {
            scopes.insert(".".to_owned());
        }
        for selection in &selected {
            if selection.marketplace == profile.marketplace
                && selection.profile == profile.id
                && explicitly_selected(config, profile, &selection.scope)
                && !(forced && selection.scope != ".")
            {
                scopes.insert(selection.scope.clone());
            }
        }
        if scopes.contains(".") {
            scopes.retain(|scope| scope == ".");
        }
        for scope in scopes {
            let selection = selected.iter().find(|entry| {
                entry.marketplace == profile.marketplace
                    && entry.profile == profile.id
                    && entry.scope == scope
            });
            let hooks = profile
                .ai_hooks
                .iter()
                .map(|hook| format!("ai:{}", hook.id))
                .chain(
                    profile
                        .git_hooks
                        .iter()
                        .filter(|_| scope == ".")
                        .map(|hook| format!("git:{}", hook.id)),
                )
                .filter(|id| selection.is_some_and(|entry| entry.hook_selected(id, trusted)))
                .collect();
            let approved_rules = profile
                .command_rules
                .iter()
                .filter(|rule| selection.is_some_and(|entry| entry.rule_selected(rule, trusted)))
                .cloned()
                .collect();
            let mcp_servers = profile
                .mcp_servers
                .iter()
                .filter(|server| {
                    scope == "."
                        && selection.is_some_and(|entry| entry.mcp_selected(server, trusted))
                })
                .cloned()
                .collect();
            active.push(ActiveProfile {
                profile: profile.clone(),
                scope,
                hooks,
                approved_rules,
                mcp_servers,
            });
        }
    }
    Ok(active)
}

pub(crate) fn selection_warnings(config: &Config, catalog: &Catalog) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    let selections = selections(config)?;
    for profile in &catalog.profiles {
        if profile.activation == Activation::Forced
            && !marketplace_trusted(config, &profile.marketplace)
            && !explicitly_selected(config, profile, ".")
            && !config
                .manifest
                .project
                .paths
                .iter()
                .any(|path| explicitly_selected(config, profile, &path.path))
        {
            warnings.push(format!(
                "Forced profile {} from {} requires explicit selection in Config",
                profile.id,
                crate::git_url::redact(&profile.marketplace)
            ));
        }
    }
    for active in activate(config, catalog)? {
        let selection = selections.iter().find(|entry| {
            entry.marketplace == active.profile.marketplace
                && entry.profile == active.profile.id
                && entry.scope == active.scope
        });
        for id in active
            .profile
            .ai_hooks
            .iter()
            .map(|hook| format!("ai:{}", hook.id))
            .chain(
                active
                    .profile
                    .git_hooks
                    .iter()
                    .filter(|_| active.scope == ".")
                    .map(|hook| format!("git:{}", hook.id)),
            )
        {
            if !active.hooks.contains(&id)
                && !selection.is_some_and(|entry| entry.excluded_hooks.contains(&id))
            {
                warnings.push(format!(
                    "Hook {id} from profile {} is unselected; review in Config",
                    active.profile.id
                ));
            }
        }
    }
    for entry in selections {
        let Some(profile) = catalog.profiles.iter().find(|profile| {
            profile.marketplace == entry.marketplace && profile.id == entry.profile
        }) else {
            if !catalog.skipped_marketplaces.contains(&entry.marketplace) {
                warnings.push(format!(
                    "Profile {} from {} is unavailable; review in Config",
                    entry.profile,
                    crate::git_url::redact(&entry.marketplace)
                ));
            }
            continue;
        };
        let trusted = marketplace_trusted(config, &entry.marketplace);
        let active = explicitly_selected(config, profile, &entry.scope)
            || (trusted && profile.activation == Activation::Forced && entry.scope == ".");
        if !trusted
            && (!entry.auto_hooks.is_empty()
                || !entry.auto_command_rules.is_empty()
                || !entry.auto_mcp_servers.is_empty())
        {
            warnings.push(format!("Trust-generated selections for {} from {} are no longer eligible; review in Config",
                entry.profile, crate::git_url::redact(&entry.marketplace)));
        }
        if !active {
            continue;
        }
        for id in entry.hooks.iter().chain(&entry.auto_hooks) {
            let exists = profile
                .ai_hooks
                .iter()
                .any(|hook| id == &format!("ai:{}", hook.id))
                || (entry.scope == "."
                    && profile
                        .git_hooks
                        .iter()
                        .any(|hook| id == &format!("git:{}", hook.id)));
            if !exists {
                warnings.push(format!(
                    "Selected hook {id} from {} in {} is unavailable",
                    entry.profile,
                    crate::git_url::redact(&entry.marketplace)
                ));
            }
        }
        for rule in entry.command_rules.iter().chain(&entry.auto_command_rules) {
            if !profile
                .command_rules
                .iter()
                .any(|current| current.normalized() == rule.normalized())
            {
                warnings.push(format!("Selected command rule {} from {} in {} changed or is unavailable; review in Config",
                    rule.command, entry.profile, crate::git_url::redact(&entry.marketplace)));
            }
        }
        for server in entry.mcp_servers.iter().chain(&entry.auto_mcp_servers) {
            if !profile.mcp_servers.contains(server) {
                warnings.push(format!(
                    "Selected MCP {} in profile {} changed or is unavailable; review in Config",
                    server.id, entry.profile
                ));
            }
        }
    }
    warnings.sort();
    warnings.dedup();
    Ok(warnings)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Invocation {
    scope: PathBuf,
    profile_root: PathBuf,
    command: String,
    command_windows: Option<String>,
}

fn asset_root(root: &Path, profile: &Profile) -> PathBuf {
    use sha2::{Digest, Sha256};
    let key = format!("{:x}", Sha256::digest(profile.marketplace.as_bytes()));
    root.join(".agentenv/profile-assets")
        .join(key)
        .join(&profile.id)
}

fn encode(invocation: &Invocation) -> Result<String> {
    let bytes = serde_json::to_vec(invocation).map_err(|e| err(11, e.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn execute(encoded: &str, args: &[String]) -> Result<i32> {
    if encoded.len() & 1 != 0 || !encoded.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(err(2, "Invalid profile hook invocation."));
    }
    let bytes = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
        .collect::<Vec<_>>();
    let invocation: Invocation = serde_json::from_slice(&bytes)
        .map_err(|e| err(2, format!("Invalid profile hook invocation: {e}")))?;
    let scope = canonical(&invocation.scope)?;
    let cwd = canonical(&std::env::current_dir().map_err(|e| err(2, e.to_string()))?)?;
    // Managed agents start at the repository root. Retain the selected invocation
    // directory for scoped hooks while respecting a native working directory change.
    let effective = if cwd.starts_with(&scope) {
        cwd
    } else if let Some(selected) = std::env::var_os("AGENTENV_HOOK_INVOCATION_DIR")
        .map(PathBuf::from)
        .and_then(|path| canonical(&path).ok())
        .filter(|path| path.starts_with(&scope) && path.starts_with(&cwd))
    {
        selected
    } else {
        return Ok(0);
    };
    #[cfg(windows)]
    let status = Command::new("cmd")
        .args([
            "/C",
            invocation
                .command_windows
                .as_deref()
                .unwrap_or(&invocation.command),
        ])
        .args(args)
        .current_dir(&effective)
        .env("AGENTENV_PROFILE_ROOT", &invocation.profile_root)
        .status();
    #[cfg(not(windows))]
    let status = Command::new("sh")
        .args(["-c", &invocation.command, "--"])
        .args(args)
        .current_dir(&effective)
        .env("AGENTENV_PROFILE_ROOT", &invocation.profile_root)
        .status();
    let status = status.map_err(|e| err(15, format!("Cannot run profile hook: {e}")))?;
    Ok(status.code().unwrap_or(1))
}

pub(crate) fn supports_hook_matcher(agent: &str, event: &str) -> bool {
    !matches!(event, "UserPromptSubmit" | "Stop") && !(agent == "codex" && event == "Interrupt")
}

/// Render the same scoped command for each applicable native agent.
pub(crate) fn ai_hook_settings(
    config: &Config,
    root: &Path,
    active: &[ActiveProfile],
    agent: &str,
) -> Result<Option<serde_json::Value>> {
    if !config.manifest.agents.iter().any(|a| a == agent) {
        return Ok(None);
    }
    let mut events: BTreeMap<String, Vec<serde_json::Value>> = BTreeMap::new();
    for profile in active {
        if !profile.profile.agents.is_empty() && !profile.profile.agents.iter().any(|a| a == agent)
        {
            continue;
        }
        let scope = if profile.scope == "." {
            root.to_path_buf()
        } else {
            root.join(&profile.scope)
        };
        for hook in &profile.profile.ai_hooks {
            if !profile.hooks.contains(&format!("ai:{}", hook.id))
                || (!hook.agents.is_empty() && !hook.agents.iter().any(|a| a == agent))
            {
                continue;
            }
            if !AI_EVENTS.contains(&hook.event.as_str()) {
                return Err(err(
                    11,
                    format!("Unsupported {agent} hook {} event {}", hook.id, hook.event),
                ));
            }
            if hook.matcher.is_some() && !supports_hook_matcher(agent, &hook.event) {
                return Err(err(
                    11,
                    format!(
                        "{agent} hook {}: {} does not support a matcher",
                        hook.id, hook.event
                    ),
                ));
            }
            let encoded = encode(&Invocation {
                scope: scope.clone(),
                profile_root: asset_root(root, &profile.profile),
                command: hook.command.clone(),
                command_windows: hook.command_windows.clone(),
            })?;
            let mut group = serde_json::json!({"hooks": [{"type": "command", "command": format!("agentenv _profile-hook {encoded}")}]});
            if let Some(matcher) = &hook.matcher {
                group["matcher"] = serde_json::Value::String(matcher.clone());
            }
            events.entry(hook.event.clone()).or_default().push(group);
        }
    }
    Ok((!events.is_empty()).then(|| serde_json::json!({"hooks": events})))
}

pub fn hook_artifacts(
    config: &Config,
    roots: &[PathBuf],
    active: &[ActiveProfile],
) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut artifacts = BTreeMap::new();
    let root = &roots[0];
    for profile in active {
        let destination = asset_root(root, &profile.profile);
        for (relative, bytes) in &profile.profile.assets {
            artifacts.insert(destination.join(relative), bytes.clone());
        }
    }
    if let Some(settings) = ai_hook_settings(config, root, active, "codex")? {
        let mut bytes = serde_json::to_vec_pretty(&settings).map_err(|e| err(11, e.to_string()))?;
        bytes.push(b'\n');
        artifacts.insert(root.join(".codex/hooks.json"), bytes);
    }
    let mut git_events: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for profile in active {
        for hook in &profile.profile.git_hooks {
            if !profile.hooks.contains(&format!("git:{}", hook.id)) {
                continue;
            }
            if profile.scope != "." {
                return Err(err(
                    11,
                    format!("Git hook {} may only be active at repository root", hook.id),
                ));
            }
            let encoded = encode(&Invocation {
                scope: root.clone(),
                profile_root: asset_root(root, &profile.profile),
                command: hook.command.clone(),
                command_windows: hook.command_windows.clone(),
            })?;
            git_events
                .entry(hook.event.clone())
                .or_default()
                .push(encoded);
        }
    }
    for (event, commands) in git_events {
        let mut script = String::from("#!/bin/sh\nset -e\n");
        for command in commands {
            script.push_str(&format!("agentenv _profile-hook {command} \"$@\"\n"));
        }
        artifacts.insert(
            root.join(".agentenv/git-hooks").join(event),
            script.into_bytes(),
        );
    }
    Ok(artifacts)
}
