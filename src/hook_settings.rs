use crate::{err, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table};

pub(crate) type Groups = BTreeMap<String, Vec<Value>>;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Ownership {
    pub claude: Groups,
    pub codex: BTreeMap<String, String>,
    pub claude_created: bool,
    pub codex_created: bool,
}

fn conflict(path: &Path, detail: impl std::fmt::Display) -> crate::AppError {
    err(
        14,
        format!(
            "{}: {detail}. Review the native settings before running agentenv apply.",
            path.display()
        ),
    )
}

pub(crate) fn groups(settings: Option<&Value>) -> Groups {
    settings
        .and_then(|v| v.get("hooks"))
        .and_then(Value::as_object)
        .map(|events| {
            events
                .iter()
                .filter_map(|(event, groups)| {
                    groups
                        .as_array()
                        .map(|groups| (event.clone(), groups.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Remove only entries previously added by AgentEnv, then append missing entries.
pub(crate) fn reconcile_claude(
    path: &Path,
    original: &Value,
    prior: &Groups,
    desired: &Groups,
) -> Result<(Value, Groups)> {
    let mut result = original.clone();
    if !result.is_object() {
        return Err(conflict(path, "settings must be a JSON object"));
    }
    if prior.is_empty() && desired.is_empty() {
        return Ok((result, Groups::new()));
    }
    if result.get("hooks").is_some_and(|v| !v.is_object()) {
        return Err(conflict(path, "hooks must be an object"));
    }
    let hooks = result
        .as_object_mut()
        .unwrap()
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .unwrap();
    for (event, entries) in prior {
        let list = hooks
            .get_mut(event)
            .and_then(Value::as_array_mut)
            .ok_or_else(|| {
                conflict(
                    path,
                    format!("managed {event} hooks were removed or edited"),
                )
            })?;
        for entry in entries {
            let index = list.iter().position(|v| v == entry).ok_or_else(|| {
                conflict(path, format!("managed {event} hook was removed or edited"))
            })?;
            list.remove(index);
        }
    }
    let mut owned = Groups::new();
    for (event, entries) in desired {
        let list = hooks
            .entry(event.clone())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| conflict(path, format!("{event} hooks must be an array")))?;
        for entry in entries {
            if !list.contains(entry) {
                list.push(entry.clone());
                owned.entry(event.clone()).or_default().push(entry.clone());
            }
        }
    }
    hooks.retain(|event, value| {
        !(prior.contains_key(event) && value.as_array().is_some_and(Vec::is_empty))
    });
    if hooks.is_empty() {
        result.as_object_mut().unwrap().remove("hooks");
    }
    if result.get("disableAllHooks").and_then(Value::as_bool) == Some(true) && !desired.is_empty() {
        return Err(conflict(
            path,
            "disableAllHooks prevents configured hooks from running",
        ));
    }
    Ok((result, owned))
}

fn event_label(event: &str) -> Option<&'static str> {
    Some(match event {
        "SessionStart" => "session_start",
        "SessionEnd" => "session_end",
        "UserPromptSubmit" => "user_prompt_submit",
        "PreToolUse" => "pre_tool_use",
        "PermissionRequest" => "permission_request",
        "PostToolUse" => "post_tool_use",
        "PreCompact" => "pre_compact",
        "PostCompact" => "post_compact",
        "SubagentStart" => "subagent_start",
        "SubagentStop" => "subagent_stop",
        "Stop" => "stop",
        "Interrupt" => "interrupt",
        _ => return None,
    })
}

/// Codex hashes the normalized matcher group and command handler, including defaults.
pub(crate) fn codex_states(
    path: &Path,
    settings: Option<&Value>,
) -> Result<BTreeMap<String, String>> {
    let mut states = BTreeMap::new();
    for (event, groups) in groups(settings) {
        let label = event_label(&event)
            .ok_or_else(|| conflict(path, format!("unsupported Codex event {event}")))?;
        let matchable = !matches!(event.as_str(), "UserPromptSubmit" | "Stop" | "Interrupt");
        for (index, group) in groups.iter().enumerate() {
            let handlers = group["hooks"]
                .as_array()
                .ok_or_else(|| conflict(path, "invalid generated hook group"))?;
            let normalized = handlers.iter().map(|handler| {
                let command = handler["command"].as_str().ok_or_else(|| conflict(path, "invalid generated command"))?;
                Ok(json!({"async": false, "command": command, "timeout": if matches!(event.as_str(), "SessionEnd" | "Interrupt") { 1 } else { 600 }, "type": "command"}))
            }).collect::<Result<Vec<_>>>()?;
            let mut definition = json!({"event_name": label, "hooks": normalized});
            if matchable {
                if let Some(matcher) = group.get("matcher") {
                    definition["matcher"] = matcher.clone();
                }
            }
            let bytes = serde_json::to_vec(&definition).map_err(|e| err(11, e.to_string()))?;
            let hash = format!("sha256:{:x}", Sha256::digest(bytes));
            for handler_index in 0..handlers.len() {
                let key = format!("{}:{label}:{index}:{handler_index}", path.to_string_lossy());
                states.insert(key, hash.clone());
            }
        }
    }
    Ok(states)
}

pub(crate) fn reconcile_codex(
    path: &Path,
    original: &str,
    prior: &BTreeMap<String, String>,
    desired: &BTreeMap<String, String>,
) -> Result<(String, BTreeMap<String, String>)> {
    let mut doc = original
        .parse::<DocumentMut>()
        .map_err(|e| conflict(path, format!("invalid TOML: {e}")))?;
    if prior.is_empty() && desired.is_empty() {
        return Ok((original.to_owned(), BTreeMap::new()));
    }
    fn table<'a>(
        item: &'a mut Item,
        path: &Path,
        name: &str,
    ) -> Result<&'a mut dyn toml_edit::TableLike> {
        if item.is_none() {
            *item = Item::Table(Table::new());
        }
        item.as_table_like_mut()
            .ok_or_else(|| conflict(path, format!("{name} must be a table")))
    }
    let hooks = table(doc.as_item_mut(), path, "root")?;
    if hooks.get("hooks").is_none() {
        hooks.insert("hooks", Item::Table(Table::new()));
    }
    let hooks = table(hooks.get_mut("hooks").unwrap(), path, "hooks")?;
    if hooks.get("state").is_none() {
        hooks.insert("state", Item::Table(Table::new()));
    }
    let state = table(hooks.get_mut("state").unwrap(), path, "hooks.state")?;
    let matches = |item: &Item, hash: &str| {
        item.as_table_like().is_some_and(|t| {
            t.get("enabled").and_then(Item::as_bool) == Some(true)
                && t.get("trusted_hash").and_then(Item::as_str) == Some(hash)
                && t.len() == 2
        })
    };
    for (key, hash) in prior {
        if !state.get(key).is_some_and(|item| matches(item, hash)) {
            return Err(conflict(
                path,
                format!("managed hooks.state entry {key} was removed or edited"),
            ));
        }
        state.remove(key);
    }
    let mut owned = BTreeMap::new();
    for (key, hash) in desired {
        if let Some(existing) = state.get(key) {
            if !matches(existing, hash) {
                return Err(conflict(
                    path,
                    format!("conflicting hooks.state entry {key}"),
                ));
            }
        } else {
            let mut value = Table::new();
            value.insert("enabled", toml_edit::value(true));
            value.insert("trusted_hash", toml_edit::value(hash));
            state.insert(key, Item::Table(value));
            owned.insert(key.clone(), hash.clone());
        }
    }
    if state.is_empty() {
        hooks.remove("state");
    }
    if hooks.is_empty() {
        doc.as_table_mut().remove("hooks");
    }
    let result = doc.to_string();
    // Keep the original formatting for an unchanged document.
    if prior == &owned
        && desired.iter().all(|(k, v)| {
            prior.get(k) == Some(v)
                || original
                    .parse::<DocumentMut>()
                    .ok()
                    .and_then(|d| d.get("hooks")?.get("state")?.get(k).cloned())
                    .is_some_and(|item| matches(&item, v))
        })
    {
        return Ok((original.to_owned(), owned));
    }
    Ok((result, owned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn codex_hashes_match_native_normalization() {
        let path = Path::new("C:\\work\\repo\\.codex\\hooks.json");
        let settings = json!({"hooks": {
            "PreToolUse": [
                {"matcher":"Bash","hooks":[{"type":"command","command":"echo hello"}]},
                {"hooks":[{"type":"command","command":"echo world"}]}
            ],
            "SessionStart": [{"hooks":[{"type":"command","command":"echo hi"}]}],
            "Stop": [{"matcher":"ignored","hooks":[{"type":"command","command":"echo hello"}]}]
        }});
        let states = codex_states(path, Some(&settings)).unwrap();
        assert_eq!(
            states[&format!("{}:pre_tool_use:0:0", path.display())],
            "sha256:0db5a87976e34500eb1936b70b9d77f3e711825aa7f3a688eb4bbb0aeb07c0e7"
        );
        assert_eq!(
            states[&format!("{}:pre_tool_use:1:0", path.display())],
            "sha256:e0ac3b6826dace0b5b2b96cc47223ca87b1ad220d51f9ed258c9b05d50f3784f"
        );
        assert_eq!(
            states[&format!("{}:session_start:0:0", path.display())],
            "sha256:a245b9b8493f2be82aea06c373ef42709b417c1b701a54e5ab76ab728777f4ad"
        );
        let mut no_matcher = settings.clone();
        no_matcher["hooks"]["Stop"][0]
            .as_object_mut()
            .unwrap()
            .remove("matcher");
        assert_eq!(states, codex_states(path, Some(&no_matcher)).unwrap());
    }

    #[test]
    fn reconcile_preserves_unowned_and_rejects_modified_entries() {
        let path = Path::new("settings.json");
        let existing = json!({"theme":"dark","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"personal"}]}]}});
        let desired = groups(Some(
            &json!({"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"managed"}]}]}}),
        ));
        let (first, owned) = reconcile_claude(path, &existing, &Groups::new(), &desired).unwrap();
        let (second, owned_again) = reconcile_claude(path, &first, &owned, &desired).unwrap();
        assert_eq!(first, second);
        assert_eq!(owned, owned_again);
        let (removed, _) = reconcile_claude(path, &first, &owned, &Groups::new()).unwrap();
        assert_eq!(removed, existing);
        let mut edited = first;
        edited["hooks"]["SessionStart"][1]["hooks"][0]["command"] = json!("edited");
        assert!(reconcile_claude(path, &edited, &owned, &desired).is_err());
        assert!(reconcile_claude(
            path,
            &json!({"disableAllHooks":true}),
            &Groups::new(),
            &desired
        )
        .is_err());
        assert!(reconcile_claude(path, &json!({"hooks":42}), &Groups::new(), &desired).is_err());
        let (_, claimed) =
            reconcile_claude(path, &removed, &Groups::new(), &groups(Some(&removed))).unwrap();
        assert!(claimed.is_empty());
    }

    #[test]
    fn codex_reconciliation_preserves_settings_and_detects_conflicts() {
        let path = Path::new("config.toml");
        let original = "model = \"example\"\n[hooks.state.\"personal\"]\nenabled = false\ntrusted_hash = \"other\"\n";
        let desired = BTreeMap::from([(
            "/repo/.codex/hooks.json:stop:0:0".into(),
            "sha256:abc".into(),
        )]);
        let (first, owned) = reconcile_codex(path, original, &BTreeMap::new(), &desired).unwrap();
        let (again, _) = reconcile_codex(path, &first, &owned, &desired).unwrap();
        assert_eq!(first, again);
        let (removed, _) = reconcile_codex(path, &first, &owned, &BTreeMap::new()).unwrap();
        let parsed = removed.parse::<DocumentMut>().unwrap();
        assert_eq!(parsed["model"].as_str(), Some("example"));
        assert_eq!(
            parsed["hooks"]["state"]["personal"]["enabled"].as_bool(),
            Some(false)
        );
        assert!(reconcile_codex(
            path,
            &first.replace("sha256:abc", "sha256:edited"),
            &owned,
            &desired
        )
        .is_err());
        assert!(reconcile_codex(path, "not = [", &BTreeMap::new(), &desired).is_err());
        assert!(reconcile_codex(
            path,
            &first,
            &BTreeMap::new(),
            &BTreeMap::from([(
                "/repo/.codex/hooks.json:stop:0:0".into(),
                "different".into()
            )])
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires a native Codex CLI supporting hooks/list"]
    fn native_codex_discovers_matching_hashes_and_session_trust() {
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let repo = root.join("repo");
        let home = root.join("home");
        fs::create_dir_all(repo.join(".codex")).unwrap();
        fs::create_dir(&home).unwrap();
        assert!(Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .status()
            .unwrap()
            .success());
        fs::write(
            home.join("config.toml"),
            format!(
                "[projects.{}]\ntrust_level = \"trusted\"\n",
                serde_json::to_string(repo.to_str().unwrap()).unwrap()
            ),
        )
        .unwrap();
        let mut hooks = serde_json::Map::new();
        for event in crate::profiles::AI_EVENTS {
            hooks.insert(
                (*event).into(),
                json!([
                    {"matcher":"Bash","hooks":[{"type":"command","command":"echo hello"}]},
                    {"hooks":[{"type":"command","command":"echo world"}]}
                ]),
            );
        }
        let settings = json!({"hooks": hooks});
        let path = repo.join(".codex/hooks.json");
        fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
        let states = codex_states(&path, Some(&settings)).unwrap();
        let inline = states
            .iter()
            .map(|(key, hash)| {
                format!(
                    "{} = {{ enabled = true, trusted_hash = {} }}",
                    serde_json::to_string(key).unwrap(),
                    serde_json::to_string(hash).unwrap()
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let mut child = Command::new("codex")
            .args(["-c", &format!("hooks.state={{ {inline} }}"), "app-server"])
            .current_dir(&repo)
            .env("CODEX_HOME", &home)
            .env("HOME", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        for message in [
            json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"agentenv-test","version":"1"},"capabilities":{}}}),
            json!({"method":"initialized","params":{}}),
            json!({"id":2,"method":"hooks/list","params":{"cwds":[repo]}}),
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
                    let native = response["result"]["data"][0]["hooks"].as_array().unwrap();
                    assert_eq!(native.len(), states.len());
                    for hook in native {
                        assert_eq!(
                            hook["currentHash"].as_str(),
                            states
                                .get(hook["key"].as_str().unwrap())
                                .map(String::as_str)
                        );
                        assert_eq!(hook["trustStatus"], "trusted");
                    }
                }
            }
        }
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
