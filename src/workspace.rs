//! Finding where we are, and which projects a workspace holds.
//!
//! A workspace has no file of its own: it is any directory without a manifest, and its view is
//! computed by walking the tree.

use std::path::{Path, PathBuf};

use crate::manifest::{Manifest, manifest_path, manifests_in};

/// Every project in a folder of this name is a dead letter.
const DEAD_LETTERS: &str = "dead-letters";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// Inside a project: the project root.
    Project(PathBuf),
    /// Not inside a project: the directory to treat as the workspace root.
    Workspace(PathBuf),
}

pub fn is_project(dir: &Path) -> bool {
    !manifests_in(dir).is_empty()
}

/// Whether the project at `path` is somewhere inside a `dead-letters` folder.
pub fn in_dead_letters(path: &Path) -> bool {
    path.parent()
        .is_some_and(|p| p.components().any(|c| c.as_os_str() == DEAD_LETTERS))
}

/// Whether the project at `dir` is a dead letter in the workspace at `root`: by its folder, or
/// because its manifest says so.
pub fn is_dead_letter(root: &Path, dir: &Path) -> bool {
    in_dead_letters(dir.strip_prefix(root).unwrap_or(dir))
        || Manifest::load(&manifest_path(dir)).is_ok_and(|m| m.dead_letter)
}

/// Walks up from `start` to the nearest manifest. Without one, `start` is the workspace.
pub fn locate(start: &Path) -> Location {
    for dir in start.ancestors() {
        if is_project(dir) {
            return Location::Project(dir.to_path_buf());
        }
    }
    Location::Workspace(start.to_path_buf())
}

/// Every project under `root`, in path order. Skips hidden folders, `build/` folders and
/// symlinked folders, and never looks inside a project.
pub fn discover(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk(root, &mut found);
    found
}

/// Projects below the project at `root`: manifests in its subfolders, skipping hidden folders
/// and `build/` folders. Like `discover`, it doesn't look inside the projects it finds.
pub fn nested_projects(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for sub in subfolders(root) {
        walk(&sub, &mut found);
    }
    found
}

/// Subfolders of `dir` other than hidden and `build/` folders, in path order.
pub fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut subdirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && name != "build"
        })
        .map(|e| e.path())
        .collect();
    subdirs.sort();
    subdirs
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    if is_project(dir) {
        found.push(dir.to_path_buf());
        return;
    }
    for sub in subfolders(dir) {
        walk(&sub, found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MANIFEST_NAME: &str = crate::manifest::DEFAULT_MANIFESTS[0];
    use std::fs;

    #[test]
    fn only_whats_inside_the_folder_is_a_dead_letter() {
        assert!(in_dead_letters(Path::new("dead-letters/a")));
        assert!(in_dead_letters(Path::new("prose/dead-letters/old/a")));
        assert!(!in_dead_letters(Path::new("prose/dead-letters")));
        assert!(!in_dead_letters(Path::new("prose/a")));
    }

    fn touch_manifest(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(MANIFEST_NAME), "").unwrap();
    }

    #[test]
    fn discovers_and_skips() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        touch_manifest(&root.join("prose/novel"));
        touch_manifest(&root.join("poetry/chap"));
        touch_manifest(&root.join("prose/novel/sketches/nested")); // inside a project: skipped
        touch_manifest(&root.join(".hidden/proj"));
        touch_manifest(&root.join("build/proj"));
        touch_manifest(&root.join("deep/a/b/c"));
        let found: Vec<_> = discover(root)
            .into_iter()
            .map(|p| p.strip_prefix(root).unwrap().to_path_buf())
            .collect();
        assert_eq!(
            found,
            vec![
                PathBuf::from("deep/a/b/c"),
                PathBuf::from("poetry/chap"),
                PathBuf::from("prose/novel"),
            ]
        );
    }

    #[test]
    fn locates_from_subfolder() {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join("novel");
        touch_manifest(&proj);
        fs::create_dir_all(proj.join("sketches")).unwrap();
        assert_eq!(
            locate(&proj.join("sketches")),
            Location::Project(proj.clone())
        );
        assert_eq!(
            locate(tmp.path()),
            Location::Workspace(tmp.path().to_path_buf())
        );
    }
}
