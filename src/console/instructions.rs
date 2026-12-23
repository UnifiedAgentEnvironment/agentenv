use super::agent_settings::AgentFileEdit;
use super::text_editor::{render_text_panel, TextEditor};
use crate::{err, Result};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{layout::Rect, Frame};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

struct Draft {
    path: PathBuf,
    original: Option<String>,
    text: String,
    offset: usize,
}

impl Draft {
    fn changed(&self) -> bool {
        self.original.as_deref().unwrap_or_default() != self.text
    }
}

/// Shared instructions for the global scope and each configured project path.
pub(super) struct Instructions {
    root: PathBuf,
    drafts: BTreeMap<String, Draft>,
    editor: Option<(String, TextEditor)>,
}

impl Instructions {
    pub fn load(root: &Path) -> Result<Self> {
        let mut instructions = Self {
            root: root.to_path_buf(),
            drafts: BTreeMap::new(),
            editor: None,
        };
        instructions.ensure(".")?;
        Ok(instructions)
    }

    pub fn ensure(&mut self, scope: &str) -> Result<()> {
        if self.drafts.contains_key(scope) {
            return Ok(());
        }
        let relative = Path::new(scope);
        if scope != "."
            && (scope.is_empty()
                || scope.chars().any(char::is_control)
                || !relative
                    .components()
                    .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
                || !relative
                    .components()
                    .any(|part| matches!(part, Component::Normal(_))))
        {
            return Err(err(
                14,
                "Instruction scope must be a relative project path.",
            ));
        }
        let path = if scope == "." {
            self.root.join(".agentenv/agents/AGENTS.md")
        } else {
            self.root
                .join(".agentenv/agents/paths")
                .join(relative)
                .join("AGENTS.md")
        };
        crate::workspace::validate_parent(&path, &self.root)?;
        let original = crate::workspace::read_copy(&path)?
            .map(|bytes| {
                String::from_utf8(bytes)
                    .map_err(|error| err(14, format!("{}: {error}", path.display())))
            })
            .transpose()?;
        let text = original.clone().unwrap_or_default();
        self.drafts.insert(
            scope.to_owned(),
            Draft {
                path,
                original,
                text,
                offset: 0,
            },
        );
        Ok(())
    }

    pub fn start(&mut self, scope: &str) -> Result<()> {
        self.ensure(scope)?;
        let draft = &self.drafts[scope];
        self.editor = Some((scope.to_owned(), TextEditor::new_wrapped(&draft.text)));
        Ok(())
    }

    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }

    pub fn finish_edit(&mut self) {
        if let Some((scope, editor)) = self.editor.take() {
            if let Some(draft) = self.drafts.get_mut(&scope) {
                draft.text = editor.text();
                draft.offset = 0;
            }
        }
    }

    pub fn key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.finish_edit();
        } else if let Some((_, editor)) = &mut self.editor {
            editor.key(key);
        }
    }

    pub fn paste(&mut self, text: &str) {
        if let Some((_, editor)) = &mut self.editor {
            editor.paste(text);
        }
    }

    pub fn scroll(&mut self, scope: &str, key: KeyEvent) {
        if !key.modifiers.contains(KeyModifiers::SHIFT) {
            return;
        }
        if let Some(draft) = self.drafts.get_mut(scope) {
            match key.code {
                KeyCode::Up => draft.offset = draft.offset.saturating_sub(1),
                KeyCode::Down => draft.offset = draft.offset.saturating_add(1),
                _ => {}
            }
        }
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, area: Rect, scope: &str) {
        if let Some(draft) = self.drafts.get_mut(scope) {
            let editor = self
                .editor
                .as_mut()
                .and_then(|(editing_scope, editor)| (editing_scope == scope).then_some(editor));
            render_text_panel(
                frame,
                area,
                "AGENTS.md",
                &draft.text,
                &mut draft.offset,
                editor,
            );
        }
    }

    pub fn changed(&self) -> bool {
        self.drafts.values().any(Draft::changed)
            || self
                .editor
                .as_ref()
                .is_some_and(|(scope, editor)| editor.text() != self.drafts[scope].text)
    }

    pub fn edits(&self, scopes: &[String]) -> Vec<AgentFileEdit> {
        self.drafts
            .iter()
            .filter(|(scope, draft)| scopes.contains(scope) && draft.changed())
            .map(|(_, draft)| AgentFileEdit {
                path: draft.path.clone(),
                original: draft.original.clone(),
                text: draft.text.clone(),
            })
            .collect()
    }

    /// Keep a draft with its scope when the directory is changed. Existing
    /// destination templates are preserved, and the old file is left intact.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<()> {
        if old.is_empty() || old == new {
            return Ok(());
        }
        self.ensure(old)?;
        self.ensure(new)?;
        let source = &self.drafts[old];
        let destination = &self.drafts[new];
        if destination.original.is_some() && source.changed() && destination.text != source.text {
            return Err(err(14, "The destination already has instructions. Save or review the current draft before changing the path."));
        }
        if destination.original.is_none() {
            let text = source.text.clone();
            self.drafts.get_mut(new).expect("loaded destination").text = text;
        }
        self.drafts.remove(old);
        Ok(())
    }

    pub fn discard_scope(&mut self, scope: &str) {
        if scope != "." {
            self.drafts.remove(scope);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn edits_are_scoped_and_remain_in_memory_until_saved() {
        let temp = tempfile::tempdir().unwrap();
        let root = crate::config::canonical(temp.path()).unwrap();
        let global = root.join(".agentenv/agents/AGENTS.md");
        let scoped = root.join(".agentenv/agents/paths/frontend/AGENTS.md");
        fs::create_dir_all(scoped.parent().unwrap()).unwrap();
        fs::write(&global, "Global rules\n").unwrap();
        fs::write(&scoped, "Frontend rules\n").unwrap();

        let mut instructions = Instructions::load(&root).unwrap();
        instructions.start(".").unwrap();
        instructions.paste("Shared: ");
        assert!(instructions.changed());
        instructions.finish_edit();
        instructions.start("frontend").unwrap();
        instructions.paste("Scoped: ");
        instructions.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        let edits = instructions.edits(&[".".into(), "frontend".into()]);
        assert_eq!(edits.len(), 2);
        assert!(edits
            .iter()
            .any(|edit| edit.path == global && edit.text == "Shared: Global rules\n"));
        assert!(edits
            .iter()
            .any(|edit| edit.path == scoped && edit.text == "Scoped: Frontend rules\n"));
        assert_eq!(fs::read_to_string(global).unwrap(), "Global rules\n");
        assert_eq!(fs::read_to_string(scoped).unwrap(), "Frontend rules\n");
        instructions.discard_scope("frontend");
        assert_eq!(instructions.edits(&[".".into()]).len(), 1);
    }

    #[test]
    fn rename_keeps_drafts_and_preserves_existing_destinations() {
        let temp = tempfile::tempdir().unwrap();
        let root = crate::config::canonical(temp.path()).unwrap();
        let old = root.join(".agentenv/agents/paths/old/AGENTS.md");
        let occupied = root.join(".agentenv/agents/paths/occupied/AGENTS.md");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::create_dir_all(occupied.parent().unwrap()).unwrap();
        fs::write(&old, "Old rules\n").unwrap();
        fs::write(&occupied, "Other rules\n").unwrap();

        let mut instructions = Instructions::load(&root).unwrap();
        instructions.start("old").unwrap();
        instructions.paste("Edited: ");
        instructions.finish_edit();
        assert!(instructions.rename("old", "occupied").is_err());
        instructions.rename("old", "new").unwrap();
        let edits = instructions.edits(&[".".into(), "new".into()]);
        assert_eq!(edits.len(), 1);
        assert_eq!(
            edits[0].path,
            root.join(".agentenv/agents/paths/new/AGENTS.md")
        );
        assert_eq!(edits[0].text, "Edited: Old rules\n");
        assert_eq!(fs::read_to_string(old).unwrap(), "Old rules\n");
        assert_eq!(fs::read_to_string(occupied).unwrap(), "Other rules\n");
    }

    #[test]
    fn rejects_unsafe_scopes() {
        let temp = tempfile::tempdir().unwrap();
        let mut instructions = Instructions::load(temp.path()).unwrap();
        for scope in ["", "./", "../outside", "a/../outside", "/absolute", "a\nb"] {
            assert!(instructions.ensure(scope).is_err(), "{scope}");
        }
        assert!(instructions.ensure("nested/path").is_ok());
        assert!(instructions.ensure("./other/path").is_ok());
    }
}
