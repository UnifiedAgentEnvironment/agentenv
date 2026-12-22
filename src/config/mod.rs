mod diagnostics;
mod directories;
mod parser;
mod source;
mod types;
mod version;

pub const API_VERSION: &str = "uae@v2";
pub const PROJECT_MANIFEST: &str = ".agentenv/project.yaml";

pub fn project_manifest(root: &std::path::Path) -> std::path::PathBuf {
    root.join(".agentenv").join("project.yaml")
}

pub(crate) use diagnostics::ConfigSource;
pub(crate) use directories::specification_trees;
pub use directories::{prepare_specification_directories, specification_directory_plan};
pub(crate) use parser::valid_native_name;
pub use parser::{
    load, normalize_manifest, public_manifest, serialize_manifest, valid_identifier, validate_text,
};
pub(crate) use source::{
    agent_directory, local_repository_path, read_agent_file, safe_git_directory,
};
pub use source::{
    canonical, git_source, inside, local_repository, marketplace_source, repository_source,
    safe_relative,
};
pub use types::{
    Config, DocumentSource, Documentation, EnvVar, GitSource, Manifest, Marketplace,
    MarketplaceType, Plugin, ProfileDeclaration, Project, ProjectLayout, ProjectPath, Repository,
    SkillDeclaration, SpecSystem, Specification, SpecificationLocation,
};

pub(crate) use version::version_matches;
