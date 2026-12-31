use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use leamp_core::{
    Cache, DaemonPhase, Database, ExecutionSpec, LeampError, NewProject, Paths, Profile,
    ProjectFolderSummary, ProjectFolders, Request, Response, ShellIntegrationStatus,
    SupervisorConfig, SupervisorUpdate, UpdateOptions, WebServer, XdebugAction,
    certificate::CaPaths,
    cms::CmsConnectionReport,
    copy, daemon_endpoint_absent,
    database::{CompressionFormat, DatabaseOperationResult, DatabaseSnapshot, SnapshotSelector},
    hosts::{HostsSync, HostsSyncLock},
    send_request, update_input,
};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::{
    ffi::OsString,
    io::{BufRead, IsTerminal, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// How long `leamp start` waits without any status reply before reporting
/// an error. A daemon that answers `ready = false` is still restoring and keeps
/// this deadline moving, so project count does not cap startup time.
const STARTUP_SILENCE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Parser)]
#[command(name = "leamp", version, about = "Run LEAMP projects")]
struct Cli {
    #[command(subcommand)]
    command: CommandKind,
}

#[allow(
    clippy::large_enum_variant,
    reason = "the clap subcommand tree mirrors the documented CLI grammar"
)]
#[derive(Subcommand)]
enum CommandKind {
    #[command(about = "Set up LEAMP")]
    Setup {
        /// Leave the shell and the user PATH untouched.
        #[arg(long)]
        no_shell_integration: bool,
    },
    #[command(about = "Start LEAMP")]
    Start {
        /// Restart even when the daemon is already serving.
        #[arg(long)]
        restart: bool,
    },
    #[command(about = "Stop LEAMP and running projects")]
    Shutdown,
    #[command(about = "Show LEAMP status")]
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Check setup and suggest fixes.
    Doctor,
    /// Run the project's PHP.
    Php {
        name: String,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Run Composer with the project's PHP.
    Composer {
        name: String,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Run the project's Node.js.
    Node {
        name: String,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Run the project's npm.
    Npm {
        name: String,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Run the project's npx.
    Npx {
        name: String,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Run a command in a project.
    Exec {
        name: String,
        #[arg(last = true, required = true)]
        command: Vec<OsString>,
    },
    /// Open a project shell.
    Shell { name: String },
    /// Show project connection settings.
    Env {
        name: String,
        #[arg(long, value_enum, default_value_t = EnvFormat::Human)]
        format: EnvFormat,
    },
    /// Manage HTTPS certificates.
    Ca {
        #[command(subcommand)]
        command: CaCommand,
    },
    /// Sync local domains.
    Hosts {
        #[command(subcommand)]
        command: HostsCommand,
    },
    /// Add and manage projects.
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Manage managed CMS connection blocks.
    Cms {
        #[command(subcommand)]
        command: CmsCommand,
    },
    /// Turn Xdebug on, off, or inspect its diagnostics.
    Xdebug {
        #[command(subcommand)]
        command: XdebugCommand,
    },
    /// List log files or show the end of one log.
    Logs {
        /// Log file relative to the log directory, such as nginx-error.log.
        file: Option<String>,
        /// Number of lines from the end when reading one file.
        #[arg(long, default_value_t = leamp_core::logs::DEFAULT_TAIL_LINES as u64)]
        lines: u64,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Start LEAMP at login")]
    Autostart {
        #[command(subcommand)]
        command: Toggle,
    },
    /// List available runtimes.
    Runtime {
        #[command(subcommand)]
        command: RuntimeCommand,
    },
    #[command(about = "Manage this account's LEAMP data")]
    Data {
        #[command(subcommand)]
        command: DataCommand,
    },
    /// Snapshot, export, and import a project's database.
    Db {
        #[command(subcommand)]
        command: DatabaseCommand,
    },
    /// Route php, composer, node, npm and npx to the current project.
    Integration {
        #[command(subcommand)]
        command: IntegrationCommand,
    },
    /// Internal entry point used by the generated Windows shims.
    #[command(hide = true)]
    Shim {
        tool: String,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
}

#[derive(Subcommand, Clone, Copy)]
enum IntegrationCommand {
    #[command(about = "Put the LEAMP tool shims on this account's PATH")]
    Install,
    #[command(about = "Remove the shims and the managed shell block")]
    Remove,
    #[command(about = "Report whether the shims are active")]
    Status {
        /// Print a machine-readable status object for the desktop app.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum DataCommand {
    #[command(about = "Permanently delete this account's LEAMP data")]
    Purge {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum DatabaseCommand {
    /// Manage database-only snapshots.
    Snapshot {
        #[command(subcommand)]
        command: SnapshotCommand,
    },
    /// Export the database as SQL, optionally compressed.
    Export {
        project: String,
        /// Destination ending in .sql, .sql.gz, or .sql.zst.
        #[arg(required_unless_present = "stdout")]
        path: Option<PathBuf>,
        /// Write dump data to standard output; messages go to standard error.
        #[arg(long)]
        stdout: bool,
        /// Compression for --stdout (default: none).
        #[arg(long, value_enum, requires = "stdout")]
        compression: Option<CompressionArg>,
        /// Replace the destination if it already exists.
        #[arg(long, visible_alias = "overwrite")]
        force: bool,
        #[arg(long)]
        json: bool,
    },
    /// Import SQL into the project database.
    Import {
        project: String,
        /// Source ending in .sql, .sql.gz, or .sql.zst.
        path: PathBuf,
        /// Keep existing objects instead of dropping them first.
        #[arg(long)]
        no_drop: bool,
        /// Skip the automatic safety snapshot.
        #[arg(long)]
        no_safety: bool,
        /// Skip the interactive confirmation prompt.
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum SnapshotCommand {
    /// Create a database-only snapshot.
    Create {
        project: String,
        /// Unique display name; generated from the current time when omitted.
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List snapshots, newest first.
    List {
        project: String,
        #[arg(long)]
        json: bool,
    },
    /// Restore a snapshot, replacing current database data.
    Restore {
        project: String,
        /// Snapshot display name; use --latest for the newest non-safety snapshot.
        #[arg(required_unless_present = "latest", conflicts_with = "latest")]
        snapshot: Option<String>,
        /// Select the newest non-safety snapshot.
        #[arg(long)]
        latest: bool,
        /// Skip the interactive confirmation prompt.
        #[arg(long)]
        yes: bool,
        /// Do not create a safety snapshot before restoring.
        #[arg(long)]
        no_safety: bool,
        #[arg(long)]
        json: bool,
    },
    /// Delete one snapshot permanently.
    Delete {
        project: String,
        /// Snapshot display name or id.
        snapshot: String,
        /// Skip the interactive confirmation prompt.
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Delete every snapshot for the project permanently.
    Cleanup {
        project: String,
        /// Skip the interactive confirmation prompt.
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum CompressionArg {
    None,
    Gzip,
    Zstd,
}

#[derive(Subcommand)]
enum Toggle {
    Enable,
    Disable,
}

#[derive(Subcommand)]
enum CaCommand {
    /// Check HTTPS certificate trust.
    Status,
    /// Trust the LEAMP HTTPS certificate.
    #[command(about = "Trust the LEAMP HTTPS certificate")]
    Install,
    /// Repair an incomplete or invalid HTTPS certificate.
    #[command(
        about = "Archive invalid certificate material and create a valid trusted certificate"
    )]
    Repair,
    /// Remove HTTPS certificate trust.
    Remove,
}

#[derive(Subcommand)]
enum HostsCommand {
    Sync,
}

#[derive(Subcommand)]
enum CmsCommand {
    /// Preview, apply, remove, or roll back the managed database block.
    Connection {
        project: String,
        #[arg(value_enum)]
        action: CmsAction,
        /// Skip the interactive confirmation prompt for changes.
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum CmsAction {
    Preview,
    Apply,
    Remove,
    Rollback,
}

#[derive(Subcommand)]
enum XdebugCommand {
    /// Enable Xdebug for a project.
    On {
        project: String,
        #[arg(long)]
        json: bool,
    },
    /// Disable Xdebug for a project.
    Off {
        project: String,
        #[arg(long)]
        json: bool,
    },
    /// Invert the Xdebug setting for a project.
    Toggle {
        project: String,
        #[arg(long)]
        json: bool,
    },
    /// Show effective Xdebug mode and diagnostics.
    Status {
        project: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum RuntimeCommand {
    List,
}

#[derive(Subcommand)]
enum ProjectCommand {
    /// List projects and their status.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Add an existing source folder.
    #[command(visible_alias = "create")]
    Add {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long = "domain")]
        hostname: Option<String>,
        /// Additional hostname served by the same project; repeat for more.
        #[arg(long = "additional-domain")]
        additional_domains: Vec<String>,
        #[arg(long = "document-root")]
        document_root: Option<PathBuf>,
        #[arg(long = "web")]
        web_server: Option<WebArg>,
        /// PHP version for both CLI and FPM.
        #[arg(long, value_parser = leamp_core::PHP_VERSIONS)]
        php: Option<String>,
        /// Node.js version. Includes 24; 20/22 need a matching installation.
        #[arg(long, value_parser = ["20", "22", "24"])]
        node: Option<String>,
        #[arg(long = "db")]
        database: Option<DbArg>,
        #[arg(long)]
        cache: Option<CacheArg>,
        /// Composer version (2 only).
        #[arg(long, value_parser = ["2"])]
        composer: Option<String>,
        /// Run the Laravel/Symfony worker preset. Other apps need a custom command.
        #[arg(long)]
        supervisor: bool,
        /// Worker executable. Use @php for project PHP.
        #[arg(long = "supervisor-command")]
        supervisor_command: Option<String>,
        /// One worker argument. Repeat for more.
        #[arg(
            long = "supervisor-arg",
            allow_hyphen_values = true,
            requires = "supervisor_command"
        )]
        supervisor_args: Vec<String>,
        /// One scheduled task (`"*/5 * * * * @php artisan schedule:run"`);
        /// repeat for multiple tasks. Runs while the project is active.
        #[arg(long = "cron")]
        cron: Vec<String>,
        /// Use the app preset when --cron is omitted.
        #[arg(long = "cron-preset")]
        cron_preset: bool,
        /// Capture test email with Mailpit.
        #[arg(long)]
        mail: bool,
        /// Local HTTP port. Assigned automatically if omitted.
        #[arg(long = "web-port", value_parser = clap::value_parser!(u16).range(1024..))]
        web_port: Option<u16>,
        /// Local database port. Assigned automatically if omitted.
        #[arg(long = "db-port", value_parser = clap::value_parser!(u16).range(1024..))]
        database_port: Option<u16>,
        /// PHP `memory_limit`, such as `512M` or `-1`.
        #[arg(long = "memory-limit")]
        memory_limit: Option<String>,
        /// Maximum PHP upload size, such as `64M`.
        #[arg(long = "upload-max-filesize")]
        upload_max_filesize: Option<String>,
        /// Maximum PHP request body size, such as `64M`.
        #[arg(long = "post-max-size")]
        post_max_size: Option<String>,
        /// Maximum PHP execution time in seconds.
        #[arg(long = "max-execution-time")]
        max_execution_time: Option<u32>,
        /// Display PHP errors in responses (default).
        #[arg(long, conflicts_with = "no_display_errors")]
        display_errors: bool,
        /// Hide PHP errors in responses.
        #[arg(long = "no-display-errors", conflicts_with = "display_errors")]
        no_display_errors: bool,
        /// Enable Xdebug (default).
        #[arg(long, conflicts_with = "no_xdebug")]
        xdebug: bool,
        /// Disable Xdebug for this project.
        #[arg(long = "no-xdebug", conflicts_with = "xdebug")]
        no_xdebug: bool,
        #[arg(long, help = "Start this project when LEAMP starts")]
        autostart: bool,
    },
    /// Show project settings and status.
    #[command(visible_alias = "show")]
    Info {
        name: String,
        #[arg(long)]
        json: bool,
    },
    /// Change project settings.
    #[command(visible_alias = "edit")]
    Update {
        name: String,
        /// Replace additional hostnames; repeat for more.
        #[arg(
            long = "additional-domain",
            conflicts_with = "clear_additional_domains"
        )]
        additional_domains: Vec<String>,
        /// Remove every additional hostname.
        #[arg(
            long = "clear-additional-domains",
            conflicts_with = "additional_domains"
        )]
        clear_additional_domains: bool,
        #[arg(long = "document-root")]
        document_root: Option<PathBuf>,
        #[arg(long)]
        profile: Option<ProfileArg>,
        #[arg(long = "web")]
        web_server: Option<WebArg>,
        /// PHP version for both CLI and FPM.
        #[arg(long, value_parser = leamp_core::PHP_VERSIONS)]
        php: Option<String>,
        /// Node.js version. Includes 24; 20/22 need a matching installation.
        #[arg(long, value_parser = ["20", "22", "24"])]
        node: Option<String>,
        #[arg(long = "db")]
        database: Option<DbArg>,
        #[arg(long)]
        cache: Option<CacheArg>,
        /// Composer version (2 only).
        #[arg(long, value_parser = ["2"])]
        composer: Option<String>,
        /// Enable the detected Laravel or Symfony worker preset.
        #[arg(long, conflicts_with = "no_supervisor")]
        supervisor: bool,
        /// Disable the project worker.
        #[arg(long = "no-supervisor", conflicts_with = "supervisor")]
        no_supervisor: bool,
        /// Replace the worker executable; implies --supervisor.
        #[arg(long = "supervisor-command", conflicts_with = "no_supervisor")]
        supervisor_command: Option<String>,
        /// One worker argument. Repeat for more.
        #[arg(
            long = "supervisor-arg",
            allow_hyphen_values = true,
            requires = "supervisor_command"
        )]
        supervisor_args: Vec<String>,
        /// Replace the enabled scheduled tasks; repeat for multiple tasks.
        #[arg(long = "cron", conflicts_with = "clear_cron")]
        cron: Vec<String>,
        /// Use the app preset when --cron is omitted.
        #[arg(long = "cron-preset", conflicts_with = "clear_cron")]
        cron_preset: bool,
        /// Remove every scheduled task, including disabled ones.
        #[arg(long = "clear-cron", conflicts_with_all = ["cron", "cron_preset"])]
        clear_cron: bool,
        /// Capture test email with Mailpit.
        #[arg(long, conflicts_with = "no_mail")]
        mail: bool,
        /// Disable Mailpit for this project.
        #[arg(long = "no-mail", conflicts_with = "mail")]
        no_mail: bool,
        #[arg(
            long,
            conflicts_with = "no_autostart",
            help = "Start the project when LEAMP starts"
        )]
        autostart: bool,
        #[arg(
            long = "no-autostart",
            conflicts_with = "autostart",
            help = "Keep the project stopped when LEAMP starts"
        )]
        no_autostart: bool,
        /// PHP `memory_limit`, such as `512M` or `-1`.
        #[arg(long = "memory-limit")]
        memory_limit: Option<String>,
        /// Maximum PHP upload size, such as `64M`.
        #[arg(long = "upload-max-filesize")]
        upload_max_filesize: Option<String>,
        /// Maximum PHP request body size, such as `64M`.
        #[arg(long = "post-max-size")]
        post_max_size: Option<String>,
        /// Maximum PHP execution time in seconds.
        #[arg(long = "max-execution-time")]
        max_execution_time: Option<u32>,
        /// Display PHP errors in responses.
        #[arg(long, conflicts_with = "no_display_errors")]
        display_errors: bool,
        /// Hide PHP errors in responses.
        #[arg(long = "no-display-errors", conflicts_with = "display_errors")]
        no_display_errors: bool,
        /// Enable Xdebug for this project.
        #[arg(long, conflicts_with = "no_xdebug")]
        xdebug: bool,
        /// Disable Xdebug for this project.
        #[arg(long = "no-xdebug", conflicts_with = "xdebug")]
        no_xdebug: bool,
        #[arg(long)]
        json: bool,
    },
    /// Start a project.
    Start { name: String },
    /// Stop a project.
    Stop { name: String },
    /// Restart a project.
    Restart { name: String },
    /// Remove a project. Keep source files and databases.
    #[command(visible_alias = "delete")]
    Remove { name: String },
    /// Group projects into one-level folders in the Projects view.
    Folder {
        #[command(subcommand)]
        command: FolderCommand,
    },
}

#[derive(Subcommand)]
enum FolderCommand {
    /// List project folders and their assigned projects.
    #[command(visible_alias = "ls")]
    List {
        #[arg(long)]
        json: bool,
    },
    /// Create a folder and optionally assign projects to it.
    Create {
        name: String,
        /// Project to place in the new folder; repeat for more.
        #[arg(long = "project")]
        projects: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Rename a folder.
    Rename {
        folder: String,
        name: String,
        #[arg(long)]
        json: bool,
    },
    /// Delete a folder without removing its projects.
    #[command(visible_aliases = ["remove", "rm"])]
    Delete {
        folder: String,
        #[arg(long)]
        json: bool,
    },
    /// Move a project into a folder.
    Assign {
        project: String,
        folder: String,
        #[arg(long)]
        json: bool,
    },
    /// Remove a project from its folder.
    Unassign {
        project: String,
        #[arg(long)]
        json: bool,
    },
}

fn print_folder_summary(summary: &ProjectFolderSummary, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(summary)?);
    } else if summary.projects.is_empty() {
        println!("{} (0 projects)", summary.name);
    } else {
        println!("{} ({} projects)", summary.name, summary.projects.len());
        for project in &summary.projects {
            println!("  - {project}");
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "the CLI folder command dispatches all local folder operations in one place"
)]
fn folder_command(paths: &Paths, command: FolderCommand) -> Result<()> {
    let projects =
        leamp_core::projects::load_or_empty(paths).context("cannot read the project registry")?;
    match command {
        FolderCommand::List { json } => {
            let folders = ProjectFolders::load(paths)?;
            let summaries = folders.summaries(&projects);
            if json {
                println!("{}", serde_json::to_string_pretty(&summaries)?);
            } else if summaries.is_empty() {
                println!("No project folders.");
            } else {
                for summary in &summaries {
                    print_folder_summary(summary, false)?;
                }
            }
        }
        FolderCommand::Create {
            name,
            projects: project_names,
            json,
        } => {
            let ids = project_names
                .iter()
                .map(|name| {
                    projects
                        .iter()
                        .find(|project| project.name == *name)
                        .map(|project| project.id)
                        .ok_or_else(|| anyhow::anyhow!(LeampError::ProjectNotFound(name.clone())))
                })
                .collect::<Result<Vec<_>>>()?;
            let summary = ProjectFolders::mutate(paths, |folders| {
                let folder = folders.create(name.trim(), &ids)?;
                let summary = folders.summary(&folder, &projects);
                Ok((summary, true))
            })?;
            print_folder_summary(&summary, json)?;
        }
        FolderCommand::Rename { folder, name, json } => {
            let summary = ProjectFolders::mutate(paths, |folders| {
                let id = folders.resolve(&folder)?.id;
                let renamed = folders.rename_folder(id, name.trim())?;
                let summary = folders.summary(&renamed, &projects);
                Ok((summary, true))
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!("Renamed folder to \"{}\".", summary.name);
            }
        }
        FolderCommand::Delete { folder, json } => {
            let summary = ProjectFolders::mutate(paths, |folders| {
                let id = folders.resolve(&folder)?.id;
                let deleted = folders.delete_folder(id)?;
                let summary = folders.summary(&deleted, &projects);
                Ok((summary, true))
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!(
                    "Deleted folder \"{}\". Projects remain registered.",
                    summary.name
                );
            }
        }
        FolderCommand::Assign {
            project,
            folder,
            json,
        } => {
            let selected = projects
                .iter()
                .find(|candidate| candidate.name == project)
                .ok_or_else(|| LeampError::ProjectNotFound(project.clone()))?;
            let summary = ProjectFolders::mutate(paths, |folders| {
                let folder_id = folders.resolve(&folder)?.id;
                let target = folders
                    .assign(selected.id, Some(folder_id))?
                    .ok_or_else(|| LeampError::Config(format!("folder not found: {folder}")))?;
                let summary = folders.summary(&target, &projects);
                Ok((summary, true))
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!(
                    "Assigned \"{}\" to folder \"{}\".",
                    selected.name, summary.name
                );
            }
        }
        FolderCommand::Unassign { project, json } => {
            let selected = projects
                .iter()
                .find(|candidate| candidate.name == project)
                .ok_or_else(|| LeampError::ProjectNotFound(project.clone()))?;
            let was_assigned = ProjectFolders::mutate(paths, |folders| {
                if folders.folder_for(selected.id).is_some() {
                    folders.assign(selected.id, None)?;
                    Ok((true, true))
                } else {
                    Ok((false, false))
                }
            })?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "project": selected.name,
                        "folder": null,
                    }))?
                );
            } else if was_assigned {
                println!("Removed \"{}\" from its folder.", selected.name);
            } else {
                println!("\"{}\" is not in a folder.", selected.name);
            }
        }
    }
    Ok(())
}

async fn project_status(paths: &Paths, name: &str) -> Result<leamp_core::ProjectStatus> {
    let response = send_request(
        paths,
        Request::ProjectGet {
            name: name.to_owned(),
        },
    )
    .await
    .context("Can't reach LEAMP. Run `leamp start`.")?;
    match response {
        Response::Project(status) => Ok(status),
        Response::Error { code, message } => bail!("{code}: {message}"),
        _ => bail!(copy::UNEXPECTED_RESPONSE),
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ProfileArg {
    #[value(name = "genericphp", alias = "generic-php")]
    GenericPhp,
    Laravel,
    Symfony,
    Drupal,
    Wordpress,
    #[value(name = "processwire", alias = "process-wire")]
    ProcessWire,
}
impl From<ProfileArg> for Profile {
    fn from(value: ProfileArg) -> Self {
        match value {
            ProfileArg::GenericPhp => Self::GenericPhp,
            ProfileArg::Laravel => Self::Laravel,
            ProfileArg::Symfony => Self::Symfony,
            ProfileArg::Drupal => Self::Drupal,
            ProfileArg::Wordpress => Self::Wordpress,
            ProfileArg::ProcessWire => Self::ProcessWire,
        }
    }
}

#[derive(Clone, ValueEnum)]
enum WebArg {
    Nginx,
    Apache,
}
#[derive(Clone, ValueEnum)]
enum DbArg {
    None,
    Mariadb,
    Mysql,
    Postgres,
    Sqlite,
}
#[derive(Clone, ValueEnum)]
enum CacheArg {
    None,
    Redis,
}

#[derive(Clone, Copy, ValueEnum)]
enum EnvFormat {
    Human,
    Dotenv,
}
impl From<WebArg> for WebServer {
    fn from(value: WebArg) -> Self {
        match value {
            WebArg::Nginx => Self::Nginx,
            WebArg::Apache => Self::Apache,
        }
    }
}
impl From<DbArg> for Database {
    fn from(value: DbArg) -> Self {
        match value {
            DbArg::None => Self::None,
            DbArg::Mariadb => Self::Mariadb,
            DbArg::Mysql => Self::Mysql,
            DbArg::Postgres => Self::Postgres,
            DbArg::Sqlite => Self::Sqlite,
        }
    }
}
impl From<CompressionArg> for CompressionFormat {
    fn from(value: CompressionArg) -> Self {
        match value {
            CompressionArg::None => Self::None,
            CompressionArg::Gzip => Self::Gzip,
            CompressionArg::Zstd => Self::Zstd,
        }
    }
}

impl From<CacheArg> for Cache {
    fn from(value: CacheArg) -> Self {
        match value {
            CacheArg::None => Self::None,
            CacheArg::Redis => Self::Redis,
        }
    }
}

fn main() -> Result<()> {
    // The clap subcommand tree is large; debug builds exceed the default
    // Windows main-thread stack while parsing it. Run the async CLI on an
    // explicit larger stack on every platform for consistent behavior.
    let worker = std::thread::Builder::new()
        .name("leamp-cli".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(|| -> Result<()> {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?
                .block_on(async_main())
        })?;
    match worker.join() {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "CLI dispatch mirrors the public command tree"
)]
async fn async_main() -> Result<()> {
    #[cfg(unix)]
    {
        // Piping into `head` or `grep -q` closes stdout early; restore the
        // default SIGPIPE disposition so the process exits quietly instead
        // of panicking on the failed write.
        // SAFETY: `signal` only changes the disposition of SIGPIPE.
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        }
    }
    if let Some(tool) = shim_tool() {
        let paths = Paths::discover().ok();
        return run_tool_shim(paths.as_ref(), &tool, std::env::args_os().skip(1).collect()).await;
    }
    let cli = Cli::parse();
    let paths = Paths::discover()?;
    let mut json = false;
    let mut sync_after = false;
    let mut restart_after_sync: Option<String> = None;
    let mut env_format = None;
    let request = match cli.command {
        CommandKind::Setup {
            no_shell_integration,
        } => {
            setup(&paths, no_shell_integration)?;
            return Ok(());
        }
        CommandKind::Integration { command } => {
            integration(&paths, command)?;
            return Ok(());
        }
        CommandKind::Shim { tool, args } => {
            return run_tool_shim(Some(&paths), &tool, args).await;
        }
        CommandKind::Ca {
            command: CaCommand::Install,
        } => {
            install_ca(&paths)?;
            return Ok(());
        }
        CommandKind::Ca {
            command: CaCommand::Repair,
        } => {
            repair_ca(&paths).await?;
            return Ok(());
        }
        CommandKind::Ca {
            command: CaCommand::Remove,
        } => {
            remove_ca(&paths)?;
            return Ok(());
        }
        CommandKind::Hosts {
            command: HostsCommand::Sync,
        } => {
            sync_hosts(&paths).await?;
            return Ok(());
        }
        CommandKind::Php { name, args } => {
            return execute_project(&paths, &name, ExecutionKind::Php(args)).await;
        }
        CommandKind::Composer { name, args } => {
            return execute_project(&paths, &name, ExecutionKind::Composer(args)).await;
        }
        CommandKind::Node { name, args } => {
            return execute_project(&paths, &name, ExecutionKind::Node(args)).await;
        }
        CommandKind::Npm { name, args } => {
            return execute_project(&paths, &name, ExecutionKind::Npm(args)).await;
        }
        CommandKind::Npx { name, args } => {
            return execute_project(&paths, &name, ExecutionKind::Npx(args)).await;
        }
        CommandKind::Exec { name, command } => {
            return execute_project(&paths, &name, ExecutionKind::Exec(command)).await;
        }
        CommandKind::Shell { name } => {
            return execute_project(&paths, &name, ExecutionKind::Shell).await;
        }
        CommandKind::Env { name, format } => {
            env_format = Some(format);
            Request::ProjectEnvironment { name }
        }
        CommandKind::Start { restart } => {
            start_daemon(&paths, restart).await?;
            return Ok(());
        }
        CommandKind::Autostart { command } => {
            let (enable, action) = match command {
                Toggle::Enable => (true, "enable"),
                Toggle::Disable => (false, "disable"),
            };
            leamp_core::service::set_autostart(enable)?;
            println!("LEAMP login autostart {action}d");
            return Ok(());
        }
        CommandKind::Shutdown => Request::Shutdown,
        CommandKind::Status { json: enabled } => {
            json = enabled;
            Request::Status
        }
        CommandKind::Doctor => Request::Doctor,
        CommandKind::Runtime {
            command: RuntimeCommand::List,
        } => Request::RuntimeList,
        CommandKind::Data {
            command: DataCommand::Purge { dry_run, yes },
        } => {
            data_purge(&paths, dry_run, yes).await?;
            return Ok(());
        }
        CommandKind::Db { command } => {
            database_command(&paths, command).await?;
            return Ok(());
        }
        CommandKind::Ca {
            command: CaCommand::Status,
        } => Request::CaStatus,
        CommandKind::Logs {
            file,
            lines,
            json: enabled,
        } => {
            logs_command(&paths, file.as_deref(), lines, enabled)?;
            return Ok(());
        }
        CommandKind::Cms { command } => match command {
            CmsCommand::Connection {
                project,
                action,
                yes,
                json: enabled,
            } => {
                json = enabled;
                match action {
                    CmsAction::Preview => Request::CmsConnectionPreview { project },
                    CmsAction::Apply => {
                        confirm_database_action(
                            &format!(
                                "Applying the LEAMP database block changes the CMS configuration of `{project}`. A backup is saved first."
                            ),
                            yes,
                        )?;
                        Request::CmsConnectionApply {
                            project,
                            confirm: true,
                        }
                    }
                    CmsAction::Remove => {
                        confirm_database_action(
                            &format!(
                                "Removing the LEAMP database block changes the CMS configuration of `{project}`."
                            ),
                            yes,
                        )?;
                        Request::CmsConnectionRemove {
                            project,
                            confirm: true,
                        }
                    }
                    CmsAction::Rollback => {
                        confirm_database_action(
                            &format!(
                                "Restoring the backup replaces the CMS configuration of `{project}`."
                            ),
                            yes,
                        )?;
                        Request::CmsConnectionRollback {
                            project,
                            confirm: true,
                        }
                    }
                }
            }
        },
        CommandKind::Xdebug { command } => match command {
            XdebugCommand::On {
                project,
                json: enabled,
            } => {
                json = enabled;
                Request::XdebugSet {
                    project,
                    action: XdebugAction::On,
                }
            }
            XdebugCommand::Off {
                project,
                json: enabled,
            } => {
                json = enabled;
                Request::XdebugSet {
                    project,
                    action: XdebugAction::Off,
                }
            }
            XdebugCommand::Toggle {
                project,
                json: enabled,
            } => {
                json = enabled;
                Request::XdebugSet {
                    project,
                    action: XdebugAction::Toggle,
                }
            }
            XdebugCommand::Status {
                project,
                json: enabled,
            } => {
                json = enabled;
                Request::XdebugStatus { project }
            }
        },
        CommandKind::Project { command } => match command {
            ProjectCommand::Folder { command } => {
                folder_command(&paths, command)?;
                return Ok(());
            }
            ProjectCommand::List { json: enabled } => {
                json = enabled;
                Request::ProjectList
            }
            ProjectCommand::Add {
                path,
                name,
                hostname,
                additional_domains,
                document_root,
                web_server,
                php,
                node,
                database,
                cache,
                composer,
                supervisor,
                supervisor_command,
                supervisor_args,
                cron,
                cron_preset,
                mail,
                web_port,
                database_port,
                memory_limit,
                upload_max_filesize,
                post_max_size,
                max_execution_time,
                display_errors,
                no_display_errors,
                xdebug,
                no_xdebug,
                autostart,
            } => {
                sync_after = true;
                let supervisor_enabled = supervisor || supervisor_command.is_some();
                let mut supervisor_command = supervisor_command.into_iter().collect::<Vec<_>>();
                supervisor_command.extend(supervisor_args);
                let mut cron_entries = Vec::new();
                for line in cron {
                    cron_entries.push(leamp_core::parse_cron_line(&line)?);
                }
                let has_php_settings = memory_limit.is_some()
                    || upload_max_filesize.is_some()
                    || post_max_size.is_some()
                    || max_execution_time.is_some()
                    || no_display_errors;
                let mut php_settings = leamp_core::PhpSettings::default();
                if let Some(value) = memory_limit {
                    php_settings.memory_limit = value;
                }
                if let Some(value) = upload_max_filesize {
                    php_settings.upload_max_filesize = value;
                }
                if let Some(value) = post_max_size {
                    php_settings.post_max_size = value;
                }
                if let Some(value) = max_execution_time {
                    php_settings.max_execution_time = value;
                }
                if no_display_errors {
                    php_settings.display_errors = false;
                }
                let _ = display_errors;
                Request::ProjectAdd(NewProject {
                    path,
                    name,
                    hostname,
                    additional_domains: (!additional_domains.is_empty())
                        .then_some(additional_domains),
                    document_root,
                    profile: None,
                    web_server: web_server.map(Into::into),
                    php,
                    node,
                    composer,
                    database: database.map(Into::into),
                    cache: cache.map(Into::into),
                    supervisor: SupervisorConfig {
                        enabled: supervisor_enabled,
                        command: supervisor_command,
                    },
                    cron: cron_entries,
                    cron_preset,
                    clear_cron: false,
                    mail,
                    web_port,
                    database_port,
                    php_settings: has_php_settings.then_some(php_settings),
                    xdebug_enabled: if no_xdebug {
                        Some(false)
                    } else if xdebug {
                        Some(true)
                    } else {
                        None
                    },
                    autostart,
                })
            }
            ProjectCommand::Info {
                name,
                json: enabled,
            } => {
                json = enabled;
                Request::ProjectGet { name }
            }
            ProjectCommand::Update {
                name,
                additional_domains,
                clear_additional_domains,
                document_root,
                profile,
                web_server,
                php,
                node,
                database,
                cache,
                composer,
                supervisor,
                no_supervisor,
                supervisor_command,
                supervisor_args,
                cron,
                cron_preset,
                clear_cron,
                mail,
                no_mail,
                autostart,
                no_autostart,
                memory_limit,
                upload_max_filesize,
                post_max_size,
                max_execution_time,
                display_errors,
                no_display_errors,
                xdebug,
                no_xdebug,
                json: enabled,
            } => {
                json = enabled;
                sync_after = true;
                let existing = project_status(&paths, &name).await?;
                let cron = if clear_cron || (cron_preset && cron.is_empty()) {
                    Some(Vec::new())
                } else if cron.is_empty() {
                    None
                } else {
                    let mut entries = Vec::new();
                    for line in &cron {
                        entries.push(leamp_core::parse_cron_line(line)?);
                    }
                    Some(entries)
                };
                let supervisor = if let Some(command) = supervisor_command {
                    let mut command = vec![command];
                    command.extend(supervisor_args);
                    SupervisorUpdate::Command(command)
                } else if no_supervisor {
                    SupervisorUpdate::Disable
                } else if supervisor {
                    SupervisorUpdate::Enable
                } else {
                    SupervisorUpdate::Keep
                };
                let options = UpdateOptions {
                    document_root,
                    profile: profile.map(Into::into),
                    web_server: web_server.map(Into::into),
                    php,
                    node,
                    database: database.map(Into::into),
                    cache: cache.map(Into::into),
                    composer,
                    additional_domains: if clear_additional_domains {
                        Some(Vec::new())
                    } else if additional_domains.is_empty() {
                        None
                    } else {
                        Some(additional_domains)
                    },
                    php_settings: leamp_core::PhpSettingsUpdate {
                        memory_limit,
                        upload_max_filesize,
                        post_max_size,
                        max_execution_time,
                        display_errors: if display_errors {
                            Some(true)
                        } else if no_display_errors {
                            Some(false)
                        } else {
                            None
                        },
                    },
                    xdebug: if xdebug {
                        Some(true)
                    } else if no_xdebug {
                        Some(false)
                    } else {
                        None
                    },
                    supervisor,
                    cron,
                    cron_preset,
                    clear_cron,
                    mail: if mail {
                        Some(true)
                    } else if no_mail {
                        Some(false)
                    } else {
                        None
                    },
                    autostart: if autostart {
                        Some(true)
                    } else if no_autostart {
                        Some(false)
                    } else {
                        None
                    },
                };
                Request::ProjectUpdateIfCurrent {
                    name,
                    input: update_input(&existing.project, options)?,
                    expected: Box::new(existing.project),
                }
            }
            ProjectCommand::Start { name } => Request::ProjectStart { name },
            ProjectCommand::Stop { name } => Request::ProjectStop { name },
            ProjectCommand::Restart { name } => Request::ProjectRestart { name },
            ProjectCommand::Remove { name } => {
                sync_after = true;
                Request::ProjectRemove { name }
            }
        },
    };
    let mut response = send_request(&paths, request)
        .await
        .context("Can't reach LEAMP. Run `leamp start`.")?;
    if let Response::Error { code, message } = &response {
        bail!("{code}: {message}");
    }
    if let Response::Project(status) = &response
        && status.restart_pending
    {
        restart_after_sync = Some(status.project.name.clone());
    }
    if sync_after {
        sync_hosts(&paths)
            .await
            .context("Project saved, but domain sync failed. Run `leamp hosts sync`.")?;
        if let Some(name) = restart_after_sync
            && matches!(
                &response,
                Response::Project(status) if status.restart_pending
            )
        {
            let started = send_request(&paths, Request::ProjectStart { name: name.clone() })
                .await
                .context("Project saved and domains synced, but restarting it failed")?;
            if let Response::Error { code, message } = started {
                bail!(
                    "Project saved and domains synced, but `{name}` could not start: {code}: {message}"
                );
            }
            response = Response::Project(project_status(&paths, &name).await?);
        }
    }
    match response {
        other if json => println!("{}", serde_json::to_string_pretty(&other)?),
        Response::Status(status) => {
            let gateway = if status.gateway_running {
                match (status.gateway_bind_address, status.gateway_https_port) {
                    (Some(address), Some(443)) => format!("running on https://{address}"),
                    (Some(address), Some(port)) => {
                        format!("running on https://{address}:{port}")
                    }
                    _ => "running".to_owned(),
                }
            } else {
                "stopped".to_owned()
            };
            println!(
                "LEAMP: running\nHTTPS gateway: {gateway}\nProjects: {} total, {} running",
                status.project_count, status.active_projects
            );
            for (name, error) in &status.restore_failures {
                println!("Restore failed for {name}: {error}");
            }
        }
        Response::Projects(projects) => {
            for item in projects {
                println!(
                    "{:<20} {:<30} {:<8} {}",
                    item.project.name,
                    item.project.hostname,
                    if item.running { "running" } else { "stopped" },
                    item.project.path.display()
                );
            }
        }
        Response::Project(item) => {
            let direct_url = item
                .project
                .web_port
                .map_or_else(|| "-".to_owned(), |port| format!("http://127.0.0.1:{port}"));
            let additional = if item.project.additional_domains.is_empty() {
                "-".to_owned()
            } else {
                item.project.additional_domains.join(", ")
            };
            println!(
                "{} ({})\nAdditional domains: {}\nSource folder: {}\nDocument root: {}\nPHP: {}\nWeb server: {:?}\nHTTPS URL: {}\nHTTP URL: {}\nDatabase: {:?}\nDatabase address: {}\nCache: {:?}\nWorker: {}\nXdebug: {}\nMemory limit: {}\nUpload limit: {}\nPost limit: {}\nMax execution time: {}s\nDisplay errors: {}\nStatus: {}",
                item.project.name,
                item.project.hostname,
                additional,
                item.project.path.display(),
                item.project.document_root.display(),
                item.project.php,
                item.project.web_server,
                item.public_url.as_deref().unwrap_or("gateway stopped"),
                direct_url,
                item.project.database,
                item.project
                    .database_port
                    .map_or_else(|| "-".to_owned(), |port| format!("127.0.0.1:{port}")),
                item.project.cache,
                if item.project.supervisor.enabled {
                    "enabled"
                } else {
                    "disabled"
                },
                if item.project.xdebug.enabled {
                    "enabled"
                } else {
                    "disabled"
                },
                item.project.php_settings.memory_limit,
                item.project.php_settings.upload_max_filesize,
                item.project.php_settings.post_max_size,
                item.project.php_settings.max_execution_time,
                if item.project.php_settings.display_errors {
                    "on"
                } else {
                    "off"
                },
                if item.running { "running" } else { "stopped" }
            );
        }
        Response::Message(message) => println!("{message}"),
        Response::Ca(status) => println!(
            "HTTPS certificate: {}\nSystem trust: {}\nBrowser trust: {}\nCertificate file: {}",
            if status.exists {
                "available"
            } else {
                "missing"
            },
            if status.system_trusted {
                "trusted"
            } else {
                "not trusted"
            },
            if status.browser_trusted {
                "trusted"
            } else {
                "not trusted"
            },
            status.certificate.display()
        ),
        Response::Execution(_) => bail!("unexpected execution response"),
        Response::Environment(values) => {
            for (key, value) in values {
                match env_format.unwrap_or(EnvFormat::Human) {
                    EnvFormat::Human => println!("{key}: {value}"),
                    EnvFormat::Dotenv => println!("{key}={value}"),
                }
            }
        }
        Response::Error { .. } => unreachable!("errors were handled before rendering"),
        Response::Diagnostics(items) => {
            render_diagnostics(&items);
        }
        Response::Xdebug(state) => render_xdebug(&state),
        Response::CmsConnection(report) => render_cms_connection(&report),
        Response::Snapshots(snapshots) => render_snapshots(&snapshots),
        Response::DatabaseOperation(result) => render_operation(&result),
    }
    Ok(())
}

/// What a `leamp start` probe observed before changing service state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DaemonProbe {
    /// The daemon answered and finished restoration.
    Ready,
    /// The daemon answered but is still restoring projects.
    Restoring,
    /// The daemon answered that shutdown is in flight.
    Stopping,
    /// No daemon answered the status probe.
    Unreachable,
    /// The endpoint accepted the request but no reply arrived in time.
    Unresponsive,
    /// The status probe failed in a way that cannot prove the daemon is gone.
    Unknown,
}

/// The least destructive action that satisfies `leamp start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartAction {
    /// Leave the serving daemon and its projects untouched.
    AlreadyRunning,
    /// Wait for the reachable daemon to finish restoring.
    WaitForReady,
    /// Wait for the reachable daemon to exit, then start the service.
    WaitForStopping,
    /// Ask the service manager to replace or start the daemon.
    StartService,
    /// The daemon is alive but not answering; restarting could interrupt it.
    Report,
}

fn start_action(probe: DaemonProbe, restart: bool) -> StartAction {
    match (restart, probe) {
        (true, _) | (false, DaemonProbe::Unreachable) => StartAction::StartService,
        (false, DaemonProbe::Ready) => StartAction::AlreadyRunning,
        (false, DaemonProbe::Restoring) => StartAction::WaitForReady,
        (false, DaemonProbe::Stopping) => StartAction::WaitForStopping,
        (false, DaemonProbe::Unresponsive | DaemonProbe::Unknown) => StartAction::Report,
    }
}

fn classify_status(status: &leamp_core::Status) -> DaemonProbe {
    match status.phase {
        Some(DaemonPhase::Stopping | DaemonPhase::Stopped) => DaemonProbe::Stopping,
        _ if status.ready => DaemonProbe::Ready,
        _ => DaemonProbe::Restoring,
    }
}

async fn probe_daemon(paths: &Paths) -> DaemonProbe {
    match tokio::time::timeout(Duration::from_secs(2), send_request(paths, Request::Status)).await {
        Ok(Ok(Response::Status(status))) => classify_status(&status),
        Ok(Err(error)) if daemon_endpoint_absent(&error) => DaemonProbe::Unreachable,
        Ok(Err(_)) => DaemonProbe::Unknown,
        // The connection was accepted but no status answer arrived (timeout or
        // a different response), which means the daemon is alive but busy.
        Ok(Ok(_)) | Err(_) => DaemonProbe::Unresponsive,
    }
}

async fn start_daemon(paths: &Paths, restart: bool) -> Result<()> {
    match start_action(probe_daemon(paths).await, restart) {
        StartAction::AlreadyRunning => {
            println!("{}", copy::LEAMP_ALREADY_RUNNING);
            return Ok(());
        }
        StartAction::WaitForReady => wait_for_daemon(paths).await?,
        StartAction::WaitForStopping => match wait_for_daemon_to_stop(paths).await? {
            DaemonProbe::Ready => {
                println!("{}", copy::LEAMP_ALREADY_RUNNING);
                return Ok(());
            }
            DaemonProbe::Restoring => wait_for_daemon(paths).await?,
            DaemonProbe::Unreachable => {
                leamp_core::service::restart_daemon()?;
                wait_for_daemon(paths).await?;
            }
            DaemonProbe::Unknown => {
                bail!(
                    "LEAMP's state is unknown; refusing to restart it automatically. Run `leamp status` or `leamp start --restart`."
                );
            }
            DaemonProbe::Stopping | DaemonProbe::Unresponsive => {
                unreachable!("wait_for_daemon_to_stop only returns settled probes")
            }
        },
        StartAction::Report => {
            // The endpoint accepted the connection or returned an error that
            // cannot prove the daemon is absent. Restarting could interrupt a
            // restore or a healthy daemon, so report and let the user decide.
            bail!(
                "LEAMP did not report a usable status; try again in a moment or run `leamp start --restart`"
            );
        }
        StartAction::StartService => {
            // Restart so a stale daemon left behind by a package upgrade is
            // replaced when the caller asked for it or none is reachable.
            leamp_core::service::restart_daemon()?;
            wait_for_daemon(paths).await?;
        }
    }
    println!("{}", copy::LEAMP_STARTED);
    Ok(())
}

/// Waits until a stopping daemon exits or another daemon takes over.
async fn wait_for_daemon_to_stop(paths: &Paths) -> Result<DaemonProbe> {
    let deadline = tokio::time::Instant::now() + STARTUP_SILENCE_TIMEOUT;
    loop {
        match probe_daemon(paths).await {
            probe @ (DaemonProbe::Ready | DaemonProbe::Restoring | DaemonProbe::Unreachable) => {
                return Ok(probe);
            }
            DaemonProbe::Unknown => return Ok(DaemonProbe::Unknown),
            DaemonProbe::Stopping | DaemonProbe::Unresponsive => {}
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("LEAMP is still stopping; try again in a moment");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Extends the startup silence budget after the daemon answers a status probe.
///
/// A daemon that is restoring answers `ready = false`; that still proves it is
/// alive, so only a run of unanswered probes should reach the deadline.
fn note_daemon_reply(deadline: &mut tokio::time::Instant) {
    *deadline = tokio::time::Instant::now() + STARTUP_SILENCE_TIMEOUT;
}

async fn wait_for_daemon(paths: &Paths) -> Result<()> {
    let mut deadline = tokio::time::Instant::now() + STARTUP_SILENCE_TIMEOUT;
    loop {
        let error = match tokio::time::timeout(
            Duration::from_secs(2),
            send_request(paths, Request::Status),
        )
        .await
        {
            Ok(Ok(Response::Status(status))) if status.ready => return Ok(()),
            Ok(Ok(Response::Status(_))) => {
                note_daemon_reply(&mut deadline);
                "LEAMP is still restoring projects".to_owned()
            }
            Ok(Ok(response)) => format!("unexpected daemon response: {response:?}"),
            Ok(Err(error)) => error.to_string(),
            Err(_) => copy::NO_RESPONSE.to_owned(),
        };
        if tokio::time::Instant::now() >= deadline {
            bail!("LEAMP didn't start: {error}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn setup(paths: &Paths, no_shell_integration: bool) -> Result<()> {
    paths.create()?;
    CaPaths::new(paths).ensure_ca()?;
    register_paths(paths)?;
    leamp_core::service::write_user_units(paths)?;
    let _ = leamp_core::GlobalConfig::load_or_create(paths)?;
    if !no_shell_integration {
        install_integration_with_notice(paths);
    }
    leamp_core::mark_setup_complete(paths)?;
    if cfg!(target_os = "macos") {
        println!(
            "Setup complete. Run `leamp ca install`, then `leamp start`. Login autostart is on; turn it off with `leamp autostart disable`."
        );
    } else {
        println!(
            "Setup complete. Run `leamp ca install`, then `leamp start`. Login autostart is off."
        );
    }
    if no_shell_integration {
        println!(
            "Shell integration was skipped. Run `leamp integration install` to use project runtimes from any terminal."
        );
    }
    Ok(())
}

/// Installs the shims without turning a convenience failure into a failed setup.
///
/// The desktop Settings view reports the resulting state and can retry the
/// same command, so setup still completes when a shell file is not writable.
fn install_integration_with_notice(paths: &Paths) {
    if let Err(error) = install_integration(paths) {
        eprintln!("LEAMP: shell integration was not installed: {error:#}");
        eprintln!(
            "LEAMP: retry with `leamp integration install` or from Settings in the desktop app."
        );
    }
}

fn register_paths(paths: &Paths) -> Result<()> {
    let payload = serde_json::to_vec(&serde_json::json!({
        "config": paths.config,
        "data": paths.data,
        "state": paths.state,
        "runtime": paths.runtime,
    }))?;
    run_helper("register-paths", &payload)
}

enum ExecutionKind {
    Php(Vec<OsString>),
    Composer(Vec<OsString>),
    Node(Vec<OsString>),
    Npm(Vec<OsString>),
    Npx(Vec<OsString>),
    Exec(Vec<OsString>),
    Shell,
}

async fn execute_project(paths: &Paths, name: &str, kind: ExecutionKind) -> Result<()> {
    let spec = resolve_execution(paths, name).await?;
    let resolved = if spec.project_name.is_empty() {
        name
    } else {
        &spec.project_name
    };
    run_project_command(&spec, resolved, kind)
}

/// Resolves the runtime of a named project, failing when the daemon is away.
async fn resolve_execution(paths: &Paths, name: &str) -> Result<ExecutionSpec> {
    let response = send_request(paths, Request::ResolveExecution { name: name.into() })
        .await
        .context("Can't load the project runtime. Run `leamp start`.")?;
    match response {
        Response::Execution(spec) => Ok(spec),
        Response::Error { code, message } => bail!("{code}: {message}"),
        _ => bail!(copy::UNEXPECTED_RESPONSE),
    }
}

/// Runs a shim tool for an explicit `LEAMP_PROJECT`, as `leamp shell` sets it.
async fn execute_shim_project(paths: &Paths, name: &str, kind: ExecutionKind) -> Result<()> {
    let spec = resolve_execution(paths, name).await?;
    let resolved = if spec.project_name.is_empty() {
        name.to_owned()
    } else {
        spec.project_name.clone()
    };
    run_shim_command(&spec, &resolved, kind)
}

fn run_project_command(spec: &ExecutionSpec, name: &str, kind: ExecutionKind) -> Result<()> {
    execute_command(build_execution(spec, name, kind)?)
}

/// Runs a shim tool where the caller stands, not at the project root.
///
/// `leamp php NAME -- ...` intentionally starts at the project root; a shim
/// has to behave like the tool it replaces, so relative paths and Composer
/// lookups keep working in the folder the person typed the command in.
fn run_shim_command(spec: &ExecutionSpec, name: &str, kind: ExecutionKind) -> Result<()> {
    let mut command = build_execution(spec, name, kind)?;
    if let Ok(cwd) = std::env::current_dir() {
        command.current_dir(cwd);
    }
    execute_command(command)
}

fn build_execution(spec: &ExecutionSpec, name: &str, kind: ExecutionKind) -> Result<Command> {
    let mut command = match kind {
        ExecutionKind::Php(args) => {
            let mut cmd = Command::new(&spec.php);
            if let Some(ini) = &spec.php_ini {
                cmd.arg("-n").arg("-c").arg(ini);
            }
            cmd.args(&spec.php_settings_args).args(args);
            cmd
        }
        ExecutionKind::Composer(args) => {
            let phar = spec
                .composer_phar
                .as_ref()
                .context("Composer 2 is not installed in LEAMP runtime storage")?;
            let mut cmd = Command::new(&spec.php);
            if let Some(ini) = &spec.php_ini {
                cmd.arg("-n").arg("-c").arg(ini);
            }
            cmd.args(&spec.php_settings_args).arg(phar).args(args);
            cmd
        }
        ExecutionKind::Node(args) => {
            let node = spec
                .node
                .as_ref()
                .context("Node.js is not available for this project")?;
            let mut cmd = Command::new(node);
            cmd.args(args);
            cmd
        }
        ExecutionKind::Npm(args) => {
            let node = spec
                .node
                .as_ref()
                .context("Node.js is not available for this project")?;
            let npm = spec
                .npm_cli
                .as_ref()
                .context("npm is not available for this project")?;
            let mut cmd = Command::new(node);
            cmd.arg(npm).args(args);
            cmd
        }
        ExecutionKind::Npx(args) => {
            let node = spec
                .node
                .as_ref()
                .context("Node.js is not available for this project")?;
            let npm = spec
                .npm_cli
                .as_ref()
                .context("npm is not available for this project")?;
            let npx = npm.with_file_name("npx-cli.js");
            if !npx.is_file() {
                bail!("npx is not available for this project");
            }
            let mut cmd = Command::new(node);
            cmd.arg(npx).args(args);
            cmd
        }
        ExecutionKind::Exec(args) => {
            let mut args = args.into_iter();
            let program = args.next().context("missing command after --")?;
            let mut cmd = Command::new(program);
            cmd.args(args);
            cmd
        }
        ExecutionKind::Shell => {
            #[cfg(windows)]
            let shell = std::env::var_os("COMSPEC").unwrap_or_else(|| OsString::from("cmd.exe"));
            #[cfg(not(windows))]
            let shell = std::env::var_os("SHELL").unwrap_or_else(|| OsString::from("/bin/sh"));
            Command::new(shell)
        }
    };
    spec.configure_command(&mut command, name)?;
    Ok(command)
}

/// Replaces the current process with `command` so exit codes, signals and
/// interactive programs behave exactly as if the tool ran directly.
#[cfg(unix)]
fn execute_command(mut command: Command) -> Result<()> {
    use std::os::unix::process::CommandExt as _;
    let error = command.exec();
    Err(error).context("failed to launch the command")
}

#[cfg(windows)]
fn execute_command(mut command: Command) -> Result<()> {
    let status = command.status().context("failed to launch the command")?;
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

/// Tools routed to the current project while the shim directory is on `PATH`.
const SHIM_TOOLS: [&str; 5] = ["php", "composer", "node", "npm", "npx"];

/// Opens the block `leamp integration` owns in a shell startup file.
#[cfg(unix)]
const SHELL_BLOCK_BEGIN: &str = "# BEGIN LEAMP SHELL";
/// Closes the block `leamp integration` owns in a shell startup file.
#[cfg(unix)]
const SHELL_BLOCK_END: &str = "# END LEAMP SHELL";
/// Legacy opening markers kept so upgrades remove previous blocks.
#[cfg(unix)]
const LEGACY_SHELL_BLOCK_BEGIN: [&str; 2] = ["# BEGIN LOCAL WEB SHELL", "# BEGIN LOCALWEB SHELL"];
/// Legacy closing markers kept so upgrades remove previous blocks.
#[cfg(unix)]
const LEGACY_SHELL_BLOCK_END: [&str; 2] = ["# END LOCAL WEB SHELL", "# END LOCALWEB SHELL"];

/// Returns the tool name when `leamp` was started through a shim link.
fn shim_tool() -> Option<String> {
    shim_tool_name(std::env::args_os().next())
}

fn shim_tool_name(argv0: Option<OsString>) -> Option<String> {
    let name = PathBuf::from(argv0?).file_name()?.to_str()?.to_owned();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    SHIM_TOOLS.contains(&name).then(|| name.to_owned())
}

/// `LEAMP_NO_SHIM=1` keeps the shim on PATH but always runs the system tool.
fn shim_disabled() -> bool {
    let enabled = |key: &str| {
        std::env::var_os(key).is_some_and(|value| !matches!(value.to_str(), Some("" | "0")))
    };
    enabled("LEAMP_NO_SHIM") || enabled("LOCALWEB_NO_SHIM")
}

/// Runs a tool from the project that owns the working directory.
async fn run_tool_shim(paths: Option<&Paths>, tool: &str, args: Vec<OsString>) -> Result<()> {
    let Some(paths) = paths else {
        return run_system_tool(None, tool, args);
    };
    if shim_disabled() {
        return run_system_tool(Some(paths), tool, args);
    }
    let kind = execution_kind(tool, args.clone())?;
    if let Some(name) = std::env::var("LEAMP_PROJECT")
        .ok()
        .filter(|name| !name.is_empty())
        .or_else(|| {
            std::env::var("LOCALWEB_PROJECT")
                .ok()
                .filter(|name| !name.is_empty())
        })
    {
        return execute_shim_project(paths, &name, kind).await;
    }
    let cwd = std::env::current_dir().context("cannot determine the current directory")?;
    match send_request(paths, Request::ResolveExecutionAt { path: cwd }).await {
        Ok(Response::Execution(spec)) => {
            let name = spec.project_name.clone();
            if name.is_empty() {
                bail!("{}", copy::UNEXPECTED_RESPONSE);
            }
            run_shim_command(&spec, &name, kind)
        }
        Ok(Response::Error { code, .. }) if code == "ProjectNotFound" => {
            run_system_tool(Some(paths), tool, args)
        }
        Ok(Response::Error { code, message }) => bail!("{code}: {message}"),
        Ok(_) => bail!("{}", copy::UNEXPECTED_RESPONSE),
        Err(_) => {
            warn_fallback(Some(paths), tool);
            run_system_tool(Some(paths), tool, args)
        }
    }
}

fn execution_kind(tool: &str, args: Vec<OsString>) -> Result<ExecutionKind> {
    Ok(match tool {
        "php" => ExecutionKind::Php(args),
        "composer" => ExecutionKind::Composer(args),
        "node" => ExecutionKind::Node(args),
        "npm" => ExecutionKind::Npm(args),
        "npx" => ExecutionKind::Npx(args),
        other => bail!("unknown tool shim: {other}"),
    })
}

/// Explains the system fallback once, and only when a person is watching.
fn warn_fallback(paths: Option<&Paths>, tool: &str) {
    if !std::io::stderr().is_terminal() {
        return;
    }
    let target = system_tool(paths, tool).map_or_else(
        |_| format!("the system {tool}"),
        |path| path.display().to_string(),
    );
    eprintln!("LEAMP: the daemon did not answer, so {tool} uses {target}.");
    eprintln!("LEAMP: run `leamp start` to use project runtimes here.");
}

fn run_system_tool(paths: Option<&Paths>, tool: &str, args: Vec<OsString>) -> Result<()> {
    let program = system_tool(paths, tool)?;
    let mut command = Command::new(program);
    command.args(args);
    execute_command(command)
}

/// Finds the tool outside the shim directory, so the fallback never recurses.
fn system_tool(paths: Option<&Paths>, tool: &str) -> Result<PathBuf> {
    let shim = paths.map(|paths| {
        let dir = integration_dir(paths);
        dir.canonicalize().unwrap_or(dir)
    });
    let search = std::env::var_os("PATH").context("PATH is unset")?;
    for dir in std::env::split_paths(&search) {
        let dir = dir.canonicalize().unwrap_or(dir);
        if shim.as_ref() == Some(&dir) {
            continue;
        }
        for name in tool_candidates(tool) {
            let candidate = dir.join(name);
            if is_runnable(&candidate) && !is_leamp_binary(&candidate) {
                return Ok(candidate);
            }
        }
    }
    bail!("{tool} is not installed on PATH outside LEAMP projects")
}

/// Guards against a shim found outside the integration directory.
fn is_leamp_binary(candidate: &Path) -> bool {
    let Ok(target) = candidate.canonicalize() else {
        return false;
    };
    std::env::current_exe()
        .is_ok_and(|executable| executable.canonicalize().is_ok_and(|exe| exe == target))
}

fn tool_candidates(tool: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![
            format!("{tool}.exe"),
            format!("{tool}.cmd"),
            format!("{tool}.bat"),
        ]
    } else {
        vec![tool.to_owned()]
    }
}

#[cfg(unix)]
fn is_runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
fn is_runnable(path: &Path) -> bool {
    path.is_file()
}

fn integration(paths: &Paths, command: IntegrationCommand) -> Result<()> {
    match command {
        IntegrationCommand::Install => install_integration(paths),
        IntegrationCommand::Remove => remove_integration(paths),
        IntegrationCommand::Status { json } => integration_status(paths, json),
    }
}

/// Directory whose entries make `php`, `composer` and Node tools follow the project.
fn integration_dir(paths: &Paths) -> PathBuf {
    paths.data.join("bin")
}

fn install_integration(paths: &Paths) -> Result<()> {
    paths.create()?;
    let dir = install_shims(paths)?;
    #[cfg(windows)]
    for legacy in legacy_integration_dirs() {
        let _ = remove_path_entry_from_environment(&legacy)?;
    }
    println!("LEAMP shims are ready in {}", dir.display());
    configure_shell(&dir)?;
    println!("Run `php -v` inside a project folder to use its PHP.");
    Ok(())
}

#[cfg(unix)]
fn configure_shell(dir: &Path) -> Result<()> {
    let (startup, fish) = shell_startup_file()?;
    let changed = write_managed_block(&startup, &shell_block(dir, fish))?;
    println!(
        "{} {}",
        if changed {
            "Updated shell startup file"
        } else {
            "Shell startup file already configured:"
        },
        startup.display()
    );
    println!("Open a new terminal, or run: source {}", startup.display());
    Ok(())
}

#[cfg(windows)]
fn configure_shell(dir: &Path) -> Result<()> {
    if install_path_entry(dir)? {
        println!(
            "Added {} to the user PATH; open a new terminal.",
            dir.display()
        );
    } else {
        println!("{} is already on the user PATH.", dir.display());
    }
    Ok(())
}

fn remove_integration(paths: &Paths) -> Result<()> {
    let mut changed = remove_shims(paths)?;
    #[cfg(unix)]
    for startup in remove_managed_blocks()? {
        println!("Cleaned shell startup file {}", startup.display());
        changed = true;
    }
    #[cfg(windows)]
    {
        let mut path_changed = false;
        for dir in std::iter::once(integration_dir(paths)).chain(legacy_integration_dirs()) {
            path_changed |= remove_path_entry_from_environment(&dir)?;
        }
        if path_changed {
            println!("Removed the LEAMP entry from the user PATH.");
            changed = true;
        }
    }
    if changed {
        println!("Shell integration removed.");
    } else {
        println!("Shell integration is not installed.");
    }
    Ok(())
}

fn integration_status(paths: &Paths, json: bool) -> Result<()> {
    let status = shell_integration_status(paths)?;
    if json {
        println!("{}", serde_json::to_string(&status)?);
        return Ok(());
    }
    if status.shims_installed {
        println!("Shims: installed in {}", status.shim_dir.display());
    } else {
        println!("Shims: missing {}", status.missing_tools.join(", "));
    }
    println!(
        "PATH: {}",
        if status.path_active {
            "active"
        } else {
            "not active"
        }
    );
    if let Some(startup) = &status.shell_file {
        println!(
            "Shell startup file: {} ({})",
            startup.display(),
            if status.shell_configured {
                "configured"
            } else {
                "not configured"
            }
        );
    } else {
        println!(
            "User PATH: {}",
            if status.shell_configured {
                "configured"
            } else {
                "not configured"
            }
        );
    }
    if status.ready() {
        println!("Run `php -v` inside a project folder to use its PHP.");
    } else if status.shims_installed && status.shell_configured {
        println!("Open a new terminal to activate the shims.");
    } else {
        println!("Run `leamp integration install` to set it up.");
    }
    Ok(())
}

fn shell_integration_status(paths: &Paths) -> Result<ShellIntegrationStatus> {
    let dir = integration_dir(paths);
    let missing = SHIM_TOOLS
        .iter()
        .filter(|tool| !shim_installed(&dir, tool))
        .copied()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let path_active = std::env::var_os("PATH")
        .is_some_and(|value| std::env::split_paths(&value).any(|entry| same_dir(&entry, &dir)));
    let (shell_configured, shell_file) = report_shell_status(&dir)?;
    Ok(ShellIntegrationStatus {
        shim_dir: dir,
        shims_installed: missing.is_empty(),
        missing_tools: missing,
        path_active,
        shell_configured,
        shell_file,
    })
}

#[cfg(unix)]
fn report_shell_status(_dir: &Path) -> Result<(bool, Option<PathBuf>)> {
    let (startup, _) = shell_startup_file()?;
    let configured = std::fs::read_to_string(&startup).is_ok_and(|text| has_managed_block(&text));
    Ok((configured, Some(startup)))
}

#[cfg(windows)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "mirrors the Unix signature so the caller stays platform-neutral"
)]
fn report_shell_status(dir: &Path) -> Result<(bool, Option<PathBuf>)> {
    let configured = read_user_path()
        .is_ok_and(|value| env_paths(&value).any(|entry| same_dir(Path::new(&entry), dir)));
    Ok((configured, None))
}

fn same_dir(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

#[cfg(unix)]
fn install_shims(paths: &Paths) -> Result<PathBuf> {
    use std::os::unix::fs::symlink;
    let dir = integration_dir(paths);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let leamp = std::env::current_exe().context("cannot locate the leamp executable")?;
    let leamp = leamp.canonicalize().unwrap_or(leamp);
    for tool in SHIM_TOOLS {
        let link = dir.join(tool);
        match std::fs::symlink_metadata(&link) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                std::fs::remove_file(&link)
                    .with_context(|| format!("cannot replace {}", link.display()))?;
            }
            Ok(_) => bail!(
                "{} already exists and is not a LEAMP shim; move it away first",
                link.display()
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("cannot inspect {}", link.display()));
            }
        }
        symlink(&leamp, &link).with_context(|| format!("cannot create {}", link.display()))?;
    }
    Ok(dir)
}

#[cfg(windows)]
fn install_shims(paths: &Paths) -> Result<PathBuf> {
    let dir = integration_dir(paths);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let leamp = std::env::current_exe().context("cannot locate the leamp executable")?;
    for tool in SHIM_TOOLS {
        let script = dir.join(format!("{tool}.cmd"));
        if let Ok(existing) = std::fs::read_to_string(&script)
            && !has_shim_marker(&existing)
        {
            bail!(
                "{} already exists and is not a LEAMP shim; move it away first",
                script.display()
            );
        }
        let body = format!(
            "@echo off\r\nrem {SHIM_MARKER}\r\n\"{}\" shim {tool} -- %*\r\nexit /b %errorlevel%\r\n",
            leamp.display()
        );
        std::fs::write(&script, body)
            .with_context(|| format!("cannot write {}", script.display()))?;
    }
    Ok(dir)
}

#[cfg(unix)]
fn remove_shims(paths: &Paths) -> Result<bool> {
    let dir = integration_dir(paths);
    let mut removed = false;
    for tool in SHIM_TOOLS {
        let link = dir.join(tool);
        if std::fs::symlink_metadata(&link).is_ok_and(|metadata| metadata.file_type().is_symlink())
        {
            std::fs::remove_file(&link)
                .with_context(|| format!("cannot remove {}", link.display()))?;
            removed = true;
        }
    }
    if removed {
        let _ = std::fs::remove_dir(&dir);
    }
    Ok(removed)
}

#[cfg(windows)]
fn legacy_integration_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(base) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for root in ["Local Web", "LocalWeb"] {
            dirs.push(base.join(root).join("data").join("bin"));
        }
    }
    dirs
}

#[cfg(windows)]
fn remove_shims(paths: &Paths) -> Result<bool> {
    let mut removed = false;
    for dir in std::iter::once(integration_dir(paths)).chain(legacy_integration_dirs()) {
        let mut dir_removed = false;
        for tool in SHIM_TOOLS {
            let script = dir.join(format!("{tool}.cmd"));
            if std::fs::read_to_string(&script).is_ok_and(|text| has_shim_marker(&text)) {
                std::fs::remove_file(&script)
                    .with_context(|| format!("cannot remove {}", script.display()))?;
                dir_removed = true;
                removed = true;
            }
        }
        if dir_removed {
            let _ = std::fs::remove_dir(&dir);
        }
    }
    Ok(removed)
}

#[cfg(unix)]
fn shim_installed(dir: &Path, tool: &str) -> bool {
    std::fs::symlink_metadata(dir.join(tool))
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
}

#[cfg(windows)]
fn shim_installed(dir: &Path, tool: &str) -> bool {
    std::fs::read_to_string(dir.join(format!("{tool}.cmd")))
        .is_ok_and(|text| has_shim_marker(&text))
}

#[cfg(unix)]
fn shell_startup_file() -> Result<(PathBuf, bool)> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is unset")?;
    let shell = std::env::var("SHELL").unwrap_or_default();
    let shell = PathBuf::from(shell);
    let name = shell
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let (path, fish) = match name {
        "zsh" => (home.join(".zshrc"), false),
        "bash" => {
            let profile = home.join(".bash_profile");
            if !home.join(".bashrc").exists() && profile.exists() {
                (profile, false)
            } else {
                (home.join(".bashrc"), false)
            }
        }
        "fish" => (home.join(".config").join("fish").join("config.fish"), true),
        _ => (home.join(".profile"), false),
    };
    Ok((path, fish))
}

#[cfg(unix)]
fn shell_startup_candidates() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    [
        home.join(".zshrc"),
        home.join(".bashrc"),
        home.join(".bash_profile"),
        home.join(".profile"),
        home.join(".config").join("fish").join("config.fish"),
    ]
    .into_iter()
    .filter(|path| path.is_file())
    .collect()
}

#[cfg(unix)]
fn shell_block(dir: &Path, fish: bool) -> String {
    let value = escape_shell_path(&dir.display().to_string());
    if fish {
        format!(
            "{SHELL_BLOCK_BEGIN}\nset -l leamp_bin \"{value}\"\nif not contains -- $leamp_bin $PATH\n    set -gx PATH $leamp_bin $PATH\nend\n{SHELL_BLOCK_END}\n"
        )
    } else {
        format!(
            "{SHELL_BLOCK_BEGIN}\nleamp_bin=\"{value}\"\ncase \":$PATH:\" in\n  *\":$leamp_bin:\"*) ;;\n  *) PATH=\"$leamp_bin:$PATH\"; export PATH ;;\nesac\nunset leamp_bin\n{SHELL_BLOCK_END}\n"
        )
    }
}

#[cfg(unix)]
fn escape_shell_path(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`")
}

#[cfg(unix)]
fn is_shell_block_begin(marker: &str) -> bool {
    marker == SHELL_BLOCK_BEGIN || LEGACY_SHELL_BLOCK_BEGIN.contains(&marker)
}

#[cfg(unix)]
fn is_shell_block_end(marker: &str) -> bool {
    marker == SHELL_BLOCK_END || LEGACY_SHELL_BLOCK_END.contains(&marker)
}

#[cfg(unix)]
fn has_managed_block(text: &str) -> bool {
    let begin = std::iter::once(SHELL_BLOCK_BEGIN)
        .chain(LEGACY_SHELL_BLOCK_BEGIN)
        .filter_map(|marker| text.find(marker))
        .min();
    let end = std::iter::once(SHELL_BLOCK_END)
        .chain(LEGACY_SHELL_BLOCK_END)
        .filter_map(|marker| text.find(marker))
        .min();
    matches!((begin, end), (Some(begin), Some(end)) if begin < end)
}

#[cfg(unix)]
fn strip_managed_block(text: &str) -> String {
    if !has_managed_block(text) {
        return text.to_owned();
    }
    let mut output = String::new();
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        let marker = line.trim_end_matches(['\r', '\n']).trim();
        if is_shell_block_begin(marker) {
            inside = true;
            continue;
        }
        if is_shell_block_end(marker) {
            inside = false;
            continue;
        }
        if !inside {
            output.push_str(line);
        }
    }
    output
}

#[cfg(unix)]
fn write_managed_block(startup: &Path, block: &str) -> Result<bool> {
    let existing = match std::fs::read_to_string(startup) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error).with_context(|| format!("cannot read {}", startup.display()));
        }
    };
    let mut updated = existing
        .as_deref()
        .map_or_else(String::new, strip_managed_block);
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(block);
    if existing.as_deref() == Some(updated.as_str()) {
        return Ok(false);
    }
    if let Some(parent) = startup.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    std::fs::write(startup, updated)
        .with_context(|| format!("cannot write {}", startup.display()))?;
    Ok(true)
}

#[cfg(unix)]
fn remove_managed_blocks() -> Result<Vec<PathBuf>> {
    let mut cleaned = Vec::new();
    for startup in shell_startup_candidates() {
        let Ok(text) = std::fs::read_to_string(&startup) else {
            continue;
        };
        if !has_managed_block(&text) {
            continue;
        }
        std::fs::write(&startup, strip_managed_block(&text))
            .with_context(|| format!("cannot write {}", startup.display()))?;
        cleaned.push(startup);
    }
    Ok(cleaned)
}

#[cfg(windows)]
const SHIM_MARKER: &str = "LEAMP shell integration";
/// Markers written into shims by releases before the product name was normalized.
#[cfg(windows)]
const LEGACY_SHIM_MARKERS: [&str; 2] =
    ["Local Web shell integration", "LocalWeb shell integration"];

#[cfg(windows)]
fn has_shim_marker(text: &str) -> bool {
    text.contains(SHIM_MARKER)
        || LEGACY_SHIM_MARKERS
            .iter()
            .any(|marker| text.contains(marker))
}

/// Splits a `reg query` line into the `REG_*` value it carries.
#[cfg(any(windows, test))]
fn parse_reg_value(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let (name, rest) = line.split_once(char::is_whitespace)?;
        if !name.eq_ignore_ascii_case("PATH") {
            return None;
        }
        let (kind, value) = rest.trim_start().split_once(char::is_whitespace)?;
        kind.starts_with("REG_")
            .then(|| value.trim_start().to_owned())
    })
}

/// Puts `entry` first, keeping the rest of the user PATH intact.
#[cfg(any(windows, test))]
fn add_path_entry(current: &str, entry: &str) -> String {
    let mut parts = vec![entry.to_owned()];
    parts.extend(
        env_paths(current)
            .filter(|part| !part.eq_ignore_ascii_case(entry))
            .map(str::to_owned),
    );
    parts.join(";")
}

/// Drops `entry` from the user PATH.
#[cfg(any(windows, test))]
fn remove_path_entry(current: &str, entry: &str) -> String {
    env_paths(current)
        .filter(|part| !part.eq_ignore_ascii_case(entry))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(any(windows, test))]
fn env_paths(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
}

#[cfg(windows)]
fn read_user_path() -> Result<String> {
    let output = Command::new("reg")
        .args(["query", "HKCU\\Environment", "/v", "PATH"])
        .output()
        .context("cannot read the user PATH")?;
    if !output.status.success() {
        return Ok(String::new());
    }
    Ok(parse_reg_value(&String::from_utf8_lossy(&output.stdout)).unwrap_or_default())
}

#[cfg(windows)]
fn write_user_path(value: &str) -> Result<()> {
    let mut command = Command::new("reg");
    if value.is_empty() {
        command.args(["delete", "HKCU\\Environment", "/v", "PATH", "/f"]);
    } else {
        command.args([
            "add",
            "HKCU\\Environment",
            "/v",
            "PATH",
            "/t",
            "REG_EXPAND_SZ",
            "/d",
            value,
            "/f",
        ]);
    }
    let status = command.status().context("cannot update the user PATH")?;
    if !status.success() {
        bail!("cannot update the user PATH");
    }
    Ok(())
}

#[cfg(windows)]
fn install_path_entry(dir: &Path) -> Result<bool> {
    let current = read_user_path()?;
    let entry = dir.display().to_string();
    if env_paths(&current).any(|part| part.eq_ignore_ascii_case(&entry)) {
        return Ok(false);
    }
    write_user_path(&add_path_entry(&current, &entry))?;
    Ok(true)
}

#[cfg(windows)]
fn remove_path_entry_from_environment(dir: &Path) -> Result<bool> {
    let current = read_user_path()?;
    let entry = dir.display().to_string();
    if !env_paths(&current).any(|part| part.eq_ignore_ascii_case(&entry)) {
        return Ok(false);
    }
    write_user_path(&remove_path_entry(&current, &entry))?;
    Ok(true)
}

fn helper_path() -> Result<PathBuf> {
    #[cfg(unix)]
    {
        for installed in [
            "/usr/lib/leamp/leamp-helper",
            "/usr/lib/localweb/localweb-helper",
        ] {
            let path = PathBuf::from(installed);
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    let current = std::env::current_exe()?;
    for name in ["leamp-helper", "localweb-helper"] {
        let candidate = current.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    bail!("leamp-helper is missing; install the LEAMP package")
}

fn run_helper(operation: &str, input: &[u8]) -> Result<()> {
    let helper = helper_path()?;
    Ok(leamp_core::privilege::run_helper(
        &helper, operation, input,
    )?)
}

async fn database_command(paths: &Paths, command: DatabaseCommand) -> Result<()> {
    match command {
        DatabaseCommand::Snapshot { command } => snapshot_command(paths, command).await,
        DatabaseCommand::Export {
            project,
            path,
            stdout,
            compression,
            force,
            json,
        } => export_command(paths, &project, path, stdout, compression, force, json).await,
        DatabaseCommand::Import {
            project,
            path,
            no_drop,
            no_safety,
            yes,
            json,
        } => {
            let path = std::path::absolute(&path)
                .with_context(|| format!("cannot resolve {}", path.display()))?;
            confirm_database_action(
                &format!(
                    "Importing {} into `{project}` replaces database objects{}.",
                    path.display(),
                    if no_drop {
                        " and adds to the existing schema"
                    } else {
                        ""
                    }
                ),
                yes,
            )?;
            let response = send_request(
                paths,
                Request::DatabaseImport {
                    project,
                    source: path,
                    no_drop,
                    safety_snapshot: !no_safety,
                    confirm: true,
                },
            )
            .await
            .context("Can't reach LEAMP. Run `leamp start`.")?;
            finish_database_response(response, json)
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "snapshot subcommands share one confirmation and response path"
)]
async fn snapshot_command(paths: &Paths, command: SnapshotCommand) -> Result<()> {
    match command {
        SnapshotCommand::Create {
            project,
            name,
            json,
        } => {
            let response = send_request(paths, Request::DatabaseSnapshotCreate { project, name })
                .await
                .context("Can't reach LEAMP. Run `leamp start`.")?;
            finish_database_response(response, json)
        }
        SnapshotCommand::List { project, json } => {
            let response = send_request(paths, Request::DatabaseSnapshotList { project })
                .await
                .context("Can't reach LEAMP. Run `leamp start`.")?;
            finish_database_response(response, json)
        }
        SnapshotCommand::Restore {
            project,
            snapshot,
            latest,
            yes,
            no_safety,
            json,
        } => {
            let selector = if latest {
                SnapshotSelector::Latest
            } else {
                SnapshotSelector::from_cli(
                    snapshot
                        .as_deref()
                        .context("pass a snapshot name or --latest")?,
                )
            };
            let target = match &selector {
                SnapshotSelector::Latest => "the latest snapshot".to_owned(),
                SnapshotSelector::Name(name) => format!("snapshot `{name}`"),
                SnapshotSelector::Id(id) => format!("snapshot `{id}`"),
            };
            confirm_database_action(
                &format!(
                    "Restoring {target} into `{project}` replaces all current database data{}.",
                    if no_safety {
                        ""
                    } else {
                        "; a safety snapshot is created first"
                    }
                ),
                yes,
            )?;
            let response = send_request(
                paths,
                Request::DatabaseSnapshotRestore {
                    project,
                    snapshot: selector,
                    safety_snapshot: !no_safety,
                    confirm: true,
                },
            )
            .await
            .context("Can't reach LEAMP. Run `leamp start`.")?;
            finish_database_response(response, json)
        }
        SnapshotCommand::Delete {
            project,
            snapshot,
            yes,
            json,
        } => {
            confirm_database_action(
                &format!("Deleting snapshot `{snapshot}` from `{project}` is irreversible."),
                yes,
            )?;
            let response = send_request(
                paths,
                Request::DatabaseSnapshotDelete {
                    project,
                    snapshot: SnapshotSelector::from_cli(&snapshot),
                    confirm: true,
                },
            )
            .await
            .context("Can't reach LEAMP. Run `leamp start`.")?;
            finish_database_response(response, json)
        }
        SnapshotCommand::Cleanup { project, yes, json } => {
            confirm_database_action(
                &format!("Deleting every snapshot of `{project}` is irreversible."),
                yes,
            )?;
            let response = send_request(
                paths,
                Request::DatabaseSnapshotCleanup {
                    project,
                    confirm: true,
                },
            )
            .await
            .context("Can't reach LEAMP. Run `leamp start`.")?;
            finish_database_response(response, json)
        }
    }
}

async fn export_command(
    paths: &Paths,
    project: &str,
    path: Option<PathBuf>,
    stdout: bool,
    compression: Option<CompressionArg>,
    force: bool,
    json: bool,
) -> Result<()> {
    if stdout && json {
        bail!("--stdout and --json cannot be combined");
    }
    let compression = compression.map(CompressionFormat::from);
    if stdout {
        let compression = compression.unwrap_or(CompressionFormat::None);
        let directory = paths.state.join("tmp/database-cli");
        std::fs::create_dir_all(&directory)?;
        #[cfg(unix)]
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))?;
        let suffix = compression
            .suffix()
            .map_or_else(String::new, |suffix| format!(".{suffix}"));
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let temporary = directory.join(format!(
            "export-{}-{unique}.sql{suffix}",
            std::process::id()
        ));
        let response = send_request(
            paths,
            Request::DatabaseExport {
                project: project.to_owned(),
                destination: temporary.clone(),
                compression: Some(compression),
                overwrite: true,
            },
        )
        .await
        .context("Can't reach LEAMP. Run `leamp start`.");
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                let _ = std::fs::remove_file(&temporary);
                return Err(error);
            }
        };
        if let Response::Error { code, message } = &response {
            let _ = std::fs::remove_file(&temporary);
            bail!("{code}: {message}");
        }
        let copy_result = (|| -> Result<()> {
            let mut file = std::fs::File::open(&temporary)
                .with_context(|| format!("cannot read export {}", temporary.display()))?;
            let stdout = std::io::stdout();
            let mut lock = stdout.lock();
            std::io::copy(&mut file, &mut lock)?;
            lock.flush()?;
            Ok(())
        })();
        let _ = std::fs::remove_file(&temporary);
        copy_result?;
        if let Response::DatabaseOperation(result) = &response {
            eprintln!("{}", result.message);
        }
        return Ok(());
    }
    let path = path.context("pass a destination path or --stdout")?;
    let path =
        std::path::absolute(&path).with_context(|| format!("cannot resolve {}", path.display()))?;
    let response = send_request(
        paths,
        Request::DatabaseExport {
            project: project.to_owned(),
            destination: path,
            compression,
            overwrite: force,
        },
    )
    .await
    .context("Can't reach LEAMP. Run `leamp start`.")?;
    finish_database_response(response, json)
}

fn finish_database_response(response: Response, json: bool) -> Result<()> {
    if let Response::Error { code, message } = &response {
        bail!("{code}: {message}");
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&response)?);
        return Ok(());
    }
    match response {
        Response::Snapshots(snapshots) => render_snapshots(&snapshots),
        Response::DatabaseOperation(result) => render_operation(&result),
        other => bail!("unexpected daemon response: {other:?}"),
    }
    Ok(())
}

fn render_diagnostics(items: &[leamp_core::Diagnostic]) {
    for item in items {
        println!("{:<7} {:<20} {}", item.level, item.check, item.detail);
        if let Some(fix) = &item.fix {
            println!("        fix: {fix}");
        }
    }
}

fn render_xdebug(state: &leamp_core::XdebugState) {
    println!(
        "Project: {}\nXdebug setting: {}\nEffective mode: {}\nExtension available: {}\nDebug client: {}:{} ({})\nOutput directory: {}\nStatus: {}",
        state.project,
        if state.enabled { "enabled" } else { "disabled" },
        state.effective_mode,
        if state.extension_available {
            "yes"
        } else {
            "no"
        },
        state.client_host,
        state.client_port,
        state.start_with_request,
        state.output_dir.display(),
        if state.running { "running" } else { "stopped" }
    );
    println!("Diagnostics:");
    render_diagnostics(&state.diagnostics);
}

fn render_cms_connection(report: &CmsConnectionReport) {
    println!(
        "Project: {}\nProfile: {:?}\nTarget: {}\nTarget exists: {}\nApplied: {}\nBackup available: {}\nApplicable: {}\nMessage: {}",
        report.project,
        report.profile,
        if report.target.is_empty() {
            "-"
        } else {
            &report.target
        },
        if report.target_exists { "yes" } else { "no" },
        if report.applied { "yes" } else { "no" },
        if report.backup_available { "yes" } else { "no" },
        if report.applicable { "yes" } else { "no" },
        report.message
    );
    if !report.block.is_empty() {
        println!("Block:\n{}", report.block);
    }
}

fn logs_command(paths: &Paths, file: Option<&str>, lines: u64, json: bool) -> Result<()> {
    let Some(file) = file else {
        let entries = leamp_core::logs::list(paths)?;
        if json {
            println!("{}", serde_json::to_string_pretty(&entries)?);
        } else if entries.is_empty() {
            println!("No log files.");
        } else {
            for entry in entries {
                println!("{:<12} {}", format_bytes(entry.bytes), entry.file);
            }
        }
        return Ok(());
    };
    let lines = usize::try_from(lines).context("invalid line count")?;
    if !(1..=leamp_core::logs::MAX_TAIL_LINES).contains(&lines) {
        bail!(
            "--lines must be between 1 and {}",
            leamp_core::logs::MAX_TAIL_LINES
        );
    }
    let tail = leamp_core::logs::tail(paths, file, lines)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&tail)?);
    } else if !tail.content.is_empty() {
        println!("{}", tail.content);
    }
    Ok(())
}

fn render_snapshots(snapshots: &[DatabaseSnapshot]) {
    if snapshots.is_empty() {
        println!("No database snapshots.");
        return;
    }
    println!(
        "{:<40} {:<20} {:>10}  {:<16} ID",
        "NAME", "CREATED (UTC)", "SIZE", "ENGINE"
    );
    for snapshot in snapshots {
        let name = if snapshot.safety {
            format!("{} (safety)", snapshot.name)
        } else {
            snapshot.name.clone()
        };
        println!(
            "{:<40} {:<20} {:>10}  {:<16} {}",
            name,
            snapshot.created_at.format("%Y-%m-%d %H:%M:%S"),
            format_bytes(snapshot.size_bytes),
            format!("{:?} {}", snapshot.engine, snapshot.engine_version),
            snapshot.id
        );
    }
}

fn render_operation(result: &DatabaseOperationResult) {
    println!("{}", result.message);
    if let Some(snapshot) = &result.safety_snapshot {
        println!("Safety snapshot: {}", snapshot.name);
    }
    if let Some(path) = &result.path {
        println!("File: {}", path.display());
    }
    if let Some(uncompressed) = result.uncompressed_bytes {
        println!("Database size: {}", format_bytes(uncompressed));
    }
    if let Some(reclaimed) = result.reclaimed_bytes {
        println!("Reclaimed: {}", format_bytes(reclaimed));
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "human-readable sizes do not need exact integer precision"
)]
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn confirm_database_action(action: &str, yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        bail!("refusing to continue without --yes (standard input is not a terminal)");
    }
    eprintln!("{action}");
    eprint!("Continue? [y/N] ");
    std::io::stderr().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        bail!("cancelled")
    }
}

async fn ensure_daemon_stopped_for_purge(paths: &Paths) -> Result<()> {
    match tokio::time::timeout(Duration::from_secs(2), send_request(paths, Request::Status)).await {
        Ok(Ok(Response::Status(_))) => {
            bail!("LEAMP is running. Run `leamp shutdown` before purging data.");
        }
        Ok(Ok(_)) => {
            bail!(
                "LEAMP returned an unexpected status response; refusing to purge data while its state is unknown."
            );
        }
        Ok(Err(error)) if daemon_endpoint_absent(&error) => Ok(()),
        Ok(Err(error)) => bail!(
            "LEAMP's state is unknown ({error}); refusing to purge data. Stop LEAMP and try again."
        ),
        Err(_) => bail!(
            "LEAMP did not answer the status check; refusing to purge data. Stop LEAMP and try again."
        ),
    }
}

async fn data_purge(paths: &Paths, dry_run: bool, yes: bool) -> Result<()> {
    ensure_daemon_stopped_for_purge(paths).await?;
    #[cfg(unix)]
    if leamp_core::current_uid() == 0 {
        bail!("run `leamp data purge` as the account that owns the data, not as root");
    }
    if CaPaths::new(paths).cert.is_file() {
        println!("Run `leamp ca remove` before purging to revoke HTTPS trust.");
    }
    let targets = [
        ("configuration", paths.config.clone()),
        ("data", paths.data.clone()),
        ("state", paths.state.clone()),
        ("runtime", paths.runtime.clone()),
    ];
    #[cfg(unix)]
    let current_uid = leamp_core::current_uid();
    let mut existing = Vec::new();
    for (label, path) in targets {
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("cannot inspect {}", path.display()));
            }
        };
        if metadata.file_type().is_symlink() {
            bail!(
                "refusing to purge {} because it is a symbolic link",
                path.display()
            );
        }
        if !metadata.is_dir() {
            bail!(
                "refusing to purge {} because it is not a directory",
                path.display()
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            if metadata.uid() != current_uid {
                bail!(
                    "refusing to purge {} because it is owned by uid {}, not by the current user",
                    path.display(),
                    metadata.uid()
                );
            }
        }
        let size = directory_size(&path);
        existing.push((label, path, size));
    }
    if existing.is_empty() {
        println!("No LEAMP data found for this account.");
        return Ok(());
    }
    if !dry_run && !leamp_core::shutdown_completed_cleanly(paths) {
        bail!(
            "LEAMP did not record a clean shutdown; refusing to purge data while services could still be running. Run `leamp shutdown` before purging."
        );
    }
    println!("LEAMP data for this account:");
    for (label, path, size) in &existing {
        println!("  {label:14} {:>10}  {}", human_size(*size), path.display());
    }
    if dry_run {
        println!("Dry run. No files deleted.");
        return Ok(());
    }
    if !yes {
        if !std::io::stdin().is_terminal() {
            bail!("refusing to purge without --yes (standard input is not a terminal)");
        }
        print!("Type 'purge' to delete these directories permanently: ");
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        if answer.trim() != "purge" {
            bail!("purge cancelled");
        }
    }
    for (label, path, _) in &existing {
        std::fs::remove_dir_all(path)
            .with_context(|| format!("cannot remove {label} directory {}", path.display()))?;
        println!("Removed {label}: {}", path.display());
    }
    println!("LEAMP data deleted for this account.");
    Ok(())
}

fn directory_size(path: &std::path::Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.file_type().is_symlink() {
        return 0;
    }
    if metadata.is_file() {
        return metadata.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| directory_size(&entry.path()))
        .sum()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "human-readable sizes do not need exact integer precision"
)]
fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn install_ca(paths: &Paths) -> Result<()> {
    let ca = CaPaths::new(paths);
    ca.ensure_ca()?;
    #[cfg(windows)]
    leamp_core::platform::install_current_user_ca(&ca.cert)?;
    #[cfg(not(windows))]
    run_helper("install-ca", &std::fs::read(&ca.cert)?)?;
    leamp_core::platform::install_browser_ca(&ca.cert)?;
    println!("{}", copy::HTTPS_TRUSTED);
    Ok(())
}

fn archive_certificate_material(paths: &Paths) -> Result<PathBuf> {
    let directory = paths.data.join("certs");
    if !directory.exists() {
        return Ok(directory);
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis());
    let mut archive = paths.data.join(format!("certs.invalid-{stamp}"));
    if archive.exists() {
        archive = paths
            .data
            .join(format!("certs.invalid-{stamp}-{}", std::process::id()));
    }
    std::fs::rename(&directory, &archive)?;
    Ok(archive)
}

async fn repair_ca(paths: &Paths) -> Result<()> {
    match tokio::time::timeout(
        Duration::from_secs(2),
        leamp_core::send_request(paths, Request::Status),
    )
    .await
    {
        Ok(Ok(_)) => {
            bail!("LEAMP is running. Run `leamp shutdown` before repairing the HTTPS certificate.")
        }
        Ok(Err(_)) => {}
        Err(_) => {
            bail!(
                "LEAMP did not answer the status check. Stop it before repairing the HTTPS certificate."
            )
        }
    }
    let ca = CaPaths::new(paths);
    match ca.ca_pair_state()? {
        Some(true) => {
            bail!(
                "The LEAMP HTTPS certificate is already valid. Run `leamp ca install` to trust it."
            )
        }
        None => {
            bail!("No LEAMP HTTPS certificate found. Run `leamp setup` or `leamp ca install`.")
        }
        Some(false) => {}
    }
    if ca.cert.is_file() {
        remove_ca(paths).context(
            "cannot revoke the broken certificate before repairing it; certificate files were preserved",
        )?;
    } else {
        leamp_core::platform::remove_browser_ca()?;
    }
    let archived = archive_certificate_material(paths)?;
    let ca = CaPaths::new(paths);
    ca.ensure_ca()?;
    install_ca(paths)
        .context("the CA was regenerated but trust installation failed; run `leamp ca install`")?;
    println!(
        "Previous certificate material archived at {}",
        archived.display()
    );
    Ok(())
}

fn remove_ca(paths: &Paths) -> Result<()> {
    let ca = CaPaths::new(paths);
    if !ca.cert.is_file() {
        bail!("No LEAMP HTTPS certificate found for this account.");
    }
    leamp_core::platform::remove_browser_ca()?;
    #[cfg(windows)]
    leamp_core::platform::remove_current_user_ca(&ca.cert)?;
    #[cfg(not(windows))]
    run_helper("remove-ca", &std::fs::read(&ca.cert)?)?;
    println!("{}", copy::HTTPS_TRUST_REMOVED);
    Ok(())
}

async fn sync_hosts(paths: &Paths) -> Result<()> {
    // Serialize the whole snapshot-and-write sequence with other CLI/MCP
    // processes; otherwise an older project list can overwrite a newer block.
    let _lock = HostsSyncLock::acquire(paths)?;
    let projects = match send_request(paths, Request::ProjectList).await? {
        Response::Projects(items) => items,
        Response::Error { code, message } => bail!("{code}: {message}"),
        _ => bail!(copy::UNEXPECTED_RESPONSE),
    };
    let names: Vec<_> = projects
        .into_iter()
        .flat_map(|item| {
            item.project
                .domains()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    let address = match send_request(paths, Request::Status).await? {
        Response::Status(status) => status
            .gateway_bind_address
            .unwrap_or(leamp_core::hosts::DEFAULT_GATEWAY_ADDRESS),
        Response::Error { code, message } => bail!("{code}: {message}"),
        _ => bail!(copy::UNEXPECTED_RESPONSE),
    };
    let request = HostsSync {
        address,
        domains: names,
    };
    run_helper("sync-hosts", &serde_json::to_vec(&request)?)?;
    println!("{}", copy::domains_synced(request.domains.len(), address));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use leamp_core::Project;

    #[test]
    fn human_size_uses_binary_units() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KiB");
        assert_eq!(human_size(1536), "1.5 KiB");
        assert_eq!(human_size(1024 * 1024), "1.0 MiB");
    }

    #[test]
    fn answered_status_extends_the_cli_startup_deadline() {
        let mut deadline = tokio::time::Instant::now();
        note_daemon_reply(&mut deadline);
        assert!(deadline > tokio::time::Instant::now());
    }

    #[test]
    fn start_is_idempotent_when_the_daemon_is_ready() {
        assert_eq!(
            start_action(DaemonProbe::Ready, false),
            StartAction::AlreadyRunning
        );
        assert_eq!(
            start_action(DaemonProbe::Restoring, false),
            StartAction::WaitForReady
        );
        assert_eq!(
            start_action(DaemonProbe::Stopping, false),
            StartAction::WaitForStopping
        );
        assert_eq!(
            start_action(DaemonProbe::Unreachable, false),
            StartAction::StartService
        );
        assert_eq!(
            start_action(DaemonProbe::Unresponsive, false),
            StartAction::Report
        );
        assert_eq!(
            start_action(DaemonProbe::Unknown, false),
            StartAction::Report
        );
        assert_eq!(
            start_action(DaemonProbe::Ready, true),
            StartAction::StartService
        );
        assert!(matches!(
            Cli::try_parse_from(["leamp", "start"]).unwrap().command,
            CommandKind::Start { restart: false }
        ));
        assert!(matches!(
            Cli::try_parse_from(["leamp", "start", "--restart"])
                .unwrap()
                .command,
            CommandKind::Start { restart: true }
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn data_purge_refuses_when_daemon_state_is_unknown() {
        use std::fs;
        let root = std::path::PathBuf::from("/tmp").join(format!(
            "lp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = Paths {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime: root.join("runtime"),
        };
        paths.create().unwrap();
        fs::write(paths.config.join("keep"), "preserve").unwrap();
        let listener = tokio::net::UnixListener::bind(paths.socket()).unwrap();
        let server = tokio::spawn(async move {
            use tokio::io::AsyncReadExt as _;
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0; 64];
                let _ = stream.read(&mut buffer).await;
            }
        });
        let error = data_purge(&paths, false, true)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("state is unknown"), "{error}");
        server.await.unwrap();
        assert_eq!(
            fs::read_to_string(paths.config.join("keep")).unwrap(),
            "preserve"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn data_purge_succeeds_without_data_even_without_shutdown_marker() {
        let root = std::path::PathBuf::from("/tmp").join(format!(
            "le-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = Paths {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime: root.join("runtime"),
        };
        data_purge(&paths, true, true).await.unwrap();
        assert!(!root.exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn data_purge_requires_clean_shutdown_marker_and_accepts_marked_state() {
        use std::fs;
        let root = std::path::PathBuf::from("/tmp").join(format!(
            "lc-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = Paths {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime: root.join("runtime"),
        };
        paths.create().unwrap();
        fs::write(paths.config.join("keep"), "preserve").unwrap();
        let error = data_purge(&paths, false, true)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("clean shutdown"), "{error}");
        assert_eq!(
            fs::read_to_string(paths.config.join("keep")).unwrap(),
            "preserve"
        );
        leamp_core::mark_shutdown_clean(&paths).unwrap();
        data_purge(&paths, false, true).await.unwrap();
        assert!(!paths.config.exists());
        assert!(!paths.data.exists());
        assert!(!paths.state.exists());
        assert!(!paths.runtime.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn status_phase_distinguishes_stopping_from_restoring() {
        let mut status = leamp_core::Status {
            daemon_running: true,
            ready: false,
            phase: Some(DaemonPhase::Stopping),
            gateway_running: false,
            gateway_bind_address: None,
            gateway_https_port: None,
            project_count: 0,
            active_projects: 0,
            projects_needing_recovery: Vec::new(),
            restore_failures: std::collections::BTreeMap::default(),
        };
        assert_eq!(classify_status(&status), DaemonProbe::Stopping);
        status.phase = Some(DaemonPhase::Stopped);
        assert_eq!(classify_status(&status), DaemonProbe::Stopping);
        status.phase = Some(DaemonPhase::Restoring);
        assert_eq!(classify_status(&status), DaemonProbe::Restoring);
        status.phase = None;
        assert_eq!(classify_status(&status), DaemonProbe::Restoring);
        status.phase = Some(DaemonPhase::Serving);
        status.ready = true;
        assert_eq!(classify_status(&status), DaemonProbe::Ready);
    }

    fn sample_project() -> (Project, PathBuf) {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("leamp-cli-update-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(path.join("public")).unwrap();
        let project = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("cli-update".into()),
                hostname: Some("cli-update.test".into()),
                additional_domains: Some(vec!["alias.cli-update.test".into()]),
                web_port: Some(9_123),
                database_port: Some(33_123),
                document_root: Some(PathBuf::from("public")),
                profile: Some(Profile::Laravel),
                web_server: Some(WebServer::Apache),
                php: Some("8.4".into()),
                composer: Some("2".into()),
                node: Some("22".into()),
                database: Some(Database::Mariadb),
                cache: Some(Cache::Redis),
                supervisor: SupervisorConfig {
                    enabled: true,
                    command: vec!["@php".into(), "artisan".into(), "queue:work".into()],
                },
                cron: vec![leamp_core::CronEntry {
                    enabled: true,
                    schedule: "*/5 * * * *".into(),
                    command: vec!["@php".into(), "artisan".into(), "schedule:run".into()],
                }],
                cron_preset: false,
                clear_cron: false,
                mail: true,
                php_settings: None,
                xdebug_enabled: None,
                autostart: true,
            },
            &leamp_core::GlobalConfig::default(),
        )
        .unwrap();
        (project, path)
    }

    #[test]
    fn update_merges_unset_flags_with_existing_project() {
        let (mut existing, path) = sample_project();
        existing.enabled = false;
        existing
            .environment
            .insert("APP_ENV".into(), "local".into());
        existing.cron.push(leamp_core::CronEntry {
            enabled: false,
            schedule: "0 3 * * *".into(),
            command: vec!["@php".into(), "artisan".into(), "queue:prune".into()],
        });
        let input = update_input(
            &existing,
            UpdateOptions {
                php: Some("8.3".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let updated =
            Project::from_update(&existing, input, &leamp_core::GlobalConfig::default()).unwrap();
        assert_eq!(updated.id, existing.id);
        assert_eq!(updated.name, existing.name);
        assert_eq!(updated.path, existing.path);
        assert_eq!(updated.hostname, existing.hostname);
        assert_eq!(updated.web_port, existing.web_port);
        assert_eq!(updated.database_port, existing.database_port);
        assert_eq!(updated.document_root, existing.document_root);
        assert_eq!(updated.profile, existing.profile);
        assert_eq!(updated.web_server, existing.web_server);
        assert_eq!(updated.composer, existing.composer);
        assert_eq!(updated.node, existing.node);
        assert_eq!(updated.database, existing.database);
        assert_eq!(updated.cache, existing.cache);
        assert_eq!(updated.supervisor, existing.supervisor);
        assert_eq!(updated.mail, existing.mail);
        assert_eq!(updated.autostart, existing.autostart);
        assert_eq!(updated.enabled, existing.enabled);
        assert_eq!(updated.environment, existing.environment);
        assert_eq!(updated.created_at, existing.created_at);
        assert_eq!(updated.php, "8.3");
        assert_eq!(updated.cron.len(), 2);
        assert_eq!(
            updated.cron.iter().filter(|entry| !entry.enabled).count(),
            1
        );
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn update_can_disable_services_and_clear_cron() {
        let (existing, path) = sample_project();
        let input = update_input(
            &existing,
            UpdateOptions {
                supervisor: SupervisorUpdate::Disable,
                cron: Some(Vec::new()),
                clear_cron: true,
                mail: Some(false),
                autostart: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        let updated =
            Project::from_update(&existing, input, &leamp_core::GlobalConfig::default()).unwrap();
        assert!(!updated.supervisor.enabled);
        assert_eq!(updated.cron, Vec::new());
        assert!(!updated.mail);
        assert!(!updated.autostart);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn update_enables_the_profile_worker_preset() {
        let (mut existing, path) = sample_project();
        existing.supervisor = SupervisorConfig::default();
        let input = update_input(
            &existing,
            UpdateOptions {
                supervisor: SupervisorUpdate::Enable,
                ..Default::default()
            },
        )
        .unwrap();
        let updated =
            Project::from_update(&existing, input, &leamp_core::GlobalConfig::default()).unwrap();
        assert!(updated.supervisor.enabled);
        assert_eq!(
            updated.supervisor.command,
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
    fn update_flags_are_tri_state() {
        let cli = Cli::try_parse_from([
            "leamp",
            "project",
            "update",
            "app",
            "--no-mail",
            "--no-autostart",
            "--no-supervisor",
            "--clear-cron",
        ])
        .unwrap();
        match cli.command {
            CommandKind::Project {
                command:
                    ProjectCommand::Update {
                        no_mail,
                        no_autostart,
                        no_supervisor,
                        clear_cron,
                        ..
                    },
            } => {
                assert!(no_mail);
                assert!(no_autostart);
                assert!(no_supervisor);
                assert!(clear_cron);
            }
            _ => panic!("expected project update"),
        }
        assert!(
            Cli::try_parse_from(["leamp", "project", "update", "app", "--mail", "--no-mail"])
                .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "leamp",
                "project",
                "update",
                "app",
                "--cron-preset",
                "--clear-cron"
            ])
            .is_err()
        );
    }

    #[test]
    fn ca_repair_archives_invalid_material_and_creates_new_ca() {
        let base = std::env::temp_dir().join(format!("leamp-ca-repair-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let certs = paths.data.join("certs");
        std::fs::write(certs.join("leamp-ca.crt"), b"broken certificate").unwrap();
        std::fs::write(certs.join("leamp-ca.key"), b"broken key").unwrap();
        let archive = archive_certificate_material(&paths).unwrap();
        assert!(archive.is_dir());
        assert_eq!(
            std::fs::read(archive.join("leamp-ca.crt")).unwrap(),
            b"broken certificate"
        );
        assert_eq!(
            std::fs::read(archive.join("leamp-ca.key")).unwrap(),
            b"broken key"
        );
        let ca = CaPaths::new(&paths);
        ca.ensure_ca().unwrap();
        assert!(ca.ca_pair_is_valid());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn setup_installs_shell_integration_unless_disabled() {
        let cli = Cli::try_parse_from(["leamp", "setup"]).unwrap();
        assert!(matches!(
            cli.command,
            CommandKind::Setup {
                no_shell_integration: false
            }
        ));
        let cli = Cli::try_parse_from(["leamp", "setup", "--no-shell-integration"]).unwrap();
        assert!(matches!(
            cli.command,
            CommandKind::Setup {
                no_shell_integration: true
            }
        ));
        let cli = Cli::try_parse_from(["leamp", "integration", "status", "--json"]).unwrap();
        assert!(matches!(
            cli.command,
            CommandKind::Integration {
                command: IntegrationCommand::Status { json: true }
            }
        ));
    }

    #[test]
    fn directory_size_ignores_symlinks() {
        let root = std::env::temp_dir().join(format!("leamp-cli-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("a"), b"1234").unwrap();
        std::fs::write(root.join("nested/b"), b"12").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("a"), root.join("link")).unwrap();
        assert_eq!(directory_size(&root), 6);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn shims_are_only_detected_for_known_tools() {
        assert_eq!(
            shim_tool_name(Some(OsString::from("/home/dev/.local/share/bin/php"))),
            Some("php".to_owned())
        );
        assert_eq!(
            shim_tool_name(Some(OsString::from("/opt/leamp/bin/composer.exe"))),
            Some("composer".to_owned())
        );
        assert_eq!(shim_tool_name(Some(OsString::from("/usr/bin/leamp"))), None);
        assert_eq!(shim_tool_name(None), None);
    }

    #[test]
    fn user_path_edits_are_idempotent() {
        let current = r"C:\Windows;C:\Tools";
        let entry = r"C:\Users\dev\AppData\Local\LEAMP\bin";
        let added = add_path_entry(current, entry);
        assert_eq!(added, format!("{entry};{current}"));
        assert_eq!(add_path_entry(&added, entry), added);
        assert_eq!(remove_path_entry(&added, entry), current);
        assert_eq!(
            remove_path_entry(current, &entry.to_ascii_uppercase()),
            current
        );
        assert_eq!(add_path_entry("", entry), entry);
        assert_eq!(remove_path_entry(entry, entry), "");
    }

    #[test]
    fn registry_query_values_are_read_back() {
        let query = "HKEY_CURRENT_USER\\Environment\r\n    PATH    REG_EXPAND_SZ    C:\\Windows;C:\\Tools\r\n\r\n";
        assert_eq!(
            parse_reg_value(query).as_deref(),
            Some(r"C:\Windows;C:\Tools")
        );
        let plain = "    Path    REG_SZ    C:\\Only\r\n";
        assert_eq!(parse_reg_value(plain).as_deref(), Some(r"C:\Only"));
        assert_eq!(parse_reg_value("    TEMP    REG_SZ    C:\\Temp\r\n"), None);
        assert_eq!(parse_reg_value("PATH"), None);
    }

    #[cfg(unix)]
    #[test]
    fn managed_shell_block_is_replaced_in_place() {
        let block = "# BEGIN LEAMP SHELL\nleamp_bin=\"/opt/leamp/bin\"\n# END LEAMP SHELL\n";
        let original = "export EDITOR=vim\n";
        let updated = format!("{original}{block}");
        assert!(has_managed_block(&updated));
        assert_eq!(strip_managed_block(&updated), original);
        assert_eq!(strip_managed_block(original), original);
        assert!(!has_managed_block(
            "# END LEAMP SHELL\n# BEGIN LEAMP SHELL\n"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn legacy_shell_blocks_are_removed() {
        let original = "export EDITOR=vim\n";
        for (begin, end) in [
            ("# BEGIN LOCAL WEB SHELL", "# END LOCAL WEB SHELL"),
            ("# BEGIN LOCALWEB SHELL", "# END LOCALWEB SHELL"),
        ] {
            let block = format!("{begin}\nlocalweb_bin=\"/opt/localweb/bin\"\n{end}\n");
            let updated = format!("{original}{block}");
            assert!(has_managed_block(&updated));
            assert_eq!(strip_managed_block(&updated), original);
        }
    }

    #[cfg(unix)]
    #[test]
    fn shell_blocks_quote_the_shim_directory() {
        let posix = shell_block(Path::new("/home/$user/LEAMP bin"), false);
        assert!(posix.contains(r#"leamp_bin="/home/\$user/LEAMP bin""#));
        assert!(posix.starts_with(SHELL_BLOCK_BEGIN));
        assert!(posix.ends_with(&format!("{SHELL_BLOCK_END}\n")));
        let fish = shell_block(Path::new("/home/dev/.local/share/leamp/bin"), true);
        assert!(fish.contains("set -gx PATH $leamp_bin $PATH"));
        assert!(fish.contains("/home/dev/.local/share/leamp/bin"));
    }

    #[test]
    fn system_candidates_cover_platform_executables() {
        let candidates = tool_candidates("php");
        if cfg!(windows) {
            assert_eq!(
                candidates,
                vec![
                    "php.exe".to_owned(),
                    "php.cmd".to_owned(),
                    "php.bat".to_owned()
                ]
            );
        } else {
            assert_eq!(candidates, vec!["php".to_owned()]);
        }
    }

    #[test]
    fn new_project_options_parse_additional_domains_php_settings_and_xdebug() {
        let cli = Cli::try_parse_from([
            "leamp",
            "project",
            "add",
            "/tmp/site",
            "--additional-domain",
            "www.site.test",
            "--additional-domain",
            "shop.site.test",
            "--memory-limit",
            "1G",
            "--upload-max-filesize",
            "128M",
            "--post-max-size",
            "256M",
            "--max-execution-time",
            "120",
            "--no-display-errors",
            "--no-xdebug",
        ])
        .unwrap();
        match cli.command {
            CommandKind::Project {
                command:
                    ProjectCommand::Add {
                        additional_domains,
                        memory_limit,
                        upload_max_filesize,
                        post_max_size,
                        max_execution_time,
                        no_display_errors,
                        no_xdebug,
                        ..
                    },
            } => {
                assert_eq!(additional_domains, ["www.site.test", "shop.site.test"]);
                assert_eq!(memory_limit.as_deref(), Some("1G"));
                assert_eq!(upload_max_filesize.as_deref(), Some("128M"));
                assert_eq!(post_max_size.as_deref(), Some("256M"));
                assert_eq!(max_execution_time, Some(120));
                assert!(no_display_errors);
                assert!(no_xdebug);
            }
            _ => panic!("expected project add"),
        }
        let cli = Cli::try_parse_from([
            "leamp",
            "project",
            "update",
            "site",
            "--additional-domain",
            "alias.site.test",
            "--memory-limit",
            "256M",
            "--display-errors",
            "--xdebug",
        ])
        .unwrap();
        match cli.command {
            CommandKind::Project {
                command:
                    ProjectCommand::Update {
                        additional_domains,
                        memory_limit,
                        display_errors,
                        xdebug,
                        ..
                    },
            } => {
                assert_eq!(additional_domains, ["alias.site.test"]);
                assert_eq!(memory_limit.as_deref(), Some("256M"));
                assert!(display_errors);
                assert!(xdebug);
            }
            _ => panic!("expected project update"),
        }
        assert!(
            Cli::try_parse_from([
                "leamp",
                "project",
                "update",
                "site",
                "--additional-domain",
                "a.test",
                "--clear-additional-domains",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "leamp",
                "project",
                "update",
                "site",
                "--display-errors",
                "--no-display-errors",
            ])
            .is_err()
        );
    }

    #[test]
    fn project_folder_commands_parse() {
        let cli = Cli::try_parse_from([
            "leamp",
            "project",
            "folder",
            "create",
            "Work",
            "--project",
            "alpha",
            "--project",
            "beta",
            "--json",
        ])
        .unwrap();
        match cli.command {
            CommandKind::Project {
                command:
                    ProjectCommand::Folder {
                        command:
                            FolderCommand::Create {
                                name,
                                projects,
                                json,
                            },
                    },
            } => {
                assert_eq!(name, "Work");
                assert_eq!(projects, ["alpha", "beta"]);
                assert!(json);
            }
            _ => panic!("expected project folder create"),
        }
        for args in [
            &["leamp", "project", "folder", "list"][..],
            &["leamp", "project", "folder", "rename", "Work", "Projects"],
            &["leamp", "project", "folder", "delete", "Work"],
            &["leamp", "project", "folder", "assign", "alpha", "Work"],
            &["leamp", "project", "folder", "unassign", "alpha"],
        ] {
            assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
        }
    }

    fn folder_fixture_project(paths: &Paths, base: &Path, name: &str) -> Project {
        let source = base.join(name);
        std::fs::create_dir_all(source.join("public")).unwrap();
        let input: NewProject = serde_json::from_value(serde_json::json!({
            "path": source,
            "name": name,
            "hostname": format!("{name}.test"),
            "autostart": false,
        }))
        .unwrap();
        let project = Project::from_new(input, &leamp_core::GlobalConfig::default()).unwrap();
        leamp_core::projects::save(paths, &project).unwrap();
        project
    }

    #[test]
    fn project_folder_commands_manage_local_folders_without_daemon() {
        let base = std::env::temp_dir().join(format!(
            "leamp-cli-folders-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let alpha = folder_fixture_project(&paths, &base, "alpha");
        let beta = folder_fixture_project(&paths, &base, "beta");

        folder_command(
            &paths,
            FolderCommand::Create {
                name: " Work ".into(),
                projects: vec!["alpha".into()],
                json: true,
            },
        )
        .unwrap();
        let folders = ProjectFolders::load(&paths).unwrap();
        assert_eq!(folders.folders.len(), 1);
        assert_eq!(folders.folders[0].name, "Work");
        assert_eq!(folders.folders[0].projects, vec![alpha.id]);

        assert!(
            folder_command(
                &paths,
                FolderCommand::Create {
                    name: "work".into(),
                    projects: Vec::new(),
                    json: false,
                },
            )
            .is_err()
        );
        folder_command(
            &paths,
            FolderCommand::Rename {
                folder: "Work".into(),
                name: "Projects".into(),
                json: false,
            },
        )
        .unwrap();
        folder_command(
            &paths,
            FolderCommand::Assign {
                project: "beta".into(),
                folder: "Projects".into(),
                json: false,
            },
        )
        .unwrap();
        let folders = ProjectFolders::load(&paths).unwrap();
        assert_eq!(folders.folders[0].name, "Projects");
        assert_eq!(folders.folders[0].projects.len(), 2);
        assert!(folders.folders[0].projects.contains(&alpha.id));
        assert!(folders.folders[0].projects.contains(&beta.id));

        folder_command(
            &paths,
            FolderCommand::Unassign {
                project: "alpha".into(),
                json: true,
            },
        )
        .unwrap();
        let folders = ProjectFolders::load(&paths).unwrap();
        assert_eq!(folders.folders[0].projects, vec![beta.id]);

        folder_command(&paths, FolderCommand::List { json: false }).unwrap();
        folder_command(
            &paths,
            FolderCommand::Delete {
                folder: "Projects".into(),
                json: false,
            },
        )
        .unwrap();
        assert_eq!(ProjectFolders::load(&paths).unwrap().folders.len(), 0);
        assert_eq!(leamp_core::projects::load(&paths).unwrap().len(), 2);
        let error = folder_command(
            &paths,
            FolderCommand::Assign {
                project: "missing".into(),
                folder: "Projects".into(),
                json: false,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("Project not found"), "{error}");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn xdebug_cms_logs_commands_parse() {
        for (args, expected) in [
            (
                ["leamp", "xdebug", "on", "site"],
                leamp_core::XdebugAction::On,
            ),
            (
                ["leamp", "xdebug", "off", "site"],
                leamp_core::XdebugAction::Off,
            ),
            (
                ["leamp", "xdebug", "toggle", "site"],
                leamp_core::XdebugAction::Toggle,
            ),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            let CommandKind::Xdebug { command } = cli.command else {
                panic!("expected xdebug command");
            };
            let action = match command {
                XdebugCommand::On { .. } => leamp_core::XdebugAction::On,
                XdebugCommand::Off { .. } => leamp_core::XdebugAction::Off,
                XdebugCommand::Toggle { .. } => leamp_core::XdebugAction::Toggle,
                XdebugCommand::Status { .. } => panic!("unexpected status"),
            };
            assert_eq!(action, expected);
        }
        assert!(matches!(
            Cli::try_parse_from(["leamp", "xdebug", "status", "site", "--json"])
                .unwrap()
                .command,
            CommandKind::Xdebug {
                command: XdebugCommand::Status { json: true, .. }
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["leamp", "cms", "connection", "site", "preview", "--json"])
                .unwrap()
                .command,
            CommandKind::Cms {
                command: CmsCommand::Connection {
                    action: CmsAction::Preview,
                    json: true,
                    ..
                }
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["leamp", "cms", "connection", "site", "rollback", "--yes"])
                .unwrap()
                .command,
            CommandKind::Cms {
                command: CmsCommand::Connection {
                    action: CmsAction::Rollback,
                    yes: true,
                    ..
                }
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["leamp", "logs", "--lines", "50", "--json"])
                .unwrap()
                .command,
            CommandKind::Logs {
                file: None,
                lines: 50,
                json: true
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["leamp", "logs", "xdebug/site/trace.xt", "--lines", "10"])
                .unwrap()
                .command,
            CommandKind::Logs {
                file: Some(_),
                lines: 10,
                json: false
            }
        ));
    }
}
