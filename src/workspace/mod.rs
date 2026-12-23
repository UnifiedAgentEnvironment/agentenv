mod diagnostics;
mod guidance;
mod hook_settings;
mod mapping;
mod relocation;
mod skills;
mod state;

pub(crate) use diagnostics::check_installed;
pub use diagnostics::{
    doctor, doctor_installed, doctor_installed_reporting, doctor_reporting, doctor_with_progress,
    DOCTOR_PHASES,
};
pub(crate) use guidance::{empty_instruction_templates, is_instruction_template};
pub use mapping::agent_home_excluded;
pub(crate) use mapping::exclude_agent_homes;
pub use mapping::{
    apply, apply_reporting, apply_with_progress, apply_with_sources, resolve_target,
    validate_checkout,
};
pub(crate) use mapping::{read_copy, remove_copy, validate_parent, write_copy};
pub use relocation::{execute_specification_move, plan_specification_move};
pub(crate) use skills::{description_in_source, previous_skill_source, skill_metadata};
pub use state::{
    begin_migration, cleanup, cleanup_reporting, cleanup_with_progress, discover, finish_migration,
    get, id, init, list, migration_pending, path_status, preview, state_dir, validate_binding,
    Link, Workspace, CLEANUP_PHASES,
};

fn available_config(config: &crate::config::Config) -> crate::config::Config {
    let mut available = config.clone();
    available.manifest.agents.retain(|agent| {
        crate::find_executable(if agent == "claude-code" {
            "claude"
        } else {
            "codex"
        })
        .is_some()
    });
    available.manifest.project.plugins.retain(|plugin| {
        plugin.agents.is_empty()
            || plugin
                .agents
                .iter()
                .any(|agent| available.manifest.agents.contains(agent))
    });
    available
}

fn available_profiles(
    config: &crate::config::Config,
    profiles: Vec<crate::profiles::ActiveProfile>,
) -> Vec<crate::profiles::ActiveProfile> {
    profiles
        .into_iter()
        .filter(|profile| {
            profile.profile.agents.is_empty()
                || profile
                    .profile
                    .agents
                    .iter()
                    .any(|agent| config.manifest.agents.contains(agent))
        })
        .collect()
}
