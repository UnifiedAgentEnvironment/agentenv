mod defaults;
mod doctor;
mod home;
mod launch;
mod marketplaces;
mod native_rules;
mod plugins;

pub(crate) use defaults::{codex_hooks_enabled, preflight_hooks};
pub(crate) use doctor::agent_doctor;

pub use defaults::{
    claude_hooks_current, command_rules_current, preview_command_rules, preview_hooks,
    preview_project_settings,
};
pub use home::{agent_home, claude_home_clean, ensure_home};
pub use launch::{
    launch, launch_with_report, prepare_workspace, prepare_workspace_reporting,
    prepare_workspace_with_sources,
};
pub(crate) use marketplaces::atomic_json as write_runtime_state;
pub(crate) use marketplaces::cached_native_source;
pub use marketplaces::{marketplace_preview, retirement_preview};
pub use marketplaces::{marketplaces_current, preflight_marketplace_sources, sync_marketplaces};
pub use plugins::{pending_plugin_cleanup, plugin_preview, plugins_current, sync_plugins};
