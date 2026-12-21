use crate::command_rules::{CommandRule, Decision};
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
use std::sync::OnceLock;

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
    pub catalog_order: usize,
    pub ai_hooks: Vec<AiHook>,
    pub git_hooks: Vec<GitHook>,
    #[serde(default)]
    pub command_rules: Vec<CommandRule>,
    pub assets: BTreeMap<PathBuf, Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Selection {
    pub marketplace: String,
    pub profile: String,
    pub scope: String,
    #[serde(default)]
    pub hooks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command_rules: Vec<CommandRule>,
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
            return Err(err(
                11,
                format!(
                    "Git {} failed for {subject} at {reference}: {}\nNext: {help}",
                    args[0],
                    String::from_utf8_lossy(&output.stderr).trim()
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
        "claude-code" => validate_claude_settings(text),
        _ => Err(format!("Unsupported agent {agent}")),
    }
}

fn validate_claude_settings(text: &str) -> std::result::Result<(), String> {
    static VALIDATOR: OnceLock<std::result::Result<jsonschema::Validator, String>> =
        OnceLock::new();
    let validator = VALIDATOR.get_or_init(|| {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../assets/claude-code-settings.schema.json"))
                .map_err(|error| error.to_string())?;
        jsonschema::options()
            .with_draft(jsonschema::Draft::Draft7)
            .build(&schema)
            .map_err(|error| error.to_string())
    });
    let validator = validator.as_ref().map_err(Clone::clone)?;
    let settings: serde_json::Value =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    validator
        .validate(&settings)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn claude_settings_validate_known_keys_and_reject_unknown_or_invalid_values() {
        for settings in [
            r#"{"theme":"auto"}"#,
            r#"{"theme":"dark"}"#,
            r#"{"theme":"custom:midnight"}"#,
            r#"{"cleanupPeriodDays":30}"#,
        ] {
            assert!(
                validate_native_settings("claude-code", settings).is_ok(),
                "{settings}"
            );
        }

        for settings in [
            r#"{"unknownSetting":true}"#,
            r#"{"theme":"sepia"}"#,
            r#"{"cleanupPeriodDays":0}"#,
        ] {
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
                return Err(err(11, format!("Legacy shared snippet {} must be moved to agents/codex/AGENTS.md or agents/claude-code/CLAUDE.md", snippet_file.display())));
            }
            let mut agent_files = BTreeMap::new();
            for agent in ["codex", "claude-code"] {
                let (instructions, settings) = agent_filenames(agent).expect("supported agent");
                let dir = directory.join("agents").join(agent);
                let instructions = optional_profile_file(&dir.join(instructions), &root)?;
                let settings = optional_profile_file(&dir.join(settings), &root)?;
                if let Some(text) = &settings {
                    validate_native_settings(agent, text).map_err(|e| {
                        err(
                            11,
                            format!(
                                "Invalid {}: {e}",
                                dir.join(agent_filenames(agent).expect("supported agent").1)
                                    .display()
                            ),
                        )
                    })?;
                }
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
                catalog_order: catalog.profiles.len(),
                ai_hooks: profile.ai_hooks,
                git_hooks: profile.git_hooks,
                command_rules: profile.command_rules,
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
    for rule in &entry.command_rules {
        rule.validate().map_err(|message| {
            err(
                11,
                format!(
                    "Invalid command-rule approval in {}: {message}",
                    path.display()
                ),
            )
        })?;
        if entry.scope != "." || rule.decision != Decision::Allow {
            return Err(err(
                11,
                format!(
                    "Command-rule approvals must be root-scoped allow rules in {}",
                    path.display()
                ),
            ));
        }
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
                .find(|market| {
                    market
                        .source
                        .rsplit('/')
                        .next()
                        .unwrap_or(&market.source)
                        .trim_end_matches(".git")
                        == name
                })
                .ok_or_else(|| {
                    err(
                        11,
                        format!("Profile {} names an unknown Marketplace", declaration.id),
                    )
                })?;
            if seen.insert((market.source.clone(), id.to_owned(), scope.to_owned())) {
                result.push(Selection {
                    marketplace: market.source.clone(),
                    profile: id.to_owned(),
                    scope: scope.to_owned(),
                    hooks: Vec::new(),
                    command_rules: Vec::new(),
                });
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
                .find(|market| {
                    market
                        .source
                        .rsplit('/')
                        .next()
                        .unwrap_or(&market.source)
                        .trim_end_matches(".git")
                        == name
                })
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
                .unwrap_or(Selection {
                    marketplace: market.source.clone(),
                    profile: id.to_owned(),
                    scope: scope.to_owned(),
                    hooks: Vec::new(),
                    command_rules: Vec::new(),
                });
            selected.scope = scope.to_owned();
            desired.push(selected);
        }
    }
    save_selections(config, &desired)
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
    let profiles = &catalog.profiles;
    let selected = selections(config)?;
    let mut active = Vec::new();
    let mut known = BTreeMap::new();
    for p in profiles {
        known.insert((p.marketplace.as_str(), p.id.as_str()), p);
    }
    for p in profiles
        .iter()
        .filter(|p| p.activation == Activation::Forced)
    {
        let hooks = p
            .ai_hooks
            .iter()
            .map(|h| format!("ai:{}", h.id))
            .chain(p.git_hooks.iter().map(|h| format!("git:{}", h.id)))
            .collect();
        active.push(ActiveProfile {
            profile: p.clone(),
            scope: ".".into(),
            hooks,
            approved_rules: Vec::new(),
        });
    }
    for selection in selected {
        let Some(p) = known.get(&(selection.marketplace.as_str(), selection.profile.as_str()))
        else {
            if catalog
                .skipped_marketplaces
                .contains(&selection.marketplace)
            {
                continue;
            }
            return Err(err(11, format!("Selected profile {} from {} is missing. Run agentenv config to revise private selections.", selection.profile, selection.marketplace)));
        };
        if p.activation == Activation::Forced {
            if selection.scope == "." {
                continue;
            }
            return Err(err(
                11,
                format!("Forced profile {} can only be global", p.id),
            ));
        }
        if selection.scope != "."
            && !config
                .manifest
                .project
                .paths
                .iter()
                .any(|path| path.path == selection.scope)
        {
            return Err(err(
                11,
                format!("Profile {} names unknown scope {}", p.id, selection.scope),
            ));
        }
        if selection.scope != "." && selection.hooks.iter().any(|id| id.starts_with("git:")) {
            return Err(err(
                11,
                format!(
                    "Git hooks from profile {} can only be selected at repository root",
                    p.id
                ),
            ));
        }
        let allowed = p
            .ai_hooks
            .iter()
            .map(|h| format!("ai:{}", h.id))
            .chain(p.git_hooks.iter().map(|h| format!("git:{}", h.id)))
            .collect::<BTreeSet<_>>();
        active.push(ActiveProfile {
            profile: (*p).clone(),
            scope: selection.scope,
            hooks: selection
                .hooks
                .into_iter()
                .filter(|id| allowed.contains(id))
                .collect(),
            approved_rules: selection.command_rules,
        });
    }
    Ok(active)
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
