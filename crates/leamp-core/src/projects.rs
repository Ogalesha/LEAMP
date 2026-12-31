//! Project registry files on disk.
//!
//! Reading this registry does not require the daemon to be running so the
//! desktop application can still show configured projects while LEAMP is
//! stopped.

use crate::{LeampError, Paths, Project, Result, atomic_write};
use std::{collections::BTreeSet, fs, path::PathBuf};

/// Usable projects and the project files that were skipped.
#[derive(Debug, Default)]
pub struct ProjectScan {
    /// Validated projects sorted by name.
    pub projects: Vec<Project>,
    /// Unreadable, invalid or duplicate project files.
    pub issues: Vec<ProjectIssue>,
}

/// One project file that could not be loaded into the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectIssue {
    /// Path of the ignored file.
    pub path: PathBuf,
    /// Reason the file was skipped.
    pub message: String,
}

/// Reads every usable project file and reports the rest without failing the set.
///
/// One corrupt file must not take the daemon, status reporting or unrelated
/// projects down. Doctor exposes the skipped files so they can be repaired.
///
/// # Errors
///
/// Returns an error when the project directory itself cannot be read.
pub fn scan(paths: &Paths) -> Result<ProjectScan> {
    let mut entries =
        fs::read_dir(paths.config.join("projects"))?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(std::fs::DirEntry::path);
    let mut projects = Vec::new();
    let mut issues = Vec::new();
    let mut names = BTreeSet::new();
    let mut hosts = BTreeSet::new();
    for entry in entries {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        let parsed = (|| -> Result<Project> {
            let project: Project = toml::from_str(&fs::read_to_string(&path)?)
                .map_err(|error| LeampError::Config(error.to_string()))?;
            project.validate()?;
            if paths.project_file(project.id) != path {
                return Err(LeampError::Config(format!(
                    "project file {} must be named {}.toml",
                    path.display(),
                    project.id
                )));
            }
            Ok(project)
        })();
        match parsed {
            Ok(project) if names.contains(&project.name) => issues.push(ProjectIssue {
                path,
                message: format!("duplicate project name: {}", project.name),
            }),
            Ok(project) => {
                if let Some(duplicate) = project.domains().find(|domain| hosts.contains(*domain)) {
                    issues.push(ProjectIssue {
                        path,
                        message: format!("duplicate project hostname: {duplicate}"),
                    });
                    continue;
                }
                names.insert(project.name.clone());
                for domain in project.domains() {
                    hosts.insert(domain.to_owned());
                }
                projects.push(project);
            }
            Err(error) => issues.push(ProjectIssue {
                path,
                message: error.to_string(),
            }),
        }
    }
    projects.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(ProjectScan { projects, issues })
}

/// Returns every usable project registered on disk.
///
/// # Errors
///
/// Returns an error when the project directory itself cannot be read.
pub fn load(paths: &Paths) -> Result<Vec<Project>> {
    Ok(scan(paths)?.projects)
}

/// Returns every usable project, treating an uninitialized project directory
/// as an empty registry.
///
/// # Errors
///
/// Returns an error when the project directory exists but cannot be read.
pub fn load_or_empty(paths: &Paths) -> Result<Vec<Project>> {
    match load(paths) {
        Err(LeampError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(Vec::new())
        }
        result => result,
    }
}

/// Persists one project definition with private permissions.
///
/// # Errors
///
/// Returns an error when serialization or the atomic write fails.
pub fn save(paths: &Paths, project: &Project) -> Result<()> {
    let contents =
        toml::to_string_pretty(project).map_err(|error| LeampError::Config(error.to_string()))?;
    atomic_write(&paths.project_file(project.id), contents.as_bytes(), 0o600)
}
