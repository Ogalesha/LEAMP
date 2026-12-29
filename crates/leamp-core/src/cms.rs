//! Managed database connection blocks for CMS configuration files.
//!
//! LEAMP edits only a delimited block it owns, keeps the original file as a
//! private backup, and can remove the block or restore the backup. Generated
//! PHP reads connection values from the project runtime environment.

use crate::{Database, LeampError, Paths, Profile, Project, Result, atomic_write};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Opening marker of the generated PHP block.
pub const BEGIN_MARKER: &str = "// BEGIN LEAMP MANAGED DATABASE";
/// Closing marker of the generated PHP block.
pub const END_MARKER: &str = "// END LEAMP MANAGED DATABASE";
/// Prefix preserving removed `WordPress` definitions inside the managed block.
const ORIGINAL_PREFIX: &str = "// LEAMP-ORIGINAL: ";
/// Backup metadata schema version.
const BACKUP_SCHEMA: u32 = 1;

/// Read-only or post-operation description of one CMS connection block.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag describes an independent configuration state"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CmsConnectionReport {
    /// Project name.
    pub project: String,
    /// Project profile.
    pub profile: Profile,
    /// Configuration file relative to the project root.
    pub target: String,
    /// Whether the target configuration file exists.
    pub target_exists: bool,
    /// Whether the target currently contains LEAMP's managed block.
    pub applied: bool,
    /// Whether a matching original-file backup is stored.
    pub backup_available: bool,
    /// Whether previewing and applying is possible for this project.
    pub applicable: bool,
    /// Generated PHP block for the current profile and database.
    pub block: String,
    /// Human-readable explanation of the current state or operation result.
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupMetadata {
    schema_version: u32,
    project_id: Uuid,
    target: String,
    created_at: DateTime<Utc>,
    #[serde(default)]
    unix_mode: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockLocation {
    begin: usize,
    end: usize,
}

/// Describes the managed CMS connection block without modifying files.
///
/// # Errors
///
/// Returns an error for malformed marker blocks or unreadable configuration.
pub fn inspect(paths: &Paths, project: &Project) -> Result<CmsConnectionReport> {
    let profile_supported = is_cms_profile(project.profile);
    if !profile_supported {
        return Ok(CmsConnectionReport {
            project: project.name.clone(),
            profile: project.profile,
            target: String::new(),
            target_exists: false,
            applied: false,
            backup_available: false,
            applicable: false,
            block: String::new(),
            message: format!(
                "{} projects do not use a CMS configuration block.",
                profile_label(project.profile)
            ),
        });
    }
    let (target_relative, target_display, existing) = resolve_target(project)?;
    let target_exists = existing.is_some();
    let applied = if let Some(file) = &existing {
        let content = read_config(file)?;
        find_block(&content)?.is_some()
    } else {
        false
    };
    let backup_available = backup_metadata(paths, project, &target_relative)?.is_some();
    let network_database = matches!(
        project.database,
        Database::Mariadb | Database::Mysql | Database::Postgres
    );
    let block = if network_database {
        generate_block(project.profile, project.database).unwrap_or_default()
    } else {
        String::new()
    };
    let applicable = target_exists && network_database;
    let message = if !target_exists {
        format!("{target_display} was not found. Create it before configuring the connection.")
    } else if !network_database {
        "Add MariaDB, MySQL or PostgreSQL to this project before configuring the CMS connection."
            .into()
    } else if applied {
        "The managed database block is applied.".into()
    } else {
        "Ready to add the managed database block.".into()
    };
    Ok(CmsConnectionReport {
        project: project.name.clone(),
        profile: project.profile,
        target: target_display,
        target_exists,
        applied,
        backup_available,
        applicable,
        block,
        message,
    })
}

/// Applies or updates the managed database block and captures a backup.
///
/// The first apply stores the original configuration bytes in LEAMP's private
/// data directory before touching the project file.
///
/// # Errors
///
/// Returns an error when the profile or database is unsupported, the target is
/// missing or unsafe, a block is malformed, or a file operation fails.
pub fn apply(paths: &Paths, project: &Project) -> Result<CmsConnectionReport> {
    if !is_cms_profile(project.profile) {
        return Err(LeampError::Config(format!(
            "{} projects do not use a CMS configuration block",
            profile_label(project.profile)
        )));
    }
    if !matches!(
        project.database,
        Database::Mariadb | Database::Mysql | Database::Postgres
    ) {
        return Err(LeampError::Config(
            "Add MariaDB, MySQL or PostgreSQL to this project before configuring the CMS connection."
                .into(),
        ));
    }
    let (target_relative, target_display, existing) = resolve_target(project)?;
    let Some(file) = existing else {
        return Err(LeampError::Config(format!(
            "{target_display} was not found. Create it before configuring the connection."
        )));
    };
    let original = fs::read(&file)?;
    let content = String::from_utf8(original.clone()).map_err(|error| {
        LeampError::Config(format!(
            "{target_display} is not valid UTF-8 and cannot be managed: {error}"
        ))
    })?;
    let block = generate_block(project.profile, project.database)?;
    let already_applied = find_block(&content)?.is_some();
    if already_applied && project.profile == Profile::Wordpress {
        let mut report = inspect(paths, project)?;
        report.message = "The managed database block is already applied.".into();
        return Ok(report);
    }
    let mode = file_mode(&file).unwrap_or(0o644);
    let transformed = if already_applied {
        let stripped = remove_block(&content, false)?;
        append_block(&stripped, &block)
    } else {
        match project.profile {
            Profile::Wordpress => transform_wordpress(&content, &block),
            Profile::Drupal | Profile::ProcessWire => append_block(&content, &block),
            _ => unreachable!("CMS profile was validated above"),
        }
    };
    if transformed == content {
        let mut report = inspect(paths, project)?;
        report.message = "The managed database block is already up to date.".into();
        return Ok(report);
    }
    if backup_metadata(paths, project, &target_relative)?.is_none() {
        save_backup(paths, project, &target_relative, &original, mode)?;
    }
    atomic_write(&file, transformed.as_bytes(), mode)?;
    let mut report = inspect(paths, project)?;
    report.message = if already_applied {
        "Managed database block updated.".into()
    } else {
        "Managed database block applied.".into()
    };
    Ok(report)
}

/// Removes the managed block while preserving unrelated edits.
///
/// For `WordPress`, definitions replaced by the managed block are restored from
/// the preserved original lines. The original-file backup remains available.
///
/// # Errors
///
/// Returns an error for unsupported profiles, malformed blocks, or file
/// operations.
pub fn remove(paths: &Paths, project: &Project) -> Result<CmsConnectionReport> {
    if !is_cms_profile(project.profile) {
        return Err(LeampError::Config(format!(
            "{} projects do not use a CMS configuration block",
            profile_label(project.profile)
        )));
    }
    let (_, target_display, existing) = resolve_target(project)?;
    let Some(file) = existing else {
        let mut report = inspect(paths, project)?;
        report.message = format!("{target_display} was not found; nothing to remove.");
        return Ok(report);
    };
    let content = read_config(&file)?;
    if find_block(&content)?.is_none() {
        let mut report = inspect(paths, project)?;
        report.message = "The managed database block is not applied.".into();
        return Ok(report);
    }
    let transformed = remove_block(&content, project.profile == Profile::Wordpress)?;
    let mode = file_mode(&file).unwrap_or(0o644);
    atomic_write(&file, transformed.as_bytes(), mode)?;
    let mut report = inspect(paths, project)?;
    report.message = "Managed database block removed.".into();
    Ok(report)
}

/// Restores the original configuration file from LEAMP's backup.
///
/// # Errors
///
/// Returns an error when no matching backup exists or writing the file fails.
pub fn rollback(paths: &Paths, project: &Project) -> Result<CmsConnectionReport> {
    if !is_cms_profile(project.profile) {
        return Err(LeampError::Config(format!(
            "{} projects do not use a CMS configuration block",
            profile_label(project.profile)
        )));
    }
    let (target_relative, target_display, existing) = resolve_target(project)?;
    let Some((metadata, backup)) = load_backup(paths, project, &target_relative)? else {
        return Err(LeampError::Config(format!(
            "No CMS configuration backup is available for {}",
            project.name
        )));
    };
    let target = existing.unwrap_or_else(|| project.path.join(&target_relative));
    let mode = metadata
        .unix_mode
        .or_else(|| file_mode(&target).ok())
        .unwrap_or(0o644);
    atomic_write(&target, &backup, mode)?;
    let mut report = inspect(paths, project)?;
    report.message = format!("Restored {target_display} from the LEAMP backup.");
    Ok(report)
}

fn is_cms_profile(profile: Profile) -> bool {
    matches!(
        profile,
        Profile::Wordpress | Profile::Drupal | Profile::ProcessWire
    )
}

fn profile_label(profile: Profile) -> &'static str {
    match profile {
        Profile::GenericPhp => "Generic PHP",
        Profile::Laravel => "Laravel",
        Profile::Symfony => "Symfony",
        Profile::Drupal => "Drupal",
        Profile::Wordpress => "WordPress",
        Profile::ProcessWire => "ProcessWire",
    }
}

fn resolve_target(project: &Project) -> Result<(PathBuf, String, Option<PathBuf>)> {
    let mut candidates = Vec::new();
    let push = |candidates: &mut Vec<PathBuf>, path: PathBuf| {
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    };
    match project.profile {
        Profile::Wordpress => {
            push(&mut candidates, project.document_root.join("wp-config.php"));
            push(&mut candidates, PathBuf::from("wp-config.php"));
        }
        Profile::Drupal => {
            push(
                &mut candidates,
                project.document_root.join("sites/default/settings.php"),
            );
            push(&mut candidates, PathBuf::from("sites/default/settings.php"));
        }
        Profile::ProcessWire => {
            push(
                &mut candidates,
                project.document_root.join("site/config.php"),
            );
            push(&mut candidates, PathBuf::from("site/config.php"));
        }
        _ => return Ok((PathBuf::new(), String::new(), None)),
    }
    let canonical_project = project.path.canonicalize()?;
    let mut selected = candidates
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("config.php"));
    let mut existing = None;
    for candidate in &candidates {
        if candidate
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err(LeampError::Config(
                "CMS configuration path escapes the project".into(),
            ));
        }
        let absolute = project.path.join(candidate);
        match fs::symlink_metadata(&absolute) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.is_file() {
                    return Err(LeampError::Config(format!(
                        "CMS configuration path must be a regular file: {}",
                        absolute.display()
                    )));
                }
                let canonical = absolute.canonicalize()?;
                if !canonical.starts_with(&canonical_project) {
                    return Err(LeampError::Config(
                        "CMS configuration path escapes the project".into(),
                    ));
                }
                selected.clone_from(candidate);
                existing = Some(absolute);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let display = selected
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    Ok((selected, display, existing))
}

fn read_config(path: &Path) -> Result<String> {
    let bytes = fs::read(path)?;
    String::from_utf8(bytes).map_err(|error| {
        LeampError::Config(format!(
            "{} is not valid UTF-8 and cannot be managed: {error}",
            path.display()
        ))
    })
}

fn generate_block(profile: Profile, database: Database) -> Result<String> {
    let mut lines = vec![BEGIN_MARKER.to_owned()];
    match profile {
        Profile::Wordpress => {
            lines.extend([
                "// Managed by LEAMP. Values come from the project runtime environment.".into(),
                "if (getenv('LEAMP_DB_NAME') !== false) {".into(),
                "    if (!defined('DB_NAME')) { define('DB_NAME', getenv('LEAMP_DB_NAME')); }"
                    .into(),
                "    if (!defined('DB_USER')) { define('DB_USER', getenv('LEAMP_DB_USER')); }"
                    .into(),
                "    if (!defined('DB_PASSWORD')) { define('DB_PASSWORD', getenv('LEAMP_DB_PASSWORD')); }"
                    .into(),
                "    if (!defined('DB_HOST')) { define('DB_HOST', getenv('LEAMP_DB_HOST') . ':' . getenv('LEAMP_DB_PORT')); }"
                    .into(),
                "}".into(),
            ]);
        }
        Profile::Drupal => {
            let driver = match database {
                Database::Postgres => "pgsql",
                Database::Mariadb | Database::Mysql => "mysql",
                _ => {
                    return Err(LeampError::Config(
                        "Drupal connection blocks require MariaDB, MySQL or PostgreSQL".into(),
                    ));
                }
            };
            lines.extend([
                "$databases['default']['default'] = [".into(),
                "  'database' => getenv('LEAMP_DB_NAME'),".into(),
                "  'username' => getenv('LEAMP_DB_USER'),".into(),
                "  'password' => getenv('LEAMP_DB_PASSWORD'),".into(),
                "  'host' => getenv('LEAMP_DB_HOST'),".into(),
                "  'port' => (int) getenv('LEAMP_DB_PORT'),".into(),
                format!("  'driver' => '{driver}',"),
                "  'prefix' => '',".into(),
                "];".into(),
            ]);
        }
        Profile::ProcessWire => {
            lines.extend([
                "$config->dbName = getenv('LEAMP_DB_NAME');".into(),
                "$config->dbUser = getenv('LEAMP_DB_USER');".into(),
                "$config->dbPass = getenv('LEAMP_DB_PASSWORD');".into(),
                "$config->dbHost = getenv('LEAMP_DB_HOST');".into(),
                "$config->dbPort = (int) getenv('LEAMP_DB_PORT');".into(),
            ]);
        }
        _ => return Err(LeampError::Config("not a CMS profile".into())),
    }
    lines.push(END_MARKER.into());
    Ok(lines.join("\n"))
}

fn detect_eol(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn split_lines(content: &str) -> Vec<&str> {
    content.split_inclusive('\n').collect()
}

/// Finds the managed marker block and rejects malformed marker state.
fn find_block(content: &str) -> Result<Option<BlockLocation>> {
    let mut begin = None;
    let mut end = None;
    for (index, line) in split_lines(content).into_iter().enumerate() {
        let marker = line.trim_end_matches(['\r', '\n']);
        if marker == BEGIN_MARKER {
            if begin.is_some() {
                return Err(LeampError::Config(
                    "multiple LEAMP managed database blocks found".into(),
                ));
            }
            begin = Some(index);
        } else if marker == END_MARKER {
            if begin.is_none() || end.is_some() {
                return Err(LeampError::Config(
                    "unmatched LEAMP managed database block end".into(),
                ));
            }
            end = Some(index);
        }
    }
    match (begin, end) {
        (None, None) => Ok(None),
        (Some(_), None) => Err(LeampError::Config(
            "unterminated LEAMP managed database block".into(),
        )),
        (Some(begin), Some(end)) => Ok(Some(BlockLocation { begin, end })),
        (None, Some(_)) => unreachable!("end without begin is rejected above"),
    }
}

/// Removes the managed block, optionally restoring preserved `WordPress` lines.
fn remove_block(content: &str, restore_wordpress: bool) -> Result<String> {
    let Some(location) = find_block(content)? else {
        return Ok(content.to_owned());
    };
    let eol = detect_eol(content);
    let lines = split_lines(content);
    let mut restored = Vec::new();
    if restore_wordpress {
        for line in &lines[location.begin + 1..location.end] {
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if let Some(original) = trimmed.strip_prefix(ORIGINAL_PREFIX) {
                restored.push(format!("{original}{eol}"));
            }
        }
    }
    let mut output = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index == location.begin {
            for original in &restored {
                output.push_str(original);
            }
        }
        if (location.begin..=location.end).contains(&index) {
            continue;
        }
        output.push_str(line);
    }
    Ok(output)
}

fn append_block(content: &str, block: &str) -> String {
    let eol = detect_eol(content);
    let block = block.replace('\n', eol);
    let lines = split_lines(content);
    let closing = lines.iter().rposition(|line| line.trim() == "?>");
    let mut output = String::new();
    if let Some(index) = closing {
        for line in &lines[..index] {
            output.push_str(line);
        }
        if !output.is_empty() && !output.ends_with('\n') {
            output.push_str(eol);
        }
        output.push_str(&block);
        output.push_str(eol);
        for line in &lines[index..] {
            output.push_str(line);
        }
    } else {
        output.push_str(content);
        if !output.is_empty() && !output.ends_with('\n') {
            output.push_str(eol);
        }
        output.push_str(&block);
        output.push_str(eol);
    }
    output
}

fn wordpress_define_key(line: &str) -> Option<&'static str> {
    let trimmed = line.trim_start();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
    {
        return None;
    }
    if !trimmed
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("define"))
        || !trimmed.contains(',')
        || !trimmed.trim_end().ends_with(';')
    {
        return None;
    }
    for key in ["DB_NAME", "DB_USER", "DB_PASSWORD", "DB_HOST"] {
        if trimmed.contains(&format!("'{key}'")) || trimmed.contains(&format!("\"{key}\"")) {
            return Some(key);
        }
    }
    None
}

/// Builds `WordPress` output by replacing standard DB definitions with the
/// managed block while preserving those definitions as comments.
fn transform_wordpress(content: &str, block: &str) -> String {
    let eol = detect_eol(content);
    let mut block_lines: Vec<String> = block.lines().map(str::to_owned).collect();
    let raw_lines = split_lines(content);
    let mut seen = [false; 4];
    let mut removed = Vec::new();
    let mut first_removed: Option<usize> = None;
    for (index, line) in raw_lines.iter().enumerate() {
        let Some(key) = wordpress_define_key(line) else {
            continue;
        };
        let slot = match key {
            "DB_NAME" => 0,
            "DB_USER" => 1,
            "DB_PASSWORD" => 2,
            "DB_HOST" => 3,
            _ => continue,
        };
        if !seen[slot] {
            seen[slot] = true;
            first_removed.get_or_insert(index);
            removed.push(line.trim_end_matches(['\r', '\n']).to_owned());
        }
    }
    if !removed.is_empty() {
        let insertion = block_lines
            .iter()
            .position(|line| line.starts_with("if (getenv('LEAMP_DB_NAME')"))
            .unwrap_or(block_lines.len().saturating_sub(1));
        let originals: Vec<String> = removed
            .iter()
            .map(|line| format!("{ORIGINAL_PREFIX}{line}"))
            .collect();
        block_lines.splice(insertion..insertion, originals);
    }
    let rendered_block = block_lines.join(eol);
    let mut output = String::new();
    let mut replaced = [false; 4];
    let mut inserted = false;
    for (index, line) in raw_lines.iter().enumerate() {
        if !inserted && Some(index) == first_removed {
            output.push_str(&rendered_block);
            output.push_str(eol);
            inserted = true;
        }
        if let Some(key) = wordpress_define_key(line) {
            let slot = match key {
                "DB_NAME" => 0,
                "DB_USER" => 1,
                "DB_PASSWORD" => 2,
                "DB_HOST" => 3,
                _ => usize::MAX,
            };
            if slot < 4 && !replaced[slot] {
                replaced[slot] = true;
                continue;
            }
        }
        output.push_str(line);
    }
    if !inserted {
        let lines: Vec<&str> = split_lines(&output).into_iter().collect();
        let stop_marker = lines.iter().position(|line| {
            line.contains("That's all, stop editing")
                || (line.contains("require") && line.contains("wp-settings.php"))
        });
        let closing = lines.iter().rposition(|line| line.trim() == "?>");
        let insert_at = stop_marker.or(closing);
        if let Some(index) = insert_at {
            let mut rebuilt = String::new();
            for line in &lines[..index] {
                rebuilt.push_str(line);
            }
            rebuilt.push_str(&rendered_block);
            rebuilt.push_str(eol);
            for line in &lines[index..] {
                rebuilt.push_str(line);
            }
            output = rebuilt;
        } else {
            if !output.is_empty() && !output.ends_with('\n') {
                output.push_str(eol);
            }
            output.push_str(&rendered_block);
            output.push_str(eol);
        }
    }
    output
}

fn backup_dir(paths: &Paths, project: &Project) -> PathBuf {
    paths
        .data
        .join("cms-connections")
        .join(project.id.to_string())
}

fn save_backup(
    paths: &Paths,
    project: &Project,
    target: &Path,
    original: &[u8],
    mode: u32,
) -> Result<()> {
    let directory = backup_dir(paths, project);
    fs::create_dir_all(&directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    };
    let metadata = BackupMetadata {
        schema_version: BACKUP_SCHEMA,
        project_id: project.id,
        target: relative_string(target),
        created_at: Utc::now(),
        unix_mode: Some(mode),
    };
    let metadata_bytes = serde_json::to_vec_pretty(&metadata)
        .map_err(|error| LeampError::Config(error.to_string()))?;
    atomic_write(&directory.join("original"), original, 0o600)?;
    atomic_write(&directory.join("metadata.json"), &metadata_bytes, 0o600)?;
    Ok(())
}

fn backup_metadata(
    paths: &Paths,
    project: &Project,
    target: &Path,
) -> Result<Option<BackupMetadata>> {
    let directory = backup_dir(paths, project);
    let metadata_path = directory.join("metadata.json");
    let original_path = directory.join("original");
    let metadata = match fs::read(&metadata_path) {
        Ok(bytes) => match serde_json::from_slice::<BackupMetadata>(&bytes) {
            Ok(metadata) => metadata,
            Err(_) => return Ok(None),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if metadata.schema_version != BACKUP_SCHEMA
        || metadata.project_id != project.id
        || metadata.target != relative_string(target)
    {
        return Ok(None);
    }
    match fs::symlink_metadata(&original_path) {
        Ok(original) if original.file_type().is_file() && !original.file_type().is_symlink() => {
            Ok(Some(metadata))
        }
        Ok(_) => Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn load_backup(
    paths: &Paths,
    project: &Project,
    target: &Path,
) -> Result<Option<(BackupMetadata, Vec<u8>)>> {
    let Some(metadata) = backup_metadata(paths, project, target)? else {
        return Ok(None);
    };
    let bytes = fs::read(backup_dir(paths, project).join("original"))?;
    Ok(Some((metadata, bytes)))
}

fn relative_string(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn file_mode(path: &Path) -> Result<u32> {
    let metadata = fs::metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        Ok(metadata.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        Ok(0o644)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GlobalConfig, NewProject, SupervisorConfig};

    fn fixture(profile: Profile, target: &str, contents: &str) -> (PathBuf, Paths, Project) {
        let base = std::env::temp_dir().join(format!("leamp-cms-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        let source = base.join("site");
        let target_path = source.join(target);
        std::fs::create_dir_all(target_path.parent().unwrap()).unwrap();
        std::fs::write(&target_path, contents).unwrap();
        let project = Project::from_new(
            NewProject {
                path: source,
                name: Some("cms".into()),
                hostname: Some("cms.test".into()),
                additional_domains: None,
                web_port: None,
                database_port: Some(33_123),
                document_root: Some(PathBuf::from(".")),
                profile: Some(profile),
                web_server: None,
                php: None,
                composer: None,
                node: None,
                database: Some(Database::Mariadb),
                cache: None,
                supervisor: SupervisorConfig::default(),
                cron: Vec::new(),
                cron_preset: false,
                clear_cron: false,
                mail: false,
                php_settings: None,
                xdebug_enabled: None,
                autostart: false,
            },
            &GlobalConfig::default(),
        )
        .unwrap();
        (base, paths, project)
    }

    #[test]
    fn wordpress_apply_backup_remove_and_rollback_roundtrip() {
        let original = "<?php\n/**\n * The base configuration for WordPress\n */\n// ** Database settings ** //\ndefine( 'DB_NAME', 'database_name_here' );\ndefine( 'DB_USER', 'username_here' );\ndefine( 'DB_PASSWORD', 'password_here' );\ndefine( 'DB_HOST', 'localhost' );\ndefine( 'DB_CHARSET', 'utf8' );\n/* That's all, stop editing! Happy publishing. */\nrequire_once ABSPATH . 'wp-settings.php';\n";
        let (base, paths, project) = fixture(Profile::Wordpress, "wp-config.php", original);
        let report = inspect(&paths, &project).unwrap();
        assert!(report.applicable);
        assert!(!report.applied);
        assert!(report.block.contains("getenv('LEAMP_DB_NAME')"));
        assert!(!report.backup_available);

        let applied = apply(&paths, &project).unwrap();
        assert!(applied.applied);
        assert!(applied.backup_available);
        let content = std::fs::read_to_string(project.path.join("wp-config.php")).unwrap();
        assert!(content.contains(BEGIN_MARKER));
        assert!(content.contains("define('DB_NAME', getenv('LEAMP_DB_NAME'))"));
        assert!(!content.contains("\ndefine( 'DB_NAME'"));
        assert!(content.contains("// LEAMP-ORIGINAL: define( 'DB_NAME', 'database_name_here' );"));
        assert!(content.contains("define( 'DB_CHARSET', 'utf8' );"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let dir = backup_dir(&paths, &project);
            assert_eq!(
                std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                std::fs::metadata(dir.join("original"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        };

        let removed = remove(&paths, &project).unwrap();
        assert!(!removed.applied);
        assert!(removed.backup_available);
        let content = std::fs::read_to_string(project.path.join("wp-config.php")).unwrap();
        assert!(!content.contains(BEGIN_MARKER));
        assert!(content.contains("define( 'DB_NAME', 'database_name_here' );"));
        assert!(content.contains("define( 'DB_HOST', 'localhost' );"));
        assert_eq!(content, original);

        let rolled_back = rollback(&paths, &project).unwrap();
        assert!(rolled_back.message.contains("Restored"));
        assert_eq!(
            std::fs::read_to_string(project.path.join("wp-config.php")).unwrap(),
            original
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn wordpress_without_database_definitions_inserts_before_settings_load() {
        let original = "<?php\n/* That's all, stop editing! Happy publishing. */\nrequire_once ABSPATH . 'wp-settings.php';\n";
        let (base, paths, project) = fixture(Profile::Wordpress, "wp-config.php", original);
        apply(&paths, &project).unwrap();
        let content = std::fs::read_to_string(project.path.join("wp-config.php")).unwrap();
        let block = content.find(BEGIN_MARKER).unwrap();
        let marker = content.find("That's all, stop editing").unwrap();
        assert!(block < marker);
        remove(&paths, &project).unwrap();
        assert_eq!(
            std::fs::read_to_string(project.path.join("wp-config.php")).unwrap(),
            original
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn drupal_and_processwire_append_before_php_closing_tag() {
        for (profile, target, expected) in [
            (
                Profile::Drupal,
                "sites/default/settings.php",
                "$databases['default']['default']",
            ),
            (Profile::ProcessWire, "site/config.php", "$config->dbName"),
        ] {
            let original = "<?php\n// existing settings\n?>\n";
            let (base, paths, project) = fixture(profile, target, original);
            apply(&paths, &project).unwrap();
            let content = std::fs::read_to_string(project.path.join(target)).unwrap();
            assert!(content.contains(expected));
            let block = content.find(BEGIN_MARKER).unwrap();
            let closing = content.find("?>").unwrap();
            assert!(block < closing);
            let second = apply(&paths, &project).unwrap();
            assert!(second.message.contains("already up to date"));
            if profile == Profile::Drupal {
                let mut updated = project.clone();
                updated.database = Database::Postgres;
                let updated_report = apply(&paths, &updated).unwrap();
                assert!(updated_report.message.contains("updated"));
                let content = std::fs::read_to_string(project.path.join(target)).unwrap();
                assert_eq!(content.matches(BEGIN_MARKER).count(), 1);
                assert!(content.contains("'driver' => 'pgsql'"));
            }
            remove(&paths, &project).unwrap();
            let content = std::fs::read_to_string(project.path.join(target)).unwrap();
            assert!(!content.contains(BEGIN_MARKER));
            if profile == Profile::ProcessWire {
                assert_eq!(content, original);
            } else {
                assert!(content.contains("<?php"));
            }
            std::fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn missing_target_or_database_reports_not_applicable() {
        let (base, paths, mut project) =
            fixture(Profile::Drupal, "sites/default/settings.php", "<?php\n");
        std::fs::remove_file(project.path.join("sites/default/settings.php")).unwrap();
        let report = inspect(&paths, &project).unwrap();
        assert!(!report.applicable);
        assert!(!report.target_exists);
        apply(&paths, &project).unwrap_err();

        let (base2, paths2, mut project2) = fixture(Profile::Wordpress, "wp-config.php", "<?php\n");
        project2.database = Database::None;
        let report = inspect(&paths2, &project2).unwrap();
        assert!(!report.applicable);
        assert_eq!(report.block, "");
        apply(&paths2, &project2).unwrap_err();

        project.profile = Profile::GenericPhp;
        let report = inspect(&paths, &project).unwrap();
        assert!(!report.applicable);
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(base2).unwrap();
    }

    #[test]
    fn malformed_markers_and_unsafe_targets_are_rejected() {
        let (base, paths, project) = fixture(
            Profile::Wordpress,
            "wp-config.php",
            "<?php\n// BEGIN LEAMP MANAGED DATABASE\n",
        );
        inspect(&paths, &project).unwrap_err();
        apply(&paths, &project).unwrap_err();
        std::fs::remove_dir_all(base).unwrap();

        #[cfg(unix)]
        {
            let (base, paths, project) = fixture(Profile::Wordpress, "wp-config.php", "<?php\n");
            let outside = base.join("outside.php");
            std::fs::write(&outside, "<?php\n").unwrap();
            std::fs::remove_file(project.path.join("wp-config.php")).unwrap();
            std::os::unix::fs::symlink(&outside, project.path.join("wp-config.php")).unwrap();
            inspect(&paths, &project).unwrap_err();
            std::fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn backup_is_bound_to_the_managed_target() {
        let (base, paths, project) = fixture(Profile::Wordpress, "wp-config.php", "<?php\n");
        apply(&paths, &project).unwrap();
        assert!(inspect(&paths, &project).unwrap().backup_available);
        let mut changed = project.clone();
        changed.document_root = PathBuf::from("public");
        assert!(!inspect(&paths, &changed).unwrap().backup_available);
        rollback(&paths, &changed).unwrap_err();
        std::fs::remove_dir_all(base).unwrap();
    }
}
