//! Discovers and tails LEAMP-owned log files.

use crate::{LeampError, Paths, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read as _, Seek as _, SeekFrom},
    path::{Component, Path, PathBuf},
};

/// Maximum number of lines returned by one tail request.
pub const MAX_TAIL_LINES: usize = 2_000;
/// Default number of lines returned by clients that do not choose a limit.
pub const DEFAULT_TAIL_LINES: usize = 200;
/// Size of one backwards read while collecting a tail.
const TAIL_CHUNK_BYTES: usize = 16 * 1024;

/// One regular file below the managed log directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Path relative to the log directory, using `/` separators.
    pub file: String,
    /// File size in bytes.
    pub bytes: u64,
}

/// The last requested lines of one managed log file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogTail {
    /// Path relative to the log directory, using `/` separators.
    pub file: String,
    /// Returned lines joined by newlines.
    pub content: String,
    /// Number of lines in `content`.
    pub returned_lines: usize,
    /// Whether earlier lines exist before the returned tail.
    pub truncated: bool,
    /// File size in bytes.
    pub bytes: u64,
}

/// Lists every regular file below `paths.state/logs`, sorted by path.
///
/// Missing log directories are reported as empty. Symbolic links are skipped
/// so listing cannot escape the managed directory.
///
/// # Errors
///
/// Returns an error when the log directory or one of its entries cannot be read.
pub fn list(paths: &Paths) -> Result<Vec<LogEntry>> {
    let root = paths.state.join("logs");
    let metadata = match fs::symlink_metadata(&root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    if !metadata.file_type().is_dir() {
        return Err(LeampError::Config(format!(
            "log path is not a directory: {}",
            root.display()
        )));
    }
    let mut entries = Vec::new();
    collect(&root, &root, &mut entries)?;
    entries.sort_by(|left, right| left.file.cmp(&right.file));
    Ok(entries)
}

fn collect(root: &Path, directory: &Path, entries: &mut Vec<LogEntry>) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            collect(root, &path, entries)?;
        } else if metadata.is_file() {
            let relative = path.strip_prefix(root).map_err(|error| {
                LeampError::Config(format!(
                    "log entry is outside the log directory: {}: {error}",
                    path.display()
                ))
            })?;
            let file = relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            entries.push(LogEntry {
                file,
                bytes: metadata.len(),
            });
        }
    }
    Ok(())
}

/// Reads up to `lines` lines from the end of one managed log file.
///
/// `file` must be a relative path inside `paths.state/logs`. Links, parent
/// components, and absolute paths are rejected.
///
/// # Errors
///
/// Returns an error for invalid paths, missing files, or read failures.
pub fn tail(paths: &Paths, file: &str, lines: usize) -> Result<LogTail> {
    let relative = safe_relative(file)?;
    let root = paths.state.join("logs");
    let candidate = root.join(&relative);
    let metadata = fs::symlink_metadata(&candidate)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(LeampError::Config(format!(
            "log path is not a regular file: {file}"
        )));
    }
    let canonical_root = root.canonicalize()?;
    let canonical_file = candidate.canonicalize()?;
    if !canonical_file.starts_with(&canonical_root) {
        return Err(LeampError::Config(format!(
            "log path escapes the log directory: {file}"
        )));
    }
    let limit = lines.clamp(1, MAX_TAIL_LINES);
    let size = metadata.len();
    let mut handle = File::open(&canonical_file)?;
    let mut buffer = Vec::new();
    let mut position = size;
    let mut truncated = false;
    while position > 0 {
        let chunk_len = usize::try_from(position.min(TAIL_CHUNK_BYTES as u64))
            .map_err(|_overflow| LeampError::Config("log file is too large".into()))?;
        position -= chunk_len as u64;
        handle.seek(SeekFrom::Start(position))?;
        let mut chunk = vec![0_u8; chunk_len];
        handle.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&buffer);
        buffer = chunk;
        let mut newlines = 0_usize;
        for byte in &buffer {
            if *byte == b'\n' {
                newlines += 1;
            }
        }
        if newlines > limit {
            truncated = position > 0;
            break;
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(limit);
    if start > 0 {
        truncated = true;
    }
    let tail = &all[start..];
    Ok(LogTail {
        file: normalized_relative(&relative),
        content: tail.join("\n"),
        returned_lines: tail.len(),
        truncated,
        bytes: size,
    })
}

fn safe_relative(file: &str) -> Result<PathBuf> {
    if file.is_empty() || file.contains('\0') || file.contains('\\') {
        return Err(LeampError::Config(format!("invalid log file: {file}")));
    }
    let path = Path::new(file);
    if path.is_absolute() {
        return Err(LeampError::Config(format!(
            "log file must be relative to the log directory: {file}"
        )));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) if !part.is_empty() => clean.push(part),
            _ => {
                return Err(LeampError::Config(format!(
                    "log file must stay inside the log directory: {file}"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(LeampError::Config(format!("invalid log file: {file}")));
    }
    Ok(clean)
}

fn normalized_relative(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (PathBuf, Paths) {
        let base = std::env::temp_dir().join(format!("leamp-logs-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        std::fs::create_dir_all(paths.state.join("logs/xdebug/demo")).unwrap();
        (base, paths)
    }

    #[test]
    fn lists_top_level_and_nested_logs_with_forward_slashes() {
        let (base, paths) = fixture();
        std::fs::write(paths.state.join("logs/nginx-error.log"), "one\ntwo\n").unwrap();
        std::fs::write(paths.state.join("logs/xdebug/demo/trace.xt"), "trace\n").unwrap();
        let entries = list(&paths).unwrap();
        assert_eq!(
            entries,
            vec![
                LogEntry {
                    file: "nginx-error.log".into(),
                    bytes: 8
                },
                LogEntry {
                    file: "xdebug/demo/trace.xt".into(),
                    bytes: 6
                },
            ]
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn missing_log_directory_is_empty() {
        let (base, paths) = fixture();
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(list(&paths).unwrap(), Vec::new());
    }

    #[test]
    fn tail_returns_only_the_requested_lines_and_marks_truncation() {
        let (base, paths) = fixture();
        let content = format!(
            "{}\n",
            (1..=50)
                .map(|line| format!("line-{line}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        std::fs::write(paths.state.join("logs/app.log"), &content).unwrap();
        let result = tail(&paths, "app.log", 3).unwrap();
        assert_eq!(result.content, "line-48\nline-49\nline-50");
        assert_eq!(result.returned_lines, 3);
        assert!(result.truncated);
        assert_eq!(result.bytes, content.len() as u64);

        let all = tail(&paths, "app.log", 100).unwrap();
        assert_eq!(all.returned_lines, 50);
        assert!(!all.truncated);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn tail_handles_files_larger_than_one_read_chunk() {
        let (base, paths) = fixture();
        let content = format!(
            "{}\n",
            (1..=5_000)
                .map(|line| format!("entry-{line:05} {}", "x".repeat(16)))
                .collect::<Vec<_>>()
                .join("\n")
        );
        std::fs::write(paths.state.join("logs/large.log"), &content).unwrap();
        let tail = tail(&paths, "large.log", 2).unwrap();
        assert_eq!(tail.returned_lines, 2);
        let lines = tail.content.lines().collect::<Vec<_>>();
        assert!(lines[0].starts_with("entry-04999 "));
        assert!(lines[1].starts_with("entry-05000 "));
        assert!(tail.truncated);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn tail_rejects_absolute_parent_and_unknown_paths() {
        let (base, paths) = fixture();
        std::fs::write(paths.state.join("logs/app.log"), "ok\n").unwrap();
        for path in ["../state/logs/app.log", "/etc/passwd", "a/../../b", ""] {
            tail(&paths, path, 10).unwrap_err();
        }
        tail(&paths, "missing.log", 10).unwrap_err();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn list_and_tail_ignore_symbolic_links() {
        let (base, paths) = fixture();
        let outside = base.join("outside.log");
        std::fs::write(&outside, "secret\n").unwrap();
        std::os::unix::fs::symlink(&outside, paths.state.join("logs/link.log")).unwrap();
        assert_eq!(list(&paths).unwrap(), Vec::<LogEntry>::new());
        tail(&paths, "link.log", 10).unwrap_err();
        std::fs::remove_dir_all(base).unwrap();
    }
}
