//! One-level project folders stored alongside the project registry.
//!
//! Folders are presentation metadata owned by the user account; they never
//! change project runtime configuration and work while the daemon is stopped.

use crate::{LeampError, Paths, Project, Result, atomic_write};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Schema version for the project folder file.
pub const PROJECT_FOLDERS_SCHEMA: u32 = 1;
/// Maximum number of characters accepted in a folder name.
pub const PROJECT_FOLDER_NAME_MAX_CHARS: usize = 64;
const FOLDER_FILE: &str = "project-folders.toml";

/// One folder grouping projects at the root of the Projects view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFolder {
    /// Stable folder identifier.
    pub id: Uuid,
    /// Display name, unique without regard to case.
    pub name: String,
    /// Assigned project identifiers; a project belongs to at most one folder.
    #[serde(default)]
    pub projects: Vec<Uuid>,
}

/// Persisted collection of one-level project folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFolders {
    /// Schema version of the file.
    pub schema_version: u32,
    /// Folders sorted by display name when loaded or saved.
    #[serde(default)]
    pub folders: Vec<ProjectFolder>,
}

impl Default for ProjectFolders {
    fn default() -> Self {
        Self {
            schema_version: PROJECT_FOLDERS_SCHEMA,
            folders: Vec::new(),
        }
    }
}

/// Folder representation with project names for CLI and MCP output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFolderSummary {
    /// Stable folder identifier.
    pub id: Uuid,
    /// Folder display name.
    pub name: String,
    /// Names of the projects assigned to the folder.
    pub projects: Vec<String>,
}

impl ProjectFolders {
    /// Returns the folder file path for `paths`.
    #[must_use]
    pub fn path(paths: &Paths) -> PathBuf {
        paths.config.join(FOLDER_FILE)
    }

    /// Loads the folder configuration, returning an empty collection when the
    /// file does not exist yet.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read, parsed or
    /// validated.
    pub fn load(paths: &Paths) -> Result<Self> {
        let path = Self::path(paths);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        let mut folders: Self = toml::from_str(&text)
            .map_err(|error| LeampError::Config(format!("project folders: {error}")))?;
        folders.validate()?;
        folders.sort();
        Ok(folders)
    }

    /// Loads, mutates and saves the folder file while holding the
    /// cross-process folder lock.
    ///
    /// The closure returns the value and whether the loaded state changed.
    /// When it returns `false` the file is left untouched; errors leave the
    /// stored file intact.
    ///
    /// # Errors
    ///
    /// Returns an error when the lock, load, mutation, validation or save
    /// fails.
    pub fn mutate<T>(
        paths: &Paths,
        change: impl FnOnce(&mut Self) -> Result<(T, bool)>,
    ) -> Result<T> {
        let _lock = Self::lock(paths)?;
        let mut folders = Self::load(paths)?;
        let (value, changed) = change(&mut folders)?;
        if changed {
            folders.save(paths)?;
        }
        Ok(value)
    }

    /// Removes one project from whichever folder contains it.
    ///
    /// Returns whether a stored assignment was actually removed.
    ///
    /// # Errors
    ///
    /// Returns an error when the lock, load or save fails.
    pub fn remove_project_reference(paths: &Paths, project: Uuid) -> Result<bool> {
        Self::mutate(paths, |folders| {
            let changed = folders.remove_project(project);
            Ok((changed, changed))
        })
    }

    fn lock(paths: &Paths) -> Result<File> {
        ensure_private_directory(&paths.config)?;
        let path = paths.config.join("project-folders.lock");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600)
        };
        let file = options.open(path)?;
        file.lock()?;
        Ok(file)
    }

    /// Saves the folder configuration atomically with private permissions.
    ///
    /// # Errors
    ///
    /// Returns an error when validation fails or the file cannot be written.
    pub fn save(&self, paths: &Paths) -> Result<()> {
        let mut stored = self.clone();
        stored.validate()?;
        stored.sort();
        let text = toml::to_string_pretty(&stored)
            .map_err(|error| LeampError::Config(format!("project folders: {error}")))?;
        ensure_private_directory(&paths.config)?;
        let path = Self::path(paths);
        atomic_write(&path, text.as_bytes(), 0o600)
    }

    /// Validates schema version, names, identifiers and unique assignments.
    ///
    /// # Errors
    ///
    /// Returns an error describing the first invalid field.
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != PROJECT_FOLDERS_SCHEMA {
            return Err(LeampError::Config(format!(
                "unsupported project folders schema version {}",
                self.schema_version
            )));
        }
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut projects = BTreeSet::new();
        for folder in &self.folders {
            if !ids.insert(folder.id) {
                return Err(LeampError::Config(format!(
                    "duplicate project folder id: {}",
                    folder.id
                )));
            }
            validate_folder_name(&folder.name)?;
            if !names.insert(folder.name.to_lowercase()) {
                return Err(LeampError::Config(format!(
                    "duplicate project folder name: {}",
                    folder.name
                )));
            }
            for project in &folder.projects {
                if !projects.insert(*project) {
                    return Err(LeampError::Config(format!(
                        "project {project} is assigned to more than one folder"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Creates a folder and moves the listed projects into it.
    ///
    /// # Errors
    ///
    /// Returns an error when the name is invalid or already used.
    pub fn create(&mut self, name: &str, projects: &[Uuid]) -> Result<ProjectFolder> {
        let name = validate_folder_name(name)?;
        self.ensure_unique_name(&name, None)?;
        let project_ids = unique_projects(projects);
        for folder in &mut self.folders {
            folder
                .projects
                .retain(|project| !project_ids.contains(project));
        }
        let folder = ProjectFolder {
            id: Uuid::new_v4(),
            name,
            projects: project_ids,
        };
        self.folders.push(folder.clone());
        self.sort();
        Ok(folder)
    }

    /// Renames one folder by identifier.
    ///
    /// # Errors
    ///
    /// Returns an error when the folder does not exist, the name is invalid or
    /// another folder already uses the name.
    pub fn rename_folder(&mut self, id: Uuid, name: &str) -> Result<ProjectFolder> {
        let name = validate_folder_name(name)?;
        self.ensure_unique_name(&name, Some(id))?;
        let folder = self
            .folders
            .iter_mut()
            .find(|folder| folder.id == id)
            .ok_or_else(|| LeampError::Config(format!("folder not found: {id}")))?;
        folder.name = name;
        let updated = folder.clone();
        self.sort();
        Ok(updated)
    }

    /// Renames one folder by name or identifier.
    ///
    /// # Errors
    ///
    /// Returns an error when the selector does not resolve or the new name is
    /// invalid or already used.
    pub fn rename(&mut self, selector: &str, name: &str) -> Result<ProjectFolder> {
        let id = self.resolve(selector)?.id;
        self.rename_folder(id, name)
    }

    /// Replaces the projects assigned to a folder, moving them from any other
    /// folder.
    ///
    /// # Errors
    ///
    /// Returns an error when the folder does not exist.
    pub fn set_projects(&mut self, id: Uuid, projects: &[Uuid]) -> Result<ProjectFolder> {
        let project_ids = unique_projects(projects);
        let index = self
            .folders
            .iter()
            .position(|folder| folder.id == id)
            .ok_or_else(|| LeampError::Config(format!("folder not found: {id}")))?;
        for (position, folder) in self.folders.iter_mut().enumerate() {
            if position != index {
                folder
                    .projects
                    .retain(|project| !project_ids.contains(project));
            }
        }
        self.folders[index].projects = project_ids;
        let updated = self.folders[index].clone();
        self.sort();
        Ok(updated)
    }

    /// Deletes a folder without deleting its projects.
    ///
    /// # Errors
    ///
    /// Returns an error when the selector does not resolve.
    pub fn delete(&mut self, selector: &str) -> Result<ProjectFolder> {
        let id = self.resolve(selector)?.id;
        self.delete_folder(id)
    }

    /// Deletes a folder by identifier, leaving its projects ungrouped.
    ///
    /// # Errors
    ///
    /// Returns an error when the folder does not exist.
    pub fn delete_folder(&mut self, id: Uuid) -> Result<ProjectFolder> {
        let index = self
            .folders
            .iter()
            .position(|folder| folder.id == id)
            .ok_or_else(|| LeampError::Config(format!("folder not found: {id}")))?;
        Ok(self.folders.remove(index))
    }

    /// Returns the folder containing `project`, if any.
    #[must_use]
    pub fn folder_for(&self, project: Uuid) -> Option<&ProjectFolder> {
        self.folders
            .iter()
            .find(|folder| folder.projects.contains(&project))
    }

    /// Returns a folder by identifier.
    #[must_use]
    pub fn folder(&self, id: Uuid) -> Option<&ProjectFolder> {
        self.folders.iter().find(|folder| folder.id == id)
    }

    /// Resolves a folder by identifier or case-insensitive display name.
    ///
    /// # Errors
    ///
    /// Returns an error when the selector is empty, ambiguous or unknown.
    pub fn resolve(&self, selector: &str) -> Result<&ProjectFolder> {
        let selector = selector.trim();
        if selector.is_empty() {
            return Err(LeampError::Config("a folder name or id is required".into()));
        }
        if let Ok(id) = Uuid::parse_str(selector)
            && let Some(folder) = self.folder(id)
        {
            return Ok(folder);
        }
        let wanted = selector.to_lowercase();
        let mut matches = self
            .folders
            .iter()
            .filter(|folder| folder.name.to_lowercase() == wanted);
        let Some(folder) = matches.next() else {
            return Err(LeampError::Config(format!("folder not found: {selector}")));
        };
        if matches.next().is_some() {
            return Err(LeampError::Config(format!("ambiguous folder: {selector}")));
        }
        Ok(folder)
    }

    /// Moves one project into a folder, or removes it from its folder when
    /// `folder` is `None`.
    ///
    /// # Errors
    ///
    /// Returns an error when the target folder does not exist.
    pub fn assign(&mut self, project: Uuid, folder: Option<Uuid>) -> Result<Option<ProjectFolder>> {
        if let Some(folder_id) = folder
            && self.folder(folder_id).is_none()
        {
            return Err(LeampError::Config(format!("folder not found: {folder_id}")));
        }
        for existing in &mut self.folders {
            existing.projects.retain(|assigned| *assigned != project);
        }
        if let Some(folder_id) = folder {
            let index = self
                .folders
                .iter()
                .position(|folder| folder.id == folder_id)
                .ok_or_else(|| LeampError::Config(format!("folder not found: {folder_id}")))?;
            self.folders[index].projects.push(project);
            self.sort();
            return Ok(self.folder(folder_id).cloned());
        }
        self.sort();
        Ok(None)
    }

    /// Removes one project from whichever folder contains it.
    ///
    /// Returns true when an assignment was removed.
    pub fn remove_project(&mut self, project: Uuid) -> bool {
        let mut changed = false;
        for folder in &mut self.folders {
            let before = folder.projects.len();
            folder.projects.retain(|assigned| *assigned != project);
            changed |= folder.projects.len() != before;
        }
        changed
    }

    /// Removes assignments for projects that no longer exist.
    ///
    /// Returns true when the assignment list changed.
    pub fn prune_projects(&mut self, valid: &BTreeSet<Uuid>) -> bool {
        let mut changed = false;
        for folder in &mut self.folders {
            let before = folder.projects.len();
            folder.projects.retain(|project| valid.contains(project));
            changed |= folder.projects.len() != before;
        }
        changed
    }

    /// Returns summaries with project names for every folder.
    #[must_use]
    pub fn summaries(&self, projects: &[Project]) -> Vec<ProjectFolderSummary> {
        self.folders
            .iter()
            .map(|folder| self.summary(folder, projects))
            .collect()
    }

    /// Returns one folder summary with project names.
    #[must_use]
    pub fn summary(&self, folder: &ProjectFolder, projects: &[Project]) -> ProjectFolderSummary {
        ProjectFolderSummary {
            id: folder.id,
            name: folder.name.clone(),
            projects: projects
                .iter()
                .filter(|project| folder.projects.contains(&project.id))
                .map(|project| project.name.clone())
                .collect(),
        }
    }

    fn ensure_unique_name(&self, name: &str, except: Option<Uuid>) -> Result<()> {
        let wanted = name.to_lowercase();
        if self
            .folders
            .iter()
            .any(|folder| Some(folder.id) != except && folder.name.to_lowercase() == wanted)
        {
            return Err(LeampError::Config(format!(
                "a project folder named \"{name}\" already exists"
            )));
        }
        Ok(())
    }

    fn sort(&mut self) {
        self.folders.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name))
        });
        for folder in &mut self.folders {
            folder.projects.sort();
        }
    }
}

#[cfg(unix)]
fn ensure_private_directory(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    fs::create_dir_all(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[cfg(not(unix))]
fn ensure_private_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    Ok(())
}

/// Validates and returns one folder display name.
///
/// # Errors
///
/// Returns an error when the name is empty, has surrounding whitespace,
/// exceeds [`PROJECT_FOLDER_NAME_MAX_CHARS`] or contains slashes or control
/// characters.
pub fn validate_folder_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(LeampError::Config("folder name cannot be empty".into()));
    }
    if trimmed != name {
        return Err(LeampError::Config(
            "folder name cannot have leading or trailing whitespace".into(),
        ));
    }
    if trimmed.chars().count() > PROJECT_FOLDER_NAME_MAX_CHARS {
        return Err(LeampError::Config(format!(
            "folder name exceeds {PROJECT_FOLDER_NAME_MAX_CHARS} characters"
        )));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '/' | '\\'))
    {
        return Err(LeampError::Config(
            "folder name cannot contain slashes or control characters".into(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn unique_projects(projects: &[Uuid]) -> Vec<Uuid> {
    let mut unique = BTreeSet::new();
    projects
        .iter()
        .copied()
        .filter(|project| unique.insert(*project))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths(label: &str) -> (Paths, PathBuf) {
        let base = std::env::temp_dir().join(format!("leamp-folders-{label}-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        (paths, base)
    }

    #[test]
    fn folder_crud_round_trips_and_moves_projects() {
        let (paths, base) = temp_paths("crud");
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let mut folders = ProjectFolders::load(&paths).unwrap();
        let work = folders.create(" Work ", &[first]).unwrap_err();
        let _ = work;
        let work = folders.create("Work", &[first, second]).unwrap();
        let personal = folders.create("Personal", &[second]).unwrap();
        assert_eq!(folders.folder(work.id).unwrap().projects, vec![first]);
        assert_eq!(folders.folder_for(second).unwrap().id, personal.id);
        let renamed = folders.rename("work", "Projects").unwrap();
        assert_eq!(renamed.name, "Projects");
        folders.set_projects(work.id, &[second]).unwrap();
        assert_eq!(folders.folder_for(first), None);
        assert_eq!(folders.folder_for(second).unwrap().id, work.id);
        folders.assign(first, Some(personal.id)).unwrap();
        assert_eq!(folders.folder_for(first).unwrap().id, personal.id);
        folders.assign(first, None).unwrap();
        assert_eq!(folders.folder_for(first), None);
        folders.save(&paths).unwrap();
        let loaded = ProjectFolders::load(&paths).unwrap();
        assert_eq!(loaded, folders);
        folders.delete("Personal").unwrap();
        assert_eq!(folders.folders.len(), 1);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn invalid_folders_and_duplicate_assignments_are_rejected() {
        let (paths, base) = temp_paths("validation");
        let mut folders = ProjectFolders::load(&paths).unwrap();
        let project = Uuid::new_v4();
        let _ = folders.create("", &[]).unwrap_err();
        let _ = folders.create("A/B", &[]).unwrap_err();
        folders.create("Work", &[]).unwrap();
        let _ = folders.create("work", &[]).unwrap_err();
        let other = Uuid::new_v4();
        folders.create("Other", &[project]).unwrap();
        folders.create("Third", &[project, other]).unwrap();
        assert_eq!(folders.folder_for(project).unwrap().name, "Third");
        let mut duplicate = folders.clone();
        let other_index = duplicate
            .folders
            .iter()
            .position(|folder| folder.name == "Other")
            .unwrap();
        duplicate.folders[other_index].projects.push(project);
        assert!(duplicate.validate().is_err());
        folders.save(&paths).unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn missing_file_loads_empty_and_stale_projects_are_pruned() {
        let (paths, base) = temp_paths("prune");
        let mut folders = ProjectFolders::load(&paths).unwrap();
        assert_eq!(folders.folders.len(), 0);
        let kept = Uuid::new_v4();
        let removed = Uuid::new_v4();
        folders.create("Work", &[kept, removed]).unwrap();
        let valid = BTreeSet::from([kept]);
        assert!(folders.prune_projects(&valid));
        assert_eq!(folders.folders[0].projects, vec![kept]);
        assert!(!folders.prune_projects(&valid));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn mutate_serializes_changes_and_only_writes_when_changed() {
        let (paths, base) = temp_paths("mutate");
        let project = Uuid::new_v4();
        let mut first_changed = false;
        let summary = ProjectFolders::mutate(&paths, |folders| {
            let folder = folders.create("Work", &[project])?;
            first_changed = true;
            Ok((folders.summary(&folder, &[]), true))
        })
        .unwrap();
        assert!(first_changed);
        assert_eq!(summary.name, "Work");
        assert!(ProjectFolders::path(&paths).is_file());

        let before = fs::read(ProjectFolders::path(&paths)).unwrap();
        let changed = ProjectFolders::mutate(&paths, |folders| {
            let same = folders.folders.len() == 1;
            Ok((same, false))
        })
        .unwrap();
        assert!(changed);
        assert_eq!(fs::read(ProjectFolders::path(&paths)).unwrap(), before);

        assert!(
            ProjectFolders::mutate(&paths, |folders| {
                folders.create("Work", &[])?;
                Ok(((), true))
            })
            .is_err()
        );
        assert_eq!(fs::read(ProjectFolders::path(&paths)).unwrap(), before);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn removing_project_references_prunes_only_the_removed_id() {
        let (paths, base) = temp_paths("remove-reference");
        let kept = Uuid::new_v4();
        let removed = Uuid::new_v4();
        ProjectFolders::mutate(&paths, |folders| {
            folders.create("Work", &[kept, removed])?;
            Ok(((), true))
        })
        .unwrap();
        assert!(
            ProjectFolders::remove_project_reference(&paths, removed).unwrap(),
            "stored assignment must be removed"
        );
        let loaded = ProjectFolders::load(&paths).unwrap();
        assert_eq!(loaded.folders[0].projects, vec![kept]);
        assert!(
            !ProjectFolders::remove_project_reference(&paths, removed).unwrap(),
            "second removal is a no-op"
        );
        ProjectFolders::mutate(&paths, |folders| {
            folders.create("Personal", &[])?;
            Ok(((), true))
        })
        .unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn folder_storage_creates_a_private_config_directory() {
        use std::os::unix::fs::PermissionsExt as _;

        let base = std::env::temp_dir().join(format!("leamp-folders-private-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        ProjectFolders::mutate(&paths, |folders| {
            folders.create("Work", &[Uuid::new_v4()])?;
            Ok(((), true))
        })
        .unwrap();
        assert_eq!(
            fs::metadata(&paths.config).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(ProjectFolders::path(&paths))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn corrupt_folder_file_is_rejected_without_overwriting_it() {
        let (paths, base) = temp_paths("corrupt");
        fs::create_dir_all(&paths.config).unwrap();
        let path = ProjectFolders::path(&paths);
        fs::write(&path, "schema_version = 1\nfolders = [").unwrap();
        let _ = ProjectFolders::load(&paths).unwrap_err();
        let _ = ProjectFolders::mutate(&paths, |folders| {
            folders.create("Work", &[]).map(|folder| (folder, true))
        })
        .unwrap_err();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "schema_version = 1\nfolders = ["
        );
        fs::write(&path, "schema_version = 99\n").unwrap();
        let _ = ProjectFolders::load(&paths).unwrap_err();
        fs::remove_dir_all(base).unwrap();
    }
}
