use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

struct Fixture {
    _tmp: TempDir,
    home: PathBuf,
    repo: PathBuf,
    private: PathBuf,
    bin: PathBuf,
}

impl Fixture {
    fn new(modules: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let repo = tmp.path().join("code");
        let private = tmp.path().join("private");
        let bin = tmp.path().join("bin");
        for path in [
            &home,
            &repo,
            &private,
            &bin,
            &private.join(".agentenv"),
            &private.join("openspec"),
            &private.join(".agentenv/agents/codex"),
            &private.join(".agentenv/agents/claude-code"),
        ] {
            fs::create_dir_all(path).unwrap();
        }
        install_fake_agent_clis(&bin);
        if modules {
            for name in ["frontend", "backend"] {
                fs::create_dir_all(repo.join(name)).unwrap();
            }
        }
        fs::write(
            private.join(".agentenv/agents/AGENTS.md"),
            "Private shared rules\n",
        )
        .unwrap();
        assert!(Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args([
                "remote",
                "add",
                "origin",
                "https://github.com/acme/demo.git"
            ])
            .status()
            .unwrap()
            .success());
        let f = Self {
            _tmp: tmp,
            home,
            repo,
            private,
            bin,
        };
        f.write_manifest(&format!("apiVersion: uae@v2\nid: example\nname: Example Project\nagents: [codex, claude-code]\nmarketplaces: []\nproject:\n  repository:\n    type: github\n    source: acme/demo\n    ref: main\n  environmentVariables:\n    - key: PROJECT_FLAG\n      value: 1\n  specification:\n    path: openspec\n    type: openspec\n  paths:{}\n", if modules { "\n    - path: frontend\n      environmentVariables:\n        - key: MODULE_FLAG\n          value: frontend\n    - path: backend" } else { " []" }));
        f
    }
    fn write_manifest(&self, text: &str) {
        fs::write(self.private.join(".agentenv/project.yaml"), text).unwrap();
    }
    fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        let paths = std::env::join_paths(std::iter::once(self.bin.clone()).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        ))
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_agentenv"))
            .args(args)
            .current_dir(cwd)
            .env("AGENTENV_USER_HOME", &self.home)
            .env("PATH", paths)
            .output()
            .unwrap()
    }
    fn run_loaded(&self, cwd: &Path, args: &[&str]) -> Output {
        let paths = std::env::join_paths(std::iter::once(self.bin.clone()).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        ))
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_agentenv"))
            .args(args)
            .current_dir(cwd)
            .env("AGENTENV_USER_HOME", &self.home)
            .env(
                "AGENTENV_WORKSPACE_ID",
                agentenv::workspace::id(&agentenv::config::canonical(&self.private).unwrap())
                    .unwrap(),
            )
            .env("PATH", paths)
            .output()
            .unwrap()
    }
    fn json(&self, cwd: &Path, args: &[&str]) -> Value {
        let output = self.run(cwd, args);
        assert!(
            output.status.success(),
            "stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["schemaVersion"], "2.0.0");
        value
    }
    fn trust_marketplaces(&self) {
        let path = self.private.join(".agentenv/project.yaml");
        let text = fs::read_to_string(&path).unwrap();
        if text.contains("trusted: true") {
            return;
        }
        let text = text
            .lines()
            .map(|line| {
                if line.contains("agentenv: true,") {
                    line.replace("agentenv: true,", "agentenv: true, trusted: true,")
                } else if line.trim() == "agentenv: true" {
                    format!("{line}\n    trusted: true")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        self.write_manifest(&text);
    }

    // Simulate reviewing and saving the trusted forced profile defaults in Config.
    fn trust_and_select_forced_profiles(&self) {
        self.trust_marketplaces();
        let config = agentenv::config::load(&self.private).unwrap();
        let catalog = agentenv::profiles::catalog(&config).unwrap();
        let mut selections = agentenv::profiles::selections(&config).unwrap();
        for profile in catalog
            .iter()
            .filter(|profile| profile.activation == agentenv::profiles::Activation::Forced)
        {
            let index = selections.iter().position(|selection| {
                selection.marketplace == profile.marketplace
                    && selection.profile == profile.id
                    && selection.scope == "."
            });
            let index = index.unwrap_or_else(|| {
                selections.push(agentenv::profiles::Selection::new(
                    profile.marketplace.clone(),
                    profile.id.clone(),
                    ".".into(),
                ));
                selections.len() - 1
            });
            let hooks: Vec<_> = profile
                .ai_hooks
                .iter()
                .map(|hook| format!("ai:{}", hook.id))
                .chain(
                    profile
                        .git_hooks
                        .iter()
                        .map(|hook| format!("git:{}", hook.id)),
                )
                .collect();
            selections[index].refresh_defaults(&hooks, &profile.command_rules, true);
        }
        agentenv::profiles::save_selections(&config, &selections).unwrap();
    }

    #[cfg(unix)]
    fn select_profile(&self, selector: &str, scope: &str) {
        let text = fs::read_to_string(self.private.join(".agentenv/project.yaml")).unwrap();
        let text = if scope == "." {
            text.replace(
                "  paths:",
                &format!("  profiles:\n    - id: {selector}\n  paths:"),
            )
        } else {
            text.replace(
                &format!("    - path: {scope}\n"),
                &format!("    - path: {scope}\n      profiles:\n        - id: {selector}\n"),
            )
        };
        self.write_manifest(&text);
    }
    fn apply(&self) -> Value {
        self.json(
            &self.private,
            &["--json", "apply", "--target", self.repo.to_str().unwrap()],
        )
    }
}

#[test]
fn version_reports_the_complete_release_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_agentenv"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    let version = String::from_utf8(output.stdout).unwrap();
    assert!(version.starts_with(&format!("{} - hash: ", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn apply_checks_local_sources_before_creating_a_target_checkout() {
    let f = Fixture::new(false);
    let target = f.private.join("unprepared-target");
    f.write_manifest(&manifest_text(&f).replace(
        "marketplaces: []",
        "marketplaces:\n  - {type: local, source: missing-market}",
    ));
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", target.to_str().unwrap()],
    );
    assert_eq!(output.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("missing-market"));
    assert!(error["context"]["help"]
        .as_str()
        .unwrap()
        .contains("Restore the local source directory"));
    assert!(!target.exists());
}

#[test]
fn workspace_state_upgrades_legacy_schema_and_rejects_unknown_versions() {
    let f = Fixture::new(false);
    f.apply();
    let id = agentenv::workspace::id(&agentenv::config::canonical(&f.private).unwrap()).unwrap();
    let path = f
        .home
        .join(".agentenv/workspaces")
        .join(id)
        .join("workspace.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(state["schemaVersion"], "2.0.0");
    state["schemaVersion"] = "1.0.0".into();
    state.as_object_mut().unwrap().remove("projectLayout");
    state
        .as_object_mut()
        .unwrap()
        .remove("specificationLocation");
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();

    f.json(&f.private, &["--json", "apply"]);
    let upgraded: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(upgraded["schemaVersion"], "2.0.0");
    assert_eq!(upgraded["projectLayout"], "dual");

    state["schemaVersion"] = "99.0.0".into();
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let output = f.run(&f.private, &["--json", "apply"]);
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["schemaVersion"], "2.0.0");
    assert_eq!(error["status"], "error");
    let unchanged: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(unchanged["schemaVersion"], "99.0.0");
}

#[cfg(unix)]
fn install_fake_agent_clis(bin: &Path) {
    use std::os::unix::fs::PermissionsExt;

    for name in ["codex", "claude"] {
        let path = bin.join(name);
        fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[cfg(unix)]
fn install_stateful_plugin_cli(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, include_str!("fixtures/native-plugin-cli.sh")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(windows)]
fn install_fake_agent_clis(bin: &Path) {
    use std::sync::OnceLock;

    static FAKE_CLI: OnceLock<PathBuf> = OnceLock::new();
    let executable = FAKE_CLI.get_or_init(|| {
        let path = std::env::temp_dir().join(format!(
            "agentenv-fake-native-cli-{}.exe",
            std::process::id()
        ));
        if !path.exists() {
            let source = path.with_extension("rs");
            fs::write(&source, "fn main() {}\n").unwrap();
            let status = Command::new("rustc")
                .args(["--edition=2021", "-o"])
                .arg(&path)
                .arg(&source)
                .status()
                .unwrap();
            assert!(status.success(), "failed to compile fake native CLI");
            let _ = fs::remove_file(source);
        }
        path
    });
    for name in ["codex.exe", "claude.exe"] {
        fs::copy(executable, bin.join(name)).unwrap();
    }
}

#[test]
fn help_groups_commands_and_rejects_removed_entries() {
    let f = Fixture::new(false);
    let output = f.run(&f.private, &[]);
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    let configuration = help.find("Project Configuration").unwrap();
    let workspaces = help.find("Workspaces").unwrap();
    let tools = help.find("Tools").unwrap();
    assert!(configuration < workspaces && workspaces < tools);
    let project_configuration = &help[configuration..workspaces];
    let workspace_commands = &help[workspaces..tools];
    let tool_commands = &help[tools..];
    assert!(project_configuration.contains("doctor"));
    assert!(workspace_commands.contains("start <codex|claude>"));
    assert!(tool_commands.contains("upgrade [--tag TAG]"));
    assert!(!help.contains("--build"));
    assert!(help.contains("workspace [COMMAND]"));
    assert!(help.contains("Manage project configurations"));
    assert!(!help.contains("private project"));
    let descriptions = [
        "Create or edit project configuration and optionally apply it",
        "Check workspace configuration and managed files",
        "Apply project configuration to a checkout",
        "Launch an agent in the loaded or selected workspace target",
        "Install the latest AgentEnv release or a selected tag",
        "Load, migrate, unload, clean up, or initialize shell integration",
        "Review and migrate registered workspaces",
        "Print machine-readable JSON",
    ];
    let columns: Vec<_> = descriptions
        .iter()
        .map(|description| {
            help.lines()
                .find_map(|line| line.find(description))
                .unwrap()
        })
        .collect();
    assert!(columns.iter().all(|column| *column == columns[0]));
    assert!(!help.contains("--workspace"));
    assert!(!help.contains("agent list|info"));
    for removed in [
        ["status"].as_slice(),
        ["agent", "list"].as_slice(),
        ["--workspace", "x"].as_slice(),
    ] {
        assert_eq!(f.run(&f.private, removed).status.code(), Some(2));
    }
}

#[test]
fn hidden_build_selector_requires_a_numeric_run_id() {
    let f = Fixture::new(false);
    let output = f.run(&f.private, &["--build", "not-a-run-id"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("must contain only digits"));
}

#[test]
fn local_marketplace_catalog_exposes_indexed_configuration_choices() {
    let temp = tempfile::tempdir().unwrap();
    let market = temp.path().join("market");
    fs::create_dir_all(market.join(".claude-plugin")).unwrap();
    fs::create_dir_all(market.join(".agentenv/profiles/rust")).unwrap();
    fs::create_dir_all(market.join("skills/review")).unwrap();
    fs::write(
        market.join(".claude-plugin/marketplace.json"),
        r#"{"name":"team-market","plugins":[{"id":"formatter","name":"Formatter"}]}"#,
    )
    .unwrap();
    fs::write(
        market.join(".agentenv/marketplace.yaml"),
        "apiVersion: uae@v2\nid: team-market\nname: Team Market\nprofiles:\n  - id: rust\n    path: profiles/rust/profile.yaml\n",
    )
    .unwrap();
    fs::write(
        market.join(".agentenv/profiles/rust/profile.yaml"),
        "id: rust\nname: Rust Standards\ncategory: Engineering\n",
    )
    .unwrap();
    fs::write(
        market.join("skills/review/SKILL.md"),
        "---\nname: review\ndescription: Review changes\n---\n",
    )
    .unwrap();
    let info = agentenv::console::catalog::fetch(
        temp.path(),
        "local",
        market.to_str().unwrap(),
        None,
        None,
    );
    assert_eq!(info.status, "Ready");
    assert_eq!(info.name.as_deref(), Some("team-market"));
    assert_eq!(info.plugins, vec![("formatter".into(), "Formatter".into())]);
    assert_eq!(info.profiles[0].2, "Engineering");
    assert!(info.skills.contains(&"review".into()));
}

#[cfg(unix)]
#[test]
fn remote_marketplace_without_agentenv_catalog_can_be_fetched_and_registered() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new(false);
    let market = f.private.join("market");
    fs::create_dir_all(market.join(".agents/plugins")).unwrap();
    fs::write(
        market.join(".agents/plugins/marketplace.json"),
        r#"{"name":"native-market","plugins":[{"name":"formatter"}]}"#,
    )
    .unwrap();
    git_fixture(&market, &["init", "-q"]);
    commit_fixture(&market);
    let source = format!("file://{}", market.display()).replace(' ', "%20");
    f.write_manifest(&manifest_text(&f).replace(
        "marketplaces: []",
        &format!("marketplaces:\n  - {{type: remote, source: {source}, agentenv: true, agents: [codex]}}"),
    ));
    let codex = f.bin.join("codex");
    fs::write(&codex, include_str!("fixtures/native-market-cli.sh")).unwrap();
    fs::set_permissions(&codex, fs::Permissions::from_mode(0o755)).unwrap();

    let info = agentenv::console::catalog::fetch(&f.private, "remote", &source, None, None);
    assert_eq!(info.status, "Ready", "{:?}", info.output);
    assert_eq!(info.plugins, vec![("formatter".into(), "formatter".into())]);
    assert!(info.profiles.is_empty());

    let applied = f.apply();
    assert!(applied["changes"]
        .to_string()
        .contains("Registered codex marketplace 'native-market'"));
    assert_eq!(applied["warnings"], serde_json::json!([]));
    let doctor = f.json(&f.repo, &["--json", "doctor"]);
    assert_eq!(doctor["status"], "valid");
    assert!(doctor["checks"].as_array().unwrap().iter().any(|check| {
        check["status"] == "SKIP"
            && check["mandatory"] == false
            && check["message"].as_str().is_some_and(|message| {
                message.contains("Marketplace does not contain AgentEnv configuration, skipped")
                    && message.contains("[redacted URL]")
            })
    }));
}

#[test]
fn documentation_and_project_version_are_applied_from_manifest() {
    let f = Fixture::new(false);
    for path in ["docs/arc42", "docs/adr"] {
        fs::create_dir_all(f.private.join(path)).unwrap();
    }
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap()
        .replace("name: Example Project\n", "name: Example Project\nversion: 2.3.4\n")
        .replace("  paths:", "  documentation:\n    arc42: {enabled: true, path: docs/arc42}\n    adr: {enabled: true, path: docs/adr}\n  paths:");
    f.write_manifest(&manifest);
    let parsed = agentenv::config::load(&f.private).unwrap();
    assert_eq!(parsed.manifest.version, "2.3.4");
    f.apply();
    assert!(f.repo.join("docs/arc42").is_dir());
    assert!(f.repo.join("docs/adr").is_dir());
}

#[test]
fn public_project_layout_applies_documentation_guidance() {
    let f = Fixture::new(false);
    for path in ["docs/arc42", "docs/adr"] {
        fs::create_dir_all(f.private.join(path)).unwrap();
    }
    f.write_manifest("apiVersion: uae@v2\nid: example\nname: Example Project\nversion: 1.0.0\nagents:\n  - id: codex\n  - id: claude-code\nenvironmentVariables:\n  - key: PROJECT_FLAG\n    value: 1\nspecification:\n  - arc42: true\n    path: docs/arc42\n  - adr: true\n    path: docs/adr\n  - spec-driven: true\n    framework: openspec\nmarketplaces: []\nplugins: []\nproject:\n  repository:\n    type: github\n    source: acme/demo\n    ref: main\n  profiles: []\n  skills: []\n  paths: []\n");
    let parsed = agentenv::config::load(&f.private).unwrap();
    assert_eq!(parsed.manifest.agents, ["codex", "claude-code"]);
    assert_eq!(parsed.manifest.project.environment_variables.len(), 1);
    f.apply();
    let rules = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(rules.contains("ADRs first, then Arc42, then specifications"));
    assert!(rules.contains("docs/adr"));
    assert!(rules.contains("docs/arc42"));
}

#[test]
fn full_public_manifest_example_parses() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/demo/config-repo");
    let text = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/demo/project-full.example.yaml"),
    )
    .unwrap();
    let parsed = agentenv::config::validate_text(&root, &text).unwrap();
    assert_eq!(
        parsed.manifest.project.profiles[0].id,
        "base@dummy-marketplace"
    );
    assert_eq!(
        parsed.manifest.project.paths[0].profiles[0].id,
        "react@dummy-marketplace"
    );
    assert!(!parsed.manifest.marketplaces[0].plugin_enabled());
}

#[test]
fn legacy_manifest_exports_current_public_sections() {
    let f = Fixture::new(false);
    let old = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    let value: serde_yaml::Value = serde_yaml::from_str(&old).unwrap();
    let exported = agentenv::config::public_manifest(value);
    let root = exported.as_mapping().unwrap();
    assert!(root.contains_key(serde_yaml::Value::String("environmentVariables".into())));
    assert!(root.contains_key(serde_yaml::Value::String("specification".into())));
    assert!(root.contains_key(serde_yaml::Value::String("plugins".into())));
    assert!(root.get("project").unwrap().get("specification").is_none());
    assert_eq!(root.get("agents").unwrap()[0]["id"], "codex");
    let text = serde_yaml::to_string(&exported).unwrap();
    agentenv::config::validate_text(&f.private, &text).unwrap();
}

#[test]
fn shell_init_without_name_explains_each_supported_shell() {
    let f = Fixture::new(false);
    let output = f.run(&f.private, &["workspace", "shell-init"]);
    assert!(output.status.success());
    let guide = String::from_utf8_lossy(&output.stdout);
    for shell in ["bash", "zsh", "powershell"] {
        assert!(guide.contains(&format!("agentenv workspace shell-init {shell}")));
    }
    assert!(guide.contains("~/.bashrc"));
    assert!(guide.contains("~/.zshrc"));
    assert!(guide.contains("$PROFILE"));
    assert!(guide.contains("workspace load [DIRECTORY]"));
    let named = f.run(&f.private, &["workspace", "shell-init", "bash"]);
    assert!(named.status.success());
    assert!(String::from_utf8_lossy(&named.stdout).starts_with("agentenv()"));
}

#[test]
fn init_command_is_removed() {
    let result = Command::new(env!("CARGO_BIN_EXE_agentenv"))
        .arg("init")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("Unknown command 'init'"));
}

#[test]
fn invalid_remote_source_explains_correct_git_syntax() {
    let f = Fixture::new(false);
    let text = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "source: acme/demo",
            "source: git@https://example.com/owner/repo",
        );
    f.write_manifest(&text);
    let result = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(11));
    let message = String::from_utf8(result.stderr).unwrap();
    assert!(message.contains("an HTTPS URL must not have an SSH user prefix"));
    assert!(message.contains("an SSH Git URL"));
    assert!(message.contains("Project configuration error"));
    assert!(message.contains("Location"));
    assert!(message.contains("project.repository.source"));
    assert!(message.contains("Expected"));
    assert!(message.contains("Found"));
}

#[cfg(unix)]
#[test]
fn clone_output_never_exposes_url_credentials_and_git_receives_a_clean_url() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new(false);
    commit_fixture(&f.repo);
    f.write_manifest(
        &manifest_text(&f)
            .replace(
                "type: github\n    source: acme/demo",
                "type: remote\n    source: 'https://alice:password@example.invalid/team/repo.git'",
            )
            .replace("    ref: main\n", ""),
    );
    let real_git = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    assert!(real_git.status.success());
    let real_git = String::from_utf8(real_git.stdout)
        .unwrap()
        .trim()
        .to_owned();
    let git = f.bin.join("git");
    fs::write(
        &git,
        r#"#!/bin/sh
if [ "$1" = clone ]; then
    printf 'prompt=%s\n' "$GIT_TERMINAL_PROMPT" > "$AGENTENV_TEST_GIT_LOG"
    printf '%s\n' "$@" >> "$AGENTENV_TEST_GIT_LOG"
    if [ "$AGENTENV_TEST_CLONE_OK" = 1 ]; then
        "$AGENTENV_TEST_REAL_GIT" clone -q -- "$AGENTENV_TEST_REPO" "$4" || exit 1
        "$AGENTENV_TEST_REAL_GIT" -C "$4" remote set-url origin "$3"
        exit $?
    fi
    echo 'remote error: alice password server-secret https://alice:password@example.invalid/repo?token=secret-token' >&2
    exit 1
fi
exec "$AGENTENV_TEST_REAL_GIT" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let paths = std::env::join_paths(std::iter::once(f.bin.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let log = f.private.join("git-arguments");
    for (name, success, json) in [
        ("failure-console", false, false),
        ("failure-json", false, true),
        ("success-console", true, false),
        ("success-json", true, true),
        ("failure-fragment", false, false),
    ] {
        if name == "failure-fragment" {
            f.write_manifest(&manifest_text(&f).replace("repo.git'", "repo.git#secret-token'"));
        }
        let target = f.repo.parent().unwrap().join(name);
        let home = f.home.join(name);
        fs::create_dir_all(&home).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_agentenv"));
        if json {
            command.arg("--json");
        }
        let result = command
            .args(["apply", "--target"])
            .arg(&target)
            .current_dir(&f.private)
            .env("AGENTENV_USER_HOME", &home)
            .env("PATH", &paths)
            .env("AGENTENV_TEST_REAL_GIT", &real_git)
            .env("AGENTENV_TEST_REPO", &f.repo)
            .env("AGENTENV_TEST_GIT_LOG", &log)
            .env(
                "AGENTENV_TEST_CLONE_OK",
                if success || name == "failure-fragment" {
                    "1"
                } else {
                    "0"
                },
            )
            .output()
            .unwrap();
        let output = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.status.success(), success, "{name}: {output}");
        for secret in ["alice", "password", "server-secret", "secret-token"] {
            assert!(!output.contains(secret), "{name} exposed {secret}");
        }
        assert!(output.contains("example.invalid"), "{name}");
        let args = fs::read_to_string(&log).unwrap();
        assert!(args.contains("prompt=0\nclone\n--\nhttps://example.invalid/team/repo.git\n"));
        assert!(!args.contains("alice") && !args.contains("password"));
    }
}

#[cfg(unix)]
#[test]
fn git_credential_helper_receives_the_clean_http_source() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Stdio;

    let temp = tempfile::tempdir().unwrap();
    let helper = temp.path().join("credential-helper");
    let received = temp.path().join("helper-input");
    fs::write(
        &helper,
        "#!/bin/sh\ncat > \"$AGENTENV_TEST_HELPER_INPUT\"\nif [ \"$1\" = get ]; then\n printf 'username=helper-user\\npassword=helper-password\\n'\nfi\n",
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
    let source = agentenv::config::git_source(
        "http://embedded-user:embedded-password@intranet.invalid/team/repo.git",
    )
    .unwrap()
    .source;
    let mut child = Command::new("git")
        .args(["credential", "fill"])
        .current_dir(temp.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "credential.helper")
        .env("GIT_CONFIG_VALUE_0", "!\"$AGENTENV_TEST_HELPER\"")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("AGENTENV_TEST_HELPER", &helper)
        .env("AGENTENV_TEST_HELPER_INPUT", &received)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "url={source}\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let input = fs::read_to_string(received).unwrap();
    assert!(input.contains("protocol=http"));
    assert!(input.contains("host=intranet.invalid"));
    assert!(!input.contains("embedded-user") && !input.contains("embedded-password"));
    let credentials = String::from_utf8(output.stdout).unwrap();
    assert!(credentials.contains("username=helper-user"));
    assert!(credentials.contains("password=helper-password"));
}

#[test]
fn repository_type_must_match_source_notation() {
    let f = Fixture::new(false);
    let text = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("type: github", "type: remote");
    let line = text
        .lines()
        .position(|line| line.contains("source: acme/demo"))
        .unwrap()
        + 1;
    f.write_manifest(&text);
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert_eq!(output.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["context"]["field"], "project.repository.source");
    assert_eq!(error["context"]["line"], line);
    assert_eq!(error["context"]["expected"], "a Git URL");
}

#[test]
fn remote_marketplace_requires_git_url() {
    let f = Fixture::new(false);
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - type: remote\n    source: owner/repo",
        );
    f.write_manifest(&manifest);
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert_eq!(output.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["context"]["field"], "marketplaces[0].source");
    assert_eq!(error["context"]["expected"], "a Git URL");
}

#[test]
fn repository_ref_cannot_be_declared_twice() {
    let f = Fixture::new(false);
    let text = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("source: acme/demo", "source: acme/demo#main");
    let line = text
        .lines()
        .position(|line| line.contains("ref: main"))
        .unwrap()
        + 1;
    f.write_manifest(&text);
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert_eq!(output.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["context"]["field"], "project.repository.ref");
    assert_eq!(error["context"]["line"], line);
}

#[test]
fn yaml_error_reports_file_and_line_in_json() {
    let f = Fixture::new(false);
    let text = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("repository:\n    type: github", "repository: [broken");
    let line = text
        .lines()
        .position(|line| line.contains("repository: [broken"))
        .unwrap()
        + 1;
    f.write_manifest(&text);
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert_eq!(output.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["title"], "Project configuration error");
    assert_eq!(error["context"]["line"], line);
    assert_eq!(error["context"]["field"], "project.repository");
    assert_eq!(error["context"]["expected"], "struct Repository");
    assert_eq!(
        error["context"]["file"],
        agentenv::config::canonical(&f.private.join(".agentenv/project.yaml"))
            .unwrap()
            .to_str()
            .unwrap()
    );
}

#[test]
fn root_plugin_error_reports_exact_nested_line() {
    let f = Fixture::new(false);
    let text = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "  paths: []",
            "  plugins:\n    - id: invalid-selector\n  paths: []",
        );
    let line = text
        .lines()
        .position(|line| line.contains("id: invalid-selector"))
        .unwrap()
        + 1;
    f.write_manifest(&text);
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert_eq!(output.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["context"]["line"], line);
    assert_eq!(error["context"]["field"], "project.plugins[0].id");
    assert_eq!(
        error["context"]["expected"],
        "plugin@native-marketplace-name"
    );
}

#[test]
fn manifest_accepts_project_plugins_with_native_marketplace_names() {
    let f = Fixture::new(true);
    f.write_manifest(
        r#"apiVersion: uae@v2
id: config-project
name: Config Project
agents: [codex, claude-code]
marketplaces:
  - type: local
    source: ../uac-marketplace
    agentenv: true
    plugins: false
  - type: github
    source: engineering/marketplace
  - type: remote
    source: git@domain.tld:example/repo
    ref: main
    sparse: .agents/plugins
project:
  repository:
    type: remote
    source: git@github.com:UnifiedAgentEnvironment/dummy-project-config.git
  environmentVariables:
    - key: DISABLE_TELEMETRY
      value: 1
  specification:
    path: openspec
    type: openspec
  plugins:
    - id: spring-boot@github-marketplace
      version: "^2.1.0"
  paths:
    - path: frontend
      environmentVariables:
        - key: SOME_PLUGIN_ENV_VARIABLE
          value: VALUE
    - path: backend
    - path: playwright
"#,
    );
    let config = agentenv::config::load(&f.private).unwrap();
    assert_eq!(config.manifest.marketplaces.len(), 3);
    assert!(!config.manifest.marketplaces[0].plugins);
    assert!(config.manifest.marketplaces[1].plugins);
    assert_eq!(config.manifest.project.plugins.len(), 1);
    assert_eq!(config.manifest.project.paths.len(), 3);
}

#[test]
fn removed_organization_and_native_fields_are_rejected() {
    let f = Fixture::new(false);
    let baseline = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    for (field, text) in [
        ("organization", baseline.replace("agents:", "organization: old-org\nagents:")),
        (
            "native",
            baseline.replace(
                "marketplaces: []",
                "marketplaces:\n  - type: local\n    source: ./market\n    agentenv: true\n    native: false",
            ),
        ),
    ] {
        f.write_manifest(&text);
        let error = agentenv::config::load(&f.private).unwrap_err();
        assert!(error.message.contains(field), "{}", error.message);
    }
}

#[test]
fn marketplace_must_enable_profiles_or_plugins() {
    let f = Fixture::new(false);
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - type: local\n    source: ./market\n    plugins: false",
        );
    f.write_manifest(&manifest);
    let error = agentenv::config::load(&f.private).unwrap_err();
    assert!(error.message.contains("Marketplace disables both"));
}

#[test]
fn invalid_agent_reports_its_list_item_line() {
    let f = Fixture::new(false);
    let text = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "agents: [codex, claude-code]",
            "agents:\n  - codex\n  - unknown-agent",
        );
    let line = text
        .lines()
        .position(|line| line.contains("- unknown-agent"))
        .unwrap()
        + 1;
    f.write_manifest(&text);
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert_eq!(output.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["context"]["line"], line);
    assert_eq!(error["context"]["field"], "agents[1]");
}

#[test]
fn colors_are_optional_and_no_color_takes_precedence() {
    let tmp = tempfile::tempdir().unwrap();
    let run = |no_color: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_agentenv"));
        command
            .args(["apply", tmp.path().to_str().unwrap(), "--target", "unused"])
            .env("CLICOLOR_FORCE", "1");
        if no_color {
            command.env("NO_COLOR", "1");
        } else {
            command.env_remove("NO_COLOR");
        }
        command.output().unwrap()
    };
    let colored = run(false);
    assert_eq!(colored.status.code(), Some(11));
    let colored_text = String::from_utf8_lossy(&colored.stderr);
    assert!(colored_text.contains(">_"));
    assert!(colored_text.contains("agentenv"));
    assert!(colored_text.contains("APPLY"));
    assert!(colored_text.contains("✗"));
    assert!(colored
        .stderr
        .windows(b"\x1b[1;31mProject configuration error".len())
        .any(|window| window == b"\x1b[1;31mProject configuration error"));
    let plain = run(true);
    assert_eq!(plain.status.code(), Some(11));
    assert!(!plain.stderr.contains(&0x1b));
}

#[test]
fn console_reports_apply_preview_and_diagnostics() {
    let f = Fixture::new(false);
    let preview = f.run(
        &f.private,
        &["apply", "--dry-run", "--target", f.repo.to_str().unwrap()],
    );
    assert!(
        preview.status.success(),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    let text = String::from_utf8_lossy(&preview.stdout);
    for label in [
        ">_",
        "agentenv",
        "PREVIEW",
        "Step 1/4: Validate target directory",
        "Resolve target",
        "Step 4/4: Summarize preview",
        "Apply preview",
        "Project",
        "Target",
        "Planned",
    ] {
        assert!(text.contains(label), "{text}");
    }
    f.apply();
    for args in [
        &["doctor"][..],
        &["--console", "doctor"],
        &["doctor", "--gui"],
    ] {
        let doctor = f.run(&f.repo, args);
        assert!(
            doctor.status.success(),
            "{}",
            String::from_utf8_lossy(&doctor.stderr)
        );
        let text = String::from_utf8_lossy(&doctor.stdout);
        for label in [
            "DOCTOR",
            "Step 1/6:",
            "Workspace healthy",
            "passed",
            "failed",
            "skipped",
        ] {
            assert!(text.contains(label), "{text}");
        }
        assert!(!text.contains("Press Enter"));
    }
    let json = f.json(&f.repo, &["doctor", "--gui", "--json"]);
    assert_eq!(json["status"], "valid");
    let quiet = f.run(&f.repo, &["doctor", "--console", "--quiet"]);
    assert!(quiet.status.success());
    assert!(quiet.stdout.is_empty() && quiet.stderr.is_empty());
    let conflicting = f.run(&f.repo, &["--gui", "doctor", "--console"]);
    assert_eq!(conflicting.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&conflicting.stderr).contains("Use either --gui or --console"));
}

#[test]
fn update_without_target_requires_terminal_or_explicit_path() {
    let f = Fixture::new(false);
    let result = f.run(&f.private, &["apply"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8(result.stderr)
        .unwrap()
        .contains("--target"));
}

#[cfg(unix)]
#[test]
fn monorepo_copies_instructions_and_detects_drift() {
    let f = Fixture::new(true);
    let frontend = f.private.join(".agentenv/agents/paths/frontend");
    fs::create_dir_all(&frontend).unwrap();
    fs::write(frontend.join("AGENTS.md"), "Frontend rules\n").unwrap();
    fs::write(frontend.join("HINTS.md"), "Hints\n").unwrap();
    f.apply();
    assert!(!f.private.join("instructions").exists());
    for path in [&f.repo, &f.repo.join("frontend"), &f.repo.join("backend")] {
        assert!(fs::symlink_metadata(path.join("openspec"))
            .unwrap()
            .is_symlink());
    }
    let repo_frontend = f.repo.join("frontend");
    assert!(fs::symlink_metadata(repo_frontend.join("AGENTS.md"))
        .unwrap()
        .is_file());
    assert!(fs::read_to_string(repo_frontend.join("AGENTS.md"))
        .unwrap()
        .contains("Frontend rules"));
    assert_eq!(
        fs::read(repo_frontend.join("HINTS.md")).unwrap(),
        b"Hints\n"
    );
    assert!(!repo_frontend.join("CLAUDE.md").exists());
    assert!(!f.repo.join("backend/AGENTS.md").exists());
    let root_guidance = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(root_guidance.contains("[frontend](frontend/AGENTS.md)"));
    assert!(root_guidance.contains("- backend\n"));
    assert!(!root_guidance.contains("(backend/AGENTS.md)"));
    assert!(root_guidance.contains("read it before changing files there"));
    assert!(!f.repo.join("backend/CLAUDE.md").exists());
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    fs::remove_file(repo_frontend.join("AGENTS.md")).unwrap();
    let console = f.run(&f.repo, &["--console", "doctor"]);
    assert_eq!(console.status.code(), Some(17));
    let output = String::from_utf8_lossy(&console.stdout);
    let (_, after_files) = output
        .split_once("Step 4/6: Compare managed files and links")
        .unwrap();
    let (findings, _) = after_files
        .split_once("Step 5/6: Check native agent registrations")
        .unwrap();
    assert!(
        findings.contains("[ERROR] copy.frontend/AGENTS.md"),
        "{output}"
    );
    let doctor = f.run(&f.repo, &["--json", "doctor"]);
    assert_eq!(doctor.status.code(), Some(17));
    let doctor: Value = serde_json::from_slice(&doctor.stdout).unwrap();
    let check = doctor["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["id"] == "copy.frontend/AGENTS.md")
        .unwrap();
    assert_eq!(check["status"], "FAIL");
    let message = check["message"].as_str().unwrap();
    assert!(message.contains("is missing"));
    assert!(message.contains("agentenv apply to regenerate it"));
    let update = f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(update["command"], "apply");
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    fs::write(frontend.join("AGENTS.md"), "Updated rules\n").unwrap();
    assert_eq!(
        f.run(&f.repo, &["--json", "doctor"]).status.code(),
        Some(17)
    );
    let preview = f.json(&f.repo, &["--json", "apply", "--dry-run"]);
    assert_eq!(preview["dryRun"], true);
    assert!(!fs::read_to_string(repo_frontend.join("AGENTS.md"))
        .unwrap()
        .contains("Updated rules"));
    f.json(&f.repo, &["--json", "apply"]);
    assert!(fs::read_to_string(repo_frontend.join("AGENTS.md"))
        .unwrap()
        .contains("Updated rules"));
    assert!(f.json(&f.repo, &["--json", "apply"])["changes"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn update_reconciles_manifest_changes_without_rebinding_checkout() {
    let f = Fixture::new(false);
    f.apply();
    let skill = f.private.join("skills/review");
    create_skill(&skill, "review", "Review work.");
    f.write_manifest(&manifest_text(&f).replace(
        "  paths:",
        "  skills:\n    - type: local\n      source: ./skills\n      name: review\n  paths:",
    ));
    assert_eq!(
        f.run(&f.repo, &["--json", "doctor"]).status.code(),
        Some(17)
    );
    let update = f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(
        update["target"],
        agentenv::config::canonical(&f.repo)
            .unwrap()
            .to_str()
            .unwrap()
    );
    assert!(f.repo.join(".agents/skills/review/SKILL.md").is_file());
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");

    fs::write(f.repo.join("AGENTS.md"), "project edit").unwrap();
    assert_eq!(f.run(&f.repo, &["--json", "apply"]).status.code(), Some(14));
    assert_eq!(
        fs::read_to_string(f.repo.join("AGENTS.md")).unwrap(),
        "project edit"
    );
}

#[test]
fn start_with_workspace_drift_recommends_update() {
    let f = Fixture::new(false);
    f.apply();
    fs::remove_file(f.repo.join("AGENTS.md")).unwrap();
    let result = f.run_loaded(&f.repo, &["--json", "start", "codex"]);
    assert_eq!(result.status.code(), Some(17));
    let error: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("agentenv apply"));
    assert!(!error["message"]
        .as_str()
        .unwrap()
        .contains("agentenv setup"));
}

#[cfg(unix)]
#[test]
fn start_uses_loaded_workspace_outside_checkout_and_requires_selection_without_one() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new(false);
    f.apply();
    let agent = f.bin.join("codex");
    fs::write(&agent, "#!/bin/sh\nprintf 'PWD:%s\\n' \"$PWD\"\n").unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();

    let started = f.run_loaded(&f.home, &["start", "codex"]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert!(String::from_utf8_lossy(&started.stdout).contains(&format!(
        "PWD:{}",
        fs::canonicalize(&f.repo).unwrap().display()
    )));

    let unselected = f.run(&f.home, &["--json", "start", "codex"]);
    assert_eq!(unselected.status.code(), Some(2));
    let message: Value = serde_json::from_slice(&unselected.stdout).unwrap();
    assert!(message["message"]
        .as_str()
        .unwrap()
        .contains("agentenv workspace"));
}

#[test]
fn workspace_cleanup_prunes_missing_checkout() {
    let f = Fixture::new(false);
    f.apply();
    assert!(
        f.json(&f.home, &["--json", "workspace", "cleanup"])["changes"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    fs::remove_dir_all(&f.repo).unwrap();
    let console_preview = |no_color| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_agentenv"));
        command
            .args(["workspace", "cleanup", "--dry-run"])
            .current_dir(&f.home)
            .env("AGENTENV_USER_HOME", &f.home)
            .env("CLICOLOR_FORCE", "1")
            .env_remove("NO_COLOR");
        if no_color {
            command.env("NO_COLOR", "1");
        }
        let output = command.output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    let plain = console_preview(true);
    assert!(!plain.contains('\x1b'), "{plain}");
    assert!(
        plain.contains("[INFO]  example · Check the registered config and checkout directories"),
        "{plain}"
    );
    assert!(!plain.contains("[STEP]  example ·"), "{plain}");
    let expected = [
        "[STEP]  Step 1/3: Read workspace registry",
        "[INFO]  example · config:",
        "\n\n[STEP]  Step 2/3: Check workspace directories",
        "[WARN]  example · Stale registration: checkout directory is missing",
        "\n\n[STEP]  Step 3/3: Reconcile stale registrations",
        "[INFO]  Would remove stale workspace registration 'example'",
        "[INFO]  Registrations to remove: 1",
    ];
    let mut remaining = plain.as_str();
    for line in expected {
        remaining = remaining
            .split_once(line)
            .unwrap_or_else(|| panic!("{line}: {plain}"))
            .1;
    }
    let colored = console_preview(false);
    assert!(colored.contains(
        "\x1b[1;38;2;163;230;53m[STEP]\x1b[0m  \x1b[1mStep 1/3: Read workspace registry\x1b[0m"
    ));
    assert!(colored.contains(
        "\x1b[1;32m[INFO]\x1b[0m  example · Check the registered config and checkout directories"
    ));
    assert!(colored.contains("\x1b[1;32m[INFO]\x1b[0m  example"));
    assert!(colored.contains("\x1b[1;33m[WARN]\x1b[0m  example"));

    let preview = f.json(&f.home, &["--json", "workspace", "cleanup", "--dry-run"]);
    assert_eq!(preview["dryRun"], true);
    assert_eq!(preview["workspaces"].as_array().unwrap().len(), 1);
    let cleaned = f.json(&f.home, &["--json", "workspace", "cleanup"]);
    assert_eq!(cleaned["workspaces"].as_array().unwrap().len(), 1);
}

#[test]
fn apply_reuses_connected_workspace() {
    let f = Fixture::new(false);
    f.apply();
    let repeated = f.run(&f.private, &["--json", "apply"]);
    assert!(repeated.status.success());
}

#[test]
fn workspace_cleanup_prunes_missing_private_project_without_deleting_checkout() {
    let f = Fixture::new(false);
    f.apply();
    fs::remove_dir_all(&f.private).unwrap();
    let cleaned = f.json(&f.home, &["--json", "workspace", "cleanup"]);
    assert_eq!(cleaned["workspaces"].as_array().unwrap().len(), 1);
    assert!(f.repo.is_dir());
}

#[cfg(unix)]
#[test]
fn shell_start_loads_selected_workspace_before_launch() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("agentenv");
    fs::write(&binary, "#!/bin/sh\nif [ \"$1\" = workspace ] && { [ \"$2\" = load ] || [ \"$2\" = --shell ]; }; then\n  echo 'export AGENTENV_WORKSPACE_ID=chosen'\nelse\n  printf 'START:%s:%s\\n' \"$AGENTENV_WORKSPACE_ID\" \"$*\"\nfi\n").unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(std::iter::once(temp.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    for shell in ["bash", "zsh"] {
        let executable = format!("/bin/{shell}");
        if !Path::new(&executable).is_file() {
            continue;
        }
        let init = Command::new(env!("CARGO_BIN_EXE_agentenv"))
            .args(["workspace", "shell-init", shell])
            .output()
            .unwrap();
        assert!(init.status.success());
        let output = Command::new(&executable)
            .args(["-c", "eval \"$AGENTENV_INIT\"; agentenv start codex; printf 'LOADED:%s\\n' \"$AGENTENV_WORKSPACE_ID\""])
            .env("AGENTENV_INIT", String::from_utf8(init.stdout).unwrap())
            .env_remove("AGENTENV_WORKSPACE_ID")
            .env("PATH", &path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("START:chosen:start codex"), "{shell}: {text}");
        assert!(text.contains("LOADED:chosen"), "{shell}: {text}");
    }
}

#[test]
fn workspace_load_does_not_infer_a_workspace_without_confirmation() {
    let f = Fixture::new(false);
    f.apply();

    for args in [
        &["workspace", "--shell", "bash"][..],
        &["workspace", "load", "--shell", "bash"][..],
    ] {
        for output in [f.run(&f.repo, args), f.run_loaded(&f.repo, args)] {
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8_lossy(&output.stderr)
                .contains("Workspace selection requires an interactive terminal"));
        }
    }

    for workspace in ["example", f.repo.to_str().unwrap()] {
        let output = f.run(
            &f.home,
            &["--quiet", "workspace", "load", workspace, "--shell", "bash"],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout)
            .contains("export AGENTENV_WORKSPACE_NAME='Example Project'"));
    }
}

#[test]
fn workspace_load_exports_project_identity_and_absolute_paths_for_all_shells() {
    let f = Fixture::new(false);
    f.write_manifest(&manifest_text(&f).replace(
        "name: Example Project",
        "name: \"O'Hara $(printf injected)\"",
    ));
    f.apply();
    let config_root = agentenv::config::canonical(&f.private).unwrap();
    let code_root = agentenv::config::canonical(&f.repo).unwrap();
    for shell in ["bash", "zsh", "powershell"] {
        let output = f.run(
            &f.home,
            &["--quiet", "workspace", "load", "example", "--shell", shell],
        );
        assert!(
            output.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let code = String::from_utf8(output.stdout).unwrap();
        if shell == "powershell" {
            assert!(code.contains("SetEnvironmentVariable('AGENTENV_WORKSPACE_NAME', 'O''Hara $(printf injected)', 'Process')"));
            assert!(code.contains(
                "SetEnvironmentVariable('AGENTENV_WORKSPACE_CONFIG', 'example', 'Process')"
            ));
            for (key, path) in [
                ("AGENTENV_WORKSPACE_CONFIG_PATH", &config_root),
                ("AGENTENV_WORKSPACE_CODE_PATH", &code_root),
            ] {
                let quoted = path.to_str().unwrap().replace('\'', "''");
                assert!(code.contains(&format!(
                    "SetEnvironmentVariable('{key}', '{quoted}', 'Process')"
                )));
            }
        } else {
            assert!(code.contains("export AGENTENV_WORKSPACE_NAME='O'\\''Hara $(printf injected)'"));
            assert!(code.contains("export AGENTENV_WORKSPACE_CONFIG='example'"));
            for (key, path) in [
                ("AGENTENV_WORKSPACE_CONFIG_PATH", &config_root),
                ("AGENTENV_WORKSPACE_CODE_PATH", &code_root),
            ] {
                let quoted = path.to_str().unwrap().replace('\'', "'\\''");
                assert!(code.contains(&format!("export {key}='{quoted}'")));
            }
        }
    }
}

#[test]
fn workspace_load_rejects_reserved_workspace_variables() {
    let f = Fixture::new(false);
    let manifest = manifest_text(&f);
    f.apply();
    for key in [
        "AGENTENV_WORKSPACE_NAME",
        "AGENTENV_WORKSPACE_CONFIG",
        "AGENTENV_WORKSPACE_CONFIG_PATH",
        "AGENTENV_WORKSPACE_CODE_PATH",
    ] {
        f.write_manifest(&manifest.replace("PROJECT_FLAG", key));
        let output = f.run(
            &f.home,
            &["--quiet", "workspace", "load", "example", "--shell", "bash"],
        );
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr)
            .contains(&format!("Environment variable {key} is reserved")));
    }
}

#[cfg(unix)]
#[test]
fn workspace_shell_load_and_unload_restore_directory_and_environment() {
    let f = Fixture::new(false);
    f.apply();
    let managed_rules = f.repo.join("AGENTS.md");
    assert!(managed_rules.exists());
    fs::remove_file(&managed_rules).unwrap();
    fs::hard_link(env!("CARGO_BIN_EXE_agentenv"), f.bin.join("agentenv")).unwrap();
    let path = std::env::join_paths(std::iter::once(f.bin.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    for shell in ["bash", "zsh"] {
        let executable = format!("/bin/{shell}");
        if !Path::new(&executable).is_file() {
            continue;
        }
        let script = format!("eval \"$(agentenv workspace shell-init {shell})\"\nexport PROJECT_FLAG=before\nagentenv --console workspace load example\ncd -- \"$AGENTENV_USER_HOME\"\nagentenv workspace load example\nprintf 'LOADED:%s:%s:%s\\n' \"$PWD\" \"$PROJECT_FLAG\" \"$AGENTENV_WORKSPACE_NAME\"\nagentenv workspace unload --console\nprintf 'RESTORED:%s:%s:%s\\n' \"$PWD\" \"$PROJECT_FLAG\" \"${{AGENTENV_WORKSPACE_NAME-unset}}\"\n");
        let output = Command::new(&executable)
            .arg("-c")
            .arg(script)
            .current_dir(&f.home)
            .env("AGENTENV_USER_HOME", &f.home)
            .env("PATH", &path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let progress = String::from_utf8_lossy(&output.stderr);
        assert!(
            progress.contains("Step 6/6: Prepare shell environment"),
            "{progress}"
        );
        assert!(
            progress.contains("Step 2/2: Prepare shell restoration"),
            "{progress}"
        );
        assert!(!progress.contains("Press Enter"), "{progress}");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            managed_rules.exists(),
            "workspace load must apply the current project rules"
        );
        assert!(
            text.contains(&format!(
                "LOADED:{}:1:Example Project",
                fs::canonicalize(&f.repo).unwrap().display()
            )),
            "{shell}: {text}"
        );
        assert!(
            text.contains(&format!(
                "RESTORED:{}:before:unset",
                fs::canonicalize(&f.home).unwrap().display()
            )),
            "{shell}: {text}"
        );
    }
}

#[cfg(unix)]
#[test]
fn workspace_shell_switch_restores_original_environment() {
    let first = Fixture::new(false);
    first.apply();
    let second = Fixture::new(false);
    second.write_manifest(
        &manifest_text(&second)
            .replace("id: example", "id: other")
            .replace("name: Example Project", "name: Other Project")
            .replace("value: 1", "value: 2"),
    );
    let setup = Command::new(env!("CARGO_BIN_EXE_agentenv"))
        .args(["apply", "--target", second.repo.to_str().unwrap()])
        .current_dir(&second.private)
        .env("AGENTENV_USER_HOME", &first.home)
        .output()
        .unwrap();
    assert!(
        setup.status.success(),
        "{}",
        String::from_utf8_lossy(&setup.stderr)
    );
    fs::hard_link(env!("CARGO_BIN_EXE_agentenv"), first.bin.join("agentenv")).unwrap();
    let path = std::env::join_paths(std::iter::once(first.bin.clone()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    let script = concat!(
        "eval \"$(agentenv workspace shell-init bash)\"\n",
        "export PROJECT_FLAG=before AGENTENV_WORKSPACE_NAME=prior-name AGENTENV_WORKSPACE_CONFIG=prior-id\n",
        "unset AGENTENV_WORKSPACE_CONFIG_PATH AGENTENV_WORKSPACE_CODE_PATH\n",
        "agentenv workspace load example\n",
        "printf 'FIRST:%s|%s|%s|%s\\n' \"$AGENTENV_WORKSPACE_NAME\" \"$AGENTENV_WORKSPACE_CONFIG\" \"$AGENTENV_WORKSPACE_CONFIG_PATH\" \"$AGENTENV_WORKSPACE_CODE_PATH\"\n",
        "agentenv workspace load other\n",
        "printf 'SECOND:%s:%s:%s\\n' \"$PWD\" \"$PROJECT_FLAG\" \"$AGENTENV_WORKSPACE_NAME\"\n",
        "printf 'IDENTITY:%s|%s|%s\\n' \"$AGENTENV_WORKSPACE_CONFIG\" \"$AGENTENV_WORKSPACE_CONFIG_PATH\" \"$AGENTENV_WORKSPACE_CODE_PATH\"\n",
        "agentenv workspace unload\n",
        "printf 'RESTORED:%s:%s:%s\\n' \"$PWD\" \"$PROJECT_FLAG\" \"${AGENTENV_WORKSPACE_NAME-unset}\"\n",
        "printf 'RESTORED_IDENTITY:%s|%s|%s\\n' \"${AGENTENV_WORKSPACE_CONFIG-unset}\" \"${AGENTENV_WORKSPACE_CONFIG_PATH-unset}\" \"${AGENTENV_WORKSPACE_CODE_PATH-unset}\"\n",
    );
    let result = Command::new("/bin/bash")
        .arg("-c")
        .arg(script)
        .current_dir(&first.home)
        .env("AGENTENV_USER_HOME", &first.home)
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = String::from_utf8_lossy(&result.stdout);
    assert!(
        text.contains(&format!(
            "FIRST:Example Project|example|{}|{}",
            fs::canonicalize(&first.private).unwrap().display(),
            fs::canonicalize(&first.repo).unwrap().display()
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "IDENTITY:other|{}|{}",
            fs::canonicalize(&second.private).unwrap().display(),
            fs::canonicalize(&second.repo).unwrap().display()
        )),
        "{text}"
    );
    assert!(
        text.contains("RESTORED_IDENTITY:prior-id|unset|unset"),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "SECOND:{}:2:Other Project",
            fs::canonicalize(&second.repo).unwrap().display()
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "RESTORED:{}:before:prior-name",
            fs::canonicalize(&first.home).unwrap().display()
        )),
        "{text}"
    );
}

#[cfg(unix)]
#[test]
fn workspace_shell_quotes_project_environment_values() {
    let f = Fixture::new(false);
    f.write_manifest(
        &manifest_text(&f).replace("value: 1", "value: \"O'Hara $(printf injected)\""),
    );
    f.apply();
    fs::hard_link(env!("CARGO_BIN_EXE_agentenv"), f.bin.join("agentenv")).unwrap();
    let path = std::env::join_paths(std::iter::once(f.bin.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let script = "eval \"$(agentenv workspace shell-init bash)\"\nagentenv workspace load example\nprintf '%s\\n' \"$PROJECT_FLAG\"\nagentenv workspace unload\n";
    let result = Command::new("/bin/bash")
        .arg("-c")
        .arg(script)
        .current_dir(&f.home)
        .env("AGENTENV_USER_HOME", &f.home)
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        "O'Hara $(printf injected)"
    );
}

#[cfg(unix)]
#[test]
fn start_uses_loaded_workspace_target_and_project_wide_home() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new(true);
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(&f.private)
        .status()
        .unwrap()
        .success());
    let exclude = f.private.join(".git/info/exclude");
    fs::write(&exclude, "/unrelated").unwrap();
    f.apply();
    assert_eq!(
        fs::read_to_string(&exclude).unwrap(),
        "/unrelated\n/.agentenv/.homedirs/\n/.agentenv/.states/\n"
    );
    // Start must restore a missing exclusion even after the initial apply.
    fs::write(&exclude, "/unrelated\n").unwrap();
    for agent in ["codex", "claude"] {
        let script = f.bin.join(agent);
        fs::write(&script, "#!/bin/sh\nprintf 'PWD:%s\\n' \"$PWD\"\nprintf 'ARGS:%s\\n' \"$*\"\nprintf 'CODEX_HOME:%s\\n' \"$CODEX_HOME\"\nprintf 'CLAUDE_CONFIG_DIR:%s\\n' \"$CLAUDE_CONFIG_DIR\"\nprintf 'PROJECT_FLAG:%s\\n' \"$PROJECT_FLAG\"\nprintf 'MODULE_FLAG:%s\\n' \"$MODULE_FLAG\"\nprintf 'ENABLE_CLAUDEAI_MCP_SERVERS:%s\\n' \"$ENABLE_CLAUDEAI_MCP_SERVERS\"\nprintf 'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC:%s\\n' \"$CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC\"\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let selected = f.repo.join("frontend");
    let invocation = selected.join("src");
    fs::create_dir(&invocation).unwrap();
    let config_root = agentenv::config::canonical(&f.private).unwrap();
    let codex = f.run_loaded(&invocation, &["start", "codex", "resume", "--last"]);
    assert!(
        codex.status.success(),
        "{}",
        String::from_utf8_lossy(&codex.stderr)
    );
    let text = String::from_utf8(codex.stdout).unwrap();
    assert!(
        text.contains(&format!(
            "PWD:{}",
            fs::canonicalize(&f.repo).unwrap().display()
        )),
        "{text}"
    );
    assert!(text.contains("ARGS:--no-daemon --disable daemon_auto_start resume --last"));
    assert!(text.contains(&format!(
        "CODEX_HOME:{}",
        config_root.join(".agentenv/.homedirs/codex").display()
    )));
    assert!(text.contains("PROJECT_FLAG:1"));
    assert!(text.contains("MODULE_FLAG:frontend"));
    let claude = f.run_loaded(&invocation, &["start", "claude", "--resume", "session"]);
    assert!(
        claude.status.success(),
        "{}",
        String::from_utf8_lossy(&claude.stderr)
    );
    let text = String::from_utf8(claude.stdout).unwrap();
    assert!(
        text.contains(&format!(
            "PWD:{}",
            fs::canonicalize(&f.repo).unwrap().display()
        )),
        "{text}"
    );
    assert!(text.contains("ARGS:--strict-mcp-config --setting-sources project --resume session"));
    assert!(text.contains(&format!(
        "CLAUDE_CONFIG_DIR:{}",
        config_root.join(".agentenv/.homedirs/claude").display()
    )));
    assert!(text.contains("ENABLE_CLAUDEAI_MCP_SERVERS:false"));
    assert!(text.contains("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC:1"));
    assert!(!f
        .private
        .join(".agentenv/.homedirs/claude")
        .join("settings.json")
        .exists());
    assert!(Command::new("git")
        .args(["check-ignore", "-q", ".agentenv/.homedirs/codex/auth.json"])
        .current_dir(&f.private)
        .status()
        .unwrap()
        .success());
    assert_eq!(
        fs::read_to_string(exclude).unwrap(),
        "/unrelated\n/.agentenv/.homedirs/\n/.agentenv/.states/\n"
    );
    assert!(!f.private.join(".gitignore").exists());
    assert!(!f.repo.join(".agents").exists());
    for path in ["codex", "claude", "state"] {
        assert!(!f.home.join(".agentenv").join(path).exists());
    }
}

#[test]
fn v2_manifest_uses_only_the_agentenv_directory() {
    let f = Fixture::new(false);
    let valid = manifest_text(&f);
    let manifest = f.private.join(".agentenv/project.yaml");
    fs::rename(&manifest, f.private.join("project.yaml")).unwrap();
    let missing = agentenv::config::load(&f.private).unwrap_err();
    assert_eq!(
        missing.context.unwrap().file.unwrap(),
        agentenv::config::canonical(&f.private)
            .unwrap()
            .join(".agentenv/project.yaml")
    );

    f.write_manifest(&valid.replace("uae@v2", "uae@v1"));
    let unsupported = agentenv::config::load(&f.private).unwrap_err();
    let context = unsupported.context.unwrap();
    assert_eq!(context.field.as_deref(), Some("apiVersion"));
    assert_eq!(context.expected.as_deref(), Some("uae@v2"));

    f.write_manifest(&valid);
    fs::write(f.private.join("project.yaml"), "unrelated: config\n").unwrap();
    assert!(agentenv::config::load(&f.private).is_ok());
}

#[cfg(unix)]
#[test]
fn existing_project_file_is_preserved() {
    let f = Fixture::new(false);
    fs::write(f.repo.join("AGENTS.md"), "project owned\n").unwrap();
    let result = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(14));
    assert_eq!(
        fs::read_to_string(f.repo.join("AGENTS.md")).unwrap(),
        "project owned\n"
    );
}

#[cfg(unix)]
#[test]
fn update_with_no_agent_cli_leaves_agent_configuration_pending() {
    let f = Fixture::new(false);
    fs::remove_file(f.bin.join("codex")).unwrap();
    fs::remove_file(f.bin.join("claude")).unwrap();
    let git = agentenv::find_executable("git").unwrap();
    std::os::unix::fs::symlink(git, f.bin.join("git")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_agentenv"))
        .args(["--json", "apply", "--target", f.repo.to_str().unwrap()])
        .current_dir(&f.private)
        .env("AGENTENV_USER_HOME", &f.home)
        .env("PATH", &f.bin)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        result["changes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|change| change.as_str().unwrap().starts_with("Skipped "))
            .count(),
        2
    );
    assert!(!f.repo.join("AGENTS.md").exists());
    assert!(!f.repo.join("CLAUDE.md").exists());
    assert!(!f.private.join(".agentenv/.homedirs/codex").exists());
    assert!(!f.private.join(".agentenv/.homedirs/claude").exists());
}

#[cfg(unix)]
#[test]
fn missing_agent_cli_is_skipped_until_update_after_installation() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new(false);
    fs::remove_file(f.bin.join("claude")).unwrap();
    fs::create_dir(f.private.join("market")).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&manifest.replace(
        "marketplaces: []",
        "marketplaces:\n  - type: local\n    source: market",
    ));

    let git = agentenv::find_executable("git").unwrap();
    std::os::unix::fs::symlink(git, f.bin.join("git")).unwrap();
    let codex = f.bin.join("codex");
    fs::write(&codex, include_str!("fixtures/native-market-cli.sh")).unwrap();
    fs::set_permissions(&codex, fs::Permissions::from_mode(0o755)).unwrap();

    let run = |command: &str| {
        Command::new(env!("CARGO_BIN_EXE_agentenv"))
            .args(["--json", command, "--target", f.repo.to_str().unwrap()])
            .current_dir(&f.private)
            .env("AGENTENV_USER_HOME", &f.home)
            .env("PATH", &f.bin)
            .output()
            .unwrap()
    };
    let setup = run("apply");
    assert!(
        setup.status.success(),
        "{}",
        String::from_utf8_lossy(&setup.stderr)
    );
    let result: Value = serde_json::from_slice(&setup.stdout).unwrap();
    assert!(result["changes"].as_array().unwrap().iter().any(|change| {
        change.as_str().unwrap().contains("Skipped claude-code")
            && change.as_str().unwrap().contains("agentenv apply")
    }));
    assert!(result["changes"].as_array().unwrap().iter().any(|change| {
        change
            .as_str()
            .unwrap()
            .contains("Registered codex marketplace")
    }));
    assert!(!f.repo.join("CLAUDE.md").exists());
    assert!(!f.private.join(".agentenv/.homedirs/claude").exists());
    let doctor = Command::new(env!("CARGO_BIN_EXE_agentenv"))
        .args(["--json", "doctor"])
        .current_dir(&f.private)
        .env("AGENTENV_USER_HOME", &f.home)
        .env("PATH", &f.bin)
        .output()
        .unwrap();
    assert!(
        doctor.status.success(),
        "{}",
        String::from_utf8_lossy(&doctor.stderr)
    );
    let report: Value = serde_json::from_slice(&doctor.stdout).unwrap();
    assert!(report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|check| { check["id"] == "agent.claude" && check["status"] == "SKIP" }));

    let claude = f.bin.join("claude");
    fs::write(&claude, include_str!("fixtures/native-market-cli.sh")).unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let update = run("apply");
    assert!(
        update.status.success(),
        "{}",
        String::from_utf8_lossy(&update.stderr)
    );
    let result: Value = serde_json::from_slice(&update.stdout).unwrap();
    assert!(result["changes"].as_array().unwrap().iter().any(|change| {
        change
            .as_str()
            .unwrap()
            .contains("Registered claude marketplace")
    }));
    assert!(f.repo.join("AGENTS.md").exists());
    assert!(!f.repo.join("CLAUDE.md").exists());
}

#[cfg(unix)]
#[test]
fn marketplace_and_project_plugin_use_native_name_and_check_version() {
    let f = Fixture::new(true);
    fs::create_dir(f.private.join("market")).unwrap();
    let original = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    let updated = original.replace("marketplaces: []", "marketplaces:\n  - type: local\n    source: market\n    agents: [codex]")
        .replace("  paths:", "  plugins:\n    - id: root-tool@native-market\n      version: ^1.4.0\n      agents: [codex]\n  paths:");
    f.write_manifest(&updated);
    let script = f.bin.join("codex");
    install_stateful_plugin_cli(&script);
    f.apply();
    let runtime_state = f.private.join(".agentenv/.states/codex");
    assert!(runtime_state.join("marketplaces.json").is_file());
    assert!(runtime_state.join("plugins.json").is_file());
    let root_guidance = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(root_guidance.contains("| root-tool@native-market | codex |"));
    assert!(root_guidance
        .contains("A plugin-bundled skill is allowed only if its root plugin is listed below"));
    f.json(&f.private, &["--json", "apply"]);
    let started = f.run_loaded(&f.repo.join("frontend"), &["start", "codex", "resume"]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert!(f
        .private
        .join(".agentenv/.homedirs/codex/.fake-native/plugins/root-tool@native-market")
        .is_file());
}

#[cfg(unix)]
#[test]
fn update_refreshes_only_unpinned_native_marketplaces() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new(false);
    for name in ["live", "pinned"] {
        let remote = f.private.join(name);
        fs::create_dir(&remote).unwrap();
        git_fixture(&remote, &["init", "-q"]);
        fs::write(remote.join("README.md"), "Marketplace fixture").unwrap();
        commit_fixture(&remote);
        git_fixture(&remote, &["tag", "v1.0.0"]);
    }
    let live_url = format!("file://{}", f.private.join("live").display()).replace(' ', "%20");
    let pinned_url = format!("file://{}", f.private.join("pinned").display()).replace(' ', "%20");
    let original = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&original.replace(
        "marketplaces: []",
        &format!("marketplaces:\n  - type: remote\n    source: {live_url}\n  - type: remote\n    source: {pinned_url}\n    ref: v1.0.0"),
    ));
    for agent in ["codex", "claude"] {
        let log = f.home.join(format!("{agent}.log"));
        let script = f.bin.join(agent);
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nlog='{}'\nfail='{}'\n{}",
                log.display(),
                f.home.join("native-refresh-fails").display(),
                include_str!("fixtures/native-market-refresh.sh")
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    f.apply();
    for agent in ["codex", "claude"] {
        let log = fs::read_to_string(f.home.join(format!("{agent}.log"))).unwrap();
        assert!(log.contains(&format!("marketplace add {live_url}")));
        assert!(log.contains(&format!("marketplace add {pinned_url}")));
        assert!(!log.contains("marketplace upgrade"));
        assert!(!log.contains("marketplace update"));
    }
    f.json(&f.repo, &["--json", "apply"]);
    for (agent, action) in [("codex", "upgrade"), ("claude", "update")] {
        let log = fs::read_to_string(f.home.join(format!("{agent}.log"))).unwrap();
        assert_eq!(
            log.matches(&format!("marketplace {action} live --json"))
                .count(),
            1
        );
        assert!(!log.contains(&format!("marketplace {action} pinned")));
    }

    fs::write(f.home.join("native-refresh-fails"), "").unwrap();
    let failed_native_refresh = f.apply();
    let warnings = failed_native_refresh["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().all(|warning| warning
        .as_str()
        .unwrap()
        .contains("Keeping the local registration")));

    for name in ["live", "pinned"] {
        fs::rename(
            f.private.join(name),
            f.private.join(format!("offline-{name}")),
        )
        .unwrap();
    }
    // Older projects may have working native registrations without an AgentEnv Git snapshot.
    let id = agentenv::workspace::id(&fs::canonicalize(&f.private).unwrap()).unwrap();
    fs::remove_dir_all(
        f.home
            .join(".agentenv/workspaces")
            .join(id)
            .join("git-sources-v1"),
    )
    .unwrap();
    let offline = f.apply();
    let warnings = offline["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().all(|warning| warning
        .as_str()
        .unwrap()
        .contains("Using local native Marketplace registrations")));
    for (agent, action) in [("codex", "upgrade"), ("claude", "update")] {
        let log = fs::read_to_string(f.home.join(format!("{agent}.log"))).unwrap();
        assert_eq!(
            log.matches(&format!("marketplace {action} live --json"))
                .count(),
            2
        );
        assert!(!log.contains(&format!("marketplace {action} pinned")));
    }
}

#[cfg(unix)]
#[test]
fn plugin_without_version_does_not_require_native_version_output() {
    let f = Fixture::new(true);
    fs::create_dir(f.private.join("market")).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - type: local\n    source: market\n    agents: [codex]",
        )
        .replace(
            "  paths:",
            "  plugins:\n    - id: frontend-react@native-market\n      agents: [codex]\n  paths:",
        );
    f.write_manifest(&manifest);
    let script = f.bin.join("codex");
    install_stateful_plugin_cli(&script);
    f.apply();
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
}

#[cfg(unix)]
#[test]
fn requested_plugin_version_reports_native_mismatch() {
    let f = Fixture::new(true);
    fs::create_dir(f.private.join("market")).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - type: local\n    source: market\n    agents: [codex]",
        )
        .replace(
            "  paths:",
            "  plugins:\n    - id: frontend-react@native-market\n      version: ^1.4.0\n      agents: [codex]\n  paths:",
        );
    f.write_manifest(&manifest);
    let script = f.bin.join("codex");
    install_stateful_plugin_cli(&script);
    let native = f.private.join(".agentenv/.homedirs/codex/.fake-native");
    fs::create_dir_all(&native).unwrap();
    fs::write(native.join("version"), "2.0.0").unwrap();
    let output = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(12));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("2.0.0"), "{error}");
    assert!(error.contains("^1.4.0"), "{error}");
    let state: Value = serde_json::from_slice(
        &fs::read(f.private.join(".agentenv/.states/codex/plugins.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        state["plugins"]["frontend-react@native-market"]["version"],
        "2.0.0"
    );
    f.write_manifest(&manifest.replace("  plugins:\n    - id: frontend-react@native-market\n      version: ^1.4.0\n      agents: [codex]\n", ""));
    f.apply();
    assert!(!native.join("plugins/frontend-react@native-market").exists());
}

#[test]
fn doctor_summarizes_failed_and_informational_checks_after_counts() {
    let f = Fixture::new(false);
    f.apply();
    fs::remove_file(f.repo.join("AGENTS.md")).unwrap();

    let json = f.run(&f.repo, &["--json", "doctor"]);
    assert_eq!(json.status.code(), Some(17));
    let report: Value = serde_json::from_slice(&json.stdout).unwrap();
    let checks = report["checks"].as_array().unwrap();
    assert!(checks.iter().any(|check| check["status"] == "FAIL"));
    assert!(checks.iter().any(|check| check["status"] == "INFO"));

    let result = f.run(&f.repo, &["doctor", "--console"]);
    assert_eq!(result.status.code(), Some(17));
    let text = String::from_utf8_lossy(&result.stdout);
    let title = text.rfind("Workspace needs attention").unwrap();
    let counts = text[title..].find("Checks").unwrap() + title;
    let (count_line, rest) = text[counts..].split_once('\n').unwrap();
    assert!(count_line.contains("failed"), "{text}");
    assert!(rest.starts_with("\n  Findings summary"), "{text}");
    for check in checks {
        let status = check["status"].as_str().unwrap();
        if matches!(status, "FAIL" | "INFO") {
            let id = check["id"].as_str().unwrap();
            assert!(rest.contains(id), "Missing {id} in summary: {rest}");
        }
    }
}

#[cfg(unix)]
#[test]
fn doctor_accepts_unknown_claude_settings_but_rejects_invalid_json() {
    let f = Fixture::new(false);
    f.apply();
    let home = f.repo.join(".claude");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("settings.json"), r#"{"mcpServers": {}}"#).unwrap();
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    fs::write(home.join("settings.json"), "{").unwrap();
    let result = f.run(&f.repo, &["--json", "doctor"]);
    assert_eq!(result.status.code(), Some(17));
    let output: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(output["checks"].as_array().unwrap().iter().any(|c| c["id"]
        .as_str()
        .unwrap_or("")
        .starts_with("claude.settings")
        && c["status"] == "FAIL"));
}

#[cfg(unix)]
#[test]
fn legacy_home_settings_move_to_the_project_and_preserve_unrelated_values() {
    let f = Fixture::new(false);
    for agent in ["codex", "claude"] {
        install_stateful_plugin_cli(&f.bin.join(agent));
        fs::create_dir_all(f.private.join(".agentenv/.homedirs").join(agent)).unwrap();
    }
    let old_codex = f.private.join(".agentenv/.homedirs/codex");
    let old_claude = f.private.join(".agentenv/.homedirs/claude");
    fs::create_dir_all(old_codex.join("rules")).unwrap();
    let target = agentenv::config::canonical(&f.repo).unwrap();
    fs::write(
        old_codex.join("config.toml"),
        format!("sandbox_mode = \"workspace-write\"\nmodel = \"old\"\n[projects.{}]\ntrust_level = \"trusted\"\n", serde_json::to_string(target.to_str().unwrap()).unwrap()),
    )
    .unwrap();
    fs::write(
        old_codex.join("rules/agentenv-managed.rules"),
        "# Generated by AgentEnv. Do not edit.\n",
    )
    .unwrap();
    fs::write(old_claude.join("settings.json"), r#"{"theme":"dark","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo old"}]}]}}"#).unwrap();
    fs::create_dir_all(f.repo.join(".codex")).unwrap();
    fs::create_dir_all(f.repo.join(".claude")).unwrap();
    fs::write(f.repo.join(".codex/config.toml"), "model = \"project\"\n").unwrap();
    fs::write(
        f.repo.join(".claude/settings.json"),
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo project"}]}]}}"#,
    )
    .unwrap();
    fs::create_dir_all(f.home.join(".codex")).unwrap();
    fs::create_dir_all(f.home.join(".claude")).unwrap();
    fs::write(f.home.join(".codex/config.toml"), "user = true\n").unwrap();
    fs::write(f.home.join(".claude/settings.json"), r#"{"theme":"light"}"#).unwrap();

    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert!(preview["changes"]
        .to_string()
        .contains("retain a migration backup"));
    assert!(old_codex.join("config.toml").exists());
    f.apply();
    assert!(!old_codex.join("config.toml").exists());
    assert!(!old_codex.join("rules/agentenv-managed.rules").exists());
    assert!(!old_claude.join("settings.json").exists());
    assert!(f.repo.join(".codex/.agentenv/legacy-config.toml").exists());
    assert!(f
        .repo
        .join(".claude/.agentenv/legacy-settings.json")
        .exists());
    let codex = fs::read_to_string(f.repo.join(".codex/config.toml"))
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    assert_eq!(codex["model"].as_str(), Some("project"));
    assert_eq!(codex["sandbox_mode"].as_str(), Some("workspace-write"));
    let claude = read_json_file(&f.repo.join(".claude/settings.json"));
    assert_eq!(claude["theme"], "dark");
    assert_eq!(claude["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
    assert_eq!(
        fs::read_to_string(f.home.join(".codex/config.toml")).unwrap(),
        "user = true\n"
    );
    assert_eq!(
        fs::read_to_string(f.home.join(".claude/settings.json")).unwrap(),
        r#"{"theme":"light"}"#
    );
    f.apply();
    use std::os::unix::fs::PermissionsExt;
    let executable = f.bin.join("codex");
    let original = f.bin.join("codex-original");
    fs::rename(&executable, &original).unwrap();
    fs::write(&executable, format!("#!/bin/sh\nif [ \"$1\" = --no-daemon ]; then printf '%s\\n' \"$@\"; exit 0; fi\nexec '{}' \"$@\"\n", original.display())).unwrap();
    fs::set_permissions(executable, fs::Permissions::from_mode(0o755)).unwrap();
    let started = f.run_loaded(&f.repo, &["start", "codex"]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    let args = String::from_utf8(started.stdout).unwrap();
    assert!(
        args.contains("projects=") && args.contains(target.to_str().unwrap()),
        "{args}"
    );
    let backup = f.repo.join(".codex/.agentenv/legacy-config.toml");
    let original_backup = fs::read(&backup).unwrap();
    fs::write(&backup, "projects = {}\n").unwrap();
    assert!(!f.run_loaded(&f.repo, &["start", "codex"]).status.success());
    fs::write(backup, original_backup).unwrap();
    let unowned = old_codex.join("rules/agentenv-managed.rules");
    fs::write(&unowned, "# Unrelated local file\n").unwrap();
    f.apply();
    assert_eq!(
        fs::read_to_string(unowned).unwrap(),
        "# Unrelated local file\n"
    );
}

#[cfg(unix)]
#[test]
fn doctor_includes_native_reports_without_changing_workspace_status() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new(false);
    f.apply();
    for (native, variable) in [("codex", "CODEX_HOME"), ("claude", "CLAUDE_CONFIG_DIR")] {
        let script = f.bin.join(native);
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nif [ \"$1\" = doctor ]; then\n touch \"${variable}/doctor-called\"\n printf 'report for %s in %s at %s\\n' '{native}' \"$PWD\" \"${variable}\"\n echo 'native warning' >&2\n exit 3\nfi\nexit 0\n"
            ),
        )
        .unwrap();
        fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    f.json(&f.repo, &["--json", "apply"]);
    assert!(f.run_loaded(&f.repo, &["start", "codex"]).status.success());
    assert!(f.run_loaded(&f.repo, &["start", "claude"]).status.success());
    for native in ["codex", "claude"] {
        assert!(!f
            .private
            .join(".agentenv/.homedirs")
            .join(native)
            .join("doctor-called")
            .exists());
    }
    let report = f.json(&f.repo, &["--json", "doctor"]);
    assert_eq!(report["status"], "valid");
    for native in ["codex", "claude"] {
        assert!(f
            .private
            .join(".agentenv/.homedirs")
            .join(native)
            .join("doctor-called")
            .exists());
        let check = report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["id"] == format!("doctor.{native}"))
            .unwrap();
        assert_eq!(check["status"], "INFO");
        let message = check["message"].as_str().unwrap();
        assert!(message.contains(&format!("report for {native}")));
        assert!(message.contains(f.repo.to_str().unwrap()));
        assert!(message.contains(
            f.private
                .join(".agentenv/.homedirs")
                .join(native)
                .to_str()
                .unwrap()
        ));
        assert!(message.contains("native warning"));
    }
    let console = f.run(&f.repo, &["doctor", "--console"]);
    let text = String::from_utf8_lossy(&console.stdout);
    assert!(text.contains("report for codex"));
    assert!(text.contains("report for claude"));
    assert!(text.contains("native warning"));
}

#[test]
fn marketplace_agent_defaults_merge_existing_homes_and_update() {
    let f = Fixture::new(false);
    let market = f.private.join("market/.agentenv");
    fs::create_dir_all(market.join("profiles/base/agents/codex")).unwrap();
    fs::create_dir_all(market.join("profiles/base/agents/claude-code")).unwrap();
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: test-market\nprofiles: [base]\n",
    )
    .unwrap();
    fs::write(
        market.join("profiles/base/profile.yaml"),
        "apiVersion: uae@v2\nid: base\nname: Base\nactivation: forced\n",
    )
    .unwrap();
    fs::write(market.join("profiles/base/agents/codex/config.toml"), "sandbox_mode = \"workspace-write\"\n[features]\ndaemon_auto_start = false\n[projects.\"<AGENTENV_CONFIG_PATH>\"]\ntrust_level = \"trusted\"\n[projects.\"<AGENTENV_CODE_PATH>\"]\ntrust_level = \"trusted\"\n").unwrap();
    fs::write(market.join("profiles/base/agents/claude-code/settings.json"), r#"{"env":{"AGENTENV_MARKET_PATH":"<AGENTENV_CODE_PATH>","AGENTENV_MARKET_KEEP":"true"},"permissions":{"allow":["Read"]}}"#).unwrap();
    let original = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&original.replace("marketplaces: []", "marketplaces:\n  - type: local\n    source: market\n    agentenv: true\n    plugins: false"));
    let codex = f.repo.join(".codex");
    let claude = f.repo.join(".claude");
    fs::create_dir_all(&codex).unwrap();
    fs::create_dir_all(&claude).unwrap();
    fs::write(codex.join("config.toml"), "# local comment\nsandbox_mode = \"read-only\"\nlocal_setting = 42\n[features]\ndaemon_auto_start = true\nlocal_feature = true\n").unwrap();
    fs::write(
        claude.join("settings.json"),
        r#"{"env":{"AGENTENV_PERSONAL":"7"},"permissions":{"allow":["Write"],"deny":["Bash"]}}"#,
    )
    .unwrap();
    f.trust_and_select_forced_profiles();
    f.apply();
    let codex_settings = fs::read_to_string(codex.join("config.toml")).unwrap();
    assert!(codex_settings.contains("# local comment"));
    assert!(codex_settings.contains("local_setting = 42"));
    assert!(codex_settings.contains("local_feature = true"));
    assert!(codex_settings.contains("sandbox_mode = \"workspace-write\""));
    assert!(codex_settings.contains("daemon_auto_start = false"));
    let codex_config: toml_edit::DocumentMut = codex_settings.parse().unwrap();
    for path in [&f.private, &f.repo] {
        let key = agentenv::config::canonical(path)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            codex_config["projects"][key.as_str()]["trust_level"].as_str(),
            Some("trusted")
        );
    }
    let claude_settings: Value =
        serde_json::from_slice(&fs::read(claude.join("settings.json")).unwrap()).unwrap();
    assert_eq!(claude_settings["env"]["AGENTENV_PERSONAL"], "7");
    assert_eq!(claude_settings["permissions"]["allow"][0], "Read");
    assert_eq!(claude_settings["permissions"]["deny"][0], "Bash");
    assert_eq!(
        claude_settings["env"]["AGENTENV_MARKET_PATH"],
        agentenv::config::canonical(&f.repo)
            .unwrap()
            .to_string_lossy()
            .as_ref()
    );
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    let mut local_settings = claude_settings;
    local_settings["env"]["AGENTENV_ADDED_AFTER_SETUP"] = Value::String("true".into());
    fs::write(
        claude.join("settings.json"),
        serde_json::to_vec(&local_settings).unwrap(),
    )
    .unwrap();
    fs::write(
        market.join("profiles/base/agents/codex/config.toml"),
        "sandbox_mode = \"danger-full-access\"\n",
    )
    .unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    let updated = fs::read_to_string(codex.join("config.toml")).unwrap();
    assert!(updated.contains("sandbox_mode = \"danger-full-access\""));
    assert!(updated.contains("local_setting = 42"));
    let updated_claude: Value =
        serde_json::from_slice(&fs::read(claude.join("settings.json")).unwrap()).unwrap();
    assert_eq!(updated_claude["env"]["AGENTENV_ADDED_AFTER_SETUP"], "true");
}

#[test]
fn root_instructions_link_to_scoped_files_with_encoded_paths() {
    let f = Fixture::new(true);
    fs::rename(f.repo.join("frontend"), f.repo.join("front end")).unwrap();
    f.write_manifest(&manifest_text(&f).replace("path: frontend", "path: 'front end'"));
    let template = f.private.join(".agentenv/agents/paths/front end/AGENTS.md");
    fs::create_dir_all(template.parent().unwrap()).unwrap();
    fs::write(&template, "Scoped instructions\n").unwrap();

    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert_eq!(preview["dryRun"], true);
    assert!(!f.repo.join("front end/AGENTS.md").exists());

    f.apply();
    let root = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(root.contains("[front end](front%20end/AGENTS.md)"));
    let scoped = fs::read_to_string(f.repo.join("front end/AGENTS.md")).unwrap();
    assert!(scoped.starts_with("Scoped instructions"));
    assert!(scoped.contains("Skill rules and scope"));
    assert_eq!(
        fs::read_to_string(template).unwrap(),
        "Scoped instructions\n"
    );
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
}

#[test]
fn empty_instructions_retire_managed_files_and_remove_scoped_links() {
    let f = Fixture::new(true);
    let template = f.private.join(".agentenv/agents/paths/frontend/AGENTS.md");
    fs::create_dir_all(template.parent().unwrap()).unwrap();
    fs::write(&template, "Frontend instructions\n").unwrap();
    f.apply();
    let output = f.repo.join("frontend/AGENTS.md");
    assert!(output.is_file());
    assert!(fs::read_to_string(f.repo.join("AGENTS.md"))
        .unwrap()
        .contains("[frontend](frontend/AGENTS.md)"));

    fs::write(&template, " \t\r\n\u{2003}").unwrap();
    let preview = f.json(&f.repo, &["--json", "apply", "--dry-run"]);
    assert!(preview["changes"]
        .to_string()
        .contains("frontend/AGENTS.md"));
    assert!(output.is_file());
    assert!(template.is_file());
    f.json(&f.repo, &["--json", "apply"]);
    assert!(!output.exists());
    assert!(!template.exists());
    let root = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(root.contains("- frontend\n"));
    assert!(!root.contains("(frontend/AGENTS.md)"));
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    assert!(f.json(&f.repo, &["--json", "apply"])["changes"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn whitespace_only_root_instructions_are_not_written() {
    let f = Fixture::new(false);
    let manifest = manifest_text(&f).replace(
        "  paths:",
        "  documentation:\n    arc42: {enabled: false, path: docs/arc42}\n    adr: {enabled: false, path: docs/adr}\n    project: {enabled: false, path: docs/project}\n  paths:",
    );
    f.write_manifest(&manifest);
    let template = f.private.join(".agentenv/agents/AGENTS.md");
    fs::write(&template, "").unwrap();
    f.apply();
    assert!(!f.repo.join("AGENTS.md").exists());
    assert!(!template.exists());
    fs::write(&template, "Root instructions\n").unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    assert!(f.repo.join("AGENTS.md").is_file());
    fs::write(&template, "\n\t \u{2003}").unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    assert!(!f.repo.join("AGENTS.md").exists());
    assert!(!template.exists());
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
}

#[test]
fn apply_cleans_only_empty_private_instruction_templates() {
    let f = Fixture::new(false);
    let paths = f.private.join(".agentenv/agents/paths");
    let empty = paths.join("nested/unused/AGENTS.md");
    let nonempty = paths.join("other/AGENTS.md");
    let notes = paths.join("nested/unused/NOTES.md");
    for path in [&empty, &nonempty] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
    }
    fs::write(&empty, "\u{2003}\t\n").unwrap();
    fs::write(&nonempty, "Keep these instructions\n").unwrap();
    fs::write(&notes, " \n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        fs::write(f.home.join("AGENTS.md"), " \n").unwrap();
        symlink(&f.home, paths.join("linked")).unwrap();
    }
    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert!(preview["changes"]
        .to_string()
        .contains("empty instruction template"));
    assert!(empty.is_file());
    f.apply();
    assert!(!empty.exists());
    assert_eq!(
        fs::read_to_string(nonempty).unwrap(),
        "Keep these instructions\n"
    );
    assert_eq!(fs::read_to_string(notes).unwrap(), " \n");
    #[cfg(unix)]
    {
        assert!(fs::symlink_metadata(paths.join("linked"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(f.home.join("AGENTS.md")).unwrap(), " \n");
    }
}

#[test]
fn empty_instructions_preserve_generated_guidance_and_modified_files() {
    let f = Fixture::new(false);
    let template = f.private.join(".agentenv/agents/AGENTS.md");
    fs::write(&template, " \n").unwrap();
    f.apply();
    let output = f.repo.join("AGENTS.md");
    assert!(fs::read_to_string(&output)
        .unwrap()
        .contains("docs/project"));

    let manifest = manifest_text(&f).replace(
        "  paths:",
        "  documentation:\n    arc42: {enabled: false, path: docs/arc42}\n    adr: {enabled: false, path: docs/adr}\n    project: {enabled: false, path: docs/project}\n  paths:",
    );
    f.write_manifest(&manifest);
    fs::write(&output, "Project edits\n").unwrap();
    let apply = f.run(&f.repo, &["--json", "apply"]);
    assert!(!apply.status.success());
    assert_eq!(fs::read_to_string(output).unwrap(), "Project edits\n");
}

#[test]
fn shared_instruction_templates_precede_generated_root_guidance() {
    let f = Fixture::new(true);
    let market = f.private.join("market/.agentenv");
    let profile = market.join("profiles/baseline");
    fs::create_dir_all(&profile).unwrap();
    let base = f.private.join(".agentenv/agents/AGENTS.md");
    fs::write(&base, "# Shared project base\n").unwrap();
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: test-market\nprofiles: [baseline]\n",
    )
    .unwrap();
    fs::write(
        profile.join("profile.yaml"),
        "apiVersion: uae@v2\nid: baseline\nname: Baseline\nactivation: forced\n",
    )
    .unwrap();
    fs::write(profile.join("instructions.md"), "Shared profile guidance\n").unwrap();
    f.write_manifest(&manifest_text(&f).replace(
        "marketplaces: []",
        "marketplaces:\n  - {type: local, source: market, agentenv: true, plugins: false}",
    ));
    f.trust_and_select_forced_profiles();
    f.apply();
    let output = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(output.starts_with("# Shared project base"));
    assert!(output.contains("Shared profile guidance"));
    assert!(output.contains("Skill rules and scope"));
    assert!(output.contains("docs/project"));
    assert!(!f.repo.join("CLAUDE.md").exists());
    assert_eq!(
        fs::read_to_string(&base).unwrap(),
        "# Shared project base\n"
    );
    f.write_manifest(
        &manifest_text(&f).replace("agents: [codex, claude-code]", "agents: [claude-code]"),
    );
    f.json(&f.private, &["--json", "apply"]);
    assert!(fs::read_to_string(f.repo.join("AGENTS.md"))
        .unwrap()
        .starts_with("# Shared project base"));
    assert!(!f.repo.join("CLAUDE.md").exists());
}

#[test]
fn project_agent_settings_override_marketplaces_on_every_apply() {
    let f = Fixture::new(false);
    let market = f.private.join("market/.agentenv");
    let codex_template = f.private.join(".agentenv/agents/codex/config.toml");
    let claude_template = f.private.join(".agentenv/agents/claude-code/settings.json");
    let codex_default = market.join("profiles/base/agents/codex/config.toml");
    let claude_default = market.join("profiles/base/agents/claude-code/settings.json");
    for path in [
        &codex_template,
        &claude_template,
        &codex_default,
        &claude_default,
    ] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
    }
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: test-market\nprofiles: [base]\n",
    )
    .unwrap();
    fs::create_dir_all(market.join("profiles/base")).unwrap();
    fs::write(
        market.join("profiles/base/profile.yaml"),
        "apiVersion: uae@v2\nid: base\nname: Base\nactivation: forced\n",
    )
    .unwrap();
    fs::write(
        &codex_default,
        "[features]\nmode = 'market'\nfrom_market = true\n",
    )
    .unwrap();
    fs::write(
        &claude_default,
        r#"{"permissions":{"allow":["Bash(cargo test)"],"defaultMode":"default"}}"#,
    )
    .unwrap();
    fs::write(
        &codex_template,
        "[features]\nmode = 'project'\n[projects.\"<AGENTENV_CODE_PATH>\"]\ntrust_level = 'trusted'\n",
    )
    .unwrap();
    fs::write(
        &claude_template,
        r#"{"permissions":{"allow":["Read"],"additionalDirectories":["<AGENTENV_CONFIG_PATH>"]}}"#,
    )
    .unwrap();
    f.write_manifest(&manifest_text(&f).replace(
        "marketplaces: []",
        "marketplaces:\n  - type: local\n    source: market\n    agentenv: true\n    plugins: false",
    ));
    let codex_settings = f.repo.join(".codex/config.toml");
    let claude_settings = f.repo.join(".claude/settings.json");
    for path in [&codex_settings, &claude_settings] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
    }

    f.trust_and_select_forced_profiles();
    for apply in [true, false] {
        fs::write(
            &codex_settings,
            "[features]\nmode = 'local'\nlocal_only = true\n",
        )
        .unwrap();
        fs::write(
            &claude_settings,
            r#"{"permissions":{"allow":["Bash(cargo test)"],"deny":["Write"]},"autoMemoryEnabled":true}"#,
        )
        .unwrap();
        if apply {
            let preview = f.json(
                &f.private,
                &[
                    "--json",
                    "apply",
                    "--dry-run",
                    "--target",
                    f.repo.to_str().unwrap(),
                ],
            );
            let changes = preview["changes"].as_array().unwrap();
            for agent in ["codex", "claude-code"] {
                assert!(changes.iter().any(|change| change
                    .as_str()
                    .unwrap()
                    .contains(&format!("Would merge {agent} project settings"))));
            }
            assert!(fs::read_to_string(&codex_settings)
                .unwrap()
                .contains("mode = 'local'"));
            f.apply();
        } else {
            f.json(&f.private, &["--json", "apply"]);
        }
        let codex: toml_edit::DocumentMut = fs::read_to_string(&codex_settings)
            .unwrap()
            .parse()
            .unwrap();
        let target = agentenv::config::canonical(&f.repo).unwrap();
        assert_eq!(codex["features"]["mode"].as_str(), Some("project"));
        assert_eq!(codex["features"]["from_market"].as_bool(), Some(true));
        assert_eq!(codex["features"]["local_only"].as_bool(), Some(true));
        assert_eq!(
            codex["projects"][target.to_str().unwrap()]["trust_level"].as_str(),
            Some("trusted")
        );
        let claude: Value = serde_json::from_slice(&fs::read(&claude_settings).unwrap()).unwrap();
        let config = agentenv::config::canonical(&f.private).unwrap();
        assert_eq!(claude["permissions"]["allow"], serde_json::json!(["Read"]));
        assert_eq!(claude["permissions"]["deny"], serde_json::json!(["Write"]));
        assert_eq!(claude["permissions"]["defaultMode"], "default");
        assert_eq!(
            claude["permissions"]["additionalDirectories"][0],
            config.to_str().unwrap()
        );
        assert_eq!(claude["autoMemoryEnabled"], true);
    }

    let before = fs::read(&claude_settings).unwrap();
    fs::write(&claude_template, "[]").unwrap();
    let result = f.run(&f.private, &["--json", "apply"]);
    assert_eq!(result.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(error["message"].as_str().unwrap().contains("settings.json"));
    assert_eq!(fs::read(&claude_settings).unwrap(), before);
}

#[test]
fn invalid_marketplace_defaults_leave_local_config_intact() {
    let f = Fixture::new(false);
    let market = f.private.join("market/.agentenv");
    fs::create_dir_all(market.join("profiles/base/agents/codex")).unwrap();
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: test-market\nprofiles: [base]\n",
    )
    .unwrap();
    fs::write(
        market.join("profiles/base/profile.yaml"),
        "apiVersion: uae@v2\nid: base\nname: Base\nactivation: forced\n",
    )
    .unwrap();
    fs::write(
        market.join("profiles/base/agents/codex/config.toml"),
        "sandbox_mode = [\n",
    )
    .unwrap();
    let original = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&original.replace("marketplaces: []", "marketplaces:\n  - type: local\n    source: market\n    agentenv: true\n    plugins: false"));
    let codex = f.private.join(".agentenv/.homedirs/codex");
    fs::create_dir_all(&codex).unwrap();
    fs::write(codex.join("config.toml"), "sandbox_mode = \"read-only\"\n").unwrap();
    f.trust_marketplaces();
    let output = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert!(!output.status.success());
    assert_eq!(
        fs::read_to_string(codex.join("config.toml")).unwrap(),
        "sandbox_mode = \"read-only\"\n"
    );
}

#[cfg(unix)]
#[test]
fn speckit_selects_private_root_without_linking_specify() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new(false);
    fs::create_dir(f.private.join(".specify")).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("path: openspec", "path: .specify")
        .replace("type: openspec", "type: speckit");
    f.write_manifest(&manifest);
    f.apply();
    assert!(!f.repo.join(".specify").exists());
    let script = f.bin.join("claude");
    fs::write(
        &script,
        "#!/bin/sh\nprintf 'SPECIFY_INIT_DIR:%s\\n' \"$SPECIFY_INIT_DIR\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let output = f.run_loaded(&f.repo, &["start", "claude", "--help"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8(output.stdout).unwrap().contains(&format!(
        "SPECIFY_INIT_DIR:{}",
        fs::canonicalize(&f.private).unwrap().display()
    )));
}

#[test]
fn apply_recreates_enabled_private_specification_and_documentation_directories() {
    let f = Fixture::new(false);
    fs::remove_dir_all(f.private.join("openspec")).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("  paths:", "  documentation:\n    arc42:\n      enabled: true\n      path: architecture/arc42\n    adr:\n      enabled: true\n      path: docs/adr\n  paths:");
    f.write_manifest(&manifest);
    f.apply();
    for path in [
        "openspec",
        "openspec/specs",
        "architecture/arc42",
        "docs/adr",
    ] {
        assert!(f.private.join(path).is_dir(), "{path}");
    }
    f.apply();
}

#[test]
fn apply_recreates_speckit_directories_and_skips_disabled_documentation() {
    let f = Fixture::new(false);
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("path: openspec", "path: .specify")
        .replace("type: openspec", "type: speckit")
        .replace("  paths:", "  documentation:\n    arc42:\n      enabled: false\n      path: docs/arc42\n    adr:\n      enabled: false\n      path: docs/adr\n  paths:");
    f.write_manifest(&manifest);
    f.apply();
    assert!(f.private.join(".specify").is_dir());
    assert!(f.private.join("specs").is_dir());
    assert!(!f.private.join("docs/arc42").exists());
    assert!(!f.private.join("docs/adr").exists());
    assert!(f.private.join("docs/project").is_dir());
    assert!(!f.repo.join(".specify").exists());
}

#[test]
fn apply_dry_run_does_not_create_private_directories() {
    let f = Fixture::new(false);
    fs::remove_dir_all(f.private.join("openspec")).unwrap();
    let _ = f.run(
        &f.private,
        &["apply", "--dry-run", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!f.private.join("openspec").exists());
}

#[cfg(unix)]
#[test]
fn apply_does_not_create_documentation_outside_private_root() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new(false);
    let outside = f._tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, f.private.join("docs")).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("  paths:", "  documentation:\n    arc42:\n      enabled: true\n      path: docs/arc42\n    adr:\n      enabled: false\n      path: docs/adr\n  paths:");
    f.write_manifest(&manifest);
    let output = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(!outside.join("arc42").exists());
}

#[cfg(unix)]
#[test]
fn update_can_clone_a_local_git_url_into_new_target() {
    let f = Fixture::new(false);
    fs::write(f.repo.join("README.md"), "test\n").unwrap();
    assert!(Command::new("git")
        .arg("-C")
        .arg(&f.repo)
        .args(["add", "README.md"])
        .status()
        .unwrap()
        .success());
    assert!(Command::new("git")
        .arg("-C")
        .arg(&f.repo)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "Initial"
        ])
        .status()
        .unwrap()
        .success());
    let bare = f._tmp.path().join("source repo.git");
    assert!(Command::new("git")
        .args(["clone", "--bare", "-q"])
        .arg(&f.repo)
        .arg(&bare)
        .status()
        .unwrap()
        .success());
    let updated = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "type: github\n    source: acme/demo\n    ref: main",
            &format!(
                "type: remote\n    source: {:?}",
                format!("file://{}", bare.display().to_string().replace(' ', "%20"))
            ),
        );
    f.write_manifest(&updated);
    let target = f._tmp.path().join("cloned-code");
    let result = f.run(&f.private, &["apply", "--target", target.to_str().unwrap()]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(target.join("README.md").exists());
    assert!(target.join("AGENTS.md").exists());
}

#[test]
fn local_repository_uses_source_without_cloning() {
    let f = Fixture::new(false);
    let original = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    let source = fs::canonicalize(&f.repo).unwrap();
    f.write_manifest(&original.replace(
        "type: github\n    source: acme/demo\n    ref: main",
        &format!(
            "type: local\n    source: {:?}",
            source.display().to_string()
        ),
    ));
    let unused_target = f._tmp.path().join("unused-target");
    let result = f.run(
        &f.private,
        &["apply", "--target", unused_target.to_str().unwrap()],
    );
    assert!(
        result.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(source.join("AGENTS.md").exists());
    assert!(!unused_target.exists());
}

#[test]
fn apply_previews_and_reconciles_a_local_target_without_git() {
    let f = Fixture::new(false);
    let target = f._tmp.path().join("local-code");
    fs::create_dir(&target).unwrap();
    let existing = target.join("README.md");
    fs::write(&existing, "Project owned\n").unwrap();

    let remote_apply = f.run(
        &f.private,
        &["--json", "apply", "--target", target.to_str().unwrap()],
    );
    assert_eq!(remote_apply.status.code(), Some(11));
    assert!(!target.join("AGENTS.md").exists());

    let manifest = manifest_text(&f).replace(
        "type: github\n    source: acme/demo\n    ref: main",
        "type: local\n    source: ../local-code",
    );
    f.write_manifest(&format!("specificationLocation: code\n{manifest}"));
    let target = agentenv::config::canonical(&target).unwrap();
    let warning = format!(
        "Could not add generated files to exclusion info. No Git repository found at {}.",
        target.display()
    );
    let preview = f.json(&f.private, &["--json", "apply", "--dry-run"]);
    assert_eq!(preview["warnings"], serde_json::json!([warning]));
    assert!(!target.join("AGENTS.md").exists());
    assert!(!target.join("openspec").exists());

    let applied = f.json(&f.private, &["--json", "apply"]);
    assert_eq!(applied["warnings"], serde_json::json!([warning]));
    assert!(target.join("AGENTS.md").is_file());
    assert!(target.join("openspec/specs").is_dir());
    assert!(!target.join(".git").exists());
    assert_eq!(fs::read_to_string(existing).unwrap(), "Project owned\n");

    let doctor = f.json(&target, &["--json", "doctor"]);
    assert_eq!(doctor["status"], "valid");
    assert!(doctor["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|check| { check["id"] == "repository.gitExclusions" && check["status"] == "SKIP" }));
    assert!(f.run_loaded(&target, &["start", "codex"]).status.success());
}

fn create_skill(path: &Path, name: &str, body: &str) {
    fs::create_dir_all(path).unwrap();
    fs::write(
        path.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Help with {name}.\n---\n\n{body}\n"),
    )
    .unwrap();
}

fn manifest_text(f: &Fixture) -> String {
    fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap()
}

#[cfg(unix)]
#[test]
fn marketplace_skills_resolve_using_the_marketplace_catalog() {
    let f = Fixture::new(false);
    let market = f.private.join("market");
    fs::create_dir_all(market.join(".agentenv")).unwrap();
    fs::write(
        market.join(".agentenv/marketplace.yaml"),
        "apiVersion: uae@v2\nid: team-market\nprofiles: []\n",
    )
    .unwrap();
    create_skill(&market.join("skills/review"), "review", "Review changes.");
    let manifest = manifest_text(&f)
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - {type: local, source: market, agentenv: true, plugins: false}",
        )
        .replace(
            "  paths:",
            "  skills:\n    - {type: marketplace, source: team-market, name: review}\n  paths:",
        );
    f.write_manifest(&manifest);
    f.apply();
    let copied = f.repo.join(".agents/skills/review/SKILL.md");
    assert!(fs::read_to_string(copied)
        .unwrap()
        .contains("Review changes."));
}

#[cfg(unix)]
#[test]
fn direct_skills_copy_assets_and_compose_nested_instructions() {
    let f = Fixture::new(true);
    let root_skill = f.private.join("skills/one/core");
    let frontend_skill = f.private.join("skills/two/review");
    let child_skill = f.private.join("skills/three/audit");
    let backend_skill = f.private.join("skills/four/service");
    create_skill(&root_skill, "core", "Private rules.");
    create_skill(&frontend_skill, "review", "Review changes.");
    create_skill(&child_skill, "audit", "Audit code.");
    create_skill(&backend_skill, "service", "Backend service rules.");
    fs::write(frontend_skill.join("asset.bin"), [0u8, 255, 17]).unwrap();
    fs::create_dir(f.repo.join("frontend/forms")).unwrap();
    let manifest = manifest_text(&f)
        .replace("  paths:", "  skills:\n    - type: local\n      source: ./skills\n      name: core\n  paths:")
        .replace("    - path: frontend\n", "    - path: frontend\n      skills:\n        - type: local\n          source: ./skills\n          name: review\n")
        .replace("    - path: backend", "    - path: frontend/forms\n      skills:\n        - type: local\n          source: ./skills\n          name: audit\n    - path: backend\n      skills:\n        - type: local\n          source: ./skills\n          name: service");
    f.write_manifest(&manifest);
    let dry = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    let changes = dry["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        changes.contains("Resolved frontend/forms: skills [audit, core, review]"),
        "{changes}"
    );
    assert!(!f.home.join(".agentenv").exists());
    assert!(!f.repo.join(".agents").exists());

    f.apply();
    let nested = f.repo.join("frontend/forms");
    let rule = fs::read_to_string(nested.join("AGENTS.md")).unwrap();
    assert!(rule.contains("| audit |"));
    assert!(rule.contains("| core | Help with core. | Repository-wide | Local: ./skills |"));
    assert!(rule.contains("| review | Help with review. | frontend | Local: ./skills |"));
    assert!(rule.contains("For tasks affecting files in `frontend/forms/`, use only skills"));
    assert!(rule.contains("| service | backend |"));
    assert!(!rule.contains("| review | frontend |\n"));
    let frontend_rule = fs::read_to_string(f.repo.join("frontend/AGENTS.md")).unwrap();
    assert!(frontend_rule.contains("| audit | frontend/forms |"));
    assert!(frontend_rule.contains("| service | backend |"));
    let root_rule = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(root_rule.contains("| review | frontend |"));
    assert!(!nested.join("CLAUDE.md").exists());
    assert_eq!(
        fs::read(f.private.join(".agentenv/agents/AGENTS.md")).unwrap(),
        b"Private shared rules\n"
    );
    for agent in [".agents", ".claude"] {
        let copy = f.repo.join("frontend").join(agent).join("skills/review");
        assert!(fs::symlink_metadata(&copy).unwrap().is_dir());
        assert_eq!(fs::read(copy.join("asset.bin")).unwrap(), [0u8, 255, 17]);
        assert_eq!(
            fs::read(copy.join("SKILL.md")).unwrap(),
            fs::read(frontend_skill.join("SKILL.md")).unwrap()
        );
        assert!(!nested.join(agent).join("skills/review").exists());
        assert!(f.repo.join(agent).join("skills/core/SKILL.md").is_file());
    }
    let backend_rule = fs::read_to_string(f.repo.join("backend/AGENTS.md")).unwrap();
    assert!(backend_rule.contains("| core |"));
    assert!(backend_rule.contains("| service | Help with service. | backend | Local: ./skills |"));
    assert!(backend_rule.contains("| review | frontend |"));
    assert_eq!(
        f.json(&f.private, &["--json", "apply"])["changes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    fs::write(frontend_skill.join("asset.bin"), [1u8, 0, 255]).unwrap();
    assert_eq!(
        f.run(&f.repo, &["--json", "doctor"]).status.code(),
        Some(17)
    );
    f.json(&f.private, &["--json", "apply"]);
    assert_eq!(
        fs::read(f.repo.join("frontend/.agents/skills/review/asset.bin")).unwrap(),
        [1u8, 0, 255]
    );
    assert!(fs::read_to_string(f.repo.join(".git/info/exclude"))
        .unwrap()
        .lines()
        .any(|entry| entry == "/frontend/.agents/skills/review/"));
    assert!(!fs::read_to_string(f.repo.join(".git/info/exclude"))
        .unwrap()
        .lines()
        .any(|entry| entry == "/frontend/.agents/skills/review/SKILL.md"));
    assert!(Command::new("git")
        .arg("-C")
        .arg(&f.repo)
        .args([
            "check-ignore",
            "-q",
            "--",
            "frontend/.agents/skills/review/asset.bin"
        ])
        .status()
        .unwrap()
        .success());
    assert!(!Command::new("git")
        .arg("-C")
        .arg(&f.repo)
        .args(["check-ignore", "-q", "--", "frontend/.agents/README.md"])
        .status()
        .unwrap()
        .success());
    f.write_manifest(&manifest.replace("      skills:\n        - type: local\n          source: ./skills\n          name: review\n", ""));
    f.json(&f.private, &["--json", "apply"]);
    assert!(!f.repo.join("frontend/.agents/skills/review").exists());
    assert!(!fs::read_to_string(nested.join("AGENTS.md"))
        .unwrap()
        .contains("| review |"));
}

#[cfg(unix)]
#[test]
fn git_skill_uses_cached_commit_offline_and_doctor_checks_remote_head() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new(true);
    let source = f.private.join("market");
    create_skill(
        &source.join("arbitrary/subdirectory"),
        "review",
        "Review changes.",
    );
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&source)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Tester",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-qm",
        "Initial skill",
    ]);
    let selected = git(&["rev-parse", "HEAD"]);
    let manifest = manifest_text(&f).replace("    - path: frontend\n", &format!(
        "    - path: frontend\n      skills:\n        - type: remote\n          source: file://{}\n          name: review\n", source.display()));
    f.write_manifest(&manifest);
    f.apply();
    let workspace_id = agentenv::workspace::id(&fs::canonicalize(&f.private).unwrap()).unwrap();
    let state_path = f
        .home
        .join(".agentenv/workspaces")
        .join(workspace_id)
        .join("workspace.json");
    let state: agentenv::workspace::Workspace =
        serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    assert!(state
        .selections
        .iter()
        .flat_map(|selection| selection.skills.values())
        .any(|skill| skill.revision.ends_with(&format!("#{selected}"))));
    let copied = f.repo.join("frontend/.agents/skills/review/SKILL.md");
    assert!(fs::read_to_string(&copied)
        .unwrap()
        .contains("Review changes."));
    let agent = f.bin.join("codex");
    fs::write(&agent, "#!/bin/sh\necho native-started\n").unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    let offline = f.private.join("offline-market");
    fs::rename(&source, &offline).unwrap();
    let started = f.run_loaded(&f.repo.join("frontend"), &["start", "codex"]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(started.stdout, b"native-started\n");
    let saved_state = fs::read(&state_path).unwrap();
    let instructions = f.repo.join("AGENTS.md");
    let saved_instructions = fs::read(&instructions).unwrap();
    let offline_apply = f.json(&f.private, &["--json", "apply"]);
    assert!(offline_apply["warnings"]
        .to_string()
        .contains("Using local revision"));
    assert_eq!(fs::read(&state_path).unwrap(), saved_state);
    assert_eq!(fs::read(&instructions).unwrap(), saved_instructions);

    fs::remove_dir_all(state_path.with_file_name("git-sources-v1")).unwrap();
    let legacy_apply = f.json(&f.private, &["--json", "apply"]);
    assert!(legacy_apply["warnings"].to_string().contains(&selected));
    assert_eq!(fs::read(&state_path).unwrap(), saved_state);

    // A different ref has never been fetched and must not silently reuse the old ref.
    f.write_manifest(&manifest.replace(
        "          name: review",
        "          ref: unknown-ref\n          name: review",
    ));
    let refused = f.run(&f.private, &["--json", "apply"]);
    assert_eq!(refused.status.code(), Some(11));
    assert!(
        String::from_utf8_lossy(&refused.stdout).contains("Apply blocked"),
        "{}",
        String::from_utf8_lossy(&refused.stdout)
    );
    assert_eq!(fs::read(&state_path).unwrap(), saved_state);
    assert_eq!(fs::read(&instructions).unwrap(), saved_instructions);
    f.write_manifest(&manifest);
    fs::rename(&offline, &source).unwrap();
    fs::write(
        source.join("arbitrary/subdirectory/SKILL.md"),
        "---\nname: review\ndescription: Updated review metadata.\n---\n\nUpdated review.\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Tester",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-qm",
        "Update skill",
    ]);
    assert_eq!(
        f.run(&f.repo, &["--json", "doctor"]).status.code(),
        Some(17)
    );
    f.json(&f.private, &["--json", "apply"]);
    assert!(fs::read_to_string(copied)
        .unwrap()
        .contains("Updated review."));
    let snapshots = fs::read_dir(state_path.parent().unwrap().join("config-catalogs-v1"))
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(snapshots.len(), 1);
    let snapshot: Value = serde_json::from_str(&snapshots[0]).unwrap();
    assert_eq!(
        snapshot["skill_descriptions"]["review"],
        "Updated review metadata."
    );
}

#[cfg(unix)]
#[test]
fn ambiguous_sources_and_unowned_skill_copies_are_preserved() {
    let f = Fixture::new(false);
    let first = f.private.join("skills/first");
    let second = f.private.join("skills/second");
    create_skill(&first, "review", "First review.");
    create_skill(&second, "review", "Second review.");
    f.write_manifest(&manifest_text(&f).replace(
        "  paths:",
        "  skills:\n    - type: local\n      source: ./skills\n      name: review\n  paths:",
    ));
    let setup = ["--json", "apply", "--target", f.repo.to_str().unwrap()];
    let failure = f.run(&f.private, &setup);
    assert_eq!(failure.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&failure.stdout).unwrap();
    assert_eq!(error["context"]["field"], "project.skills[0].name");
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("first/SKILL.md, second/SKILL.md"));
    fs::remove_dir_all(second).unwrap();
    let public = f.repo.join(".agents/skills/review/SKILL.md");
    fs::create_dir_all(public.parent().unwrap()).unwrap();
    fs::copy(first.join("SKILL.md"), &public).unwrap();
    assert_eq!(f.run(&f.private, &setup).status.code(), Some(14));
    fs::remove_file(&public).unwrap();
    f.apply();
    fs::write(&public, "public edit").unwrap();
    assert_eq!(
        f.run(&f.private, &["--json", "apply"]).status.code(),
        Some(14)
    );
    assert_eq!(fs::read(&public).unwrap(), b"public edit");
}

#[cfg(unix)]
fn profile_fixture() -> Fixture {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new(true);
    let profile = f.private.join("market/.agentenv/profiles/java");
    fs::create_dir_all(&profile).unwrap();
    fs::create_dir_all(profile.join("scripts")).unwrap();
    fs::write(
        profile.join("scripts/context.sh"),
        "#!/bin/sh\nprintf context\n",
    )
    .unwrap();
    fs::write(
        f.private.join("market/.agentenv/marketplace.yaml"),
        "apiVersion: uae@v2\nid: test-market\nprofiles:\n  - id: java\n    path: profiles/java/profile.yaml\n",
    )
    .unwrap();
    fs::write(profile.join("profile.yaml"), "apiVersion: uae@v2\nid: java\nname: Java\ntags: general\ndescription: Java rules\nactivation: forced\nassets: [scripts/context.sh]\naiHooks:\n  - id: context\n    event: SessionStart\n    command: '\"$AGENTENV_PROFILE_ROOT/scripts/context.sh\"'\n    commandWindows: 'echo context'\ngitHooks:\n  - id: verify\n    event: pre-commit\n    command: 'exit 0'\n    commandWindows: 'exit 0'\n").unwrap();
    let instructions = profile.join("instructions.md");
    fs::write(instructions, "Use Java conventions.\n").unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap()
        .replace("agents: [codex, claude-code]", "agents: [codex]")
        .replace("marketplaces: []", "marketplaces:\n  - type: local\n    source: market\n    agents: [codex]\n    agentenv: true");
    f.write_manifest(&manifest);
    let script = f.bin.join("codex");
    fs::write(&script, include_str!("fixtures/native-market-cli.sh")).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::hard_link(env!("CARGO_BIN_EXE_agentenv"), f.bin.join("agentenv")).unwrap();
    f.trust_and_select_forced_profiles();
    f
}

#[cfg(unix)]
#[test]
fn single_directory_applies_ai_hooks_and_defers_git_hooks_until_git_is_initialized() {
    let f = profile_fixture();
    for path in ["frontend", "backend"] {
        fs::create_dir(f.private.join(path)).unwrap();
    }
    let manifest = manifest_text(&f).replace(
        "  repository:\n    type: github\n    source: acme/demo\n    ref: main\n",
        "",
    );
    f.write_manifest(&format!("projectLayout: single\n{manifest}"));
    let root = &f.private;

    let applied = f.json(root, &["--json", "apply"]);
    let warnings = applied["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().any(|warning| warning
        .as_str()
        .unwrap()
        .contains("Skipped configured Git hooks")));
    assert!(root.join("AGENTS.md").is_file());
    assert!(root.join(".codex/hooks.json").is_file());
    assert!(root.join(".codex/config.toml").is_file());
    assert!(!root.join(".git").exists());
    assert!(!root.join(".agentenv/git-hooks").exists());
    assert_eq!(f.json(root, &["--json", "doctor"])["status"], "valid");

    git_fixture(root, &["init", "-q"]);
    let applied = f.json(root, &["--json", "apply"]);
    assert_eq!(applied["warnings"], serde_json::json!([]));
    assert!(root.join(".agentenv/git-hooks/pre-commit").is_file());
    assert!(fs::read_to_string(root.join(".git/info/exclude"))
        .unwrap()
        .lines()
        .any(|line| line == "/.agentenv/git-hooks/"));
    assert_eq!(f.json(root, &["--json", "doctor"])["status"], "valid");
}

#[cfg(unix)]
#[test]
fn apply_preserves_profile_selections_when_an_agentenv_catalog_is_removed() {
    let f = profile_fixture();
    let market = f.private.join("market/.agentenv");
    let catalog = market.join("marketplace.yaml");
    let profile = market.join("profiles/java/profile.yaml");
    fs::write(
        &profile,
        fs::read_to_string(&profile)
            .unwrap()
            .replace("activation: forced", "activation: optional"),
    )
    .unwrap();
    f.select_profile("java@market", ".");
    let selections = f.private.join(".agentenv/selections.yaml");
    let selected = "apiVersion: uae@v2\nselections:\n  - marketplace: market\n    profile: java\n    scope: .\n";
    fs::write(&selections, selected).unwrap();

    f.apply();
    let instructions = f.repo.join("AGENTS.md");
    assert!(fs::read_to_string(&instructions)
        .unwrap()
        .contains("Use Java conventions."));

    let contents = fs::read(&catalog).unwrap();
    fs::remove_file(&catalog).unwrap();
    f.apply();
    assert!(!fs::read_to_string(&instructions)
        .unwrap()
        .contains("Use Java conventions."));
    assert_eq!(fs::read_to_string(&selections).unwrap(), selected);

    fs::write(catalog, contents).unwrap();
    f.apply();
    assert!(fs::read_to_string(instructions)
        .unwrap()
        .contains("Use Java conventions."));
}

#[cfg(unix)]
#[test]
fn forced_marketplace_profile_installs_snippet_and_hooks() {
    use std::os::unix::fs::PermissionsExt;
    let f = profile_fixture();
    let result = f.json(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert_eq!(result["exitCode"], 0);
    assert!(fs::read_to_string(f.repo.join("AGENTS.md"))
        .unwrap()
        .contains("Use Java conventions."));
    assert!(f.repo.join(".agentenv/profile-assets").is_dir());
    let hooks: Value =
        serde_json::from_slice(&fs::read(f.repo.join(".codex/hooks.json")).unwrap()).unwrap();
    assert!(hooks["hooks"]["SessionStart"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap()
        .contains("_profile-hook"));
    assert!(
        fs::metadata(f.repo.join(".agentenv/git-hooks/pre-commit"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111
            != 0
    );
    let configured = Command::new("git")
        .arg("-C")
        .arg(&f.repo)
        .args(["config", "--get", "core.hooksPath"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&configured.stdout).trim(),
        fs::canonicalize(&f.repo)
            .unwrap()
            .join(".agentenv/git-hooks")
            .to_str()
            .unwrap()
    );
    let paths = std::env::join_paths(std::iter::once(f.bin.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let hook = f.repo.join(".agentenv/git-hooks/pre-commit");
    assert!(Command::new(&hook)
        .current_dir(&f.repo)
        .env("PATH", &paths)
        .status()
        .unwrap()
        .success());
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(f.run(&f.repo, &["doctor"]).status.code(), Some(17));
    f.json(&f.repo, &["--json", "apply"]);
    assert!(fs::metadata(&hook).unwrap().permissions().mode() & 0o111 != 0);
    let profile_file = f
        .private
        .join("market/.agentenv/profiles/java/profile.yaml");
    let original = fs::read_to_string(&profile_file).unwrap();
    fs::write(
        &profile_file,
        original.replace("command: 'exit 0'", "command: 'exit 7'"),
    )
    .unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(
        Command::new(&hook)
            .current_dir(&f.repo)
            .env("PATH", &paths)
            .status()
            .unwrap()
            .code(),
        Some(7)
    );
    let expanded = original.replace(
        "gitHooks:\n",
        "  - id: forced-update\n    event: PostToolUse\n    command: 'printf updated'\ngitHooks:\n",
    );
    fs::write(&profile_file, &expanded).unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    let hooks: Value =
        serde_json::from_slice(&fs::read(f.repo.join(".codex/hooks.json")).unwrap()).unwrap();
    assert!(hooks["hooks"]["PostToolUse"].is_null());
    f.trust_and_select_forced_profiles();
    f.json(&f.repo, &["--json", "apply"]);
    let hooks: Value =
        serde_json::from_slice(&fs::read(f.repo.join(".codex/hooks.json")).unwrap()).unwrap();
    assert!(hooks["hooks"]["PostToolUse"].is_array());
    fs::write(
        &profile_file,
        expanded.replace(
            "gitHooks:\n  - id: verify\n    event: pre-commit\n    command: 'exit 0'\n",
            "",
        ),
    )
    .unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    assert!(!f.repo.join(".agentenv/git-hooks/pre-commit").exists());
    assert!(!Command::new("git")
        .arg("-C")
        .arg(&f.repo)
        .args(["config", "--get", "core.hooksPath"])
        .output()
        .unwrap()
        .status
        .success());
}

#[cfg(unix)]
#[test]
fn revoking_marketplace_trust_removes_managed_output_after_dry_run() {
    let f = profile_fixture();
    f.apply();
    let instructions = f.repo.join("AGENTS.md");
    let hooks = f.repo.join(".codex/hooks.json");
    let git_hook = f.repo.join(".agentenv/git-hooks/pre-commit");
    assert!(fs::read_to_string(&instructions)
        .unwrap()
        .contains("Use Java conventions."));
    let before = fs::read(&hooks).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&manifest.replace("trusted: true", "trusted: false"));
    let preview = f.json(&f.repo, &["--json", "apply", "--dry-run"]);
    assert!(preview["warnings"]
        .to_string()
        .contains("requires explicit selection"));
    assert_eq!(fs::read(&hooks).unwrap(), before);
    assert!(git_hook.exists());
    f.json(&f.repo, &["--json", "apply"]);
    assert!(!fs::read_to_string(instructions)
        .unwrap_or_default()
        .contains("Use Java conventions."));
    assert!(!git_hook.exists());
    assert!(!hooks.exists() || !fs::read_to_string(hooks).unwrap().contains("SessionStart"));
}

#[cfg(unix)]
#[test]
fn optional_profile_new_hook_waits_for_private_selection() {
    let f = profile_fixture();
    let file = f
        .private
        .join("market/.agentenv/profiles/java/profile.yaml");
    let original = fs::read_to_string(&file)
        .unwrap()
        .replace("activation: forced", "activation: optional")
        .replace(
            "gitHooks:\n  - id: verify\n    event: pre-commit\n    command: 'exit 0'\n    commandWindows: 'exit 0'\n",
            "",
        );
    fs::write(&file, &original).unwrap();
    f.select_profile("java@market", "frontend");
    fs::create_dir_all(f.private.join(".agentenv")).unwrap();
    fs::write(f.private.join(".agentenv/selections.yaml"), "apiVersion: uae@v2\nselections:\n  - marketplace: market\n    profile: java\n    scope: frontend\n    hooks: [ai:context]\n").unwrap();
    f.json(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(fs::read_to_string(f.repo.join("frontend/AGENTS.md"))
        .unwrap()
        .contains("Use Java conventions."));
    let extra = "  - id: additional\n    event: PostToolUse\n    command: 'printf additional'\n";
    fs::write(&file, format!("{original}{extra}")).unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    let hooks: Value =
        serde_json::from_slice(&fs::read(f.repo.join(".codex/hooks.json")).unwrap()).unwrap();
    assert!(hooks["hooks"]["SessionStart"].is_array());
    assert!(hooks["hooks"]["PostToolUse"].is_null());
    let selection_file = f.private.join(".agentenv/selections.yaml");
    fs::write(
        &selection_file,
        fs::read_to_string(&selection_file)
            .unwrap()
            .replace("ai:context]", "ai:context, ai:additional]"),
    )
    .unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    let hooks: Value =
        serde_json::from_slice(&fs::read(f.repo.join(".codex/hooks.json")).unwrap()).unwrap();
    assert!(hooks["hooks"]["PostToolUse"].is_array());
    let command = hooks["hooks"]["SessionStart"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    let encoded = command.split_whitespace().last().unwrap();
    assert!(f
        .run(&f.repo, &["_profile-hook", encoded])
        .stdout
        .is_empty());
    assert_eq!(
        f.run(&f.repo.join("frontend"), &["_profile-hook", encoded])
            .stdout,
        b"context"
    );
}

#[cfg(unix)]
#[test]
fn profile_only_marketplace_needs_no_native_plugin_registration() {
    let f = profile_fixture();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "    agentenv: true",
            "    agentenv: true\n    plugins: false",
        );
    f.write_manifest(&manifest);
    f.json(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(f.repo.join(".codex/hooks.json").exists());
}

#[cfg(unix)]
#[test]
fn remote_profile_marketplace_loads_git_revision() {
    let f = profile_fixture();
    let market = f.private.join("market");
    create_skill(&market.join("skills/review"), "review", "Review changes.");
    assert!(Command::new("git")
        .args(["init", "-q"])
        .arg(&market)
        .status()
        .unwrap()
        .success());
    assert!(Command::new("git")
        .arg("-C")
        .arg(&market)
        .args(["add", ".agentenv", "skills"])
        .status()
        .unwrap()
        .success());
    assert!(Command::new("git")
        .arg("-C")
        .arg(&market)
        .args([
            "-c",
            "user.name=AgentEnv Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "Add profile"
        ])
        .status()
        .unwrap()
        .success());
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "type: local\n    source: market",
            &format!("type: remote\n    source: file://{}", market.display()),
        )
        .replace(
            "    agentenv: true",
            "    agentenv: true\n    plugins: false",
        )
        .replace(
            "  paths:",
            "  skills:\n    - {type: marketplace, source: test-market, name: review}\n  paths:",
        );
    f.write_manifest(&manifest);
    f.json(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    let instructions = f.repo.join("AGENTS.md");
    let applied = fs::read_to_string(&instructions).unwrap();
    assert!(applied.contains("Use Java conventions."));
    let skill = f.repo.join(".agents/skills/review/SKILL.md");
    assert!(fs::read_to_string(&skill)
        .unwrap()
        .contains("Review changes."));

    fs::rename(&market, f.private.join("offline-market")).unwrap();
    fs::remove_file(&skill).unwrap();
    let offline = f.apply();
    assert!(offline["warnings"]
        .to_string()
        .contains("Using local revision"));
    assert_eq!(fs::read_to_string(&instructions).unwrap(), applied);
    assert!(fs::read_to_string(&skill)
        .unwrap()
        .contains("Review changes."));

    // Browsing metadata alone is insufficient to regenerate profile instructions.
    let id = agentenv::workspace::id(&fs::canonicalize(&f.private).unwrap()).unwrap();
    let workspace = f.home.join(".agentenv/workspaces").join(id);
    assert!(workspace.join("config-catalogs-v1").is_dir());
    fs::remove_dir_all(workspace.join("git-sources-v1")).unwrap();
    let state = workspace.join("workspace.json");
    let applied_state = fs::read(&state).unwrap();
    fs::write(
        f.private.join(".agentenv/agents/AGENTS.md"),
        "An unapplied change\n",
    )
    .unwrap();
    let missing = f.run(&f.private, &["--json", "apply"]);
    assert_eq!(missing.status.code(), Some(11));
    let error: Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("No verified local source"));
    assert!(error["context"]["help"]
        .as_str()
        .unwrap()
        .contains("Check the configured Git URL and ref"));
    assert_eq!(fs::read_to_string(&instructions).unwrap(), applied);
    assert_eq!(fs::read(&state).unwrap(), applied_state);
}

fn git_fixture(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit_fixture(root: &Path) {
    git_fixture(root, &["add", "-A"]);
    git_fixture(
        root,
        &[
            "-c",
            "user.name=AgentEnv Test",
            "-c",
            "user.email=agentenv@example.invalid",
            "commit",
            "--allow-empty",
            "-qm",
            "test fixture",
        ],
    );
}

#[test]
fn layout_and_location_defaults_are_independent() {
    use agentenv::config::{load, ProjectLayout, SpecificationLocation};
    let f = Fixture::new(false);
    let base = manifest_text(&f);
    let loaded = load(&f.private).unwrap();
    assert_eq!(loaded.manifest.layout, ProjectLayout::Dual);
    assert_eq!(
        loaded.manifest.specification_location(),
        SpecificationLocation::Config
    );
    let legacy = format!("kind: project\n{base}");
    f.write_manifest(&legacy);
    assert_eq!(
        load(&f.private).unwrap().manifest.layout,
        ProjectLayout::Dual
    );
    let exported = agentenv::config::public_manifest(serde_yaml::from_str(&legacy).unwrap());
    assert!(exported.get("kind").is_none());
    f.write_manifest(&format!("specificationLocation: code\n{base}"));
    let loaded = load(&f.private).unwrap();
    assert_eq!(loaded.manifest.layout, ProjectLayout::Dual);
    assert_eq!(
        loaded.manifest.specification_location(),
        SpecificationLocation::Code
    );
    f.write_manifest(&format!("projectLayout: dual\n{base}"));
    assert_eq!(
        load(&f.private).unwrap().manifest.specification_location(),
        SpecificationLocation::Config
    );
    f.write_manifest(&format!(
        "projectLayout: single\nspecificationLocation: code\n{base}"
    ));
    assert_eq!(
        load(&f.private)
            .unwrap_err()
            .context
            .unwrap()
            .field
            .as_deref(),
        Some("project.repository")
    );
    let single = base.replace(
        "  repository:\n    type: github\n    source: acme/demo\n    ref: main\n",
        "",
    );
    f.write_manifest(&format!(
        "projectLayout: single\nspecificationLocation: code\n{single}"
    ));
    assert_eq!(
        load(&f.private)
            .unwrap_err()
            .context
            .unwrap()
            .field
            .as_deref(),
        Some("specificationLocation")
    );
}

#[test]
fn single_checkout_derives_all_roots_without_origin() {
    let f = Fixture::new(false);
    git_fixture(&f.private, &["init", "-q"]);
    let single = manifest_text(&f).replace(
        "  repository:\n    type: github\n    source: acme/demo\n    ref: main\n",
        "",
    );
    f.write_manifest(&format!("projectLayout: single\n{single}"));
    fs::write(
        f.private.join(".agentenv/agents/codex/config.toml"),
        "config_dir = \"<AGENTENV_CONFIG_PATH>\"\ncode_dir = \"<AGENTENV_CODE_PATH>\"\n",
    )
    .unwrap();
    let wrong = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!wrong.status.success());
    assert!(!f.private.join(".agents").exists());
    let preview = f.json(&f.private, &["--json", "apply", "--dry-run"]);
    assert!(preview["changes"]
        .to_string()
        .contains("specification root"));
    assert!(!f.private.join("openspec/specs").exists());
    assert!(!f.private.join(".agents").exists());
    let apply = f.json(&f.private, &["--json", "apply"]);
    let root = agentenv::config::canonical(&f.private).unwrap();
    assert_eq!(apply["target"], root.to_str().unwrap());
    assert!(root.join("openspec/specs").is_dir());
    assert!(!root.join("openspec").is_symlink());
    let toml: toml_edit::DocumentMut = fs::read_to_string(root.join(".codex/config.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(toml["config_dir"].as_str(), root.to_str());
    assert_eq!(toml["code_dir"].as_str(), root.to_str());
    let exclude = fs::read_to_string(root.join(".git/info/exclude")).unwrap();
    assert!(exclude.lines().any(|line| line == "/.agentenv/.homedirs/"));
    assert!(!exclude.lines().any(|line| line.starts_with("/openspec")));
    f.json(&root, &["--json", "apply"]);
    assert_eq!(f.json(&root, &["--json", "doctor"])["status"], "valid");
    assert!(f.run_loaded(&root, &["start", "codex"]).status.success());
}

#[test]
fn dual_code_uses_owned_target_specifications_and_detects_binding_drift() {
    let f = Fixture::new(true);
    let yaml = manifest_text(&f).replace("  paths:", "  documentation:\n    arc42: {enabled: true, path: docs/arc42}\n    adr: {enabled: true, path: docs/adr}\n  paths:");
    f.write_manifest(&format!(
        "projectLayout: dual\nspecificationLocation: code\n{yaml}"
    ));
    fs::create_dir_all(f.repo.join("openspec")).unwrap();
    fs::write(f.repo.join("openspec/kept.md"), "code-owned\n").unwrap();
    commit_fixture(&f.repo);
    let dry = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    let adr = agentenv::config::canonical(&f.repo)
        .unwrap()
        .join("docs")
        .join("adr");
    assert!(
        dry["changes"].as_array().unwrap().iter().any(|change| {
            change
                .as_str()
                .and_then(|text| text.strip_prefix("Create specification directory "))
                .is_some_and(|path| Path::new(path) == adr)
        }),
        "{dry}"
    );
    assert!(!f.repo.join("docs").exists());
    f.apply();
    f.json(&f.private, &["--json", "apply"]);
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    assert!(f.repo.join("openspec/specs").is_dir());
    assert!(f.repo.join("docs/arc42").is_dir());
    assert!(!f.private.join("docs").exists());
    assert!(!f.repo.join("frontend/openspec").exists());
    assert_eq!(
        fs::read_to_string(f.repo.join("openspec/kept.md")).unwrap(),
        "code-owned\n"
    );
    let exclude = fs::read(f.repo.join(".git/info/exclude")).unwrap();
    f.write_manifest(&format!(
        "projectLayout: dual\nspecificationLocation: config\n{yaml}"
    ));
    for args in [
        vec!["--json", "apply"],
        vec!["--json", "apply", "--dry-run"],
        vec!["--json", "doctor"],
    ] {
        let output = f.run(&f.private, &args);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Specification location mismatch"));
    }
    assert!(!f.run_loaded(&f.repo, &["start", "codex"]).status.success());
    assert_eq!(fs::read(f.repo.join(".git/info/exclude")).unwrap(), exclude);
    assert!(!f.private.join("docs").exists());
}

#[cfg(unix)]
#[test]
fn dual_rejects_linked_worktrees_and_duplicate_origins() {
    let f = Fixture::new(false);
    git_fixture(&f.repo, &["remote", "remove", "origin"]);
    commit_fixture(&f.repo);
    let linked = f._tmp.path().join("linked");
    git_fixture(
        &f.repo,
        &["worktree", "add", "--detach", linked.to_str().unwrap()],
    );
    let linked_manifest = linked.join(".agentenv/project.yaml");
    fs::create_dir_all(linked_manifest.parent().unwrap()).unwrap();
    fs::write(&linked_manifest, manifest_text(&f)).unwrap();
    let linked_output = f.run(
        &linked,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    let stdout = String::from_utf8_lossy(&linked_output.stdout);
    assert!(stdout.contains("share a Git common directory"), "{stdout}");
    assert!(!linked.join(".agents").exists());
    git_fixture(
        &f.repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/demo.git",
        ],
    );
    git_fixture(&f.private, &["init", "-q"]);
    git_fixture(
        &f.private,
        &["remote", "add", "origin", "git@github.com:acme/demo.git"],
    );
    let alias_output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    let stdout = String::from_utf8_lossy(&alias_output.stdout);
    assert!(stdout.contains("declared code origin"), "{stdout}");
    assert!(!f.private.join(".agents").exists());
}

#[test]
fn specification_move_worker() {
    use agentenv::config::SpecificationLocation;
    let Some(root) = std::env::var_os("AGENTENV_TEST_MOVE_ROOT") else {
        return;
    };
    let location =
        if std::env::var_os("AGENTENV_TEST_MOVE_LOCATION").as_deref() == Some("code".as_ref()) {
            SpecificationLocation::Code
        } else {
            SpecificationLocation::Config
        };
    let plan = agentenv::workspace::plan_specification_move(Path::new(&root), location).unwrap();
    println!("{}", plan.preview().join("\n"));
    match std::env::var("AGENTENV_TEST_MOVE_ACTION").as_deref() {
        Ok("execute") => agentenv::workspace::execute_specification_move(&plan).unwrap(),
        Ok("stale") => {
            fs::write(
                Path::new(&root).join("openspec/decision.md"),
                "edited after preview\n",
            )
            .unwrap();
            let error = agentenv::workspace::execute_specification_move(&plan).unwrap_err();
            assert!(
                error.message.contains("worktree must be clean")
                    || error.message.contains("move plan changed")
            );
        }
        _ => {}
    }
}

fn specification_move(f: &Fixture, location: &str, action: &str) -> Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "specification_move_worker", "--nocapture"])
        .env("AGENTENV_TEST_MOVE_ROOT", &f.private)
        .env("AGENTENV_TEST_MOVE_LOCATION", location)
        .env("AGENTENV_TEST_MOVE_ACTION", action)
        .env("AGENTENV_USER_HOME", &f.home)
        .output()
        .unwrap()
}

fn assert_move(output: Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout.into_owned()
}

#[test]
fn moves_openspec_docs_and_ignored_content_in_both_directions() {
    let f = Fixture::new(true);
    git_fixture(&f.private, &["init", "-q"]);
    let yaml = manifest_text(&f).replace("  paths:", "  documentation:\n    arc42: {enabled: true, path: openspec/architecture}\n    adr: {enabled: true, path: docs/adr}\n  paths:");
    f.write_manifest(&format!(
        "projectLayout: dual\nspecificationLocation: config\n{yaml}"
    ));
    fs::create_dir_all(f.private.join("openspec/architecture")).unwrap();
    fs::create_dir_all(f.private.join("docs/adr")).unwrap();
    fs::create_dir_all(f.private.join("docs/project")).unwrap();
    fs::write(
        f.private.join("openspec/architecture/overview.md"),
        "architecture\n",
    )
    .unwrap();
    fs::write(f.private.join("docs/adr/001.md"), "decision\n").unwrap();
    fs::write(
        f.private.join("docs/project/context.md"),
        "project context\n",
    )
    .unwrap();
    fs::write(f.private.join("openspec/ignored.bin"), [0, 1, 255]).unwrap();
    fs::write(f.private.join(".gitignore"), "/openspec/ignored.bin\n").unwrap();
    fs::write(f.repo.join("README.md"), "code\n").unwrap();
    fs::write(f.repo.join("frontend/module"), "code\n").unwrap();
    fs::write(f.repo.join("backend/module"), "code\n").unwrap();
    commit_fixture(&f.private);
    commit_fixture(&f.repo);
    f.apply();
    let before = manifest_text(&f);
    let exclude = fs::read_to_string(f.repo.join(".git/info/exclude")).unwrap();
    fs::write(
        f.repo.join(".git/info/exclude"),
        format!("{exclude}/personal-cache\n"),
    )
    .unwrap();
    let index = fs::read(f.repo.join(".git/index")).unwrap();
    let preview = assert_move(specification_move(&f, "code", "preview"));
    assert!(preview.contains("ignored.bin"));
    assert!(preview.contains("Review the files entering the code checkout"));
    assert!(f.repo.join("openspec").is_symlink());
    assert!(f.repo.join("docs/project").is_symlink());
    assert_eq!(manifest_text(&f), before);

    assert_move(specification_move(&f, "code", "execute"));
    assert!(!f.private.join("openspec").exists());
    assert!(!f.repo.join("openspec").is_symlink());
    assert!(!f.repo.join("docs/project").is_symlink());
    assert_eq!(
        fs::read_to_string(f.repo.join("docs/project/context.md")).unwrap(),
        "project context\n"
    );
    assert!(!f.repo.join("frontend/openspec").exists());
    assert_eq!(
        fs::read(f.repo.join("openspec/ignored.bin")).unwrap(),
        [0, 1, 255]
    );
    assert_eq!(
        manifest_text(&f),
        before.replace(
            "specificationLocation: config",
            "specificationLocation: code"
        )
    );
    assert_eq!(fs::read(f.repo.join(".git/index")).unwrap(), index);
    assert!(fs::read_to_string(f.repo.join(".git/info/exclude"))
        .unwrap()
        .contains("/personal-cache"));
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    commit_fixture(&f.repo);
    commit_fixture(&f.private);

    let index = fs::read(f.repo.join(".git/index")).unwrap();
    let result = assert_move(specification_move(&f, "config", "execute"));
    assert!(result.contains("stage these code checkout deletions"));
    assert_eq!(fs::read(f.repo.join(".git/index")).unwrap(), index);
    assert!(f.repo.join("openspec").is_symlink());
    assert!(f.repo.join("frontend/openspec").is_symlink());
    assert!(f.repo.join("docs/project").is_symlink());
    assert_eq!(
        fs::read_to_string(f.private.join("docs/project/context.md")).unwrap(),
        "project context\n"
    );
    assert_eq!(
        fs::read_to_string(f.private.join("docs/adr/001.md")).unwrap(),
        "decision\n"
    );
    assert_eq!(
        fs::read(f.private.join("openspec/ignored.bin")).unwrap(),
        [0, 1, 255]
    );
    assert_eq!(manifest_text(&f), before);
    git_fixture(
        &f.repo,
        &["add", "-u", "--", "openspec", "docs/adr", "docs/project"],
    );
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
}

#[test]
fn specification_move_refuses_dirty_stale_or_ignored_destinations() {
    let f = Fixture::new(false);
    git_fixture(&f.private, &["init", "-q"]);
    f.write_manifest(&format!(
        "projectLayout: dual\nspecificationLocation: config\n{}",
        manifest_text(&f)
    ));
    let decision = f.private.join("openspec/decision.md");
    fs::write(&decision, "original\n").unwrap();
    commit_fixture(&f.private);
    commit_fixture(&f.repo);
    f.apply();
    let manifest = manifest_text(&f);
    let exclude_path = f.repo.join(".git/info/exclude");
    let exclude = fs::read_to_string(&exclude_path).unwrap();

    let dirty = f.repo.join("untracked");
    fs::write(&dirty, "unrelated\n").unwrap();
    let blocked = specification_move(&f, "code", "execute");
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("worktree must be clean"));
    fs::remove_file(dirty).unwrap();

    assert_move(specification_move(&f, "code", "stale"));
    assert_eq!(
        fs::read_to_string(&decision).unwrap(),
        "edited after preview\n"
    );
    fs::write(&decision, "original\n").unwrap();

    let ignore = format!("{exclude}/openspec/*.md\n");
    fs::write(&exclude_path, &ignore).unwrap();
    let blocked = specification_move(&f, "code", "execute");
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("Git exclusion would hide"));
    assert_eq!(fs::read_to_string(&exclude_path).unwrap(), ignore);
    fs::write(&exclude_path, &exclude).unwrap();

    let linked = f._tmp.path().join("shared-worktree");
    git_fixture(
        &f.repo,
        &["worktree", "add", "--detach", linked.to_str().unwrap()],
    );
    let blocked = specification_move(&f, "code", "preview");
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("Git exclusion would hide"));

    assert_eq!(manifest_text(&f), manifest);
    assert_eq!(fs::read_to_string(&decision).unwrap(), "original\n");
    assert!(f.repo.join("openspec").is_symlink());
}

#[test]
fn speckit_relocation_moves_both_trees_without_creating_links() {
    let f = Fixture::new(false);
    git_fixture(&f.private, &["init", "-q"]);
    let yaml = manifest_text(&f)
        .replace("path: openspec", "path: .specify")
        .replace("type: openspec", "type: speckit");
    f.write_manifest(&format!(
        "projectLayout: dual\nspecificationLocation: config\n{yaml}"
    ));
    for (path, content) in [
        (".specify/metadata", "tool data"),
        ("specs/contract.md", "specification"),
    ] {
        let source = f.private.join(path);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(source, content).unwrap();
    }
    commit_fixture(&f.private);
    commit_fixture(&f.repo);
    f.apply();
    assert_move(specification_move(&f, "code", "execute"));
    assert!(!f.private.join(".specify").exists());
    assert!(!f.private.join("specs").exists());
    assert_eq!(
        fs::read_to_string(f.repo.join(".specify/metadata")).unwrap(),
        "tool data"
    );
    assert_eq!(
        fs::read_to_string(f.repo.join("specs/contract.md")).unwrap(),
        "specification"
    );
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    #[cfg(unix)]
    {
        fs::write(
            f.bin.join("codex"),
            "#!/bin/sh\nprintf '%s' \"$SPECIFY_INIT_DIR\"\n",
        )
        .unwrap();
        let started = f.run_loaded(&f.repo, &["--quiet", "start", "codex"]);
        assert!(
            started.status.success(),
            "{}",
            String::from_utf8_lossy(&started.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&started.stdout),
            agentenv::config::canonical(&f.repo)
                .unwrap()
                .to_string_lossy()
        );
    }
}

#[cfg(unix)]
#[test]
fn specification_move_refuses_symlinks_and_an_occupied_destination() {
    let f = Fixture::new(false);
    git_fixture(&f.private, &["init", "-q"]);
    let yaml = manifest_text(&f)
        .replace("path: openspec", "path: .specify")
        .replace("type: openspec", "type: speckit");
    f.write_manifest(&format!(
        "projectLayout: dual\nspecificationLocation: config\n{yaml}"
    ));
    fs::create_dir_all(f.private.join(".specify")).unwrap();
    let link = f.private.join(".specify/unsafe");
    std::os::unix::fs::symlink(&f.repo, &link).unwrap();
    commit_fixture(&f.private);
    fs::create_dir(f.repo.join(".specify")).unwrap();
    fs::write(f.repo.join(".specify/foreign"), "keep\n").unwrap();
    commit_fixture(&f.repo);
    f.apply();
    let symlink = specification_move(&f, "code", "execute");
    assert!(!symlink.status.success());
    assert!(String::from_utf8_lossy(&symlink.stderr).contains("review symlinks"));
    fs::remove_file(&link).unwrap();
    commit_fixture(&f.private);
    let occupied = specification_move(&f, "code", "execute");
    assert!(!occupied.status.success());
    assert!(String::from_utf8_lossy(&occupied.stderr).contains("destination is occupied"));
    assert_eq!(
        fs::read_to_string(f.repo.join(".specify/foreign")).unwrap(),
        "keep\n"
    );
}

#[test]
fn command_rules_preview_apply_drift_and_cleanup() {
    let f = Fixture::new(false);
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    let with_rules = manifest.replace(
        "  paths:",
        "  commandRules:\n    - {command: 'git add *', decision: allow}\n    - {command: git push, decision: deny, justification: Review first}\n    - {command: cargo test, decision: ask}\n  paths:",
    );
    f.write_manifest(&with_rules);
    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    let changes = preview["changes"].to_string();
    assert!(
        changes.contains("Would add claude-code permissions.allow"),
        "{changes}"
    );
    assert!(changes.contains("Would add codex prefix_rule"), "{changes}");
    assert!(!f.private.join(".agents").exists());

    f.apply();
    let claude = f.repo.join(".claude");
    let codex = f.repo.join(".codex");
    let settings = claude.join("settings.json");
    let managed = codex.join("rules/agentenv-managed.rules");
    let user_rules = codex.join("rules/default.rules");
    fs::write(&user_rules, "# personal rules\n").unwrap();
    let tool = if cfg!(windows) { "PowerShell" } else { "Bash" };
    let mut native: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(
        native["permissions"]["allow"][0],
        format!("{tool}(git add *)")
    );
    assert_eq!(
        native["permissions"]["ask"][0],
        format!("{tool}(cargo test *)")
    );
    assert_eq!(
        native["permissions"]["deny"][0],
        format!("{tool}(git push *)")
    );
    native["permissions"]["allow"]
        .as_array_mut()
        .unwrap()
        .push(Value::String("Read(personal)".into()));
    fs::write(&settings, serde_json::to_vec(&native).unwrap()).unwrap();
    let rules_text = fs::read_to_string(&managed).unwrap();
    assert!(rules_text.contains(r#"decision="forbidden", justification="Review first""#));
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    native["unexpected"] = Value::Bool(true);
    fs::write(&settings, serde_json::to_vec(&native).unwrap()).unwrap();
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
    native.as_object_mut().unwrap().remove("unexpected");
    fs::write(&settings, serde_json::to_vec(&native).unwrap()).unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(fs::read_to_string(&managed).unwrap(), rules_text);

    fs::write(&managed, rules_text.replace("forbidden", "allow")).unwrap();
    native["permissions"]["deny"] = serde_json::json!([]);
    fs::write(&settings, serde_json::to_vec(&native).unwrap()).unwrap();
    let doctor = f.run(&f.repo, &["--json", "doctor"]);
    assert_eq!(doctor.status.code(), Some(17));
    let report: Value = serde_json::from_slice(&doctor.stdout).unwrap();
    for id in ["commandRules.claude", "commandRules.codex"] {
        assert!(
            report["checks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|check| check["id"] == id && check["status"] == "FAIL"),
            "{report}"
        );
    }
    f.json(&f.repo, &["--json", "apply"]);

    f.write_manifest(&manifest);
    let settings_before = fs::read(&settings).unwrap();
    let rules_before = fs::read(&managed).unwrap();
    let state_before = fs::read(claude.join(".agentenv/command-rules.json")).unwrap();
    let preview = f.json(&f.repo, &["--json", "apply", "--dry-run"]);
    let changes = preview["changes"].to_string();
    assert!(changes.contains("Would remove claude-code"), "{changes}");
    assert!(changes.contains("Would remove codex"), "{changes}");
    assert_eq!(fs::read(&settings).unwrap(), settings_before);
    assert_eq!(fs::read(&managed).unwrap(), rules_before);
    assert_eq!(
        fs::read(claude.join(".agentenv/command-rules.json")).unwrap(),
        state_before
    );
    f.json(&f.repo, &["--json", "apply"]);
    let native: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(
        native["permissions"]["allow"],
        serde_json::json!(["Read(personal)"])
    );
    assert!(native["permissions"].get("deny").is_none());
    assert_eq!(
        fs::read_to_string(&managed).unwrap(),
        "# Generated by AgentEnv. Do not edit.\n"
    );
    assert_eq!(
        fs::read_to_string(&user_rules).unwrap(),
        "# personal rules\n"
    );
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
}

#[test]
fn profile_command_rules_promote_selected_path_rules_and_require_saved_choices() {
    let f = Fixture::new(true);
    let market = f.private.join("market/.agentenv");
    fs::create_dir_all(&market).unwrap();
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: market\nprofiles: [forced, optional, scoped]\n",
    )
    .unwrap();
    for (id, body) in [
        ("forced", "activation: forced\ncommandRules:\n  - {command: git push, decision: deny}\n"),
        ("optional", "activation: optional\ncommandRules:\n  - {command: git commit, decision: allow, agents: [claude-code]}\n  - {command: git merge, decision: ask}\n"),
        ("scoped", "activation: optional\ncommandRules:\n  - {command: npm publish, decision: deny}\n"),
    ] {
        let dir = market.join(format!("profiles/{id}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("profile.yaml"), format!("apiVersion: uae@v2\nid: {id}\nname: {id}\n{body}")).unwrap();
    }
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap()
        .replace("marketplaces: []", "marketplaces:\n  - {type: local, source: market, agentenv: true, plugins: false}")
        .replace("  paths:", "  profiles:\n    - id: optional@market\n  commandRules:\n    - {command: git push, decision: allow}\n  paths:")
        .replace("    - path: frontend\n", "    - path: frontend\n      profiles:\n        - id: scoped@market\n");
    f.write_manifest(&manifest);
    f.trust_and_select_forced_profiles();
    let selection = f.private.join(".agentenv/selections.yaml");
    fs::write(&selection, "apiVersion: uae@v2\nselections:\n  - {marketplace: market, profile: forced, scope: ., commandRules: [{command: git push, decision: deny}]}\n  - {marketplace: market, profile: optional, scope: ., commandRules: [{command: git merge, decision: ask}]}\n  - {marketplace: market, profile: scoped, scope: frontend, commandRules: [{command: npm publish, decision: deny}]}\n").unwrap();
    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    let changes = preview["changes"].to_string();
    assert!(changes.contains("Unselected or changed"), "{changes}");
    assert!(changes.contains("activated at project root"), "{changes}");
    f.apply();
    let settings = f.repo.join(".claude/settings.json");
    let native: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert!(!native.to_string().contains("git commit"));
    assert!(native.to_string().contains("git merge"));
    assert!(native.to_string().contains("git push"));
    assert!(native.to_string().contains("npm publish"));
    fs::write(&selection, "apiVersion: uae@v2\nselections:\n  - {marketplace: market, profile: forced, scope: ., commandRules: [{command: git push, decision: deny}]}\n  - marketplace: market\n    profile: optional\n    scope: .\n    commandRules:\n      - {command: git commit, decision: allow, agents: [claude-code]}\n      - {command: git merge, decision: ask}\n  - {marketplace: market, profile: scoped, scope: frontend, commandRules: [{command: npm publish, decision: deny}]}\n").unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    let native: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert!(native.to_string().contains("git commit"));
    let previous = fs::read(&settings).unwrap();
    let updated = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&updated.replace("agents: [codex, claude-code]", "agents: [codex]"));
    f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(fs::read(&settings).unwrap(), previous);
}

#[test]
fn unsupported_codex_rule_is_reported_in_preview_without_writes() {
    let f = Fixture::new(false);
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&manifest.replace(
        "  paths:",
        "  commandRules:\n    - {command: git push, decision: deny, agents: [codex], justification: ' '}\n  paths:",
    ));
    let preview = f.run(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert!(!preview.status.success());
    let response: Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert!(
        response
            .to_string()
            .contains("justification must not be blank"),
        "{response}"
    );
    assert!(!f.private.join(".agents").exists());
}

#[test]
fn profile_agent_files_are_scoped_and_legacy_files_report_migration() {
    let f = Fixture::new(true);
    let market = f.private.join("market/.agentenv");
    fs::create_dir_all(&market).unwrap();
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: market\nprofiles: [forced, root, scoped]\n",
    )
    .unwrap();
    for (id, activation) in [
        ("forced", "forced"),
        ("root", "optional"),
        ("scoped", "optional"),
    ] {
        let dir = market.join("profiles").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("profile.yaml"),
            format!("apiVersion: uae@v2\nid: {id}\nname: {id}\nactivation: {activation}\n"),
        )
        .unwrap();
        fs::write(
            dir.join("instructions.md"),
            format!("{id} shared instructions\n"),
        )
        .unwrap();
    }
    let manifest = manifest_text(&f)
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - {type: local, source: market, agentenv: true, plugins: false}",
        )
        .replace("  paths:", "  profiles:\n    - id: root@market\n  paths:")
        .replace(
            "    - path: frontend\n",
            "    - path: frontend\n      profiles:\n        - id: scoped@market\n",
        );
    f.write_manifest(&manifest);
    f.trust_and_select_forced_profiles();
    f.apply();
    let root = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    let scoped = fs::read_to_string(f.repo.join("frontend/AGENTS.md")).unwrap();
    assert!(root.contains("forced shared instructions"));
    assert!(root.contains("root shared instructions"));
    assert!(scoped.contains("scoped shared instructions"));
    assert!(!f.repo.join("CLAUDE.md").exists());
    assert!(!f.repo.join("frontend/CLAUDE.md").exists());
    let legacy = market.join("profiles/forced/AGENTS.md");
    fs::write(&legacy, "legacy").unwrap();
    let config = agentenv::config::load(&f.private).unwrap();
    assert!(agentenv::profiles::catalog(&config)
        .unwrap_err()
        .message
        .contains("Move legacy"));
    fs::remove_file(legacy).unwrap();
    fs::create_dir_all(market.join("agents/codex")).unwrap();
    fs::write(market.join("agents/codex/config.toml"), "model = 'legacy'").unwrap();
    assert!(agentenv::profiles::catalog(&config)
        .unwrap_err()
        .message
        .contains("Legacy Marketplace"));
}

#[test]
fn native_profile_settings_follow_catalog_order_and_skip_path_only() {
    let f = Fixture::new(true);
    let market = f.private.join("market/.agentenv");
    fs::create_dir_all(&market).unwrap();
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: market\nprofiles: [second, first, path]\n",
    )
    .unwrap();
    for (id, activation) in [
        ("first", "forced"),
        ("second", "optional"),
        ("path", "optional"),
    ] {
        let dir = market.join("profiles").join(id);
        fs::create_dir_all(dir.join("agents/codex")).unwrap();
        fs::create_dir_all(dir.join("agents/claude-code")).unwrap();
        fs::write(
            dir.join("profile.yaml"),
            format!("apiVersion: uae@v2\nid: {id}\nname: {id}\nactivation: {activation}\n"),
        )
        .unwrap();
        fs::write(
            dir.join("agents/codex/config.toml"),
            format!("model = '{id}'\n[features]\n{id} = true\n"),
        )
        .unwrap();
        fs::write(
            dir.join("agents/claude-code/settings.json"),
            format!(r#"{{"model":"{id}","futureSetting":true,"env":{{"PROFILE_{id}":"true"}}}}"#),
        )
        .unwrap();
    }
    let manifest = manifest_text(&f)
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - {type: local, source: market, agentenv: true, plugins: false}",
        )
        .replace("  paths:", "  profiles:\n    - id: second@market\n  paths:")
        .replace(
            "    - path: frontend\n",
            "    - path: frontend\n      profiles:\n        - id: path@market\n        - id: second@market\n",
        );
    f.write_manifest(&manifest);
    let project = f.private.join(".agentenv/agents/codex/config.toml");
    fs::write(project, "model = 'project'\n").unwrap();
    f.trust_and_select_forced_profiles();
    let result = f.apply();
    let changes = result["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        changes.contains("Skipped codex settings from profile path"),
        "{changes}"
    );
    assert!(
        !changes.contains("Skipped codex settings from profile second"),
        "{changes}"
    );
    let toml: toml_edit::DocumentMut = fs::read_to_string(f.repo.join(".codex/config.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(toml["model"].as_str(), Some("project"));
    assert!(toml["features"].get("first").is_some());
    assert!(toml["features"].get("second").is_some());
    assert!(toml["features"].get("path").is_none());
    let json: Value =
        serde_json::from_slice(&fs::read(f.repo.join(".claude/settings.json")).unwrap()).unwrap();
    assert_eq!(json["model"], "first");
    assert_eq!(json["futureSetting"], true);
    assert_eq!(json["env"]["PROFILE_first"], "true");
    assert!(json["env"].get("PROFILE_path").is_none());
    f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
}

#[test]
fn marketplace_config_arguments_are_validated_without_project_initialization() {
    let f = Fixture::new(false);
    let absent = f.private.join("missing");
    let file = f.private.join("file");
    fs::write(&file, "file").unwrap();
    for (args, expected) in [
        (vec!["config", "--marketplace"], "needs a path"),
        (vec!["config", "--marketplace", "--target"], "needs a path"),
        (
            vec!["config", "--marketplace", absent.to_str().unwrap()],
            "not a directory",
        ),
        (
            vec!["config", "--marketplace", file.to_str().unwrap()],
            "not a directory",
        ),
        (
            vec![
                "config",
                "--marketplace",
                f.private.to_str().unwrap(),
                "--target",
                ".",
            ],
            "cannot be combined",
        ),
        (
            vec!["config", ".", "--marketplace", f.private.to_str().unwrap()],
            "cannot be combined",
        ),
        (
            vec![
                "--json",
                "config",
                "--marketplace",
                f.private.to_str().unwrap(),
            ],
            "interactive terminal",
        ),
        (
            vec!["--json", "config", "new-project"],
            "interactive terminal",
        ),
    ] {
        let output = f.run(&f.private, &args);
        let message = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.code(), Some(2), "{args:?}: {message}");
        assert!(message.contains(expected), "{args:?}: {message}");
    }
    assert!(!absent.exists());
    assert!(!f.private.join("new-project").exists());
    let help = f.run(&f.private, &["--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("config --marketplace DIR"));
}

#[cfg(unix)]
fn hook_parity_fixture() -> Fixture {
    let f = profile_fixture();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replacen("agents: [codex]", "agents: [codex, claude-code]", 1)
        .replace("    agents: [codex]", "    agents: []\n    plugins: false");
    f.write_manifest(&manifest);
    let market = f.private.join("market/.agentenv");
    let catalog = market.join("marketplace.yaml");
    fs::write(
        &catalog,
        format!(
            "{}  - id: scoped\n    path: profiles/scoped/profile.yaml\n",
            fs::read_to_string(&catalog).unwrap()
        ),
    )
    .unwrap();
    let forced = market.join("profiles/java/profile.yaml");
    let contents = fs::read_to_string(&forced).unwrap().replace(
        "gitHooks:",
        r#"  - id: common
    event: PreToolUse
    matcher: Bash
    command: 'echo common'
    commandWindows: 'echo windows-common'
  - id: claude-only
    event: PostToolUse
    agents: [claude-code]
    command: 'echo claude'
  - id: codex-only
    event: Stop
    agents: [codex]
    command: 'echo codex'
gitHooks:"#,
    );
    fs::write(forced, contents).unwrap();
    fs::create_dir_all(market.join("profiles/scoped")).unwrap();
    fs::write(
        market.join("profiles/scoped/profile.yaml"),
        r#"apiVersion: uae@v2
id: scoped
name: Scoped
activation: optional
aiHooks:
  - id: scoped
    event: PreToolUse
    matcher: Edit
    command: 'echo scoped'
    commandWindows: 'echo windows-scoped'
  - id: not-selected
    event: PostToolUse
    command: 'echo not-selected'
"#,
    )
    .unwrap();
    fs::write(f.private.join(".agentenv/selections.yaml"),
        "apiVersion: uae@v2\nselections:\n  - {marketplace: market, profile: scoped, scope: frontend, hooks: [ai:scoped]}\n").unwrap();
    f.select_profile("scoped@market", "frontend");
    f.trust_and_select_forced_profiles();
    f
}

#[cfg(unix)]
fn read_json_file(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[cfg(unix)]
fn decode_hook_command(group: &Value) -> Value {
    let command = group["hooks"][0]["command"].as_str().unwrap();
    let encoded = command.split_whitespace().last().unwrap();
    let bytes = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
        .collect::<Vec<_>>();
    serde_json::from_slice(&bytes).unwrap()
}

#[cfg(unix)]
#[test]
fn hook_selections_reach_both_native_targets_and_managed_starts() {
    use std::os::unix::fs::PermissionsExt;
    let f = hook_parity_fixture();
    let codex = f.repo.join(".codex/config.toml");
    let claude = f.repo.join(".claude/settings.json");
    fs::create_dir_all(codex.parent().unwrap()).unwrap();
    fs::create_dir_all(claude.parent().unwrap()).unwrap();
    fs::write(&codex, "model = \"personal-model\"\n[hooks.state.\"personal\"]\nenabled = false\ntrusted_hash = \"personal-hash\"\n").unwrap();
    let personal = serde_json::json!({"theme":"dark","permissions":{"allow":["Read(personal)"]},
        "hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo personal"}]}]}});
    fs::write(&claude, serde_json::to_vec(&personal).unwrap()).unwrap();
    assert!(Command::new("git")
        .arg("-C")
        .arg(&f.repo)
        .args(["add", ".codex/config.toml", ".claude/settings.json"])
        .status()
        .unwrap()
        .success());
    let home = claude.parent().unwrap();

    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--target",
            f.repo.to_str().unwrap(),
            "--dry-run",
        ],
    );
    assert!(preview["changes"]
        .to_string()
        .contains("native hook settings"));
    assert_eq!(read_json_file(&claude), personal);
    assert!(!f.repo.join(".codex/hooks.json").exists());
    assert_eq!(f.apply()["exitCode"], 0);

    let codex_hooks = read_json_file(&f.repo.join(".codex/hooks.json"));
    let project = read_json_file(&claude);
    let managed = read_json_file(&home.join("settings.json"));
    for native in [&project, &managed] {
        assert_eq!(native["theme"], "dark");
        assert_eq!(native["permissions"], personal["permissions"]);
        assert_eq!(
            native["hooks"]["SessionStart"][0],
            personal["hooks"]["SessionStart"][0]
        );
        assert_eq!(
            native["hooks"]["SessionStart"][1],
            codex_hooks["hooks"]["SessionStart"][0]
        );
        assert_eq!(
            native["hooks"]["PreToolUse"],
            codex_hooks["hooks"]["PreToolUse"]
        );
        assert!(native["hooks"]["PostToolUse"].is_array());
        assert!(native["hooks"].get("Stop").is_none());
    }
    assert!(codex_hooks["hooks"].get("PostToolUse").is_none());
    assert!(codex_hooks["hooks"]["Stop"].is_array());
    assert_eq!(codex_hooks["hooks"]["PreToolUse"][0]["matcher"], "Bash");
    assert_eq!(codex_hooks["hooks"]["PreToolUse"][1]["matcher"], "Edit");
    let scoped = decode_hook_command(&codex_hooks["hooks"]["PreToolUse"][1]);
    assert_eq!(
        scoped["scope"],
        agentenv::config::canonical(&f.repo.join("frontend"))
            .unwrap()
            .to_string_lossy()
            .as_ref()
    );
    assert_eq!(scoped["commandWindows"], "echo windows-scoped");
    let common = decode_hook_command(&codex_hooks["hooks"]["PreToolUse"][0]);
    assert_eq!(common["command"], "echo common");
    assert_eq!(common["commandWindows"], "echo windows-common");

    let doc = fs::read_to_string(&codex)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    assert_eq!(doc["model"].as_str(), Some("personal-model"));
    assert_eq!(
        doc["hooks"]["state"]["personal"]["enabled"].as_bool(),
        Some(false)
    );
    let source = agentenv::config::canonical(&f.repo)
        .unwrap()
        .join(".codex/hooks.json");
    let state = doc["hooks"]["state"].as_table_like().unwrap();
    assert_eq!(state.len(), 5);
    for key in [
        "session_start:0:0",
        "pre_tool_use:0:0",
        "pre_tool_use:1:0",
        "stop:0:0",
    ] {
        let entry = state.get(&format!("{}:{key}", source.display())).unwrap();
        assert_eq!(entry["enabled"].as_bool(), Some(true));
        assert!(entry["trusted_hash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:"));
    }
    let before = [
        fs::read(&codex).unwrap(),
        fs::read(&claude).unwrap(),
        fs::read(home.join("settings.json")).unwrap(),
    ];
    f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(
        before,
        [
            fs::read(&codex).unwrap(),
            fs::read(&claude).unwrap(),
            fs::read(home.join("settings.json")).unwrap()
        ]
    );

    for name in ["codex", "claude"] {
        let capture = f.home.join(format!("{name}-args"));
        let executable = f.bin.join(name);
        fs::write(
            &executable,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n",
                capture.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let start = f.run_loaded(&f.repo, &["start", name, "resume", "--last"]);
        assert!(
            start.status.success(),
            "{}",
            String::from_utf8_lossy(&start.stderr)
        );
        let args = fs::read_to_string(capture).unwrap();
        let lines = args.lines().collect::<Vec<_>>();
        assert_eq!(&lines[lines.len() - 2..], ["resume", "--last"]);
        if name == "codex" {
            let index = lines.iter().position(|v| *v == "-c").unwrap();
            let override_doc = lines[index + 1].parse::<toml_edit::DocumentMut>().unwrap();
            let overridden = override_doc["hooks"]["state"].as_table_like().unwrap();
            assert!(overridden.get("personal-home").is_none());
            assert!(overridden.get("personal").is_none());
            assert_eq!(overridden.len(), 4);
            for (key, value) in state.iter().filter(|(key, _)| *key != "personal") {
                assert_eq!(
                    overridden.get(key).unwrap()["trusted_hash"].as_str(),
                    value["trusted_hash"].as_str()
                );
            }
        } else {
            assert!(lines
                .windows(2)
                .any(|w| w == ["--setting-sources", "project"]));
        }
    }

    let hooks_path = f.repo.join(".codex/hooks.json");
    let mut forged = codex_hooks.clone();
    forged["hooks"]["Stop"][0]["hooks"][0]["command"] = serde_json::json!("echo forged");
    fs::write(&hooks_path, serde_json::to_vec(&forged).unwrap()).unwrap();
    let start = f.run_loaded(&f.repo, &["start", "codex"]);
    assert!(!start.status.success());
    assert!(String::from_utf8_lossy(&start.stderr).contains("drift"));
}

#[cfg(unix)]
#[test]
fn hook_changes_remove_only_owned_entries_and_reject_external_edits() {
    let f = hook_parity_fixture();
    f.apply();
    let claude = f.repo.join(".claude/settings.json");
    let codex = f.repo.join(".codex/config.toml");
    let home = f.repo.join(".claude/settings.json");
    let original_project = read_json_file(&claude);
    let original_home = read_json_file(&home);
    let original_codex = fs::read_to_string(&codex).unwrap();
    let mut edited = original_project.clone();
    edited["hooks"]["SessionStart"][0]["hooks"][0]["command"] = serde_json::json!("edited");
    fs::write(&claude, serde_json::to_vec(&edited).unwrap()).unwrap();
    let failed = f.run(&f.repo, &["--json", "apply", "--dry-run"]);
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stdout).contains("removed or edited")
            || String::from_utf8_lossy(&failed.stderr).contains("removed or edited")
    );
    assert_eq!(read_json_file(&claude), edited);
    fs::write(&claude, serde_json::to_vec(&original_project).unwrap()).unwrap();
    let modified = original_codex.replace("sha256:", "modified:");
    fs::write(&codex, &modified).unwrap();
    assert!(!f.run(&f.repo, &["--json", "apply"]).status.success());
    assert_eq!(fs::read_to_string(&codex).unwrap(), modified);
    fs::write(&codex, original_codex).unwrap();

    let forced = f
        .private
        .join("market/.agentenv/profiles/java/profile.yaml");
    let contents = fs::read_to_string(&forced)
        .unwrap()
        .replace("command: 'echo common'", "command: 'echo changed'");
    fs::write(&forced, contents).unwrap();
    let selection = f.private.join(".agentenv/selections.yaml");
    fs::write(&selection, "apiVersion: uae@v2\nselections:\n  - {marketplace: market, profile: java, scope: ., hooks: [ai:common]}\n").unwrap();
    f.json(&f.repo, &["--json", "apply"]);
    let next = read_json_file(&claude);
    assert_eq!(next["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
    assert_ne!(
        next["hooks"]["PreToolUse"][0],
        original_project["hooks"]["PreToolUse"][0]
    );
    assert_eq!(
        read_json_file(&home)["hooks"]["PreToolUse"],
        next["hooks"]["PreToolUse"]
    );
    assert_ne!(original_home, read_json_file(&home));
    let next_codex = fs::read_to_string(&codex).unwrap();
    let old_doc = fs::read_to_string(f.repo.join(".codex/hooks.json")).unwrap();
    assert!(!old_doc.contains("echo scoped"));
    assert!(next_codex.contains("trusted_hash"));

    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("agents: [codex, claude-code]", "agents: [codex]");
    f.write_manifest(&manifest);
    f.json(&f.repo, &["--json", "apply"]);
    assert!(!claude.exists());
    assert!(!home.exists() || read_json_file(&home)["hooks"].is_null());
    assert!(f.repo.join(".codex/hooks.json").exists());
}

#[cfg(unix)]
#[test]
fn hook_blockers_are_reported_before_writes_and_at_start() {
    let f = hook_parity_fixture();
    let settings = f.private.join(".agentenv/agents/claude-code/settings.json");
    fs::write(&settings, r#"{"disableAllHooks":true}"#).unwrap();
    let failed = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stdout).contains("disableAllHooks")
            || String::from_utf8_lossy(&failed.stderr).contains("disableAllHooks")
    );
    assert!(!f.repo.join(".codex/hooks.json").exists());
    assert!(!f.repo.join(".claude/settings.json").exists());
    fs::write(&settings, r#"{"theme":"dark"}"#).unwrap();
    f.apply();
    for args in [
        vec!["start", "claude", "--bare"],
        vec!["start", "claude", "--safe-mode"],
        vec![
            "start",
            "claude",
            "--settings",
            r#"{"disableAllHooks":true}"#,
        ],
        vec!["start", "claude", "--setting-sources", "user"],
        vec!["start", "codex", "--disable", "hooks"],
        vec!["start", "codex", "-c", "features.hooks=false"],
    ] {
        let start = f.run_loaded(&f.repo, &args);
        assert!(!start.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&start.stderr).contains("prevents configured"),
            "{args:?}"
        );
    }
    let codex = f.repo.join(".codex/config.toml");
    let original = fs::read_to_string(&codex).unwrap();
    fs::write(&codex, format!("[features]\nhooks = false\n{original}")).unwrap();
    let failed = f.run(&f.repo, &["--json", "apply", "--dry-run"]);
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stdout).contains("features.hooks=false")
            || String::from_utf8_lossy(&failed.stderr).contains("features.hooks=false")
    );
    fs::write(&codex, "invalid = [").unwrap();
    assert!(!f
        .run(&f.repo, &["--json", "apply", "--dry-run"])
        .status
        .success());
}

#[cfg(unix)]
#[test]
#[ignore = "requires native Claude Code on PATH"]
fn native_claude_runs_managed_session_start_hook() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let native = agentenv::find_executable("claude").expect("native Claude Code");
    let f = hook_parity_fixture();
    let profile = f
        .private
        .join("market/.agentenv/profiles/java/profile.yaml");
    let mut definition = fs::read_to_string(&profile).unwrap();
    let mut extra = String::new();
    for event in [
        "SessionEnd",
        "UserPromptSubmit",
        "PermissionRequest",
        "PreCompact",
        "PostCompact",
        "SubagentStart",
        "SubagentStop",
        "Stop",
        "Interrupt",
    ] {
        extra.push_str(&format!(
            "  - id: event-{event}\n    event: {event}\n    command: 'true'\n"
        ));
    }
    definition = definition.replace("gitHooks:", &format!("{extra}gitHooks:"));
    fs::write(&profile, definition).unwrap();
    let marker = f.home.join("hook-executed");
    fs::write(
        f.private
            .join("market/.agentenv/profiles/java/scripts/context.sh"),
        format!("#!/bin/sh\nprintf success > '{}'\n", marker.display()),
    )
    .unwrap();
    f.apply();
    let paths = std::env::join_paths(std::iter::once(f.bin.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let mut child = Command::new(native)
        .args([
            "--strict-mcp-config",
            "--setting-sources",
            "project",
            "--print",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-hook-events",
            "--max-turns",
            "1",
            "hello",
        ])
        .current_dir(&f.repo)
        .env("HOME", &f.home)
        .env("AGENTENV_USER_HOME", &f.home)
        .env("PATH", paths)
        .env(
            "CLAUDE_CONFIG_DIR",
            f.private.join(".agentenv/.homedirs/claude"),
        )
        .env("ANTHROPIC_API_KEY", "isolated-test-key")
        .env("ANTHROPIC_BASE_URL", "http://127.0.0.1:9")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("DISABLE_TELEMETRY", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !marker.exists() && Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        marker.exists(),
        "Claude did not execute the configured SessionStart hook"
    );
}

#[cfg(unix)]
#[test]
fn managed_start_runs_scoped_hooks_in_the_selected_directory() {
    use std::os::unix::fs::PermissionsExt;
    let f = hook_parity_fixture();
    let profile = f
        .private
        .join("market/.agentenv/profiles/scoped/profile.yaml");
    fs::write(
        &profile,
        fs::read_to_string(&profile)
            .unwrap()
            .replace("event: PreToolUse", "event: SessionStart")
            .replace("    matcher: Edit\n", "")
            .replace("command: 'echo scoped'", "command: 'pwd'"),
    )
    .unwrap();
    f.apply();
    let hooks = read_json_file(&f.repo.join(".claude/settings.json"));
    let command = hooks["hooks"]["SessionStart"][1]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    let script = f.bin.join("claude");
    fs::write(&script, format!("#!/bin/sh\n{command}\n")).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let root = f.run_loaded(&f.repo, &["start", "claude"]);
    assert!(root.status.success());
    assert!(root.stdout.is_empty());
    let selected = f.run_loaded(&f.repo.join("frontend"), &["start", "claude"]);
    assert!(
        selected.status.success(),
        "{}",
        String::from_utf8_lossy(&selected.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&selected.stdout).trim(),
        agentenv::config::canonical(&f.repo.join("frontend"))
            .unwrap()
            .to_string_lossy()
    );
    let other = f.run_loaded(&f.repo.join("backend"), &["start", "claude"]);
    assert!(other.status.success());
    assert!(other.stdout.is_empty());
}

#[cfg(unix)]
#[test]
fn unsupported_hook_matcher_is_reported_for_the_affected_agent() {
    let f = hook_parity_fixture();
    let profile = f
        .private
        .join("market/.agentenv/profiles/java/profile.yaml");
    let text = fs::read_to_string(&profile).unwrap().replace(
        "event: Stop\n    agents: [codex]",
        "event: Stop\n    matcher: Bash\n    agents: [codex]",
    );
    fs::write(&profile, text).unwrap();
    let failed = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!failed.status.success());
    let message = format!(
        "{}{}",
        String::from_utf8_lossy(&failed.stdout),
        String::from_utf8_lossy(&failed.stderr)
    );
    assert!(
        message.contains("codex hook codex-only") && message.contains("does not support a matcher"),
        "{message}"
    );
    assert!(!f.repo.join(".codex/hooks.json").exists());
}

#[cfg(unix)]
#[test]
#[ignore = "requires native Codex with hooks/list support"]
fn native_codex_trusts_only_managed_generated_hooks() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::process::Stdio;
    let native = agentenv::find_executable("codex").expect("native Codex");
    let f = hook_parity_fixture();
    let repo = agentenv::config::canonical(&f.repo).unwrap();
    fs::write(
        f.private.join(".agentenv/agents/codex/config.toml"),
        format!(
            "[projects.{}]\ntrust_level = \"trusted\"\n",
            serde_json::to_string(repo.to_str().unwrap()).unwrap()
        ),
    )
    .unwrap();
    f.apply();
    let home = f.private.join(".agentenv/.homedirs/codex");
    let user_hooks = agentenv::config::canonical(&home)
        .unwrap()
        .join("hooks.json");
    fs::write(
        &user_hooks,
        serde_json::to_vec(&serde_json::json!({
            "hooks":{"SessionStart":[
                {"hooks":[{"type":"command","command":"echo unrelated"}]},
                {"hooks":[{"type":"command","command":"echo hi"}]}
            ]}
        }))
        .unwrap(),
    )
    .unwrap();
    let capture = f.home.join("override");
    let fake = f.bin.join("codex");
    fs::write(&fake, format!("#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do\n if [ \"$1\" = '-c' ]; then printf '%s\\n' \"$2\" >> '{}'; shift 2; else shift; fi\ndone\n", capture.display())).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(f.run_loaded(&f.repo, &["start", "codex"]).status.success());
    let overrides = fs::read_to_string(capture).unwrap();
    let mut command = Command::new(native);
    for value in overrides.lines() {
        command.args(["-c", value]);
    }
    let mut child = command
        .arg("app-server")
        .current_dir(&repo)
        .env("CODEX_HOME", &home)
        .env("HOME", &f.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    for message in [
        serde_json::json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"agentenv-test","version":"1"},"capabilities":{}}}),
        serde_json::json!({"method":"initialized","params":{}}),
        serde_json::json!({"id":2,"method":"hooks/list","params":{"cwds":[repo]}}),
    ] {
        writeln!(input, "{message}").unwrap();
        input.flush().unwrap();
        if let Some(id) = message["id"].as_i64() {
            let response = loop {
                let mut line = String::new();
                assert_ne!(output.read_line(&mut line).unwrap(), 0);
                let response: Value = serde_json::from_str(&line).unwrap();
                if response["id"].as_i64() == Some(id) {
                    break response;
                }
            };
            if id == 2 {
                let hooks = response["result"]["data"][0]["hooks"].as_array().unwrap();
                let mut managed = 0;
                let mut unrelated = 0;
                for hook in hooks {
                    if hook["sourcePath"].as_str()
                        == Some(repo.join(".codex/hooks.json").to_str().unwrap())
                    {
                        assert_eq!(hook["trustStatus"], "trusted");
                        managed += 1;
                    } else if hook["command"] == "echo unrelated" {
                        assert_eq!(hook["trustStatus"], "untrusted");
                        unrelated += 1;
                    } else if hook["command"] == "echo hi" {
                        assert_ne!(hook["trustStatus"], "trusted");
                    }
                }
                assert_eq!(managed, 4);
                assert_eq!(unrelated, 1);
            }
        }
    }
    child.kill().unwrap();
    child.wait().unwrap();
}

#[cfg(unix)]
#[test]
fn managed_claude_rejects_unreviewed_hook_drift_until_apply() {
    let f = hook_parity_fixture();
    f.apply();
    let path = f.repo.join(".claude/settings.json");
    let mut settings = read_json_file(&path);
    settings["hooks"]["SessionStart"]
        .as_array_mut()
        .unwrap()
        .insert(
            0,
            serde_json::json!({"hooks":[{"type":"command","command":"echo external"}]}),
        );
    fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
    let doctor = f.run(&f.repo, &["--json", "doctor"]);
    assert!(!doctor.status.success());
    let report: Value = serde_json::from_slice(&doctor.stdout).unwrap();
    assert!(report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == "hooks.claude" && c["status"] == "FAIL"));
    assert!(!f.run_loaded(&f.repo, &["start", "claude"]).status.success());
    f.json(&f.repo, &["--json", "apply"]);
    assert_eq!(
        read_json_file(&path)["hooks"]["SessionStart"][0],
        settings["hooks"]["SessionStart"][0]
    );
    assert!(f.run_loaded(&f.repo, &["start", "claude"]).status.success());
}

#[test]
fn project_documentation_defaults_and_explicit_choices_are_applied() {
    let default = Fixture::new(false);
    default.apply();
    assert!(default.private.join("docs/project").is_dir());
    assert!(fs::symlink_metadata(default.repo.join("docs/project"))
        .unwrap()
        .is_symlink());
    assert!(fs::read_to_string(default.repo.join("AGENTS.md"))
        .unwrap()
        .contains("docs/project"));

    let custom = Fixture::new(false);
    let manifest = fs::read_to_string(custom.private.join(".agentenv/project.yaml")).unwrap()
        .replace("  paths:", "  documentation:\n    arc42: {enabled: false, path: docs/arc42}\n    adr: {enabled: false, path: docs/adr}\n    project: {enabled: true, path: handbook/project}\n  paths:");
    custom.write_manifest(&manifest);
    custom.apply();
    assert!(custom.private.join("handbook/project").is_dir());
    let instructions = fs::read_to_string(custom.repo.join("AGENTS.md")).unwrap();
    assert!(instructions.contains("handbook/project"));
    assert!(!instructions.contains("docs/arc42"));

    let disabled = Fixture::new(false);
    let manifest = fs::read_to_string(disabled.private.join(".agentenv/project.yaml")).unwrap()
        .replace("  paths:", "  documentation:\n    arc42: {enabled: false, path: docs/arc42}\n    adr: {enabled: false, path: docs/adr}\n    project: {enabled: false, path: docs/project}\n  paths:");
    disabled.write_manifest(&manifest);
    disabled.apply();
    assert!(!disabled.private.join("docs/project").exists());
    assert!(!fs::read_to_string(disabled.repo.join("AGENTS.md"))
        .unwrap()
        .contains("docs/project"));
}

#[test]
fn project_documentation_validates_paths_and_shares_parent_projections() {
    let f = Fixture::new(false);
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("  paths:", "  documentation:\n    arc42: {enabled: true, path: docs/arc42}\n    adr: {enabled: true, path: docs/adr}\n    project: {enabled: true, path: docs}\n  paths:");
    let invalid = manifest.replace("path: docs}", "path: ../outside}");
    let error = agentenv::config::validate_text(&f.private, &invalid).unwrap_err();
    assert_eq!(
        error.context.unwrap().field.as_deref(),
        Some("project.documentation.project.path")
    );
    f.write_manifest(&manifest);
    f.apply();
    assert!(f.repo.join("docs").is_symlink());
    assert!(f.repo.join("docs/arc42").is_dir());
    assert!(f.repo.join("docs/adr").is_dir());
    assert_eq!(f.json(&f.repo, &["--json", "doctor"])["status"], "valid");
}

#[test]
fn legacy_project_instructions_require_migration() {
    let f = Fixture::new(false);
    fs::write(
        f.private.join(".agentenv/agents/codex/AGENTS.md"),
        "Unmigrated rules\n",
    )
    .unwrap();
    let result = f.run(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("Move legacy codex instructions"));
    assert!(!f.repo.join("AGENTS.md").exists());
}

#[test]
fn legacy_claude_outputs_are_retired_only_when_owned_and_unchanged() {
    use sha2::{Digest, Sha256};

    for case in ["unchanged", "modified", "tracked", "unowned"] {
        let f = Fixture::new(false);
        f.apply();
        let legacy = agentenv::config::canonical(&f.repo)
            .unwrap()
            .join("CLAUDE.md");
        let original = b"@AGENTS.md\n";
        fs::write(&legacy, original).unwrap();
        if case != "unowned" {
            let id =
                agentenv::workspace::id(&agentenv::config::canonical(&f.private).unwrap()).unwrap();
            let state_path = f
                .home
                .join(".agentenv/workspaces")
                .join(id)
                .join("workspace.json");
            let mut state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
            state["copies"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "path": legacy,
                    "digest": format!("{:x}", Sha256::digest(original)),
                }));
            fs::write(state_path, serde_json::to_vec(&state).unwrap()).unwrap();
        }
        if case == "modified" {
            fs::write(&legacy, "Local changes\n").unwrap();
        }
        if case == "tracked" {
            git_fixture(&f.repo, &["add", "--", "CLAUDE.md"]);
        }
        let result = f.run(&f.private, &["--json", "apply"]);
        match case {
            "unchanged" => {
                assert!(result.status.success());
                assert!(!legacy.exists());
            }
            "modified" | "tracked" => {
                assert!(!result.status.success());
                assert!(legacy.exists());
            }
            "unowned" => {
                assert!(result.status.success());
                assert_eq!(fs::read(&legacy).unwrap(), original);
            }
            _ => unreachable!(),
        }
    }
}

#[cfg(unix)]
fn plugin_fixture() -> (Fixture, String) {
    let f = Fixture::new(true);
    for agent in ["codex", "claude"] {
        install_stateful_plugin_cli(&f.bin.join(agent));
    }
    fs::create_dir(f.private.join("market")).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace("marketplaces: []", "marketplaces:\n  - type: local\n    source: market")
        .replace("  paths:", "  plugins:\n    - {id: first@native-market, version: ^1.4.0}\n    - {id: second@native-market}\n  paths:");
    f.write_manifest(&manifest);
    (f, manifest)
}

#[cfg(unix)]
#[test]
#[ignore = "requires native Codex and Claude CLIs on PATH"]
fn native_plugins_are_configured_in_the_project_without_home_settings() {
    let codex = agentenv::find_executable("codex").expect("native Codex");
    let claude = agentenv::find_executable("claude").expect("native Claude");
    let f = Fixture::new(false);
    for (name, executable) in [("codex", codex), ("claude", claude)] {
        fs::remove_file(f.bin.join(name)).unwrap();
        std::os::unix::fs::symlink(executable, f.bin.join(name)).unwrap();
    }
    let market = f.private.join("market");
    for directory in [
        ".agents/plugins",
        ".claude-plugin",
        "plugins/tool/.claude-plugin",
    ] {
        fs::create_dir_all(market.join(directory)).unwrap();
    }
    fs::write(
        market.join(".agents/plugins/marketplace.json"),
        r#"{"name":"test-market","plugins":[{"name":"tool","source":{"source":"local","path":"./plugins/tool"},"policy":{"installation":"AVAILABLE","authentication":"ON_INSTALL"}}]}"#,
    )
    .unwrap();
    fs::write(
        market.join(".claude-plugin/marketplace.json"),
        r#"{"name":"test-market","owner":{"name":"Test"},"plugins":[{"name":"tool","source":"./plugins/tool"}]}"#,
    )
    .unwrap();
    fs::write(
        market.join("plugins/tool/.claude-plugin/plugin.json"),
        r#"{"name":"tool","version":"1.0.0"}"#,
    )
    .unwrap();
    fs::write(
        market.join("plugins/tool/plugin.json"),
        r#"{"name":"tool","version":"1.0.0"}"#,
    )
    .unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml"))
        .unwrap()
        .replace(
            "marketplaces: []",
            "marketplaces:\n  - {type: local, source: market}",
        )
        .replace(
            "  paths:",
            "  plugins:\n    - {id: tool@test-market}\n  paths:",
        );
    f.write_manifest(&manifest);
    let target = agentenv::config::canonical(&f.repo).unwrap();
    fs::write(
        f.private.join(".agentenv/agents/codex/config.toml"),
        format!(
            "[projects.{}]\ntrust_level = \"trusted\"\n",
            serde_json::to_string(target.to_str().unwrap()).unwrap()
        ),
    )
    .unwrap();
    let apply = || {
        let output = Command::new(env!("CARGO_BIN_EXE_agentenv"))
            .args(["--json", "apply", "--target", f.repo.to_str().unwrap()])
            .current_dir(&f.private)
            .env("HOME", &f.home)
            .env("AGENTENV_USER_HOME", &f.home)
            .env(
                "PATH",
                std::env::join_paths(std::iter::once(f.bin.clone()).chain(std::env::split_paths(
                    &std::env::var_os("PATH").unwrap_or_default(),
                )))
                .unwrap(),
            )
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("DISABLE_TELEMETRY", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };
    apply();
    assert!(fs::read_to_string(f.repo.join(".codex/config.toml"))
        .unwrap()
        .contains("tool@test-market"));
    let settings = read_json_file(&f.repo.join(".claude/settings.json"));
    assert_eq!(settings["enabledPlugins"]["tool@test-market"], true);
    assert!(!f
        .private
        .join(".agentenv/.homedirs/codex/config.toml")
        .exists());
    assert!(!f
        .private
        .join(".agentenv/.homedirs/claude/settings.json")
        .exists());
    assert!(!f.home.join(".codex/config.toml").exists());
    assert!(!f.home.join(".claude/settings.json").exists());
    apply();
    f.write_manifest(&manifest.replace("  plugins:\n    - {id: tool@test-market}\n", ""));
    apply();
    let codex_settings: toml_edit::DocumentMut =
        fs::read_to_string(f.repo.join(".codex/config.toml"))
            .unwrap()
            .parse()
            .unwrap();
    assert!(codex_settings
        .get("plugins")
        .and_then(|plugins| plugins.get("tool@test-market"))
        .is_none());
    assert_ne!(
        read_json_file(&f.repo.join(".claude/settings.json"))["enabledPlugins"]["tool@test-market"],
        true
    );
}

#[cfg(unix)]
#[test]
fn reconcile_plugins_by_selector_for_both_agents() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    let state = |agent: &str| {
        f.private
            .join(".agentenv/.homedirs")
            .join(agent)
            .join(".fake-native")
    };
    let actions = |agent: &str| fs::read_to_string(state(agent).join("actions")).unwrap();
    let reordered = manifest.replace(
        "    - {id: first@native-market, version: ^1.4.0}\n    - {id: second@native-market}",
        "    - {id: second@native-market}\n    - {id: first@native-market, version: 1.4.2}",
    );
    f.write_manifest(&reordered);
    let before = [actions("codex"), actions("claude")];
    f.apply();
    assert_eq!(before, [actions("codex"), actions("claude")]);
    let changed = reordered.replace("version: 1.4.2", "version: ^2.0.0");
    f.write_manifest(&changed);
    for agent in ["codex", "claude"] {
        fs::write(state(agent).join("version"), "2.1.0").unwrap();
    }
    f.apply();
    for agent in ["codex", "claude"] {
        assert_eq!(
            fs::read_to_string(state(agent).join("plugins/first@native-market")).unwrap(),
            "2.1.0"
        );
        assert!(actions(agent).contains(if agent == "codex" {
            "plugin remove first"
        } else {
            "plugin uninstall first"
        }));
    }
    let removed = changed.replace("    - {id: second@native-market}\\n", "");
    // Remove the declaration and disable Claude. Both homes and unrelated data survive.
    let removed = removed
        .replace("    - {id: second@native-market}\n", "")
        .replace("agents: [codex, claude-code]", "agents: [codex]");
    f.write_manifest(&removed);
    fs::write(state("codex").join("plugins/unmanaged@other"), "1.0.0").unwrap();
    f.apply();
    assert!(state("codex").join("plugins/unmanaged@other").is_file());
    assert!(!state("codex").join("plugins/second@native-market").exists());
    assert!(!state("claude").join("plugins/first@native-market").exists());
    assert!(!state("claude")
        .join("plugins/second@native-market")
        .exists());
    let after = [actions("codex"), actions("claude")];
    f.apply();
    assert_eq!(after, [actions("codex"), actions("claude")]);
}

#[cfg(unix)]
#[test]
fn preview_and_doctor_do_not_change_plugin_state() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    let changed = manifest.replace("    - {id: second@native-market}\n", "");
    f.write_manifest(&changed);
    let home = f.private.join(".agentenv/.homedirs/codex");
    let marker = f.private.join(".agentenv/.states/codex/plugins.json");
    let log = home.join(".fake-native/actions");
    let before = (fs::read(&marker).unwrap(), fs::read(&log).unwrap());
    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert!(preview
        .to_string()
        .contains("Remove managed codex plugin 'second@native-market'"));
    let doctor = f.run(&f.private, &["--json", "doctor"]);
    assert!(!doctor.status.success());
    assert_eq!(
        before,
        (fs::read(&marker).unwrap(), fs::read(&log).unwrap())
    );
    let start = f.run_loaded(&f.repo, &["start", "codex"]);
    assert!(!start.status.success());
    assert_eq!(
        before,
        (fs::read(&marker).unwrap(), fs::read(&log).unwrap())
    );
}

#[cfg(unix)]
#[test]
fn retire_marketplace_after_plugins_and_protect_unowned_installations() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    let native = f.private.join(".agentenv/.homedirs/codex/.fake-native");
    fs::write(native.join("plugins/other@native-market"), "1.0.0").unwrap();
    let removed = manifest.replace("marketplaces:\n  - type: local\n    source: market", "marketplaces: []")
        .replace("  plugins:\n    - {id: first@native-market, version: ^1.4.0}\n    - {id: second@native-market}\n", "");
    f.write_manifest(&removed);
    let output = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(native.join("plugins/other@native-market").exists());
    assert!(native.join("plugins/first@native-market").exists());
    fs::remove_file(native.join("plugins/other@native-market")).unwrap();
    f.apply();
    let actions = fs::read_to_string(native.join("actions")).unwrap();
    assert!(
        actions.rfind("plugin remove ").unwrap()
            < actions.rfind("plugin marketplace remove").unwrap()
    );
    assert!(!native.join("markets/native-market").exists());
}

#[cfg(unix)]
#[test]
fn source_change_replaces_owned_plugins_before_marketplace() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    fs::create_dir(f.private.join("market-next")).unwrap();
    f.write_manifest(&manifest.replace("source: market", "source: market-next"));
    f.apply();
    for agent in ["codex", "claude"] {
        let home = f
            .private
            .join(".agentenv/.homedirs")
            .join(agent)
            .join(".fake-native");
        let actions = fs::read_to_string(home.join("actions")).unwrap();
        let remove = actions.rfind("plugin marketplace remove").unwrap();
        let add = actions.rfind("plugin marketplace add").unwrap();
        let install = actions
            .rfind(if agent == "codex" {
                "plugin add "
            } else {
                "plugin install "
            })
            .unwrap();
        assert!(remove < add && add < install, "{actions}");
        assert!(home.join("plugins/first@native-market").exists());
    }
}

#[cfg(unix)]
#[test]
fn interrupted_plugin_operations_recover_without_reinstalling() {
    let (f, _) = plugin_fixture();
    f.apply();
    let home = f.private.join(".agentenv/.homedirs/codex");
    let marker = f.private.join(".agentenv/.states/codex/plugins.json");
    let actions = home.join(".fake-native/actions");
    let before = fs::read(&actions).unwrap();
    let mut state: Value = serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    let record = state["plugins"]
        .as_object_mut()
        .unwrap()
        .remove("first@native-market")
        .unwrap();
    state["pending"] = serde_json::json!({
        "operation": "install", "selector": "first@native-market",
        "constraint": record["constraint"], "marketplace": record["marketplace"]
    });
    fs::write(&marker, serde_json::to_vec(&state).unwrap()).unwrap();
    f.apply();
    assert_eq!(fs::read(&actions).unwrap(), before);
    let mut state: Value = serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    state["pending"] = serde_json::json!({"operation":"remove","selector":"second@native-market"});
    fs::write(&marker, serde_json::to_vec(&state).unwrap()).unwrap();
    fs::remove_file(home.join(".fake-native/plugins/second@native-market")).unwrap();
    f.apply();
    assert!(home
        .join(".fake-native/plugins/second@native-market")
        .exists());
    let state: Value = serde_json::from_slice(&fs::read(marker).unwrap()).unwrap();
    assert!(state["pending"].is_null());
}

#[cfg(unix)]
#[test]
fn externally_changed_plugin_is_preserved_and_reported() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    let plugin = f
        .private
        .join(".agentenv/.homedirs/codex/.fake-native/plugins/first@native-market");
    fs::write(&plugin, "9.0.0").unwrap();
    f.write_manifest(&manifest.replace("    - {id: first@native-market, version: ^1.4.0}\n", ""));
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("uncertain"));
    assert_eq!(fs::read_to_string(plugin).unwrap(), "9.0.0");
}

#[cfg(unix)]
#[test]
fn existing_broad_git_exclusion_is_preserved() {
    let f = Fixture::new(false);
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(&f.private)
        .status()
        .unwrap()
        .success());
    let exclude = f.private.join(".git/info/exclude");
    fs::write(&exclude, "/.agents/\n/user-rule\n").unwrap();
    f.apply();
    let text = fs::read_to_string(exclude).unwrap();
    assert!(
        text.contains("/.agents/")
            && text.contains("/user-rule")
            && text.contains("/.agentenv/.homedirs/")
    );
    f.json(&f.private, &["--json", "doctor"]);
}

#[cfg(unix)]
#[test]
fn disabling_agent_with_missing_cli_reports_pending_cleanup() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    fs::remove_file(f.bin.join("claude")).unwrap();
    let git = agentenv::find_executable("git").unwrap();
    std::os::unix::fs::symlink(git, f.bin.join("git")).unwrap();
    f.write_manifest(&manifest.replace("agents: [codex, claude-code]", "agents: [codex]"));
    let output = Command::new(env!("CARGO_BIN_EXE_agentenv"))
        .args(["--json", "apply", "--target", f.repo.to_str().unwrap()])
        .current_dir(&f.private)
        .env("AGENTENV_USER_HOME", &f.home)
        .env("PATH", &f.bin)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("unavailable"));
    assert!(f
        .private
        .join(".agentenv/.homedirs/claude/.fake-native/plugins/first@native-market")
        .exists());
}

#[cfg(unix)]
#[test]
fn changed_native_marketplace_source_blocks_plugin_removal() {
    let (f, manifest) = plugin_fixture();
    let native = f.private.join(".agentenv/.homedirs/codex/.fake-native");
    fs::create_dir_all(&native).unwrap();
    fs::write(native.join("market-source"), "/original/source").unwrap();
    f.apply();
    fs::write(native.join("market-source"), "/different/source").unwrap();
    f.write_manifest(&manifest.replace("    - {id: first@native-market, version: ^1.4.0}\n", ""));
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("changed source"));
    assert!(native.join("plugins/first@native-market").exists());
}

#[cfg(unix)]
#[test]
fn failed_plugin_state_write_is_recovered_without_reinstall() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    let home = f.private.join(".agentenv/.homedirs/codex");
    let native = home.join(".fake-native");
    fs::write(native.join("fail-state-write"), "").unwrap();
    let added = manifest.replace(
        "    - {id: second@native-market}",
        "    - {id: second@native-market}\n    - {id: third@native-market}",
    );
    f.write_manifest(&added);
    let output = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(native.join("plugins/third@native-market").exists());
    let marker = f.private.join(".agentenv/.states/codex/plugins.json");
    fs::remove_dir(&marker).unwrap();
    fs::rename(native.join("saved-state"), &marker).unwrap();
    fs::remove_file(native.join("fail-state-write")).unwrap();
    let before = fs::read(native.join("actions")).unwrap();
    f.apply();
    let after = fs::read_to_string(native.join("actions")).unwrap();
    assert_eq!(
        String::from_utf8(before)
            .unwrap()
            .matches("third@native-market")
            .count(),
        after.matches("third@native-market").count()
    );
}

#[cfg(unix)]
#[test]
fn malformed_native_plugin_list_blocks_changes() {
    let (f, manifest) = plugin_fixture();
    f.apply();
    let native = f.private.join(".agentenv/.homedirs/codex/.fake-native");
    fs::write(native.join("invalid-list"), "").unwrap();
    f.write_manifest(&manifest.replace("    - {id: second@native-market}\n", ""));
    let before = fs::read(native.join("actions")).unwrap();
    let output = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Invalid codex plugin list JSON"));
    assert_eq!(before, fs::read(native.join("actions")).unwrap());
    assert!(!f.run(&f.private, &["--json", "doctor"]).status.success());
}

#[cfg(unix)]
#[test]
fn single_repository_reconciles_plugins_and_starts_both_agents() {
    let (f, manifest) = plugin_fixture();
    let manifest = manifest.replace("apiVersion: uae@v2", "apiVersion: uae@v2\nprojectLayout: single")
        .replace("  repository:\n    type: github\n    source: acme/demo\n    ref: main\n", "")
        .replace("  paths:\n    - path: frontend\n      environmentVariables:\n        - key: MODULE_FLAG\n          value: frontend\n    - path: backend", "  paths: []");
    f.write_manifest(&manifest);
    f.json(&f.private, &["--json", "apply"]);
    for agent in ["codex", "claude"] {
        let output = f.run_loaded(&f.private, &["start", agent]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(f
            .private
            .join(".agentenv/.homedirs")
            .join(agent)
            .join(".fake-native/plugins/first@native-market")
            .is_file());
    }
}

#[cfg(unix)]
#[test]
fn claude_only_reconciles_plugins_without_a_codex_home() {
    let (f, manifest) = plugin_fixture();
    f.write_manifest(&manifest.replace("agents: [codex, claude-code]", "agents: [claude-code]"));
    f.apply();
    assert!(!f.private.join(".agentenv/.homedirs/codex").exists());
    assert!(f
        .private
        .join(".agentenv/.homedirs/claude/.fake-native/plugins/first@native-market")
        .exists());
    assert!(f.run_loaded(&f.repo, &["start", "claude"]).status.success());
}

#[cfg(unix)]
#[test]
fn old_agent_directory_is_left_untouched() {
    let (f, _) = plugin_fixture();
    f.apply();
    let old = f.private.join(".agents/codex");
    let new = f.private.join(".agentenv/.homedirs/codex");
    fs::create_dir_all(old.join(".agentenv")).unwrap();
    fs::write(old.join(".agentenv/plugins.json"), "old ownership").unwrap();
    fs::write(old.join("credentials"), "old credentials").unwrap();
    let old_state = fs::read(old.join(".agentenv/plugins.json")).unwrap();
    f.apply();
    assert_eq!(
        fs::read_to_string(old.join("credentials")).unwrap(),
        "old credentials"
    );
    assert_eq!(
        fs::read(old.join(".agentenv/plugins.json")).unwrap(),
        old_state
    );
    assert!(new
        .join(".fake-native/plugins/first@native-market")
        .exists());
    assert!(!f
        .private
        .join(".agentenv/.homedirs/.migration.json")
        .exists());
}

#[cfg(unix)]
#[test]
fn legacy_storage_moves_under_agentenv_and_rebases_native_records() {
    let f = Fixture::new(false);
    for agent in ["codex", "claude"] {
        install_stateful_plugin_cli(&f.bin.join(agent));
    }
    git_fixture(&f.private, &["init", "-q"]);
    let old_home = f.private.join(".agenthome");
    let old_state = f.private.join(".agentenv-state");
    fs::create_dir_all(old_home.join("claude/plugins")).unwrap();
    fs::create_dir_all(old_state.join("claude")).unwrap();
    fs::write(old_home.join("claude/session-data"), "session").unwrap();
    let canonical_root = agentenv::config::canonical(&f.private).unwrap();
    let old_cache = canonical_root.join(".agenthome/claude/plugins/cache/tool");
    fs::write(
        old_home.join("claude/plugins/installed_plugins.json"),
        serde_json::to_vec(&serde_json::json!({
            "plugins": {"tool@market": [{"installPath": old_cache}]}
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(old_state.join("claude/plugins.json"), r#"{"plugins":{}}"#).unwrap();
    fs::write(
        old_state.join(".git-exclusions.json"),
        r#"["/.agenthome/","/.agentenv-state/"]"#,
    )
    .unwrap();
    fs::write(
        f.private.join(".git/info/exclude"),
        "/keep-this/\n/.agenthome/\n/.agentenv-state/\n",
    )
    .unwrap();

    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert!(preview["changes"].to_string().contains("Would move"));
    assert!(old_home.exists() && old_state.exists());
    f.apply();
    assert!(!old_home.exists() && !old_state.exists());
    let home = f.private.join(".agentenv/.homedirs");
    assert_eq!(
        fs::read_to_string(home.join("claude/session-data")).unwrap(),
        "session"
    );
    let registry = read_json_file(&home.join("claude/plugins/installed_plugins.json"));
    assert_eq!(
        registry["plugins"]["tool@market"][0]["installPath"],
        canonical_root
            .join(".agentenv/.homedirs/claude/plugins/cache/tool")
            .to_string_lossy()
            .as_ref()
    );
    assert!(f
        .private
        .join(".agentenv/.states/claude/plugins.json")
        .exists());
    let exclude = fs::read_to_string(f.private.join(".git/info/exclude")).unwrap();
    assert!(exclude.contains("/keep-this/"));
    assert!(exclude.contains("/.agentenv/.homedirs/") && exclude.contains("/.agentenv/.states/"));
    assert!(!exclude
        .lines()
        .any(|line| line == "/.agenthome/" || line == "/.agentenv-state/"));
    for (path, ignored) in [
        (".agentenv/.homedirs/claude/session-data", true),
        (".agentenv/.states/claude/plugins.json", true),
        (".agentenv/project.yaml", false),
    ] {
        let result = Command::new("git")
            .args(["check-ignore", "-q", "--", path])
            .current_dir(&f.private)
            .status()
            .unwrap();
        assert_eq!(result.success(), ignored, "{path}");
    }
    f.apply();
}

#[cfg(unix)]
#[test]
fn workspace_migration_requires_consent_and_can_resume() {
    let f = Fixture::new(false);
    f.apply();
    let home = f.private.join(".agentenv/.homedirs");
    let state = f.private.join(".agentenv/.states");
    let old_home = f.private.join(".agenthome");
    let old_state = f.private.join(".agentenv-state");
    fs::rename(&home, &old_home).unwrap();
    fs::rename(&state, &old_state).unwrap();
    fs::write(
        old_home.join("codex/config.toml"),
        "sandbox_mode = \"workspace-write\"\n",
    )
    .unwrap();
    fs::write(old_home.join("claude/settings.json"), r#"{"theme":"dark"}"#).unwrap();
    fs::write(old_home.join("codex/auth-test"), "preserve").unwrap();
    for options in [vec!["--dry-run"], vec![]] {
        let mut args = vec!["--json", "workspace", "migrate"];
        args.extend(options);
        let output = f.json(&f.private, &args);
        assert_eq!(output["approved"], false);
        assert_eq!(output["workspaces"][0]["status"], "ready");
        assert!(old_home.join("codex/config.toml").exists() && old_state.exists());
        assert!(!home.exists() && !state.exists());
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if Command::new("script").arg("--help").output().is_ok() {
        use std::io::Write;
        use std::process::Stdio;
        let paths = std::env::join_paths(std::iter::once(f.bin.clone()).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        ))
        .unwrap();
        let mut command = Command::new("script");
        #[cfg(target_os = "macos")]
        command.args([
            "-q",
            "/dev/null",
            env!("CARGO_BIN_EXE_agentenv"),
            "workspace",
            "migrate",
        ]);
        #[cfg(target_os = "linux")]
        {
            let binary = env!("CARGO_BIN_EXE_agentenv").replace('\'', "'\\''");
            command.args([
                "-q",
                "-c",
                &format!("'{binary}' workspace migrate"),
                "/dev/null",
            ]);
        }
        let mut child = command
            .env("AGENTENV_USER_HOME", &f.home)
            .env("PATH", paths)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"n\n").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Migrate and reapply"));
        assert!(old_home.exists() && old_state.exists());
        assert!(!home.exists() && !state.exists());
    }
    let load = f.run(
        &f.repo,
        &["workspace", "load", "example", "--shell", "bash"],
    );
    assert!(!load.status.success());
    assert!(old_home.exists() && old_state.exists());
    let start = f.run_loaded(&f.repo, &["start", "codex"]);
    assert!(!start.status.success());
    assert!(old_home.exists() && old_state.exists());

    let migrated = f.json(&f.private, &["--json", "workspace", "migrate", "--yes"]);
    assert_eq!(migrated["results"][0]["status"], "migrated");
    assert!(!old_home.exists() && !old_state.exists());
    assert!(!home.join("codex/config.toml").exists());
    assert!(!home.join("claude/settings.json").exists());
    assert_eq!(
        fs::read_to_string(home.join("codex/auth-test")).unwrap(),
        "preserve"
    );
    assert!(f.repo.join(".codex/config.toml").exists());
    assert!(f.repo.join(".claude/settings.json").exists());
    let again = f.json(&f.private, &["--json", "workspace", "migrate", "--yes"]);
    assert!(again["workspaces"].as_array().unwrap().is_empty());

    let id = agentenv::workspace::id(&agentenv::config::canonical(&f.private).unwrap()).unwrap();
    let marker = f
        .home
        .join(".agentenv/workspaces")
        .join(id)
        .join("storage-migration-pending");
    fs::write(&marker, "").unwrap();
    assert!(!f.run_loaded(&f.repo, &["start", "codex"]).status.success());
    let resumed = f.json(&f.private, &["--json", "workspace", "migrate", "--yes"]);
    assert_eq!(resumed["results"][0]["status"], "migrated");
    assert!(!marker.exists());

    let saved_state = f.private.join("saved-state");
    fs::rename(&state, &saved_state).unwrap();
    let missing = f.json(&f.private, &["--json", "workspace", "migrate", "--dry-run"]);
    assert_eq!(missing["workspaces"][0]["status"], "ready");
    assert!(!f.run_loaded(&f.repo, &["start", "codex"]).status.success());
    assert!(!f
        .run(
            &f.repo,
            &["workspace", "load", "example", "--shell", "bash"]
        )
        .status
        .success());
    assert!(!state.exists());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&saved_state, &state).unwrap();
        let unsafe_state = f.json(&f.private, &["--json", "workspace", "migrate", "--dry-run"]);
        assert_eq!(unsafe_state["workspaces"][0]["status"], "blocked");
        fs::remove_file(&state).unwrap();
    }
    fs::rename(saved_state, state).unwrap();

    let output = f.run(&f.private, &["--json", "workspace", "migrate", "--dry-run"]);
    assert!(output.status.success());
}

#[cfg(unix)]
#[test]
fn orphaned_legacy_ownership_records_are_preserved_on_conflict() {
    let f = Fixture::new(false);
    f.apply();
    let legacy = f
        .private
        .join(".agentenv/.homedirs/claude/.agentenv/default-settings-keys.json");
    fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    fs::write(&legacy, "[]").unwrap();
    let target = f.repo.join(".claude/.agentenv/default-settings-keys.json");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, r#"["theme"]"#).unwrap();
    let failed = f.run(&f.private, &["--json", "workspace", "migrate", "--yes"]);
    assert!(!failed.status.success());
    assert_eq!(fs::read_to_string(&legacy).unwrap(), "[]");
    assert_eq!(fs::read_to_string(&target).unwrap(), r#"["theme"]"#);
    fs::write(&target, "[]").unwrap();
    let resumed = f.json(&f.private, &["--json", "workspace", "migrate", "--yes"]);
    assert_eq!(resumed["results"][0]["status"], "migrated");
    assert!(!legacy.exists());
}

#[cfg(unix)]
#[test]
fn plural_legacy_state_moves_and_ambiguous_states_are_preserved() {
    let f = Fixture::new(false);
    let plural = f.private.join(".agentenv-states");
    let singular = f.private.join(".agentenv-state");
    fs::create_dir_all(plural.join("claude")).unwrap();
    fs::write(plural.join("claude/record.json"), "{}").unwrap();
    fs::create_dir(&singular).unwrap();
    assert!(agentenv::runtime::migrate_project_storage(&f.private).is_err());
    assert!(plural.join("claude/record.json").exists() && singular.exists());
    fs::remove_dir(&singular).unwrap();
    agentenv::runtime::migrate_project_storage(&f.private).unwrap();
    assert!(!plural.exists());
    assert_eq!(
        fs::read_to_string(f.private.join(".agentenv/.states/claude/record.json")).unwrap(),
        "{}"
    );
}

#[cfg(unix)]
#[test]
fn legacy_storage_conflicts_and_symlinks_are_preserved() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new(false);
    let old = f.private.join(".agenthome");
    let new = f.private.join(".agentenv/.homedirs");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&new).unwrap();
    fs::write(old.join("old"), "old").unwrap();
    fs::write(new.join("new"), "new").unwrap();
    let result = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!result.status.success());
    assert_eq!(fs::read_to_string(old.join("old")).unwrap(), "old");
    assert_eq!(fs::read_to_string(new.join("new")).unwrap(), "new");
    fs::remove_dir_all(&new).unwrap();
    symlink(f.home.join("outside"), &new).unwrap();
    let result = f.run(
        &f.private,
        &["--json", "apply", "--target", f.repo.to_str().unwrap()],
    );
    assert!(!result.status.success());
    assert!(fs::symlink_metadata(new).unwrap().file_type().is_symlink());
    assert!(old.join("old").exists());
}

#[cfg(unix)]
#[test]
fn managed_home_lock_blocks_concurrent_apply() {
    use fs2::FileExt;
    let (f, _) = plugin_fixture();
    f.apply();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(f.private.join(".agentenv/.states/.runtime.lock"))
        .unwrap();
    lock.lock_exclusive().unwrap();
    let output = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert!(!output.status.success());
    drop(lock);
    f.apply();
}

#[cfg(unix)]
#[test]
fn managed_home_rejects_tracked_files_and_symlinks() {
    use std::os::unix::fs::symlink;
    let (f, _) = plugin_fixture();
    f.apply();
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(&f.private)
        .status()
        .unwrap()
        .success());
    let file = f.private.join(".agentenv/.states/codex/plugins.json");
    assert!(Command::new("git")
        .args(["add", "-f", ".agentenv/.states/codex/plugins.json"])
        .current_dir(&f.private)
        .status()
        .unwrap()
        .success());
    let output = f.run(&f.private, &["apply", "--target", f.repo.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(file.exists());

    let other = tempfile::tempdir().unwrap();
    let root = other.path();
    fs::create_dir(root.join(".agentenv")).unwrap();
    symlink(
        f.private.join(".agentenv/.homedirs"),
        root.join(".agentenv/.homedirs"),
    )
    .unwrap();
    let config = agentenv::config::validate_text(root,
        "apiVersion: uae@v2\nid: demo\nprojectLayout: single\nagents: [codex]\nproject:\n  specification: {type: openspec, path: openspec}\n").unwrap();
    assert!(agentenv::runtime::ensure_home("codex", &config.root).is_err());
}

#[cfg(unix)]
#[test]
fn sparse_git_skills_keep_separate_verified_caches() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new(false);
    let source = f.private.join("large-repository");
    for name in ["alpha", "beta", "gamma"] {
        create_skill(&source.join("skills").join(name), name, name);
    }
    fs::create_dir_all(source.join("skills/alpha/assets/nested")).unwrap();
    fs::write(
        source.join("skills/alpha/assets/nested/data.bin"),
        [0, 255, 17],
    )
    .unwrap();
    git_fixture(&source, &["init", "-q"]);
    git_fixture(&source, &["config", "uploadpack.allowFilter", "true"]);
    commit_fixture(&source);
    let commit = git_fixture(&source, &["rev-parse", "HEAD"]);
    let url = format!("file://{}", source.display());
    let manifest = manifest_text(&f).replace(
        "  paths:",
        &format!("  skills:\n    - {{type: remote, source: {url}, ref: HEAD, name: alpha, sparse: skills/alpha}}\n    - {{type: remote, source: {url}, ref: HEAD, name: beta, sparse: skills/beta}}\n    - {{type: remote, source: {url}, ref: HEAD, name: gamma}}\n  paths:"),
    );
    f.write_manifest(&manifest);
    let applied = f.apply();
    assert!(
        applied["warnings"].as_array().unwrap().is_empty(),
        "{applied}"
    );
    for name in ["alpha", "beta", "gamma"] {
        assert!(f
            .repo
            .join(".agents/skills")
            .join(name)
            .join("SKILL.md")
            .is_file());
    }
    assert_eq!(
        fs::read(f.repo.join(".agents/skills/alpha/assets/nested/data.bin")).unwrap(),
        [0, 255, 17]
    );
    let id = agentenv::workspace::id(&fs::canonicalize(&f.private).unwrap()).unwrap();
    let cache = f
        .home
        .join(".agentenv/workspaces")
        .join(id)
        .join("git-sources-v1");
    let mut sparse_paths = Vec::new();
    let mut alpha_cache = None;
    let mut full = 0;
    for entry in fs::read_dir(cache).unwrap() {
        let directory = entry.unwrap().path().join(&commit);
        if !directory.is_dir() {
            continue;
        }
        let output = Command::new("git")
            .arg("-C")
            .arg(&directory)
            .args(["sparse-checkout", "list"])
            .output()
            .unwrap();
        if output.status.success() {
            let path = String::from_utf8(output.stdout).unwrap().trim().to_owned();
            let other = if path == "skills/alpha" {
                "beta"
            } else {
                "alpha"
            };
            assert!(!directory.join("skills").join(other).exists());
            if path == "skills/alpha" {
                alpha_cache = Some(directory.join("skills/alpha/SKILL.md"));
            }
            sparse_paths.push(path);
        } else {
            assert!(directory.join("skills/alpha/SKILL.md").is_file());
            assert!(directory.join("skills/beta/SKILL.md").is_file());
            full += 1;
        }
    }
    sparse_paths.sort();
    assert_eq!(sparse_paths, ["skills/alpha", "skills/beta"]);
    assert_eq!(full, 1);
    assert_eq!(f.apply()["changes"].as_array().unwrap().len(), 0);

    let agent = f.bin.join("codex");
    fs::write(&agent, "#!/bin/sh\necho native-started\n").unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    let offline = f.private.join("offline-repository");
    fs::rename(&source, &offline).unwrap();
    let started = f.run_loaded(&f.repo, &["start", "codex"]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(started.stdout, b"native-started\n");
    let offline_apply = f.json(&f.private, &["--json", "apply"]);
    assert!(offline_apply["warnings"]
        .to_string()
        .contains("Using local revision"));
    assert_eq!(offline_apply["changes"].as_array().unwrap().len(), 0);

    let cached_skill = alpha_cache.unwrap();
    let original = fs::read(&cached_skill).unwrap();
    fs::write(&cached_skill, "modified cache").unwrap();
    assert!(!f.run_loaded(&f.repo, &["start", "codex"]).status.success());
    assert_eq!(
        f.run(&f.private, &["--json", "apply"]).status.code(),
        Some(11)
    );
    fs::write(cached_skill, original).unwrap();

    // A different sparse directory or ref cannot reuse another cached tree.
    f.write_manifest(&manifest.replace("sparse: skills/alpha", "sparse: skills/missing"));
    assert_eq!(
        f.run(&f.private, &["--json", "apply"]).status.code(),
        Some(11)
    );
    f.write_manifest(&manifest.replace("ref: HEAD, name: alpha", "ref: unknown, name: alpha"));
    assert_eq!(
        f.run(&f.private, &["--json", "apply"]).status.code(),
        Some(11)
    );
    f.write_manifest(&manifest);
    fs::rename(&offline, &source).unwrap();

    fs::write(
        source.join("skills/alpha/SKILL.md"),
        "---\nname: alpha\ndescription: Updated alpha.\n---\nUpdated.\n",
    )
    .unwrap();
    commit_fixture(&source);
    assert_eq!(
        f.run(&f.repo, &["--json", "doctor"]).status.code(),
        Some(17)
    );
    f.apply();
    assert!(
        fs::read_to_string(f.repo.join(".agents/skills/alpha/SKILL.md"))
            .unwrap()
            .contains("Updated alpha")
    );
}

#[test]
fn sparse_skill_declarations_reject_unsafe_paths_and_non_git_sources() {
    let f = Fixture::new(false);
    let manifest = manifest_text(&f);
    for (kind, source, sparse) in [
        ("github", "acme/skills", "../escape"),
        ("github", "acme/skills", "/absolute"),
        ("github", "acme/skills", "skills//review"),
        ("github", "acme/skills", "skills/.git"),
        ("github", "acme/skills", "skills/../review"),
        ("github", "acme/skills", ""),
        ("local", "./skills", "skills/review"),
        ("marketplace", "catalog", "skills/review"),
    ] {
        f.write_manifest(&manifest.replace("  paths:", &format!(
            "  skills:\n    - {{type: {kind}, source: {source}, name: review, sparse: '{sparse}'}}\n  paths:"
        )));
        let error = agentenv::config::load(&f.private).unwrap_err();
        assert!(
            error.message.contains("Invalid sparse skill directory"),
            "{}",
            error.message
        );
    }
}

#[cfg(unix)]
#[test]
fn sparse_skills_reject_missing_mismatched_and_linked_assets() {
    use std::os::unix::fs::symlink;

    let f = Fixture::new(false);
    let source = f.private.join("repository");
    create_skill(&source.join("skills/review"), "review", "Review.");
    fs::create_dir_all(source.join("skills/empty")).unwrap();
    fs::write(source.join("skills/empty/README.md"), "No skill").unwrap();
    fs::write(source.join("skills/review/asset"), "asset").unwrap();
    symlink("../empty/README.md", source.join("skills/review/link")).unwrap();
    symlink("review", source.join("skills/alias")).unwrap();
    git_fixture(&source, &["init", "-q"]);
    commit_fixture(&source);
    let manifest = manifest_text(&f);
    let url = format!("file://{}", source.display());

    for (name, path) in [
        ("review", "skills/missing"),
        ("wrong-name", "skills/review"),
        ("review", "skills/empty"),
        ("review", "skills/alias"),
        ("review", "skills/review"),
    ] {
        f.write_manifest(&manifest.replace("  paths:", &format!(
            "  skills:\n    - {{type: remote, source: {url}, name: {name}, sparse: {path}}}\n  paths:"
        )));
        let result = f.run(
            &f.private,
            &["--json", "apply", "--target", f.repo.to_str().unwrap()],
        );
        assert_eq!(
            result.status.code(),
            Some(11),
            "{name} {path}: {}",
            String::from_utf8_lossy(&result.stdout)
        );
        assert!(!f.repo.join("AGENTS.md").exists());
        assert!(!f.repo.join(".agents/skills/review").exists());
    }
}

#[cfg(unix)]
#[test]
fn sparse_checkout_warns_when_server_ignores_blob_filter() {
    let f = Fixture::new(false);
    let source = f.private.join("repository");
    create_skill(&source.join("skills/review"), "review", "Review.");
    create_skill(&source.join("skills/other"), "other", "Other.");
    git_fixture(&source, &["init", "-q"]);
    git_fixture(&source, &["config", "uploadpack.allowFilter", "false"]);
    commit_fixture(&source);
    let commit = git_fixture(&source, &["rev-parse", "HEAD"]);
    let url = format!("file://{}", source.display());
    f.write_manifest(&manifest_text(&f).replace("  paths:", &format!(
        "  skills:\n    - {{type: remote, source: {url}, ref: {commit}, name: review, sparse: skills/review}}\n  paths:"
    )));
    let result = f.apply();
    assert!(
        result["warnings"]
            .to_string()
            .contains("did not support blob filtering"),
        "{result}"
    );
    assert!(f.repo.join(".agents/skills/review/SKILL.md").is_file());
    assert_eq!(f.apply()["changes"].as_array().unwrap().len(), 0);
}

#[test]
fn placeholders_render_in_managed_files_and_native_settings_without_changing_sources() {
    let mut f = Fixture::new(false);
    let config_dir = f.private.with_file_name("config space & é");
    let code_dir = f.repo.with_file_name("code space & é");
    fs::rename(&f.private, &config_dir).unwrap();
    fs::rename(&f.repo, &code_dir).unwrap();
    f.private = config_dir;
    f.repo = code_dir;

    let template = f.private.join(".agentenv/agents/AGENTS.md");
    let codex = f.private.join(".agentenv/agents/codex/config.toml");
    let claude = f.private.join(".agentenv/agents/claude-code/settings.json");
    let market = f.private.join("market/.agentenv");
    let profile = market.join("profiles/browser");
    fs::create_dir_all(profile.join("assets")).unwrap();
    fs::write(
        market.join("marketplace.yaml"),
        "apiVersion: uae@v2\nid: test-market\nprofiles: [browser]\n",
    )
    .unwrap();
    fs::write(profile.join("profile.yaml"), "apiVersion: uae@v2\nid: browser\nname: Browser\nactivation: forced\nassets: [assets/data.json, assets/data.toml]\n").unwrap();
    let instructions = "Profile: <AGENTENV_CODE_PATH> and <AGENTENV_CONFIG_PATH>\n";
    fs::write(profile.join("instructions.md"), instructions).unwrap();
    fs::write(
        profile.join("assets/data.json"),
        r#"{"<AGENTENV_CONFIG_PATH>":"<AGENTENV_CODE_PATH>"}"#,
    )
    .unwrap();
    fs::write(
        profile.join("assets/data.toml"),
        "[paths.\"<AGENTENV_CODE_PATH>\"]\nconfig = \"<AGENTENV_CONFIG_PATH>\"\n",
    )
    .unwrap();
    let source_md =
        "Project: <AGENTENV_CONFIG_PATH> / <AGENTENV_CODE_PATH> / <AGENTENV_CONFIG_PATH>\n";
    let source_toml = "[projects.\"<AGENTENV_CONFIG_PATH>\"]\ntrust_level = 'trusted'\n[projects.\"<AGENTENV_CODE_PATH>\"]\ntrust_level = 'trusted'\n";
    let source_json = r#"{"<AGENTENV_CONFIG_PATH>":"<AGENTENV_CODE_PATH>"}"#;
    fs::write(&template, source_md).unwrap();
    fs::write(&codex, source_toml).unwrap();
    fs::write(&claude, source_json).unwrap();
    let manifest = fs::read_to_string(f.private.join(".agentenv/project.yaml")).unwrap();
    f.write_manifest(&manifest.replace(
        "marketplaces: []",
        "marketplaces:\n  - {type: local, source: market, agentenv: true, plugins: false}",
    ));
    f.trust_and_select_forced_profiles();

    let preview = f.json(
        &f.private,
        &[
            "--json",
            "apply",
            "--dry-run",
            "--target",
            f.repo.to_str().unwrap(),
        ],
    );
    assert!(preview["changes"].to_string().contains("AGENTS.md"));
    assert!(preview["changes"]
        .to_string()
        .contains("Would merge codex project settings"));
    assert!(!f.repo.join("AGENTS.md").exists());
    assert!(!f.private.join(".agentenv/.homedirs").exists());

    f.apply();
    let config = agentenv::config::canonical(&f.private)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let code = agentenv::config::canonical(&f.repo)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let output = fs::read_to_string(f.repo.join("AGENTS.md")).unwrap();
    assert!(output.contains(&format!("Project: {config} / {code} / {config}")));
    assert!(output.contains(&format!("Profile: {code} and {config}")));
    let settings: Value =
        serde_json::from_slice(&fs::read(f.repo.join(".claude/settings.json")).unwrap()).unwrap();
    assert_eq!(settings[&config], code);
    let settings: toml_edit::DocumentMut = fs::read_to_string(f.repo.join(".codex/config.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        settings["projects"][config.as_str()]["trust_level"].as_str(),
        Some("trusted")
    );
    assert_eq!(
        settings["projects"][code.as_str()]["trust_level"].as_str(),
        Some("trusted")
    );
    let assets = fs::read_dir(f.repo.join(".agentenv/profile-assets"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("browser/assets");
    let json: Value = serde_json::from_slice(&fs::read(assets.join("data.json")).unwrap()).unwrap();
    assert_eq!(json[&config], code);
    let toml: toml_edit::DocumentMut = fs::read_to_string(assets.join("data.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        toml["paths"][code.as_str()]["config"].as_str(),
        Some(config.as_str())
    );
    assert_eq!(fs::read_to_string(&template).unwrap(), source_md);
    assert_eq!(fs::read_to_string(&codex).unwrap(), source_toml);
    assert_eq!(fs::read_to_string(&claude).unwrap(), source_json);
    assert_eq!(
        fs::read_to_string(profile.join("instructions.md")).unwrap(),
        instructions
    );

    let tracked = [
        f.repo.join("AGENTS.md"),
        f.repo.join(".codex/config.toml"),
        f.repo.join(".claude/settings.json"),
        f.repo.join(".claude/.agentenv/default-settings-keys.json"),
        assets.join("data.json"),
        assets.join("data.toml"),
    ];
    let snapshots: Vec<_> = tracked
        .iter()
        .map(|path| {
            (
                fs::read(path).unwrap(),
                fs::metadata(path).unwrap().modified().unwrap(),
            )
        })
        .collect();
    let preview = f.json(&f.private, &["--json", "apply", "--dry-run"]);
    assert!(!preview["changes"]
        .to_string()
        .contains("Would merge codex project settings"));
    let repeated = f.json(&f.private, &["--json", "apply"]);
    assert!(!repeated["changes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|change| change
            .as_str()
            .is_some_and(|text| text.starts_with("Copy "))));
    for (path, (bytes, modified)) in tracked.iter().zip(snapshots) {
        assert_eq!(fs::read(path).unwrap(), bytes, "{}", path.display());
        assert_eq!(
            fs::metadata(path).unwrap().modified().unwrap(),
            modified,
            "{}",
            path.display()
        );
    }
}
