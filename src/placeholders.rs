use crate::{config, err, Result};
use std::path::Path;
use toml_edit::{DocumentMut, Item, Value};

const CONFIG: &str = "<AGENTENV_CONFIG_PATH>";
const CODE: &str = "<AGENTENV_CODE_PATH>";

/// Canonical repository paths used when rendering managed files.
pub(crate) struct RepositoryPaths {
    config: String,
    code: String,
}

impl RepositoryPaths {
    pub(crate) fn new(config: &Path, code: &Path) -> Result<Self> {
        let path = |path: &Path| -> Result<String> {
            config::canonical(path)?
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| {
                    err(
                        11,
                        format!("Repository path is not UTF-8: {}", path.display()),
                    )
                })
        };
        Ok(Self {
            config: path(config)?,
            code: path(code)?,
        })
    }

    fn replace(&self, text: &str) -> String {
        // Scan the source once so a path containing a placeholder stays literal.
        let mut result = String::new();
        let mut remaining = text;
        loop {
            let next = [(CONFIG, &self.config), (CODE, &self.code)]
                .into_iter()
                .filter_map(|(token, path)| remaining.find(token).map(|index| (index, token, path)))
                .min_by_key(|(index, _, _)| *index);
            let Some((index, token, path)) = next else {
                result.push_str(remaining);
                break;
            };
            result.push_str(&remaining[..index]);
            result.push_str(path);
            remaining = &remaining[index + token.len()..];
        }
        result
    }

    pub(crate) fn render_files(
        &self,
        files: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>,
    ) -> Result<()> {
        for (path, contents) in files {
            *contents = self.render(path, contents)?;
        }
        Ok(())
    }

    pub(crate) fn render(&self, path: &Path, bytes: &[u8]) -> Result<Vec<u8>> {
        let extension = path.extension().and_then(|ext| ext.to_str());
        if !matches!(extension, Some("md" | "json" | "toml"))
            || !bytes
                .windows(CONFIG.len())
                .any(|part| part == CONFIG.as_bytes())
                && !bytes
                    .windows(CODE.len())
                    .any(|part| part == CODE.as_bytes())
        {
            return Ok(bytes.to_vec());
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|e| err(11, format!("Invalid UTF-8 in {}: {e}", path.display())))?;
        let rendered = match extension {
            Some("json") => {
                let mut value: serde_json::Value = serde_json::from_str(text)
                    .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
                self.json(&mut value);
                let mut rendered = serde_json::to_string_pretty(&value)
                    .map_err(|e| err(11, format!("Cannot render {}: {e}", path.display())))?;
                if text.ends_with('\n') {
                    rendered.push('\n');
                }
                rendered
            }
            Some("toml") => {
                let mut document: DocumentMut = text
                    .parse()
                    .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
                // Protect literal tokens in paths from the comment substitution below.
                let mut marker = "__AGENTENV_LITERAL__".to_owned();
                while [text, &self.config, &self.code]
                    .iter()
                    .any(|value| value.contains(&marker))
                {
                    marker.push('_');
                }
                let config_marker = format!("{marker}CONFIG");
                let code_marker = format!("{marker}CODE");
                let protected = Self {
                    config: self
                        .config
                        .replace(CONFIG, &config_marker)
                        .replace(CODE, &code_marker),
                    code: self
                        .code
                        .replace(CONFIG, &config_marker)
                        .replace(CODE, &code_marker),
                };
                protected.toml_item(document.as_item_mut());
                let rendered = document.to_string();
                // Keep control characters out of TOML comments.
                let comment_path = |path: &str| {
                    let mut escaped = String::new();
                    for character in path.chars() {
                        if character.is_control() {
                            escaped.extend(character.escape_default());
                        } else {
                            escaped.push(character);
                        }
                    }
                    escaped
                };
                let comments = Self {
                    config: comment_path(&protected.config),
                    code: comment_path(&protected.code),
                };
                comments
                    .replace(&rendered)
                    .replace(&config_marker, CONFIG)
                    .replace(&code_marker, CODE)
            }
            _ => self.replace(text),
        };
        Ok(rendered.into_bytes())
    }

    fn json(&self, value: &mut serde_json::Value) {
        use serde_json::Value as Json;
        match value {
            Json::String(text) => *text = self.replace(text),
            Json::Array(values) => values.iter_mut().for_each(|value| self.json(value)),
            Json::Object(object) => {
                let original = std::mem::take(object);
                for (key, mut value) in original {
                    self.json(&mut value);
                    let key = self.replace(&key);
                    if let Some(existing) = object.get_mut(&key) {
                        merge_json(existing, value);
                    } else {
                        object.insert(key, value);
                    }
                }
            }
            _ => {}
        }
    }

    fn toml_item(&self, item: &mut Item) {
        if let Some(table) = item.as_table_like_mut() {
            let keys = table
                .iter()
                .map(|(key, _)| key.to_owned())
                .collect::<Vec<_>>();
            for key in keys {
                if let Some(value) = table.get_mut(&key) {
                    self.toml_item(value);
                }
                let name = self.replace(&key);
                if name != key {
                    if let Some(value) = table.remove(&key) {
                        if let Some(existing) = table.get_mut(&name) {
                            merge_toml(existing, value);
                        } else {
                            table.insert(&name, value);
                        }
                    }
                }
            }
            return;
        }
        match item {
            Item::Value(value) => self.toml_value(value),
            Item::ArrayOfTables(tables) => {
                for table in tables.iter_mut() {
                    let keys = table
                        .iter()
                        .map(|(key, _)| key.to_owned())
                        .collect::<Vec<_>>();
                    for key in keys {
                        if let Some(value) = table.get_mut(&key) {
                            self.toml_item(value);
                        }
                        let name = self.replace(&key);
                        if name != key {
                            if let Some(value) = table.remove(&key) {
                                if let Some(existing) = table.get_mut(&name) {
                                    merge_toml(existing, value);
                                } else {
                                    table.insert(&name, value);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn toml_value(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                let rendered = self.replace(text.value());
                if rendered != *text.value() {
                    *value = Value::from(rendered);
                }
            }
            Value::Array(values) => {
                for value in values.iter_mut() {
                    self.toml_value(value);
                }
            }
            Value::InlineTable(_) => {
                let mut item = Item::Value(std::mem::replace(value, Value::from("")));
                self.toml_item(&mut item);
                if let Item::Value(rendered) = item {
                    *value = rendered;
                }
            }
            _ => {}
        }
    }
}

fn merge_json(current: &mut serde_json::Value, incoming: serde_json::Value) {
    match (current, incoming) {
        (serde_json::Value::Object(current), serde_json::Value::Object(incoming)) => {
            for (key, value) in incoming {
                if let Some(existing) = current.get_mut(&key) {
                    merge_json(existing, value);
                } else {
                    current.insert(key, value);
                }
            }
        }
        (current, incoming) => *current = incoming,
    }
}

fn merge_toml(current: &mut Item, mut incoming: Item) {
    // Inline tables can only contain values, including nested tables.
    if current.is_value() {
        incoming.make_value();
    }
    match (current.as_table_like_mut(), incoming.as_table_like()) {
        (Some(current), Some(incoming)) => {
            for (key, value) in incoming.iter() {
                if let Some(existing) = current.get_mut(key) {
                    merge_toml(existing, value.clone());
                } else {
                    current.insert(key, value.clone());
                }
            }
        }
        _ => *current = incoming,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(paths: &RepositoryPaths, filename: &str, text: &str) -> String {
        String::from_utf8(paths.render(Path::new(filename), text.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn markdown_replaces_all_occurrences_only_in_managed_extensions() {
        let config = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        let paths = RepositoryPaths::new(config.path(), code.path()).unwrap();
        let config = config::canonical(config.path()).unwrap();
        let code = config::canonical(code.path()).unwrap();
        let source =
            "<AGENTENV_CONFIG_PATH> <AGENTENV_CODE_PATH> <AGENTENV_CONFIG_PATH> $HOME <OTHER>";
        assert_eq!(
            render(&paths, "instructions.md", source),
            format!(
                "{} {} {} $HOME <OTHER>",
                config.display(),
                code.display(),
                config.display()
            )
        );
        assert_eq!(render(&paths, "script.sh", source), source);
    }

    #[test]
    fn json_and_toml_escape_windows_and_unix_paths_in_keys_and_values() {
        let paths = RepositoryPaths {
            config: r#"C:\Users\A "quoted"\config"#.into(),
            code: "/tmp/é 'quote' \\ slash\nline".into(),
        };
        let json = render(
            &paths,
            "settings.json",
            r#"{"<AGENTENV_CONFIG_PATH>":{"both":["<AGENTENV_CODE_PATH>","<AGENTENV_CONFIG_PATH>:<AGENTENV_CODE_PATH>"]},"keep":"$HOME"}"#,
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value[&paths.config]["both"][0], paths.code);
        assert_eq!(
            value[&paths.config]["both"][1],
            format!("{}:{}", paths.config, paths.code)
        );
        assert_eq!(value["keep"], "$HOME");

        let toml = render(
            &paths, "config.toml",
            "# <AGENTENV_CODE_PATH>\n[projects.\"<AGENTENV_CONFIG_PATH>\"]\nvalue = '<AGENTENV_CODE_PATH>'\nitems = [\"<AGENTENV_CONFIG_PATH>\", { \"<AGENTENV_CODE_PATH>\" = \"<AGENTENV_CONFIG_PATH>\" }]\n",
        );
        let doc: DocumentMut = toml.parse().unwrap();
        assert_eq!(
            doc["projects"][paths.config.as_str()]["value"].as_str(),
            Some(paths.code.as_str())
        );
        let items = doc["projects"][paths.config.as_str()]["items"]
            .as_array()
            .unwrap();
        assert_eq!(items.get(0).unwrap().as_str(), Some(paths.config.as_str()));
        assert_eq!(
            items
                .get(1)
                .unwrap()
                .as_inline_table()
                .unwrap()
                .get(paths.code.as_str())
                .unwrap()
                .as_str(),
            Some(paths.config.as_str())
        );
        assert!(!toml.contains("<AGENTENV_"));
    }

    #[test]
    fn single_repository_merges_colliding_keys_and_tables() {
        let root = tempfile::tempdir().unwrap();
        let paths = RepositoryPaths::new(root.path(), root.path()).unwrap();
        assert_eq!(
            render(
                &paths,
                "AGENTS.md",
                "<AGENTENV_CONFIG_PATH> <AGENTENV_CODE_PATH>"
            ),
            format!("{} {}", paths.config, paths.config)
        );
        let json = render(
            &paths,
            "settings.json",
            r#"{"<AGENTENV_CONFIG_PATH>":{"a":1},"<AGENTENV_CODE_PATH>":{"b":2}}"#,
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value[&paths.config]["a"], 1);
        assert_eq!(value[&paths.config]["b"], 2);
        let toml = render(&paths, "config.toml",
            "[projects.\"<AGENTENV_CONFIG_PATH>\"]\na = 1\n[projects.\"<AGENTENV_CODE_PATH>\"]\nb = 2\n");
        let doc: DocumentMut = toml.parse().unwrap();
        assert_eq!(
            doc["projects"][paths.config.as_str()]["a"].as_integer(),
            Some(1)
        );
        assert_eq!(
            doc["projects"][paths.config.as_str()]["b"].as_integer(),
            Some(2)
        );
        assert_eq!(render(&paths, "config.toml", &toml), toml);
        let mixed = render(
            &paths,
            "config.toml",
            "projects.\"<AGENTENV_CONFIG_PATH>\" = { nested = { a = 1 } }\n[projects.\"<AGENTENV_CODE_PATH>\".nested]\nb = 2\n",
        );
        let doc: DocumentMut = mixed.parse().unwrap();
        assert_eq!(
            doc["projects"][paths.config.as_str()]["nested"]["a"].as_integer(),
            Some(1)
        );
        assert_eq!(
            doc["projects"][paths.config.as_str()]["nested"]["b"].as_integer(),
            Some(2)
        );
    }

    #[cfg(unix)]
    #[test]
    fn repository_paths_resolve_symlinks() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("actual");
        let link = directory.path().join("link");
        std::fs::create_dir(&root).unwrap();
        std::os::unix::fs::symlink(&root, &link).unwrap();
        let paths = RepositoryPaths::new(&link, &root).unwrap();
        assert_eq!(paths.config, paths.code);
        assert_eq!(
            paths.code,
            config::canonical(&root).unwrap().to_str().unwrap()
        );
    }

    #[test]
    fn toml_comments_and_paths_with_literal_tokens_are_rendered_once() {
        let paths = RepositoryPaths {
            config: "/a/<AGENTENV_CODE_PATH>".into(),
            code: "/b/<AGENTENV_CONFIG_PATH>".into(),
        };
        let text = render(&paths, "config.toml",
            "# <AGENTENV_CONFIG_PATH> <AGENTENV_CODE_PATH>\n[projects.\"<AGENTENV_CONFIG_PATH>\"]\nvalue = \"<AGENTENV_CODE_PATH>\"\n");
        assert!(text.contains("# /a/<AGENTENV_CODE_PATH> /b/<AGENTENV_CONFIG_PATH>"));
        let doc: DocumentMut = text.parse().unwrap();
        assert_eq!(
            doc["projects"][paths.config.as_str()]["value"].as_str(),
            Some(paths.code.as_str())
        );
    }

    #[test]
    fn replacement_does_not_expand_tokens_inside_a_path() {
        let paths = RepositoryPaths {
            config: "/a/<AGENTENV_CODE_PATH>".into(),
            code: "/b".into(),
        };
        assert_eq!(
            render(
                &paths,
                "AGENTS.md",
                "<AGENTENV_CONFIG_PATH> <AGENTENV_CODE_PATH>"
            ),
            "/a/<AGENTENV_CODE_PATH> /b"
        );
    }
}
