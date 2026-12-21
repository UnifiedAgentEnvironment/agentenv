use crate::config::{canonical, safe_relative, API_VERSION};
use crate::profiles::{
    agent_filenames, validate_catalog, validate_native_settings, validate_profile, Activation,
    CatalogFile, ProfileAgentFiles, ProfileDeclaration, ProfileFile,
};
use crate::{err, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

const AGENTS: [&str; 2] = ["codex", "claude-code"];

pub(super) struct ProfileDraft {
    pub file: ProfileFile,
    pub agents: BTreeMap<String, ProfileAgentFiles>,
    pub instructions: Option<String>,
    original_id: Option<String>,
}

pub(super) struct MarketplaceDraft {
    root: PathBuf,
    pub catalog: CatalogFile,
    pub profiles: Vec<ProfileDraft>,
    originals: BTreeMap<PathBuf, Option<Vec<u8>>>,
    yaml_baselines: BTreeMap<PathBuf, String>,
}

fn yaml<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_yaml::to_string(value).map_err(|e| err(11, e.to_string()))
}

// Check every existing component, including directories of files not yet created.
fn checked(root: &Path, relative: &Path) -> Result<PathBuf> {
    let value = relative
        .to_str()
        .ok_or_else(|| err(11, "Path must be UTF-8"))?;
    safe_relative(value, "Marketplace path")?;
    let mut path = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return Err(err(
                11,
                "Marketplace path must contain only normal components",
            ));
        };
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(err(
                    11,
                    format!("{} must not be a symbolic link", path.display()),
                ))
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(err(11, format!("Cannot inspect {}: {e}", path.display()))),
        }
    }
    Ok(path)
}

fn read_file(root: &Path, relative: &Path) -> Result<Option<Vec<u8>>> {
    let path = checked(root, relative)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => fs::read(&path)
            .map(Some)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display()))),
        Ok(_) => Err(err(
            11,
            format!("{} must be a regular file", path.display()),
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(11, format!("Cannot inspect {}: {e}", path.display()))),
    }
}

impl MarketplaceDraft {
    pub fn catalog_directory(&self) -> PathBuf {
        self.root.join(".agentenv")
    }

    pub fn load(root: &Path) -> Result<Self> {
        let root = canonical(root)?;
        if !root.is_dir() {
            return Err(err(
                2,
                format!("Marketplace {} is not a directory", root.display()),
            ));
        }
        let catalog_path = Path::new(".agentenv/marketplace.yaml");
        let bytes = read_file(&root, catalog_path)?
            .ok_or_else(|| err(11, format!("Missing {}", root.join(catalog_path).display())))?;
        let catalog: CatalogFile = serde_yaml::from_slice(&bytes)
            .map_err(|e| err(11, format!("Invalid {}: {e}", catalog_path.display())))?;
        validate_catalog(&catalog, catalog_path)?;
        for agent in AGENTS {
            let (instructions, settings) = agent_filenames(agent).expect("supported agent");
            for name in [instructions, settings] {
                let path = Path::new(".agentenv/agents").join(agent).join(name);
                if read_file(&root, &path)?.is_some() {
                    return Err(err(
                        11,
                        format!(
                            "Move legacy {} into profile agent directories",
                            path.display()
                        ),
                    ));
                }
            }
        }
        let mut draft = Self {
            root,
            catalog,
            profiles: Vec::new(),
            originals: BTreeMap::new(),
            yaml_baselines: BTreeMap::new(),
        };
        draft
            .originals
            .insert(catalog_path.to_path_buf(), Some(bytes));
        draft
            .yaml_baselines
            .insert(catalog_path.to_path_buf(), yaml(&draft.catalog)?);
        for declaration in &draft.catalog.profiles.clone() {
            let (id, path) = declaration.parts();
            let profile = draft.load_profile(&path, &id, false)?;
            validate_profile(&profile.file, &id, &path)?;
            draft.profiles.push(profile);
        }
        Ok(draft)
    }

    fn load_profile(&mut self, path: &Path, id: &str, allow_new: bool) -> Result<ProfileDraft> {
        let relative = Path::new(".agentenv").join(path);
        let bytes = read_file(&self.root, &relative)?;
        let file: ProfileFile = match &bytes {
            Some(bytes) => serde_yaml::from_slice(bytes)
                .map_err(|e| err(11, format!("Invalid {}: {e}", relative.display())))?,
            None if allow_new => ProfileFile {
                api_version: API_VERSION.into(),
                id: id.into(),
                name: id.into(),
                category: None,
                tags: None,
                description: String::new(),
                activation: Activation::Optional,
                ai_hooks: Vec::new(),
                git_hooks: Vec::new(),
                command_rules: Vec::new(),
                assets: Vec::new(),
            },
            None => return Err(err(11, format!("Missing {}", relative.display()))),
        };
        if bytes.is_some() {
            self.yaml_baselines.insert(relative.clone(), yaml(&file)?);
        }
        let original_id = bytes.as_ref().map(|_| file.id.clone());
        self.originals.insert(relative, bytes);
        let parent = Path::new(".agentenv")
            .join(path)
            .parent()
            .ok_or_else(|| err(11, "Profile path needs a parent"))?
            .to_path_buf();
        if read_file(&self.root, &parent.join("AGENTS.md"))?.is_some() {
            return Err(err(
                11,
                format!(
                    "Move legacy {} to agents/<agent-id>/",
                    parent.join("AGENTS.md").display()
                ),
            ));
        }
        let shared_path = parent.join("instructions.md");
        let shared_bytes = read_file(&self.root, &shared_path)?;
        let shared_instructions = shared_bytes
            .as_ref()
            .map(|bytes| {
                String::from_utf8(bytes.clone())
                    .map_err(|error| err(11, format!("Invalid {}: {error}", shared_path.display())))
            })
            .transpose()?;
        self.originals.insert(shared_path, shared_bytes);
        let mut agents = BTreeMap::new();
        for agent in AGENTS {
            let (instructions, settings) = agent_filenames(agent).expect("supported agent");
            let mut files = ProfileAgentFiles::default();
            for (name, value) in [
                (instructions, &mut files.instructions),
                (settings, &mut files.settings),
            ] {
                let relative = parent.join("agents").join(agent).join(name);
                let bytes = read_file(&self.root, &relative)?;
                if name == instructions && bytes.is_some() {
                    return Err(err(
                        11,
                        format!(
                            "Move legacy {} to shared instructions.md",
                            relative.display()
                        ),
                    ));
                }
                *value = bytes
                    .as_ref()
                    .map(|b| {
                        String::from_utf8(b.clone())
                            .map_err(|e| err(11, format!("Invalid {}: {e}", relative.display())))
                    })
                    .transpose()?;
                self.originals.insert(relative, bytes);
            }
            if files.instructions.is_some() || files.settings.is_some() {
                agents.insert(agent.into(), files);
            }
        }
        Ok(ProfileDraft {
            file,
            agents,
            instructions: shared_instructions,
            original_id,
        })
    }

    pub fn add_profile(&mut self, id: &str) -> Result<()> {
        if !crate::config::valid_identifier(id)
            || self.catalog.profiles.iter().any(|d| d.parts().0 == id)
        {
            return Err(err(11, "Profile ID must be valid and unique"));
        }
        let declaration = ProfileDeclaration::Id(id.into());
        let (_, path) = declaration.parts();
        let mut profile = self.load_profile(&path, id, true)?;
        profile.original_id = None;
        self.catalog.profiles.push(declaration);
        self.profiles.push(profile);
        Ok(())
    }

    pub fn remove_profile(&mut self, index: usize) {
        self.catalog.profiles.remove(index);
        self.profiles.remove(index);
    }

    pub fn move_profile(&mut self, index: usize, next: usize) {
        self.catalog.profiles.swap(index, next);
        self.profiles.swap(index, next);
    }

    pub fn rename_profile(&mut self, index: usize, id: String) {
        let (_, path) = self.catalog.profiles[index].parts();
        // Keep the existing location when a shorthand declaration changes ID.
        self.catalog.profiles[index] = ProfileDeclaration::File {
            id: id.clone(),
            path,
        };
        self.profiles[index].file.id = id;
    }

    pub fn change_path(&mut self, index: usize, directory: &str) -> Result<()> {
        let portable = directory.replace('\\', "/");
        if portable.contains(':') {
            return Err(err(11, "Profile directory must be relative"));
        }
        let dir = if portable == "." {
            if !self.profiles[index].agents.is_empty() {
                return Err(err(11, "Profiles with agents need a subdirectory"));
            }
            PathBuf::new()
        } else {
            safe_relative(&portable, "Profile directory")?
        };
        if self.catalog.profiles[index].parts().1.parent() == Some(dir.as_path()) {
            return Ok(());
        }
        let path = dir.join("profile.yaml");
        if self
            .catalog
            .profiles
            .iter()
            .enumerate()
            .any(|(i, d)| i != index && d.parts().1.parent() == Some(dir.as_path()))
        {
            return Err(err(11, "Another profile already uses this directory"));
        }
        if self.catalog.profiles[index].parts().1 == path {
            return Ok(());
        }
        checked(&self.root, &Path::new(".agentenv").join(&path))?;
        let id = self.profiles[index].file.id.clone();
        let existing = read_file(&self.root, &Path::new(".agentenv").join(&path))?.is_some();
        let mut profile = self.load_profile(&path, &id, true)?;
        if !existing && !profile.agents.is_empty() {
            return Err(err(
                11,
                "The destination already contains agent files. Choose another profile directory.",
            ));
        }
        if !existing {
            // Copy the current draft to the new location without moving the old files.
            profile.file = self.profiles[index].file.clone();
            profile.agents = self.profiles[index].agents.clone();
            profile.instructions = self.profiles[index].instructions.clone();
        }
        profile.original_id = self.profiles[index].original_id.clone();
        self.catalog.profiles[index] = ProfileDeclaration::File {
            id: profile.file.id.clone(),
            path,
        };
        self.profiles[index] = profile;
        Ok(())
    }

    pub fn id_warnings(&self) -> bool {
        let catalog_path = Path::new(".agentenv/marketplace.yaml");
        let catalog_changed = self
            .yaml_baselines
            .get(catalog_path)
            .and_then(|s| serde_yaml::from_str::<CatalogFile>(s).ok())
            .is_some_and(|c| c.id != self.catalog.id);
        catalog_changed
            || self.profiles.iter().any(|profile| {
                profile
                    .original_id
                    .as_ref()
                    .is_some_and(|id| id != &profile.file.id)
            })
    }

    fn planned(&self) -> Result<BTreeMap<PathBuf, Option<Vec<u8>>>> {
        let catalog_path = PathBuf::from(".agentenv/marketplace.yaml");
        validate_catalog(&self.catalog, &catalog_path)?;
        // Legacy Marketplace-wide files cannot be edited or silently ignored.
        for agent in AGENTS {
            let (_, settings) = agent_filenames(agent).expect("supported agent");
            for name in [settings, agent_filenames(agent).expect("supported agent").0] {
                let path = Path::new(".agentenv/agents").join(agent).join(name);
                if read_file(&self.root, &path)?.is_some() {
                    return Err(err(
                        11,
                        format!(
                            "Move legacy {} into profile agent directories",
                            path.display()
                        ),
                    ));
                }
            }
        }
        let mut writes = BTreeMap::new();
        let catalog_yaml = yaml(&self.catalog)?;
        if self.yaml_baselines.get(&catalog_path) != Some(&catalog_yaml) {
            writes.insert(catalog_path, Some(catalog_yaml.into_bytes()));
        }
        for (declaration, profile) in self.catalog.profiles.iter().zip(&self.profiles) {
            let (id, path) = declaration.parts();
            if path
                .parent()
                .is_some_and(|parent| parent.as_os_str().is_empty())
                && !profile.agents.is_empty()
            {
                return Err(err(11, "Profiles with agents need a subdirectory"));
            }
            let relative = Path::new(".agentenv").join(&path);
            checked(&self.root, &relative)?;
            validate_profile(&profile.file, &id, &relative)?;
            let parent = relative
                .parent()
                .ok_or_else(|| err(11, "Profile needs a directory"))?;
            let mut assets = BTreeSet::new();
            for asset in &profile.file.assets {
                let relative_asset = safe_relative(asset, "Profile asset")?;
                if !assets.insert(relative_asset.clone()) {
                    return Err(err(11, format!("Duplicate profile asset {asset}")));
                }
                let asset_path = parent.join(relative_asset);
                let bytes = read_file(&self.root, &asset_path)?
                    .ok_or_else(|| err(11, format!("Missing asset {}", asset_path.display())))?;
                if bytes.len() > 8 * 1024 * 1024 {
                    return Err(err(
                        11,
                        format!("Asset {} exceeds 8 MiB", asset_path.display()),
                    ));
                }
            }
            let shared_path = parent.join("instructions.md");
            let shared = profile
                .instructions
                .as_ref()
                .map(|text| text.as_bytes().to_vec());
            if self.originals.get(&shared_path) != Some(&shared) {
                writes.insert(shared_path, shared);
            }
            let text = yaml(&profile.file)?;
            if self.yaml_baselines.get(&relative) != Some(&text) {
                writes.insert(relative.clone(), Some(text.into_bytes()));
            }
            for agent in AGENTS {
                let (instructions, settings) = agent_filenames(agent).expect("supported agent");
                let files = profile.agents.get(agent);
                if files.and_then(|f| f.instructions.as_ref()).is_some() {
                    return Err(err(
                        11,
                        "Move agent-specific instructions to shared instructions.md",
                    ));
                }
                if let Some(text) = files.and_then(|f| f.settings.as_deref()) {
                    validate_native_settings(agent, text).map_err(|e| {
                        err(
                            11,
                            format!(
                                "Invalid {}: {e}",
                                parent.join("agents").join(agent).join(settings).display()
                            ),
                        )
                    })?;
                }
                for (name, value) in [
                    (instructions, files.and_then(|f| f.instructions.as_ref())),
                    (settings, files.and_then(|f| f.settings.as_ref())),
                ] {
                    let path = parent.join("agents").join(agent).join(name);
                    let value = value.map(|s| s.as_bytes().to_vec());
                    if self.originals.get(&path) != Some(&value) {
                        writes.insert(path, value);
                    }
                }
            }
        }
        Ok(writes)
    }

    pub fn save(&self) -> Result<()> {
        let writes = self.planned()?;
        // Check the catalog as well, so an external edit cannot invalidate the draft.
        for path in writes.keys().chain(
            std::iter::once(Path::new(".agentenv/marketplace.yaml").to_path_buf())
                .collect::<Vec<_>>()
                .iter(),
        ) {
            let actual = read_file(&self.root, path)?;
            if self.originals.get(path) != Some(&actual) {
                return Err(err(
                    11,
                    format!(
                        "{} changed outside the editor. Reopen the Marketplace before saving.",
                        path.display()
                    ),
                ));
            }
        }
        let mut applied: Vec<PathBuf> = Vec::new();
        for (relative, bytes) in writes {
            let result = write_file(&self.root, &relative, bytes.as_deref());
            if let Err(error) = result {
                let mut failures = Vec::new();
                for previous in applied.iter().rev() {
                    if let Err(rollback) = write_file(
                        &self.root,
                        previous,
                        self.originals.get(previous).and_then(|b| b.as_deref()),
                    ) {
                        failures.push(rollback.message);
                    }
                }
                return Err(if failures.is_empty() {
                    error
                } else {
                    err(
                        11,
                        format!(
                            "{}; rollback failed: {}",
                            error.message,
                            failures.join("; ")
                        ),
                    )
                });
            }
            applied.push(relative);
        }
        Ok(())
    }

    pub fn save_and_reload(&mut self) -> Result<()> {
        self.save()?;
        *self = Self::load(&self.root)?;
        Ok(())
    }
}

fn write_file(root: &Path, relative: &Path, bytes: Option<&[u8]>) -> Result<()> {
    let path = checked(root, relative)?;
    let Some(bytes) = bytes else {
        return match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(err(11, format!("Cannot remove {}: {e}", path.display()))),
        };
    };
    let parent = path
        .parent()
        .ok_or_else(|| err(11, "File needs a parent"))?;
    fs::create_dir_all(parent)
        .map_err(|e| err(11, format!("Cannot create {}: {e}", parent.display())))?;
    checked(root, relative)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| err(11, format!("Cannot stage {}: {e}", path.display())))?;
    temp.write_all(bytes)
        .map_err(|e| err(11, format!("Cannot write {}: {e}", path.display())))?;
    if let Ok(meta) = fs::metadata(&path) {
        temp.as_file()
            .set_permissions(meta.permissions())
            .map_err(|e| {
                err(
                    11,
                    format!("Cannot preserve permissions for {}: {e}", path.display()),
                )
            })?;
    }
    temp.persist(&path)
        .map_err(|e| err(11, format!("Cannot save {}: {}", path.display(), e.error)))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join(".agentenv");
        fs::create_dir_all(base.join("profiles/one/agents/codex")).unwrap();
        fs::write(
            base.join("marketplace.yaml"),
            "# catalog comment\napiVersion: uae@v2\nid: market\nname: Market\nprofiles: [one]\n",
        )
        .unwrap();
        fs::write(
            base.join("profiles/one/profile.yaml"),
            "# profile comment\napiVersion: uae@v2\nid: one\nname: One\nactivation: optional\n",
        )
        .unwrap();
        fs::write(
            base.join("profiles/one/instructions.md"),
            "Shared instructions\n",
        )
        .unwrap();
        fs::write(
            base.join("profiles/one/agents/codex/config.toml"),
            "model = 'example'\n",
        )
        .unwrap();
        fs::write(base.join("profiles/one/agents/codex/extra.txt"), "keep").unwrap();
        root
    }

    #[test]
    fn unchanged_and_discarded_drafts_preserve_bytes() {
        let root = fixture();
        let path = root.path().join(".agentenv/marketplace.yaml");
        let before = fs::read(&path).unwrap();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        assert!(draft.planned().unwrap().is_empty());
        draft.catalog.name = "Changed".into();
        drop(draft);
        assert_eq!(fs::read(path).unwrap(), before);
    }

    #[test]
    fn saving_keeps_the_draft_open_for_further_changes() {
        let root = fixture();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.catalog.name = "First".into();
        draft.save_and_reload().unwrap();
        assert!(draft.planned().unwrap().is_empty());
        draft.catalog.name = "Second".into();
        draft.save_and_reload().unwrap();
        assert_eq!(
            MarketplaceDraft::load(root.path()).unwrap().catalog.name,
            "Second"
        );
    }

    #[test]
    fn edits_round_trip_and_removed_declarations_keep_files() {
        let root = fixture();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.add_profile("two").unwrap();
        draft.move_profile(1, 0);
        draft.rename_profile(1, "renamed".into());
        assert!(draft.id_warnings());
        draft.profiles[1].agents.remove("codex");
        draft.save().unwrap();
        let base = root.path().join(".agentenv/profiles/one");
        assert!(!base.join("agents/codex/AGENTS.md").exists());
        assert!(!base.join("agents/codex/config.toml").exists());
        assert_eq!(
            fs::read(base.join("agents/codex/extra.txt")).unwrap(),
            b"keep"
        );
        let mut reopened = MarketplaceDraft::load(root.path()).unwrap();
        assert_eq!(reopened.catalog.profiles[0].parts().0, "two");
        assert_eq!(reopened.catalog.profiles[1].parts().0, "renamed");
        assert_eq!(reopened.profiles[1].file.id, "renamed");
        reopened.remove_profile(1);
        reopened.save().unwrap();
        assert!(base.join("profile.yaml").exists());
    }

    #[test]
    fn invalid_native_settings_rules_and_paths_do_not_write() {
        let root = fixture();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.catalog.name = "Changed".into();
        draft.profiles[0].agents.get_mut("codex").unwrap().settings = Some("[broken".into());
        assert!(draft.save().is_err());
        assert!(draft.change_path(0, "../outside").is_err());
        draft.profiles[0].agents.get_mut("codex").unwrap().settings = Some("model = 'ok'".into());
        draft.profiles[0].agents.insert(
            "claude-code".into(),
            ProfileAgentFiles {
                instructions: None,
                settings: Some("[]".into()),
            },
        );
        assert!(draft.save().is_err());
        draft.profiles[0].agents.remove("claude-code");
        draft.profiles[0]
            .file
            .command_rules
            .push(crate::command_rules::CommandRule {
                command: "git; bad".into(),
                decision: crate::command_rules::Decision::Allow,
                agents: None,
                justification: None,
            });
        assert!(draft.save().is_err());
        assert!(
            fs::read_to_string(root.path().join(".agentenv/marketplace.yaml"))
                .unwrap()
                .contains("# catalog comment")
        );
    }

    #[test]
    fn conflict_is_detected_before_any_write() {
        let root = fixture();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.catalog.name = "Changed".into();
        draft.profiles[0].file.name = "Changed profile".into();
        let profile = root.path().join(".agentenv/profiles/one/profile.yaml");
        fs::write(&profile, "external edit").unwrap();
        assert!(draft
            .save()
            .unwrap_err()
            .message
            .contains("changed outside"));
        assert_eq!(fs::read_to_string(profile).unwrap(), "external edit");
        assert!(
            fs::read_to_string(root.path().join(".agentenv/marketplace.yaml"))
                .unwrap()
                .contains("# catalog comment")
        );
    }

    #[test]
    fn changing_path_copies_draft_without_deleting_old_files() {
        let root = fixture();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.change_path(0, "custom/location").unwrap();
        draft.save().unwrap();
        assert!(root
            .path()
            .join(".agentenv/profiles/one/profile.yaml")
            .exists());
        assert!(root
            .path()
            .join(".agentenv/custom/location/instructions.md")
            .exists());
        assert_eq!(
            MarketplaceDraft::load(root.path()).unwrap().profiles[0]
                .file
                .id,
            "one"
        );
    }

    #[test]
    fn root_directory_is_available_for_profiles_without_agents() {
        let root = fixture();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        assert!(draft.change_path(0, ".").is_err());
        draft.profiles[0].agents.clear();
        draft.change_path(0, ".").unwrap();
        draft.save().unwrap();
        assert!(root.path().join(".agentenv/profile.yaml").is_file());
        let mut reopened = MarketplaceDraft::load(root.path()).unwrap();
        assert!(reopened.profiles[0].agents.is_empty());
        reopened.change_path(0, "profiles/new").unwrap();
        reopened.save().unwrap();
        assert_eq!(
            MarketplaceDraft::load(root.path()).unwrap().profiles[0]
                .file
                .id,
            "one"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_directories_are_rejected() {
        use std::os::unix::fs::symlink;
        let root = fixture();
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), root.path().join(".agentenv/link")).unwrap();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        assert!(draft.change_path(0, "link/new").is_err());
        assert!(!outside.path().join("new").exists());
    }
    #[test]
    fn saved_profiles_are_discoverable_without_touching_project_configuration() {
        use crate::command_rules::{CommandRule, Decision};
        use crate::profiles::{AiHook, GitHook};
        let root = fixture();
        let market = root.path().join("market");
        fs::create_dir(&market).unwrap();
        fs::rename(root.path().join(".agentenv"), market.join(".agentenv")).unwrap();
        let project = root.path().join("project");
        fs::create_dir_all(project.join(".agentenv")).unwrap();
        let manifest = "apiVersion: uae@v2\nid: demo\nname: Demo\nprojectLayout: single\nagents: [codex, claude-code]\nmarketplaces:\n  - {type: local, source: ../market, agentenv: true, plugins: false}\nproject:\n  specification: {type: openspec, path: openspec}\n  profiles: [{id: one@market}]\n  paths: []\n";
        let project_file = project.join(".agentenv/project.yaml");
        fs::write(&project_file, manifest).unwrap();
        let mut draft = MarketplaceDraft::load(&market).unwrap();
        let file = &mut draft.profiles[0].file;
        file.ai_hooks.push(AiHook {
            id: "context".into(),
            event: "SessionStart".into(),
            command: "echo context".into(),
            command_windows: None,
            matcher: None,
            agents: vec!["codex".into()],
        });
        file.git_hooks.push(GitHook {
            id: "check".into(),
            event: "pre-commit".into(),
            command: "echo check".into(),
            command_windows: None,
        });
        file.command_rules.push(CommandRule {
            command: "git status".into(),
            decision: Decision::Ask,
            agents: None,
            justification: None,
        });
        draft.profiles[0].instructions = Some("Shared instructions".into());
        draft.profiles[0].agents.insert(
            "claude-code".into(),
            ProfileAgentFiles {
                instructions: None,
                settings: Some(r#"{"model":"example"}"#.into()),
            },
        );
        draft.save().unwrap();
        assert_eq!(fs::read_to_string(project_file).unwrap(), manifest);
        let config = crate::config::load(&project).unwrap();
        let profiles = crate::profiles::catalog(&config).unwrap();
        assert_eq!(
            crate::profiles::active(&config).unwrap()[0].profile.id,
            "one"
        );
        assert_eq!(profiles[0].ai_hooks[0].id, "context");
        assert_eq!(profiles[0].git_hooks[0].event, "pre-commit");
        assert_eq!(profiles[0].command_rules[0].decision, Decision::Ask);
        assert_eq!(
            profiles[0].instructions.as_deref(),
            Some("Shared instructions")
        );
    }

    #[test]
    fn duplicate_ids_and_external_agent_edits_are_rejected() {
        let root = fixture();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.add_profile("two").unwrap();
        draft.rename_profile(1, "one".into());
        assert!(draft.save().is_err());
        draft.rename_profile(1, "two".into());
        draft.profiles[0].agents.get_mut("codex").unwrap().settings =
            Some("model = 'changed'".into());
        let settings = root
            .path()
            .join(".agentenv/profiles/one/agents/codex/config.toml");
        fs::write(&settings, "model = 'external'").unwrap();
        assert!(draft
            .save()
            .unwrap_err()
            .message
            .contains("changed outside"));
        assert_eq!(fs::read_to_string(settings).unwrap(), "model = 'external'");
        assert!(!root.path().join(".agentenv/profiles/two").exists());
    }
    #[test]
    fn changing_an_existing_profile_path_warns_if_its_id_changes() {
        let root = fixture();
        let other = root.path().join(".agentenv/profiles/other");
        fs::create_dir_all(&other).unwrap();
        fs::write(
            other.join("profile.yaml"),
            "apiVersion: uae@v2\nid: other\nname: Other\nactivation: optional\n",
        )
        .unwrap();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.change_path(0, "profiles/other").unwrap();
        assert!(draft.id_warnings());
        draft.save().unwrap();
        assert!(root
            .path()
            .join(".agentenv/profiles/one/profile.yaml")
            .exists());
    }

    #[test]
    fn selecting_the_same_directory_preserves_an_explicit_file_path() {
        let root = fixture();
        let base = root.path().join(".agentenv");
        fs::rename(
            base.join("profiles/one/profile.yaml"),
            base.join("profiles/one/custom.yaml"),
        )
        .unwrap();
        fs::write(
            base.join("marketplace.yaml"),
            "apiVersion: uae@v2\nid: market\nprofiles: [{id: one, path: profiles/one/custom.yaml}]\n",
        ).unwrap();
        let mut draft = MarketplaceDraft::load(root.path()).unwrap();
        draft.change_path(0, "profiles/one").unwrap();
        assert!(draft.planned().unwrap().is_empty());
    }
}
