mod diagnostics;
mod directories;
mod parser;
mod source;
mod types;
mod version;

pub(crate) use diagnostics::ConfigSource;
pub use directories::prepare_private_directories;
pub use parser::load_for_apply;
pub use parser::{
    load, normalize_manifest, public_manifest, serialize_manifest, valid_identifier, validate_text,
};
pub(crate) use source::local_repository_path;
pub use source::{
    canonical, git_source, inside, local_repository, marketplace_source, repository_source,
    safe_relative,
};
pub use types::{
    Config, DocumentSource, Documentation, EnvVar, GitSource, Manifest, Marketplace,
    MarketplaceType, Plugin, ProfileDeclaration, Project, ProjectPath, Repository,
    SkillDeclaration, SpecSystem, Specification,
};

pub(crate) use version::version_matches;
