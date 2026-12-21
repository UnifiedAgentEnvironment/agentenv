use agentenv::command_rules::{resolve, Decision};
use agentenv::{config, profiles};
use std::fs;
use std::path::{Path, PathBuf};

const MANIFEST: &str = r#"apiVersion: uae@v2
id: demo
name: Demo
projectLayout: single
agents: [codex, claude-code]
marketplaces:
  - {type: local, source: ../market, agentenv: true, trusted: true, plugins: false}
project:
  specification: {type: openspec, path: openspec}
  profiles: [{id: optional@market}]
  commandRules: [{command: git push, decision: allow}]
  paths:
    - path: frontend
      profiles: [{id: scoped@market}]
"#;

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir_all(&root).unwrap();
    let market = temp.path().join("market/.agentenv");
    write(
        &market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: market\nprofiles: [forced, optional, scoped]\n",
    );
    for (id, activation) in [
        ("forced", "forced"),
        ("optional", "optional"),
        ("scoped", "optional"),
    ] {
        write(&market.join(format!("profiles/{id}/profile.yaml")), &format!(
            "apiVersion: uae@v2\nid: {id}\nname: {id}\nactivation: {activation}\naiHooks:\n  - {{id: first, event: SessionStart, command: 'echo first'}}\n  - {{id: second, event: Stop, command: 'echo second'}}\ngitHooks:\n  - {{id: check, event: pre-commit, command: 'echo check'}}\ncommandRules:\n  - {{command: git push *, decision: deny, agents: [codex], justification: Review}}\n  - {{command: git merge, decision: ask}}\n  - {{command: git commit, decision: allow}}\n"));
    }
    write(&root.join(".agentenv/project.yaml"), MANIFEST);
    (temp, root)
}

fn load(root: &Path, manifest: &str) -> config::Config {
    config::validate_text(root, manifest).unwrap()
}

fn choices(config: &config::Config) -> Vec<profiles::Selection> {
    let catalog = profiles::catalog(config).unwrap();
    let mut selections = profiles::selections(config).unwrap();
    for profile in catalog {
        let scope = if profile.id == "scoped" {
            "frontend"
        } else {
            "."
        };
        let index = selections
            .iter()
            .position(|s| s.profile == profile.id && s.scope == scope)
            .unwrap_or_else(|| {
                selections.push(profiles::Selection::new(
                    profile.marketplace.clone(),
                    profile.id.clone(),
                    scope.into(),
                ));
                selections.len() - 1
            });
        let hooks = profile
            .ai_hooks
            .iter()
            .map(|h| format!("ai:{}", h.id))
            .chain(
                profile
                    .git_hooks
                    .iter()
                    .filter(|_| scope == ".")
                    .map(|h| format!("git:{}", h.id)),
            )
            .collect::<Vec<_>>();
        selections[index].refresh_defaults(&hooks, &profile.command_rules, true);
    }
    selections
}

#[test]
fn marketplace_flags_are_independent_and_default_to_false() {
    let (_temp, root) = fixture();
    let no_flags = MANIFEST.replace(
        ", agentenv: true, trusted: true, plugins: false",
        ", plugins: true",
    );
    let config = load(&root, &no_flags);
    assert!(!config.manifest.marketplaces[0].agentenv);
    assert!(!config.manifest.marketplaces[0].trusted);
    assert!(profiles::active(&config).unwrap().is_empty());
    let trusted_only = MANIFEST
        .replace("agentenv: true", "agentenv: false")
        .replace("plugins: false", "plugins: true");
    assert!(profiles::active(&load(&root, &trusted_only))
        .unwrap()
        .is_empty());
    let untrusted = MANIFEST.replace("trusted: true", "trusted: false");
    let active = profiles::active(&load(&root, &untrusted)).unwrap();
    assert!(active.iter().all(|p| p.profile.id != "forced"));
    assert!(active
        .iter()
        .all(|p| p.hooks.is_empty() && p.approved_rules.is_empty()));
    let serialized = config::serialize_manifest(serde_yaml::from_str(MANIFEST).unwrap()).unwrap();
    assert!(load(&root, &serialized).manifest.marketplaces[0].trusted);
    assert!(
        config::validate_text(&root, &MANIFEST.replace("trusted: true", "trusted: yes")).is_err()
    );
}

#[test]
fn saved_defaults_revocation_and_explicit_choices() {
    let (_temp, root) = fixture();
    let trusted = load(&root, MANIFEST);
    let active = profiles::active(&trusted).unwrap();
    assert!(active.iter().any(|p| p.profile.id == "forced"));
    assert!(active
        .iter()
        .all(|p| p.hooks.is_empty() && p.approved_rules.is_empty()));
    assert_eq!(
        resolve(&trusted, &active, "codex").rules[0].decision,
        Decision::Allow
    );

    let mut selections = choices(&trusted);
    let optional = selections
        .iter_mut()
        .find(|s| s.profile == "optional")
        .unwrap();
    let rule = optional.auto_command_rules[0].clone();
    optional.toggle_hook("ai:first", true);
    optional.toggle_hook("ai:second", true);
    optional.toggle_hook("ai:second", true);
    optional.toggle_rule(&rule, true);
    optional.toggle_rule(&rule, true);
    optional.refresh_defaults(
        &["ai:first".into(), "ai:second".into(), "git:check".into()],
        &profiles::catalog(&trusted)
            .unwrap()
            .into_iter()
            .find(|p| p.id == "optional")
            .unwrap()
            .command_rules,
        true,
    );
    assert!(!optional.hook_selected("ai:first", true));
    assert!(optional.hook_selected("ai:second", true));
    profiles::save_selections(&trusted, &selections).unwrap();

    let active = profiles::active(&trusted).unwrap();
    let scoped = active.iter().find(|p| p.profile.id == "scoped").unwrap();
    assert!(!scoped.hooks.iter().any(|h| h.starts_with("git:")));
    let resolved = resolve(&trusted, &active, "codex");
    assert!(resolved
        .rules
        .iter()
        .any(|r| r.command == "git push" && r.decision == Decision::Deny));
    assert!(resolved
        .activated_at_root
        .iter()
        .any(|s| s.contains("frontend")));
    assert!(!resolve(&trusted, &active, "claude-code")
        .rules
        .iter()
        .any(|r| r.command == "git push" && r.decision == Decision::Deny));

    let untrusted = load(&root, &MANIFEST.replace("trusted: true", "trusted: false"));
    let active = profiles::active(&untrusted).unwrap();
    assert!(active.iter().all(|p| p.profile.id != "forced"));
    let optional = active.iter().find(|p| p.profile.id == "optional").unwrap();
    assert!(optional.hooks.contains("ai:second"));
    assert!(!optional.hooks.contains("ai:first"));
    assert_eq!(optional.approved_rules.len(), 1);
    let scoped = active.iter().find(|p| p.profile.id == "scoped").unwrap();
    assert!(scoped.hooks.is_empty() && scoped.approved_rules.is_empty());

    let explicitly_forced = load(
        &root,
        &MANIFEST.replace("trusted: true", "trusted: false").replace(
            "profiles: [{id: optional@market}]",
            "profiles: [{id: optional@market}, {id: forced@market}]",
        ),
    );
    let active = profiles::active(&explicitly_forced).unwrap();
    assert!(active
        .iter()
        .find(|p| p.profile.id == "forced")
        .unwrap()
        .hooks
        .is_empty());
}

#[test]
fn changed_rules_and_new_hooks_wait_for_a_saved_selection() {
    let (temp, root) = fixture();
    let config = load(&root, MANIFEST);
    let mut selections = choices(&config);
    selections.retain(|entry| entry.profile == "forced");
    profiles::save_selections(&config, &selections).unwrap();
    let path = temp
        .path()
        .join("market/.agentenv/profiles/forced/profile.yaml");
    let original = fs::read_to_string(&path).unwrap();
    write(
        &path,
        &original
            .replace("justification: Review", "justification: Changed")
            .replace(
                "aiHooks:",
                "aiHooks:\n  - {id: added, event: PostToolUse, command: 'echo added'}",
            ),
    );
    let active = profiles::active(&config).unwrap();
    let forced = active.iter().find(|p| p.profile.id == "forced").unwrap();
    assert!(!forced.hooks.contains("ai:added"));
    assert!(!forced
        .approved_rules
        .iter()
        .any(|r| r.command.starts_with("git push")));
    let resolved = resolve(&config, &active, "codex");
    assert!(resolved
        .rules
        .iter()
        .any(|r| r.command == "git push" && r.decision == Decision::Allow));
    assert!(resolved.skipped.iter().any(|s| s.contains("git push")));
    let mut saved = selections;
    let item = saved.iter_mut().find(|s| s.profile == "forced").unwrap();
    let hooks = vec![
        "ai:first".into(),
        "ai:second".into(),
        "ai:added".into(),
        "git:check".into(),
    ];
    item.refresh_defaults(&hooks, &forced.profile.command_rules, true);
    profiles::save_selections(&config, &saved).unwrap();
    let active = profiles::active(&config).unwrap();
    let forced = active.iter().find(|p| p.profile.id == "forced").unwrap();
    assert!(forced.hooks.contains("ai:added"));
    assert!(forced
        .approved_rules
        .iter()
        .any(|r| r.command.starts_with("git push")));
}

#[test]
fn legacy_choices_do_not_activate_an_unselected_profile() {
    let (_temp, root) = fixture();
    let untrusted = load(&root, &MANIFEST.replace("trusted: true", "trusted: false"));
    write(&root.join(".agentenv/selections.yaml"), "apiVersion: uae@v2\nselections:\n  - {marketplace: ../market, profile: forced, scope: ., hooks: [ai:first]}\n  - {marketplace: ../market, profile: optional, scope: ., hooks: [ai:second], commandRules: [{command: git merge, decision: ask}]}\n");
    let active = profiles::active(&untrusted).unwrap();
    assert!(active.iter().all(|p| p.profile.id != "forced"));
    let optional = active.iter().find(|p| p.profile.id == "optional").unwrap();
    assert!(optional.hooks.contains("ai:second"));
    assert_eq!(optional.approved_rules.len(), 1);
}

#[test]
fn sync_preserves_dormant_forced_choices_and_clears_deselected_optional_profiles() {
    let (_temp, root) = fixture();
    let trusted = load(&root, MANIFEST);
    let mut saved = choices(&trusted);
    let forced = saved
        .iter_mut()
        .find(|entry| entry.profile == "forced")
        .unwrap();
    forced.automatic_profile = true;
    forced.toggle_hook("ai:first", true);
    forced.toggle_hook("ai:first", true);
    let optional = saved
        .iter_mut()
        .find(|entry| entry.profile == "optional")
        .unwrap();
    optional.toggle_hook("ai:first", true);
    profiles::save_selections(&trusted, &saved).unwrap();

    let revoked = load(
        &root,
        &MANIFEST
            .replace("trusted: true", "trusted: false")
            .replace("  profiles: [{id: optional@market}]\n", ""),
    );
    profiles::sync_manifest_selections(&revoked).unwrap();
    let saved = profiles::selections(&revoked).unwrap();
    assert!(saved.iter().all(|entry| entry.profile != "optional"));
    assert!(saved
        .iter()
        .any(|entry| entry.profile == "forced" && entry.hooks.contains(&"ai:first".into())));
    assert!(profiles::active(&revoked)
        .unwrap()
        .iter()
        .all(|p| p.profile.id != "forced"));

    let selected = load(
        &root,
        &MANIFEST.replace("trusted: true", "trusted: false").replace(
            "profiles: [{id: optional@market}]",
            "profiles: [{id: forced@market}]",
        ),
    );
    let active = profiles::active(&selected).unwrap();
    let forced = active.iter().find(|p| p.profile.id == "forced").unwrap();
    assert_eq!(forced.hooks.len(), 1);
    assert!(forced.hooks.contains("ai:first"));
    assert!(forced.approved_rules.is_empty());
}
