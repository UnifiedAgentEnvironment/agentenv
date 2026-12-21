use agentenv::command_rules::{resolve, CommandRule, Decision};
use agentenv::{config, profiles};
use std::fs;
use std::path::Path;

const MANIFEST: &str = "apiVersion: uae@v2\nid: demo\nname: Demo\nprojectLayout: single\nagents: [codex, claude-code]\nmarketplaces:\n  - {type: local, source: ../market, agentenv: true, trusted: true, plugins: false}\nproject:\n  specification: {type: openspec, path: openspec}\n  profiles:\n    - id: optional@market\n  commandRules:\n    - {command: git push, decision: allow}\n    - {command: 'git add *', decision: allow, agents: [codex]}\n  paths:\n    - path: frontend\n      profiles:\n        - id: scoped@market\n";

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let market = temp.path().join("market/.agentenv");
    write(
        &market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: market\nprofiles: [forced, optional, scoped]\n",
    );
    for (id, body) in [
        ("forced", "activation: forced\ncommandRules:\n  - {command: 'git push *', decision: deny, justification: Review first}\n"),
        ("optional", "activation: optional\ncommandRules:\n  - {command: 'git commit *', decision: allow, agents: [claude-code]}\n  - {command: git merge, decision: ask}\n"),
        ("scoped", "activation: optional\ncommandRules:\n  - {command: npm publish, decision: deny}\n"),
    ] {
        write(&market.join(format!("profiles/{id}/profile.yaml")), &format!("apiVersion: uae@v2\nid: {id}\nname: {id}\n{body}"));
    }
    write(&temp.path().join("project/.agentenv/selections.yaml"), "apiVersion: uae@v2\nselections:\n  - marketplace: ../market\n    profile: forced\n    scope: .\n    commandRules: [{command: 'git push *', decision: deny, justification: Review first}]\n  - marketplace: ../market\n    profile: optional\n    scope: .\n    hooks: []\n    commandRules:\n      - {command: git commit, decision: allow, agents: [claude-code]}\n      - {command: git merge, decision: ask}\n  - {marketplace: ../market, profile: scoped, scope: frontend, commandRules: [{command: npm publish, decision: deny}]}\n");
    temp
}

#[test]
fn marketplace_catalog_ignores_the_legacy_filename_and_rejects_invalid_yaml() {
    let temp = fixture();
    let config = config::validate_text(&temp.path().join("project"), MANIFEST).unwrap();
    assert!(profiles::catalog(&config).is_ok());
    let directory = temp.path().join("market/.agentenv");
    fs::rename(
        directory.join("marketplace.yaml"),
        directory.join("config.yaml"),
    )
    .unwrap();
    assert!(profiles::catalog(&config).unwrap().is_empty());
    assert!(profiles::active(&config).unwrap().is_empty());

    write(&directory.join("marketplace.yaml"), "profiles: [");
    let error = profiles::catalog(&config).unwrap_err();
    assert!(error.message.contains("marketplace.yaml"), "{error}");
}

#[test]
fn validates_literal_prefixes_and_rejects_shell_syntax() {
    for command in [
        "git add",
        "git add *",
        "npm run test",
        "git --version",
        "tool --flag=value",
    ] {
        let rule = CommandRule {
            command: command.into(),
            decision: Decision::Allow,
            agents: None,
            justification: None,
        };
        assert!(rule.validate().is_ok(), "{command}");
    }
    for command in [
        "",
        "*",
        "git * add",
        "git add*",
        "git add * *",
        "git 'add'",
        "git add; echo",
        "FOO=x git",
        "git $(pwd)",
        "git add\nother",
        "git > file",
        "git # comment",
    ] {
        let rule = CommandRule {
            command: command.into(),
            decision: Decision::Allow,
            agents: None,
            justification: None,
        };
        assert!(rule.validate().is_err(), "{command}");
    }
    let mut rule: CommandRule =
        serde_yaml::from_str("command: git add\ndecision: allow\nagents: []").unwrap();
    assert!(rule.validate().is_err());
    rule.agents = Some(vec!["codex".into(), "codex".into()]);
    assert!(rule.validate().is_err());
    assert!(
        serde_yaml::from_str::<CommandRule>("command: git add\ndecision: allow\ntypo: true")
            .is_err()
    );
    assert!(serde_yaml::from_str::<CommandRule>("command: git add\ndecision: permit").is_err());
}

#[test]
fn resolves_scopes_approvals_and_conflicts_per_agent() {
    let temp = fixture();
    let root = temp.path().join("project");
    let config = config::validate_text(&root, MANIFEST).unwrap();
    let active = profiles::active(&config).unwrap();
    let codex = resolve(&config, &active, "codex");
    assert!(codex
        .rules
        .iter()
        .any(|r| r.command == "git push" && r.decision == Decision::Deny));
    assert!(codex
        .rules
        .iter()
        .any(|r| r.command == "git add" && r.decision == Decision::Allow));
    assert!(codex
        .rules
        .iter()
        .any(|r| r.command == "git merge" && r.decision == Decision::Ask));
    assert!(!codex.rules.iter().any(|r| r.command == "git commit"));
    assert!(codex
        .rules
        .iter()
        .any(|r| r.command == "npm publish" && r.decision == Decision::Deny));
    assert!(codex
        .activated_at_root
        .iter()
        .any(|s| s.contains("npm publish") && s.contains("frontend")));
    assert!(!codex.skipped.iter().any(|s| s.contains("path-only")));
    let claude = resolve(&config, &active, "claude-code");
    assert!(claude
        .rules
        .iter()
        .any(|r| r.command == "git commit" && r.decision == Decision::Allow));
    assert!(!claude.rules.iter().any(|r| r.command == "git add"));

    let mut changed = active.clone();
    changed
        .iter_mut()
        .find(|p| p.profile.id == "optional")
        .unwrap()
        .approved_rules[0]
        .command = "git commit --amend".into();
    let result = resolve(&config, &changed, "claude-code");
    assert!(!result.rules.iter().any(|r| r.command == "git commit"));
    assert!(result
        .skipped
        .iter()
        .any(|s| s.contains("Unselected or changed")));
    changed.reverse();
    assert_eq!(
        resolve(&config, &changed, "claude-code").rules,
        result.rules
    );

    let stale = config::validate_text(
        &root,
        &MANIFEST.replace("    - id: optional@market\n", "    []\n"),
    )
    .unwrap();
    assert!(!resolve(&stale, &active, "claude-code")
        .rules
        .iter()
        .any(|r| r.command == "git commit"));
}

#[test]
fn path_profile_allow_is_applied_at_root_for_matching_agents() {
    let temp = fixture();
    let config = config::validate_text(&temp.path().join("project"), MANIFEST).unwrap();
    let mut active = profiles::active(&config).unwrap();
    let rule: CommandRule =
        serde_yaml::from_str("command: npx playwright test *\ndecision: allow\nagents: [codex]")
            .unwrap();
    let scoped = active
        .iter_mut()
        .find(|p| p.profile.id == "scoped")
        .unwrap();
    scoped.approved_rules.push(rule.clone());
    scoped.profile.command_rules.push(rule.clone());
    let result = resolve(&config, &active, "codex");
    assert!(result
        .rules
        .iter()
        .any(|r| r.command == rule.normalized().command && r.decision == Decision::Allow));
    assert!(result
        .activated_at_root
        .iter()
        .any(|s| s.contains(&rule.command) && s.contains("frontend")));
    assert!(!result.skipped.iter().any(|s| s.contains(&rule.command)));
    assert!(!resolve(&config, &active, "claude-code")
        .rules
        .iter()
        .any(|r| r.command == rule.normalized().command));
}

#[test]
fn manifest_round_trips_and_rejects_path_rules() {
    let temp = fixture();
    let root = temp.path().join("project");
    let raw = serde_yaml::from_str(MANIFEST).unwrap();
    let serialized = config::serialize_manifest(raw).unwrap();
    let parsed = config::validate_text(&root, &serialized).unwrap();
    assert_eq!(parsed.manifest.project.command_rules.len(), 2);
    let invalid = MANIFEST.replace(
        "    - path: frontend\n",
        "    - path: frontend\n      commandRules: []\n",
    );
    assert!(config::validate_text(&root, &invalid).is_err());
    let invalid = MANIFEST.replace("git push, decision", "git * push, decision");
    assert!(config::validate_text(&root, &invalid).is_err());
}

#[test]
fn validates_all_selection_snapshots() {
    let temp = fixture();
    let root = temp.path().join("project");
    let config = config::validate_text(&root, MANIFEST).unwrap();
    let mut selections = profiles::selections(&config).unwrap();
    selections[0].command_rules[0].decision = Decision::Deny;
    assert!(profiles::save_selections(&config, &selections).is_ok());
    selections[0].command_rules[0].command = "git * push".into();
    assert!(profiles::save_selections(&config, &selections).is_err());
    write(&temp.path().join("market/.agentenv/profiles/forced/profile.yaml"),
        "apiVersion: uae@v2\nid: forced\nname: Forced\nactivation: forced\ncommandRules:\n  - {command: 'git * push', decision: deny}\n");
    assert!(profiles::active(&config).is_err());
}
