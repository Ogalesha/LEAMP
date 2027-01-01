use leamp_core::{
    Cache, Database, LeampError, Paths, Profile, Project, Result, WebServer, atomic_write,
    runtime::RuntimeLayout,
};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fmt::Write as _,
    fs,
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::backend;

#[path = "services_admin.rs"]
mod admin;

#[cfg(all(test, target_os = "linux"))]
#[path = "services_native_tests.rs"]
mod native_tests;

/// A generated service configuration and whether it changed on disk.
pub struct RenderedConfig {
    /// File handed to the service executable.
    pub path: PathBuf,
    /// Whether writing replaced different bytes.
    pub changed: bool,
}

/// Port for the shared MariaDB service on the loopback interface.
///
/// Keep shared database ports below Linux's default ephemeral client range
/// (32768-60999): an outgoing connection can otherwise occupy 33072 while a
/// stopped MySQL server is starting again, making bind fail with exit status 1.
const MARIADB_PORT: u16 = 23_071;
/// Port for the shared MySQL service on the loopback interface.
const MYSQL_PORT: u16 = 23_072;
/// Port for the shared PostgreSQL service on the loopback interface.
const POSTGRES_PORT: u16 = 23_073;
/// Maximum time a generated service gets to accept connections or create its socket.
const SERVICE_READY_TIMEOUT: Duration = Duration::from_secs(30);
/// Poll interval while waiting for a generated service to become ready.
const SERVICE_READY_POLL: Duration = Duration::from_millis(100);
/// Bounded retries for a shared database startup that exited before readiness.
const DATABASE_START_ATTEMPTS: usize = 3;
/// Pause after clearing stale endpoints before retrying a shared database start.
const DATABASE_START_RETRY_DELAY: Duration = Duration::from_millis(500);
/// Maximum bytes read from a database log for bounded diagnostics.
const DIAGNOSTIC_LOG_TAIL_BYTES: u64 = 8192;
/// Maximum characters kept from one diagnostic log line.
const DIAGNOSTIC_LINE_CHARS: usize = 240;
/// Sensitive dependency and metadata basenames denied by generated web configs.
const SENSITIVE_WEB_FILES: &str = r"composer\.(?:json|lock|phar)|installed\.(?:json|php)|package(?:-lock)?\.json|npm-shrinkwrap\.json|yarn\.lock|pnpm-lock\.yaml";
/// Sensitive configuration, backup and database extensions denied by web configs.
const SENSITIVE_WEB_EXTENSIONS: &str =
    r"ini|conf|cfg|log|sql|bak|old|orig|dist|sh|inc|module|sw[opn]|env|sqlite3?|db";
/// Serializes updates to persisted per-project secret and port files.
static SECRETS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Serializes lifecycle work for each shared database engine.
static MARIADB_ENGINE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static MYSQL_ENGINE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static POSTGRES_ENGINE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn database_engine_lock(database: Database) -> Option<&'static std::sync::Mutex<()>> {
    match database {
        Database::Mariadb => Some(&MARIADB_ENGINE_LOCK),
        Database::Mysql => Some(&MYSQL_ENGINE_LOCK),
        Database::Postgres => Some(&POSTGRES_ENGINE_LOCK),
        Database::None | Database::Sqlite => None,
    }
}

/// Serializes shared-engine lifecycle and database operation work without
/// blocking other engines or SQLite.
pub(crate) fn with_database_engine_lock<T>(
    database: Database,
    operation: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let Some(lock) = database_engine_lock(database) else {
        return operation();
    };
    let _guard = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    operation()
}

/// Stops one shared database service while holding its engine lock.
pub(crate) fn stop_database_engine(database: Database) -> Result<()> {
    let unit = match database {
        Database::Mariadb => "leamp-db-mariadb",
        Database::Mysql => "leamp-db-mysql",
        Database::Postgres => "leamp-db-postgres",
        Database::None | Database::Sqlite => return Ok(()),
    };
    with_database_engine_lock(database, || Services::stop(unit))
}

/// Internal loopback port of a shared database engine.
#[must_use]
pub fn database_service_port(database: Database) -> Option<u16> {
    match database {
        Database::Mariadb => Some(MARIADB_PORT),
        Database::Mysql => Some(MYSQL_PORT),
        Database::Postgres => Some(POSTGRES_PORT),
        Database::None | Database::Sqlite => None,
    }
}
/// First port of the range Mailpit SMTP listeners are allocated from.
const MAIL_SMTP_START: u16 = 41_000;
/// Last port of the range Mailpit SMTP listeners are allocated from.
const MAIL_SMTP_END: u16 = 41_999;
/// Offset added to a project's SMTP port to derive its Mailpit web UI port.
const MAIL_HTTP_OFFSET: u16 = 10_000;
/// First port of the range Redis instances are allocated from.
const REDIS_PORT_START: u16 = 40_000;
/// Last port of the range Redis instances are allocated from.
const REDIS_PORT_END: u16 = 49_999;

#[derive(Serialize, Deserialize)]
pub(crate) struct ProjectSecrets {
    pub(crate) schema_version: u32,
    pub(crate) database_name: String,
    pub(crate) database_user: String,
    pub(crate) database_password: String,
    pub(crate) redis_port: Option<u16>,
    #[serde(default)]
    pub(crate) mail_smtp_port: Option<u16>,
}

/// Writes generated configuration only when its bytes changed.
///
/// Returns whether the file was replaced. Shared services skip a restart when
/// every one of their inputs already matches the bytes they were started with.
pub(crate) fn write_generated(path: &Path, bytes: &[u8], mode: u32) -> Result<bool> {
    match fs::read(path) {
        Ok(existing) if existing == bytes => Ok(false),
        _ => {
            atomic_write(path, bytes, mode)?;
            Ok(true)
        }
    }
}

/// Whether a shared service must be (re)started for a configuration write.
///
/// An active unit that already loaded identical bytes stays untouched; a
/// missing or inactive unit is always recreated, which also covers crashed
/// and manually stopped services.
#[must_use]
pub(crate) const fn service_needs_restart(config_changed: bool, unit_active: bool) -> bool {
    config_changed || !unit_active
}

pub struct Services<'a> {
    pub paths: &'a Paths,
}

impl Services<'_> {
    pub fn project_is_active(project: &Project) -> bool {
        let mut units = vec![php_unit(&project.php), "leamp-gateway".into()];
        units.push(
            match project.web_server {
                WebServer::Nginx => "leamp-nginx",
                WebServer::Apache => "leamp-apache",
            }
            .into(),
        );
        match project.database {
            Database::Mariadb => units.push("leamp-db-mariadb".into()),
            Database::Mysql => units.push("leamp-db-mysql".into()),
            Database::Postgres => units.push("leamp-db-postgres".into()),
            Database::None | Database::Sqlite => {}
        }
        if project.cache == Cache::Redis {
            units.push(redis_unit(project));
        }
        if project.mail {
            units.push(mailpit_unit(project));
        }
        if project.supervisor.enabled {
            units.push(supervisor_unit(project));
        }
        units.iter().all(|unit| is_active(unit))
    }
    #[cfg_attr(
        windows,
        expect(
            clippy::unused_self,
            reason = "Unix resolves per-user runtimes through this shared service API"
        )
    )]
    pub fn php_binaries(&self, version: &str) -> Result<(PathBuf, PathBuf)> {
        leamp_core::validate_php_version(version)?;
        #[cfg(windows)]
        {
            RuntimeLayout::discover().php(version)
        }
        #[cfg(not(windows))]
        {
            self.php_binaries_unix(version)
        }
    }

    #[cfg(not(windows))]
    fn php_binaries_unix(&self, version: &str) -> Result<(PathBuf, PathBuf)> {
        let managed = self.paths.data.join("runtimes/php").join(version);
        let bundled = RuntimeLayout::discover();
        let candidates = vec![
            (
                bundled.root().join("php").join(version).join("bin/php"),
                bundled
                    .root()
                    .join("php")
                    .join(version)
                    .join("sbin/php-fpm"),
            ),
            (managed.join("bin/php"), managed.join("sbin/php-fpm")),
            (
                PathBuf::from(format!("/usr/bin/php{version}")),
                PathBuf::from(format!("/usr/sbin/php-fpm{version}")),
            ),
            (
                PathBuf::from("/usr/bin/php"),
                PathBuf::from("/usr/sbin/php-fpm"),
            ),
            (
                PathBuf::from("/usr/bin/php"),
                PathBuf::from("/usr/bin/php-fpm"),
            ),
        ];
        #[cfg(target_os = "macos")]
        let mut candidates = candidates;
        #[cfg(target_os = "macos")]
        {
            for prefix in ["/opt/homebrew", "/usr/local"] {
                let base = Path::new(prefix);
                let versioned = base.join(format!("opt/php@{version}"));
                candidates.push((versioned.join("bin/php"), versioned.join("sbin/php-fpm")));
                candidates.push((
                    base.join("opt/php/bin/php"),
                    base.join("opt/php/sbin/php-fpm"),
                ));
                candidates.push((base.join("bin/php"), base.join("sbin/php-fpm")));
            }
        }
        candidates
            .into_iter()
            .find(|(php, fpm)| {
                php.is_file()
                    && fpm.is_file()
                    && php_matches_version(php, version)
                    && fpm_matches_version(fpm, version)
            })
            .ok_or_else(|| {
                LeampError::RuntimeNotInstalled(format!(
                    "PHP {version} CLI and FPM must both be installed"
                ))
            })
    }

    pub fn node_binaries(version: &str) -> Result<(PathBuf, PathBuf)> {
        leamp_core::validate_node_version(version)?;
        #[cfg(windows)]
        {
            let node = RuntimeLayout::discover().node()?;
            let output = Command::new(&node)
                .arg("-p")
                .arg("process.versions.node.split('.')[0]")
                .output()?;
            if output.status.success()
                && String::from_utf8_lossy(&output.stdout).trim() == version
                && let Some(npm) = Self::npm_cli_for(&node)
            {
                return Ok((node, npm));
            }
            Err(LeampError::RuntimeNotInstalled(format!(
                "Node.js {version} is not installed via Scoop or Chocolatey"
            )))
        }
        #[cfg(not(windows))]
        {
            let layout = RuntimeLayout::discover();
            if version == "24"
                && let (Ok(node), Ok(npm)) = (layout.node(), layout.npm_cli())
            {
                return Ok((node, npm));
            }
            #[cfg(target_os = "macos")]
            {
                for prefix in ["/opt/homebrew", "/usr/local"] {
                    for formula in [format!("node@{version}"), "node".to_owned()] {
                        let node = Path::new(prefix)
                            .join("opt")
                            .join(&formula)
                            .join("bin/node");
                        if node.is_file()
                            && let Ok(output) = Command::new(&node)
                                .arg("-p")
                                .arg("process.versions.node.split('.')[0]")
                                .output()
                            && output.status.success()
                            && String::from_utf8_lossy(&output.stdout).trim() == version
                            && let Some(npm) = Self::npm_cli_for(&node)
                        {
                            return Ok((node, npm));
                        }
                    }
                }
            }
            let system = PathBuf::from("/usr/bin/node");
            if system.is_file() {
                let output = Command::new(&system)
                    .arg("-p")
                    .arg("process.versions.node.split('.')[0]")
                    .output()?;
                if output.status.success()
                    && String::from_utf8_lossy(&output.stdout).trim() == version
                    && let Some(npm) = Self::npm_cli_for(&system)
                {
                    return Ok((system, npm));
                }
            }
            Err(LeampError::RuntimeNotInstalled(format!(
                "Node.js {version} is not available (bundled: 24)"
            )))
        }
    }

    fn npm_cli_for(node: &Path) -> Option<PathBuf> {
        let dir = node.parent()?;
        [
            dir.join("npm-cli.js"),
            dir.join("node_modules/npm/bin/npm-cli.js"),
            dir.join("../npm/bin/npm-cli.js"),
            dir.join("../lib/node_modules/npm/bin/npm-cli.js"),
            PathBuf::from("/usr/share/npm/bin/npm-cli.js"),
        ]
        .into_iter()
        .find(|candidate| candidate.is_file())
    }

    pub fn check_project(&self, project: &Project) -> Result<()> {
        project.absolute_document_root()?;
        project.validate_supervisor()?;
        safe_config_path(&project.path)?;
        let web_port = project.web_port.ok_or_else(|| {
            LeampError::Config(format!("{} has no direct web port", project.name))
        })?;
        leamp_core::validate_port(web_port)?;
        if database_service_port(project.database).is_some() {
            let database_port = project.database_port.ok_or_else(|| {
                LeampError::Config(format!("{} has no database port", project.name))
            })?;
            leamp_core::validate_port(database_port)?;
            if database_port == web_port {
                return Err(LeampError::Config(
                    "web and database ports must differ".into(),
                ));
            }
        }
        self.php_binaries(&project.php)?;
        match project.database {
            Database::None => {}
            Database::Mariadb => {
                RuntimeLayout::discover().mariadb()?;
            }
            Database::Mysql => {
                RuntimeLayout::discover().mysql()?;
            }
            Database::Sqlite => {
                self.require_sqlite_support(&project.php)?;
            }
            Database::Postgres => {
                RuntimeLayout::discover().postgres()?;
                self.require_php_module(&project.php, "pdo_pgsql")?;
            }
        }
        match project.cache {
            Cache::None => {}
            Cache::Redis => {
                RuntimeLayout::discover().redis()?;
                if project.profile == Profile::Laravel
                    && !composer_lock_has_package(&project.path, "predis/predis")
                {
                    self.require_php_module(&project.php, "redis")
                        .map_err(|error| {
                            LeampError::RuntimeNotInstalled(format!(
                                "Project \"{}\" uses Redis, but PHP {} cannot load the phpredis extension ({error}). \
                                 Install the PHP redis extension (bundled with LEAMP on Ubuntu and Arch), \
                                 or run `composer require predis/predis` and set `REDIS_CLIENT=predis` in .env. \
                                 Redis itself is available: LEAMP starts a dedicated server when the project cache is Redis.",
                                project.name, project.php,
                            ))
                        })?;
                }
            }
            Cache::Memcached => {
                return Err(LeampError::Service(
                    "Memcached integration is not implemented yet".into(),
                ));
            }
        }
        match project.web_server {
            WebServer::Nginx => {
                RuntimeLayout::discover().nginx()?;
            }
            WebServer::Apache => {
                RuntimeLayout::discover().apache()?;
            }
        }
        if project.mail {
            RuntimeLayout::discover().mailpit().map(|_| ())?;
        }
        Ok(())
    }

    #[cfg(not(windows))]
    pub fn php_socket(&self, project: &Project) -> PathBuf {
        self.paths
            .runtime
            .join("php")
            .join(&project.php)
            .join(format!("{}.sock", project.name))
    }

    /// Returns the `FastCGI` upstream for a project's PHP handler.
    #[must_use]
    #[cfg_attr(
        windows,
        expect(
            clippy::unused_self,
            reason = "Unix resolves the project socket through this shared service API"
        )
    )]
    pub fn php_upstream(&self, project: &Project) -> String {
        #[cfg(windows)]
        {
            format!("127.0.0.1:{}", php_cgi_port(&project.php))
        }
        #[cfg(not(windows))]
        {
            format!("unix:{}", self.php_socket(project).display())
        }
    }

    /// Returns the LEAMP-owned SQLite file for a project.
    ///
    /// The file lives under `LEAMP`'s data directory so project source
    /// directories are never polluted; an empty file is a valid SQLite
    /// database and most frameworks accept it as-is.
    #[must_use]
    pub fn sqlite_file(&self, project: &Project) -> PathBuf {
        self.paths
            .data
            .join("databases/sqlite")
            .join(format!("{}.sqlite", project.id))
    }

    /// Ensures the SQLite database file exists, creating an empty one.
    ///
    /// # Errors
    ///
    /// Returns an error when the directory or file cannot be created.
    pub fn ensure_sqlite(&self, project: &Project) -> Result<PathBuf> {
        let file = self.sqlite_file(project);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        if !file.is_file() {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file)?;
        }
        Ok(file)
    }

    /// Verifies the project's PHP can actually load `pdo_sqlite`.
    ///
    /// # Errors
    ///
    /// Returns an error when PHP cannot run, the extension is absent,
    /// or it fails to load (for example a missing `libsqlite3`).
    fn require_sqlite_support(&self, version: &str) -> Result<()> {
        self.require_php_module(version, "pdo_sqlite")
    }

    fn require_php_module(&self, version: &str, module: &str) -> Result<()> {
        let (php, _) = self.php_binaries(version)?;
        check_php_extension(
            &php,
            &RuntimeLayout::discover(),
            self.php_ini(version).as_deref(),
            version,
            module,
        )
    }

    #[cfg_attr(
        windows,
        expect(
            clippy::unused_self,
            reason = "Unix resolves per-user configuration through this shared service API"
        )
    )]
    pub fn php_ini(&self, version: &str) -> Option<PathBuf> {
        #[cfg(windows)]
        {
            let (php, _) = RuntimeLayout::discover().php(version).ok()?;
            let directory = php.parent()?;
            [directory.join("php.ini"), directory.join("../php.ini")]
                .into_iter()
                .find(|path| path.is_file())
        }
        #[cfg(not(windows))]
        {
            [
                RuntimeLayout::discover()
                    .root()
                    .join("php")
                    .join(version)
                    .join("etc/php.ini"),
                self.paths
                    .data
                    .join("runtimes/php")
                    .join(version)
                    .join("etc/php.ini"),
            ]
            .into_iter()
            .find(|path| path.is_file())
        }
    }

    pub fn php_command_args(&self, version: &str, args: &[String]) -> Vec<String> {
        let mut result = Vec::new();
        if let Some(ini) = self.php_ini(version) {
            result.extend(["-n".into(), "-c".into(), ini.display().to_string()]);
        }
        result.extend_from_slice(args);
        result
    }

    /// Builds PHP arguments for one project, including its PHP settings.
    pub fn php_command_args_for(&self, project: &Project, args: &[String]) -> Vec<String> {
        let mut result = self.php_command_args(&project.php, &[]);
        result.extend(project.php_settings.cli_arguments());
        result.extend_from_slice(args);
        result
    }

    /// Starts the `FastCGI` handler for one PHP version.
    ///
    /// Windows has no `php-fpm`, so a single `php-cgi -b` process serves every
    /// project that uses the same PHP version.
    ///
    /// # Errors
    ///
    /// Returns an error when PHP cannot be started or does not become ready.
    pub fn start_php(&self, version: &str, projects: &[Project]) -> Result<()> {
        #[cfg(windows)]
        {
            let _ = projects;
            let (_, cgi) = self.php_binaries(version)?;
            let port = php_cgi_port(version);
            let address = format!("127.0.0.1:{port}");
            let ini = self.php_ini(version);
            let config = ini.as_ref().map(|path| path.display().to_string());
            let mut args = vec!["-b", address.as_str()];
            if let Some(config) = config.as_deref() {
                args.extend(["-c", config]);
            }
            Self::start_or_restart(&php_unit(version), &cgi, &args)?;
            wait_for_tcp(port, &format!("PHP {version} CGI"))
        }
        #[cfg(not(windows))]
        {
            let (_, fpm) = self.php_binaries(version)?;
            let config = self.render_php(version, projects)?;
            let config_str = config
                .path
                .to_str()
                .ok_or_else(|| LeampError::Config("non-UTF-8 FPM config path".into()))?;
            if !service_needs_restart(config.changed, is_active(&php_unit(version))) {
                return Ok(());
            }
            if let Some(ini_path) = self.php_ini(version) {
                let ini = ini_path
                    .to_str()
                    .ok_or_else(|| LeampError::Config("non-UTF-8 PHP configuration path".into()))?;
                Self::start_or_restart(
                    &php_unit(version),
                    &fpm,
                    &["-n", "-c", ini, "-F", "-y", config_str],
                )
            } else {
                Self::start_or_restart(&php_unit(version), &fpm, &["-F", "-y", config_str])
            }
        }
    }

    #[cfg(not(windows))]
    pub fn render_php(&self, version: &str, projects: &[Project]) -> Result<RenderedConfig> {
        let dir = self.paths.config.join("generated/php").join(version);
        fs::create_dir_all(&dir)?;
        let runtime = self.paths.runtime.join("php").join(version);
        fs::create_dir_all(&runtime)?;
        let imagemagick_environment = RuntimeLayout::discover().imagemagick_environment();
        let mut pools = String::new();
        for project in projects.iter().filter(|p| p.php == version) {
            safe_config_path(&project.path)?;
            let socket = self.php_socket(project);
            let root = project.absolute_document_root()?;
            let xdebug_output = self.paths.state.join("logs/xdebug").join(&project.name);
            fs::create_dir_all(&xdebug_output)?;
            #[cfg(unix)]
            fs::set_permissions(&xdebug_output, fs::Permissions::from_mode(0o700))?;
            safe_config_path(&xdebug_output)?;
            let mut environment: BTreeMap<String, String> = imagemagick_environment
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).clone()))
                .collect();
            if let Ok(service_environment) = self.environment(project) {
                environment.extend(service_environment);
            }
            environment.extend(project.environment.clone());
            environment.entry("XDEBUG_MODE".into()).or_insert_with(|| {
                if project.xdebug.enabled {
                    "debug,develop".into()
                } else {
                    "off".into()
                }
            });
            let mut pool_environment = String::new();
            for (key, value) in &environment {
                if key.is_empty()
                    || !key
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    || value.chars().any(char::is_control)
                {
                    continue;
                }
                writeln!(pool_environment, "env[{key}] = {value}").map_err(|error| {
                    LeampError::Config(format!("cannot render PHP-FPM pool: {error}"))
                })?;
            }
            let settings = &project.php_settings;
            let xdebug_mode = environment
                .get("XDEBUG_MODE")
                .cloned()
                .unwrap_or_else(|| "off".into());
            write!(pools,
                "[{name}]\nlisten = {socket}\npm = ondemand\npm.max_children = {children}\npm.process_idle_timeout = {idle}s\npm.max_requests = {requests}\nchdir = {root}\ncatch_workers_output = yes\nclear_env = yes\n{pool_environment}php_admin_value[memory_limit] = {memory_limit}\nphp_admin_value[upload_max_filesize] = {upload_max_filesize}\nphp_admin_value[post_max_size] = {post_max_size}\nphp_admin_value[max_execution_time] = {max_execution_time}\nphp_admin_flag[display_errors] = {display_errors}\nphp_admin_value[xdebug.mode] = {xdebug_mode}\nphp_admin_value[xdebug.output_dir] = {xdebug_output}\nsecurity.limit_extensions = .php\n\n",
                name = project.name, socket = socket.display(), children = project.resources.fpm_max_children,
                idle = project.resources.fpm_idle_timeout_seconds, requests = project.resources.fpm_max_requests,
                root = root.display(), memory_limit = settings.memory_limit,
                upload_max_filesize = settings.upload_max_filesize,
                post_max_size = settings.post_max_size,
                max_execution_time = settings.max_execution_time,
                display_errors = if settings.display_errors { "on" } else { "off" },
                xdebug_mode = xdebug_mode,
                xdebug_output = xdebug_output.display(),
            ).map_err(|error| LeampError::Config(format!("cannot render PHP-FPM pool: {error}")))?;
        }
        let pool_file = dir.join("pools.conf");
        let changed = write_generated(&pool_file, pools.as_bytes(), 0o600)?;
        let config = format!(
            "[global]\npid = {pid}\nerror_log = {log}\ndaemonize = no\ninclude = {pool}\n",
            pid = runtime.join("php-fpm.pid").display(),
            log = self
                .paths
                .state
                .join(format!("logs/php-{version}.log"))
                .display(),
            pool = pool_file.display(),
        );
        let file = dir.join("php-fpm.conf");
        let changed = write_generated(&file, config.as_bytes(), 0o600)? || changed;
        Ok(RenderedConfig {
            path: file,
            changed,
        })
    }

    pub fn render_nginx(&self, projects: &[Project]) -> Result<RenderedConfig> {
        let dir = self.paths.config.join("generated/nginx");
        fs::create_dir_all(&dir)?;
        let mut servers = String::new();
        for project in projects.iter().filter(|p| p.web_server == WebServer::Nginx) {
            let root = project.absolute_document_root()?;
            safe_config_path(&root)?;
            project.php_settings.validate()?;
            let upstream = self.php_upstream(project);
            let port = project.web_port.ok_or_else(|| {
                LeampError::Config(format!("{} has no direct web port", project.name))
            })?;
            let host = project.domains().collect::<Vec<_>>().join(" ");
            write!(servers,
                "server {{\n listen 127.0.0.1:{port} default_server;\n server_name _;\n return 421;\n}}\nserver {{\n listen 127.0.0.1:{port};\n server_name {host} 127.0.0.1 localhost;\n root \"{root}\";\n index index.php index.html;\n client_max_body_size {post_max};\n location / {{ try_files $uri $uri/ /index.php?$query_string; }}\n location ~ /\\.(?!well-known(?:/|$)) {{ deny all; }}\n location ~* ^/config(?:/|$) {{ deny all; }}\n location ~* (?:^|/)(?:{files})$ {{ deny all; }}\n location ~* \\.(?:{extensions})$ {{ deny all; }}\n location ~* ~$ {{ deny all; }}\n location ~* ^/(?:site|sites|vendor)/.*\\.php$ {{ deny all; }}\n location ~* ^/wp-content/uploads/.*\\.php$ {{ deny all; }}\n location ~* (?:^|/)(?:wp-config(?:-sample)?|configuration|config)\\.php$ {{ deny all; }}\n location ~* \\.php$ {{\n  try_files $uri =404;\n  fastcgi_pass \"{upstream}\";\n  fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;\n  fastcgi_param SCRIPT_NAME $fastcgi_script_name;\n  fastcgi_param QUERY_STRING $query_string;\n  fastcgi_param REQUEST_METHOD $request_method;\n  fastcgi_param CONTENT_TYPE $content_type;\n  fastcgi_param CONTENT_LENGTH $content_length;\n  fastcgi_param REQUEST_URI $request_uri;\n  fastcgi_param DOCUMENT_URI $document_uri;\n  fastcgi_param DOCUMENT_ROOT $document_root;\n  fastcgi_param SERVER_PROTOCOL $server_protocol;\n  fastcgi_param GATEWAY_INTERFACE CGI/1.1;\n  fastcgi_param SERVER_SOFTWARE nginx/$nginx_version;\n  fastcgi_param SERVER_ADDR $server_addr;\n  fastcgi_param SERVER_PORT $server_port;\n  fastcgi_param REMOTE_ADDR $remote_addr;\n  fastcgi_param REMOTE_PORT $remote_port;\n  fastcgi_param SERVER_NAME $server_name;\n  fastcgi_param HTTP_HOST $http_host;\n  fastcgi_param HTTPS $fastcgi_https;\n }}\n}}\n",
                root = config_path(&root), upstream = upstream, files = SENSITIVE_WEB_FILES,
                extensions = SENSITIVE_WEB_EXTENSIONS,
                post_max = project.php_settings.post_max_size,
            ).map_err(|error| LeampError::Config(format!("cannot render nginx server: {error}")))?;
        }
        let tmp = self.paths.runtime.join("services/nginx-tmp");
        for sub in ["client-body", "proxy", "fastcgi", "uwsgi", "scgi"] {
            fs::create_dir_all(tmp.join(sub))?;
        }
        let config = format!(
            "pid \"{pid}\";\nerror_log \"{error}\";\nevents {{ worker_connections 256; }}\nhttp {{\n include \"{mime}\";\n access_log \"{access}\";\n server_tokens off;\n autoindex off;\n map $http_x_forwarded_proto $fastcgi_https {{\n default off;\n https on;\n }}\n client_body_temp_path \"{tmp}/client-body\";\n proxy_temp_path \"{tmp}/proxy\";\n fastcgi_temp_path \"{tmp}/fastcgi\";\n uwsgi_temp_path \"{tmp}/uwsgi\";\n scgi_temp_path \"{tmp}/scgi\";\n{servers}\n}}\n",
            mime = config_path(&RuntimeLayout::discover().nginx_mime_types()),
            pid = config_path(&self.paths.runtime.join("services/nginx.pid")),
            error = config_path(&self.paths.state.join("logs/nginx-error.log")),
            access = config_path(&self.paths.state.join("logs/nginx-access.log")),
            tmp = config_path(&tmp),
        );
        let file = dir.join("nginx.conf");
        let changed = write_generated(&file, config.as_bytes(), 0o600)?;
        Ok(RenderedConfig {
            path: file,
            changed,
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the generated Apache security baseline, modules and vhosts stay in one renderer"
    )]
    pub fn render_apache(&self, projects: &[Project]) -> Result<RenderedConfig> {
        let dir = self.paths.config.join("generated/apache");
        fs::create_dir_all(&dir)?;
        let runtime = RuntimeLayout::discover();
        let server_root = runtime.apache_server_root();
        let run_dir = self.paths.runtime.join("services/apache-run");
        fs::create_dir_all(&run_dir)?;
        let mut vhosts = String::new();
        let mut listens = BTreeSet::new();
        let mut module_config = String::new();
        let mpm = if cfg!(windows) {
            ("mpm_winnt", "mpm_winnt_module")
        } else {
            ("mpm_event", "mpm_event_module")
        };
        for (name, identifier) in [
            mpm,
            ("authz_core", "authz_core_module"),
            ("authz_host", "authz_host_module"),
            ("access_compat", "access_compat_module"),
            ("log_config", "log_config_module"),
            ("unixd", "unixd_module"),
            ("mime", "mime_module"),
            ("dir", "dir_module"),
            ("env", "env_module"),
            ("alias", "alias_module"),
            ("setenvif", "setenvif_module"),
            ("filter", "filter_module"),
            ("deflate", "deflate_module"),
            ("headers", "headers_module"),
            ("expires", "expires_module"),
            ("proxy", "proxy_module"),
            ("proxy_fcgi", "proxy_fcgi_module"),
            ("rewrite", "rewrite_module"),
        ] {
            let module = runtime.apache_modules_dir().join(format!("mod_{name}.so"));
            if module.is_file() {
                writeln!(
                    module_config,
                    "LoadModule {identifier} \"{}\"",
                    config_path(&module)
                )
                .map_err(|error| LeampError::Config(error.to_string()))?;
            }
        }
        for project in projects
            .iter()
            .filter(|p| p.web_server == WebServer::Apache)
        {
            let root = project.absolute_document_root()?;
            safe_config_path(&root)?;
            let upstream = self.php_upstream(project);
            let fcgi = if upstream.starts_with("unix:") {
                format!("{upstream}|fcgi://localhost")
            } else {
                format!("fcgi://{upstream}")
            };
            let port = project.web_port.ok_or_else(|| {
                LeampError::Config(format!("{} has no direct web port", project.name))
            })?;
            listens.insert(port);
            let aliases = project.domains().collect::<Vec<_>>().join(" ");
            write!(
                vhosts,
                r#"<VirtualHost 127.0.0.1:{port}>
 ServerName leamp.invalid
 <Location />
  Require all denied
 </Location>
</VirtualHost>
<VirtualHost 127.0.0.1:{port}>
 ServerName {host}
 ServerAlias {aliases} 127.0.0.1 localhost
 UseCanonicalPhysicalPort On
 DocumentRoot "{root}"
 DirectoryIndex index.php index.html
 SetEnvIf X-Forwarded-Proto "^https$" HTTPS=on
 <Directory "{root}">
  AllowOverride All
  Options +FollowSymLinks -Indexes -MultiViews
  Require all granted
  RewriteEngine On
  RewriteCond %{{REQUEST_URI}} !\.php(?:/|$) [NC]
  RewriteCond %{{REQUEST_FILENAME}} !-f
  RewriteCond %{{REQUEST_FILENAME}} !-d
  RewriteRule ^ index.php [QSA]
 </Directory>
 <LocationMatch "(?i)^/config(?:/|$)">
  Require all denied
 </LocationMatch>
 <LocationMatch "/\.(?!well-known(?:/|$))">
  Require all denied
 </LocationMatch>
 <LocationMatch "(?i)^/(?:site|sites|vendor)/.*\.php$">
  Require all denied
 </LocationMatch>
 <LocationMatch "(?i)^/wp-content/uploads/.*\.php$">
  Require all denied
 </LocationMatch>
 <FilesMatch "(?i)^\.(?!well-known$)">
  Require all denied
 </FilesMatch>
 <FilesMatch "(?i)(?:{files})$">
  Require all denied
 </FilesMatch>
 <FilesMatch "(?i)\.(?:{extensions})$|~$">
  Require all denied
 </FilesMatch>
 <FilesMatch "(?i)^(?:wp-config(?:-sample)?|configuration|config)\.php$">
  Require all denied
 </FilesMatch>
 <FilesMatch "(?i)\.php$">
  SetHandler "proxy:{fcgi}"
 </FilesMatch>
</VirtualHost>
"#,
                host = project.hostname,
                root = config_path(&root),
                fcgi = fcgi,
                files = SENSITIVE_WEB_FILES,
                extensions = SENSITIVE_WEB_EXTENSIONS,
            )
            .map_err(|error| LeampError::Config(format!("cannot render Apache vhost: {error}")))?;
        }
        let mut listen_config = String::new();
        for port in listens {
            let _ = writeln!(listen_config, "Listen 127.0.0.1:{port}");
        }
        let config = format!(
            "ServerRoot \"{server_root}\"\n{module_config}ServerName localhost\nServerTokens Prod\nServerSignature Off\nTraceEnable off\n{listen_config}DefaultRuntimeDir \"{run}\"\nPidFile \"{pid}\"\nErrorLog \"{error}\"\nLogFormat \"%h %l %u %t '%r' %>s %b\" leamp\nCustomLog \"{access}\" leamp\nTypesConfig \"{mime}\"\n{vhosts}",
            server_root = config_path(&server_root),
            run = config_path(&run_dir),
            pid = config_path(&self.paths.runtime.join("services/apache.pid")),
            error = config_path(&self.paths.state.join("logs/apache-error.log")),
            access = config_path(&self.paths.state.join("logs/apache-access.log")),
            mime = config_path(&runtime.apache_mime_types()),
        );
        let file = dir.join("httpd.conf");
        let changed = write_generated(&file, config.as_bytes(), 0o600)?;
        Ok(RenderedConfig {
            path: file,
            changed,
        })
    }

    pub fn ensure_mariadb(&self) -> Result<()> {
        let runtime = RuntimeLayout::discover();
        let (server, initializer, _) = runtime.mariadb()?;
        let base = self.paths.data.join("databases/mariadb/11.8");
        let data = base.join("data");
        fs::create_dir_all(&data)?;
        if begin_database_initialization(&data, data.join("mysql").is_dir())? {
            let basedir = runtime.mariadb_basedir();
            let output = Command::new(&initializer)
                .arg("--no-defaults")
                .arg(format!("--basedir={}", basedir.display()))
                .arg(format!("--datadir={}", data.display()))
                .arg("--auth-root-authentication-method=normal")
                .arg("--skip-test-db")
                .env("LD_LIBRARY_PATH", runtime.library_path())
                .output()?;
            if !output.status.success() {
                return Err(LeampError::Service(format!(
                    "MariaDB initialization failed: {}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
        }
        finish_database_initialization(&data)?;
        let config = self.render_mariadb(&data)?;
        let unit = "leamp-db-mariadb";
        if is_active(unit) && self.database_admin_ready(Database::Mariadb)? {
            return Ok(());
        }
        let defaults = format!("--defaults-file={}", config.display());
        self.start_shared_database(
            Database::Mariadb,
            unit,
            &server,
            &defaults,
            MARIADB_PORT,
            "mariadb.sock",
            "MariaDB",
        )
    }

    pub fn ensure_project_database(&self, project: &Project) -> Result<()> {
        if project.database != Database::Mariadb {
            return Ok(());
        }
        let secrets = self.project_secrets(project)?;
        validate_sql_identifier(&secrets.database_name)?;
        validate_sql_identifier(&secrets.database_user)?;
        if !secrets
            .database_password
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(LeampError::Config(
                "generated database password is invalid".into(),
            ));
        }
        let (_, _, client) = RuntimeLayout::discover().mariadb()?;
        let sql = format!(
            "CREATE DATABASE IF NOT EXISTS `{database}`; CREATE USER IF NOT EXISTS '{user}'@'localhost' IDENTIFIED BY '{password}'; ALTER USER '{user}'@'localhost' IDENTIFIED BY '{password}'; GRANT ALL PRIVILEGES ON `{database}`.* TO '{user}'@'localhost'; CREATE USER IF NOT EXISTS '{user}'@'127.0.0.1' IDENTIFIED BY '{password}'; ALTER USER '{user}'@'127.0.0.1' IDENTIFIED BY '{password}'; GRANT ALL PRIVILEGES ON `{database}`.* TO '{user}'@'127.0.0.1'; FLUSH PRIVILEGES;",
            database = secrets.database_name,
            user = secrets.database_user,
            password = secrets.database_password,
        );
        let mut command = self.mysql_admin_command(Database::Mariadb, &client)?;
        let mut child = command
            .env("LD_LIBRARY_PATH", RuntimeLayout::discover().library_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(|| LeampError::Service("MariaDB client stdin is unavailable".into()))?
            .write_all(sql.as_bytes())?;
        let output = child.wait_with_output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "MariaDB project provisioning failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(())
    }

    pub fn ensure_mysql(&self) -> Result<()> {
        let runtime = RuntimeLayout::discover();
        let (server, _) = runtime.mysql()?;
        let base = self.paths.data.join("databases/mysql/8.4");
        let data = base.join("data");
        fs::create_dir_all(&data)?;
        if begin_database_initialization(&data, data.join("mysql").is_dir())? {
            let output = Command::new(&server)
                .arg("--no-defaults")
                .arg("--initialize-insecure")
                .arg(format!(
                    "--lc-messages-dir={}",
                    runtime.mysql_messages_dir().display()
                ))
                .arg(format!("--datadir={}", data.display()))
                .env("LD_LIBRARY_PATH", runtime.library_path())
                .output()?;
            if !output.status.success() {
                return Err(LeampError::Service(format!(
                    "MySQL initialization failed: {}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
        }
        finish_database_initialization(&data)?;
        let config = self.render_mysql(&data)?;
        let unit = "leamp-db-mysql";
        if is_active(unit) && self.database_admin_ready(Database::Mysql)? {
            return Ok(());
        }
        let defaults = format!("--defaults-file={}", config.display());
        self.start_shared_database(
            Database::Mysql,
            unit,
            &server,
            &defaults,
            MYSQL_PORT,
            "mysql.sock",
            "MySQL",
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "one shared startup loop keeps database readiness behavior and diagnostics identical for MySQL and MariaDB"
    )]
    fn start_shared_database(
        &self,
        engine: Database,
        unit: &str,
        server: &Path,
        defaults: &str,
        port: u16,
        socket_name: &str,
        label: &str,
    ) -> Result<()> {
        let mut attempt = 1;
        loop {
            let result = self.start_database_attempt(
                engine,
                unit,
                server,
                defaults,
                port,
                socket_name,
                label,
            );
            if let Err(error) = result {
                if attempt < DATABASE_START_ATTEMPTS {
                    tracing::warn!(
                        database = label,
                        unit,
                        attempt,
                        %error,
                        "shared database did not become ready; retrying with stale endpoints cleared"
                    );
                    thread::sleep(DATABASE_START_RETRY_DELAY);
                    attempt += 1;
                    continue;
                }
                return Err(database_start_error(self, engine, unit, error));
            }
            return Ok(());
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "shared database start arguments are forwarded explicitly for one attempt"
    )]
    fn start_database_attempt(
        &self,
        engine: Database,
        unit: &str,
        server: &Path,
        defaults: &str,
        port: u16,
        socket_name: &str,
        label: &str,
    ) -> Result<()> {
        // Stop before removing endpoints so stale files never race a live server.
        Self::stop(unit)?;
        self.clear_database_endpoints(engine)?;
        Self::start_or_restart(unit, server, &[defaults])?;
        let deadline = Instant::now() + SERVICE_READY_TIMEOUT;
        wait_for_tcp_until(port, label, Some(unit), deadline)?;
        #[cfg(unix)]
        wait_for_file_until(
            &self.paths.runtime.join("services").join(socket_name),
            &format!("{label} socket"),
            Some(unit),
            deadline,
        )?;
        #[cfg(not(unix))]
        let _ = socket_name;
        self.wait_database_admin_until(engine, Some(unit), deadline)
    }

    #[cfg_attr(
        not(unix),
        allow(
            clippy::unnecessary_wraps,
            reason = "non-Unix platforms have no stale endpoint files to clear"
        )
    )]
    #[allow(
        clippy::unused_self,
        reason = "cleanup belongs to the shared service API even when non-Unix platforms have no endpoint files"
    )]
    fn clear_database_endpoints(&self, engine: Database) -> Result<()> {
        #[cfg(unix)]
        {
            let name = match engine {
                Database::Mariadb => "mariadb",
                Database::Mysql => "mysql",
                _ => return Ok(()),
            };
            let directory = self.paths.runtime.join("services");
            for file in [
                format!("{name}.sock"),
                format!("{name}.sock.lock"),
                format!("{name}.pid"),
            ] {
                let path = directory.join(file);
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(LeampError::Service(format!(
                            "cannot clear stale database endpoint {}: {error}",
                            path.display()
                        )));
                    }
                }
            }
        }
        #[cfg(not(unix))]
        let _ = engine;
        Ok(())
    }

    fn database_diagnostics(&self, engine: Database, unit: &str) -> String {
        let log_name = match engine {
            Database::Mariadb => "mariadb.log",
            _ => "mysql.log",
        };
        let log = read_file_tail(
            &self.paths.state.join("logs").join(log_name),
            DIAGNOSTIC_LOG_TAIL_BYTES,
        );
        format_database_diagnostics(
            unit,
            &backend::unit_diagnostic_state(unit),
            &backend::unit_journal_tail(unit, 16),
            &[(log_name, log.as_deref())],
        )
    }

    pub fn ensure_project_mysql_database(&self, project: &Project) -> Result<()> {
        if project.database != Database::Mysql {
            return Ok(());
        }
        let secrets = self.project_secrets(project)?;
        validate_sql_identifier(&secrets.database_name)?;
        validate_sql_identifier(&secrets.database_user)?;
        if !secrets
            .database_password
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(LeampError::Config(
                "generated database password is invalid".into(),
            ));
        }
        let (_, client) = RuntimeLayout::discover().mysql()?;
        let sql = format!(
            "CREATE DATABASE IF NOT EXISTS `{database}`; CREATE USER IF NOT EXISTS '{user}'@'localhost' IDENTIFIED BY '{password}'; ALTER USER '{user}'@'localhost' IDENTIFIED BY '{password}'; GRANT ALL PRIVILEGES ON `{database}`.* TO '{user}'@'localhost'; CREATE USER IF NOT EXISTS '{user}'@'127.0.0.1' IDENTIFIED BY '{password}'; ALTER USER '{user}'@'127.0.0.1' IDENTIFIED BY '{password}'; GRANT ALL PRIVILEGES ON `{database}`.* TO '{user}'@'127.0.0.1'; FLUSH PRIVILEGES;",
            database = secrets.database_name,
            user = secrets.database_user,
            password = secrets.database_password,
        );
        let mut command = self.mysql_admin_command(Database::Mysql, &client)?;
        let mut child = command
            .env("LD_LIBRARY_PATH", RuntimeLayout::discover().library_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(|| LeampError::Service("MySQL client stdin is unavailable".into()))?
            .write_all(sql.as_bytes())?;
        let output = child.wait_with_output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "MySQL project provisioning failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(())
    }

    fn render_mysql(&self, data: &Path) -> Result<PathBuf> {
        let directory = self.paths.config.join("generated/mysql");
        fs::create_dir_all(&directory)?;
        let files = self.paths.runtime.join("services/mysql-files");
        fs::create_dir_all(&files)?;
        let runtime = RuntimeLayout::discover();
        let basedir = if cfg!(windows) {
            let (server, _) = runtime.mysql()?;
            let root = server
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| LeampError::Config("MySQL base directory is unavailable".into()))?;
            format!("basedir={}\n", config_path(root))
        } else {
            String::new()
        };
        let skip_name_resolve = if cfg!(windows) {
            ""
        } else {
            "skip-name-resolve\n"
        };
        #[cfg(unix)]
        let socket = format!(
            "socket={}\n",
            config_path(&self.paths.runtime.join("services/mysql.sock"))
        );
        #[cfg(windows)]
        let socket = String::new();
        let (admin_init, _) = self.mysql_admin_files(Database::Mysql)?;
        let config = format!(
            "[client]\nport={port}\n{socket}[mysqld]\ninit-file=\"{admin_init}\"\ndatadir={data}\n{basedir}port={port}\nbind-address=127.0.0.1\n{socket}pid-file={pid}\nlog-error={log}\nlc-messages-dir={messages}\nmax-connections=40\nmysqlx=OFF\n{skip_name_resolve}disable-log-bin\nsecure-file-priv={files}\n",
            admin_init = config_path(&admin_init),
            port = MYSQL_PORT,
            data = config_path(data),
            pid = config_path(&self.paths.runtime.join("services/mysql.pid")),
            log = config_path(&self.paths.state.join("logs/mysql.log")),
            messages = config_path(&runtime.mysql_messages_dir()),
            files = config_path(&files),
        );
        let file = directory.join("my.cnf");
        atomic_write(&file, config.as_bytes(), 0o600)?;
        Ok(file)
    }

    pub fn ensure_postgres(&self) -> Result<()> {
        let layout = RuntimeLayout::discover();
        let (server, initdb, client) = layout.postgres()?;
        let output = Command::new(&server)
            .arg("--version")
            .env("LD_LIBRARY_PATH", layout.library_path())
            .output()?;
        let version = String::from_utf8_lossy(&output.stdout);
        let major = version
            .split_whitespace()
            .find_map(|value| {
                value
                    .split('.')
                    .next()
                    .filter(|value| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
            })
            .ok_or_else(|| LeampError::Config("cannot detect PostgreSQL major version".into()))?;
        let data = self.paths.data.join("databases/postgres").join(major);
        fs::create_dir_all(&data)?;
        #[cfg(unix)]
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        if begin_database_initialization(&data, data.join("PG_VERSION").is_file())? {
            let output = Command::new(initdb)
                .arg("-D")
                .arg(&data)
                .arg("-L")
                .arg(layout.postgres_share())
                .args([
                    "--username=leamp_admin",
                    "--encoding=UTF8",
                    "--locale=C",
                    "--auth-local=trust",
                    "--auth-host=scram-sha-256",
                ])
                .env("LD_LIBRARY_PATH", layout.library_path())
                .output()?;
            if !output.status.success() {
                return Err(LeampError::Service(format!(
                    "PostgreSQL initialization failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
        }
        finish_database_initialization(&data)?;
        let socket_dir = self.paths.runtime.join("services/postgres");
        fs::create_dir_all(&socket_dir)?;
        #[cfg(unix)]
        fs::set_permissions(&socket_dir, fs::Permissions::from_mode(0o700))?;
        let data = data.display().to_string();
        let libraries = format!("dynamic_library_path={}", layout.postgres_lib().display());
        let library_path = layout.library_path();
        if is_active("leamp-db-postgres")
            && postgres_admin_ready(&client, &socket_dir, &library_path)
        {
            return Ok(());
        }
        #[cfg(unix)]
        let socket = format!("unix_socket_directories={}", socket_dir.display());
        let port = format!("port={POSTGRES_PORT}");
        #[cfg(unix)]
        Self::start_or_restart(
            "leamp-db-postgres",
            &server,
            &[
                "-D",
                &data,
                "-c",
                "listen_addresses=127.0.0.1",
                "-c",
                &port,
                "-c",
                &socket,
                "-c",
                "unix_socket_permissions=0700",
                "-c",
                &libraries,
            ],
        )?;
        #[cfg(windows)]
        Self::start_or_restart(
            "leamp-db-postgres",
            &server,
            &[
                "-D",
                &data,
                "-c",
                "listen_addresses=127.0.0.1",
                "-c",
                &port,
                "-c",
                &libraries,
            ],
        )?;
        wait_for_postgres(&client, &socket_dir, &library_path)
    }

    pub fn ensure_project_postgres_database(&self, project: &Project) -> Result<()> {
        let secrets = self.project_secrets(project)?;
        let sql = postgres_provision_sql(&secrets)?;
        let layout = RuntimeLayout::discover();
        let (_, _, psql) = layout.postgres()?;
        let mut command = Command::new(psql);
        command.args([
            "--no-psqlrc",
            "--set=ON_ERROR_STOP=1",
            "--username=leamp_admin",
            "--dbname=postgres",
        ]);
        #[cfg(unix)]
        {
            command
                .arg(format!("--port={POSTGRES_PORT}"))
                .arg("--host")
                .arg(self.paths.runtime.join("services/postgres"));
        };
        #[cfg(windows)]
        {
            command
                .args(["--host=127.0.0.1"])
                .arg(format!("--port={POSTGRES_PORT}"));
        };
        let mut child = command
            .env("LD_LIBRARY_PATH", layout.library_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(|| LeampError::Service("PostgreSQL client stdin unavailable".into()))?
            .write_all(sql.as_bytes())?;
        let output = child.wait_with_output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "PostgreSQL project provisioning failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(())
    }

    pub(crate) fn ensure_shared_engine_held(&self, database: Database) -> Result<()> {
        match database {
            Database::Mariadb => self.ensure_mariadb(),
            Database::Mysql => self.ensure_mysql(),
            Database::Postgres => self.ensure_postgres(),
            Database::None | Database::Sqlite => Ok(()),
        }
    }

    pub(crate) fn ensure_project_shared_database_held(&self, project: &Project) -> Result<()> {
        match project.database {
            Database::Mariadb => self.ensure_project_database(project),
            Database::Mysql => self.ensure_project_mysql_database(project),
            Database::Postgres => self.ensure_project_postgres_database(project),
            Database::None | Database::Sqlite => Ok(()),
        }
    }

    /// Ensures the project database while the caller already holds its engine
    /// lock (or the project does not use a shared engine).
    pub(crate) fn ensure_database_held(&self, project: &Project) -> Result<()> {
        match project.database {
            Database::None => Ok(()),
            Database::Sqlite => self.ensure_sqlite(project).map(|_| ()),
            Database::Mariadb | Database::Mysql | Database::Postgres => {
                self.ensure_shared_engine_held(project.database)?;
                self.ensure_project_shared_database_held(project)
            }
        }
    }

    /// Ensures the project database and serializes shared engine work.
    pub fn ensure_database(&self, project: &Project) -> Result<()> {
        with_database_engine_lock(project.database, || self.ensure_database_held(project))
    }

    pub fn start_redis(&self, project: &Project) -> Result<u16> {
        let (server, _) = RuntimeLayout::discover().redis()?;
        let secrets = self.project_secrets(project)?;
        let port = secrets
            .redis_port
            .ok_or_else(|| LeampError::Config("Redis project port was not allocated".into()))?;
        let config = self.render_redis(project, port)?;
        let config = config
            .to_str()
            .ok_or_else(|| LeampError::Config("non-UTF-8 Redis configuration path".into()))?;
        Self::start_or_restart(&redis_unit(project), &server, &[config])?;
        wait_for_tcp(port, "Redis")?;
        Ok(port)
    }

    pub fn stop_redis(project: &Project) -> Result<()> {
        Self::stop(&redis_unit(project))
    }

    pub fn start_mailpit(&self, project: &Project) -> Result<(u16, u16)> {
        let server = RuntimeLayout::discover().mailpit()?;
        let secrets = self.project_secrets(project)?;
        let smtp = secrets
            .mail_smtp_port
            .ok_or_else(|| LeampError::Config("Mailpit project port was not allocated".into()))?;
        let http = smtp + MAIL_HTTP_OFFSET;
        let working = self
            .paths
            .runtime
            .join("services")
            .join(format!("mailpit-{}", project.name));
        fs::create_dir_all(&working)?;
        let data = working.join("mailpit.db");
        let data_str = data
            .to_str()
            .ok_or_else(|| LeampError::Config("non-UTF-8 Mailpit data path".into()))?;
        let smtp_addr = format!("127.0.0.1:{smtp}");
        let http_addr = format!("127.0.0.1:{http}");
        Self::start_or_restart(
            &mailpit_unit(project),
            &server,
            &[
                "--smtp",
                smtp_addr.as_str(),
                "--listen",
                http_addr.as_str(),
                "--database",
                data_str,
            ],
        )?;
        wait_for_tcp(smtp, "Mailpit SMTP")?;
        Ok((smtp, http))
    }

    pub fn stop_mailpit(project: &Project) -> Result<()> {
        Self::stop(&mailpit_unit(project))
    }

    fn allocate_mail_port(&self) -> Result<u16> {
        let mut used = self.used_mail_ports()?;
        used.extend(self.used_redis_ports()?);
        for port in MAIL_SMTP_START..=MAIL_SMTP_END {
            if !used.contains(&port)
                && TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).is_ok()
                && TcpListener::bind(SocketAddrV4::new(
                    Ipv4Addr::LOCALHOST,
                    port + MAIL_HTTP_OFFSET,
                ))
                .is_ok()
            {
                return Ok(port);
            }
        }
        Err(LeampError::Service(
            "no free LEAMP mail port is available".into(),
        ))
    }

    fn used_mail_ports(&self) -> Result<BTreeSet<u16>> {
        let directory = self.paths.data.join("databases/projects");
        if !directory.is_dir() {
            return Ok(BTreeSet::new());
        }
        let mut ports = BTreeSet::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "toml")
            {
                let secrets = Self::load_project_secrets(&entry.path())?;
                if let Some(smtp) = secrets.mail_smtp_port {
                    ports.insert(smtp);
                    ports.insert(smtp + MAIL_HTTP_OFFSET);
                }
            }
        }
        Ok(ports)
    }

    pub fn start_supervisor(&self, project: &Project) -> Result<()> {
        project.validate_supervisor()?;
        if !project.supervisor.enabled {
            return Ok(());
        }
        let executable = if project.supervisor.command[0] == "@php" {
            self.php_binaries(&project.php)?.0
        } else {
            let requested = PathBuf::from(&project.supervisor.command[0]);
            let candidate = if requested.is_absolute() {
                requested
            } else {
                project.path.join(requested)
            };
            let executable = candidate.canonicalize().map_err(|error| {
                LeampError::Config(format!(
                    "Couldn't find worker executable {}: {error}",
                    candidate.display()
                ))
            })?;
            if !Path::new(&project.supervisor.command[0]).is_absolute()
                && !executable.starts_with(&project.path)
            {
                return Err(LeampError::Config(
                    "Relative worker executable must stay inside the project folder.".into(),
                ));
            }
            executable
        };
        if !executable.is_file() {
            return Err(LeampError::RuntimeNotInstalled(
                executable.display().to_string(),
            ));
        }

        let unit = supervisor_unit(project);
        Self::stop(&unit)?;
        let worker_args = if project.supervisor.command[0] == "@php" {
            self.php_command_args_for(project, &project.supervisor.command[1..])
        } else {
            project.supervisor.command[1..].to_vec()
        };
        let runtime = RuntimeLayout::discover();
        let mut environment = BTreeMap::new();
        if let Ok(service_environment) = self.environment(project) {
            environment.extend(service_environment);
        }
        environment.extend(project.environment.clone());
        environment.entry("XDEBUG_MODE".into()).or_insert_with(|| {
            if project.xdebug.enabled {
                "debug,develop".into()
            } else {
                "off".into()
            }
        });
        environment.extend(
            runtime
                .imagemagick_environment()
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value)),
        );
        backend::start_supervised(
            &unit,
            &project.name,
            &project.path,
            &executable,
            &worker_args,
            &runtime.library_path(),
            &environment,
        )
    }

    pub fn stop_supervisor(project: &Project) -> Result<()> {
        Self::stop(&supervisor_unit(project))
    }

    pub fn environment(&self, project: &Project) -> Result<BTreeMap<String, String>> {
        let mut values = BTreeMap::new();
        if project.database == Database::Mariadb
            || project.database == Database::Mysql
            || project.database == Database::Postgres
            || project.cache == Cache::Redis
            || project.mail
        {
            let secrets = self.project_secrets(project)?;
            if matches!(
                project.database,
                Database::Mariadb | Database::Mysql | Database::Postgres
            ) {
                let port = project.database_port.ok_or_else(|| {
                    LeampError::Config(format!("{} has no database port", project.name))
                })?;
                let driver = if project.database == Database::Postgres {
                    "pgsql"
                } else {
                    "mysql"
                };
                values.insert("DB_CONNECTION".into(), driver.into());
                values.insert("DB_HOST".into(), "127.0.0.1".into());
                values.insert("DB_PORT".into(), port.to_string());
                values.insert("DB_DATABASE".into(), secrets.database_name.clone());
                values.insert("DB_USERNAME".into(), secrets.database_user.clone());
                values.insert("DB_PASSWORD".into(), secrets.database_password.clone());
                values.insert("LEAMP_DB_DRIVER".into(), driver.into());
                values.insert("LEAMP_DB_HOST".into(), "127.0.0.1".into());
                values.insert("LEAMP_DB_PORT".into(), port.to_string());
                values.insert("LEAMP_DB_NAME".into(), secrets.database_name);
                values.insert("LEAMP_DB_USER".into(), secrets.database_user);
                values.insert("LEAMP_DB_PASSWORD".into(), secrets.database_password);
            }
            if project.cache == Cache::Redis {
                let port = secrets.redis_port.ok_or_else(|| {
                    LeampError::Config("Redis project port was not allocated".into())
                })?;
                values.insert("REDIS_HOST".into(), "127.0.0.1".into());
                values.insert("REDIS_PORT".into(), port.to_string());
            }
            if project.mail {
                let smtp = secrets.mail_smtp_port.ok_or_else(|| {
                    LeampError::Config("Mailpit project port was not allocated".into())
                })?;
                values.insert("MAIL_MAILER".into(), "smtp".into());
                values.insert("MAIL_HOST".into(), "127.0.0.1".into());
                values.insert("MAIL_PORT".into(), smtp.to_string());
                values.insert(
                    "MAIL_WEB_URL".into(),
                    format!("http://127.0.0.1:{}", smtp + MAIL_HTTP_OFFSET),
                );
            }
        }
        if project.database == Database::Sqlite {
            values.insert("DB_CONNECTION".into(), "sqlite".into());
            values.insert(
                "DB_DATABASE".into(),
                self.sqlite_file(project).display().to_string(),
            );
        }
        Ok(values)
    }

    pub(crate) fn project_secrets(&self, project: &Project) -> Result<ProjectSecrets> {
        // Environment requests and startup run on different daemon tasks.
        // Serialize read/allocate/write so neither credentials nor port
        // reservations can be overwritten by a concurrent request.
        let _guard = SECRETS_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let directory = self.paths.data.join("databases/projects");
        fs::create_dir_all(&directory)?;
        let file = directory.join(format!("{}.toml", project.id));
        if file.is_file() {
            let mut secrets = Self::load_project_secrets(&file)?;
            let mut changed = false;
            if project.mail && secrets.mail_smtp_port.is_none() {
                secrets.mail_smtp_port = Some(self.allocate_mail_port()?);
                changed = true;
            }
            if project.cache == Cache::Redis && secrets.redis_port.is_none() {
                let mut used = self.used_mail_ports()?;
                if let Some(smtp) = secrets.mail_smtp_port {
                    used.extend([smtp, smtp + MAIL_HTTP_OFFSET]);
                }
                secrets.redis_port = Some(self.allocate_redis_port_excluding(&used)?);
                changed = true;
            }
            if changed {
                Self::save_project_secrets(&file, &secrets)?;
            }
            return Ok(secrets);
        }
        let database_name = project.name.replace('-', "_");
        validate_sql_identifier(&database_name)?;
        let database_user = format!(
            "{}_{}",
            database_name.chars().take(16).collect::<String>(),
            &project.id.simple().to_string()[..8]
        );
        let database_password = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let mail_smtp_port = project
            .mail
            .then(|| self.allocate_mail_port())
            .transpose()?;
        let mut used = BTreeSet::new();
        if let Some(smtp) = mail_smtp_port {
            used.extend([smtp, smtp + MAIL_HTTP_OFFSET]);
        }
        let redis_port = (project.cache == Cache::Redis)
            .then(|| self.allocate_redis_port_excluding(&used))
            .transpose()?;
        let secrets = ProjectSecrets {
            schema_version: 1,
            database_name,
            database_user,
            database_password,
            redis_port,
            mail_smtp_port,
        };
        Self::save_project_secrets(&file, &secrets)?;
        Ok(secrets)
    }

    /// Clears optional service ports that the project no longer enables.
    pub(crate) fn clear_disabled_service_ports(&self, project: &Project) -> Result<()> {
        let _guard = SECRETS_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let file = self
            .paths
            .data
            .join("databases/projects")
            .join(format!("{}.toml", project.id));
        if !file.is_file() {
            return Ok(());
        }
        let mut secrets = Self::load_project_secrets(&file)?;
        let mut changed = false;
        if !project.mail && secrets.mail_smtp_port.take().is_some() {
            changed = true;
        }
        if project.cache != Cache::Redis && secrets.redis_port.take().is_some() {
            changed = true;
        }
        if changed {
            Self::save_project_secrets(&file, &secrets)?;
        }
        Ok(())
    }

    /// Releases optional port reservations for a project that is being removed.
    pub(crate) fn retire_project_service_ports(&self, project: &Project) -> Result<()> {
        let _guard = SECRETS_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let file = self
            .paths
            .data
            .join("databases/projects")
            .join(format!("{}.toml", project.id));
        if !file.is_file() {
            return Ok(());
        }
        let mut secrets = Self::load_project_secrets(&file)?;
        let had_mail = secrets.mail_smtp_port.take().is_some();
        let had_redis = secrets.redis_port.take().is_some();
        if had_mail || had_redis {
            Self::save_project_secrets(&file, &secrets)?;
        }
        Ok(())
    }

    /// Clears stale optional port reservations for disabled or removed projects.
    ///
    /// Every configuration and secret file is handled independently so one
    /// corrupt file neither blocks reconciliation of the remaining projects nor
    /// releases port reservations for a project whose configuration exists but
    /// could not be parsed.
    #[allow(
        clippy::too_many_lines,
        reason = "one file-by-file reconciliation loop keeps all warnings together"
    )]
    pub(crate) fn reconcile_service_ports(&self) -> Vec<String> {
        let _guard = SECRETS_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut warnings = Vec::new();
        let config_dir = self.paths.config.join("projects");
        let mut projects = BTreeMap::new();
        let mut protected = BTreeSet::new();
        match fs::read_dir(&config_dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|extension| extension.to_str()) != Some("toml") {
                        continue;
                    }
                    let id = path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or_default()
                        .to_owned();
                    if id.is_empty() {
                        continue;
                    }
                    let loaded = fs::read_to_string(&path)
                        .map_err(|error| LeampError::Config(error.to_string()))
                        .and_then(|text| {
                            toml::from_str::<Project>(&text)
                                .map_err(|error| LeampError::Config(error.to_string()))
                        });
                    match loaded {
                        Ok(project) if project.id.to_string() == id => {
                            projects.insert(id, project);
                        }
                        Ok(project) => {
                            protected.insert(id);
                            warnings.push(format!(
                                "project configuration {} declares unexpected id {}",
                                path.display(),
                                project.id
                            ));
                        }
                        Err(error) => {
                            protected.insert(id);
                            warnings.push(format!(
                                "project configuration {} could not be read: {error}",
                                path.display()
                            ));
                        }
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                warnings.push(format!(
                    "could not inspect project configurations {}: {error}",
                    config_dir.display()
                ));
                return warnings;
            }
        }
        let secrets_dir = self.paths.data.join("databases/projects");
        let entries = match fs::read_dir(&secrets_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return warnings,
            Err(error) => {
                warnings.push(format!(
                    "could not inspect service port reservations {}: {error}",
                    secrets_dir.display()
                ));
                return warnings;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    warnings.push(format!("could not inspect service port entry: {error}"));
                    continue;
                }
            };
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("toml") {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_owned();
            if id.is_empty() || protected.contains(&id) {
                continue;
            }
            let mut secrets = match Self::load_project_secrets(&path) {
                Ok(secrets) => secrets,
                Err(error) => {
                    warnings.push(format!(
                        "service port reservation {} could not be read: {error}",
                        path.display()
                    ));
                    continue;
                }
            };
            let project = projects.get(&id);
            let mut changed = false;
            if !project.is_some_and(|project| project.mail)
                && secrets.mail_smtp_port.take().is_some()
            {
                changed = true;
            }
            if !project.is_some_and(|project| project.cache == Cache::Redis)
                && secrets.redis_port.take().is_some()
            {
                changed = true;
            }
            if changed && let Err(error) = Self::save_project_secrets(&path, &secrets) {
                warnings.push(format!(
                    "could not update service port reservation {}: {error}",
                    path.display()
                ));
            }
        }
        warnings
    }

    /// Returns unreadable persisted secret files for diagnostics without
    /// changing any file.
    pub(crate) fn service_secret_errors(&self) -> Vec<String> {
        let _guard = SECRETS_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let directory = self.paths.data.join("databases/projects");
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                return vec![format!(
                    "could not inspect {}: {error}",
                    directory.display()
                )];
            }
        };
        let mut errors = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("toml") {
                continue;
            }
            if let Err(error) = Self::load_project_secrets(&path) {
                errors.push(format!("{}: {error}", path.display()));
            }
        }
        errors
    }

    fn save_project_secrets(file: &Path, secrets: &ProjectSecrets) -> Result<()> {
        let encoded = toml::to_string_pretty(secrets)
            .map_err(|error| LeampError::Config(error.to_string()))?;
        atomic_write(file, encoded.as_bytes(), 0o600)
    }

    fn load_project_secrets(file: &Path) -> Result<ProjectSecrets> {
        let secrets: ProjectSecrets = toml::from_str(&fs::read_to_string(file)?)
            .map_err(|error| LeampError::Config(error.to_string()))?;
        if secrets.schema_version != 1
            || secrets
                .redis_port
                .is_some_and(|port| !(REDIS_PORT_START..=REDIS_PORT_END).contains(&port))
            || secrets
                .mail_smtp_port
                .is_some_and(|port| !(MAIL_SMTP_START..=MAIL_SMTP_END).contains(&port))
        {
            return Err(LeampError::Config(format!(
                "invalid project secrets schema or service port: {}",
                file.display()
            )));
        }
        Ok(secrets)
    }

    fn allocate_redis_port_excluding(&self, reserved: &BTreeSet<u16>) -> Result<u16> {
        let mut used = self.used_redis_ports()?;
        used.extend(self.used_mail_ports()?);
        used.extend(reserved);
        for port in REDIS_PORT_START..=REDIS_PORT_END {
            if !used.contains(&port)
                && TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).is_ok()
            {
                return Ok(port);
            }
        }
        Err(LeampError::Service(
            "no free LEAMP Redis port is available".into(),
        ))
    }

    fn used_redis_ports(&self) -> Result<BTreeSet<u16>> {
        let directory = self.paths.data.join("databases/projects");
        if !directory.is_dir() {
            return Ok(BTreeSet::new());
        }
        let mut ports = BTreeSet::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "toml")
            {
                let secrets = Self::load_project_secrets(&entry.path())?;
                ports.extend(secrets.redis_port);
            }
        }
        Ok(ports)
    }

    fn render_mariadb(&self, data: &Path) -> Result<PathBuf> {
        let directory = self.paths.config.join("generated/mariadb");
        fs::create_dir_all(&directory)?;
        let runtime = RuntimeLayout::discover();
        let basedir = if cfg!(windows) {
            format!("basedir={}\n", config_path(&runtime.mariadb_basedir()))
        } else {
            String::new()
        };
        let skip_name_resolve = if cfg!(windows) {
            ""
        } else {
            "skip-name-resolve\n"
        };
        #[cfg(unix)]
        let socket = format!(
            "socket={}\n",
            config_path(&self.paths.runtime.join("services/mariadb.sock"))
        );
        #[cfg(windows)]
        let socket = String::new();
        let (admin_init, _) = self.mysql_admin_files(Database::Mariadb)?;
        let config = format!(
            "[client]\nport={port}\n{socket}[mysqld]\ninit-file=\"{admin_init}\"\ndatadir={data}\n{basedir}port={port}\nbind-address=127.0.0.1\n{socket}pid-file={pid}\nlog-error={log}\nplugin-dir={plugins}\nlc-messages-dir={messages}\nmax-connections=40\n{skip_name_resolve}",
            admin_init = config_path(&admin_init),
            port = MARIADB_PORT,
            data = config_path(data),
            pid = config_path(&self.paths.runtime.join("services/mariadb.pid")),
            log = config_path(&self.paths.state.join("logs/mariadb.log")),
            plugins = config_path(&runtime.mariadb_plugin_dir()),
            messages = config_path(&runtime.mariadb_messages_dir()),
        );
        let file = directory.join("my.cnf");
        atomic_write(&file, config.as_bytes(), 0o600)?;
        Ok(file)
    }

    fn render_redis(&self, project: &Project, port: u16) -> Result<PathBuf> {
        let directory = self.paths.config.join("generated/redis");
        fs::create_dir_all(&directory)?;
        let working = self
            .paths
            .runtime
            .join("services")
            .join(format!("redis-{}", project.name));
        fs::create_dir_all(&working)?;
        let config = format!(
            "bind 127.0.0.1\nprotected-mode yes\nport {port}\ndaemonize no\nsupervised no\nsave \"\"\nappendonly no\nmaxmemory {memory}mb\nmaxmemory-policy allkeys-lru\ndir \"{working}\"\npidfile \"{pid}\"\nlogfile \"{log}\"\n",
            memory = project.resources.cache_memory_mb,
            working = config_path(&working),
            pid = config_path(&working.join("redis.pid")),
            log = config_path(
                &self
                    .paths
                    .state
                    .join(format!("logs/{}-redis.log", project.name))
            ),
        );
        let file = directory.join(format!("{}.conf", project.name));
        atomic_write(&file, config.as_bytes(), 0o600)?;
        Ok(file)
    }

    pub fn start_or_restart(unit: &str, executable: &Path, args: &[&str]) -> Result<()> {
        backend::start_or_restart(unit, executable, args)
    }

    pub fn stop(unit: &str) -> Result<()> {
        backend::stop(unit)
    }
}

fn composer_lock_has_package(project_path: &Path, package: &str) -> bool {
    let Ok(contents) = fs::read_to_string(project_path.join("composer.lock")) else {
        return false;
    };
    let Ok(document) = serde_json::from_str::<serde_json::Value>(&contents) else {
        return false;
    };
    ["packages", "packages-dev"].into_iter().any(|section| {
        document
            .get(section)
            .and_then(serde_json::Value::as_array)
            .is_some_and(|packages| {
                packages.iter().any(|item| {
                    item.get("name").and_then(serde_json::Value::as_str) == Some(package)
                })
            })
    })
}

pub fn php_unit(version: &str) -> String {
    format!("leamp-php-{}", version.replace('.', "-"))
}

#[cfg(windows)]
fn php_cgi_port(version: &str) -> u16 {
    version
        .rsplit('.')
        .next()
        .and_then(|minor| minor.parse::<u16>().ok())
        .map_or(11_800, |minor| 11_800 + minor)
}

fn config_path(path: &Path) -> String {
    #[cfg(windows)]
    {
        path.display().to_string().replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        path.display().to_string()
    }
}

pub fn redis_unit(project: &Project) -> String {
    format!("leamp-project-{}-redis", project.name)
}

pub fn mailpit_unit(project: &Project) -> String {
    format!("leamp-project-{}-mailpit", project.name)
}

pub fn supervisor_unit(project: &Project) -> String {
    format!("leamp-project-{}-supervisor", project.name)
}

fn validate_sql_identifier(identifier: &str) -> Result<()> {
    if identifier.is_empty()
        || identifier.len() > 64
        || !identifier
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        || !identifier
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
    {
        return Err(LeampError::Config(format!(
            "invalid managed SQL identifier: {identifier}"
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn php_matches_version(php: &Path, version: &str) -> bool {
    Command::new(php)
        .args(["-n", "-r", "echo PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION;"])
        .env("LD_LIBRARY_PATH", RuntimeLayout::discover().library_path())
        .output()
        .is_ok_and(|output| {
            output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == version
        })
}

#[cfg(not(windows))]
fn fpm_matches_version(fpm: &Path, version: &str) -> bool {
    Command::new(fpm)
        .args(["-n", "-v"])
        .env("LD_LIBRARY_PATH", RuntimeLayout::discover().library_path())
        .output()
        .is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains(&format!("PHP {version}."))
        })
}

fn check_php_extension(
    php: &Path,
    runtime: &RuntimeLayout,
    ini: Option<&Path>,
    version: &str,
    module: &str,
) -> Result<()> {
    let mut command = Command::new(php);
    command.env("LD_LIBRARY_PATH", runtime.library_path());
    for (key, value) in runtime.imagemagick_environment() {
        command.env(key, value);
    }
    if let Some(ini) = ini {
        // PHP processes historical options in order; `-m` must follow the
        // configuration flags or it lists modules before loading php.ini.
        command.arg("-n").arg("-c").arg(ini);
    }
    let output = command.arg("-m").output()?;
    php_module_check(
        version,
        module,
        output.status.success(),
        &String::from_utf8_lossy(&output.stdout),
        &String::from_utf8_lossy(&output.stderr),
    )
}

fn php_module_check(
    version: &str,
    module: &str,
    success: bool,
    stdout: &str,
    stderr: &str,
) -> Result<()> {
    if let Some(line) = stderr.lines().map(str::trim).find(|line| !line.is_empty()) {
        return Err(LeampError::RuntimeNotInstalled(format!(
            "PHP {version} configuration failed to load: {line}"
        )));
    }
    if !success {
        return Err(LeampError::RuntimeNotInstalled(format!(
            "PHP {version} could not run to check the {module} extension"
        )));
    }
    if stdout.lines().any(|line| line.trim() == module) {
        return Ok(());
    }
    Err(LeampError::RuntimeNotInstalled(format!(
        "PHP {version} lacks the {module} extension"
    )))
}

fn postgres_provision_sql(secrets: &ProjectSecrets) -> Result<String> {
    validate_sql_identifier(&secrets.database_name)?;
    validate_sql_identifier(&secrets.database_user)?;
    if secrets.database_password.is_empty()
        || !secrets
            .database_password
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(LeampError::Config(
            "generated PostgreSQL password is invalid".into(),
        ));
    }
    Ok(format!(
        "DO $leamp$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '{user}') THEN CREATE ROLE \"{user}\" LOGIN; END IF; END $leamp$;\nALTER ROLE \"{user}\" LOGIN PASSWORD '{password}';\nSELECT format('CREATE DATABASE %I OWNER %I', '{database}', '{user}') WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = '{database}')\n\\gexec\nREVOKE CONNECT ON DATABASE \"{database}\" FROM PUBLIC;\nGRANT CONNECT ON DATABASE \"{database}\" TO \"{user}\";\n",
        user = secrets.database_user,
        password = secrets.database_password,
        database = secrets.database_name
    ))
}

// Record intent before invoking an initializer. Its native sentinel may be
// created before the initializer finishes, so it cannot alone prove success.
fn begin_database_initialization(data: &Path, initialized: bool) -> Result<bool> {
    let marker = database_initialization_marker(data)?;
    if marker.exists() || (!initialized && fs::read_dir(data)?.next().is_some()) {
        return Err(incomplete_initialization(data));
    }
    if initialized {
        return Ok(false);
    }
    atomic_write(&marker, b"initialization pending\n", 0o600)?;
    Ok(true)
}

fn finish_database_initialization(data: &Path) -> Result<()> {
    match fs::remove_file(database_initialization_marker(data)?) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn incomplete_initialization(data: &Path) -> LeampError {
    LeampError::Service(format!(
        "Database initialization is incomplete at {}. Existing data was preserved; inspect or restore it before starting again.",
        data.display()
    ))
}

/// Returns the intent marker that accompanies one database data directory.
///
/// The marker lives beside the data directory: PostgreSQL's `initdb` refuses a
/// non-empty directory and names a dot-prefixed file as the blocker, so a
/// marker inside the directory would make every initialization fail.
fn database_initialization_marker(data: &Path) -> Result<PathBuf> {
    let parent = data.parent().ok_or_else(|| {
        LeampError::Config(format!(
            "database directory {} has no parent",
            data.display()
        ))
    })?;
    let name = data.file_name().ok_or_else(|| {
        LeampError::Config(format!("database directory {} has no name", data.display()))
    })?;
    let mut marker = OsString::from(name);
    marker.push(".leamp-initializing");
    Ok(parent.join(marker))
}

fn database_start_error(
    services: &Services<'_>,
    engine: Database,
    unit: &str,
    error: LeampError,
) -> LeampError {
    let diagnostics = services.database_diagnostics(engine, unit);
    if diagnostics.is_empty() {
        error
    } else {
        LeampError::Service(format!("{error}. {diagnostics}"))
    }
}

fn read_file_tail(path: &Path, max_bytes: u64) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if length > max_bytes {
        file.seek(SeekFrom::Start(length - max_bytes)).ok()?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn diagnostic_tail(text: &str, max_lines: usize) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(redact_diagnostic_line)
        .filter(|line| !line.is_empty())
        .collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

fn redact_diagnostic_line(line: &str) -> String {
    let sanitized: String = line
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    let lower = sanitized.to_ascii_lowercase();
    if ["password", "identified by", "mysql_pwd", "secret"]
        .iter()
        .any(|marker| lower.contains(marker))
    {
        return "[redacted sensitive log line]".into();
    }
    let mut characters = sanitized.chars();
    let mut excerpt: String = characters.by_ref().take(DIAGNOSTIC_LINE_CHARS).collect();
    if characters.next().is_some() {
        excerpt.push_str("...");
    }
    excerpt
}

fn format_database_diagnostics(
    unit: &str,
    state: &str,
    journal: &str,
    logs: &[(&str, Option<&str>)],
) -> String {
    fn section(output: &mut String, label: &str, text: &str, max_lines: usize) {
        let excerpt = diagnostic_tail(text, max_lines);
        if !excerpt.is_empty() {
            let _ = write!(output, "\n{label}:\n{excerpt}");
        }
    }
    let mut output = format!("Startup diagnostics for {unit}:");
    section(&mut output, "unit state", state, 8);
    section(&mut output, "journal", journal, 12);
    for (label, text) in logs {
        if let Some(text) = text {
            section(&mut output, label, text, 16);
        }
    }
    output
}

fn wait_for_tcp(port: u16, service: &str) -> Result<()> {
    wait_for_tcp_until(port, service, None, Instant::now() + SERVICE_READY_TIMEOUT)
}

fn wait_for_tcp_until(
    port: u16,
    service: &str,
    unit: Option<&str>,
    deadline: Instant,
) -> Result<()> {
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    loop {
        if TcpStream::connect_timeout(&address.into(), Duration::from_millis(100)).is_ok() {
            return Ok(());
        }
        if unit.is_some_and(backend::unit_exited) {
            return Err(LeampError::Service(format!(
                "{service} exited before becoming ready on 127.0.0.1:{port}"
            )));
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(SERVICE_READY_POLL);
    }
    Err(LeampError::Service(format!(
        "{service} did not become ready on 127.0.0.1:{port}"
    )))
}

#[cfg(all(test, unix))]
fn wait_for_file(path: &Path, description: &str) -> Result<()> {
    wait_for_file_until(
        path,
        description,
        None,
        Instant::now() + SERVICE_READY_TIMEOUT,
    )
}

#[cfg(unix)]
fn wait_for_file_until(
    path: &Path,
    description: &str,
    unit: Option<&str>,
    deadline: Instant,
) -> Result<()> {
    loop {
        if path.exists() {
            return Ok(());
        }
        if unit.is_some_and(backend::unit_exited) {
            return Err(LeampError::Service(format!(
                "{description} exited before {} was created",
                path.display()
            )));
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(SERVICE_READY_POLL);
    }
    Err(LeampError::Service(format!(
        "{description} {} was not created",
        path.display()
    )))
}

fn postgres_admin_ready(client: &Path, socket_dir: &Path, library_path: &str) -> bool {
    #[cfg(windows)]
    let _ = socket_dir;
    let mut command = Command::new(client);
    command.args([
        "--no-psqlrc",
        "--no-password",
        "--set=ON_ERROR_STOP=1",
        "--username=leamp_admin",
        "--dbname=postgres",
    ]);
    #[cfg(unix)]
    command.arg("--host").arg(socket_dir);
    #[cfg(windows)]
    command.arg("--host=127.0.0.1");
    command
        .arg(format!("--port={POSTGRES_PORT}"))
        .args([
            "--quiet",
            "--tuples-only",
            "--no-align",
            "--command=SELECT 1",
        ])
        .env("LD_LIBRARY_PATH", library_path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn wait_for_postgres(client: &Path, socket_dir: &Path, library_path: &str) -> Result<()> {
    let deadline = Instant::now() + SERVICE_READY_TIMEOUT;
    loop {
        if postgres_admin_ready(client, socket_dir, library_path) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(SERVICE_READY_POLL);
    }
    Err(LeampError::Service(
        "PostgreSQL did not become ready on its project socket".into(),
    ))
}

pub fn wait_for_unit_active(unit: &str, service: &str) -> Result<()> {
    backend::wait_active(unit, service)
}

pub fn is_active(unit: &str) -> bool {
    backend::is_active(unit)
}

fn safe_config_path(path: &Path) -> Result<()> {
    let text = path
        .to_str()
        .ok_or_else(|| LeampError::Config("non-UTF-8 project path".into()))?;
    if text.bytes().any(|b| {
        b.is_ascii_control()
            || matches!(b, b'"' | b'$' | b';' | b'{' | b'}')
            || (!cfg!(windows) && b == b'\\')
    }) {
        return Err(LeampError::Config(
            "project path contains characters unsafe for native service configuration".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_readiness_wait_polls_tcp_listeners() {
        assert!(SERVICE_READY_TIMEOUT >= Duration::from_secs(30));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        wait_for_tcp(port, "test listener").unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn service_readiness_wait_polls_socket_files() {
        let root = std::env::temp_dir().join(format!("leamp-ready-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("ready.sock");
        fs::write(&path, b"").unwrap();
        wait_for_file(&path, "test socket").unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn shared_database_cleanup_removes_stale_endpoints() {
        let (base, paths, _) = fixture();
        let services = Services { paths: &paths };
        let endpoints = paths.runtime.join("services");
        fs::create_dir_all(&endpoints).unwrap();
        for name in ["mysql.sock", "mysql.sock.lock", "mysql.pid"] {
            fs::write(endpoints.join(name), b"stale").unwrap();
        }
        fs::write(endpoints.join("mysql.live"), b"keep").unwrap();
        services.clear_database_endpoints(Database::Mysql).unwrap();
        assert!(!endpoints.join("mysql.sock").exists());
        assert!(!endpoints.join("mysql.sock.lock").exists());
        assert!(!endpoints.join("mysql.pid").exists());
        assert!(endpoints.join("mysql.live").exists());
        services.clear_database_endpoints(Database::Mysql).unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn database_diagnostics_are_bounded_and_redact_credentials() {
        let state = "LoadState=loaded\nActiveState=failed\nResult=exit-code\nExecMainStatus=1\n";
        let journal = format!(
            "line one\nline two\nMYSQL_PWD=super-secret\n{}",
            "x".repeat(400)
        );
        let log = "initializing\nidentified by 'hunter2'\nlast line\n";
        let diagnostics = format_database_diagnostics(
            "leamp-db-mysql",
            state,
            &journal,
            &[("mysql.log", Some(log))],
        );
        assert!(diagnostics.contains("Startup diagnostics for leamp-db-mysql"));
        assert!(diagnostics.contains("ActiveState=failed"));
        assert!(diagnostics.contains("journal:"));
        assert!(diagnostics.contains("mysql.log:"));
        assert!(diagnostics.contains("[redacted sensitive log line]"));
        assert!(diagnostics.contains("last line"));
        assert!(!diagnostics.contains("super-secret"));
        assert!(!diagnostics.contains("hunter2"));
        assert!(diagnostics.contains("..."));
        let journal_lines = diagnostics
            .split("journal:\n")
            .nth(1)
            .unwrap()
            .lines()
            .take_while(|line| !line.ends_with("log:"))
            .count();
        assert!(journal_lines <= 12, "{diagnostics}");
    }

    #[test]
    fn file_tail_reads_only_the_requested_suffix() {
        let root = std::env::temp_dir().join(format!("leamp-tail-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("mysql.log");
        fs::write(&path, b"0123456789abcdef").unwrap();
        assert_eq!(read_file_tail(&path, 4).as_deref(), Some("cdef"));
        assert_eq!(
            read_file_tail(&path, 64).as_deref(),
            Some("0123456789abcdef")
        );
        assert!(read_file_tail(&root.join("missing.log"), 4).is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_database_initialization_preserves_data_and_rejects_false_sentinels() {
        let root = std::env::temp_dir().join(format!("lw-init-{}", Uuid::new_v4()));
        let data = root.join("18");
        fs::create_dir_all(&data).unwrap();
        assert!(begin_database_initialization(&data, false).unwrap());
        assert_eq!(fs::read_dir(&data).unwrap().count(), 0);
        fs::create_dir(data.join("database")).unwrap();
        fs::write(data.join("database/important"), b"preserved").unwrap();
        begin_database_initialization(&data, true).unwrap_err();
        assert_eq!(
            fs::read(data.join("database/important")).unwrap(),
            b"preserved"
        );
        finish_database_initialization(&data).unwrap();
        assert!(!begin_database_initialization(&data, true).unwrap());
        fs::remove_dir_all(data.join("database")).unwrap();
        fs::write(data.join("unknown-data"), b"preserved").unwrap();
        begin_database_initialization(&data, false).unwrap_err();
        assert_eq!(fs::read(data.join("unknown-data")).unwrap(), b"preserved");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn initialization_marker_stays_beside_the_data_directory() {
        let root = std::env::temp_dir().join(format!("lw-init-marker-{}", Uuid::new_v4()));
        let data = root.join("18");
        fs::create_dir_all(&data).unwrap();
        let marker = database_initialization_marker(&data).unwrap();
        assert_eq!(marker, root.join("18.leamp-initializing"));
        assert!(begin_database_initialization(&data, false).unwrap());
        assert!(marker.is_file());
        assert_eq!(fs::read_dir(&data).unwrap().count(), 0);
        finish_database_initialization(&data).unwrap();
        assert!(!marker.exists());
        fs::remove_dir_all(root).unwrap();
    }

    pub(super) fn fixture() -> (PathBuf, Paths, Project) {
        let base = std::env::temp_dir().join(format!("leamp-services-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let source = base.join("source");
        fs::create_dir_all(&source).unwrap();
        let input = serde_json::from_value(serde_json::json!({
            "path": source, "name": "demo", "hostname": "demo.test",
            "autostart": false, "database": "mariadb"
        }))
        .unwrap();
        let project = Project::from_new(input, &leamp_core::GlobalConfig::default()).unwrap();
        (base, paths, project)
    }

    #[test]
    fn unchanged_shared_configurations_do_not_request_restarts() {
        let (base, paths, mut project) = fixture();
        project.web_port = Some(40_100);
        project.web_server = WebServer::Nginx;
        let services = Services { paths: &paths };
        assert!(
            services
                .render_nginx(std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        assert!(
            !services
                .render_nginx(std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        project.hostname = "renamed.test".into();
        assert!(
            services
                .render_nginx(std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        project.web_server = WebServer::Apache;
        assert!(
            services
                .render_apache(std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        assert!(
            !services
                .render_apache(std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        project.web_port = Some(40_101);
        assert!(
            services
                .render_apache(std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        assert!(!service_needs_restart(false, true));
        assert!(service_needs_restart(true, true));
        assert!(service_needs_restart(false, false));
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn unchanged_php_pool_configuration_does_not_request_a_restart() {
        let (base, paths, mut project) = fixture();
        let services = Services { paths: &paths };
        assert!(
            services
                .render_php(&project.php, std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        assert!(
            !services
                .render_php(&project.php, std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        project.resources.fpm_max_children += 1;
        assert!(
            services
                .render_php(&project.php, std::slice::from_ref(&project))
                .unwrap()
                .changed
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn php_pool_and_web_servers_use_settings_xdebug_and_additional_domains() {
        let (base, paths, mut project) = fixture();
        project.web_port = Some(40_100);
        project.database_port = Some(33_120);
        project.additional_domains = vec!["www.demo.test".into()];
        project.php_settings.memory_limit = "256M".into();
        project.php_settings.upload_max_filesize = "32M".into();
        project.php_settings.post_max_size = "64M".into();
        project.php_settings.max_execution_time = 120;
        project.php_settings.display_errors = false;
        project.xdebug.enabled = false;
        let services = Services { paths: &paths };
        services
            .render_php(&project.php, std::slice::from_ref(&project))
            .unwrap();
        let pools = paths
            .config
            .join("generated/php")
            .join(&project.php)
            .join("pools.conf");
        let text = fs::read_to_string(&pools).unwrap();
        assert!(text.contains("php_admin_value[memory_limit] = 256M"));
        assert!(text.contains("php_admin_value[upload_max_filesize] = 32M"));
        assert!(text.contains("php_admin_value[post_max_size] = 64M"));
        assert!(text.contains("php_admin_value[max_execution_time] = 120"));
        assert!(text.contains("php_admin_flag[display_errors] = off"));
        assert!(text.contains("env[XDEBUG_MODE] = off"));
        assert!(text.contains("php_admin_value[xdebug.mode] = off"));
        assert!(text.contains("env[LEAMP_DB_NAME] = demo"));
        assert!(text.contains("env[LEAMP_DB_PORT] = 33120"));
        assert!(text.contains("env[LEAMP_DB_DRIVER] = mysql"));
        let nginx = services
            .render_nginx(std::slice::from_ref(&project))
            .unwrap();
        let text = fs::read_to_string(nginx.path).unwrap();
        assert!(text.contains("server_name demo.test www.demo.test 127.0.0.1 localhost;"));
        assert!(text.contains("server_tokens off;"));
        assert!(text.contains("client_max_body_size 64M;"));
        assert!(text.contains("location ~* \\.php$ {"));
        assert!(text.contains("location ~* ^/config(?:/|$) { deny all; }"));
        assert!(text.contains(&format!(
            "location ~* (?:^|/)(?:{SENSITIVE_WEB_FILES})$ {{ deny all; }}"
        )));
        assert!(text.contains(&format!(
            "location ~* \\.(?:{SENSITIVE_WEB_EXTENSIONS})$ {{ deny all; }}"
        )));
        assert!(text.contains("location ~* ^/(?:site|sites|vendor)/.*\\.php$ { deny all; }"));
        project.web_server = WebServer::Apache;
        let apache = services
            .render_apache(std::slice::from_ref(&project))
            .unwrap();
        let text = fs::read_to_string(apache.path).unwrap();
        assert!(text.contains("ServerAlias demo.test www.demo.test 127.0.0.1 localhost"));
        assert!(text.contains("AllowOverride All"));
        assert!(text.contains("Options +FollowSymLinks -Indexes -MultiViews"));
        assert!(text.contains(&format!("<FilesMatch \"(?i)(?:{SENSITIVE_WEB_FILES})$\">")));
        assert!(text.contains(&format!(
            "<FilesMatch \"(?i)\\.(?:{SENSITIVE_WEB_EXTENSIONS})$|~$\">"
        )));
        assert!(text.contains("<FilesMatch \"(?i)\\.php$\">"));
        assert!(text.contains("Require all denied"));
        assert!(text.contains("ServerSignature Off"));

        project.xdebug.enabled = true;
        project
            .environment
            .insert("XDEBUG_MODE".into(), "profile".into());
        services
            .render_php(&project.php, std::slice::from_ref(&project))
            .unwrap();
        let text = fs::read_to_string(&pools).unwrap();
        assert!(text.contains("env[XDEBUG_MODE] = profile"));
        assert!(text.contains("php_admin_value[xdebug.mode] = profile"));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn nginx_upload_limit_follows_project_post_max_size() {
        let (base, paths, mut project) = fixture();
        project.web_port = Some(40_100);
        project.php_settings.post_max_size = "96M".into();
        project.php_settings.upload_max_filesize = "32M".into();
        let services = Services { paths: &paths };
        let nginx = services
            .render_nginx(std::slice::from_ref(&project))
            .unwrap();
        let text = fs::read_to_string(nginx.path).unwrap();
        assert!(text.contains("client_max_body_size 96M;"));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn enabling_services_allocates_missing_ports_without_changing_credentials() {
        let (base, paths, mut project) = fixture();
        let services = Services { paths: &paths };
        let original = services.project_secrets(&project).unwrap();
        assert!(original.redis_port.is_none());
        assert!(original.mail_smtp_port.is_none());
        project.cache = Cache::Redis;
        project.mail = true;
        let updated = services.project_secrets(&project).unwrap();
        assert!(updated.redis_port.is_some());
        assert!(updated.mail_smtp_port.is_some());
        assert_ne!(updated.redis_port, updated.mail_smtp_port);
        assert_eq!(updated.database_password, original.database_password);
        assert_eq!(updated.database_user, original.database_user);
        assert_eq!(updated.database_name, original.database_name);
        let persisted = services.project_secrets(&project).unwrap();
        assert_eq!(persisted.redis_port, updated.redis_port);
        assert_eq!(persisted.mail_smtp_port, updated.mail_smtp_port);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn invalid_persisted_mail_port_is_reported_without_overflow() {
        let (base, paths, project) = fixture();
        let services = Services { paths: &paths };
        let mut secrets = services.project_secrets(&project).unwrap();
        secrets.mail_smtp_port = Some(65_535);
        Services::save_project_secrets(
            &paths
                .data
                .join(format!("databases/projects/{}.toml", project.id)),
            &secrets,
        )
        .unwrap();
        services
            .project_secrets(&project)
            .err()
            .expect("invalid port was accepted");
        services.used_mail_ports().unwrap_err();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn concurrent_environment_requests_keep_one_set_of_credentials() {
        let (base, paths, mut project) = fixture();
        project.cache = Cache::Redis;
        project.mail = true;
        let results = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        Services { paths: &paths }
                            .project_secrets(&project)
                            .unwrap()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect::<Vec<_>>()
        });
        for secrets in &results {
            assert_eq!(secrets.database_password, results[0].database_password);
            assert_eq!(secrets.redis_port, results[0].redis_port);
            assert_eq!(secrets.mail_smtp_port, results[0].mail_smtp_port);
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn detects_composer_packages_without_string_matching() {
        let root =
            std::env::temp_dir().join(format!("leamp-composer-lock-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("composer.lock"),
            r#"{"packages":[{"name":"predis/predis"}],"packages-dev":[]}"#,
        )
        .unwrap();
        assert!(composer_lock_has_package(&root, "predis/predis"));
        assert!(!composer_lock_has_package(&root, "ext-redis"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_config_injection() {
        safe_config_path(Path::new("/tmp/evil\nlisten=0.0.0.0")).unwrap_err();
        safe_config_path(Path::new("/tmp/safe site")).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn shared_database_ports_are_unique_and_below_ephemeral_range() {
        let ports = [
            database_service_port(Database::Mariadb).unwrap(),
            database_service_port(Database::Mysql).unwrap(),
            database_service_port(Database::Postgres).unwrap(),
        ];
        assert_eq!(ports, [23_071, 23_072, 23_073]);
        assert!(
            ports.iter().all(|port| (1_024..32_768).contains(port)),
            "{ports:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn rendered_database_configs_pin_the_runtime_socket() {
        let root =
            std::env::temp_dir().join(format!("leamp-services-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime: root.join("runtime"),
        };
        let services = Services { paths: &paths };
        let mariadb = services
            .render_mariadb(&paths.data.join("mariadb"))
            .unwrap();
        let text = std::fs::read_to_string(mariadb).unwrap();
        assert!(text.contains(&format!(
            "socket={}",
            paths.runtime.join("services/mariadb.sock").display()
        )));
        let mysql = services.render_mysql(&paths.data.join("mysql")).unwrap();
        let text = std::fs::read_to_string(mysql).unwrap();
        assert!(text.contains(&format!(
            "socket={}",
            paths.runtime.join("services/mysql.sock").display()
        )));
        assert!(text.contains("mysqlx=OFF"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sql_identifiers_are_conservative() {
        validate_sql_identifier("acme").unwrap();
        validate_sql_identifier("shop_2026").unwrap();
        validate_sql_identifier("9shop").unwrap_err();
        validate_sql_identifier("shop`; DROP DATABASE mysql;--").unwrap_err();
    }

    #[cfg(unix)]
    #[test]
    fn php_module_check_loads_the_supplied_configuration() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = std::env::temp_dir().join(format!("lw-php-check-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let php = root.join("php");
        fs::write(
            &php,
            "#!/bin/sh\nif [ \"$1\" = \"-n\" ] && [ \"$2\" = \"-c\" ] && [ -f \"$3\" ] && [ \"$4\" = \"-m\" ]; then\n printf 'PDO\\nredis\\n'\nelse\n printf 'PDO\\n'\nfi\n",
        )
        .unwrap();
        fs::set_permissions(&php, fs::Permissions::from_mode(0o700)).unwrap();
        let ini = root.join("php.ini");
        fs::write(&ini, "extension=redis.so\n").unwrap();
        let runtime = RuntimeLayout::from_root(root.clone());
        check_php_extension(&php, &runtime, Some(&ini), "8.4", "redis").unwrap();
        let error = check_php_extension(&php, &runtime, None, "8.4", "redis")
            .unwrap_err()
            .to_string();
        assert!(error.contains("lacks the redis extension"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn php_module_check_surfaces_startup_failures() {
        let warning = php_module_check(
            "8.4",
            "pdo_pgsql",
            true,
            "PDO\npdo_pgsql\n",
            "PHP Warning: PHP Startup: Unable to load dynamic library 'redis.so'\n",
        )
        .unwrap_err()
        .to_string();
        assert!(warning.contains("PHP 8.4 configuration failed to load"));
        assert!(warning.contains("redis.so"));
        php_module_check("8.4", "pdo_pgsql", true, "PDO\npdo_pgsql\n", "").unwrap();
        let missing = php_module_check("8.4", "redis", true, "PDO\n", "")
            .unwrap_err()
            .to_string();
        assert!(missing.contains("lacks the redis extension"));
        let failed = php_module_check("8.4", "pdo_pgsql", false, "", "")
            .unwrap_err()
            .to_string();
        assert!(failed.contains("could not run"));
    }

    #[cfg(unix)]
    #[test]
    fn postgres_admin_ready_checks_the_socket_and_exit_status() {
        use std::os::unix::fs::PermissionsExt as _;
        let (base, paths) = fixture_paths();
        let script = base.join("fake-psql");
        let args_file = base.join("psql.args");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexit 0\n",
                args_file.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let socket = paths.runtime.join("services/postgres");
        assert!(postgres_admin_ready(&script, &socket, ""));
        let args = fs::read_to_string(&args_file).unwrap();
        assert!(args.contains("--host"));
        assert!(args.contains("--command=SELECT 1"));
        assert!(args.contains("--port=23073"));
        fs::write(&script, "#!/bin/sh\nexit 1\n").unwrap();
        assert!(!postgres_admin_ready(&script, &socket, ""));
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    fn fixture_paths() -> (PathBuf, Paths) {
        let base = std::env::temp_dir().join(format!("leamp-services-paths-{}", Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        (base, paths)
    }

    #[test]
    fn retiring_services_releases_persisted_ports_without_losing_database_credentials() {
        let (base, paths, mut project) = fixture();
        project.cache = Cache::Redis;
        project.mail = true;
        let services = Services { paths: &paths };
        let original = services.project_secrets(&project).unwrap();
        assert!(original.redis_port.is_some());
        assert!(original.mail_smtp_port.is_some());
        assert_eq!(services.reconcile_service_ports(), Vec::<String>::new());
        let reconciled = services.project_secrets(&project).unwrap();
        assert_eq!(reconciled.database_password, original.database_password);
        assert!(reconciled.redis_port.is_some());
        assert!(reconciled.mail_smtp_port.is_some());

        project.cache = Cache::None;
        project.mail = false;
        services.clear_disabled_service_ports(&project).unwrap();
        let disabled = services.project_secrets(&project).unwrap();
        assert!(disabled.redis_port.is_none());
        assert!(disabled.mail_smtp_port.is_none());
        assert_eq!(disabled.database_password, original.database_password);

        project.cache = Cache::Redis;
        project.mail = true;
        let reenabled = services.project_secrets(&project).unwrap();
        assert!(reenabled.redis_port.is_some());
        assert!(reenabled.mail_smtp_port.is_some());
        services.retire_project_service_ports(&project).unwrap();
        let secrets_file = paths
            .data
            .join("databases/projects")
            .join(format!("{}.toml", project.id));
        let retired = Services::load_project_secrets(&secrets_file).unwrap();
        assert!(retired.redis_port.is_none());
        assert!(retired.mail_smtp_port.is_none());
        assert_eq!(retired.database_password, original.database_password);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn postgres_provisioning_rejects_password_injection() {
        let mut secrets = ProjectSecrets {
            schema_version: 1,
            database_name: "acme".into(),
            database_user: "acme".into(),
            database_password: "generated123".into(),
            redis_port: None,
            mail_smtp_port: None,
        };
        let sql = postgres_provision_sql(&secrets).unwrap();
        assert!(sql.contains("REVOKE CONNECT ON DATABASE \"acme\" FROM PUBLIC"));
        assert!(sql.contains("\\gexec"));
        secrets.database_password = "'; DROP DATABASE postgres; --".into();
        postgres_provision_sql(&secrets).unwrap_err();
    }
    #[test]
    fn shared_engine_lock_serializes_same_engine_and_releases_after_failure() {
        use std::sync::mpsc;
        use std::time::Duration as StdDuration;

        let (held_tx, held_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let owner = std::thread::spawn(move || {
            with_database_engine_lock(Database::Mariadb, || {
                held_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                Ok(())
            })
            .unwrap();
        });
        held_rx.recv_timeout(StdDuration::from_secs(2)).unwrap();

        let (same_tx, same_rx) = mpsc::channel();
        let same = std::thread::spawn(move || {
            with_database_engine_lock(Database::Mariadb, || {
                same_tx.send(()).unwrap();
                Ok(())
            })
            .unwrap();
        });
        let same_entered_early = same_rx.recv_timeout(StdDuration::from_millis(100)).is_ok();

        let (other_tx, other_rx) = mpsc::channel();
        let other = std::thread::spawn(move || {
            with_database_engine_lock(Database::Mysql, || {
                other_tx.send(()).unwrap();
                Ok(())
            })
            .unwrap();
        });
        let other_entered = other_rx.recv_timeout(StdDuration::from_secs(2)).is_ok();
        let sqlite_result = with_database_engine_lock(Database::Sqlite, || Ok(true));

        release_tx.send(()).unwrap();
        let same_entered_after_release = same_rx.recv_timeout(StdDuration::from_secs(2)).is_ok();
        owner.join().unwrap();
        same.join().unwrap();
        other.join().unwrap();

        assert!(
            !same_entered_early,
            "same-engine work entered before release"
        );
        assert!(other_entered, "a different engine was blocked");
        assert!(sqlite_result.unwrap());
        assert!(
            same_entered_after_release,
            "same-engine work stayed blocked"
        );

        let failed = with_database_engine_lock(Database::Postgres, || {
            Err::<(), _>(LeampError::Service("simulated start failure".into()))
        });
        assert!(failed.is_err());
        with_database_engine_lock(Database::Postgres, || Ok(())).unwrap();
    }

    #[test]
    fn port_reconciliation_is_per_file_and_protects_corrupt_configs() {
        let (base, paths, mut project) = fixture();
        project.cache = Cache::Redis;
        project.mail = true;
        let services = Services { paths: &paths };
        crate::save_project(&paths, &project).unwrap();
        let original = services.project_secrets(&project).unwrap();
        assert!(original.redis_port.is_some() && original.mail_smtp_port.is_some());
        let secrets_dir = paths.data.join("databases/projects");

        let corrupt_secret_id = "00000000-0000-0000-0000-000000000001";
        fs::write(
            secrets_dir.join(format!("{corrupt_secret_id}.toml")),
            "schema_version = [",
        )
        .unwrap();

        let stale_id = Uuid::new_v4();
        let stale = ProjectSecrets {
            schema_version: 1,
            database_name: "stale".into(),
            database_user: "stale".into(),
            database_password: "generated123".into(),
            redis_port: Some(40_123),
            mail_smtp_port: Some(41_123),
        };
        Services::save_project_secrets(&secrets_dir.join(format!("{stale_id}.toml")), &stale)
            .unwrap();

        let corrupt_project_id = Uuid::new_v4();
        let corrupt_project_file = paths
            .config
            .join("projects")
            .join(format!("{corrupt_project_id}.toml"));
        fs::create_dir_all(corrupt_project_file.parent().unwrap()).unwrap();
        fs::write(&corrupt_project_file, "invalid = [").unwrap();
        let protected = ProjectSecrets {
            schema_version: 1,
            database_name: "protected".into(),
            database_user: "protected".into(),
            database_password: "generated123".into(),
            redis_port: Some(40_124),
            mail_smtp_port: Some(41_124),
        };
        Services::save_project_secrets(
            &secrets_dir.join(format!("{corrupt_project_id}.toml")),
            &protected,
        )
        .unwrap();

        let warnings = services.reconcile_service_ports();
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains(corrupt_secret_id)),
            "{warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains(&corrupt_project_file.display().to_string())),
            "{warnings:?}"
        );

        let current =
            Services::load_project_secrets(&secrets_dir.join(format!("{}.toml", project.id)))
                .unwrap();
        assert_eq!(current.redis_port, original.redis_port);
        assert_eq!(current.mail_smtp_port, original.mail_smtp_port);

        let stale_after =
            Services::load_project_secrets(&secrets_dir.join(format!("{stale_id}.toml"))).unwrap();
        assert!(stale_after.redis_port.is_none());
        assert!(stale_after.mail_smtp_port.is_none());

        let protected_after =
            Services::load_project_secrets(&secrets_dir.join(format!("{corrupt_project_id}.toml")))
                .unwrap();
        assert_eq!(protected_after.redis_port, Some(40_124));
        assert_eq!(protected_after.mail_smtp_port, Some(41_124));

        let errors = services.service_secret_errors();
        assert!(
            errors.iter().any(|error| error.contains(corrupt_secret_id)),
            "{errors:?}"
        );
        fs::remove_dir_all(base).unwrap();
    }
}
