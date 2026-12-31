//! Defines shared `LEAMP` models, validation, paths, and daemon protocol.

use chrono::{DateTime, Utc};
use database::{CompressionFormat, DatabaseOperationResult, DatabaseSnapshot, SnapshotSelector};
pub use project_folders::{ProjectFolder, ProjectFolderSummary, ProjectFolders};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
pub use uuid::Uuid;

pub mod certificate;
pub mod cms;
pub mod copy;
pub mod database;
pub mod hosts;
pub mod logs;
pub mod platform;
pub mod privilege;
pub mod process;
pub mod project_folders;
pub mod projects;
pub mod runtime;
pub mod service;
pub mod transport;
#[cfg(windows)]
pub(crate) mod windows_ipc;

/// Version of the daemon wire protocol; peers must match exactly.
pub const PROTOCOL_VERSION: u32 = 1;
/// Supported configuration schema; files with other versions are rejected.
pub const CONFIG_SCHEMA: u32 = 1;
/// PHP releases the project form offers, oldest first.
pub const PHP_VERSIONS: [&str; 6] = ["8.0", "8.1", "8.2", "8.3", "8.4", "8.5"];
/// Largest accepted protocol frame; longer requests are rejected unread.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Every failure the shared library can report.
///
/// The enum is non-exhaustive; use [`LeampError::code`] for the stable
/// protocol code instead of matching on variants.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum LeampError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("Invalid settings: {0}")]
    Config(String),
    #[error("Project not found: {0}")]
    ProjectNotFound(String),
    #[error("Local domain already in use: {0}")]
    DomainConflict(String),
    #[error("Local domain needs syncing: {0}")]
    HostMapping(String),
    #[error("Runtime not installed: {0}")]
    RuntimeNotInstalled(String),
    #[error("Service failed: {0}")]
    Service(String),
    #[error("LEAMP connection error: {0}")]
    Protocol(String),
}

impl LeampError {
    /// Returns the stable protocol code for this error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "IoError",
            Self::Config(_) => "InvalidConfiguration",
            Self::ProjectNotFound(_) => "ProjectNotFound",
            Self::DomainConflict(_) => "DomainConflict",
            Self::HostMapping(_) => "HostMappingError",
            Self::RuntimeNotInstalled(_) => "RuntimeNotInstalled",
            Self::Service(_) => "ServiceStartFailed",
            Self::Protocol(_) => "ProtocolError",
        }
    }
}

/// Result type for `LEAMP` operations.
pub type Result<T> = std::result::Result<T, LeampError>;

/// Returns the effective POSIX user id of the current process.
#[cfg(unix)]
#[must_use]
pub fn current_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and always succeeds.
    unsafe { libc::geteuid() }
}

/// Per-user directories `LEAMP` reads and writes.
#[derive(Debug, Clone)]
pub struct Paths {
    /// Project definitions and rendered configuration.
    pub config: PathBuf,
    /// Managed runtimes, certificates, and database clusters.
    pub data: PathBuf,
    /// Logs and state owned by the daemon.
    pub state: PathBuf,
    /// User-scoped socket and generated service files.
    pub runtime: PathBuf,
}

/// Reuses the current directory when present; otherwise renames the newest
/// legacy directory once and falls back to it if the rename fails.
fn adopt_directory(current: PathBuf, legacy: PathBuf) -> PathBuf {
    if current.exists() || !legacy.exists() {
        return current;
    }
    match std::fs::rename(&legacy, &current) {
        Ok(()) => current,
        Err(_) => legacy,
    }
}

impl Paths {
    /// Resolves the current user's XDG directories.
    ///
    /// # Errors
    ///
    /// Returns an error when `HOME` or `XDG_RUNTIME_DIR` is unavailable.
    #[cfg(unix)]
    pub fn discover() -> Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| LeampError::Config("HOME is unset".into()))?;
        let xdg = |key: &str, fallback: &str| {
            let base = std::env::var_os(key).map_or_else(|| home.join(fallback), PathBuf::from);
            adopt_directory(base.join("leamp"), base.join("localweb"))
        };
        let runtime_root = Self::runtime_root()?;
        let runtime = adopt_directory(runtime_root.join("leamp"), runtime_root.join("localweb"));
        Ok(Self {
            config: xdg("XDG_CONFIG_HOME", ".config"),
            data: xdg("XDG_DATA_HOME", ".local/share"),
            state: xdg("XDG_STATE_HOME", ".local/state"),
            runtime,
        })
    }

    /// Resolves the per-user directories under `%LOCALAPPDATA%`.
    ///
    /// # Errors
    ///
    /// Returns an error when `LOCALAPPDATA` is unavailable.
    #[cfg(windows)]
    pub fn discover() -> Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| LeampError::Config("LOCALAPPDATA is unset".into()))?;
        let current = base.join("LEAMP");
        // Move the pre-rename data root once, preferring the most recent
        // legacy generation. If the rename fails, keep using the old directory
        // so an upgrade never appears to lose its projects.
        let root = if current.exists() {
            current
        } else {
            let legacy = ["Local Web", "LocalWeb"]
                .into_iter()
                .map(|name| base.join(name))
                .find(|path| path.exists());
            legacy.map_or_else(
                || current.clone(),
                |path| adopt_directory(current.clone(), path),
            )
        };
        let runtime = std::env::var_os("LEAMP_RUNTIME_DIR")
            .or_else(|| std::env::var_os("LOCALWEB_RUNTIME_DIR"))
            .map_or_else(
                || {
                    let temp = std::env::temp_dir();
                    adopt_directory(temp.join("leamp"), temp.join("localweb"))
                },
                PathBuf::from,
            );
        Ok(Self {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime,
        })
    }

    /// Resolves the per-user runtime directory that hosts sockets and service files.
    ///
    /// # Errors
    ///
    /// Returns an error when no per-user runtime location is available.
    #[cfg(all(unix, not(target_os = "macos")))]
    fn runtime_root() -> Result<PathBuf> {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok_or_else(|| {
                LeampError::Config(
                    "XDG_RUNTIME_DIR is unset; a user systemd session is required".into(),
                )
            })
    }

    /// macOS has no `XDG_RUNTIME_DIR`; `$TMPDIR` is per-user with private permissions.
    ///
    /// # Errors
    ///
    /// Returns an error when neither environment variable is available.
    #[cfg(target_os = "macos")]
    fn runtime_root() -> Result<PathBuf> {
        std::env::var_os("XDG_RUNTIME_DIR")
            .or_else(|| std::env::var_os("TMPDIR"))
            .map(PathBuf::from)
            .ok_or_else(|| {
                LeampError::Config(
                    "neither XDG_RUNTIME_DIR nor TMPDIR is set; cannot place the runtime socket"
                        .into(),
                )
            })
    }

    /// Creates private application directories with user-only permissions.
    ///
    /// # Errors
    ///
    /// Returns an error when a directory cannot be created or secured.
    pub fn create(&self) -> Result<()> {
        for path in [
            &self.config,
            &self.config.join("projects"),
            &self.config.join("generated"),
            &self.data,
            &self.data.join("runtimes"),
            &self.data.join("certs"),
            &self.data.join("databases"),
            &self.state,
            &self.state.join("logs"),
            &self.runtime,
            &self.runtime.join("php"),
            &self.runtime.join("services"),
        ] {
            fs::create_dir_all(path)?;
            #[cfg(unix)]
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// Returns the daemon endpoint path; a socket file on Unix and a named
    /// pipe on Windows.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        #[cfg(unix)]
        {
            self.runtime.join("leamp.sock")
        }
        #[cfg(windows)]
        {
            // Binding and connecting fail closed if native identity cannot be
            // read. Keep a displayable path for diagnostics in that case.
            windows_ipc::pipe_name()
                .unwrap_or_else(|_| PathBuf::from(r"\\.\pipe\leamp-identity-unavailable"))
        }
    }

    /// Returns the configuration file path for `id`.
    #[must_use]
    pub fn project_file(&self, id: Uuid) -> PathBuf {
        self.config.join("projects").join(format!("{id}.toml"))
    }
}

/// Global defaults and user-level behaviour for every project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalConfig {
    /// Schema version of this file.
    pub schema_version: u32,
    /// User-level behaviour switches.
    pub general: GeneralConfig,
    /// Defaults copied into new projects.
    pub defaults: Defaults,
}

/// User-level behaviour shared by every project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    /// Domain suffix appended to generated hostnames.
    pub domain_suffix: String,
    /// Whether new projects are served over HTTPS.
    pub https: bool,
    /// Whether the daemon starts auto-start projects on login.
    pub autostart: bool,
}

/// Default service selection for new projects.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Defaults {
    /// Web server used unless overridden.
    pub web_server: WebServer,
    /// PHP version used unless overridden.
    pub php: String,
    /// Database engine used unless overridden.
    pub database: Database,
    /// Cache engine used unless overridden.
    pub cache: Cache,
    /// Composer version used unless overridden; only `2` is supported.
    pub composer: String,
    /// Node.js major version used unless overridden.
    #[serde(default = "default_node_version")]
    pub node: String,
}

fn default_node_version() -> String {
    "24".into()
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA,
            general: GeneralConfig {
                domain_suffix: "dev".into(),
                https: true,
                autostart: false,
            },
            defaults: Defaults {
                web_server: WebServer::Nginx,
                php: "8.5".into(),
                database: Database::None,
                cache: Cache::None,
                composer: "2".into(),
                node: default_node_version(),
            },
        }
    }
}

impl GlobalConfig {
    /// Loads the global configuration without creating a missing file.
    ///
    /// Returns `None` when `config.toml` does not exist. Existing files are
    /// validated with the same schema and domain checks as [`Self::load_or_create`].
    ///
    /// # Errors
    ///
    /// Returns an error for invalid settings or filesystem failures.
    pub fn load(paths: &Paths) -> Result<Option<Self>> {
        let file = paths.config.join("config.toml");
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let value: Self = toml::from_str(&text).map_err(|e| LeampError::Config(e.to_string()))?;
        if value.schema_version != CONFIG_SCHEMA {
            return Err(LeampError::Config(format!(
                "unsupported schema version {}",
                value.schema_version
            )));
        }
        validate_domain(&format!("project.{}", value.general.domain_suffix))?;
        Ok(Some(value))
    }

    /// Loads the global configuration or creates a secure default.
    ///
    /// # Errors
    ///
    /// Returns an error for unsupported schemas, invalid settings, or filesystem failures.
    pub fn load_or_create(paths: &Paths) -> Result<Self> {
        if let Some(value) = Self::load(paths)? {
            return Ok(value);
        }
        let file = paths.config.join("config.toml");
        let default = Self::default();
        atomic_write(
            &file,
            toml::to_string_pretty(&default)
                .map_err(|e| LeampError::Config(e.to_string()))?
                .as_bytes(),
            0o600,
        )?;
        Ok(default)
    }
}

/// Marker recording whether the mandatory setup steps completed.
const SETUP_MARKER_FILE: &str = "setup-state";

/// Returns the path of the setup state marker.
#[must_use]
pub fn setup_marker(paths: &Paths) -> PathBuf {
    paths.state.join(SETUP_MARKER_FILE)
}

/// Marker recording that the last completed shutdown stopped all LEAMP
/// services successfully. Any daemon start clears it before doing work.
const CLEAN_SHUTDOWN_FILE: &str = "clean-shutdown";

/// Returns whether the last completed daemon lifecycle ended with a verified
/// clean service shutdown.
#[must_use]
pub fn shutdown_completed_cleanly(paths: &Paths) -> bool {
    fs::read_to_string(paths.state.join(CLEAN_SHUTDOWN_FILE))
        .is_ok_and(|value| value.trim() == "clean")
}

/// Records a verified clean service shutdown.
///
/// # Errors
///
/// Returns an error when the state directory or marker cannot be written.
pub fn mark_shutdown_clean(paths: &Paths) -> Result<()> {
    atomic_write(&paths.state.join(CLEAN_SHUTDOWN_FILE), b"clean\n", 0o600)
}

/// Clears the clean-shutdown marker when daemon activity begins.
///
/// # Errors
///
/// Returns an error when an existing marker cannot be removed.
pub fn clear_shutdown_marker(paths: &Paths) -> Result<()> {
    match fs::remove_file(paths.state.join(CLEAN_SHUTDOWN_FILE)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn setup_state(paths: &Paths) -> &'static str {
    match fs::read_to_string(setup_marker(paths))
        .ok()
        .as_deref()
        .map(str::trim)
    {
        Some("complete") => "complete",
        Some("required") => "required",
        _ => "missing",
    }
}

/// Whether setup completed and its configuration and CA material are valid.
///
/// Legacy installations without a setup state file are inferred from valid
/// configuration and CA material and migrated by daemon startup.
#[must_use]
pub fn setup_complete(paths: &Paths) -> bool {
    let valid = GlobalConfig::load(paths).ok().flatten().is_some()
        && certificate::CaPaths::new(paths).ca_pair_is_valid();
    valid && setup_state(paths) != "required"
}

/// Whether an existing installation predates the setup state marker.
#[must_use]
pub fn legacy_setup_complete(paths: &Paths) -> bool {
    setup_state(paths) == "missing"
        && GlobalConfig::load(paths).ok().flatten().is_some()
        && certificate::CaPaths::new(paths).ca_pair_is_valid()
}

/// Records a completed setup after every mandatory step succeeded.
///
/// # Errors
///
/// Returns an error when the marker cannot be written atomically.
pub fn mark_setup_complete(paths: &Paths) -> Result<()> {
    atomic_write(&setup_marker(paths), b"complete\n", 0o600)
}

/// Records that the daemon started without a completed setup.
///
/// # Errors
///
/// Returns an error when the marker cannot be written atomically.
pub fn mark_setup_required(paths: &Paths) -> Result<()> {
    atomic_write(&setup_marker(paths), b"required\n", 0o600)
}

/// Web server used to serve a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebServer {
    /// Nginx with PHP-FPM.
    Nginx,
    /// Apache with PHP-FPM.
    Apache,
}

/// Database engine provisioned for a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Database {
    /// No database is provisioned.
    None,
    /// MariaDB server shared by all projects.
    Mariadb,
    /// MySQL server shared by all projects.
    Mysql,
    /// PostgreSQL server shared by all projects.
    Postgres,
    /// SQLite file inside the project.
    Sqlite,
}

/// In-memory cache provisioned for a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cache {
    /// No cache is provisioned.
    None,
    /// Redis instance scoped to the project.
    Redis,
    /// Reserved; not provisioned in this release.
    Memcached,
}

/// Detected or selected PHP application profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    /// Plain PHP site.
    GenericPhp,
    /// Laravel application.
    Laravel,
    /// Symfony application.
    Symfony,
    /// Drupal site.
    Drupal,
    /// `WordPress` site.
    Wordpress,
    /// `ProcessWire` site.
    ProcessWire,
}

/// A project-scoped long-running worker managed by the systemd user manager.
///
/// The first command element is the executable. `@php` resolves to the same
/// PHP CLI selected by the project. Every following element is passed as one
/// literal argument; no shell parses this value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupervisorConfig {
    /// Whether the worker starts and stops with the project.
    pub enabled: bool,
    /// Executable followed by literal arguments; `@php` uses the project CLI.
    pub command: Vec<String>,
}

/// A project-scoped scheduled task executed by the daemon while the project runs.
///
/// `schedule` holds five fields (`minute hour day month weekday`) using `*`,
/// steps (`*/5`), ranges (`1-5`), and comma lists. Month and weekday names are
/// not accepted; use numbers (`0` and `7` both mean Sunday). `command` follows
/// the same rules as a supervisor command: the first element is the executable
/// (`@php` resolves to the project's PHP CLI) and the rest are literal
/// arguments, never parsed through a shell.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronEntry {
    /// Whether the daemon runs this entry.
    pub enabled: bool,
    /// Five-field schedule described on the type.
    pub schedule: String,
    /// Executable followed by literal arguments; `@php` uses the project CLI.
    pub command: Vec<String>,
}

/// PHP interpreter limits applied to PHP-FPM and project CLI commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhpSettings {
    /// PHP `memory_limit`, such as `512M` or `-1`.
    #[serde(default = "default_memory_limit")]
    pub memory_limit: String,
    /// Maximum upload size accepted by PHP.
    #[serde(default = "default_upload_max_filesize")]
    pub upload_max_filesize: String,
    /// Maximum request body size accepted by PHP.
    #[serde(default = "default_post_max_size")]
    pub post_max_size: String,
    /// Maximum script execution time in seconds; `0` means unlimited.
    #[serde(default = "default_max_execution_time")]
    pub max_execution_time: u32,
    /// Whether PHP displays errors in responses.
    #[serde(default = "default_true")]
    pub display_errors: bool,
}

fn default_memory_limit() -> String {
    "512M".into()
}

fn default_upload_max_filesize() -> String {
    "64M".into()
}

fn default_post_max_size() -> String {
    "64M".into()
}

const fn default_max_execution_time() -> u32 {
    300
}

impl Default for PhpSettings {
    fn default() -> Self {
        Self {
            memory_limit: default_memory_limit(),
            upload_max_filesize: default_upload_max_filesize(),
            post_max_size: default_post_max_size(),
            max_execution_time: default_max_execution_time(),
            display_errors: true,
        }
    }
}

impl PhpSettings {
    /// Validates every PHP setting and returns a normalized copy.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed sizes, unsupported limits, or an upload
    /// limit larger than the accepted request body.
    pub fn validate(&self) -> Result<()> {
        validate_php_size(&self.memory_limit, true)?;
        validate_php_size(&self.upload_max_filesize, false)?;
        validate_php_size(&self.post_max_size, false)?;
        if self.max_execution_time > 86_400 {
            return Err(LeampError::Config(
                "max_execution_time must be between 0 and 86400 seconds".into(),
            ));
        }
        let upload = php_size_bytes(&self.upload_max_filesize)?;
        let post = php_size_bytes(&self.post_max_size)?;
        if upload > post {
            return Err(LeampError::Config(
                "upload_max_filesize must not exceed post_max_size".into(),
            ));
        }
        Ok(())
    }

    /// Returns command-line `-d` overrides shared by CLI, workers, and cron.
    #[must_use]
    pub fn cli_arguments(&self) -> Vec<String> {
        let mut arguments = Vec::new();
        for (name, value) in [
            ("memory_limit", self.memory_limit.as_str()),
            ("upload_max_filesize", self.upload_max_filesize.as_str()),
            ("post_max_size", self.post_max_size.as_str()),
        ] {
            arguments.push("-d".into());
            arguments.push(format!("{name}={value}"));
        }
        arguments.push("-d".into());
        arguments.push(format!("max_execution_time={}", self.max_execution_time));
        arguments.push("-d".into());
        arguments.push(format!(
            "display_errors={}",
            if self.display_errors { "1" } else { "0" }
        ));
        arguments
    }
}

/// Validates a PHP size shorthand such as `512M`.
fn validate_php_size(value: &str, allow_unlimited: bool) -> Result<()> {
    if allow_unlimited && value == "-1" {
        return Ok(());
    }
    if value.is_empty() || value.len() > 16 {
        return Err(LeampError::Config(format!(
            "invalid PHP size value: {value}"
        )));
    }
    let (digits, suffix) = match value.as_bytes().last() {
        Some(byte) if byte.is_ascii_alphabetic() => (&value[..value.len() - 1], Some(byte)),
        _ => (value, None),
    };
    if digits.is_empty()
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
        || suffix.is_some_and(|byte| !matches!(byte.to_ascii_lowercase(), b'k' | b'm' | b'g'))
        || digits.bytes().all(|byte| byte == b'0')
    {
        return Err(LeampError::Config(format!(
            "invalid PHP size value: {value} (use a positive number with K, M, or G)"
        )));
    }
    Ok(())
}

fn php_size_bytes(value: &str) -> Result<u64> {
    validate_php_size(value, false)?;
    let (digits, multiplier) = match value.as_bytes().last() {
        Some(b'k' | b'K') => (&value[..value.len() - 1], 1024_u64),
        Some(b'm' | b'M') => (&value[..value.len() - 1], 1024_u64.pow(2)),
        Some(b'g' | b'G') => (&value[..value.len() - 1], 1024_u64.pow(3)),
        _ => (value, 1),
    };
    digits
        .parse::<u64>()
        .ok()
        .and_then(|number| number.checked_mul(multiplier))
        .ok_or_else(|| LeampError::Config(format!("PHP size value is too large: {value}")))
}

/// Per-project Xdebug switch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XdebugSettings {
    /// Whether Xdebug debug/develop mode is enabled for web and CLI requests.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for XdebugSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Complete persisted configuration of one project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// Schema version of this file.
    pub schema_version: u32,
    /// Stable identifier used for generated files.
    pub id: Uuid,
    /// URL-safe project name.
    pub name: String,
    /// Absolute project root adopted by the user.
    pub path: PathBuf,
    /// Hostname served by the HTTPS gateway when it can bind port 443.
    pub hostname: String,
    /// Additional hostnames served by the same project and certificate.
    #[serde(default)]
    pub additional_domains: Vec<String>,
    /// Fixed loopback port serving this project over HTTP.
    #[serde(default)]
    pub web_port: Option<u16>,
    /// Fixed loopback port exposing this project's database through a proxy.
    #[serde(default)]
    pub database_port: Option<u16>,
    /// Document root relative to the project.
    pub document_root: PathBuf,
    /// Application profile.
    pub profile: Profile,
    /// Selected web server.
    pub web_server: WebServer,
    /// PHP version serving the project.
    pub php: String,
    /// Composer version; only `2` is supported.
    pub composer: String,
    /// Node.js major version for project commands.
    #[serde(default = "default_node_version")]
    pub node: String,
    /// Database engine.
    pub database: Database,
    /// Cache engine.
    pub cache: Cache,
    /// Worker process configuration.
    #[serde(default)]
    pub supervisor: SupervisorConfig,
    /// Scheduled tasks run while the project is active.
    #[serde(default)]
    pub cron: Vec<CronEntry>,
    /// Whether Mailpit captures the project email.
    #[serde(default)]
    pub mail: bool,
    /// Whether the daemon starts the project on login.
    pub autostart: bool,
    /// Whether operations may touch the project.
    pub enabled: bool,
    /// Extra environment variables exported to project commands.
    pub environment: BTreeMap<String, String>,
    /// PHP limits applied to PHP-FPM and project CLI commands.
    #[serde(default)]
    pub php_settings: PhpSettings,
    /// Xdebug mode for the project.
    #[serde(default)]
    pub xdebug: XdebugSettings,
    /// Resource limits applied to generated service configuration.
    pub resources: ResourceSettings,
    /// Creation timestamp in UTC.
    pub created_at: DateTime<Utc>,
}

/// Resource limits applied to generated service configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceSettings {
    /// Maximum concurrent PHP-FPM workers.
    pub fpm_max_children: u16,
    /// Seconds an idle PHP-FPM worker stays alive.
    pub fpm_idle_timeout_seconds: u16,
    /// Requests handled before a PHP-FPM worker recycles.
    pub fpm_max_requests: u32,
    /// Cache memory budget in MiB.
    pub cache_memory_mb: u32,
}

impl Default for ResourceSettings {
    fn default() -> Self {
        Self {
            fpm_max_children: 4,
            fpm_idle_timeout_seconds: 10,
            fpm_max_requests: 500,
            cache_memory_mb: 64,
        }
    }
}

/// Returns the registered project whose root contains `path`.
///
/// The deepest matching root wins, so a project nested inside another one
/// owns its own subtree. Both sides are canonicalized through their deepest
/// existing ancestor, which keeps symlinked working directories correct and
/// also resolves a folder that does not exist yet; comparison happens
/// component by component, so `/dev/app` never matches `/dev/app-copy`.
#[must_use]
pub fn project_containing<'a>(projects: &'a [Project], path: &Path) -> Option<&'a Project> {
    let target = resolve_for_containment(path);
    projects
        .iter()
        .filter_map(|project| {
            let root = resolve_for_containment(&project.path);
            target
                .starts_with(&root)
                .then(|| (root.components().count(), project))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, project)| project)
}

fn resolve_for_containment(path: &Path) -> PathBuf {
    let mut suffix = Vec::new();
    let mut current = path;
    loop {
        if let Ok(resolved) = current.canonicalize() {
            let mut result = resolved;
            for part in suffix.iter().rev() {
                result.push(part);
            }
            return result;
        }
        let (Some(parent), Some(name)) = (current.parent(), current.file_name()) else {
            return path.to_path_buf();
        };
        suffix.push(name.to_os_string());
        current = parent;
    }
}

/// Describes a project to create; unset fields use global defaults.
#[expect(
    clippy::struct_excessive_bools,
    reason = "creation flags map to independent CLI and GUI options"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewProject {
    /// Project root to adopt.
    pub path: PathBuf,
    /// Overrides the name derived from the folder.
    pub name: Option<String>,
    /// Overrides the generated hostname.
    pub hostname: Option<String>,
    /// Additional hostnames served by the project.
    #[serde(default)]
    pub additional_domains: Option<Vec<String>>,
    /// Overrides the daemon-allocated direct web port.
    #[serde(default)]
    pub web_port: Option<u16>,
    /// Overrides the daemon-allocated database proxy port.
    #[serde(default)]
    pub database_port: Option<u16>,
    /// Overrides the detected document root.
    pub document_root: Option<PathBuf>,
    /// Overrides the detected application profile.
    pub profile: Option<Profile>,
    /// Overrides the default web server.
    pub web_server: Option<WebServer>,
    /// Overrides the default PHP version.
    pub php: Option<String>,
    /// Overrides the default Composer version.
    pub composer: Option<String>,
    /// Overrides the default Node.js major version.
    pub node: Option<String>,
    /// Overrides the default database engine.
    pub database: Option<Database>,
    /// Overrides the default cache engine.
    pub cache: Option<Cache>,
    /// Worker configuration; an enabled empty command uses the profile preset.
    #[serde(default)]
    pub supervisor: SupervisorConfig,
    /// Explicit scheduled tasks.
    #[serde(default)]
    pub cron: Vec<CronEntry>,
    /// Whether framework cron presets are added alongside explicit entries.
    #[serde(default)]
    pub cron_preset: bool,
    /// Whether an update also drops disabled tasks from the previous
    /// configuration. Ignored when creating a project.
    #[serde(default)]
    pub clear_cron: bool,
    /// Whether Mailpit captures the project email.
    #[serde(default)]
    pub mail: bool,
    /// PHP limits for the project; omitted uses the defaults.
    #[serde(default)]
    pub php_settings: Option<PhpSettings>,
    /// Whether Xdebug is enabled; omitted enables the bundled defaults.
    #[serde(default)]
    pub xdebug_enabled: Option<bool>,
    /// Whether the daemon starts the project on login.
    pub autostart: bool,
}

/// Worker selection supplied to a project update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SupervisorUpdate {
    /// Keep the current worker configuration.
    #[default]
    Keep,
    /// Enable the worker, keeping a custom command or using the profile preset.
    Enable,
    /// Disable the worker and clear its command.
    Disable,
    /// Enable the worker with a replacement executable and literal arguments.
    Command(Vec<String>),
}

/// Partial replacement for [`PhpSettings`].
///
/// Unset fields keep their existing values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhpSettingsUpdate {
    /// Replacement memory limit.
    pub memory_limit: Option<String>,
    /// Replacement upload size limit.
    pub upload_max_filesize: Option<String>,
    /// Replacement request body size limit.
    pub post_max_size: Option<String>,
    /// Replacement execution time limit.
    pub max_execution_time: Option<u32>,
    /// Replacement error display switch.
    pub display_errors: Option<bool>,
}

impl PhpSettingsUpdate {
    /// Returns true when no PHP setting was supplied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.memory_limit.is_none()
            && self.upload_max_filesize.is_none()
            && self.post_max_size.is_none()
            && self.max_execution_time.is_none()
            && self.display_errors.is_none()
    }
}

impl PhpSettings {
    /// Applies supplied overrides while keeping every omitted setting.
    #[must_use]
    pub fn with_update(&self, update: &PhpSettingsUpdate) -> Self {
        Self {
            memory_limit: update
                .memory_limit
                .clone()
                .unwrap_or_else(|| self.memory_limit.clone()),
            upload_max_filesize: update
                .upload_max_filesize
                .clone()
                .unwrap_or_else(|| self.upload_max_filesize.clone()),
            post_max_size: update
                .post_max_size
                .clone()
                .unwrap_or_else(|| self.post_max_size.clone()),
            max_execution_time: update.max_execution_time.unwrap_or(self.max_execution_time),
            display_errors: update.display_errors.unwrap_or(self.display_errors),
        }
    }
}

/// Editable project settings supplied to [`update_input`].
///
/// Unset fields keep their existing values. Boolean fields are optional so an
/// explicit `false` can be distinguished from omission.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateOptions {
    /// Replacement document root relative to the project.
    pub document_root: Option<PathBuf>,
    /// Replacement application profile.
    pub profile: Option<Profile>,
    /// Replacement web server.
    pub web_server: Option<WebServer>,
    /// Replacement PHP version.
    pub php: Option<String>,
    /// Replacement Node.js major version.
    pub node: Option<String>,
    /// Replacement database engine.
    pub database: Option<Database>,
    /// Replacement cache engine.
    pub cache: Option<Cache>,
    /// Replacement Composer major version.
    pub composer: Option<String>,
    /// Replacement additional domains; an empty list removes them all.
    pub additional_domains: Option<Vec<String>>,
    /// Partial PHP limit replacements.
    pub php_settings: PhpSettingsUpdate,
    /// Replacement Xdebug switch.
    pub xdebug: Option<bool>,
    /// Worker selection.
    pub supervisor: SupervisorUpdate,
    /// Replacement enabled scheduled tasks.
    pub cron: Option<Vec<CronEntry>>,
    /// Whether the profile scheduled-task preset is used when `cron` is empty.
    pub cron_preset: bool,
    /// Whether every scheduled task, including disabled entries, is removed.
    pub clear_cron: bool,
    /// Replacement Mailpit setting.
    pub mail: Option<bool>,
    /// Replacement login autostart setting.
    pub autostart: Option<bool>,
}

impl UpdateOptions {
    /// Returns true when no editable setting was supplied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.document_root.is_none()
            && self.profile.is_none()
            && self.web_server.is_none()
            && self.php.is_none()
            && self.node.is_none()
            && self.database.is_none()
            && self.cache.is_none()
            && self.composer.is_none()
            && self.additional_domains.is_none()
            && self.php_settings.is_empty()
            && self.xdebug.is_none()
            && self.supervisor == SupervisorUpdate::Keep
            && self.cron.is_none()
            && !self.cron_preset
            && !self.clear_cron
            && self.mail.is_none()
            && self.autostart.is_none()
    }
}

/// Merges supplied update options with the existing project.
///
/// `Project::from_update` receives a complete input so omitted options keep
/// their current values instead of falling back to global defaults. When the
/// profile changes and the worker still uses the old profile's preset, the
/// preset migrates to the new profile; custom worker commands are preserved.
///
/// # Errors
///
/// Returns an error when no update option was supplied.
pub fn update_input(existing: &Project, options: UpdateOptions) -> Result<NewProject> {
    if options.is_empty() {
        return Err(LeampError::Config(
            "no project settings were supplied to update".into(),
        ));
    }
    let profile = options.profile.unwrap_or(existing.profile);
    let old_preset = default_supervisor_command(existing.profile);
    let new_preset = default_supervisor_command(profile);
    let uses_profile_preset = !old_preset.is_empty() && existing.supervisor.command == old_preset;
    let migrates_preset = profile != existing.profile && uses_profile_preset;
    let supervisor = match options.supervisor {
        SupervisorUpdate::Keep => {
            if migrates_preset && !new_preset.is_empty() {
                SupervisorConfig {
                    enabled: existing.supervisor.enabled,
                    command: new_preset,
                }
            } else {
                existing.supervisor.clone()
            }
        }
        SupervisorUpdate::Enable => {
            let command = if migrates_preset && !new_preset.is_empty() {
                new_preset
            } else {
                existing.supervisor.command.clone()
            };
            SupervisorConfig {
                enabled: true,
                command,
            }
        }
        SupervisorUpdate::Disable => SupervisorConfig {
            enabled: false,
            command: Vec::new(),
        },
        SupervisorUpdate::Command(command) => SupervisorConfig {
            enabled: true,
            command,
        },
    };
    let cron = if options.clear_cron {
        Vec::new()
    } else if let Some(cron) = options.cron {
        cron
    } else if options.cron_preset {
        Vec::new()
    } else {
        existing
            .cron
            .iter()
            .filter(|entry| entry.enabled)
            .cloned()
            .collect()
    };
    Ok(NewProject {
        path: existing.path.clone(),
        name: Some(existing.name.clone()),
        hostname: Some(existing.hostname.clone()),
        additional_domains: Some(
            options
                .additional_domains
                .unwrap_or_else(|| existing.additional_domains.clone()),
        ),
        web_port: existing.web_port,
        database_port: existing.database_port,
        document_root: options
            .document_root
            .or_else(|| Some(existing.document_root.clone())),
        profile: Some(profile),
        web_server: options.web_server.or(Some(existing.web_server)),
        php: options.php.or_else(|| Some(existing.php.clone())),
        composer: options.composer.or_else(|| Some(existing.composer.clone())),
        node: options.node.or_else(|| Some(existing.node.clone())),
        database: options.database.or(Some(existing.database)),
        cache: options.cache.or(Some(existing.cache)),
        supervisor,
        cron,
        cron_preset: options.cron_preset,
        clear_cron: options.clear_cron,
        mail: options.mail.unwrap_or(existing.mail),
        php_settings: Some(existing.php_settings.with_update(&options.php_settings)),
        xdebug_enabled: Some(options.xdebug.unwrap_or(existing.xdebug.enabled)),
        autostart: options.autostart.unwrap_or(existing.autostart),
    })
}

impl Project {
    /// Validates input and creates a complete project configuration.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid names, paths, domains, document roots, or PHP versions.
    #[expect(
        clippy::too_many_lines,
        reason = "project creation validates every persisted field in one auditable path"
    )]
    pub fn from_new(input: NewProject, global: &GlobalConfig) -> Result<Self> {
        let path = input.path.canonicalize()?;
        if !path.is_dir() {
            return Err(LeampError::Config(
                "project path must be a directory".into(),
            ));
        }
        let basename = path
            .file_name()
            .and_then(|x| x.to_str())
            .ok_or_else(|| LeampError::Config("project path has no valid basename".into()))?;
        let name = input.name.unwrap_or_else(|| sanitize_name(basename));
        validate_name(&name)?;
        let hostname = input
            .hostname
            .unwrap_or_else(|| format!("{}.{}", name, global.general.domain_suffix));
        validate_domain(&hostname)?;
        let additional_domains =
            validate_additional_domains(&hostname, input.additional_domains.unwrap_or_default())?;
        if let Some(port) = input.web_port {
            validate_port(port)?;
        }
        if let Some(port) = input.database_port {
            validate_port(port)?;
        }
        let database = input.database.unwrap_or(global.defaults.database);
        if input.database_port.is_some()
            && !matches!(
                database,
                Database::Mariadb | Database::Mysql | Database::Postgres
            )
        {
            return Err(LeampError::Config(
                "a database port requires MariaDB, MySQL, or PostgreSQL".into(),
            ));
        }
        let profile = input.profile.unwrap_or_else(|| detect_profile(&path));
        let document_root = input.document_root.unwrap_or_else(|| match profile {
            Profile::Laravel | Profile::Symfony => PathBuf::from("public"),
            _ => PathBuf::from("."),
        });
        validate_document_root(&path, &document_root)?;
        let php = input.php.unwrap_or_else(|| global.defaults.php.clone());
        validate_php_version(&php)?;
        let node = input.node.unwrap_or_else(|| global.defaults.node.clone());
        validate_node_version(&node)?;
        let composer = input
            .composer
            .unwrap_or_else(|| global.defaults.composer.clone());
        if composer != "2" {
            return Err(LeampError::Config("only Composer 2 is supported".into()));
        }
        let mut supervisor = input.supervisor;
        if supervisor.enabled && supervisor.command.is_empty() {
            supervisor.command = default_supervisor_command(profile);
        }
        validate_supervisor(&supervisor)?;
        if input.cron.len() > 64 {
            return Err(LeampError::Config(
                "a project may define at most 64 cron entries".into(),
            ));
        }
        for entry in &input.cron {
            validate_cron_entry(entry)?;
        }
        let mut cron = input.cron;
        if cron.is_empty() && input.cron_preset {
            cron = default_cron_entries(profile, &hostname);
        }
        if input.cron_preset && cron.is_empty() {
            return Err(LeampError::Config(
                "this profile has no default schedule; describe at least one cron task".into(),
            ));
        }
        let php_settings = input.php_settings.unwrap_or_default();
        php_settings.validate()?;
        let xdebug = XdebugSettings {
            enabled: input.xdebug_enabled.unwrap_or(true),
        };
        Ok(Self {
            schema_version: CONFIG_SCHEMA,
            id: Uuid::new_v4(),
            name,
            path,
            hostname,
            additional_domains,
            web_port: input.web_port,
            database_port: input.database_port,
            document_root,
            profile,
            web_server: input.web_server.unwrap_or(global.defaults.web_server),
            php,
            node,
            composer,
            database,
            cache: input.cache.unwrap_or(global.defaults.cache),
            supervisor,
            cron,
            mail: input.mail,
            autostart: input.autostart,
            enabled: true,
            environment: BTreeMap::new(),
            php_settings,
            xdebug,
            resources: ResourceSettings::default(),
            created_at: Utc::now(),
        })
    }

    /// Builds a validated update that keeps the project identity and ownership
    /// metadata while applying new runtime settings.
    ///
    /// The source path, name, hostname, identifier, environment, resource
    /// limits, enabled flag, and creation timestamp always come from
    /// `existing`; `input` only contributes editable settings. A database port
    /// is preserved when both the old and new engines need one, and dropped
    /// when the new engine does not expose a network port.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid paths, document roots, PHP/Node versions,
    /// worker commands, or cron schedules.
    pub fn from_update(existing: &Self, input: NewProject, global: &GlobalConfig) -> Result<Self> {
        let database = input.database.unwrap_or(global.defaults.database);
        let clear_cron = input.clear_cron;
        let database_port = if matches!(
            database,
            Database::Mariadb | Database::Mysql | Database::Postgres
        ) {
            existing.database_port
        } else {
            None
        };
        let additional_domains = input
            .additional_domains
            .unwrap_or_else(|| existing.additional_domains.clone());
        let mut updated = Self::from_new(
            NewProject {
                path: existing.path.clone(),
                name: Some(existing.name.clone()),
                hostname: Some(existing.hostname.clone()),
                additional_domains: Some(additional_domains),
                web_port: existing.web_port,
                database_port,
                document_root: input.document_root,
                profile: input.profile,
                web_server: input.web_server,
                php: input.php,
                composer: input.composer,
                node: input.node,
                database: Some(database),
                cache: input.cache,
                supervisor: input.supervisor,
                cron: input.cron,
                cron_preset: input.cron_preset,
                clear_cron,
                mail: input.mail,
                php_settings: input.php_settings.or(Some(existing.php_settings.clone())),
                xdebug_enabled: input.xdebug_enabled.or(Some(existing.xdebug.enabled)),
                autostart: input.autostart,
            },
            global,
        )?;
        updated.id = existing.id;
        updated.enabled = existing.enabled;
        updated.environment = existing.environment.clone();
        updated.resources = existing.resources.clone();
        updated.created_at = existing.created_at;
        // The edit form cannot represent per-entry enabled flags, so disabled
        // tasks survive an edit instead of being silently discarded. Explicit
        // clearing is the exception.
        if !clear_cron {
            updated
                .cron
                .extend(existing.cron.iter().filter(|entry| !entry.enabled).cloned());
        }
        updated.validate()?;
        Ok(updated)
    }

    /// Validates persisted settings without requiring the source folder to
    /// exist, so an unavailable source can still be listed or removed.
    ///
    /// # Errors
    ///
    /// Returns an error for unsupported schemas or invalid project settings.
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != CONFIG_SCHEMA {
            return Err(LeampError::Config(format!(
                "unsupported project schema version {}",
                self.schema_version
            )));
        }
        validate_name(&self.name)?;
        validate_domain(&self.hostname)?;
        validate_additional_domains(&self.hostname, self.additional_domains.clone())?;
        self.php_settings.validate()?;
        validate_php_version(&self.php)?;
        validate_node_version(&self.node)?;
        if self.composer != "2" {
            return Err(LeampError::Config("only Composer 2 is supported".into()));
        }
        for port in [self.web_port, self.database_port].into_iter().flatten() {
            validate_port(port)?;
        }
        if self.web_port.is_some() && self.web_port == self.database_port {
            return Err(LeampError::Config(
                "web and database ports must differ".into(),
            ));
        }
        validate_supervisor(&self.supervisor)?;
        for (key, value) in &self.environment {
            let mut bytes = key.bytes();
            if !bytes
                .next()
                .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                || value.contains('\0')
            {
                return Err(LeampError::Config(
                    "invalid project environment variable".into(),
                ));
            }
        }
        if self.cron.len() > 64 {
            return Err(LeampError::Config(
                "a project may define at most 64 cron entries".into(),
            ));
        }
        for entry in &self.cron {
            validate_cron_entry(entry)?;
        }
        Ok(())
    }

    /// Returns every hostname served by the project, primary first.
    pub fn domains(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.hostname.as_str())
            .chain(self.additional_domains.iter().map(String::as_str))
    }

    /// Resolves the validated absolute document root.
    ///
    /// # Errors
    ///
    /// Returns an error when the root is absent or escapes the project directory.
    pub fn absolute_document_root(&self) -> Result<PathBuf> {
        validate_document_root(&self.path, &self.document_root)
    }

    /// Validates the project worker definition loaded from configuration.
    ///
    /// # Errors
    ///
    /// Returns an error when the supervisor command is absent or contains
    /// values that cannot be passed safely as literal process arguments.
    pub fn validate_supervisor(&self) -> Result<()> {
        validate_supervisor(&self.supervisor)
    }
}

fn validate_supervisor(supervisor: &SupervisorConfig) -> Result<()> {
    if !supervisor.enabled {
        return Ok(());
    }
    if supervisor.command.is_empty() {
        return Err(LeampError::Config(
            "an enabled worker requires a command".into(),
        ));
    }
    if supervisor.command.len() > 64 {
        return Err(LeampError::Config(
            "a worker command may contain at most 64 arguments".into(),
        ));
    }
    if supervisor.command.iter().any(|argument| {
        argument.is_empty()
            || argument.len() > 4_096
            || argument.contains('\0')
            || argument.contains('\n')
            || argument.contains('\r')
    }) {
        return Err(LeampError::Config(
            "worker arguments must be non-empty single-line values".into(),
        ));
    }
    Ok(())
}

/// Validates one scheduled task: parseable schedule plus a safe command.
fn validate_cron_entry(entry: &CronEntry) -> Result<()> {
    validate_cron_schedule(&entry.schedule)?;
    if entry.command.is_empty() {
        return Err(LeampError::Config("a cron entry requires a command".into()));
    }
    if entry.command.len() > 64 {
        return Err(LeampError::Config(
            "a cron command may contain at most 64 arguments".into(),
        ));
    }
    if entry.command.iter().any(|argument| {
        argument.is_empty()
            || argument.len() > 4_096
            || argument.contains('\0')
            || argument.contains('\n')
            || argument.contains('\r')
    }) {
        return Err(LeampError::Config(
            "cron arguments must be non-empty single-line values".into(),
        ));
    }
    Ok(())
}

/// Validates a five-field cron schedule: numbers, `*`, steps, ranges, lists.
///
/// Bounds are minute `0-59`, hour `0-23`, day `1-31`, month `1-12`,
/// weekday `0-7` (`0` and `7` both mean Sunday). Month and weekday names,
/// `@reboot`-style shorthands, and seconds are rejected.
///
/// # Errors
///
/// Returns an error for malformed schedules or out-of-range values.
pub fn validate_cron_schedule(schedule: &str) -> Result<()> {
    let fields: Vec<&str> = schedule.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(LeampError::Config(format!(
            "cron schedule needs exactly five fields (minute hour day month weekday): {schedule}"
        )));
    }
    let bounds = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
    for (field, (lo, hi)) in fields.iter().zip(bounds) {
        validate_cron_field(field, lo, hi)?;
    }
    Ok(())
}

fn validate_cron_field(field: &str, lo: u32, hi: u32) -> Result<()> {
    for part in field.split(',') {
        validate_cron_part(part, lo, hi)?;
    }
    Ok(())
}

fn validate_cron_part(field: &str, lo: u32, hi: u32) -> Result<()> {
    let (part, step) = match field.split_once('/') {
        Some((base, step)) => {
            let amount: u32 = step.parse().map_err(|error| {
                LeampError::Config(format!("invalid cron step in {field}: {error}"))
            })?;
            if amount == 0 || amount > hi - lo + 1 {
                return Err(LeampError::Config(format!("invalid cron step: {field}")));
            }
            (base, true)
        }
        None => (field, false),
    };
    if part == "*" {
        return Ok(());
    }
    if step && !part.contains('-') {
        return Err(LeampError::Config(format!(
            "a cron step needs `*` or a range: {field}"
        )));
    }
    match part.split_once('-') {
        Some((from, to)) => {
            let start = parse_cron_number(from, lo, hi, field)?;
            let end = parse_cron_number(to, lo, hi, field)?;
            if start > end {
                return Err(LeampError::Config(format!("reversed cron range: {field}")));
            }
        }
        None => {
            parse_cron_number(part, lo, hi, field)?;
        }
    }
    Ok(())
}

fn parse_cron_number(text: &str, lo: u32, hi: u32, field: &str) -> Result<u32> {
    if text.is_empty() {
        return Err(LeampError::Config(format!("empty cron value: {field}")));
    }
    let value: u32 = text.parse().map_err(|error| {
        LeampError::Config(format!("invalid cron value `{text}` in {field}: {error}"))
    })?;
    if value < lo || value > hi {
        return Err(LeampError::Config(format!(
            "cron value {value} out of range {lo}-{hi}: {field}"
        )));
    }
    Ok(value)
}

/// Parses one cron line: five schedule fields, then executable and arguments.
///
/// ```text
/// */5 * * * * @php artisan schedule:run
/// ```
///
/// # Errors
///
/// Returns an error for malformed schedules or missing commands.
pub fn parse_cron_line(line: &str) -> Result<CronEntry> {
    let mut parts = line.split_whitespace();
    let mut schedule = Vec::with_capacity(5);
    for _ in 0..5 {
        schedule.push(parts.next().ok_or_else(|| {
            LeampError::Config(format!("cron line needs a five-field schedule: {line}"))
        })?);
    }
    let entry = CronEntry {
        enabled: true,
        schedule: schedule.join(" "),
        command: parts.map(str::to_owned).collect(),
    };
    validate_cron_entry(&entry)?;
    Ok(entry)
}

/// Returns true when `schedule` fires at `moment`, to minute precision.
///
/// Out-of-range callers should validate first; an unparsable schedule
/// simply never matches.
#[must_use]
pub fn cron_matches(schedule: &str, moment: &chrono::DateTime<chrono::Local>) -> bool {
    use chrono::{Datelike, Timelike};
    if validate_cron_schedule(schedule).is_err() {
        return false;
    }
    let fields: Vec<&str> = schedule.split_whitespace().collect();
    let day = cron_field_matches(fields[2], moment.day(), 1);
    let weekday = moment.weekday().num_days_from_sunday();
    let weekday_matches = cron_field_matches(fields[4], weekday, 0)
        || (weekday == 0 && cron_field_matches(fields[4], 7, 0));
    // Match Ubuntu cron semantics: restricted day fields are alternatives;
    // when either begins with '*', both day fields must match.
    let days_match = if fields[2].starts_with('*') || fields[4].starts_with('*') {
        day && weekday_matches
    } else {
        day || weekday_matches
    };
    cron_field_matches(fields[0], moment.minute(), 0)
        && cron_field_matches(fields[1], moment.hour(), 0)
        && cron_field_matches(fields[3], moment.month(), 1)
        && days_match
}

fn cron_field_matches(field: &str, value: u32, minimum: u32) -> bool {
    field
        .split(',')
        .any(|part| cron_part_matches(part, value, minimum))
}

fn cron_part_matches(part: &str, value: u32, minimum: u32) -> bool {
    let (part, step) = match part.split_once('/') {
        Some((base, step)) => match step.parse::<u32>() {
            Ok(amount) if amount > 0 => (base, amount),
            _ => return false,
        },
        None => (part, 0),
    };
    if part == "*" {
        return step == 0 || (value - minimum).is_multiple_of(step);
    }
    if let Some((from, to)) = part.split_once('-') {
        let (Ok(start), Ok(end)) = (from.parse::<u32>(), to.parse::<u32>()) else {
            return false;
        };
        if value < start || value > end {
            return false;
        }
        return step == 0 || (value - start).is_multiple_of(step);
    }
    if step != 0 {
        return false;
    }
    match part.parse::<u32>() {
        Ok(number) => number == value,
        Err(_) => false,
    }
}

/// Converts a folder name into a conservative project identifier.
#[must_use]
pub fn sanitize_name(input: &str) -> String {
    let mut result = String::new();
    for c in input.to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            result.push(c);
        } else if (c == '-' || c == '_' || c == ' ') && !result.ends_with('-') {
            result.push('-');
        }
    }
    result.trim_matches('-').to_owned()
}

/// Validates a project or DNS-label identifier.
///
/// # Errors
///
/// Returns an error when the name violates `LEAMP`'s lowercase DNS-label rules.
pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 63
        || !name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        || !name
            .bytes()
            .last()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(LeampError::Config(format!("invalid project name: {name}")));
    }
    Ok(())
}

/// Validates a fixed project port.
///
/// Ports below 1024 require elevated privileges, so `LEAMP` only accepts
/// unprivileged loopback ports.
///
/// # Errors
///
/// Returns an error for privileged port numbers.
pub fn validate_port(port: u16) -> Result<()> {
    if port < 1024 {
        return Err(LeampError::Config(format!(
            "port {port} is privileged; use a port between 1024 and 65535"
        )));
    }
    Ok(())
}

/// Validates a complete project hostname.
///
/// # Errors
///
/// Returns an error for malformed, oversized, or unsafe hostnames.
pub fn validate_domain(domain: &str) -> Result<()> {
    if domain.len() > 253
        || domain.len() < 3
        || !domain.contains('.')
        || domain.ends_with('.')
        || domain.split('.').any(|part| validate_name(part).is_err())
    {
        return Err(LeampError::Config(format!(
            "invalid local domain: {domain}"
        )));
    }
    Ok(())
}

/// Validates additional hostnames and rejects duplicates or the primary name.
///
/// # Errors
///
/// Returns an error for malformed hostnames, duplicates, or when a hostname
/// repeats the primary project hostname.
pub fn validate_additional_domains(primary: &str, domains: Vec<String>) -> Result<Vec<String>> {
    if domains.len() > 32 {
        return Err(LeampError::Config(
            "a project may define at most 32 additional domains".into(),
        ));
    }
    let mut seen = std::collections::BTreeSet::from([primary.to_owned()]);
    let mut normalized = Vec::with_capacity(domains.len());
    for raw in domains {
        let domain = raw.trim();
        if domain != raw {
            return Err(LeampError::Config(format!(
                "additional domain must not contain surrounding whitespace: {raw:?}"
            )));
        }
        validate_domain(domain)?;
        if !seen.insert(domain.to_owned()) {
            return Err(LeampError::Config(format!(
                "duplicate project domain: {domain}"
            )));
        }
        normalized.push(domain.to_owned());
    }
    Ok(normalized)
}

/// Validates a PHP version understood by the project schema.
///
/// # Errors
///
/// Returns an error when the version is outside the declared PHP 8.x range.
pub fn validate_php_version(version: &str) -> Result<()> {
    if !PHP_VERSIONS.contains(&version) {
        return Err(LeampError::Config(format!(
            "unsupported PHP version: {version}"
        )));
    }
    Ok(())
}

/// Validates a Node.js version understood by the project schema.
///
/// The compatibility lines are 20, 22, and 24. Node 24 is bundled; the
/// older lines resolve against a system Node when present.
///
/// # Errors
///
/// Returns an error when the version is not 20, 22, or 24.
pub fn validate_node_version(version: &str) -> Result<()> {
    if !matches!(version, "20" | "22" | "24") {
        return Err(LeampError::Config(format!(
            "unsupported Node.js version: {version} (expected 20, 22, or 24)"
        )));
    }
    Ok(())
}

/// Resolves a document root that remains inside its project.
///
/// # Errors
///
/// Returns an error for absolute, missing, non-directory, or escaping paths.
pub fn validate_document_root(project: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(LeampError::Config(
            "document root must be relative and inside the project".into(),
        ));
    }
    let absolute = project.join(relative).canonicalize()?;
    if !absolute.starts_with(project) || !absolute.is_dir() {
        return Err(LeampError::Config(
            "document root escapes project or is not a directory".into(),
        ));
    }
    Ok(absolute)
}

/// Detects a supported PHP application profile from conventional files.
#[must_use]
pub fn detect_profile(path: &Path) -> Profile {
    if path.join("artisan").exists() {
        Profile::Laravel
    } else if path.join("bin/console").exists() {
        Profile::Symfony
    } else if path.join("core/lib/Drupal.php").is_file() {
        Profile::Drupal
    } else if path.join("wire/core/ProcessWire.php").is_file() {
        Profile::ProcessWire
    } else if path.join("wp-config.php").exists() || path.join("wp-includes").is_dir() {
        Profile::Wordpress
    } else {
        Profile::GenericPhp
    }
}

/// Returns the conventional supervisor command for a framework profile.
///
/// Laravel runs a queue worker and Symfony consumes Messenger transports.
/// Every other profile returns an empty command: enabling a supervisor
/// without one is rejected during validation.
#[must_use]
pub fn default_supervisor_command(profile: Profile) -> Vec<String> {
    match profile {
        Profile::Laravel => [
            "@php",
            "artisan",
            "queue:work",
            "--sleep=3",
            "--tries=3",
            "--timeout=90",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        Profile::Symfony => [
            "@php",
            "bin/console",
            "messenger:consume",
            "async",
            "--time-limit=3600",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        Profile::GenericPhp | Profile::Drupal | Profile::Wordpress | Profile::ProcessWire => {
            Vec::new()
        }
    }
}

/// Returns the conventional cron entries for a framework profile.
///
/// Laravel needs its scheduler kicked every minute, `WordPress` needs its
/// pseudo-cron kicked every few minutes, Drupal runs `drush cron`
/// periodically. Other applications provide their own schedule and command.
/// Profiles without a convention return no entries.
#[must_use]
pub fn default_cron_entries(profile: Profile, hostname: &str) -> Vec<CronEntry> {
    let entry = |schedule: &str, command: Vec<String>| CronEntry {
        enabled: true,
        schedule: schedule.to_owned(),
        command,
    };
    match profile {
        Profile::Laravel => vec![entry(
            "* * * * *",
            ["@php", "artisan", "schedule:run"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )],
        Profile::Wordpress => vec![entry(
            "*/5 * * * *",
            vec!["@php".to_owned(), "wp-cron.php".to_owned()],
        )],
        Profile::Drupal => vec![entry(
            "*/15 * * * *",
            vec![
                "@php".to_owned(),
                "vendor/bin/drush".to_owned(),
                "cron".to_owned(),
                format!("--uri=https://{hostname}"),
            ],
        )],
        Profile::GenericPhp | Profile::Symfony | Profile::ProcessWire => Vec::new(),
    }
}

/// Atomically replaces a file using the requested Unix permission mode.
///
/// # Errors
///
/// Returns an error when the temporary file cannot be written, synced, or renamed.
pub fn atomic_write(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| LeampError::Config("path has no parent".into()))?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".leamp-{}.tmp", Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(mode);
        #[cfg(windows)]
        let _ = mode;
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

const fn default_true() -> bool {
    true
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires a reference parameter"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// One versioned request sent to the daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Request {
    /// Reports daemon and environment status.
    Status,
    /// Stops the daemon and every service it manages.
    Shutdown,
    /// Lists every configured project with live state.
    ProjectList,
    /// Returns one project; `name` selects it.
    ProjectGet {
        /// Project name.
        name: String,
    },
    /// Validates and persists a new project.
    ProjectAdd(NewProject),
    /// Updates an existing project's editable runtime settings.
    ///
    /// Kept for protocol compatibility. Clients that can supply the snapshot
    /// they edited should send `ProjectUpdateIfCurrent` so a concurrent change
    /// is rejected instead of overwritten.
    ProjectUpdate {
        /// Project name.
        name: String,
        /// New runtime settings.
        input: NewProject,
    },
    /// Updates only if the project still matches the client's snapshot.
    /// Older unconditional update requests remain supported.
    ProjectUpdateIfCurrent {
        /// Project name.
        name: String,
        /// Complete replacement runtime settings.
        input: NewProject,
        /// Snapshot used to prepare the edit; checked before any side effect.
        expected: Box<Project>,
    },
    /// Deletes a project and its managed services.
    ProjectRemove {
        /// Project name.
        name: String,
    },
    /// Starts the project services.
    ProjectStart {
        /// Project name.
        name: String,
    },
    /// Stops the project services.
    ProjectStop {
        /// Project name.
        name: String,
    },
    /// Restarts the project services.
    ProjectRestart {
        /// Project name.
        name: String,
    },
    /// Returns the project's exported environment.
    ProjectEnvironment {
        /// Project name.
        name: String,
    },
    /// Reports the effective Xdebug configuration and diagnostics.
    XdebugStatus {
        /// Project name.
        project: String,
    },
    /// Enables, disables, or toggles Xdebug for one project.
    XdebugSet {
        /// Project name.
        project: String,
        /// Requested change.
        action: XdebugAction,
    },
    /// Previews the managed CMS database block.
    CmsConnectionPreview {
        /// Project name.
        project: String,
    },
    /// Applies the managed CMS database block after confirmation.
    CmsConnectionApply {
        /// Project name.
        project: String,
        /// Explicit acknowledgement that the CMS configuration file changes.
        #[serde(default)]
        confirm: bool,
    },
    /// Removes the managed CMS database block after confirmation.
    CmsConnectionRemove {
        /// Project name.
        project: String,
        /// Explicit acknowledgement that the CMS configuration file changes.
        #[serde(default)]
        confirm: bool,
    },
    /// Restores the original CMS configuration backup after confirmation.
    CmsConnectionRollback {
        /// Project name.
        project: String,
        /// Explicit acknowledgement that the CMS configuration file is replaced.
        #[serde(default)]
        confirm: bool,
    },
    /// Creates a database-only snapshot for one project.
    DatabaseSnapshotCreate {
        /// Project name.
        project: String,
        /// Optional display name; a timestamped name is generated when absent.
        #[serde(default)]
        name: Option<String>,
    },
    /// Lists a project's database snapshots, newest first.
    DatabaseSnapshotList {
        /// Project name.
        project: String,
    },
    /// Restores a project database snapshot.
    DatabaseSnapshotRestore {
        /// Project name.
        project: String,
        /// Snapshot selector.
        snapshot: SnapshotSelector,
        /// Whether to create a safety snapshot before replacing data.
        #[serde(default = "default_true")]
        safety_snapshot: bool,
        /// Explicit acknowledgement that current database data is replaced.
        #[serde(default)]
        confirm: bool,
    },
    /// Deletes one database snapshot.
    DatabaseSnapshotDelete {
        /// Project name.
        project: String,
        /// Snapshot selector.
        snapshot: SnapshotSelector,
        /// Explicit acknowledgement of the irreversible deletion.
        #[serde(default)]
        confirm: bool,
    },
    /// Deletes every database snapshot for one project.
    DatabaseSnapshotCleanup {
        /// Project name.
        project: String,
        /// Explicit acknowledgement of the irreversible deletion.
        #[serde(default)]
        confirm: bool,
    },
    /// Exports the project database to a SQL file, optionally compressed.
    DatabaseExport {
        /// Project name.
        project: String,
        /// Absolute destination path.
        destination: PathBuf,
        /// Optional compression override; inferred from the extension when absent.
        #[serde(default)]
        compression: Option<CompressionFormat>,
        /// Whether to replace an existing destination file.
        #[serde(default)]
        overwrite: bool,
    },
    /// Imports a SQL dump into the project database.
    DatabaseImport {
        /// Project name.
        project: String,
        /// Absolute source path (`.sql`, `.sql.gz`, or `.sql.zst`).
        source: PathBuf,
        /// Import without dropping existing objects first.
        #[serde(default)]
        no_drop: bool,
        /// Whether to create a safety snapshot before replacing data.
        #[serde(default = "default_true")]
        safety_snapshot: bool,
        /// Explicit acknowledgement that current database data is replaced.
        #[serde(default)]
        confirm: bool,
    },
    /// Lists the bundled runtime components.
    RuntimeList,
    /// Returns the command execution specification for a project.
    ResolveExecution {
        /// Project name.
        name: String,
    },
    /// Returns the command execution specification for the project that
    /// contains `path`.
    ResolveExecutionAt {
        /// Absolute path resolved against the registered project roots.
        path: PathBuf,
    },
    /// Reports local certificate authority presence and trust.
    CaStatus,
    /// Runs environment diagnostics.
    Doctor,
}

/// Versioned protocol frame wrapping a request or response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope<T> {
    /// Protocol version of the payload.
    pub version: u32,
    /// The carried message.
    pub payload: T,
}

/// One response returned by the daemon.
#[allow(
    clippy::large_enum_variant,
    reason = "wire responses keep their documented payload shapes without extra boxing"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Response {
    /// Environment status.
    Status(Status),
    /// Projects with live runtime state.
    Projects(Vec<ProjectStatus>),
    /// One project with live runtime state.
    Project(ProjectStatus),
    /// Human-readable result of an operation.
    Message(String),
    /// Doctor findings.
    Diagnostics(Vec<Diagnostic>),
    /// Command execution specification.
    Execution(ExecutionSpec),
    /// Project environment variables.
    Environment(BTreeMap<String, String>),
    /// Effective Xdebug state and diagnostics.
    Xdebug(Box<XdebugState>),
    /// Managed CMS database block state.
    CmsConnection(Box<cms::CmsConnectionReport>),
    /// Certificate authority state.
    Ca(CaStatus),
    /// A project's database snapshots, newest first.
    Snapshots(Vec<DatabaseSnapshot>),
    /// Result of a database snapshot, export, import, restore, or deletion.
    DatabaseOperation(Box<DatabaseOperationResult>),
    /// Failure with a stable code and a human-readable message.
    Error {
        /// Stable error code, see [`LeampError::code`].
        code: String,
        /// Human-readable cause.
        message: String,
    },
}

/// Everything a shell needs to run commands inside a project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionSpec {
    /// Absolute project root.
    pub project_path: PathBuf,
    /// Project name used by tool shims.
    #[serde(default)]
    pub project_name: String,
    /// PHP CLI binary to use.
    pub php: PathBuf,
    /// Composer phar when Composer is available.
    pub composer_phar: Option<PathBuf>,
    /// Node.js binary when a managed runtime is available.
    #[serde(default)]
    pub node: Option<PathBuf>,
    /// npm CLI entry point when a managed runtime is available.
    #[serde(default)]
    pub npm_cli: Option<PathBuf>,
    /// Directory holding command shims prepended to `PATH`.
    pub shim_dir: PathBuf,
    /// Bundled library search path, when the runtime needs one.
    pub library_path: Option<String>,
    /// Private php.ini generated for the project.
    pub php_ini: Option<PathBuf>,
    /// Additional PHP `-d` overrides for the project's PHP settings.
    #[serde(default)]
    pub php_settings_args: Vec<String>,
    /// Extra variables shared by CLI and MCP command execution.
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
}

impl ExecutionSpec {
    /// Applies the same project directory, environment and runtime to every
    /// command entry point. `LEAMP`'s shims stay first on the project PATH.
    ///
    /// # Errors
    ///
    /// Returns an error if a PATH entry cannot be joined on this platform.
    pub fn configure_command(&self, command: &mut std::process::Command, name: &str) -> Result<()> {
        let inherited = self.environment.get("PATH").map_or_else(
            || std::env::var_os("PATH").unwrap_or_default(),
            std::ffi::OsString::from,
        );
        let path = std::env::join_paths(
            std::iter::once(self.shim_dir.clone()).chain(std::env::split_paths(&inherited)),
        )
        .map_err(|error| LeampError::Config(format!("cannot build the project PATH: {error}")))?;
        command
            .current_dir(&self.project_path)
            .envs(&self.environment)
            .env("PATH", path)
            .env("LEAMP_PROJECT", name)
            .env("LOCALWEB_PROJECT", name);
        if let Some(library_path) = &self.library_path {
            command.env("LD_LIBRARY_PATH", library_path);
        }
        if let Some(php_ini) = &self.php_ini {
            command.env("PHPRC", php_ini);
        }
        Ok(())
    }
}

/// State of the local development certificate authority.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the wire response exposes existence and two independent trust stores"
)]
pub struct CaStatus {
    /// Whether the CA certificate exists.
    pub exists: bool,
    /// Whether every trust store needed by the current platform accepts the CA.
    pub trusted: bool,
    /// Whether the CA is present in the operating-system trust store.
    #[serde(default)]
    pub system_trusted: bool,
    /// Whether Chromium-family browsers accept the CA.
    #[serde(default)]
    pub browser_trusted: bool,
    /// Whether the certificate and private key form a valid, matching pair.
    ///
    /// `exists` only reports that both files are present; a mismatched,
    /// partial, or unreadable pair still needs repair before trust can be
    /// installed. `None` means the pair is absent or the daemon predates this
    /// field, so clients fall back to the presence and trust flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid: Option<bool>,
    /// Path of the CA certificate.
    pub certificate: PathBuf,
}

/// State of the per-account shell integration.
///
/// The shims make `php`, `composer`, `node`, `npm` and `npx` follow the
/// project containing the current directory. The status is shared by
/// `leamp integration status --json` and the desktop Settings view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellIntegrationStatus {
    /// Directory containing the generated tool shims.
    pub shim_dir: PathBuf,
    /// Whether every shim exists.
    pub shims_installed: bool,
    /// Tools whose shim is missing.
    #[serde(default)]
    pub missing_tools: Vec<String>,
    /// Whether the current process sees the shim directory on `PATH`.
    pub path_active: bool,
    /// Whether the login shell or user `PATH` is configured to load the shims.
    pub shell_configured: bool,
    /// Shell startup file that owns the managed block, if the platform has one.
    #[serde(default)]
    pub shell_file: Option<PathBuf>,
}

impl ShellIntegrationStatus {
    /// Whether a new terminal will route project tools through `LEAMP`.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.shims_installed && self.shell_configured && self.path_active
    }
}

/// Daemon lifecycle phase reported by `Status`.
///
/// Older daemons omit the field; clients fall back to `ready` and treat the
/// daemon as starting whenever it has not finished restoration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum DaemonPhase {
    /// Startup restoration is still running; mutations wait.
    Restoring,
    /// Restoration finished and mutations are accepted.
    Serving,
    /// A shutdown request is finishing services.
    Stopping,
    /// Shutdown finished; the daemon is about to exit.
    Stopped,
}

/// Daemon and gateway health counters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Status {
    /// Whether the daemon answered this request.
    pub daemon_running: bool,
    /// Whether startup restoration finished and mutations are accepted.
    ///
    /// Older daemons omit this field; clients treat an absent value as not ready.
    #[serde(default)]
    pub ready: bool,
    /// Lifecycle phase observed by the daemon.
    ///
    /// Older daemons omit this field; clients fall back to `ready`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<DaemonPhase>,
    /// Whether the HTTPS gateway unit is active.
    pub gateway_running: bool,
    /// Dedicated IPv4 loopback address selected for the gateway.
    ///
    /// On Linux this is normally `127.0.0.2`, keeping `LEAMP` independent
    /// from applications already listening on `127.0.0.1`.
    #[serde(default)]
    pub gateway_bind_address: Option<std::net::Ipv4Addr>,
    /// Planned or active loopback HTTPS port for the gateway.
    ///
    /// Port 443 is preferred on the dedicated address. A high port is selected
    /// only when a standard binding is unavailable, so `LEAMP` never stops
    /// or rewrites an unrelated service.
    #[serde(default)]
    pub gateway_https_port: Option<u16>,
    /// Number of configured projects.
    pub project_count: usize,
    /// Number of projects currently running.
    pub active_projects: usize,
    /// Projects whose previous stop or rollback could not clean up every
    /// service. They require an explicit stop before they can be started
    /// cleanly again.
    ///
    /// Older daemons omit this field; clients treat an absent value as empty.
    #[serde(default)]
    pub projects_needing_recovery: Vec<String>,
    /// Projects that failed during daemon startup restoration, with the error
    /// reported by the daemon.
    ///
    /// Older daemons omit this field; clients treat an absent value as empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub restore_failures: BTreeMap<String, String>,
}

/// One project together with its observed runtime state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectStatus {
    /// Persisted project configuration.
    pub project: Project,
    /// Whether the project services are active.
    pub running: bool,
    /// Whether a previous stop or rollback left services that still need
    /// cleanup. A recovery project is not reported as running.
    ///
    /// Older daemons omit this field; clients treat an absent value as false.
    #[serde(default)]
    pub recovery_needed: bool,
    /// Whether a running project was stopped by an update that needs local
    /// host synchronization before it can start again.
    ///
    /// Older daemons omit this field; clients treat an absent value as false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub restart_pending: bool,
    /// Mailpit web UI URL when the project has mail enabled.
    #[serde(default)]
    pub mail_web_url: Option<String>,
    /// Public HTTPS URL through the `LEAMP` gateway, including a fallback
    /// port when the standard HTTPS port belongs to another application.
    #[serde(default)]
    pub public_url: Option<String>,
}

/// Requested Xdebug state change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XdebugAction {
    /// Turn Xdebug on.
    On,
    /// Turn Xdebug off.
    Off,
    /// Invert the current project setting.
    Toggle,
}

impl XdebugAction {
    /// Applies this action to the current project setting.
    #[must_use]
    pub const fn apply(self, current: bool) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Toggle => !current,
        }
    }
}

/// Effective Xdebug configuration and diagnostic checks for one project.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the wire status exposes independent project, mode and runtime flags"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XdebugState {
    /// Project name.
    pub project: String,
    /// Whether the project setting enables Xdebug.
    pub enabled: bool,
    /// Whether the effective mode enables Xdebug.
    pub effective_enabled: bool,
    /// Effective `XDEBUG_MODE` value.
    pub effective_mode: String,
    /// Whether the selected PHP runtime can load Xdebug.
    pub extension_available: bool,
    /// Configured trigger behavior.
    pub start_with_request: String,
    /// Configured client host.
    pub client_host: String,
    /// Configured client port.
    pub client_port: u16,
    /// Directory receiving traces and profiles.
    pub output_dir: PathBuf,
    /// Whether the project is currently running.
    pub running: bool,
    /// Diagnostic findings for the project and runtime.
    pub diagnostics: Vec<Diagnostic>,
}

/// Hostname-to-upstream mapping served by the gateway.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayRoute {
    /// Hostname routed to the project.
    pub hostname: String,
    /// Loopback port of the upstream server, absent while stopped.
    pub upstream_port: Option<u16>,
    /// Hostname whose leaf certificate covers this route when it differs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_hostname: Option<String>,
}

/// One doctor finding with an optional suggested fix.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Severity level such as `ok`, `warn`, or `fail`.
    pub level: String,
    /// Short check name.
    pub check: String,
    /// Observed detail for the check.
    pub detail: String,
    /// Suggested remediation when the check failed.
    pub fix: Option<String>,
}

/// Whether a daemon transport error proves that no endpoint is listening.
///
/// Only an absent socket/pipe or a refused connection is evidence that the
/// daemon is not running. Timeouts, protocol errors and permission failures
/// leave the daemon state unknown and must not trigger restarts or data
/// deletion.
#[must_use]
pub fn daemon_endpoint_absent(error: &LeampError) -> bool {
    matches!(
        error,
        LeampError::Io(io_error)
            if matches!(
                io_error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            )
    )
}

/// Sends one versioned request to the per-user daemon.
///
/// # Errors
///
/// Returns an error for socket failures, oversized messages, malformed JSON, or version mismatch.
pub async fn send_request(paths: &Paths, request: Request) -> Result<Response> {
    let mut data = serde_json::to_vec(&Envelope {
        version: PROTOCOL_VERSION,
        payload: request,
    })
    .map_err(|e| LeampError::Protocol(e.to_string()))?;
    data.push(b'\n');
    if data.len() > MAX_MESSAGE_BYTES {
        return Err(LeampError::Protocol("request too large".into()));
    }
    let mut socket = transport::connect(paths).await?;
    socket.write_all(&data).await?;
    read_response(socket).await
}

async fn read_response(socket: impl tokio::io::AsyncRead + Unpin) -> Result<Response> {
    let mut reader = BufReader::new(socket).take((MAX_MESSAGE_BYTES + 1) as u64);
    let mut response = Vec::new();
    reader.read_until(b'\n', &mut response).await?;
    if response.len() > MAX_MESSAGE_BYTES {
        return Err(LeampError::Protocol("response too large".into()));
    }
    let envelope: Envelope<Response> =
        serde_json::from_slice(&response).map_err(|e| LeampError::Protocol(e.to_string()))?;
    if envelope.version != PROTOCOL_VERSION {
        return Err(LeampError::Protocol(
            "incompatible daemon protocol version".into(),
        ));
    }
    Ok(envelope.payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_phase_is_optional_and_serialized_by_name() {
        let base = serde_json::json!({
            "daemon_running": true,
            "ready": false,
            "gateway_running": false,
            "project_count": 0,
            "active_projects": 0,
        });
        let legacy: Status = serde_json::from_value(base.clone()).unwrap();
        assert_eq!(legacy.phase, None);
        assert_eq!(legacy.restore_failures.len(), 0);
        let mut with_phase = base;
        with_phase["phase"] = serde_json::json!("restoring");
        let status: Status = serde_json::from_value(with_phase).unwrap();
        assert_eq!(status.phase, Some(DaemonPhase::Restoring));
        let serialized = serde_json::to_value(Status {
            phase: None,
            ..status
        })
        .unwrap();
        assert!(serialized.get("phase").is_none());
    }

    #[test]
    fn endpoint_absence_only_matches_missing_or_refused_connections() {
        for kind in [io::ErrorKind::NotFound, io::ErrorKind::ConnectionRefused] {
            assert!(daemon_endpoint_absent(&LeampError::Io(io::Error::new(
                kind, "absent"
            ))));
        }
        for error in [
            LeampError::Io(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
            LeampError::Io(io::Error::new(io::ErrorKind::TimedOut, "timeout")),
            LeampError::Protocol("incompatible daemon protocol version".into()),
        ] {
            assert!(!daemon_endpoint_absent(&error), "{error}");
        }
    }

    #[test]
    fn directory_adoption_migrates_legacy_once_and_preserves_current() {
        let base = std::env::temp_dir().join(format!(
            "lw-adopt-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let current = base.join("current");
        let legacy = base.join("legacy");
        assert_eq!(adopt_directory(current.clone(), legacy.clone()), current);
        assert!(!current.exists());
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("marker"), "kept").unwrap();
        assert_eq!(adopt_directory(current.clone(), legacy.clone()), current);
        assert_eq!(std::fs::read(current.join("marker")).unwrap(), b"kept");
        assert!(!legacy.exists());
        let second_legacy = base.join("older");
        std::fs::create_dir_all(&second_legacy).unwrap();
        assert_eq!(
            adopt_directory(current.clone(), second_legacy.clone()),
            current
        );
        assert_eq!(std::fs::read(current.join("marker")).unwrap(), b"kept");
        assert!(second_legacy.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn configured_environment_fixture() {
        let current = std::env::var_os("LEAMP_TEST_ENV_REPORT").is_some();
        let legacy = std::env::var_os("LOCALWEB_TEST_ENV_REPORT").is_some();
        if current || legacy {
            let marker = std::env::var("LEAMP_TEST_MARKER")
                .or_else(|_| std::env::var("LOCALWEB_TEST_MARKER"))
                .unwrap();
            let project = std::env::var("LEAMP_PROJECT")
                .or_else(|_| std::env::var("LOCALWEB_PROJECT"))
                .unwrap();
            let legacy_project = std::env::var("LOCALWEB_PROJECT")
                .or_else(|_| std::env::var("LEAMP_PROJECT"))
                .unwrap();
            let report = serde_json::json!({
                "marker": marker,
                "project": project,
                "legacy_project": legacy_project,
                "path": std::env::var_os("PATH").unwrap(),
                "directory": std::env::current_dir().unwrap(),
            });
            if current {
                println!("LEAMP_ENV_REPORT={report}");
            }
            if legacy {
                println!("LOCALWEB_ENV_REPORT={report}");
            }
        }
    }

    #[test]
    fn command_environment_preserves_literal_values_and_project_runtime() {
        let directory = std::env::temp_dir().canonicalize().unwrap();
        let shims = directory.join("leamp command shims");
        let extra = directory.join("custom command tools");
        let literal = "$HOME; literal \"value\" with spaces";
        let spec = ExecutionSpec {
            project_path: directory.clone(),
            project_name: "command".into(),
            php: PathBuf::new(),
            composer_phar: None,
            node: None,
            npm_cli: None,
            shim_dir: shims.clone(),
            library_path: None,
            php_ini: None,
            php_settings_args: Vec::new(),
            environment: BTreeMap::from([
                ("LEAMP_TEST_ENV_REPORT".into(), "1".into()),
                ("LEAMP_TEST_MARKER".into(), literal.into()),
                ("LEAMP_PROJECT".into(), "override".into()),
                ("PATH".into(), extra.to_str().unwrap().into()),
            ]),
        };
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args([
            "--exact",
            "tests::configured_environment_fixture",
            "--nocapture",
        ]);
        spec.configure_command(&mut command, "demo").unwrap();
        let output = command.output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let line = text
            .lines()
            .find_map(|line| line.strip_prefix("LEAMP_ENV_REPORT="))
            .unwrap();
        let report: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(report["marker"], literal);
        assert_eq!(report["project"], "demo");
        assert_eq!(report["legacy_project"], "demo");
        let actual_directory: PathBuf =
            serde_json::from_value(report["directory"].clone()).unwrap();
        assert_eq!(actual_directory.canonicalize().unwrap(), directory);
        let path: std::ffi::OsString = serde_json::from_value(report["path"].clone()).unwrap();
        assert_eq!(
            std::env::split_paths(&path).collect::<Vec<_>>(),
            [shims, extra]
        );
    }

    #[tokio::test]
    async fn oversized_response_is_rejected_before_eof() {
        let (reader, mut writer) = tokio::io::duplex(8_192);
        let sender = tokio::spawn(async move {
            writer
                .write_all(&vec![b'x'; MAX_MESSAGE_BYTES + 1])
                .await
                .unwrap();
            // Keep the connection open: the size limit must end the read.
            writer
        });
        let error = tokio::time::timeout(std::time::Duration::from_secs(2), read_response(reader))
            .await
            .unwrap()
            .unwrap_err();
        assert!(error.to_string().contains("response too large"));
        drop(sender.await.unwrap());
    }
    #[test]
    fn names_and_domains() {
        assert_eq!(sanitize_name("My Cool_Project!"), "my-cool-project");
        validate_domain("acme.dev").unwrap();
        validate_domain("bad..dev").unwrap_err();
        validate_domain("x.dev\n127.0.0.1 evil.dev").unwrap_err();
    }

    #[test]
    fn host_mapping_error_has_a_stable_protocol_code() {
        assert_eq!(
            LeampError::HostMapping("site.dev".into()).code(),
            "HostMappingError"
        );
    }

    #[test]
    fn fixed_ports_must_be_unprivileged() {
        validate_port(1024).unwrap();
        validate_port(65_535).unwrap();
        validate_port(1023).unwrap_err();
        validate_port(0).unwrap_err();
    }

    #[test]
    fn bundled_node_lts_is_the_new_project_default() {
        assert_eq!(GlobalConfig::default().defaults.node, "24");
    }

    #[test]
    fn php_build_sources_match_the_stable_selection() {
        let sources = include_str!("../../../packaging/php-sources.txt");
        let versions = sources
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_whitespace().next())
            .collect::<Vec<_>>();
        assert_eq!(versions, PHP_VERSIONS);
        validate_php_version("8.6").unwrap_err();
    }
    #[test]
    fn protocol_roundtrip() {
        let e = Envelope {
            version: PROTOCOL_VERSION,
            payload: Request::ProjectStart {
                name: "demo".into(),
            },
        };
        let text = serde_json::to_string(&e).unwrap();
        let _: Envelope<Request> = serde_json::from_str(&text).unwrap();
    }

    #[test]
    fn supervisor_rejects_shell_like_multiline_arguments() {
        let supervisor = SupervisorConfig {
            enabled: true,
            command: vec!["@php".into(), "artisan\nqueue:work".into()],
        };
        validate_supervisor(&supervisor).unwrap_err();
    }

    #[test]
    fn laravel_supervisor_gets_safe_queue_worker_defaults() {
        let path = std::env::temp_dir().join(format!(
            "leamp-supervisor-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(path.join("public")).unwrap();
        let project = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("worker-test".into()),
                hostname: Some("worker-test.dev".into()),
                web_port: None,
                database_port: None,
                document_root: Some(PathBuf::from("public")),
                profile: Some(Profile::Laravel),
                web_server: None,
                php: None,
                composer: None,
                database: None,
                cache: None,
                supervisor: SupervisorConfig {
                    enabled: true,
                    command: Vec::new(),
                },
                cron: Vec::new(),
                cron_preset: false,
                clear_cron: false,
                mail: false,
                node: None,
                autostart: false,
                additional_domains: None,
                php_settings: None,
                xdebug_enabled: None,
            },
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(
            project.supervisor.command,
            [
                "@php",
                "artisan",
                "queue:work",
                "--sleep=3",
                "--tries=3",
                "--timeout=90"
            ]
        );
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one fixture covers preserved identity, database port and engine changes"
    )]
    fn project_update_preserves_identity_and_port_rules() {
        let path = std::env::temp_dir().join(format!(
            "leamp-update-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(path.join("public")).unwrap();
        let mut existing = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("update-test".into()),
                hostname: Some("update-test.dev".into()),
                web_port: Some(9_011),
                database_port: Some(33_081),
                document_root: Some(PathBuf::from(".")),
                profile: Some(Profile::GenericPhp),
                web_server: Some(WebServer::Nginx),
                php: Some("8.5".into()),
                composer: Some("2".into()),
                node: Some("24".into()),
                database: Some(Database::Mariadb),
                cache: Some(Cache::None),
                supervisor: SupervisorConfig::default(),
                cron: Vec::new(),
                cron_preset: false,
                clear_cron: false,
                mail: false,
                autostart: false,
                additional_domains: None,
                php_settings: None,
                xdebug_enabled: None,
            },
            &GlobalConfig::default(),
        )
        .unwrap();
        existing.enabled = false;
        existing
            .environment
            .insert("APP_ENV".into(), "local".into());
        existing.resources.fpm_max_children = 7;
        existing.cron.push(CronEntry {
            enabled: false,
            schedule: "0 3 * * *".into(),
            command: vec!["@php".into(), "artisan".into()],
        });

        let request = |database: Database, php: &str| NewProject {
            path: PathBuf::from("/ignored"),
            name: Some("ignored".into()),
            hostname: Some("ignored.dev".into()),
            web_port: None,
            database_port: None,
            document_root: Some(PathBuf::from("public")),
            profile: Some(Profile::Laravel),
            web_server: Some(WebServer::Apache),
            php: Some(php.into()),
            composer: Some("2".into()),
            node: Some("22".into()),
            database: Some(database),
            cache: Some(Cache::Redis),
            supervisor: SupervisorConfig::default(),
            cron: vec![CronEntry {
                enabled: true,
                schedule: "* * * * *".into(),
                command: vec!["@php".into(), "artisan".into(), "schedule:run".into()],
            }],
            cron_preset: false,
            clear_cron: false,
            mail: false,
            autostart: true,
            additional_domains: None,
            php_settings: None,
            xdebug_enabled: None,
        };

        let updated = Project::from_update(
            &existing,
            request(Database::Sqlite, "8.4"),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(updated.id, existing.id);
        assert_eq!(updated.name, existing.name);
        assert_eq!(updated.path, existing.path);
        assert_eq!(updated.hostname, existing.hostname);
        assert_eq!(updated.web_port, Some(9_011));
        assert_eq!(updated.database, Database::Sqlite);
        assert_eq!(updated.database_port, None);
        assert_eq!(updated.php, "8.4");
        assert_eq!(updated.web_server, WebServer::Apache);
        assert!(!updated.enabled);
        assert_eq!(updated.environment, existing.environment);
        assert_eq!(updated.resources.fpm_max_children, 7);
        assert_eq!(updated.created_at, existing.created_at);
        assert_eq!(updated.cron.len(), 2);
        assert!(updated.cron.iter().any(|entry| !entry.enabled));

        let mysql = Project::from_update(
            &existing,
            request(Database::Mysql, "8.5"),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(mysql.database, Database::Mysql);
        assert_eq!(mysql.database_port, Some(33_081));
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn cron_schedules_validate_and_match() {
        validate_cron_schedule("* * * * *").unwrap();
        validate_cron_schedule("*/5 * * * *").unwrap();
        validate_cron_schedule("0 3 * * 0").unwrap();
        validate_cron_schedule("1-30/2 9-17 1,15 1-12 1-5").unwrap();
        validate_cron_schedule("* * * *").unwrap_err();
        validate_cron_schedule("60 * * * *").unwrap_err();
        validate_cron_schedule("*/0 * * * *").unwrap_err();
        validate_cron_schedule("5/10 * * * *").unwrap_err();
        validate_cron_schedule("mon * * * *").unwrap_err();
        parse_cron_line("*/5 * * * * @php artisan schedule:run").unwrap();
        parse_cron_line("* * * * *").unwrap_err();
        // 2026-10-11 is a Sunday.
        let sunday = chrono::NaiveDate::from_ymd_opt(2026, 10, 11)
            .and_then(|date| date.and_hms_opt(15, 30, 0))
            .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
            .unwrap();
        assert!(cron_matches("30 15 * * 0", &sunday));
        assert!(cron_matches("30 15 * * 7", &sunday));
        assert!(!cron_matches("30 15 * * 1", &sunday));
        assert!(cron_matches("*/5 * * * *", &sunday));
        assert!(!cron_matches("31 15 * * *", &sunday));
        let midnight = sunday
            .with_time(chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap())
            .single()
            .unwrap();
        assert!(!cron_matches("7 * * * *", &midnight));
        assert!(!cron_matches("0 7 * * *", &midnight));
        assert!(cron_matches("0 0 * * 1-7", &midnight));
        assert!(cron_matches("0 0 */2 * *", &midnight));
        assert!(!cron_matches("0 0 * */2 *", &midnight));
        assert!(cron_matches("0 0 1 * 0", &midnight));
        assert!(!cron_matches("0 0 1 * 1", &midnight));
        validate_cron_schedule("0-10/2,20-30/5 * * * *").unwrap();
        assert!(cron_matches("0-10/2,20-30/5 * * * *", &sunday));
        validate_cron_schedule("*/60 * * * *").unwrap();
        assert!(!cron_matches("*/61 * * * *", &midnight));
    }

    #[test]
    fn sqlite_database_serializes_to_lowercase() {
        assert_eq!(
            serde_json::to_string(&Database::Sqlite).unwrap(),
            "\"sqlite\""
        );
    }

    #[test]
    fn project_status_without_mail_url_still_parses() {
        let path = std::env::temp_dir().join(format!(
            "leamp-mailurl-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(path.join("public")).unwrap();
        let project = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("mail-test".into()),
                hostname: Some("mail-test.dev".into()),
                web_port: None,
                database_port: None,
                document_root: Some(PathBuf::from("public")),
                profile: None,
                web_server: None,
                php: None,
                composer: None,
                node: None,
                database: None,
                cache: None,
                supervisor: SupervisorConfig::default(),
                cron: Vec::new(),
                cron_preset: false,
                clear_cron: false,
                mail: true,
                autostart: false,
                additional_domains: None,
                php_settings: None,
                xdebug_enabled: None,
            },
            &GlobalConfig::default(),
        )
        .unwrap();
        let status = ProjectStatus {
            project,
            running: false,
            recovery_needed: false,
            restart_pending: false,
            mail_web_url: None,
            public_url: None,
        };
        let mut value = serde_json::to_value(&status).unwrap();
        value.as_object_mut().unwrap().remove("mail_web_url");
        value.as_object_mut().unwrap().remove("public_url");
        value.as_object_mut().unwrap().remove("recovery_needed");
        assert!(value.get("restart_pending").is_none());
        let parsed: ProjectStatus = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.mail_web_url, None);
        assert_eq!(parsed.public_url, None);
        assert!(!parsed.recovery_needed);
        assert!(!parsed.restart_pending);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn project_resolution_uses_the_deepest_root() {
        let base = std::env::temp_dir().join(format!("lw-resolve-{}", Uuid::new_v4()));
        let outer = base.join("app");
        let inner = outer.join("nested");
        let sibling = base.join("app-copy");
        for dir in [&outer, &inner, &sibling] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let projects = vec![project_at(&outer, "app"), project_at(&inner, "nested")];
        assert_eq!(project_containing(&projects, &outer).unwrap().name, "app");
        assert_eq!(
            project_containing(&projects, &outer.join("src"))
                .unwrap()
                .name,
            "app"
        );
        assert_eq!(
            project_containing(&projects, &inner.join("src"))
                .unwrap()
                .name,
            "nested"
        );
        assert!(project_containing(&projects, &base).is_none());
        assert!(project_containing(&projects, &sibling).is_none());
        assert!(project_containing(&projects, Path::new("/")).is_none());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn project_resolution_follows_symlinked_working_directories() {
        let base = std::env::temp_dir().join(format!("lw-resolve-link-{}", Uuid::new_v4()));
        let app = base.join("app");
        std::fs::create_dir_all(app.join("src")).unwrap();
        std::os::unix::fs::symlink(&app, base.join("link")).unwrap();
        let projects = vec![project_at(&app, "linked")];
        assert_eq!(
            project_containing(&projects, &base.join("link/src"))
                .unwrap()
                .name,
            "linked"
        );
        assert_eq!(
            project_containing(&projects, &base.join("link/not-created-yet"))
                .unwrap()
                .name,
            "linked"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn path_resolution_request_roundtrips() {
        let envelope = Envelope {
            version: PROTOCOL_VERSION,
            payload: Request::ResolveExecutionAt {
                path: PathBuf::from("/tmp/app"),
            },
        };
        let text = serde_json::to_string(&envelope).unwrap();
        let parsed: Envelope<Request> = serde_json::from_str(&text).unwrap();
        assert!(matches!(parsed.payload, Request::ResolveExecutionAt { .. }));
    }

    #[test]
    fn setup_completion_requires_marker_valid_config_and_ca() {
        let base = std::env::temp_dir().join(format!("leamp-setup-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let marker = setup_marker(&paths);
        assert!(!setup_complete(&paths));
        certificate::CaPaths::new(&paths).ensure_ca().unwrap();
        assert!(!setup_complete(&paths));
        assert!(!legacy_setup_complete(&paths));
        GlobalConfig::load_or_create(&paths).unwrap();
        // Valid legacy material without a state file is recognized once.
        assert!(setup_complete(&paths));
        assert!(legacy_setup_complete(&paths));
        mark_setup_required(&paths).unwrap();
        assert!(!setup_complete(&paths));
        assert!(!legacy_setup_complete(&paths));
        mark_setup_complete(&paths).unwrap();
        assert!(setup_complete(&paths));
        assert!(marker.is_file());
        std::fs::write(paths.config.join("config.toml"), "invalid = [").unwrap();
        assert!(!setup_complete(&paths));
        std::fs::write(
            paths.config.join("config.toml"),
            toml::to_string_pretty(&GlobalConfig::default()).unwrap(),
        )
        .unwrap();
        std::fs::write(paths.data.join("certs/leamp-ca.key"), "invalid").unwrap();
        assert!(!setup_complete(&paths));
        assert!(!legacy_setup_complete(&paths));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn global_config_load_never_creates_and_rejects_invalid_files() {
        let base = std::env::temp_dir().join(format!("leamp-config-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        assert!(GlobalConfig::load(&paths).unwrap().is_none());
        assert!(!paths.config.join("config.toml").exists());
        std::fs::create_dir_all(&paths.config).unwrap();
        let mut expected = GlobalConfig::default();
        expected.general.domain_suffix = "test".into();
        std::fs::write(
            paths.config.join("config.toml"),
            toml::to_string_pretty(&expected).unwrap(),
        )
        .unwrap();
        let loaded = GlobalConfig::load(&paths).unwrap().unwrap();
        assert_eq!(loaded.general.domain_suffix, "test");
        std::fs::write(paths.config.join("config.toml"), "invalid = [").unwrap();
        let _ = GlobalConfig::load(&paths).unwrap_err();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one shared fixture verifies worker, cron and boolean update semantics"
    )]
    fn shared_update_input_handles_cron_workers_and_empty_options() {
        let path = std::env::temp_dir().join(format!("leamp-update-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        let existing = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("update-test".into()),
                hostname: Some("update-test.dev".into()),
                web_port: None,
                database_port: None,
                document_root: Some(PathBuf::from(".")),
                profile: Some(Profile::Laravel),
                web_server: None,
                php: None,
                composer: None,
                node: None,
                database: None,
                cache: None,
                supervisor: SupervisorConfig {
                    enabled: true,
                    command: default_supervisor_command(Profile::Laravel),
                },
                cron: vec![
                    CronEntry {
                        enabled: true,
                        schedule: "* * * * *".into(),
                        command: vec!["@php".into(), "artisan".into(), "schedule:run".into()],
                    },
                    CronEntry {
                        enabled: false,
                        schedule: "0 3 * * *".into(),
                        command: vec!["@php".into(), "artisan".into(), "queue:prune".into()],
                    },
                ],
                cron_preset: false,
                clear_cron: false,
                mail: true,
                autostart: true,
                additional_domains: None,
                php_settings: None,
                xdebug_enabled: None,
            },
            &GlobalConfig::default(),
        )
        .unwrap();
        let _ = update_input(&existing, UpdateOptions::default()).unwrap_err();

        let migrated = Project::from_update(
            &existing,
            update_input(
                &existing,
                UpdateOptions {
                    profile: Some(Profile::Symfony),
                    ..Default::default()
                },
            )
            .unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(migrated.profile, Profile::Symfony);
        assert_eq!(
            migrated.supervisor.command,
            default_supervisor_command(Profile::Symfony)
        );
        assert_eq!(migrated.cron.len(), 2);
        assert!(migrated.cron.iter().any(|entry| !entry.enabled));

        let mut with_custom = existing.clone();
        with_custom.supervisor.command = vec!["custom-worker".into(), "--flag".into()];
        let preserved = Project::from_update(
            &with_custom,
            update_input(
                &with_custom,
                UpdateOptions {
                    profile: Some(Profile::Symfony),
                    ..Default::default()
                },
            )
            .unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(preserved.supervisor.command, ["custom-worker", "--flag"]);

        let cleared = Project::from_update(
            &existing,
            update_input(
                &existing,
                UpdateOptions {
                    clear_cron: true,
                    mail: Some(false),
                    autostart: Some(false),
                    ..Default::default()
                },
            )
            .unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(cleared.cron, Vec::<CronEntry>::new());
        assert!(!cleared.mail);
        assert!(!cleared.autostart);

        let preset = Project::from_update(
            &existing,
            update_input(
                &existing,
                UpdateOptions {
                    cron_preset: true,
                    ..Default::default()
                },
            )
            .unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(preset.cron.iter().filter(|entry| entry.enabled).count(), 1);
        assert_eq!(
            preset
                .cron
                .iter()
                .find(|entry| entry.enabled)
                .unwrap()
                .schedule,
            "* * * * *"
        );
        assert_eq!(preset.cron.iter().filter(|entry| !entry.enabled).count(), 1);

        let replaced = Project::from_update(
            &existing,
            update_input(
                &existing,
                UpdateOptions {
                    cron: Some(Vec::new()),
                    ..Default::default()
                },
            )
            .unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(replaced.cron.len(), 1);
        assert!(replaced.cron.iter().all(|entry| !entry.enabled));

        let disabled = Project::from_update(
            &existing,
            update_input(
                &existing,
                UpdateOptions {
                    supervisor: SupervisorUpdate::Disable,
                    ..Default::default()
                },
            )
            .unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        assert!(!disabled.supervisor.enabled);
        assert_eq!(disabled.supervisor.command, Vec::<String>::new());

        std::fs::remove_dir_all(path).unwrap();
    }

    fn project_at(path: &Path, name: &str) -> Project {
        Project::from_new(
            NewProject {
                path: path.to_path_buf(),
                name: Some(name.into()),
                hostname: Some(format!("{name}.dev")),
                web_port: None,
                database_port: None,
                document_root: None,
                profile: None,
                web_server: None,
                php: None,
                composer: None,
                node: None,
                database: None,
                cache: None,
                supervisor: SupervisorConfig::default(),
                cron: Vec::new(),
                cron_preset: false,
                clear_cron: false,
                mail: false,
                autostart: false,
                additional_domains: None,
                php_settings: None,
                xdebug_enabled: None,
            },
            &GlobalConfig::default(),
        )
        .unwrap()
    }

    #[test]
    fn additional_domains_validate_merge_and_clear_cleanly() {
        let path = std::env::temp_dir().join(format!("leamp-domains-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        let mut project = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("domains".into()),
                hostname: Some("domains.test".into()),
                additional_domains: Some(vec![
                    "www.domains.test".into(),
                    "shop.domains.test".into(),
                ]),
                web_port: None,
                database_port: None,
                document_root: None,
                profile: None,
                web_server: None,
                php: None,
                composer: None,
                node: None,
                database: None,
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
        assert_eq!(
            project.domains().collect::<Vec<_>>(),
            ["domains.test", "www.domains.test", "shop.domains.test"]
        );
        let mut invalid = vec!["domains.test".to_owned()];
        validate_additional_domains("domains.test", invalid.clone()).unwrap_err();
        invalid.push("www.domains.test".into());
        validate_additional_domains("domains.test", invalid.clone()).unwrap_err();
        validate_additional_domains("domains.test", vec!["bad domain.test".into()]).unwrap_err();

        let input = update_input(
            &project,
            UpdateOptions {
                additional_domains: Some(vec!["new.domains.test".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        project = Project::from_update(&project, input, &GlobalConfig::default()).unwrap();
        assert_eq!(project.additional_domains, ["new.domains.test"]);
        let input = update_input(
            &project,
            UpdateOptions {
                additional_domains: Some(Vec::new()),
                ..Default::default()
            },
        )
        .unwrap();
        project = Project::from_update(&project, input, &GlobalConfig::default()).unwrap();
        assert_eq!(project.additional_domains, Vec::<String>::new());
        let input = update_input(
            &project,
            UpdateOptions {
                php: Some("8.4".into()),
                ..Default::default()
            },
        )
        .unwrap();
        project = Project::from_update(&project, input, &GlobalConfig::default()).unwrap();
        assert_eq!(project.additional_domains, Vec::<String>::new());
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn php_settings_and_xdebug_validate_merge_and_build_cli_arguments() {
        let settings = PhpSettings::default();
        assert_eq!(settings.memory_limit, "512M");
        assert!(settings.display_errors);
        settings.validate().unwrap();
        let args = settings.cli_arguments();
        assert!(args.contains(&"-d".to_owned()));
        assert!(args.contains(&"memory_limit=512M".to_owned()));

        for bad in ["", "0", "12X", "-2M", "M", "512MB"] {
            let mut invalid = settings.clone();
            invalid.memory_limit = bad.into();
            invalid.validate().unwrap_err();
        }
        let mut unlimited = settings.clone();
        unlimited.memory_limit = "-1".into();
        unlimited.validate().unwrap();
        let mut too_small = settings.clone();
        too_small.post_max_size = "10M".into();
        too_small.upload_max_filesize = "20M".into();
        too_small.validate().unwrap_err();
        let mut execution = settings.clone();
        execution.max_execution_time = 90_000;
        execution.validate().unwrap_err();

        let path = std::env::temp_dir().join(format!("leamp-php-settings-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        let mut project = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("php-settings".into()),
                hostname: Some("php-settings.test".into()),
                additional_domains: None,
                web_port: None,
                database_port: None,
                document_root: None,
                profile: None,
                web_server: None,
                php: None,
                composer: None,
                node: None,
                database: None,
                cache: None,
                supervisor: SupervisorConfig::default(),
                cron: Vec::new(),
                cron_preset: false,
                clear_cron: false,
                mail: false,
                php_settings: Some(PhpSettings {
                    memory_limit: "256M".into(),
                    upload_max_filesize: "32M".into(),
                    post_max_size: "32M".into(),
                    max_execution_time: 60,
                    display_errors: false,
                }),
                xdebug_enabled: Some(false),
                autostart: false,
            },
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(project.php_settings.memory_limit, "256M");
        assert!(!project.php_settings.display_errors);
        assert!(!project.xdebug.enabled);
        let input = update_input(
            &project,
            UpdateOptions {
                php_settings: PhpSettingsUpdate {
                    memory_limit: Some("1G".into()),
                    display_errors: Some(true),
                    ..Default::default()
                },
                xdebug: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        project = Project::from_update(&project, input, &GlobalConfig::default()).unwrap();
        assert_eq!(project.php_settings.memory_limit, "1G");
        assert_eq!(project.php_settings.upload_max_filesize, "32M");
        assert!(project.php_settings.display_errors);
        assert!(project.xdebug.enabled);
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn clean_shutdown_marker_reflects_verified_shutdown() {
        let base = std::env::temp_dir().join(format!("lw-shutdown-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        assert!(!shutdown_completed_cleanly(&paths));
        clear_shutdown_marker(&paths).unwrap();
        mark_shutdown_clean(&paths).unwrap();
        assert!(shutdown_completed_cleanly(&paths));
        clear_shutdown_marker(&paths).unwrap();
        assert!(!shutdown_completed_cleanly(&paths));
        std::fs::remove_dir_all(base).unwrap();
    }
}
