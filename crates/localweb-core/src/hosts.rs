//! Transforms the exact `Local Web` block in `/etc/hosts`.
//!
//! All functions preserve content outside the managed marker pair and reject malformed blocks.

use crate::{LocalWebError, Paths, Result, validate_domain};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    net::Ipv4Addr,
    path::Path,
};

/// Starts the Local Web-owned hosts section.
pub const BEGIN: &str = "# BEGIN LOCAL WEB - DO NOT EDIT";
/// Ends the Local Web-owned hosts section.
pub const END: &str = "# END LOCAL WEB";
/// Marker written by releases before the product name was normalized.
const LEGACY_BEGIN: &str = "# BEGIN LOCALWEB - DO NOT EDIT";
/// Closing marker written by releases before the product name was normalized.
const LEGACY_END: &str = "# END LOCALWEB";

/// Stable gateway address used to isolate Linux from services on `127.0.0.1`.
#[cfg(all(unix, not(target_os = "macos")))]
pub const DEFAULT_GATEWAY_ADDRESS: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
/// Default gateway address on platforms without Linux's dedicated loopback policy.
#[cfg(any(not(unix), target_os = "macos"))]
pub const DEFAULT_GATEWAY_ADDRESS: Ipv4Addr = Ipv4Addr::LOCALHOST;

/// Strict payload accepted by the privileged helper when synchronizing hosts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostsSync {
    /// Loopback address owned by the `Local Web` gateway.
    pub address: Ipv4Addr,
    /// Exact project hostnames that `Local Web` manages.
    pub domains: Vec<String>,
}

/// Cross-process lock that serializes read-modify-write hosts synchronization.
///
/// CLI and MCP invocations share one lock file, so a stale project snapshot
/// cannot overwrite a newer synchronized block.
#[derive(Debug)]
pub struct HostsSyncLock {
    file: File,
}

impl HostsSyncLock {
    /// Acquires the per-user lock, waiting for another `Local Web` process.
    ///
    /// # Errors
    ///
    /// Returns an error when the lock file cannot be opened or locked.
    pub fn acquire(paths: &Paths) -> Result<Self> {
        let file = open_lock(&paths.state.join("hosts-sync.lock"))?;
        file.lock()?;
        Ok(Self { file })
    }

    /// Acquires the lock without blocking, returning `None` while it is busy.
    ///
    /// # Errors
    ///
    /// Returns an error when opening or locking the lock file fails.
    pub fn try_acquire(paths: &Paths) -> Result<Option<Self>> {
        let file = open_lock(&paths.state.join("hosts-sync.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

impl Drop for HostsSyncLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn open_lock(path: &Path) -> Result<File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?)
}

/// Replaces the managed hosts section with exact loopback mappings.
///
/// Hostnames are validated, deduplicated, sorted, and mapped only to `127.0.0.1`.
/// Every line outside the `Local Web` block is preserved.
///
/// # Errors
///
/// Returns an error for invalid hostnames or malformed `Local Web` marker pairs.
pub fn transform_hosts(existing: &str, domains: &[String]) -> Result<String> {
    transform_hosts_at(existing, Ipv4Addr::LOCALHOST, domains)
}

/// Replaces the managed hosts section with exact mappings to one loopback address.
///
/// # Errors
///
/// Returns an error for a non-loopback address, invalid hostnames, or malformed
/// `Local Web` marker pairs.
pub fn transform_hosts_at(existing: &str, address: Ipv4Addr, domains: &[String]) -> Result<String> {
    if !address.is_loopback() {
        return Err(LocalWebError::Config(format!(
            "Local Web host mappings require an IPv4 loopback address, got {address}"
        )));
    }
    let mut names = BTreeSet::new();
    for domain in domains {
        validate_domain(domain)?;
        names.insert(domain.as_str());
    }
    let mut output = remove_managed_block(existing)?;
    output.push_str(BEGIN);
    output.push('\n');
    for name in names {
        output.push_str(&address.to_string());
        output.push(' ');
        output.push_str(name);
        output.push('\n');
    }
    output.push_str(END);
    output.push('\n');
    Ok(output)
}

/// Removes the managed hosts section while preserving all other lines.
///
/// # Errors
///
/// Returns an error when marker pairs are duplicated, unmatched, or unterminated.
pub fn remove_managed_block(existing: &str) -> Result<String> {
    let mut output = String::new();
    let mut in_block = false;
    let mut seen_block = false;
    for line in existing.lines() {
        if !in_block && (line == BEGIN || line == LEGACY_BEGIN) {
            if seen_block {
                return Err(LocalWebError::Config(
                    "multiple Local Web hosts blocks".into(),
                ));
            }
            in_block = true;
            seen_block = true;
            continue;
        }
        if in_block && (line == END || line == LEGACY_END) {
            in_block = false;
            continue;
        }
        if !in_block {
            if line == END || line == LEGACY_END {
                return Err(LocalWebError::Config(
                    "unmatched Local Web hosts block end".into(),
                ));
            }
            output.push_str(line);
            output.push('\n');
        }
    }
    if in_block {
        return Err(LocalWebError::Config(
            "unterminated Local Web hosts block".into(),
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_other_lines_and_replaces_only_managed_block() {
        let original = "127.0.0.1 localhost\n# custom\n1.2.3.4 public.dev\n# BEGIN LOCAL WEB - DO NOT EDIT\n127.0.0.1 old.dev\n# END LOCAL WEB\n::1 localhost\n";
        let result = transform_hosts(original, &["new.dev".into(), "second.test".into()]).unwrap();
        assert!(result.contains("1.2.3.4 public.dev\n"));
        assert!(result.contains("::1 localhost\n"));
        assert!(!result.contains("old.dev"));
        assert!(result.contains("127.0.0.1 new.dev\n"));
        assert!(result.contains(BEGIN));
        assert!(!result.contains(LEGACY_BEGIN));
        assert_eq!(
            transform_hosts(&result, &["new.dev".into(), "second.test".into()]).unwrap(),
            result
        );
    }

    #[test]
    fn replaces_a_legacy_managed_block_without_touching_other_lines() {
        let original = "127.0.0.1 localhost\n# BEGIN LOCALWEB - DO NOT EDIT\n127.0.0.1 old.dev\n# END LOCALWEB\n::1 localhost\n";
        let result = transform_hosts(original, &["new.dev".into()]).unwrap();
        assert!(result.contains("127.0.0.1 localhost\n::1 localhost\n"));
        assert!(!result.contains("old.dev"));
        assert!(result.contains(BEGIN));
        assert!(!result.contains(LEGACY_BEGIN));
    }
    #[test]
    fn rejects_injection_and_malformed_blocks() {
        transform_hosts("", &["a.dev\n0.0.0.0 evil.dev".into()]).unwrap_err();
        transform_hosts(BEGIN, &[]).unwrap_err();
        transform_hosts(END, &[]).unwrap_err();
        transform_hosts_at("", Ipv4Addr::new(192, 0, 2, 1), &["safe.dev".into()]).unwrap_err();
    }

    #[test]
    fn supports_a_dedicated_loopback_without_touching_other_entries() {
        let original = "127.0.0.1 localhost\n127.0.0.1 external.test\n";
        let result =
            transform_hosts_at(original, Ipv4Addr::new(127, 0, 0, 2), &["site.dev".into()])
                .unwrap();
        assert!(result.contains("127.0.0.1 external.test\n"));
        assert!(result.contains("127.0.0.2 site.dev\n"));
    }

    #[test]
    fn removes_only_the_managed_block() {
        let original = "127.0.0.1 localhost\n# BEGIN LOCAL WEB - DO NOT EDIT\n127.0.0.1 demo.dev\n# END LOCAL WEB\n::1 localhost\n";
        assert_eq!(
            remove_managed_block(original).unwrap(),
            "127.0.0.1 localhost\n::1 localhost\n"
        );
    }

    #[test]
    fn hosts_sync_lock_is_exclusive_across_callers() {
        let root = std::env::temp_dir().join(format!(
            "lw-hosts-lock-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        ));
        let paths = Paths {
            config: root.join("c"),
            data: root.join("d"),
            state: root.join("s"),
            runtime: root.join("r"),
        };
        let first = HostsSyncLock::try_acquire(&paths).unwrap().unwrap();
        assert!(HostsSyncLock::try_acquire(&paths).unwrap().is_none());
        drop(first);
        let second = HostsSyncLock::try_acquire(&paths).unwrap();
        assert!(second.is_some());
        drop(second);
        std::fs::remove_dir_all(root).unwrap();
    }
}
