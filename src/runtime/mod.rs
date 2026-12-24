mod codex_mutation;
mod defaults;
mod doctor;
mod home;
mod launch;
mod managed_settings;
mod mcp;
pub use mcp::preview as preview_mcp;
pub(crate) use mcp::{
    codex_disabled as codex_disabled_plugin_mcp, legacy_disabled as legacy_disabled_plugin_mcp,
    plugin_key as plugin_mcp_key,
};
mod marketplaces;
mod native_rules;
mod plugins;

pub(crate) use defaults::{codex_hooks_enabled, preflight_hooks};
pub(crate) use doctor::agent_doctor;

pub use defaults::{
    claude_hooks_current, command_rules_current, preview_command_rules, preview_defaults,
    preview_hooks,
};
pub use home::{
    agent_home, claude_settings_clean, ensure_home, migrate_project_storage,
    storage_migration_pending, storage_structure_current, validate_storage_migration,
};
pub use launch::{
    launch, launch_with_report, prepare_workspace, prepare_workspace_reporting,
    prepare_workspace_with_sources,
};
pub(crate) use marketplaces::atomic_json as write_runtime_state;
pub(crate) use marketplaces::cached_native_source;
pub use marketplaces::{marketplace_preview, retirement_preview};
pub use marketplaces::{marketplaces_current, preflight_marketplace_sources, sync_marketplaces};
pub use plugins::{pending_plugin_cleanup, plugin_preview, plugins_current, sync_plugins};

/// Whether a registered project still contains legacy storage or native settings.
pub fn project_migration_needed(config: &crate::config::Config) -> bool {
    storage_migration_pending(&config.root) || defaults::legacy_settings_present(config)
}
