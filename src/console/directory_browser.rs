use crate::config;
use crossterm::event::KeyCode;
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn portable_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn bounded_directory(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = config::canonical(root).ok()?;
    let path = config::canonical(path).ok()?;
    path.strip_prefix(root).ok().map(Path::to_path_buf)
}

pub(super) fn directories(
    current: &Path,
    root: Option<&Path>,
    follow_symlinks: bool,
) -> io::Result<Vec<PathBuf>> {
    let root = root
        .map(config::canonical)
        .transpose()
        .map_err(|error| io::Error::other(error.message))?;
    if root.as_ref().is_some_and(|root| {
        !config::canonical(current).is_ok_and(|current| current.starts_with(root))
    }) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Directory is outside the browser root",
        ));
    }
    let mut entries: Vec<_> = std::fs::read_dir(current)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name() != ".git")
        .filter(|entry| follow_symlinks || entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| {
            root.as_ref()
                .is_none_or(|root| config::canonical(path).is_ok_and(|path| path.starts_with(root)))
        })
        .collect();
    entries.sort();
    Ok(entries)
}

pub(super) fn rows(directories: &[PathBuf], parent: bool, new_name: Option<&str>) -> Vec<String> {
    let mut rows = vec!["Use this directory".into()];
    if parent {
        rows.push("..  Parent directory".into());
    }
    rows.extend(directories.iter().map(|directory| {
        format!(
            "▸ {}/",
            directory.file_name().unwrap_or_default().to_string_lossy()
        )
    }));
    rows.push(match new_name {
        Some(name) => format!("+ New Directory: {name}"),
        None => "+ New Directory".into(),
    });
    rows
}

#[derive(PartialEq, Eq)]
pub(super) enum Action {
    Stay,
    Cancel,
    Select,
    Create,
}

pub(super) fn navigate(
    key: KeyCode,
    current: &mut PathBuf,
    selected: &mut usize,
    directories: &[PathBuf],
    parent: bool,
) -> Action {
    let first_directory = 1 + usize::from(parent);
    let add = first_directory + directories.len();
    *selected = (*selected).min(add);
    match key {
        KeyCode::Esc => return Action::Cancel,
        KeyCode::Left if !parent => return Action::Cancel,
        KeyCode::Left => {
            current.pop();
            *selected = 0;
        }
        KeyCode::Up => *selected = selected.saturating_sub(1),
        KeyCode::Down => *selected = (*selected + 1).min(add),
        KeyCode::Char('n' | 'a') => {
            *selected = add;
            return Action::Create;
        }
        KeyCode::Enter | KeyCode::Right => match *selected {
            0 => return Action::Select,
            1 if parent => {
                current.pop();
                *selected = 0;
            }
            index if index == add => return Action::Create,
            index => {
                current.clone_from(&directories[index - first_directory]);
                *selected = 0;
            }
        },
        _ => {}
    }
    Action::Stay
}

pub(super) fn create(current: &Path, root: Option<&Path>, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':']) || name == "." || name == ".." {
        return Err("Enter a valid directory name".into());
    }
    if root.is_some_and(|root| bounded_directory(root, current).is_none()) {
        return Err("Directory is outside the browser root".into());
    }
    let path = current.join(name);
    std::fs::create_dir(&path).map_err(|error| format!("Cannot create directory: {error}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigates_directories_and_exposes_creation_as_the_last_action() {
        let root = tempfile::tempdir().unwrap();
        let mut current = root.path().to_path_buf();
        let child = create(&current, Some(root.path()), "child").unwrap();
        let entries = directories(&current, Some(root.path()), false).unwrap();
        let mut selected = 0;
        navigate(KeyCode::Down, &mut current, &mut selected, &entries, false);
        navigate(KeyCode::Enter, &mut current, &mut selected, &entries, false);
        assert_eq!(current, child);
        navigate(KeyCode::Left, &mut current, &mut selected, &[], true);
        assert_eq!(current, root.path());
        assert!(
            navigate(KeyCode::Left, &mut current, &mut selected, &entries, false) == Action::Cancel
        );
        assert!(
            navigate(
                KeyCode::Char('n'),
                &mut current,
                &mut selected,
                &entries,
                false
            ) == Action::Create
        );
        assert_eq!(selected, rows(&entries, false, None).len() - 1);
    }

    #[test]
    fn creation_rejects_names_with_path_components_and_roots_outside_the_browser() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        for name in ["", ".", "..", "../escape", "a\\escape", "C:escape"] {
            assert!(create(root.path(), Some(root.path()), name).is_err());
        }
        assert!(create(outside.path(), Some(root.path()), "escape").is_err());
        assert!(!outside.path().join("escape").exists());
    }
}
