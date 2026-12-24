use crate::{err, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectLayout {
    Single,
    #[default]
    Dual,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecificationLocation {
    #[default]
    Config,
    Code,
}

impl Manifest {
    pub fn specification_location(&self) -> SpecificationLocation {
        self.specification_location.unwrap_or_default()
    }

    pub fn specification_in_checkout(&self) -> bool {
        self.layout == ProjectLayout::Single
            || self.specification_location() == SpecificationLocation::Code
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub kind: Option<String>,
    #[serde(rename = "apiVersion")]
    pub api_version: String,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_project_version")]
    pub version: String,
    #[serde(default, rename = "projectLayout")]
    pub layout: ProjectLayout,
    #[serde(rename = "specificationLocation")]
    pub specification_location: Option<SpecificationLocation>,
    #[serde(default = "default_agents")]
    pub agents: Vec<String>,
    #[serde(default)]
    pub marketplaces: Vec<Marketplace>,
    pub project: Project,
}
fn default_project_version() -> String {
    "0.1.0".into()
}
fn default_agents() -> Vec<String> {
    vec!["codex".into(), "claude-code".into()]
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marketplace {
    #[serde(rename = "type")]
    pub source_type: MarketplaceType,
    pub source: String,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub sparse: Option<String>,
    #[serde(default)]
    pub agentenv: bool,
    #[serde(default)]
    pub trusted: bool,
    #[serde(default = "default_plugins")]
    pub plugins: bool,
    #[serde(default)]
    pub agents: Vec<String>,
    #[serde(default)]
    pub artefacts: Vec<String>,
}
impl Marketplace {
    pub fn plugin_enabled(&self) -> bool {
        self.plugins
    }
}

fn default_plugins() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum MarketplaceType {
    Local,
    Github,
    Remote,
    Marketplace,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub repository: Option<Repository>,
    #[serde(rename = "environmentVariables", default)]
    pub environment_variables: Vec<EnvVar>,
    pub specification: Specification,
    #[serde(default = "default_documentation")]
    pub documentation: Option<Documentation>,
    #[serde(default)]
    pub plugins: Vec<Plugin>,
    #[serde(default)]
    pub skills: Vec<SkillDeclaration>,
    #[serde(default)]
    pub paths: Vec<ProjectPath>,
    #[serde(default)]
    pub profiles: Vec<ProfileDeclaration>,
    #[serde(default, rename = "commandRules")]
    pub command_rules: Vec<crate::command_rules::CommandRule>,
    #[serde(default, rename = "mcpServers")]
    pub mcp_servers: Vec<crate::mcp::Server>,
    #[serde(default, rename = "pluginMcpServers")]
    pub plugin_mcp_servers: Vec<crate::mcp::PluginServer>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileDeclaration {
    pub id: String,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Documentation {
    #[serde(default = "default_arc42")]
    pub arc42: DocumentSource,
    #[serde(default = "default_adr")]
    pub adr: DocumentSource,
    #[serde(default = "default_project_documentation", alias = "custom")]
    pub project: DocumentSource,
}
fn default_project_documentation() -> DocumentSource {
    DocumentSource {
        enabled: true,
        path: "docs/project".into(),
    }
}
fn default_documentation() -> Option<Documentation> {
    Some(Documentation {
        arc42: DocumentSource {
            enabled: false,
            ..default_arc42()
        },
        adr: DocumentSource {
            enabled: false,
            ..default_adr()
        },
        project: default_project_documentation(),
    })
}
fn default_arc42() -> DocumentSource {
    DocumentSource {
        enabled: true,
        path: "docs/arc42".into(),
    }
}
fn default_adr() -> DocumentSource {
    DocumentSource {
        enabled: true,
        path: "docs/adr".into(),
    }
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentSource {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub path: String,
}
impl Default for DocumentSource {
    fn default() -> Self {
        Self {
            enabled: true,
            path: String::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    #[serde(rename = "type")]
    pub source_type: MarketplaceType,
    pub source: String,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvVar {
    pub key: String,
    pub value: serde_yaml::Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Specification {
    pub path: String,
    #[serde(rename = "type")]
    pub system: SpecSystem,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SpecSystem {
    Openspec,
    Speckit,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectPath {
    pub path: String,
    #[serde(rename = "environmentVariables", default)]
    pub environment_variables: Vec<EnvVar>,
    #[serde(default)]
    pub skills: Vec<SkillDeclaration>,
    #[serde(default)]
    pub profiles: Vec<ProfileDeclaration>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillDeclaration {
    #[serde(rename = "type")]
    pub source_type: MarketplaceType,
    pub source: String,
    pub name: String,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub sparse: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub id: String,
    pub version: Option<String>,
    #[serde(default)]
    pub agents: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub root: PathBuf,
    pub manifest: Manifest,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitSource {
    pub source: String,
    pub repository: String,
    pub reference: Option<String>,
}

impl Config {
    pub fn specification_root<'a>(&'a self, target: &'a std::path::Path) -> &'a std::path::Path {
        if self.manifest.specification_location() == SpecificationLocation::Code {
            target
        } else {
            &self.root
        }
    }
}

impl EnvVar {
    pub fn string_value(&self) -> Result<String> {
        match &self.value {
            serde_yaml::Value::String(value) => Ok(value.clone()),
            serde_yaml::Value::Number(value) => Ok(value.to_string()),
            serde_yaml::Value::Bool(value) => Ok(value.to_string()),
            _ => Err(err(
                11,
                format!(
                    "Environment variable {} needs a string, number, or boolean value",
                    self.key
                ),
            )),
        }
    }
}
