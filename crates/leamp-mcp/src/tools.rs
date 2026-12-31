//! Tool catalogue for the MCP server.
//!
//! [`definitions`] advertises every tool with a JSON schema; [`call`]
//! dispatches a tool invocation to the daemon protocol or to the privileged
//! helper, mirroring what the desktop application and the `leamp` CLI do.

use leamp_core::{
    Cache, Database, ExecutionSpec, GlobalConfig, LeampError, NewProject, Paths, PhpSettings,
    PhpSettingsUpdate, Profile, Project, ProjectFolders, Request, Response, ShellIntegrationStatus,
    SupervisorConfig, SupervisorUpdate, UpdateOptions, Uuid, WebServer, XdebugAction, copy,
    daemon_endpoint_absent,
    database::SnapshotSelector,
    hosts::{HostsSync, HostsSyncLock},
    parse_cron_line, send_request, update_input, validate_php_version,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{ffi::OsString, path::PathBuf, time::Duration};
use tokio::{process::Command, time::timeout};

/// How long one daemon request may take before the tool reports a timeout.
const DAEMON_TIMEOUT: Duration = Duration::from_secs(120);
/// Reply budget for dumps, restores, exports, and imports. Large databases
/// can legitimately take hours; the daemon enforces its own engine timeout.
const DAEMON_DATABASE_TIMEOUT: Duration = Duration::from_hours(6);
/// How long daemon startup waits without any status reply before failing.
/// A daemon that answers `ready = false` is still restoring and keeps this
/// deadline moving.
const STARTUP_SILENCE_TIMEOUT: Duration = Duration::from_secs(30);
/// Default wall-clock limit for CLI-backed maintenance actions.
const ACTION_TIMEOUT: Duration = Duration::from_secs(300);
/// Default wall-clock limit for `leamp_project_exec`.
const EXEC_TIMEOUT_DEFAULT: u64 = 300;
/// Hard cap for the `timeout_seconds` argument of `leamp_project_exec`.
const EXEC_TIMEOUT_MAX: u64 = 3600;
/// Bytes of stdout and stderr each `leamp_project_exec` call returns.
const OUTPUT_CAP: usize = 200_000;
/// Hard cap for the `lines` argument of `leamp_logs`.
const LOG_LINES_MAX: u64 = 2000;

/// Returns every tool with its JSON schema, in stable order.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one declarative schema block per tool is the clearest form"
)]
pub(crate) fn definitions() -> Value {
    let name_property = json!({
        "type": "string",
        "description": "Project name as reported by leamp_projects_list",
    });
    let folder_property = json!({
        "type": "string",
        "description": "Folder name or id as reported by leamp_project_folders_list",
    });
    json!([
        {
            "name": "leamp_status",
            "description": "Show LEAMP, HTTPS gateway and project status. When LEAMP is offline, reports setup_complete and the next step.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_setup",
            "description": "Create or repair LEAMP directories, configuration, certificate, service units and shell integration. Domain sync and path registration may ask for administrator approval.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "shell_integration": {
                        "type": "boolean",
                        "description": "Install or repair shell integration. Default: true",
                    },
                },
            },
        },
        {
            "name": "leamp_settings",
            "description": "Read the global LEAMP settings without creating or changing config.toml. Reports defaults when the file is absent and fails when an existing file is invalid.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_daemon_start",
            "description": "Start or restart LEAMP and wait until it is ready. Fails after 30 seconds without a daemon reply; a restoring daemon that keeps answering status keeps the wait alive.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_daemon_shutdown",
            "description": "Stop LEAMP and all running projects. Requires confirm: true because every managed service stops.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge that LEAMP and all projects stop",
                    },
                },
                "required": ["confirm"],
            },
        },
        {
            "name": "leamp_doctor",
            "description": "Check the local setup and suggest fixes.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_runtime_list",
            "description": "List runtimes and their availability.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_projects_list",
            "description": "List projects with settings, URLs and running state.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_project_info",
            "description": "Show a project's settings, URLs and running state.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": name_property },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_project_add",
            "description": "Add an existing folder with detected or default settings. Assign local HTTP and any required database port, then sync its domain. HTTPS needs the gateway. Domain sync may ask for administrator approval.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute project folder path; a leading ~/ expands to your home folder",
                    },
                    "name": {
                        "type": "string",
                        "description": "Project name; defaults to the folder name",
                    },
                    "hostname": {
                        "type": "string",
                        "description": "Local domain for HTTPS. Default: <name>.<domain suffix>",
                    },
                    "additional_domains": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Additional local domains served by the same project and certificate",
                    },
                    "web_port": {
                        "type": "integer",
                        "minimum": 1024,
                        "maximum": 65535,
                        "description": "Local HTTP port. Auto-assigned from 18000-18999 if omitted",
                    },
                    "database_port": {
                        "type": "integer",
                        "minimum": 1024,
                        "maximum": 65535,
                        "description": "Local database proxy port. Auto-assigned from 19000-19999 if omitted",
                    },
                    "document_root": {
                        "type": "string",
                        "description": "Document root relative to the project. Auto-detected if omitted",
                    },
                    "profile": {
                        "type": "string",
                        "enum": ["genericphp", "laravel", "symfony", "drupal", "wordpress", "processwire"],
                        "description": "Application profile. Auto-detected if omitted",
                    },
                    "web": {
                        "type": "string",
                        "enum": ["nginx", "apache"],
                        "description": "Web server. Uses the configured default if omitted",
                    },
                    "php": {
                        "type": "string",
                        "enum": ["8.0", "8.1", "8.2", "8.3", "8.4", "8.5"],
                        "description": "PHP version for CLI and FPM",
                    },
                    "node": {
                        "type": "string",
                        "enum": ["20", "22", "24"],
                        "description": "Node.js major version for project commands",
                    },
                    "composer": {
                        "type": "string",
                        "enum": ["2"],
                        "description": "Composer major version",
                    },
                    "database": {
                        "type": "string",
                        "enum": ["none", "mariadb", "mysql", "postgres", "sqlite"],
                        "description": "Database engine",
                    },
                    "cache": {
                        "type": "string",
                        "enum": ["none", "redis"],
                        "description": "Cache service",
                    },
                    "supervisor": {
                        "type": "boolean",
                        "description": "Run the Laravel/Symfony worker preset or supervisor_command",
                    },
                    "supervisor_command": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Worker executable and literal arguments. @php uses project PHP",
                    },
                    "supervisor_args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Extra literal arguments for supervisor_command; requires supervisor_command",
                    },
                    "cron": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Scheduled tasks as strings like '*/5 * * * * @php artisan schedule:run'",
                    },
                    "cron_preset": {
                        "type": "boolean",
                        "description": "Use the app preset when cron is empty",
                    },
                    "mail": {
                        "type": "boolean",
                        "description": "Capture test email with Mailpit",
                    },
                    "autostart": {
                        "type": "boolean",
                        "description": "Start the project when LEAMP starts",
                    },
                    "memory_limit": {
                        "type": "string",
                        "description": "PHP memory_limit, such as 512M or -1",
                    },
                    "upload_max_filesize": {
                        "type": "string",
                        "description": "Maximum PHP upload size, such as 64M",
                    },
                    "post_max_size": {
                        "type": "string",
                        "description": "Maximum PHP request body size, such as 64M",
                    },
                    "max_execution_time": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 86400,
                        "description": "Maximum PHP execution time in seconds",
                    },
                    "display_errors": {
                        "type": "boolean",
                        "description": "Display PHP errors in responses. Default: true",
                    },
                    "xdebug": {
                        "type": "boolean",
                        "description": "Enable Xdebug for this project. Default: true",
                    },
                    "sync_hosts": {
                        "type": "boolean",
                        "description": "Sync domains after adding. Default: true",
                    },
                },
                "required": ["path"],
            },
        },
        {
            "name": "leamp_project_remove",
            "description": "Stop and remove a project from LEAMP, then sync domains. Keep source files and databases. Requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "sync_hosts": {
                        "type": "boolean",
                        "description": "Sync domains after removal. Default: true",
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge removing the project configuration",
                    },
                },
                "required": ["name", "confirm"],
            },
        },
        {
            "name": "leamp_project_update",
            "description": "Change a project's editable settings. Omitted fields keep their current values, and the project identity, ports and environment are preserved. Database ports follow the selected engine, profile worker presets migrate when the profile changes, custom workers are preserved, and clearing cron removes disabled entries too. Requires at least one change.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "additional_domains": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Replacement additional local domains; an empty array removes them",
                    },
                    "document_root": {
                        "type": "string",
                        "description": "New document root relative to the project",
                    },
                    "profile": {
                        "type": "string",
                        "enum": ["genericphp", "laravel", "symfony", "drupal", "wordpress", "processwire"],
                        "description": "Application profile",
                    },
                    "web": {
                        "type": "string",
                        "enum": ["nginx", "apache"],
                        "description": "Web server",
                    },
                    "php": {
                        "type": "string",
                        "enum": ["8.0", "8.1", "8.2", "8.3", "8.4", "8.5"],
                        "description": "PHP version for CLI and FPM",
                    },
                    "node": {
                        "type": "string",
                        "enum": ["20", "22", "24"],
                        "description": "Node.js major version for project commands",
                    },
                    "composer": {
                        "type": "string",
                        "enum": ["2"],
                        "description": "Composer major version",
                    },
                    "database": {
                        "type": "string",
                        "enum": ["none", "mariadb", "mysql", "postgres", "sqlite"],
                        "description": "Database engine",
                    },
                    "cache": {
                        "type": "string",
                        "enum": ["none", "redis"],
                        "description": "Cache service",
                    },
                    "supervisor": {
                        "type": "boolean",
                        "description": "true enables the profile worker preset; false disables the worker. Omit to keep the current worker",
                    },
                    "supervisor_command": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Replacement worker executable and literal arguments; implies enabling the worker",
                    },
                    "supervisor_args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Extra literal arguments for supervisor_command; requires supervisor_command",
                    },
                    "cron": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Replace enabled scheduled tasks with these lines; omitted keeps the current enabled tasks",
                    },
                    "cron_preset": {
                        "type": "boolean",
                        "description": "Use the profile preset when cron is omitted or empty"
                    },
                    "clear_cron": {
                        "type": "boolean",
                        "description": "Remove every scheduled task, including disabled ones"
                    },
                    "mail": {
                        "type": "boolean",
                        "description": "Capture test email with Mailpit"
                    },
                    "autostart": {
                        "type": "boolean",
                        "description": "Start the project when LEAMP starts"
                    },
                    "memory_limit": {
                        "type": "string",
                        "description": "PHP memory_limit, such as 512M or -1"
                    },
                    "upload_max_filesize": {
                        "type": "string",
                        "description": "Maximum PHP upload size, such as 64M"
                    },
                    "post_max_size": {
                        "type": "string",
                        "description": "Maximum PHP request body size, such as 64M"
                    },
                    "max_execution_time": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 86400,
                        "description": "Maximum PHP execution time in seconds"
                    },
                    "display_errors": {
                        "type": "boolean",
                        "description": "Display PHP errors in responses"
                    },
                    "xdebug": {
                        "type": "boolean",
                        "description": "Enable or disable Xdebug for this project"
                    },
                    "sync_hosts": {
                        "type": "boolean",
                        "description": "Sync domains after saving. Default: true"
                    },
                },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_project_start",
            "description": "Start the project's services. Return its local HTTP and available HTTPS URLs.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": name_property },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_project_stop",
            "description": "Stop the project. Keep its settings and data.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": name_property },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_project_restart",
            "description": "Restart the project.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": name_property },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_project_environment",
            "description": "Return database, cache and email settings for the app.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": name_property },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_project_exec",
            "description": "Run a project command and return its exit code and output. Use @php, @composer, @node, @npm or @npx for the selected runtime, e.g. [\"@php\", \"artisan\", \"test\"].",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "command": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Executable followed by literal arguments; @-tools resolve to the project runtime",
                    },
                    "timeout_seconds": {
                        "type": "integer",
                        "description": "Time limit in seconds. Default: 300; maximum: 3600",
                    },
                },
                "required": ["name", "command"],
            },
        },
        {
            "name": "leamp_project_folders_list",
            "description": "List one-level project folders and the projects assigned to them. Folders are local metadata and work while LEAMP is stopped.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_project_folder_create",
            "description": "Create a one-level project folder, optionally assigning existing projects to it and moving them from any previous folder. Folders are local metadata and work while LEAMP is stopped.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Folder name, up to 64 characters, without slashes",
                    },
                    "projects": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Project names to place in the new folder",
                    },
                },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_project_folder_update",
            "description": "Rename a project folder and/or replace its assigned projects. Omitted fields stay unchanged; an empty projects array clears the folder while keeping it. Projects move from any previous folder.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder": folder_property,
                    "name": {
                        "type": "string",
                        "description": "New folder name; omit to keep the current one",
                    },
                    "projects": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Replacement project names; omit to keep current assignments",
                    },
                },
                "required": ["folder"],
            },
        },
        {
            "name": "leamp_project_folder_delete",
            "description": "Delete a project folder without deleting or ungrouping its projects from LEAMP. Requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder": folder_property,
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge deleting the folder",
                    },
                },
                "required": ["folder", "confirm"],
            },
        },
        {
            "name": "leamp_project_folder_assign",
            "description": "Move a project into a project folder, removing it from any previous folder. Folders are local metadata and work while LEAMP is stopped.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": name_property,
                    "folder": folder_property,
                },
                "required": ["project", "folder"],
            },
        },
        {
            "name": "leamp_project_folder_unassign",
            "description": "Remove a project from its project folder without removing the project or the folder. Folders are local metadata and work while LEAMP is stopped.",
            "inputSchema": {
                "type": "object",
                "properties": { "project": name_property },
                "required": ["project"],
            },
        },
        {
            "name": "leamp_ca_status",
            "description": "Check HTTPS certificate files and trust status.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_ca_install",
            "description": "Trust LEAMP's HTTPS certificate. Requires administrator approval.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_ca_repair",
            "description": "Repair invalid or incomplete LEAMP HTTPS certificate files: revoke old trust, archive the broken material, create a new certificate authority and install it. Requires LEAMP to be stopped and administrator approval.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_ca_remove",
            "description": "Remove LEAMP's HTTPS certificate trust from the system and browser stores. Certificate files stay on disk. Requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge removing HTTPS certificate trust",
                    },
                },
                "required": ["confirm"],
            },
        },
        {
            "name": "leamp_hosts_sync",
            "description": "Sync project domains in the system hosts file. Requires administrator approval.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_login_autostart",
            "description": "Turn LEAMP login autostart on or off.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "enable": {
                        "type": "boolean",
                        "description": "true enables login autostart, false disables it",
                    },
                },
                "required": ["enable"],
            },
        },
        {
            "name": "leamp_shell_integration_status",
            "description": "Report whether the project tool shims and the shell startup file or user PATH entry are configured.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_shell_integration_install",
            "description": "Install or repair the LEAMP tool shims and the managed shell startup file or user PATH entry.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "leamp_shell_integration_remove",
            "description": "Remove the LEAMP tool shims and the managed shell startup file or user PATH entry. Requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge removing shell integration",
                    },
                },
                "required": ["confirm"],
            },
        },
        {
            "name": "leamp_database_snapshots",
            "description": "List a project's database-only snapshots, newest first. Snapshots never include project files, PHP settings, cache, or mail.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": name_property },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_database_snapshot_create",
            "description": "Create a database-only snapshot of a project's database. The optional name must be unique and use letters, digits, dots, underscores, or hyphens.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "snapshot_name": {
                        "type": "string",
                        "description": "Unique display name; a timestamped name is generated when omitted",
                    },
                },
                "required": ["name"],
            },
        },
        {
            "name": "leamp_database_snapshot_restore",
            "description": "Replace a project's database with a snapshot. Verifies the checksum and engine version, then optionally verifies the restored database. A safety snapshot is created first by default. Requires confirm: true because current data is replaced.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "snapshot": {
                        "type": "string",
                        "description": "Snapshot display name; omit with latest: true",
                    },
                    "latest": {
                        "type": "boolean",
                        "description": "Select the newest non-safety snapshot. Default: false",
                    },
                    "safety_snapshot": {
                        "type": "boolean",
                        "description": "Create a safety snapshot before restoring. Default: true",
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge that current database data is replaced",
                    },
                },
                "required": ["name", "confirm"],
            },
        },
        {
            "name": "leamp_database_snapshot_delete",
            "description": "Permanently delete one database snapshot. Requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "snapshot": {
                        "type": "string",
                        "description": "Snapshot display name or id",
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge the irreversible deletion",
                    },
                },
                "required": ["name", "snapshot", "confirm"],
            },
        },
        {
            "name": "leamp_database_snapshot_cleanup",
            "description": "Permanently delete every database snapshot of a project. Requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge the irreversible deletion",
                    },
                },
                "required": ["name", "confirm"],
            },
        },
        {
            "name": "leamp_database_export",
            "description": "Export a project database as SQL. The destination must end in .sql, .sql.gz, or .sql.zst; the extension chooses compression. Existing files are not replaced unless overwrite is true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "destination": {
                        "type": "string",
                        "description": "Absolute destination path ending in .sql, .sql.gz, or .sql.zst",
                    },
                    "overwrite": {
                        "type": "boolean",
                        "description": "Replace an existing destination file. Default: false",
                    },
                },
                "required": ["name", "destination"],
            },
        },
        {
            "name": "leamp_database_import",
            "description": "Import a SQL dump into a project database. The dump is confined to the project database and checked before anything changes. Existing objects are dropped unless no_drop is true, and a safety snapshot is created first by default. Requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": name_property,
                    "source": {
                        "type": "string",
                        "description": "Absolute source path ending in .sql, .sql.gz, or .sql.zst",
                    },
                    "no_drop": {
                        "type": "boolean",
                        "description": "Keep existing objects instead of dropping them first. Default: false",
                    },
                    "safety_snapshot": {
                        "type": "boolean",
                        "description": "Create a safety snapshot before importing. Default: true",
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to acknowledge that current database objects may be replaced",
                    },
                },
                "required": ["name", "source", "confirm"],
            },
        },
        {
            "name": "leamp_xdebug",
            "description": "Enable, disable, toggle, or inspect Xdebug for one project. Status includes effective mode, extension availability and diagnostics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": name_property,
                    "action": {
                        "type": "string",
                        "enum": ["on", "off", "toggle", "status"],
                        "description": "Xdebug action to perform",
                    },
                },
                "required": ["project", "action"],
            },
        },
        {
            "name": "leamp_cms_connection",
            "description": "Preview, apply, remove, or roll back the managed database connection block in a WordPress, Drupal, or ProcessWire configuration file. Applying saves a backup first; apply, remove and rollback require confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": name_property,
                    "action": {
                        "type": "string",
                        "enum": ["preview", "apply", "remove", "rollback"],
                        "description": "Connection block operation",
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "Required for apply, remove and rollback",
                    },
                },
                "required": ["project", "action"],
            },
        },
        {
            "name": "leamp_logs",
            "description": "List log files, or read the last lines of one file. File paths are relative to the LEAMP log directory.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": {
                        "type": "string",
                        "description": "Log path relative to the log directory, such as nginx-error.log or xdebug/<project>/trace.xt",
                    },
                    "lines": {
                        "type": "integer",
                        "description": "Lines from the end. Default: 200; maximum: 2000",
                    },
                },
            },
        },
        {
            "name": "leamp_data_purge",
            "description": "Permanently delete this account's LEAMP configuration, data, state and runtime directories. Refuses while LEAMP is running or after an unclean shutdown. Use dry_run: true to inspect what would be deleted without deleting anything; actual deletion requires confirm: true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dry_run": {
                        "type": "boolean",
                        "description": "List the directories and sizes that would be deleted without deleting anything. Default: false",
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true to permanently delete data when dry_run is false",
                    },
                },
            },
        },
    ])
}

/// Dispatches one tool call; the error string becomes MCP tool content.
pub(crate) async fn call(name: &str, arguments: &Value) -> Result<String, String> {
    match name {
        "leamp_status" => status().await,
        "leamp_setup" => setup(arguments).await,
        "leamp_settings" => settings(),
        "leamp_daemon_start" => daemon_start().await,
        "leamp_daemon_shutdown" => daemon_shutdown(arguments).await,
        "leamp_doctor" => doctor().await,
        "leamp_runtime_list" => runtime_list().await,
        "leamp_projects_list" => projects_list().await,
        "leamp_project_info" => project_info(arguments).await,
        "leamp_project_add" => project_add(arguments).await,
        "leamp_project_update" => project_update(arguments).await,
        "leamp_project_remove" => project_remove(arguments).await,
        "leamp_project_start" => project_action(arguments, "start").await,
        "leamp_project_stop" => project_action(arguments, "stop").await,
        "leamp_project_restart" => project_action(arguments, "restart").await,
        "leamp_project_environment" => project_environment(arguments).await,
        "leamp_project_exec" => project_exec(arguments).await,
        "leamp_project_folders_list" => project_folders_list(),
        "leamp_project_folder_create" => project_folder_create(arguments),
        "leamp_project_folder_update" => project_folder_update(arguments),
        "leamp_project_folder_delete" => project_folder_delete(arguments),
        "leamp_project_folder_assign" => project_folder_assign(arguments),
        "leamp_project_folder_unassign" => project_folder_unassign(arguments),
        "leamp_ca_status" => ca_status().await,
        "leamp_ca_install" => ca_install().await,
        "leamp_ca_repair" => ca_repair().await,
        "leamp_ca_remove" => ca_remove(arguments).await,
        "leamp_hosts_sync" => hosts_sync().await,
        "leamp_login_autostart" => login_autostart(arguments).await,
        "leamp_shell_integration_status" => shell_integration_status().await,
        "leamp_shell_integration_install" => shell_integration_install().await,
        "leamp_shell_integration_remove" => shell_integration_remove(arguments).await,
        "leamp_database_snapshots" => database_snapshots(arguments).await,
        "leamp_database_snapshot_create" => database_snapshot_create(arguments).await,
        "leamp_database_snapshot_restore" => database_snapshot_restore(arguments).await,
        "leamp_database_snapshot_delete" => database_snapshot_delete(arguments).await,
        "leamp_database_snapshot_cleanup" => database_snapshot_cleanup(arguments).await,
        "leamp_database_export" => database_export(arguments).await,
        "leamp_database_import" => database_import(arguments).await,
        "leamp_xdebug" => xdebug(arguments).await,
        "leamp_cms_connection" => cms_connection(arguments).await,
        "leamp_logs" => logs(arguments),
        "leamp_data_purge" => data_purge(arguments).await,
        other => Err(format!("unknown tool: {other}")),
    }
}

/// Resolves the per-user directories used by every tool.
fn paths() -> Result<Paths, String> {
    Paths::discover().map_err(|error| format!("cannot resolve LEAMP directories: {error}"))
}

/// Sends one request with a timeout and unwraps daemon-reported errors.
async fn daemon(request: Request) -> Result<Response, String> {
    let paths = paths()?;
    converse(&paths, request).await
}

/// Sends one request over an already resolved [`Paths`] value.
async fn converse(paths: &Paths, request: Request) -> Result<Response, String> {
    let response = timeout(DAEMON_TIMEOUT, send_request(paths, request))
        .await
        .map_err(|_elapsed| "LEAMP did not respond in time. The operation may still complete. Check leamp_status and the project before retrying.".to_owned())?
        .map_err(|error| format!("Can't reach LEAMP ({error}). Check leamp_status before restarting."))?;
    if let Response::Error { code, message } = &response {
        return Err(format!("{code}: {message}"));
    }
    Ok(response)
}

/// Serializes one daemon payload as pretty JSON for the model.
fn render<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|error| error.to_string())
}

/// Fails when a daemon reply is not the expected variant.
fn unexpected() -> String {
    copy::UNEXPECTED_RESPONSE.to_owned()
}

/// Reports daemon and gateway health; stays useful while the daemon is down.
async fn status() -> Result<String, String> {
    let paths = paths()?;
    status_for(&paths).await
}

async fn status_for(paths: &Paths) -> Result<String, String> {
    match timeout(DAEMON_TIMEOUT, send_request(paths, Request::Status)).await {
        Ok(Ok(Response::Status(status))) => render(&status),
        Ok(Err(error)) if daemon_endpoint_absent(&error) => {
            let setup_complete = setup_complete(paths);
            let hint = if setup_complete {
                "Call leamp_daemon_start to start LEAMP."
            } else {
                "Call leamp_setup to set up LEAMP, then call leamp_daemon_start."
            };
            render(&json!({
                "daemon_running": false,
                "setup_complete": setup_complete,
                "error": error.to_string(),
                "hint": hint,
            }))
        }
        Ok(Err(error)) => Err(format!(
            "LEAMP state is unknown: {error}. Check again before restarting."
        )),
        Ok(Ok(Response::Error { code, message })) => Err(format!("{code}: {message}")),
        Ok(Ok(_)) => Err(unexpected()),
        Err(_) => Err(
            "LEAMP state is unknown: the status request timed out. Check again before restarting."
                .into(),
        ),
    }
}

/// Whether setup completed and its configuration and CA material are valid.
fn setup_complete(paths: &Paths) -> bool {
    leamp_core::setup_complete(paths)
}

/// Runs the setup workflow and captures its output.
async fn setup(arguments: &Value) -> Result<String, String> {
    let paths = paths()?;
    let shell_integration = optional_bool_strict(arguments, "shell_integration")?.unwrap_or(true);
    let output = if shell_integration {
        run_cli_output(&["setup"], ACTION_TIMEOUT).await?
    } else {
        run_cli_output(&["setup", "--no-shell-integration"], ACTION_TIMEOUT).await?
    };
    render(&json!({
        "setup_complete": setup_complete(&paths),
        "shell_integration_requested": shell_integration,
        "stdout": output.stdout,
        "stderr": output.stderr,
    }))
}

/// Reads global settings without creating or modifying `config.toml`.
fn settings() -> Result<String, String> {
    let paths = paths()?;
    settings_for(&paths)
}

fn settings_for(paths: &Paths) -> Result<String, String> {
    let file = paths.config.join("config.toml");
    let loaded = GlobalConfig::load(paths).map_err(|error| {
        format!(
            "cannot read LEAMP settings from {}: {error}",
            file.display()
        )
    })?;
    let configured = loaded.is_some();
    let settings = loaded.unwrap_or_default();
    render(&json!({
        "config_file": file,
        "configured": configured,
        "settings": settings,
    }))
}

/// Starts the user daemon and waits until restoration finished.
async fn daemon_start() -> Result<String, String> {
    let paths = paths()?;
    let binary = cli_binary()?;
    let mut command = Command::new(binary);
    command.arg("start");
    let cli = leamp_core::process::output(&mut command, OUTPUT_CAP);
    tokio::pin!(cli);
    let mut deadline = tokio::time::Instant::now() + STARTUP_SILENCE_TIMEOUT;
    loop {
        tokio::select! {
            result = &mut cli => {
                let output = result.map_err(|error| error.to_string())?;
                finish_cli_output(&["start"], &output)?;
                break;
            }
            () = tokio::time::sleep(Duration::from_millis(250)) => {}
        }
        let last = match tokio::time::timeout(
            Duration::from_secs(2),
            send_request(&paths, Request::Status),
        )
        .await
        {
            Ok(Ok(Response::Status(status))) if status.ready => {
                if let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(5), &mut cli).await
                {
                    finish_cli_output(&["start"], &output)?;
                }
                return render(&status);
            }
            Ok(Ok(Response::Status(_))) => {
                note_daemon_reply(&mut deadline);
                "LEAMP is still restoring projects".to_owned()
            }
            Ok(Ok(Response::Error { code, message })) => format!("{code}: {message}"),
            Ok(Ok(_)) => unexpected(),
            Ok(Err(error)) => {
                format!("Can't reach LEAMP ({error}). Check leamp_status before restarting.")
            }
            Err(_) => "LEAMP did not answer the status probe".to_owned(),
        };
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "LEAMP did not become ready after startup: {last}. Check leamp_status before retrying."
            ));
        }
    }
    match converse(&paths, Request::Status).await? {
        Response::Status(status) => render(&status),
        _ => Err(unexpected()),
    }
}

/// Extends the startup silence budget after the daemon answers a status probe.
fn note_daemon_reply(deadline: &mut tokio::time::Instant) {
    *deadline = tokio::time::Instant::now() + STARTUP_SILENCE_TIMEOUT;
}

/// Stops the daemon and every managed service after explicit confirmation.
async fn daemon_shutdown(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    match daemon(Request::Shutdown).await? {
        Response::Message(message) => Ok(message),
        _ => Err(unexpected()),
    }
}

/// Reports shell integration state from the CLI JSON contract.
async fn shell_integration_status() -> Result<String, String> {
    let output = run_cli_output(&["integration", "status", "--json"], ACTION_TIMEOUT).await?;
    let status = parse_shell_integration_status(&output.stdout)?;
    render(&status)
}

/// Installs shell integration and returns its captured output.
async fn shell_integration_install() -> Result<String, String> {
    let output = run_cli_output(&["integration", "install"], ACTION_TIMEOUT).await?;
    render_cli_output(&output)
}

/// Removes shell integration after explicit confirmation.
async fn shell_integration_remove(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let output = run_cli_output(&["integration", "remove"], ACTION_TIMEOUT).await?;
    render_cli_output(&output)
}

fn parse_shell_integration_status(text: &str) -> Result<ShellIntegrationStatus, String> {
    serde_json::from_str(text)
        .map_err(|error| format!("unexpected shell integration status output: {error}"))
}

fn render_cli_output(output: &CliOutput) -> Result<String, String> {
    render(&json!({
        "stdout": output.stdout,
        "stderr": output.stderr,
    }))
}

/// Runs environment diagnostics.
async fn doctor() -> Result<String, String> {
    match daemon(Request::Doctor).await? {
        Response::Diagnostics(items) => render(&items),
        _ => Err(unexpected()),
    }
}

/// Lists bundled runtime components.
async fn runtime_list() -> Result<String, String> {
    match daemon(Request::RuntimeList).await? {
        Response::Diagnostics(items) => render(&items),
        _ => Err(unexpected()),
    }
}

/// Lists every project with live state.
async fn projects_list() -> Result<String, String> {
    match daemon(Request::ProjectList).await? {
        Response::Projects(items) => render(&items),
        _ => Err(unexpected()),
    }
}

/// Returns one project with live state.
async fn project_info(arguments: &Value) -> Result<String, String> {
    let name = required_string(arguments, "name")?;
    match daemon(Request::ProjectGet { name }).await? {
        Response::Project(item) => render(&item),
        _ => Err(unexpected()),
    }
}

/// Validates, creates, and optionally synchronizes hosts for one project.
async fn project_add(arguments: &Value) -> Result<String, String> {
    let path = expand_home_path(&required_string(arguments, "path")?)?;
    let name = optional_string(arguments, "name")?;
    let hostname = optional_string(arguments, "hostname")?;
    let additional_domains = string_array(arguments, "additional_domains")?;
    let document_root = optional_string(arguments, "document_root")?.map(PathBuf::from);
    let profile = optional_parsed(arguments, "profile", parse_profile)?;
    let web_server = optional_parsed(arguments, "web", parse_web_server)?;
    let php = optional_parsed(arguments, "php", parse_php)?;
    let node = optional_parsed(arguments, "node", parse_node)?;
    let composer = optional_parsed(arguments, "composer", parse_composer)?;
    let database = optional_parsed(arguments, "database", parse_database)?;
    let cache = optional_parsed(arguments, "cache", parse_cache)?;
    let mut command = string_array(arguments, "supervisor_command")?;
    let supervisor_args = string_array(arguments, "supervisor_args")?;
    if !supervisor_args.is_empty() && command.is_empty() {
        return Err("`supervisor_args` requires `supervisor_command`".to_owned());
    }
    command.extend(supervisor_args);
    let supervisor_enabled = optional_bool(arguments, "supervisor", false)? || !command.is_empty();
    let mut cron = Vec::new();
    for line in string_array(arguments, "cron")? {
        cron.push(parse_cron_line(&line).map_err(|error| error.to_string())?);
    }
    let web_port = optional_port(arguments, "web_port")?;
    let database_port = optional_port(arguments, "database_port")?;
    let memory_limit = optional_string(arguments, "memory_limit")?;
    let upload_max_filesize = optional_string(arguments, "upload_max_filesize")?;
    let post_max_size = optional_string(arguments, "post_max_size")?;
    let max_execution_time = optional_u32(arguments, "max_execution_time", 86_400)?;
    let display_errors = optional_bool_strict(arguments, "display_errors")?;
    let php_settings = combine_php_settings(
        memory_limit,
        upload_max_filesize,
        post_max_size,
        max_execution_time,
        display_errors,
    );
    let project = NewProject {
        path,
        name,
        hostname,
        additional_domains: is_supplied(arguments, "additional_domains")
            .then_some(additional_domains),
        document_root,
        profile,
        web_server,
        php,
        composer,
        node,
        database,
        cache,
        supervisor: SupervisorConfig {
            enabled: supervisor_enabled,
            command,
        },
        cron,
        cron_preset: optional_bool(arguments, "cron_preset", false)?,
        clear_cron: false,
        mail: optional_bool(arguments, "mail", false)?,
        web_port,
        database_port,
        php_settings,
        xdebug_enabled: optional_bool_strict(arguments, "xdebug")?,
        autostart: optional_bool(arguments, "autostart", false)?,
    };
    let added = daemon(Request::ProjectAdd(project)).await?;
    let mut output = match added {
        Response::Project(item) => json!({ "project": item }),
        Response::Message(message) => json!({ "result": message }),
        _ => return Err(unexpected()),
    };
    if optional_bool(arguments, "sync_hosts", true)? {
        append_hosts_outcome(&mut output).await;
    }
    render(&output)
}

/// Updates editable project settings against a fresh snapshot.
async fn project_update(arguments: &Value) -> Result<String, String> {
    let name = required_string(arguments, "name")?;
    let options = parse_update_options(arguments)?;
    if options.is_empty() {
        return Err("no project settings were supplied to update".to_owned());
    }
    let sync_hosts = optional_bool_strict(arguments, "sync_hosts")?.unwrap_or(true);
    let Response::Project(existing) = daemon(Request::ProjectGet { name: name.clone() }).await?
    else {
        return Err(unexpected());
    };
    let input = update_input(&existing.project, options).map_err(|error| error.to_string())?;
    let Response::Project(mut updated) = daemon(Request::ProjectUpdateIfCurrent {
        name: name.clone(),
        input,
        expected: Box::new(existing.project),
    })
    .await?
    else {
        return Err(unexpected());
    };
    let needs_restart = updated.restart_pending;
    let mut output = json!({ "project": updated });
    if sync_hosts {
        let synced = append_hosts_outcome(&mut output).await;
        if needs_restart {
            if synced {
                let started = daemon(Request::ProjectStart {
                    name: name.clone(),
                })
                .await
                .map_err(|error| {
                    format!(
                        "Project settings were saved and hosts synced, but `{name}` could not restart: {error}"
                    )
                })?;
                if !matches!(started, Response::Message(_)) {
                    return Err(unexpected());
                }
                let Response::Project(status) = daemon(Request::ProjectGet { name }).await? else {
                    return Err(unexpected());
                };
                updated = status;
                output["project"] = json!(updated);
            } else {
                output["hint"] = json!(
                    "Project settings were saved and it is stopped until hosts sync succeeds; call leamp_hosts_sync then leamp_project_start."
                );
            }
        }
    } else if needs_restart {
        output["hint"] = json!(
            "Project settings were saved and it is stopped until hosts sync succeeds; call leamp_hosts_sync then leamp_project_start."
        );
    }
    render(&output)
}

/// Removes a project and optionally synchronizes hosts.
async fn project_remove(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let name = required_string(arguments, "name")?;
    let sync_hosts = optional_bool(arguments, "sync_hosts", true)?;
    let Response::Message(message) = daemon(Request::ProjectRemove { name }).await? else {
        return Err(unexpected());
    };
    let mut output = json!({ "result": message });
    if sync_hosts {
        append_hosts_outcome(&mut output).await;
    }
    render(&output)
}

/// Lists every project folder with project names resolved from the local registry.
fn project_folders_list() -> Result<String, String> {
    let paths = paths()?;
    project_folders_list_for(&paths)
}

fn project_folders_list_for(paths: &Paths) -> Result<String, String> {
    let projects = folder_projects(paths)?;
    let folders = ProjectFolders::load(paths).map_err(|error| folder_error(&error))?;
    render(&folders.summaries(&projects))
}

/// Creates a one-level project folder with optional initial project assignments.
fn project_folder_create(arguments: &Value) -> Result<String, String> {
    let paths = paths()?;
    project_folder_create_for(&paths, arguments)
}

fn project_folder_create_for(paths: &Paths, arguments: &Value) -> Result<String, String> {
    let name = required_string(arguments, "name")?;
    let project_names = string_array(arguments, "projects")?;
    let projects = folder_projects(paths)?;
    let ids = folder_project_ids(&projects, &project_names)?;
    let summary = ProjectFolders::mutate(paths, |folders| {
        let folder = folders.create(name.trim(), &ids)?;
        let summary = folders.summary(&folder, &projects);
        Ok((summary, true))
    })
    .map_err(|error| folder_error(&error))?;
    render(&summary)
}

/// Renames a folder and/or replaces its assigned projects.
fn project_folder_update(arguments: &Value) -> Result<String, String> {
    let paths = paths()?;
    project_folder_update_for(&paths, arguments)
}

fn project_folder_update_for(paths: &Paths, arguments: &Value) -> Result<String, String> {
    let selector = required_string(arguments, "folder")?;
    let name = optional_string(arguments, "name")?;
    let project_names = if is_supplied(arguments, "projects") {
        Some(string_array(arguments, "projects")?)
    } else {
        None
    };
    if name.is_none() && project_names.is_none() {
        return Err("no folder changes were supplied to update".to_owned());
    }
    let projects = folder_projects(paths)?;
    let ids = project_names
        .as_deref()
        .map(|names| folder_project_ids(&projects, names))
        .transpose()?;
    let summary = ProjectFolders::mutate(paths, |folders| {
        let id = folders.resolve(&selector)?.id;
        if let Some(new_name) = &name {
            folders.rename_folder(id, new_name.trim())?;
        }
        if let Some(ids) = &ids {
            folders.set_projects(id, ids)?;
        }
        let updated = folders
            .folder(id)
            .cloned()
            .ok_or_else(|| LeampError::Config(format!("folder not found: {selector}")))?;
        let summary = folders.summary(&updated, &projects);
        Ok((summary, true))
    })
    .map_err(|error| folder_error(&error))?;
    render(&summary)
}

/// Deletes a folder after explicit confirmation, keeping its projects.
fn project_folder_delete(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let paths = paths()?;
    project_folder_delete_for(&paths, arguments)
}

fn project_folder_delete_for(paths: &Paths, arguments: &Value) -> Result<String, String> {
    let selector = required_string(arguments, "folder")?;
    let projects = folder_projects(paths)?;
    let summary = ProjectFolders::mutate(paths, |folders| {
        let id = folders.resolve(&selector)?.id;
        let deleted = folders.delete_folder(id)?;
        let summary = folders.summary(&deleted, &projects);
        Ok((summary, true))
    })
    .map_err(|error| folder_error(&error))?;
    render(&summary)
}

/// Moves one project into a folder, removing any previous assignment.
fn project_folder_assign(arguments: &Value) -> Result<String, String> {
    let paths = paths()?;
    project_folder_assign_for(&paths, arguments)
}

fn project_folder_assign_for(paths: &Paths, arguments: &Value) -> Result<String, String> {
    let project_name = required_string(arguments, "project")?;
    let folder_selector = required_string(arguments, "folder")?;
    let projects = folder_projects(paths)?;
    let project = folder_project(&projects, &project_name)?;
    let summary = ProjectFolders::mutate(paths, |folders| {
        let folder_id = folders.resolve(&folder_selector)?.id;
        let updated = folders
            .assign(project.id, Some(folder_id))?
            .ok_or_else(|| LeampError::Config(format!("folder not found: {folder_selector}")))?;
        let summary = folders.summary(&updated, &projects);
        Ok((summary, true))
    })
    .map_err(|error| folder_error(&error))?;
    render(&summary)
}

/// Removes a project from its folder without deleting the folder or project.
fn project_folder_unassign(arguments: &Value) -> Result<String, String> {
    let paths = paths()?;
    project_folder_unassign_for(&paths, arguments)
}

fn project_folder_unassign_for(paths: &Paths, arguments: &Value) -> Result<String, String> {
    let project_name = required_string(arguments, "project")?;
    let projects = folder_projects(paths)?;
    let project = folder_project(&projects, &project_name)?;
    ProjectFolders::mutate(paths, |folders| {
        if folders.folder_for(project.id).is_some() {
            folders.assign(project.id, None)?;
            Ok(((), true))
        } else {
            Ok(((), false))
        }
    })
    .map_err(|error| folder_error(&error))?;
    render(&json!({ "project": project.name, "folder": null }))
}

fn folder_error(error: &LeampError) -> String {
    format!("{}: {error}", error.code())
}

fn folder_projects(paths: &Paths) -> Result<Vec<Project>, String> {
    leamp_core::projects::load_or_empty(paths)
        .map_err(|error| format!("cannot read the project registry: {error}"))
}

fn folder_project<'a>(projects: &'a [Project], name: &str) -> Result<&'a Project, String> {
    projects
        .iter()
        .find(|project| project.name == name)
        .ok_or_else(|| {
            let error = LeampError::ProjectNotFound(name.to_owned());
            folder_error(&error)
        })
}

fn folder_project_ids(projects: &[Project], names: &[String]) -> Result<Vec<Uuid>, String> {
    names
        .iter()
        .map(|name| folder_project(projects, name).map(|project| project.id))
        .collect()
}

/// Starts, stops, or restarts one project.
async fn project_action(arguments: &Value, action: &str) -> Result<String, String> {
    let name = required_string(arguments, "name")?;
    let request = match action {
        "start" => Request::ProjectStart { name },
        "stop" => Request::ProjectStop { name },
        _ => Request::ProjectRestart { name },
    };
    let response = daemon(request).await.map_err(|error| {
        if action == "start" && error.contains("hosts") {
            format!("{error}; call leamp_hosts_sync to sync local domains")
        } else {
            error
        }
    })?;
    match response {
        Response::Message(message) => Ok(message),
        _ => Err(unexpected()),
    }
}

/// Returns the exported environment of one project.
async fn project_environment(arguments: &Value) -> Result<String, String> {
    let name = required_string(arguments, "name")?;
    match daemon(Request::ProjectEnvironment { name }).await? {
        Response::Environment(values) => render(&values),
        _ => Err(unexpected()),
    }
}

/// Runs one command inside the managed project runtime.
async fn project_exec(arguments: &Value) -> Result<String, String> {
    let name = required_string(arguments, "name")?;
    let command = string_array(arguments, "command")?;
    let Some((tool, extra)) = command.split_first() else {
        return Err("`command` must contain at least the executable".to_owned());
    };
    let seconds = optional_u64(arguments, "timeout_seconds")?
        .unwrap_or(EXEC_TIMEOUT_DEFAULT)
        .clamp(1, EXEC_TIMEOUT_MAX);
    let spec = match daemon(Request::ResolveExecution { name: name.clone() }).await? {
        Response::Execution(spec) => spec,
        _ => Err(unexpected())?,
    };
    let (program, prefix) = resolve_program(&spec, tool)?;
    let mut process = Command::new(&program);
    spec.configure_command(process.as_std_mut(), &name)
        .map_err(|error| error.to_string())?;
    process.args(prefix).args(extra);
    let output = timeout(
        Duration::from_secs(seconds),
        leamp_core::process::output(&mut process, OUTPUT_CAP),
    )
    .await
    .map_err(|_elapsed| format!("the command timed out after {seconds}s"))?
    .map_err(|error| format!("cannot run {}: {error}", program.display()))?;
    render(&json!({
        "exit_code": output.status.code(),
        "stdout": cap_output(&output.stdout),
        "stderr": cap_output(&output.stderr),
    }))
}

/// Maps a tool name onto the managed binary, returning the argv prefix.
fn resolve_program(spec: &ExecutionSpec, tool: &str) -> Result<(PathBuf, Vec<OsString>), String> {
    match tool {
        "@php" => Ok((spec.php.clone(), php_prefix(spec))),
        "@composer" => {
            let phar = spec
                .composer_phar
                .clone()
                .ok_or("Composer 2 is not installed in the LEAMP runtime")?;
            let mut prefix = php_prefix(spec);
            prefix.push(phar.into());
            Ok((spec.php.clone(), prefix))
        }
        "@node" => Ok((node_binary(spec)?, Vec::new())),
        "@npm" => {
            let npm = spec
                .npm_cli
                .clone()
                .ok_or("npm is not available for this project")?;
            Ok((node_binary(spec)?, vec![npm.into()]))
        }
        "@npx" => {
            let npm = spec
                .npm_cli
                .clone()
                .ok_or("npm is not available for this project")?;
            let npx = npm.with_file_name("npx-cli.js");
            if !npx.is_file() {
                return Err("npx is not available for this project".to_owned());
            }
            Ok((node_binary(spec)?, vec![npx.into()]))
        }
        program => Ok((PathBuf::from(program), Vec::new())),
    }
}

/// PHP argv prefix that loads the project php.ini and PHP setting overrides.
fn php_prefix(spec: &ExecutionSpec) -> Vec<OsString> {
    let mut prefix = Vec::new();
    if let Some(ini) = &spec.php_ini {
        prefix.extend([
            OsString::from("-n"),
            OsString::from("-c"),
            ini.clone().into(),
        ]);
    }
    prefix.extend(spec.php_settings_args.iter().cloned().map(OsString::from));
    prefix
}

/// Node.js binary of the project's managed runtime.
fn node_binary(spec: &ExecutionSpec) -> Result<PathBuf, String> {
    spec.node
        .clone()
        .ok_or_else(|| "Node.js is not available for this project".to_owned())
}

/// Converts process output to text, truncating on a character boundary.
fn cap_output(bytes: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    if text.len() > OUTPUT_CAP {
        let mut end = OUTPUT_CAP;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n… (output truncated)");
    }
    text
}

/// Reports certificate authority presence and trust.
async fn ca_status() -> Result<String, String> {
    match daemon(Request::CaStatus).await? {
        Response::Ca(status) => render(&status),
        _ => Err(unexpected()),
    }
}

/// Ensures the CA exists and installs it into the system trust store.
async fn ca_install() -> Result<String, String> {
    run_cli(&["ca", "install"]).await?;
    Ok(copy::HTTPS_TRUSTED.to_owned())
}

/// Repairs an invalid or incomplete CA and installs the regenerated trust.
async fn ca_repair() -> Result<String, String> {
    let output = run_cli_output(&["ca", "repair"], ACTION_TIMEOUT).await?;
    render_cli_output(&output)
}

/// Removes LEAMP's HTTPS certificate trust after explicit confirmation.
async fn ca_remove(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let output = run_cli_output(&["ca", "remove"], ACTION_TIMEOUT).await?;
    render_cli_output(&output)
}

/// Rewrites the managed hosts block with every project hostname.
async fn hosts_sync() -> Result<String, String> {
    let paths = paths()?;
    // Serialize with CLI and other MCP processes before reading the project
    // snapshot and invoking the privileged helper.
    let _lock = timeout(Duration::from_secs(300), async {
        loop {
            if let Some(lock) = HostsSyncLock::try_acquire(&paths)? {
                break leamp_core::Result::Ok(lock);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_elapsed| {
        "Another hosts update is still running. Refresh before retrying.".to_owned()
    })?
    .map_err(|error| error.to_string())?;
    let hostnames = project_hostnames(&paths).await?;
    let Response::Status(status) = converse(&paths, Request::Status).await? else {
        return Err(unexpected());
    };
    let address = status
        .gateway_bind_address
        .unwrap_or(leamp_core::hosts::DEFAULT_GATEWAY_ADDRESS);
    let request = HostsSync {
        address,
        domains: hostnames,
    };
    let payload = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
    run_helper("sync-hosts", payload).await?;
    Ok(copy::domains_synced(request.domains.len(), address))
}

/// Adds the hosts synchronization outcome to a project mutation result.
async fn append_hosts_outcome(output: &mut Value) -> bool {
    match hosts_sync().await {
        Ok(synced) => {
            output["hosts"] = json!(synced);
            true
        }
        Err(error) => {
            output["hosts"] = json!(format!("not synchronized: {error}"));
            output["hint"] =
                json!("Call leamp_hosts_sync when administrator approval is available.");
            false
        }
    }
}

/// Collects the hostname of every configured project.
async fn project_hostnames(paths: &Paths) -> Result<Vec<String>, String> {
    let Response::Projects(items) = converse(paths, Request::ProjectList).await? else {
        return Err(unexpected());
    };
    Ok(items
        .into_iter()
        .flat_map(|item| {
            item.project
                .domains()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect())
}

/// Enables or disables daemon autostart at login.
async fn login_autostart(arguments: &Value) -> Result<String, String> {
    let enable = arguments
        .get("enable")
        .and_then(Value::as_bool)
        .ok_or("missing required boolean argument `enable`")?;
    let action = if enable { "enable" } else { "disable" };
    run_cli(&["autostart", action]).await?;
    Ok(format!("LEAMP login autostart {action}d"))
}

/// Sends one database request with the long engine budget.
async fn database_daemon(request: Request) -> Result<Response, String> {
    let paths = paths()?;
    let response = timeout(DAEMON_DATABASE_TIMEOUT, send_request(&paths, request))
        .await
        .map_err(|_elapsed| {
            "LEAMP did not finish the database operation in time. The operation may still complete. Check leamp_database_snapshots and the project database before retrying."
                .to_owned()
        })?
        .map_err(|error| format!("Can't reach LEAMP ({error}). Check leamp_status before retrying."))?;
    if let Response::Error { code, message } = &response {
        return Err(format!("{code}: {message}"));
    }
    Ok(response)
}

/// Rejects destructive or disruptive calls without an explicit acknowledgement.
fn require_confirm(arguments: &Value) -> Result<(), String> {
    if arguments.get("confirm").and_then(Value::as_bool) == Some(true) {
        Ok(())
    } else {
        Err("This operation changes or removes LEAMP data or configuration. Review the target, then pass \"confirm\": true.".to_owned())
    }
}

/// Expands a leading `~/` in a project path using the current home folder.
fn expand_home_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("`path` must not be empty".to_owned());
    }
    if let Some(relative) = trimmed.strip_prefix("~/") {
        let home = std::env::var_os("HOME")
            .ok_or_else(|| "cannot expand `~/` because HOME is not set".to_owned())?;
        return Ok(PathBuf::from(home).join(relative));
    }
    Ok(PathBuf::from(trimmed))
}

/// Parses an optional string argument with a dedicated value parser.
fn optional_parsed<T>(
    arguments: &Value,
    key: &str,
    parse: fn(&str) -> Result<T, String>,
) -> Result<Option<T>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => parse(value).map(Some),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

fn parse_profile(value: &str) -> Result<Profile, String> {
    match value {
        "genericphp" => Ok(Profile::GenericPhp),
        "laravel" => Ok(Profile::Laravel),
        "symfony" => Ok(Profile::Symfony),
        "drupal" => Ok(Profile::Drupal),
        "wordpress" => Ok(Profile::Wordpress),
        "processwire" => Ok(Profile::ProcessWire),
        other => Err(format!("unknown application profile \"{other}\"")),
    }
}

fn parse_web_server(value: &str) -> Result<WebServer, String> {
    match value {
        "nginx" => Ok(WebServer::Nginx),
        "apache" => Ok(WebServer::Apache),
        other => Err(format!(
            "`web` must be \"nginx\" or \"apache\", got \"{other}\""
        )),
    }
}

fn parse_php(value: &str) -> Result<String, String> {
    validate_php_version(value).map_err(|error| error.to_string())?;
    Ok(value.to_owned())
}

fn parse_node(value: &str) -> Result<String, String> {
    match value {
        "20" | "22" | "24" => Ok(value.to_owned()),
        other => Err(format!(
            "`node` must be \"20\", \"22\" or \"24\", got \"{other}\""
        )),
    }
}

fn parse_composer(value: &str) -> Result<String, String> {
    match value {
        "2" => Ok("2".to_owned()),
        other => Err(format!("`composer` must be \"2\", got \"{other}\"")),
    }
}

fn parse_database(value: &str) -> Result<Database, String> {
    match value {
        "none" => Ok(Database::None),
        "mariadb" => Ok(Database::Mariadb),
        "mysql" => Ok(Database::Mysql),
        "postgres" => Ok(Database::Postgres),
        "sqlite" => Ok(Database::Sqlite),
        other => Err(format!("unknown database engine \"{other}\"")),
    }
}

fn parse_cache(value: &str) -> Result<Cache, String> {
    match value {
        "none" => Ok(Cache::None),
        "redis" => Ok(Cache::Redis),
        other => Err(format!("unknown cache engine \"{other}\"")),
    }
}

fn optional_u32(arguments: &Value, key: &str, maximum: u32) -> Result<Option<u32>, String> {
    match optional_u64(arguments, key)? {
        None => Ok(None),
        Some(value) => u32::try_from(value)
            .ok()
            .filter(|value| *value <= maximum)
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be an integer between 0 and {maximum}")),
    }
}

fn combine_php_settings(
    memory_limit: Option<String>,
    upload_max_filesize: Option<String>,
    post_max_size: Option<String>,
    max_execution_time: Option<u32>,
    display_errors: Option<bool>,
) -> Option<PhpSettings> {
    let supplied = memory_limit.is_some()
        || upload_max_filesize.is_some()
        || post_max_size.is_some()
        || max_execution_time.is_some()
        || display_errors.is_some();
    supplied.then(|| {
        let mut settings = PhpSettings::default();
        if let Some(value) = memory_limit {
            settings.memory_limit = value;
        }
        if let Some(value) = upload_max_filesize {
            settings.upload_max_filesize = value;
        }
        if let Some(value) = post_max_size {
            settings.post_max_size = value;
        }
        if let Some(value) = max_execution_time {
            settings.max_execution_time = value;
        }
        if let Some(value) = display_errors {
            settings.display_errors = value;
        }
        settings
    })
}

/// Parses `leamp_project_update` arguments into mergeable update options.
fn parse_update_options(arguments: &Value) -> Result<UpdateOptions, String> {
    let document_root = optional_string(arguments, "document_root")?.map(PathBuf::from);
    let profile = optional_parsed(arguments, "profile", parse_profile)?;
    let web_server = optional_parsed(arguments, "web", parse_web_server)?;
    let php = optional_parsed(arguments, "php", parse_php)?;
    let node = optional_parsed(arguments, "node", parse_node)?;
    let composer = optional_parsed(arguments, "composer", parse_composer)?;
    let database = optional_parsed(arguments, "database", parse_database)?;
    let cache = optional_parsed(arguments, "cache", parse_cache)?;
    let additional_domains = if is_supplied(arguments, "additional_domains") {
        Some(string_array(arguments, "additional_domains")?)
    } else {
        None
    };
    let php_settings = PhpSettingsUpdate {
        memory_limit: optional_string(arguments, "memory_limit")?,
        upload_max_filesize: optional_string(arguments, "upload_max_filesize")?,
        post_max_size: optional_string(arguments, "post_max_size")?,
        max_execution_time: optional_u32(arguments, "max_execution_time", 86_400)?,
        display_errors: optional_bool_strict(arguments, "display_errors")?,
    };
    let xdebug = optional_bool_strict(arguments, "xdebug")?;

    let supervisor_flag = optional_bool_strict(arguments, "supervisor")?;
    let supervisor_command = string_array(arguments, "supervisor_command")?;
    let supervisor_args = string_array(arguments, "supervisor_args")?;
    let command_supplied = arguments
        .get("supervisor_command")
        .is_some_and(|value| !value.is_null());
    if command_supplied && supervisor_command.is_empty() {
        return Err("`supervisor_command` must contain at least the executable".to_owned());
    }
    if !supervisor_args.is_empty() && supervisor_command.is_empty() {
        return Err("`supervisor_args` requires `supervisor_command`".to_owned());
    }
    if supervisor_flag == Some(false) && command_supplied {
        return Err("`supervisor_command` cannot be combined with `supervisor: false`".to_owned());
    }
    let supervisor = if command_supplied {
        let mut command = supervisor_command;
        command.extend(supervisor_args);
        SupervisorUpdate::Command(command)
    } else {
        match supervisor_flag {
            Some(true) => SupervisorUpdate::Enable,
            Some(false) => SupervisorUpdate::Disable,
            None => SupervisorUpdate::Keep,
        }
    };

    let clear_cron = optional_bool_strict(arguments, "clear_cron")?.unwrap_or(false);
    let cron_preset = optional_bool_strict(arguments, "cron_preset")?.unwrap_or(false);
    let cron_supplied = is_supplied(arguments, "cron");
    if clear_cron && cron_supplied {
        return Err("`clear_cron` cannot be combined with `cron`".to_owned());
    }
    if clear_cron && cron_preset {
        return Err("`clear_cron` cannot be combined with `cron_preset`".to_owned());
    }
    let cron = if cron_supplied {
        let mut entries = Vec::new();
        for line in string_array(arguments, "cron")? {
            entries.push(parse_cron_line(&line).map_err(|error| error.to_string())?);
        }
        Some(entries)
    } else {
        None
    };

    Ok(UpdateOptions {
        document_root,
        profile,
        web_server,
        php,
        node,
        database,
        cache,
        composer,
        additional_domains,
        php_settings,
        xdebug,
        supervisor,
        cron,
        cron_preset,
        clear_cron,
        mail: optional_bool_strict(arguments, "mail")?,
        autostart: optional_bool_strict(arguments, "autostart")?,
    })
}

/// Returns one absolute path argument.
fn absolute_path(arguments: &Value, key: &str) -> Result<PathBuf, String> {
    let value = required_string(arguments, key)?;
    let path = PathBuf::from(&value);
    if !path.is_absolute() {
        return Err(format!("`{key}` must be an absolute path, got \"{value}\""));
    }
    Ok(path)
}

/// Lists a project's database-only snapshots.
async fn database_snapshots(arguments: &Value) -> Result<String, String> {
    let project = required_string(arguments, "name")?;
    match database_daemon(Request::DatabaseSnapshotList { project }).await? {
        Response::Snapshots(snapshots) => render(&snapshots),
        _ => Err(unexpected()),
    }
}

/// Creates one database-only snapshot.
async fn database_snapshot_create(arguments: &Value) -> Result<String, String> {
    let project = required_string(arguments, "name")?;
    let name = optional_string(arguments, "snapshot_name")?.filter(|name| !name.trim().is_empty());
    match database_daemon(Request::DatabaseSnapshotCreate { project, name }).await? {
        Response::DatabaseOperation(result) => render(&result),
        _ => Err(unexpected()),
    }
}

/// Restores a snapshot after an explicit confirmation.
async fn database_snapshot_restore(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let project = required_string(arguments, "name")?;
    let latest = optional_bool(arguments, "latest", false)?;
    let snapshot = optional_string(arguments, "snapshot")?;
    let selector = match (snapshot, latest) {
        (Some(_), true) => {
            return Err("pass either `snapshot` or `latest: true`, not both".to_owned());
        }
        (Some(name), false) => SnapshotSelector::from_cli(&name),
        (None, true) => SnapshotSelector::Latest,
        (None, false) => {
            return Err("pass a snapshot display name or `latest: true`".to_owned());
        }
    };
    let safety_snapshot = optional_bool(arguments, "safety_snapshot", true)?;
    match database_daemon(Request::DatabaseSnapshotRestore {
        project,
        snapshot: selector,
        safety_snapshot,
        confirm: true,
    })
    .await?
    {
        Response::DatabaseOperation(result) => render(&result),
        _ => Err(unexpected()),
    }
}

/// Deletes one snapshot after an explicit confirmation.
async fn database_snapshot_delete(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let project = required_string(arguments, "name")?;
    let snapshot = required_string(arguments, "snapshot")?;
    match database_daemon(Request::DatabaseSnapshotDelete {
        project,
        snapshot: SnapshotSelector::from_cli(&snapshot),
        confirm: true,
    })
    .await?
    {
        Response::DatabaseOperation(result) => render(&result),
        _ => Err(unexpected()),
    }
}

/// Deletes every snapshot of a project after an explicit confirmation.
async fn database_snapshot_cleanup(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let project = required_string(arguments, "name")?;
    match database_daemon(Request::DatabaseSnapshotCleanup {
        project,
        confirm: true,
    })
    .await?
    {
        Response::DatabaseOperation(result) => render(&result),
        _ => Err(unexpected()),
    }
}

/// Exports a database as SQL, inferring compression from the extension.
async fn database_export(arguments: &Value) -> Result<String, String> {
    let project = required_string(arguments, "name")?;
    let destination = absolute_path(arguments, "destination")?;
    let overwrite = optional_bool(arguments, "overwrite", false)?;
    match database_daemon(Request::DatabaseExport {
        project,
        destination,
        compression: None,
        overwrite,
    })
    .await?
    {
        Response::DatabaseOperation(result) => render(&result),
        _ => Err(unexpected()),
    }
}

/// Imports a SQL dump after an explicit confirmation.
async fn database_import(arguments: &Value) -> Result<String, String> {
    require_confirm(arguments)?;
    let project = required_string(arguments, "name")?;
    let source = absolute_path(arguments, "source")?;
    let no_drop = optional_bool(arguments, "no_drop", false)?;
    let safety_snapshot = optional_bool(arguments, "safety_snapshot", true)?;
    match database_daemon(Request::DatabaseImport {
        project,
        source,
        no_drop,
        safety_snapshot,
        confirm: true,
    })
    .await?
    {
        Response::DatabaseOperation(result) => render(&result),
        _ => Err(unexpected()),
    }
}

/// Lists log files or returns the tail of one of them.
fn logs(arguments: &Value) -> Result<String, String> {
    let lines = optional_u64(arguments, "lines")?
        .unwrap_or(leamp_core::logs::DEFAULT_TAIL_LINES as u64)
        .clamp(1, LOG_LINES_MAX);
    let lines = usize::try_from(lines).map_err(|_overflow| "invalid `lines`".to_owned())?;
    let file = optional_string(arguments, "file")?;
    let paths = paths()?;
    let Some(file) = file else {
        let entries = leamp_core::logs::list(&paths).map_err(|error| error.to_string())?;
        return render(&entries);
    };
    let tail = leamp_core::logs::tail(&paths, &file, lines).map_err(|error| error.to_string())?;
    let suffix = if tail.truncated {
        ", earlier lines omitted"
    } else {
        ""
    };
    Ok(format!(
        "{} (last {} lines{suffix})\n{}",
        tail.file, tail.returned_lines, tail.content
    ))
}

/// Deletes this account's LEAMP directories through the same guarded CLI path.
async fn data_purge(arguments: &Value) -> Result<String, String> {
    let arguments = data_purge_arguments(arguments)?;
    let output = run_cli_output(&arguments, ACTION_TIMEOUT).await?;
    render_cli_output(&output)
}

/// Validates `leamp_data_purge` mode flags before touching the CLI.
fn data_purge_arguments(arguments: &Value) -> Result<Vec<&'static str>, String> {
    if optional_bool(arguments, "dry_run", false)? {
        Ok(vec!["data", "purge", "--dry-run"])
    } else {
        require_confirm(arguments)?;
        Ok(vec!["data", "purge", "--yes"])
    }
}

/// Enables, disables, toggles, or reports Xdebug for one project.
async fn xdebug(arguments: &Value) -> Result<String, String> {
    let project = required_string(arguments, "project")?;
    let action = required_string(arguments, "action")?;
    let response = match action.as_str() {
        "status" => daemon(Request::XdebugStatus { project }).await?,
        "on" => {
            daemon(Request::XdebugSet {
                project,
                action: XdebugAction::On,
            })
            .await?
        }
        "off" => {
            daemon(Request::XdebugSet {
                project,
                action: XdebugAction::Off,
            })
            .await?
        }
        "toggle" => {
            daemon(Request::XdebugSet {
                project,
                action: XdebugAction::Toggle,
            })
            .await?
        }
        other => return Err(format!("unknown xdebug action \"{other}\"")),
    };
    match response {
        Response::Xdebug(state) => render(&state),
        _ => Err(unexpected()),
    }
}

/// Previews or changes the managed CMS database connection block.
async fn cms_connection(arguments: &Value) -> Result<String, String> {
    let project = required_string(arguments, "project")?;
    let action = required_string(arguments, "action")?;
    let response = match action.as_str() {
        "preview" => daemon(Request::CmsConnectionPreview { project }).await?,
        "apply" => {
            require_confirm(arguments)?;
            daemon(Request::CmsConnectionApply {
                project,
                confirm: true,
            })
            .await?
        }
        "remove" => {
            require_confirm(arguments)?;
            daemon(Request::CmsConnectionRemove {
                project,
                confirm: true,
            })
            .await?
        }
        "rollback" => {
            require_confirm(arguments)?;
            daemon(Request::CmsConnectionRollback {
                project,
                confirm: true,
            })
            .await?
        }
        other => return Err(format!("unknown CMS connection action \"{other}\"")),
    };
    match response {
        Response::CmsConnection(report) => render(&report),
        _ => Err(unexpected()),
    }
}

/// Runs one privileged helper operation through pkexec.
async fn run_helper(operation: &str, input: Vec<u8>) -> Result<(), String> {
    let helper = helper_path()?;
    leamp_core::privilege::run_helper_async(&helper, operation, &input)
        .await
        .map_err(|error| error.to_string())
}

/// Captured standard streams from one sibling CLI action.
struct CliOutput {
    stdout: String,
    stderr: String,
}

/// Resolves the sibling `leamp` executable next to the MCP binary.
fn cli_binary() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map_err(|error| error.to_string())
        .map(|executable| {
            executable.with_file_name(format!("leamp{}", std::env::consts::EXE_SUFFIX))
        })
}

/// Runs a sibling CLI action with owned cancellation and a bounded prompt.
async fn run_cli_output(arguments: &[&str], budget: Duration) -> Result<CliOutput, String> {
    let mut command = Command::new(cli_binary()?);
    command.args(arguments);
    let output = timeout(
        budget,
        leamp_core::process::output(&mut command, OUTPUT_CAP),
    )
    .await
    .map_err(|_elapsed| {
        "The action timed out. Refresh the current state before retrying.".to_owned()
    })?
    .map_err(|error| error.to_string())?;
    finish_cli_output(arguments, &output)
}

/// Checks a finished CLI action and converts its capped streams to text.
fn finish_cli_output(
    arguments: &[&str],
    output: &std::process::Output,
) -> Result<CliOutput, String> {
    let stdout = cap_output(&output.stdout);
    let stderr = cap_output(&output.stderr);
    if !output.status.success() {
        let message = stderr.trim();
        return Err(if message.is_empty() {
            format!(
                "leamp {} failed with {}",
                arguments.join(" "),
                output.status
            )
        } else {
            message.to_owned()
        });
    }
    Ok(CliOutput { stdout, stderr })
}

/// Runs a sibling CLI action, discarding its output on success.
async fn run_cli(arguments: &[&str]) -> Result<(), String> {
    run_cli_output(arguments, ACTION_TIMEOUT).await?;
    Ok(())
}

/// Finds the installed helper, falling back to a development build.
fn helper_path() -> Result<PathBuf, String> {
    let name = if cfg!(windows) {
        "leamp-helper.exe"
    } else {
        "leamp-helper"
    };
    #[cfg(not(windows))]
    {
        let installed = PathBuf::from("/usr/lib/leamp/leamp-helper");
        if installed.is_file() {
            return Ok(installed);
        }
    }
    let development = std::env::current_exe()
        .map_err(|error| format!("cannot locate the current binary: {error}"))?
        .with_file_name(name);
    if development.is_file() {
        return Ok(development);
    }
    Err("leamp-helper is missing; install the LEAMP package".to_owned())
}

/// Reads one required string argument.
fn required_string(arguments: &Value, key: &str) -> Result<String, String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing required string argument `{key}`"))
}

/// Reads one optional string argument, rejecting non-string values.
fn optional_string(arguments: &Value, key: &str) -> Result<Option<String>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

/// Reads one optional non-negative integer argument.
fn optional_u64(arguments: &Value, key: &str) -> Result<Option<u64>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a non-negative integer")),
        Some(_) => Err(format!("`{key}` must be a non-negative integer")),
    }
}

/// Reads one optional TCP port argument in the unprivileged range.
fn optional_port(arguments: &Value, key: &str) -> Result<Option<u16>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let port = value
                .as_u64()
                .filter(|port| (1024..=65535).contains(port))
                .and_then(|port| u16::try_from(port).ok())
                .ok_or_else(|| format!("`{key}` must be a port between 1024 and 65535"))?;
            Ok(Some(port))
        }
    }
}

/// Reads one optional boolean argument with a fallback, rejecting other types.
fn optional_bool(arguments: &Value, key: &str, fallback: bool) -> Result<bool, String> {
    Ok(optional_bool_strict(arguments, key)?.unwrap_or(fallback))
}

/// Reads one optional boolean argument, distinguishing it from omission.
fn optional_bool_strict(arguments: &Value, key: &str) -> Result<Option<bool>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("`{key}` must be a boolean")),
    }
}

/// Whether an argument was supplied with a non-null value.
fn is_supplied(arguments: &Value, key: &str) -> bool {
    arguments.get(key).is_some_and(|value| !value.is_null())
}

/// Reads an optional array of strings, rejecting other shapes.
fn string_array(arguments: &Value, key: &str) -> Result<Vec<String>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("`{key}` must be an array of strings"))
            })
            .collect(),
        Some(_) => Err(format!("`{key}` must be an array of strings")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> ExecutionSpec {
        ExecutionSpec {
            project_path: PathBuf::from("/tmp/example"),
            project_name: "example".into(),
            php: PathBuf::from("/opt/php"),
            composer_phar: Some(PathBuf::from("/opt/composer.phar")),
            node: Some(PathBuf::from("/opt/node")),
            npm_cli: Some(PathBuf::from("/opt/npm/bin/npm-cli.js")),
            shim_dir: PathBuf::from("/tmp/shims"),
            library_path: None,
            php_ini: Some(PathBuf::from("/tmp/php.ini")),
            php_settings_args: Vec::new(),
            environment: std::collections::BTreeMap::new(),
        }
    }

    fn temp_path(label: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("leamp-mcp-{label}-{}-{unique}", std::process::id()))
    }

    fn temp_paths(label: &str) -> (Paths, PathBuf) {
        let base = temp_path(label);
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        (paths, base)
    }

    #[test]
    fn definitions_cover_every_documented_tool() {
        let tools = definitions();
        let tools = tools.as_array().expect("definitions is an array");
        assert_eq!(tools.len(), 43);
        let find = |name: &str| {
            tools
                .iter()
                .find(|tool| tool["name"] == name)
                .unwrap_or_else(|| panic!("missing tool {name}"))
        };
        for tool in tools {
            assert!(
                tool["name"]
                    .as_str()
                    .is_some_and(|n| n.starts_with("leamp_"))
            );
            assert!(
                tool["description"]
                    .as_str()
                    .is_some_and(|d| !d.trim().is_empty())
            );
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
        for name in [
            "leamp_setup",
            "leamp_settings",
            "leamp_project_update",
            "leamp_shell_integration_status",
            "leamp_shell_integration_install",
            "leamp_shell_integration_remove",
            "leamp_xdebug",
            "leamp_cms_connection",
            "leamp_ca_repair",
            "leamp_ca_remove",
            "leamp_data_purge",
            "leamp_project_folders_list",
            "leamp_project_folder_create",
            "leamp_project_folder_update",
            "leamp_project_folder_delete",
            "leamp_project_folder_assign",
            "leamp_project_folder_unassign",
        ] {
            find(name);
        }
        assert_eq!(
            find("leamp_xdebug")["inputSchema"]["properties"]["action"]["enum"],
            json!(["on", "off", "toggle", "status"])
        );
        assert_eq!(
            find("leamp_cms_connection")["inputSchema"]["properties"]["action"]["enum"],
            json!(["preview", "apply", "remove", "rollback"])
        );
        assert_eq!(
            find("leamp_cms_connection")["inputSchema"]["properties"]["confirm"]["type"],
            "boolean"
        );
        for name in [
            "leamp_daemon_shutdown",
            "leamp_project_remove",
            "leamp_project_folder_delete",
            "leamp_shell_integration_remove",
            "leamp_ca_remove",
        ] {
            assert_eq!(
                find(name)["inputSchema"]["properties"]["confirm"]["type"],
                "boolean"
            );
            assert!(
                find(name)["inputSchema"]["required"]
                    .as_array()
                    .is_some_and(|required| required.iter().any(|key| key == "confirm"))
            );
        }
        assert_eq!(
            find("leamp_project_update")["inputSchema"]["properties"]["profile"]["enum"],
            json!([
                "genericphp",
                "laravel",
                "symfony",
                "drupal",
                "wordpress",
                "processwire"
            ])
        );
        assert!(
            find("leamp_status")["description"]
                .as_str()
                .is_some_and(|description| description.contains("setup_complete"))
        );
        assert!(
            find("leamp_daemon_start")["description"]
                .as_str()
                .is_some_and(|description| description.contains("30 seconds"))
        );
        assert!(
            find("leamp_project_add")["inputSchema"]["properties"]
                .get("profile")
                .is_some()
        );
    }

    #[test]
    fn composer_resolves_to_php_with_the_shared_phar() {
        let (program, prefix) = resolve_program(&spec(), "@composer").expect("composer resolves");
        assert_eq!(program, PathBuf::from("/opt/php"));
        assert_eq!(
            prefix,
            [
                OsString::from("-n"),
                OsString::from("-c"),
                OsString::from("/tmp/php.ini"),
                OsString::from("/opt/composer.phar"),
            ]
        );
    }

    #[test]
    fn npx_resolves_next_to_npm() {
        let mut spec = spec();
        spec.npm_cli = Some(PathBuf::from("/tmp/npm-cli.js"));
        let error = resolve_program(&spec, "@npx").expect_err("missing npx is rejected");
        assert!(error.contains("npx"));
    }

    #[test]
    fn arbitrary_programs_pass_through() {
        let (program, prefix) = resolve_program(&spec(), "git").expect("plain programs resolve");
        assert_eq!(program, PathBuf::from("git"));
        assert_eq!(prefix, Vec::<std::ffi::OsString>::new());
    }

    #[test]
    fn output_truncation_stays_on_character_boundaries() {
        let mut bytes = "è".repeat(OUTPUT_CAP).into_bytes();
        bytes.extend_from_slice(b"tail");
        let text = cap_output(&bytes);
        assert!(text.ends_with("(output truncated)"));
        assert!(text.len() <= OUTPUT_CAP + "\n… (output truncated)".len());
    }

    #[test]
    fn destructive_tools_require_confirmation() {
        require_confirm(&json!({ "confirm": true })).unwrap();
        let error = require_confirm(&json!({})).unwrap_err();
        assert!(error.contains("confirm"));
        require_confirm(&json!({ "confirm": "yes" })).unwrap_err();
        absolute_path(&json!({ "path": "relative.sql" }), "path").unwrap_err();
        #[cfg(windows)]
        let absolute = r"C:\Temp\demo.sql";
        #[cfg(not(windows))]
        let absolute = "/tmp/demo.sql";
        absolute_path(&json!({ "path": absolute }), "path").unwrap();
    }

    #[tokio::test]
    async fn lifecycle_tools_require_confirmation_before_side_effects() {
        for error in [
            daemon_shutdown(&json!({})).await.unwrap_err(),
            project_remove(&json!({ "name": "demo" }))
                .await
                .unwrap_err(),
            project_folder_delete(&json!({ "folder": "Work" })).unwrap_err(),
            shell_integration_remove(&json!({})).await.unwrap_err(),
            cms_connection(&json!({ "project": "demo", "action": "apply" }))
                .await
                .unwrap_err(),
            cms_connection(&json!({ "project": "demo", "action": "remove" }))
                .await
                .unwrap_err(),
            cms_connection(&json!({ "project": "demo", "action": "rollback" }))
                .await
                .unwrap_err(),
        ] {
            assert!(error.contains("confirm"), "{error}");
        }
        let error = cms_connection(&json!({ "project": "demo", "action": "explode" }))
            .await
            .unwrap_err();
        assert!(error.contains("unknown CMS connection action"), "{error}");
        let error = xdebug(&json!({ "project": "demo", "action": "explode" }))
            .await
            .unwrap_err();
        assert!(error.contains("unknown xdebug action"), "{error}");
    }

    #[test]
    fn application_profile_names_match_the_schema() {
        assert_eq!(parse_profile("genericphp").unwrap(), Profile::GenericPhp);
        assert_eq!(parse_profile("laravel").unwrap(), Profile::Laravel);
        assert_eq!(parse_profile("symfony").unwrap(), Profile::Symfony);
        assert_eq!(parse_profile("drupal").unwrap(), Profile::Drupal);
        assert_eq!(parse_profile("wordpress").unwrap(), Profile::Wordpress);
        assert_eq!(parse_profile("processwire").unwrap(), Profile::ProcessWire);
        assert!(parse_profile("generic").unwrap_err().contains("profile"));
        assert_eq!(parse_database("none").unwrap(), Database::None);
    }

    #[test]
    fn update_options_preserve_explicit_false_and_validate_combinations() {
        assert_eq!(
            parse_update_options(&json!({})).unwrap(),
            UpdateOptions::default()
        );

        let options = parse_update_options(&json!({
            "profile": "symfony",
            "mail": false,
            "autostart": false,
            "supervisor": false,
            "clear_cron": true,
            "cron_preset": false
        }))
        .unwrap();
        assert_eq!(options.profile, Some(Profile::Symfony));
        assert_eq!(options.mail, Some(false));
        assert_eq!(options.autostart, Some(false));
        assert_eq!(options.supervisor, SupervisorUpdate::Disable);
        assert!(options.clear_cron);
        assert!(!options.cron_preset);
        assert_ne!(options, UpdateOptions::default());

        let options = parse_update_options(&json!({
            "supervisor_command": ["@php", "artisan", "queue:work"],
            "supervisor_args": ["--queue=high"],
            "cron": ["*/5 * * * * @php artisan schedule:run"]
        }))
        .unwrap();
        assert_eq!(
            options.supervisor,
            SupervisorUpdate::Command(vec![
                "@php".into(),
                "artisan".into(),
                "queue:work".into(),
                "--queue=high".into(),
            ])
        );
        let cron = options.cron.expect("cron lines are parsed");
        assert_eq!(cron.len(), 1);
        assert_eq!(cron[0].schedule, "*/5 * * * *");

        let options = parse_update_options(&json!({
            "additional_domains": ["www.demo.test", "shop.demo.test"],
            "memory_limit": "1G",
            "upload_max_filesize": "128M",
            "post_max_size": "256M",
            "max_execution_time": 120,
            "display_errors": false,
            "xdebug": false
        }))
        .unwrap();
        assert_eq!(
            options.additional_domains,
            Some(vec!["www.demo.test".into(), "shop.demo.test".into()])
        );
        assert_eq!(options.php_settings.memory_limit.as_deref(), Some("1G"));
        assert_eq!(options.php_settings.display_errors, Some(false));
        assert_eq!(options.xdebug, Some(false));
        let clear = parse_update_options(&json!({ "additional_domains": [] })).unwrap();
        assert_eq!(clear.additional_domains, Some(Vec::new()));
        let error = parse_update_options(&json!({ "max_execution_time": 90_000 })).unwrap_err();
        assert!(error.contains("max_execution_time"), "{error}");
        let error =
            parse_update_options(&json!({ "additional_domains": "www.demo.test" })).unwrap_err();
        assert!(error.contains("additional_domains"), "{error}");

        let error = parse_update_options(&json!({ "supervisor_args": ["--flag"] })).unwrap_err();
        assert!(error.contains("supervisor_command"));
        let error = parse_update_options(&json!({
            "supervisor": false,
            "supervisor_command": ["worker"]
        }))
        .unwrap_err();
        assert!(error.contains("supervisor"));
        let error = parse_update_options(&json!({ "supervisor_command": [] })).unwrap_err();
        assert!(error.contains("supervisor_command"));
        let error = parse_update_options(&json!({ "clear_cron": true, "cron": [] })).unwrap_err();
        assert!(error.contains("clear_cron"));
        let error =
            parse_update_options(&json!({ "clear_cron": true, "cron_preset": true })).unwrap_err();
        assert!(error.contains("clear_cron"));
        let error = parse_update_options(&json!({ "mail": "no" })).unwrap_err();
        assert!(error.contains("boolean"));
        let error = parse_update_options(&json!({ "profile": "unknown" })).unwrap_err();
        assert!(error.contains("profile"));
    }

    #[tokio::test]
    async fn project_add_and_update_reject_invalid_arguments_before_daemon() {
        let error = project_add(&json!({
            "path": "/tmp",
            "supervisor_args": ["--flag"]
        }))
        .await
        .unwrap_err();
        assert!(error.contains("supervisor_command"));
        let error = project_add(&json!({ "path": "/tmp", "mail": "false" }))
            .await
            .unwrap_err();
        assert!(error.contains("boolean"), "{error}");
        let error = project_add(&json!({ "path": "/tmp", "name": 7 }))
            .await
            .unwrap_err();
        assert!(error.contains("string"), "{error}");
        let error = project_add(&json!({ "path": "   " })).await.unwrap_err();
        assert!(error.contains("path"));
        let error = project_update(&json!({ "name": "demo" }))
            .await
            .unwrap_err();
        assert!(error.contains("no project settings"));
        let error = project_update(&json!({
            "name": "demo",
            "supervisor_args": ["--flag"]
        }))
        .await
        .unwrap_err();
        assert!(error.contains("supervisor_command"));
        let error = project_remove(&json!({
            "name": "demo",
            "confirm": true,
            "sync_hosts": "false"
        }))
        .await
        .unwrap_err();
        assert!(error.contains("boolean"), "{error}");
        let demo_sql = if cfg!(windows) {
            r"C:\Temp\demo.sql"
        } else {
            "/tmp/demo.sql"
        };
        let error = database_import(&json!({
            "name": "demo",
            "source": demo_sql,
            "confirm": true,
            "no_drop": "true"
        }))
        .await
        .unwrap_err();
        assert!(error.contains("boolean"), "{error}");
        let error = database_export(&json!({
            "name": "demo",
            "destination": demo_sql,
            "overwrite": 1
        }))
        .await
        .unwrap_err();
        assert!(error.contains("boolean"), "{error}");
        let error = database_snapshot_restore(&json!({
            "name": "demo",
            "confirm": true,
            "latest": "true"
        }))
        .await
        .unwrap_err();
        assert!(error.contains("boolean"), "{error}");
        let error = project_exec(&json!({
            "name": "demo",
            "command": ["@php", "-v"],
            "timeout_seconds": "5"
        }))
        .await
        .unwrap_err();
        assert!(error.contains("integer"), "{error}");
        let error = logs(&json!({ "file": "demo.log", "lines": "5" })).unwrap_err();
        assert!(error.contains("integer"), "{error}");
    }

    fn save_test_project(paths: &Paths, base: &std::path::Path, name: &str) -> Project {
        let root = base.join(name);
        std::fs::create_dir_all(root.join("public")).unwrap();
        let input: NewProject = serde_json::from_value(json!({
            "path": root,
            "name": name,
            "hostname": format!("{name}.test"),
            "autostart": false,
        }))
        .unwrap();
        let project = Project::from_new(input, &GlobalConfig::default()).unwrap();
        leamp_core::projects::save(paths, &project).unwrap();
        project
    }

    #[test]
    fn folder_tools_manage_local_metadata_without_daemon() {
        let (paths, base) = temp_paths("folders");
        paths.create().unwrap();
        let first = save_test_project(&paths, &base, "alpha");
        let second = save_test_project(&paths, &base, "beta");

        let created: Value = serde_json::from_str(
            &project_folder_create_for(&paths, &json!({ "name": " Work ", "projects": ["alpha"] }))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(created["name"], "Work");
        assert_eq!(created["projects"], json!(["alpha"]));
        assert!(created["id"].as_str().is_some());

        let listed: Value =
            serde_json::from_str(&project_folders_list_for(&paths).unwrap()).unwrap();
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["projects"], json!(["alpha"]));

        let updated: Value = serde_json::from_str(
            &project_folder_update_for(
                &paths,
                &json!({ "folder": "work", "name": "Projects", "projects": ["beta"] }),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(updated["name"], "Projects");
        assert_eq!(updated["projects"], json!(["beta"]));

        let assigned: Value = serde_json::from_str(
            &project_folder_assign_for(
                &paths,
                &json!({ "project": "alpha", "folder": "Projects" }),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(assigned["projects"], json!(["alpha", "beta"]));

        let unassigned: Value = serde_json::from_str(
            &project_folder_unassign_for(&paths, &json!({ "project": "alpha" })).unwrap(),
        )
        .unwrap();
        assert_eq!(unassigned, json!({ "project": "alpha", "folder": null }));
        let listed: Value =
            serde_json::from_str(&project_folders_list_for(&paths).unwrap()).unwrap();
        assert_eq!(listed[0]["projects"], json!(["beta"]));

        let deleted: Value = serde_json::from_str(
            &project_folder_delete_for(&paths, &json!({ "folder": "Projects" })).unwrap(),
        )
        .unwrap();
        assert_eq!(deleted["name"], "Projects");
        assert_eq!(
            serde_json::from_str::<Value>(&project_folders_list_for(&paths).unwrap()).unwrap(),
            json!([])
        );
        assert_eq!(leamp_core::projects::load(&paths).unwrap().len(), 2);
        assert_eq!(first.id, projects_id(&paths, "alpha"));
        assert_eq!(second.id, projects_id(&paths, "beta"));

        assert!(
            project_folder_create_for(&paths, &json!({ "name": "Empty", "projects": ["missing"] }))
                .unwrap_err()
                .contains("missing")
        );
        assert!(
            project_folder_update_for(&paths, &json!({ "folder": "Missing", "name": "X" }))
                .unwrap_err()
                .contains("folder not found")
        );
        assert!(
            project_folder_update_for(&paths, &json!({ "folder": "Missing" }))
                .unwrap_err()
                .contains("no folder changes")
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    fn projects_id(paths: &Paths, name: &str) -> Uuid {
        leamp_core::projects::load(paths)
            .unwrap()
            .into_iter()
            .find(|project| project.name == name)
            .unwrap()
            .id
    }

    #[test]
    fn home_paths_expand_only_a_leading_tilde() {
        assert_eq!(
            expand_home_path("/tmp/demo").unwrap(),
            PathBuf::from("/tmp/demo")
        );
        if let Some(home) = std::env::var_os("HOME") {
            assert_eq!(
                expand_home_path("~/demo").unwrap(),
                PathBuf::from(home).join("demo")
            );
        } else {
            assert!(expand_home_path("~/demo").unwrap_err().contains("HOME"));
        }
        assert!(expand_home_path("  ").unwrap_err().contains("path"));
    }

    #[test]
    fn settings_are_read_without_creating_or_modifying_config() {
        let (paths, base) = temp_paths("settings");
        let output = settings_for(&paths).unwrap();
        let value: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["configured"], false);
        assert_eq!(value["settings"]["schema_version"], 1);
        assert_eq!(value["settings"]["general"]["domain_suffix"], "dev");
        assert!(!paths.config.join("config.toml").exists());
        assert!(!setup_complete(&paths));

        std::fs::create_dir_all(&paths.config).unwrap();
        let config = "schema_version = 1\n\n[general]\ndomain_suffix = \"test\"\nhttps = true\nautostart = false\n\n[defaults]\nweb_server = \"nginx\"\nphp = \"8.5\"\ndatabase = \"none\"\ncache = \"none\"\ncomposer = \"2\"\nnode = \"24\"\n";
        std::fs::write(paths.config.join("config.toml"), config).unwrap();
        leamp_core::certificate::CaPaths::new(&paths)
            .ensure_ca()
            .unwrap();
        leamp_core::mark_setup_required(&paths).unwrap();
        assert!(!setup_complete(&paths));
        leamp_core::mark_setup_complete(&paths).unwrap();
        assert!(setup_complete(&paths));
        let output = settings_for(&paths).unwrap();
        let value: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["configured"], true);
        assert_eq!(value["settings"]["general"]["domain_suffix"], "test");

        std::fs::write(paths.config.join("config.toml"), "invalid = [").unwrap();
        let error = settings_for(&paths).unwrap_err();
        assert!(error.contains("cannot read LEAMP settings"), "{error}");
        assert_eq!(
            std::fs::read_to_string(paths.config.join("config.toml")).unwrap(),
            "invalid = ["
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn shell_integration_status_contract_is_parsed_and_validated() {
        let text = r#"{"shim_dir":"/tmp/shims","shims_installed":true,"missing_tools":[],"path_active":false,"shell_configured":true,"shell_file":"/home/user/.bashrc"}"#;
        let status = parse_shell_integration_status(text).unwrap();
        assert_eq!(status.shim_dir, PathBuf::from("/tmp/shims"));
        assert!(status.shims_installed);
        assert_eq!(status.missing_tools, Vec::<String>::new());
        assert!(!status.path_active);
        assert!(status.shell_configured);
        assert_eq!(status.shell_file, Some(PathBuf::from("/home/user/.bashrc")));
        let error = parse_shell_integration_status("not json").unwrap_err();
        assert!(error.contains("shell integration status"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn status_preserves_daemon_structured_errors() {
        let base = std::path::PathBuf::from("/tmp").join(format!(
            "lm-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = Paths {
            config: base.join("c"),
            data: base.join("d"),
            state: base.join("s"),
            runtime: base.join("r"),
        };
        paths.create().unwrap();
        let listener = tokio::net::UnixListener::bind(paths.socket()).unwrap();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 512];
            let _ = stream.read(&mut buffer).await;
            let envelope = leamp_core::Envelope {
                version: leamp_core::PROTOCOL_VERSION,
                payload: Response::Error {
                    code: "ServiceStartFailed".into(),
                    message: "upstream detail".into(),
                },
            };
            let mut encoded = serde_json::to_vec(&envelope).unwrap();
            encoded.push(b'\n');
            stream.write_all(&encoded).await.unwrap();
        });
        let error = status_for(&paths).await.unwrap_err();
        assert_eq!(error, "ServiceStartFailed: upstream detail");
        server.await.unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn daemon_status_reply_extends_the_silence_deadline() {
        let mut deadline = tokio::time::Instant::now() + STARTUP_SILENCE_TIMEOUT;
        let original = deadline;
        tokio::time::sleep(Duration::from_millis(10)).await;
        note_daemon_reply(&mut deadline);
        assert!(deadline > original);
        let remaining = deadline - tokio::time::Instant::now();
        assert!(remaining <= STARTUP_SILENCE_TIMEOUT);
        assert!(
            remaining
                > STARTUP_SILENCE_TIMEOUT
                    .checked_sub(Duration::from_secs(1))
                    .unwrap()
        );
    }

    #[test]
    fn data_purge_requires_confirmation_except_for_dry_runs() {
        assert_eq!(
            data_purge_arguments(&json!({ "dry_run": true })).unwrap(),
            ["data", "purge", "--dry-run"]
        );
        assert!(
            data_purge_arguments(&json!({}))
                .unwrap_err()
                .contains("confirm"),
            "actual purge must require confirm: true"
        );
        assert_eq!(
            data_purge_arguments(&json!({ "confirm": true })).unwrap(),
            ["data", "purge", "--yes"]
        );
    }

    #[test]
    fn argument_helpers_validate_shapes() {
        let arguments = json!({ "name": "demo", "flag": true, "items": ["a", "b"] });
        assert_eq!(required_string(&arguments, "name").unwrap(), "demo");
        let _ = required_string(&arguments, "missing").unwrap_err();
        assert!(optional_bool(&arguments, "flag", false).unwrap());
        let _ = optional_bool(&json!({ "flag": "true" }), "flag", false).unwrap_err();
        let _ = optional_bool(&json!({ "flag": 1 }), "flag", false).unwrap_err();
        assert_eq!(
            optional_string(&json!({ "name": "demo" }), "name").unwrap(),
            Some("demo".into())
        );
        assert_eq!(optional_string(&json!({}), "name").unwrap(), None);
        let _ = optional_string(&json!({ "name": 4 }), "name").unwrap_err();
        assert_eq!(
            optional_u64(&json!({ "lines": 5 }), "lines").unwrap(),
            Some(5)
        );
        assert_eq!(optional_u64(&json!({}), "lines").unwrap(), None);
        let _ = optional_u64(&json!({ "lines": -1 }), "lines").unwrap_err();
        let _ = optional_u64(&json!({ "lines": "5" }), "lines").unwrap_err();
        assert_eq!(string_array(&arguments, "items").unwrap(), ["a", "b"]);
        let _ = string_array(&json!({ "items": [1] }), "items").unwrap_err();
        assert_eq!(
            string_array(&json!({}), "items").unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            optional_port(&json!({ "port": 18_000 }), "port").unwrap(),
            Some(18_000)
        );
        assert_eq!(optional_port(&json!({}), "port").unwrap(), None);
        let _ = optional_port(&json!({ "port": 80 }), "port").unwrap_err();
        let _ = optional_port(&json!({ "port": "18000" }), "port").unwrap_err();
    }
}
