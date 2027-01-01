mod brand;
mod icons;
mod lang;
mod requests;
mod theme;
mod tray;
mod widgets;

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use icons::Icon;
use lang::Lang;
use leamp_core::{
    CaStatus, Cache, DaemonPhase, Database, GlobalConfig, LeampError, NewProject, Paths,
    PhpSettings, Profile, Project, ProjectFolder, ProjectFolders, ProjectStatus, Request, Response,
    ShellIntegrationStatus, Status, SupervisorConfig, Uuid, WebServer, XdebugAction, XdebugState,
    cms::CmsConnectionReport,
    database::{DatabaseOperationResult, DatabaseSnapshot, SnapshotSelector},
    default_supervisor_command, detect_profile,
    logs::{LogEntry, LogTail},
    project_folders::validate_folder_name,
    sanitize_name, send_request,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use theme::{
    ACCENT_SOFT, ACCENT_SOFT_PRESSED, ACCENT_TEXT, BANNER_TITLE_SIZE, BODY_SIZE, BORDER,
    BORDER_STRONG, CANVAS, CHIP_HEIGHT, DANGER, DANGER_SOFT, FOCUS, INK, INK_MUTED, LABEL_SIZE,
    MONO_SIZE, NAV, NAV_MUTED, RADIUS_CARD, RADIUS_CONTROL, RAIL_WIDTH, SECTION_TITLE_SIZE,
    SMALL_SIZE, STATUS_OFF, SUCCESS, SUCCESS_SOFT, SURFACE, SURFACE_HOVER, SURFACE_MUTED, WARNING,
    configure_style, medium_family, strong_family,
};
use tray::{Tray, TrayCommand};
use widgets::{
    CalloutKind, Pill, PillKind, callout, card_frame, centered_cell, centered_row,
    centered_wrapped_row, check_row, compact_row, empty_card, focus_ring, form_label,
    grid_form_label, icon_button, icon_tile, medium, multi_line_field, page_header, rail_item,
    recovery_chip, recovery_chip_with_note, section_heading, service_chip, single_line_field,
    state_chip, state_chip_width, state_chip_with_note, status_mark, strong, text_height,
    truncate_middle, truncate_middle_to_width, wrapped_text_height,
};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// How long an informational toast stays visible before it fades out.
const TOAST_LIFETIME: Duration = Duration::from_secs(4);
/// How long the window may sit idle before the status refreshes again.
const REFRESH_INTERVAL: Duration = Duration::from_secs(3);
/// Duration in seconds of the cross-fade applied when the centered view changes.
const VIEW_FADE_SECONDS: f32 = 0.16;
/// Repaint cadence while the view cross-fade is still running.
const FADE_REPAINT_INTERVAL: Duration = Duration::from_millis(16);
/// Repaint cadence once the interface is fully settled.
const IDLE_REPAINT_INTERVAL: Duration = Duration::from_millis(250);
/// Reply budget for interactive daemon requests such as start or stop.
const DAEMON_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// Reply budget for background refreshes that must not block the UI.
const DAEMON_BACKGROUND_TIMEOUT: Duration = Duration::from_secs(5);
/// Reply budget for database dumps, restores, exports, and imports. Large
/// databases can legitimately run for hours; the daemon enforces its own
/// engine-level timeout.
const DAEMON_DATABASE_TIMEOUT: Duration = Duration::from_hours(6);
/// How long the daemon may stay silent while starting before the desktop gives
/// up. A live daemon answering `ready = false` keeps making progress, so its
/// restoration time is not capped by a fixed startup budget.
const STARTUP_SILENCE_TIMEOUT: Duration = Duration::from_secs(30);

/// Project name column in the wide ledger.
const LEDGER_NAME_WIDTH: f32 = 132.0;
/// Domain and source path column in the wide ledger.
const LEDGER_DOMAIN_WIDTH: f32 = 142.0;
/// Database and cache column in the wide ledger.
const LEDGER_SERVICES_WIDTH: f32 = 102.0;
/// Minimum project state column in the wide ledger.
const LEDGER_STATE_MIN_WIDTH: f32 = 88.0;
/// Horizontal gap between ledger columns.
const LEDGER_GAP: f32 = 8.0;
/// Space reserved for every lifecycle, folder and edit action in a running row.
const LEDGER_ACTIONS_WIDTH: f32 = 436.0;
/// Height of the spinner row shown while a project changes state.
const LEDGER_TRANSITION_HEIGHT: f32 = 20.0;

fn main() -> eframe::Result {
    let placement = Paths::discover()
        .ok()
        .and_then(|paths| WindowPlacement::load(&paths.config));
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1_280.0, 800.0])
        .with_min_inner_size([840.0, 560.0])
        .with_icon(brand::icon_data());
    if let Some(placement) = placement {
        viewport = viewport.with_position([placement.x, placement.y]);
        if placement.maximized {
            viewport = viewport.with_maximized(true);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "LEAMP",
        options,
        Box::new(move |context| Ok(Box::new(LeampApp::new(context, placement.is_none())))),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WindowPlacement {
    x: f32,
    y: f32,
    maximized: bool,
}

impl WindowPlacement {
    fn load(config: &Path) -> Option<Self> {
        let text = fs::read_to_string(config.join("gui-window")).ok()?;
        let mut fields = text.split_whitespace();
        let x: f32 = fields.next()?.parse().ok()?;
        let y: f32 = fields.next()?.parse().ok()?;
        let maximized = fields.next() == Some("1");
        (x.is_finite() && y.is_finite()).then_some(Self { x, y, maximized })
    }

    fn save(self, config: &Path) -> std::io::Result<()> {
        fs::create_dir_all(config)?;
        fs::write(
            config.join("gui-window"),
            format!("{:.1} {:.1} {}\n", self.x, self.y, u8::from(self.maximized)),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Projects,
    AddProject,
    EditProject,
    Logs,
    Settings,
}

/// Which CMS connection block action awaits confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CmsOperation {
    Apply,
    Remove,
    Rollback,
}

/// Reachability and in-flight lifecycle of the local daemon.
///
/// This used to be spread across `Connection`, a parallel `daemon_online`
/// boolean and an `Option<DaemonTransition>`, which allowed contradictory
/// combinations. Every transition now goes through the reducer below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DaemonState {
    /// The first status probe has not answered yet.
    Checking,
    /// The last status probe succeeded.
    Running,
    /// The last status probe failed and the daemon was not explicitly stopped.
    Unavailable,
    /// The user stopped the daemon and shutdown was confirmed.
    Stopped,
    /// `leamp setup` is running.
    SettingUp,
    /// `leamp start` is running.
    Starting,
    /// A shutdown request is in flight.
    Stopping,
}

impl DaemonState {
    /// Whether the daemon is reachable for interactive requests.
    ///
    /// A shutdown in flight still counts as online: the process is alive until
    /// the request completes.
    fn is_online(self) -> bool {
        matches!(self, Self::Running | Self::Stopping)
    }

    /// Whether a lifecycle command is already in flight.
    fn is_busy(self) -> bool {
        matches!(self, Self::SettingUp | Self::Starting | Self::Stopping)
    }

    /// Applies a successful, ready status probe.
    fn after_status_ok(self) -> Self {
        match self {
            Self::Stopping | Self::SettingUp => self,
            _ => Self::Running,
        }
    }

    /// Applies a status probe that answered before restoration finished.
    fn after_status_not_ready(self) -> Self {
        match self {
            Self::Stopping | Self::SettingUp => self,
            _ => Self::Starting,
        }
    }

    /// Applies the lifecycle phase reported by a serving daemon.
    ///
    /// Older daemons omit the phase; callers then use the `ready` fallback.
    fn after_phase(self, phase: DaemonPhase) -> Self {
        if self == Self::SettingUp {
            return self;
        }
        match phase {
            DaemonPhase::Restoring => match self {
                Self::Stopping => self,
                _ => Self::Starting,
            },
            DaemonPhase::Serving => match self {
                Self::Stopping => self,
                _ => Self::Running,
            },
            DaemonPhase::Stopping => Self::Stopping,
            DaemonPhase::Stopped => Self::Stopped,
        }
    }

    /// Applies a failed status probe without cancelling an explicit stop.
    fn after_status_error(self) -> Self {
        match self {
            Self::Stopped | Self::SettingUp | Self::Starting | Self::Stopping => self,
            Self::Checking | Self::Running | Self::Unavailable => Self::Unavailable,
        }
    }

    /// Applies the result of the `leamp start` command.
    fn after_start_ok(self) -> Self {
        if self == Self::Starting {
            Self::Checking
        } else {
            self
        }
    }

    /// Applies a failed `leamp start` command.
    fn after_start_error(self) -> Self {
        if self == Self::Starting {
            Self::Unavailable
        } else {
            self
        }
    }

    /// Applies a failed `leamp setup` command.
    fn after_setup_error(self) -> Self {
        if self == Self::SettingUp {
            Self::Unavailable
        } else {
            self
        }
    }

    /// Applies a successful shutdown reply.
    fn after_stop_ok(self) -> Self {
        if self == Self::Stopping {
            Self::Stopped
        } else {
            self
        }
    }

    /// Applies a shutdown reply that reached the daemon but was rejected.
    fn after_stop_rejected(self) -> Self {
        if self == Self::Stopping {
            Self::Running
        } else {
            self
        }
    }

    /// Applies a transport failure while shutting down.
    fn after_stop_error(self) -> Self {
        if self == Self::Stopping {
            Self::Unavailable
        } else {
            self
        }
    }
}

#[derive(Clone, Copy)]
enum ProjectTransition {
    Starting,
    Stopping,
    Restarting,
}

/// Where a failed request came from, which changes how the daemon state reacts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FailureSource {
    /// The request never reached the daemon (transport failure or timeout).
    Transport,
    /// The daemon answered with a structured error.
    Daemon,
}

enum TrayState {
    Uninitialized,
    Unavailable,
    Ready(Tray),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayQuitState {
    Idle,
    Pending,
    ShutdownRequested,
}

#[derive(Clone)]
enum Action {
    RefreshStatus,
    LoadProjects,
    LoadCa,
    LoadShellIntegration,
    Setup,
    InstallCa,
    InstallShellIntegration,
    RemoveShellIntegration,
    StartDaemon,
    Shutdown,
    AddProject,
    UpdateProject(String),
    SyncHosts,
    StartProject,
    StopProject,
    RestartProject,
    RemoveProject,
    LoadEnvironment(String),
    LoadSnapshots(String),
    LoadXdebug(String),
    SetXdebug(String),
    LoadCms(String),
    Cms(String),
    DatabaseCreate(String),
    DatabaseRestore(String),
    DatabaseDelete(String),
    DatabaseCleanup(String),
    DatabaseExport(String),
    DatabaseImport(String),
}

impl Action {
    fn query(&self) -> Option<requests::Query> {
        Some(match self {
            Self::RefreshStatus => requests::Query::Status,
            Self::LoadProjects => requests::Query::Projects,
            Self::LoadCa => requests::Query::Certificate,
            Self::LoadShellIntegration => requests::Query::ShellIntegration,
            Self::LoadEnvironment(name) => requests::Query::Environment(name.clone()),
            Self::LoadSnapshots(name) => requests::Query::Snapshots(name.clone()),
            Self::LoadXdebug(name) => requests::Query::Xdebug(name.clone()),
            Self::LoadCms(name) => requests::Query::CmsConnection(name.clone()),
            _ => return None,
        })
    }

    fn background(&self) -> bool {
        matches!(
            self,
            Self::RefreshStatus
                | Self::LoadProjects
                | Self::LoadCa
                | Self::LoadShellIntegration
                | Self::LoadEnvironment(_)
                | Self::LoadSnapshots(_)
                | Self::LoadXdebug(_)
                | Self::LoadCms(_)
        )
    }

    /// Engine work may outlive the ordinary interactive reply budget.
    fn database(&self) -> bool {
        matches!(
            self,
            Self::DatabaseCreate(_)
                | Self::DatabaseRestore(_)
                | Self::DatabaseDelete(_)
                | Self::DatabaseCleanup(_)
                | Self::DatabaseExport(_)
                | Self::DatabaseImport(_)
        )
    }

    fn timeout(&self) -> Duration {
        if self.database() {
            DAEMON_DATABASE_TIMEOUT
        } else if self.background() {
            DAEMON_BACKGROUND_TIMEOUT
        } else {
            DAEMON_REQUEST_TIMEOUT
        }
    }

    /// Project owning a database operation, used to refresh its snapshot list.
    fn database_project(&self) -> Option<&str> {
        match self {
            Self::DatabaseCreate(name)
            | Self::DatabaseRestore(name)
            | Self::DatabaseDelete(name)
            | Self::DatabaseCleanup(name)
            | Self::DatabaseExport(name)
            | Self::DatabaseImport(name) => Some(name),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum DatabaseConfirm {
    Restore {
        project: String,
        name: String,
        selector: SnapshotSelector,
    },
    Delete {
        project: String,
        name: String,
        selector: SnapshotSelector,
    },
    Cleanup {
        project: String,
    },
}

#[derive(Clone)]
enum DatabaseDialog {
    Export {
        project: String,
        path: String,
        force: bool,
    },
    Import {
        project: String,
        path: String,
        no_drop: bool,
        safety: bool,
    },
}

#[derive(Clone)]
struct FolderDialog {
    folder_id: Option<Uuid>,
    original_name: Option<String>,
    original_projects: BTreeSet<Uuid>,
    name: String,
    projects: BTreeSet<Uuid>,
    error: Option<String>,
}

enum GuiEvent {
    Response {
        ticket: requests::Ticket,
        action: Action,
        result: Box<Result<Response, String>>,
    },
    Command {
        ticket: requests::Ticket,
        action: Action,
        result: Result<String, String>,
    },
    BrowserError(String),
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent connection, confirmation and window-state flags"
)]
struct LeampApp {
    paths: Option<Paths>,
    sender: Sender<GuiEvent>,
    receiver: Receiver<GuiEvent>,
    view: View,
    lang: Lang,
    daemon: DaemonState,
    startup_deadline: Option<Instant>,
    status: Option<Status>,
    ca: Option<CaStatus>,
    projects: Vec<ProjectStatus>,
    projects_loaded: bool,
    projects_live: bool,
    projects_error: Option<String>,
    ca_error: Option<String>,
    shell_integration: Option<ShellIntegrationStatus>,
    shell_integration_error: Option<String>,
    mcp_path: Option<PathBuf>,
    project_search: String,
    folders: ProjectFolders,
    folders_error: Option<String>,
    selected_folder: Option<Uuid>,
    folder_dialog: Option<FolderDialog>,
    folder_delete_confirmation: Option<Uuid>,
    form: AddProjectForm,
    edit_project: Option<Project>,
    queued_add: Option<NewProject>,
    picker: Option<DirectoryPicker>,
    remove_confirmation: Option<String>,
    remove_confirmation_id: Option<String>,
    shell_remove_confirmation: bool,
    stop_confirmation: bool,
    details: Option<String>,
    details_id: Option<String>,
    environment: Option<BTreeMap<String, String>>,
    environment_error: Option<String>,
    database_for: Option<String>,
    database_snapshots: Vec<DatabaseSnapshot>,
    database_loaded: bool,
    database_error: Option<String>,
    database_name: String,
    database_safety: bool,
    database_dialog: Option<DatabaseDialog>,
    database_dialog_error: Option<String>,
    database_confirm: Option<DatabaseConfirm>,
    xdebug_for: Option<String>,
    xdebug_state: Option<XdebugState>,
    xdebug_error: Option<String>,
    cms_for: Option<String>,
    cms_report: Option<CmsConnectionReport>,
    cms_error: Option<String>,
    cms_confirm: Option<(String, CmsOperation)>,
    logs_loaded: bool,
    logs: Vec<LogEntry>,
    logs_error: Option<String>,
    log_file: Option<String>,
    log_tail: Option<LogTail>,
    log_tail_error: Option<String>,
    log_lines: usize,
    notice: Option<Notice>,
    requests: requests::Requests,
    ca_refresh_pending: bool,
    shell_refresh_pending: bool,
    project_transition: Option<(String, ProjectTransition)>,
    restart_after_hosts_sync: Option<String>,
    last_refresh: Instant,
    last_view: View,
    view_changed_at: Option<Instant>,
    tray: TrayState,
    tray_sender: Sender<TrayCommand>,
    tray_receiver: Receiver<TrayCommand>,
    tray_quit: TrayQuitState,
    quit_requested: bool,
    reveal_window: bool,
    center_on_first_frame: bool,
    brand_texture: Option<egui::TextureHandle>,
    logo_texture: Option<egui::TextureHandle>,
    repaint: Option<egui::Context>,
}

impl LeampApp {
    fn new(context: &eframe::CreationContext<'_>, center_on_first_frame: bool) -> Self {
        configure_style(&context.egui_ctx);
        let (paths, notice) = match Paths::discover() {
            Ok(paths) => (Some(paths), None),
            Err(error) => (None, Some(Notice::error(error.to_string()))),
        };
        let lang = paths
            .as_ref()
            .map_or_else(Lang::default, |paths| Lang::load(&paths.config));
        let mut app = Self::state(paths, lang, notice);
        app.center_on_first_frame = center_on_first_frame;
        app.brand_texture = brand::icon_texture(&context.egui_ctx);
        app.logo_texture = brand::logo_texture(&context.egui_ctx);
        app.repaint = Some(context.egui_ctx.clone());
        app.load_local_projects();
        app.refresh_all();
        app.refresh_shell_integration();
        app
    }

    fn state(paths: Option<Paths>, lang: Lang, notice: Option<Notice>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (tray_sender, tray_receiver) = mpsc::channel();
        Self {
            paths,
            lang,
            sender,
            receiver,
            view: View::Projects,
            daemon: DaemonState::Checking,
            startup_deadline: None,
            status: None,
            ca: None,
            projects: Vec::new(),
            projects_loaded: false,
            projects_live: false,
            projects_error: None,
            ca_error: None,
            shell_integration: None,
            shell_integration_error: None,
            mcp_path: find_program("leamp-mcp"),
            project_search: String::new(),
            folders: ProjectFolders::default(),
            folders_error: None,
            selected_folder: None,
            folder_dialog: None,
            folder_delete_confirmation: None,
            form: AddProjectForm::default(),
            edit_project: None,
            queued_add: None,
            picker: None,
            remove_confirmation: None,
            remove_confirmation_id: None,
            shell_remove_confirmation: false,
            stop_confirmation: false,
            details: None,
            details_id: None,
            environment: None,
            environment_error: None,
            database_for: None,
            database_snapshots: Vec::new(),
            database_loaded: false,
            database_error: None,
            database_name: String::new(),
            database_safety: true,
            database_dialog: None,
            database_dialog_error: None,
            database_confirm: None,
            xdebug_for: None,
            xdebug_state: None,
            xdebug_error: None,
            cms_for: None,
            cms_report: None,
            cms_error: None,
            cms_confirm: None,
            logs_loaded: false,
            logs: Vec::new(),
            logs_error: None,
            log_file: None,
            log_tail: None,
            log_tail_error: None,
            log_lines: 200,
            notice,
            requests: requests::Requests::default(),
            ca_refresh_pending: false,
            shell_refresh_pending: false,
            project_transition: None,
            restart_after_hosts_sync: None,
            last_refresh: Instant::now(),
            last_view: View::Projects,
            view_changed_at: None,
            tray: TrayState::Uninitialized,
            tray_sender,
            tray_receiver,
            tray_quit: TrayQuitState::Idle,
            quit_requested: false,
            reveal_window: false,
            center_on_first_frame: false,
            brand_texture: None,
            logo_texture: None,
            repaint: None,
        }
    }

    fn daemon_online(&self) -> bool {
        self.daemon.is_online()
    }

    fn daemon_ready(&self) -> bool {
        self.daemon == DaemonState::Running
    }

    fn mutations_enabled(&self) -> bool {
        self.daemon_ready() && self.requests.foreground_pending() == 0
    }

    fn refresh_all(&mut self) {
        if self.paths.is_none() {
            return;
        }
        self.ca_refresh_pending = false;
        self.request(Action::RefreshStatus, Request::Status);
        self.request(Action::LoadProjects, Request::ProjectList);
        self.request(Action::LoadCa, Request::CaStatus);
        self.last_refresh = Instant::now();
    }

    /// Shows persisted projects immediately when the daemon is not available.
    fn load_local_projects(&mut self) {
        if self.projects_loaded {
            return;
        }
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let loaded = leamp_core::projects::scan(&paths);
        self.projects_loaded = true;
        self.projects_live = false;
        match loaded {
            Ok(scan) => {
                self.projects = scan
                    .projects
                    .into_iter()
                    .map(offline_project_status)
                    .collect();
                self.projects_error = None;
            }
            Err(LeampError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                self.projects.clear();
                self.projects_error = None;
            }
            Err(error) => {
                self.projects_error = Some(error.to_string());
            }
        }
        self.reload_folders();
        self.reconcile_project_state();
    }

    fn reload_folders(&mut self) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        match ProjectFolders::load(&paths) {
            Ok(folders) => {
                self.folders = folders;
                self.folders_error = None;
                if self
                    .selected_folder
                    .is_some_and(|id| self.folders.folder(id).is_none())
                {
                    self.selected_folder = None;
                }
                let close_dialog = self.folder_dialog.as_ref().is_some_and(|dialog| {
                    dialog.error.is_none()
                        && dialog
                            .folder_id
                            .is_some_and(|id| self.folders.folder(id).is_none())
                });
                if close_dialog {
                    self.folder_dialog = None;
                }
            }
            Err(error) => self.folders_error = Some(error.to_string()),
        }
    }

    fn refresh_ca(&mut self) {
        self.ca_refresh_pending = false;
        self.request(Action::LoadCa, Request::CaStatus);
    }

    fn request(&mut self, action: Action, request: Request) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let ticket = self.requests.begin(action.query());
        let reply_timeout = action.timeout();
        let sender = self.sender.clone();
        let lang = self.lang;
        let repaint = self.repaint.clone();
        thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async {
                        tokio::time::timeout(reply_timeout, send_request(&paths, request))
                            .await
                            .map_err(|_elapsed| lang.request_timed_out().to_owned())?
                            .map_err(|error| error.to_string())
                    })
                });
            let _ = sender.send(GuiEvent::Response {
                ticket,
                action,
                result: Box::new(result),
            });
            if let Some(context) = repaint {
                context.request_repaint();
            }
        });
    }

    fn run_command(&mut self, action: Action, program: PathBuf, args: Vec<String>) {
        let ticket = self.requests.begin(None);
        self.spawn_command(ticket, action, program, args);
    }

    /// Runs a read-only CLI query without blocking mutations or the UI.
    fn run_query_command(&mut self, action: Action, program: PathBuf, args: Vec<String>) {
        let ticket = self.requests.begin(action.query());
        self.spawn_command(ticket, action, program, args);
    }

    fn spawn_command(
        &mut self,
        ticket: requests::Ticket,
        action: Action,
        program: PathBuf,
        args: Vec<String>,
    ) {
        let sender = self.sender.clone();
        let lang = self.lang;
        let repaint = self.repaint.clone();
        thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async {
                        let mut command = tokio::process::Command::new(program);
                        command.args(args);
                        tokio::time::timeout(
                            Duration::from_secs(300),
                            leamp_core::process::output(&mut command, 65_536),
                        )
                        .await
                        .map_err(|_elapsed| lang.command_timed_out().to_owned())?
                        .map_err(|error| error.to_string())
                    })
                })
                .and_then(|output| {
                    if output.status.success() {
                        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
                    } else {
                        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
                    }
                });
            let _ = sender.send(GuiEvent::Command {
                ticket,
                action,
                result,
            });
            if let Some(context) = repaint {
                context.request_repaint();
            }
        });
    }

    fn refresh_shell_integration(&mut self) {
        self.shell_refresh_pending = false;
        if self.paths.is_none() {
            self.shell_integration = None;
            return;
        }
        match leamp_cli_path() {
            Ok(program) => self.run_query_command(
                Action::LoadShellIntegration,
                program,
                vec!["integration".into(), "status".into(), "--json".into()],
            ),
            Err(error) => {
                self.shell_integration = None;
                self.shell_integration_error = Some(error);
            }
        }
    }

    fn clear_database_panel(&mut self) {
        self.database_for = None;
        self.database_snapshots.clear();
        self.database_loaded = false;
        self.database_error = None;
        self.database_name.clear();
        self.database_safety = true;
        self.database_dialog = None;
        self.database_dialog_error = None;
        self.database_confirm = None;
    }

    fn clear_project_details(&mut self) {
        self.details = None;
        self.details_id = None;
        self.environment = None;
        self.environment_error = None;
        self.xdebug_for = None;
        self.xdebug_state = None;
        self.xdebug_error = None;
        self.cms_for = None;
        self.cms_report = None;
        self.cms_error = None;
        self.cms_confirm = None;
        self.clear_database_panel();
    }

    fn reconcile_project_state(&mut self) {
        if let Some(name) = self.details.clone() {
            let current = self
                .projects
                .iter()
                .find(|item| item.project.name == name)
                .filter(|item| {
                    self.details_id.as_deref() == Some(item.project.id.to_string().as_str())
                });
            if current.is_none() {
                self.clear_project_details();
            }
        }
        if let Some(name) = self.remove_confirmation.clone() {
            let matches = self
                .projects
                .iter()
                .find(|item| item.project.name == name)
                .is_some_and(|item| {
                    self.remove_confirmation_id.as_deref()
                        == Some(item.project.id.to_string().as_str())
                });
            if !matches {
                self.remove_confirmation = None;
                self.remove_confirmation_id = None;
            }
        }
        if let Some((name, _)) = self.project_transition.clone()
            && !self.projects.iter().any(|item| item.project.name == name)
        {
            self.project_transition = None;
        }
        if let Some(project) = self.edit_project.clone()
            && !self
                .projects
                .iter()
                .any(|item| item.project.id == project.id)
        {
            self.edit_project = None;
            self.form = AddProjectForm::default();
            if self.view == View::EditProject {
                self.view = View::Projects;
            }
        }
    }

    fn install_shell_integration(&mut self) {
        if self.requests.foreground_pending() != 0 {
            return;
        }
        match leamp_cli_path() {
            Ok(program) => self.run_command(
                Action::InstallShellIntegration,
                program,
                vec!["integration".into(), "install".into()],
            ),
            Err(error) => self.notice = Some(Notice::error(error)),
        }
    }

    fn remove_shell_integration(&mut self) {
        if self.requests.foreground_pending() != 0 {
            return;
        }
        match leamp_cli_path() {
            Ok(program) => self.run_command(
                Action::RemoveShellIntegration,
                program,
                vec!["integration".into(), "remove".into()],
            ),
            Err(error) => self.notice = Some(Notice::error(error)),
        }
    }

    fn receive_events(&mut self) {
        while let Ok(event) = self.receiver.try_recv() {
            let (ticket, action) = match &event {
                GuiEvent::Response { ticket, action, .. }
                | GuiEvent::Command { ticket, action, .. } => (*ticket, action.clone()),
                GuiEvent::BrowserError(error) => {
                    self.notice = Some(Notice::error(self.lang.notice_browser(error)));
                    continue;
                }
            };
            match self.requests.complete_ticket(ticket) {
                requests::Completion::Ignored | requests::Completion::Replaced => continue,
                requests::Completion::Stale => {
                    if let Some(query) = action.query()
                        && !self.requests.pending(&query)
                    {
                        match query {
                            requests::Query::Certificate => self.ca_refresh_pending = true,
                            requests::Query::ShellIntegration => {
                                self.shell_refresh_pending = true;
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                requests::Completion::Accepted => {}
            }
            match event {
                GuiEvent::Response { action, result, .. } => self.handle_response(action, *result),
                GuiEvent::Command { action, result, .. } => self.handle_command(action, result),
                GuiEvent::BrowserError(_) => {}
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "dispatch mirrors the daemon response variants"
    )]
    fn handle_response(&mut self, action: Action, result: Result<Response, String>) {
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                self.apply_error(action, error, FailureSource::Transport);
                return;
            }
        };
        if let Response::Error { code, message } = response {
            self.apply_error(action, format!("{code}: {message}"), FailureSource::Daemon);
            return;
        }
        let shutdown = matches!(&action, Action::Shutdown);
        match (action, response) {
            (Action::RefreshStatus, Response::Status(status)) => {
                let stop_in_flight =
                    self.daemon == DaemonState::Stopping && self.requests.foreground_pending() != 0;
                self.daemon = match status.phase {
                    Some(DaemonPhase::Serving)
                        if self.daemon == DaemonState::Stopping && !stop_in_flight =>
                    {
                        DaemonState::Running
                    }
                    Some(DaemonPhase::Restoring)
                        if self.daemon == DaemonState::Stopping && !stop_in_flight =>
                    {
                        DaemonState::Starting
                    }
                    Some(phase) => self.daemon.after_phase(phase),
                    None if status.ready => self.daemon.after_status_ok(),
                    None => self.daemon.after_status_not_ready(),
                };
                if status.ready {
                    self.startup_deadline = None;
                } else if self.daemon == DaemonState::Starting {
                    // Every successful status reply, even one that reports
                    // ongoing restoration, proves the daemon is alive.
                    self.startup_deadline = Some(Instant::now() + STARTUP_SILENCE_TIMEOUT);
                    self.expire_startup();
                }
                let ready = status.ready;
                self.status = Some(status);
                if ready && let Some(request) = self.queued_add.take() {
                    self.request(Action::AddProject, Request::ProjectAdd(request));
                }
            }
            (Action::LoadProjects, Response::Projects(projects)) => {
                self.projects_loaded = true;
                self.projects_live = true;
                self.projects_error = None;
                self.projects = projects;
                self.reload_folders();
                self.reconcile_project_state();
                if self.requests.foreground_pending() == 0 {
                    self.project_transition = None;
                }
            }
            (Action::LoadCa, Response::Ca(ca)) => {
                self.ca_error = None;
                self.ca = Some(ca);
            }
            (Action::LoadEnvironment(name), Response::Environment(values)) => {
                if self.details.as_ref() == Some(&name) {
                    self.environment = Some(values);
                    self.environment_error = None;
                }
            }
            (Action::LoadSnapshots(name), Response::Snapshots(snapshots)) => {
                if self.database_for.as_deref() == Some(&name) {
                    self.database_loaded = true;
                    self.database_snapshots = snapshots;
                    self.database_error = None;
                }
            }
            (action, Response::DatabaseOperation(result)) => {
                if let Some(name) = action.database_project().map(str::to_owned) {
                    if self.database_for.as_deref() == Some(&name) {
                        if matches!(action, Action::DatabaseCreate(_)) {
                            self.database_name.clear();
                        }
                        self.database_dialog = None;
                        self.database_dialog_error = None;
                        self.database_confirm = None;
                        self.database_error = None;
                        self.load_snapshots(&name);
                    }
                    self.notice = Some(Notice::success(database_result_message(&result)));
                } else {
                    self.notice = Some(Notice::error(
                        self.lang.notice_unexpected(&format!("{result:?}")),
                    ));
                }
            }
            (Action::Shutdown, Response::Message(_)) => {
                self.daemon = self.daemon.after_stop_ok();
                self.status = None;
                self.stop_confirmation = false;
                self.projects
                    .iter_mut()
                    .for_each(|project| project.running = false);
                self.notice = Some(Notice::success(self.lang.notice_stopped()));
            }
            (Action::AddProject, Response::Project(project)) => {
                self.notice = Some(Notice::success(
                    self.lang.notice_project_added(&project.project.name),
                ));
                self.assign_added_project_to_selected_folder(project.project.id);
                self.form = AddProjectForm::default();
                self.view = View::Projects;
                self.request(Action::LoadProjects, Request::ProjectList);
                self.sync_hosts();
            }
            (Action::UpdateProject(name), Response::Project(project)) => {
                debug_assert_eq!(project.project.name, name);
                if let Some(item) = self
                    .projects
                    .iter_mut()
                    .find(|item| item.project.name == name)
                    && item.project.id == project.project.id
                {
                    *item = project.clone();
                }
                if project.restart_pending {
                    self.restart_after_hosts_sync = Some(name.clone());
                } else {
                    self.restart_after_hosts_sync = None;
                }
                self.notice = Some(Notice::success(self.lang.notice_project_updated(&name)));
                self.form = AddProjectForm::default();
                self.edit_project = None;
                self.details = Some(name);
                self.details_id = Some(project.project.id.to_string());
                self.xdebug_for = None;
                self.xdebug_state = None;
                self.cms_for = None;
                self.cms_report = None;
                self.view = View::Projects;
                self.request(Action::LoadProjects, Request::ProjectList);
                self.request(Action::RefreshStatus, Request::Status);
                self.sync_hosts();
            }
            (
                action @ (Action::StartProject | Action::StopProject | Action::RestartProject),
                Response::Message(_),
            ) => {
                // The daemon reply is authoritative; the follow-up refresh
                // only updates the data, it must not be what ends the row's
                // transition state.
                self.project_transition = None;
                let message = match action {
                    Action::StartProject => self.lang.notice_project_started(),
                    Action::StopProject => self.lang.notice_project_stopped(),
                    _ => self.lang.notice_project_restarted(),
                };
                self.notice = Some(Notice::success(message));
                self.xdebug_state = None;
                self.request(Action::LoadProjects, Request::ProjectList);
                self.request(Action::RefreshStatus, Request::Status);
            }
            (Action::RemoveProject, Response::Message(_)) => {
                self.notice = Some(Notice::success(self.lang.notice_project_removed()));
                self.remove_confirmation_id = None;
                if let Some(name) = self.remove_confirmation.take() {
                    if self.details.as_deref() == Some(name.as_str()) {
                        self.clear_project_details();
                    }
                    if let Some((active_name, _)) = &self.project_transition
                        && active_name == &name
                    {
                        self.project_transition = None;
                    }
                }
                self.request(Action::LoadProjects, Request::ProjectList);
                self.sync_hosts();
            }
            (Action::LoadXdebug(name), Response::Xdebug(state)) => {
                if self.xdebug_for.as_deref() == Some(&name) {
                    self.xdebug_state = Some(*state);
                    self.xdebug_error = None;
                }
            }
            (Action::SetXdebug(name), Response::Xdebug(state)) => {
                if self.xdebug_for.as_deref() == Some(name.as_str()) {
                    self.xdebug_state = Some(*state);
                    self.xdebug_error = None;
                }
                self.request(Action::LoadProjects, Request::ProjectList);
            }
            (Action::LoadCms(name), Response::CmsConnection(report)) => {
                if self.cms_for.as_deref() == Some(&name) {
                    self.cms_report = Some(*report);
                    self.cms_error = None;
                }
            }
            (Action::Cms(name), Response::CmsConnection(report)) => {
                self.cms_confirm = None;
                if self.cms_for.as_deref() == Some(name.as_str()) {
                    self.notice = Some(Notice::success(report.message.clone()));
                    self.cms_report = Some(*report);
                    self.cms_error = None;
                }
            }
            (Action::LoadProjects, unexpected) => {
                self.projects_error = Some(self.lang.notice_unexpected(&format!("{unexpected:?}")));
                if self.requests.foreground_pending() == 0 {
                    self.project_transition = None;
                }
            }
            (_, unexpected) => {
                if shutdown {
                    self.daemon = self.daemon.after_stop_rejected();
                    self.abort_tray_quit();
                }
                self.notice = Some(Notice::error(
                    self.lang.notice_unexpected(&format!("{unexpected:?}")),
                ));
            }
        }
    }

    /// Applies one failed response, shared by transport failures and
    /// daemon-reported errors.
    ///
    /// Only the lifecycle transitions differ: a transport failure while
    /// shutting down is `Unavailable`, a rejected shutdown is still `Running`,
    /// and a transport failure on a status probe makes the daemon
    /// `Unavailable` while a structured error leaves it untouched.
    fn apply_error(&mut self, action: Action, error: String, source: FailureSource) {
        if matches!(
            &action,
            Action::StartProject | Action::StopProject | Action::RestartProject
        ) {
            self.project_transition = None;
        }
        if matches!(&action, Action::Shutdown) {
            self.daemon = match source {
                FailureSource::Transport => self.daemon.after_stop_error(),
                FailureSource::Daemon => {
                    self.abort_tray_quit();
                    self.daemon.after_stop_rejected()
                }
            };
        }
        match action {
            Action::RefreshStatus => {
                if source == FailureSource::Transport {
                    // `Stopping` usually means our own shutdown request is in
                    // flight and only its reply may resolve the state. A stopping
                    // phase observed from a probe has no such reply, so when that
                    // daemon disappears it must not remain stuck in `Stopping`.
                    if self.daemon == DaemonState::Stopping
                        && self.requests.foreground_pending() == 0
                    {
                        self.daemon = DaemonState::Unavailable;
                    } else {
                        self.daemon = self.daemon.after_status_error();
                    }
                } else if self.daemon != DaemonState::SettingUp {
                    // A structured error (for example a protocol mismatch from
                    // an older daemon) still proves no usable status is
                    // available; leaving the initial Checking state would spin
                    // forever.
                    self.daemon = self.daemon.after_status_error();
                }
                self.expire_startup();
            }
            Action::LoadProjects => {
                if !self.daemon_online() && !self.projects_loaded {
                    self.load_local_projects();
                }
                if self.daemon_online() || !self.projects_loaded {
                    self.projects_error = Some(error);
                }
                if self.requests.foreground_pending() == 0 {
                    self.project_transition = None;
                }
            }
            Action::LoadCa => self.ca_error = Some(error),
            Action::LoadEnvironment(name) if self.details.as_ref() == Some(&name) => {
                self.environment_error = Some(error);
            }
            Action::LoadSnapshots(name) => {
                if self.database_for.as_deref() == Some(&name) {
                    self.database_loaded = true;
                    self.database_error = Some(error);
                }
            }
            Action::LoadXdebug(name) => {
                if self.xdebug_for.as_deref() == Some(&name) {
                    self.xdebug_error = Some(error);
                }
            }
            Action::SetXdebug(_) => {
                self.notice = Some(Notice::error(error));
            }
            Action::LoadCms(name) => {
                if self.cms_for.as_deref() == Some(&name) {
                    self.cms_error = Some(error);
                }
            }
            Action::Cms(_) => {
                self.cms_confirm = None;
                self.cms_error = Some(error.clone());
                self.notice = Some(Notice::error(error));
            }
            action @ (Action::DatabaseCreate(_)
            | Action::DatabaseRestore(_)
            | Action::DatabaseDelete(_)
            | Action::DatabaseCleanup(_)
            | Action::DatabaseExport(_)
            | Action::DatabaseImport(_)) => {
                if action.database_project() == self.database_for.as_deref() {
                    self.database_error = Some(error.clone());
                }
                self.notice = Some(Notice::error(error));
            }
            Action::UpdateProject(_) if self.view == View::EditProject => {
                self.form.error = Some(error);
            }
            _ => self.notice = Some(Notice::error(error)),
        }
    }

    fn handle_command(&mut self, action: Action, result: Result<String, String>) {
        if result.is_err() {
            match &action {
                Action::StartDaemon => {
                    self.queued_add = None;
                    self.daemon = self.daemon.after_start_error();
                    self.refresh_shell_integration();
                }
                Action::Setup => {
                    self.queued_add = None;
                    self.daemon = self.daemon.after_setup_error();
                    self.refresh_ca();
                    self.refresh_shell_integration();
                }
                Action::InstallCa => self.refresh_ca(),
                Action::InstallShellIntegration | Action::RemoveShellIntegration => {
                    self.refresh_shell_integration();
                }
                _ => {}
            }
        }
        match (action, result) {
            (Action::Setup, Ok(_)) => {
                self.notice = Some(Notice::success(self.lang.notice_setup()));
                self.start_daemon();
                self.refresh_shell_integration();
            }
            (Action::InstallCa, Ok(_)) => {
                self.notice = Some(Notice::success(self.lang.notice_ca()));
                self.refresh_ca();
            }
            (Action::LoadShellIntegration, Ok(output)) => {
                match serde_json::from_str::<ShellIntegrationStatus>(&output) {
                    Ok(status) => {
                        self.shell_integration = Some(status);
                        self.shell_integration_error = None;
                    }
                    Err(error) => {
                        self.shell_integration = None;
                        self.shell_integration_error = Some(format!(
                            "{}: {error}",
                            self.lang.settings_shell_read_error()
                        ));
                    }
                }
            }
            (Action::LoadShellIntegration, Err(error)) => {
                self.shell_integration = None;
                self.shell_integration_error = Some(error);
            }
            (Action::InstallShellIntegration, Ok(_)) => {
                self.notice = Some(Notice::success(self.lang.notice_shell_installed()));
                self.refresh_shell_integration();
            }
            (Action::RemoveShellIntegration, Ok(_)) => {
                self.notice = Some(Notice::success(self.lang.notice_shell_removed()));
                self.refresh_shell_integration();
            }
            (Action::StartDaemon, Ok(_)) => {
                self.daemon = self.daemon.after_start_ok();
                self.notice = Some(Notice::success(self.lang.notice_started()));
                // The start command returns before the daemon binds its socket.
                // Send a queued project only after a status reply proves it is
                // reachable; the periodic refresh retries if this one races.
                self.refresh_all();
                // Setup installs the integration before starting the daemon;
                // a query issued in the setup handler is superseded by this
                // mutation, so read the final state once the mutation lands.
                self.refresh_shell_integration();
            }
            (Action::SyncHosts, Ok(_)) => {
                self.notice = Some(Notice::success(self.lang.notice_hosts()));
                self.refresh_all();
                if let Some(name) = self.restart_after_hosts_sync.take() {
                    self.project_transition = Some((name.clone(), ProjectTransition::Starting));
                    self.request(Action::StartProject, Request::ProjectStart { name });
                }
            }
            (Action::SyncHosts, Err(error)) => {
                self.restart_after_hosts_sync = None;
                self.notice = Some(Notice::error(error));
                self.refresh_all();
            }
            (_, Err(error)) => self.notice = Some(Notice::error(error)),
            (_, Ok(message)) => self.notice = Some(Notice::success(message)),
        }
    }

    fn open_add_project(&mut self) {
        if self.edit_project.is_some() {
            self.edit_project = None;
            self.form = AddProjectForm::default();
        }
        self.view = View::AddProject;
    }

    fn edit_project_settings(&mut self, project: &Project) {
        self.form = AddProjectForm::from_project(project);
        self.edit_project = Some(project.clone());
        self.clear_project_details();
        self.view = View::EditProject;
    }

    fn leave_project_form(&mut self) {
        if self.edit_project.is_some() {
            self.edit_project = None;
            self.form = AddProjectForm::default();
        }
    }

    fn current_folder(&self) -> Option<ProjectFolder> {
        self.selected_folder
            .and_then(|id| self.folders.folder(id))
            .cloned()
    }

    fn set_project_folder(
        &mut self,
        project_id: Uuid,
        folder_id: Option<Uuid>,
    ) -> Result<bool, String> {
        let paths = self
            .paths
            .clone()
            .ok_or_else(|| self.lang.folders_load_failed().to_owned())?;
        let changed = ProjectFolders::mutate(&paths, |folders| {
            let current = folders.folder_for(project_id).map(|folder| folder.id);
            if current == folder_id {
                return Ok((false, false));
            }
            folders.assign(project_id, folder_id)?;
            Ok((true, true))
        })
        .map_err(|error| error.to_string())?;
        if changed {
            self.reload_folders();
        }
        Ok(changed)
    }

    fn assign_added_project_to_selected_folder(&mut self, project_id: Uuid) {
        if let Some(folder_id) = self.selected_folder
            && let Err(error) = self.set_project_folder(project_id, Some(folder_id))
        {
            self.folders_error = Some(error);
        }
    }

    fn assign_project_to_folder(&mut self, project_id: Uuid, folder_id: Option<Uuid>) {
        match self.set_project_folder(project_id, folder_id) {
            Ok(true) => {
                self.folders_error = None;
                self.notice = Some(Notice::success(self.lang.notice_folder_assigned()));
            }
            Ok(false) => {}
            Err(error) => self.notice = Some(Notice::error(error)),
        }
    }

    fn open_folder_create(&mut self) {
        self.folder_dialog = Some(FolderDialog {
            folder_id: None,
            original_name: None,
            original_projects: BTreeSet::new(),
            name: String::new(),
            projects: BTreeSet::new(),
            error: None,
        });
    }

    fn open_folder_edit(&mut self, id: Uuid) {
        let Some(folder) = self.folders.folder(id).cloned() else {
            return;
        };
        let projects = folder.projects.into_iter().collect::<BTreeSet<_>>();
        self.folder_dialog = Some(FolderDialog {
            folder_id: Some(id),
            original_name: Some(folder.name.clone()),
            original_projects: projects.clone(),
            name: folder.name,
            projects,
            error: None,
        });
    }

    fn persist_folder_dialog(&mut self, dialog: &FolderDialog) -> Result<(), String> {
        let lang = self.lang;
        let name = dialog.name.trim();
        if name.is_empty() {
            return Err(lang.folder_name_required().to_owned());
        }
        if validate_folder_name(name).is_err() {
            return Err(lang.folder_name_invalid().to_owned());
        }
        let name_changed = dialog.original_name.as_deref() != Some(name);
        if name_changed {
            let duplicate = self.folders.folders.iter().any(|folder| {
                Some(folder.id) != dialog.folder_id
                    && folder.name.to_lowercase() == name.to_lowercase()
            });
            if duplicate {
                return Err(lang.folder_name_exists().to_owned());
            }
        }
        let paths = self
            .paths
            .clone()
            .ok_or_else(|| lang.folders_load_failed().to_owned())?;
        let existing = self
            .projects
            .iter()
            .map(|item| item.project.id)
            .collect::<BTreeSet<_>>();
        let selected = dialog
            .projects
            .iter()
            .copied()
            .filter(|id| existing.contains(id))
            .collect::<BTreeSet<_>>();
        let original = dialog
            .original_projects
            .iter()
            .copied()
            .filter(|id| existing.contains(id))
            .collect::<BTreeSet<_>>();
        let additions = selected.difference(&original).copied().collect::<Vec<_>>();
        let removals = original.difference(&selected).copied().collect::<Vec<_>>();
        let folder_id = dialog.folder_id;
        let (id, created) = ProjectFolders::mutate(&paths, |folders| {
            if let Some(id) = folder_id {
                let mut changed = false;
                let current = folders
                    .folder(id)
                    .cloned()
                    .ok_or_else(|| LeampError::Config(format!("folder not found: {id}")))?;
                if name_changed {
                    folders.rename_folder(id, name)?;
                    changed = true;
                }
                if !additions.is_empty() || !removals.is_empty() {
                    let mut desired = current.projects.iter().copied().collect::<BTreeSet<_>>();
                    for project in &removals {
                        desired.remove(project);
                    }
                    for project in &additions {
                        desired.insert(*project);
                    }
                    folders.set_projects(id, &desired.into_iter().collect::<Vec<_>>())?;
                    changed = true;
                }
                Ok(((id, false), changed))
            } else {
                let folder = folders.create(name, &additions)?;
                Ok(((folder.id, true), true))
            }
        })
        .map_err(|error| error.to_string())?;
        self.reload_folders();
        self.selected_folder = Some(id);
        self.folder_dialog = None;
        self.folders_error = None;
        self.notice = Some(Notice::success(if created {
            lang.notice_folder_created()
        } else {
            lang.notice_folder_updated()
        }));
        Ok(())
    }

    fn delete_folder(&mut self, id: Uuid) {
        let Some(paths) = self.paths.clone() else {
            self.folder_delete_confirmation = None;
            self.notice = Some(Notice::error(self.lang.folders_load_failed()));
            return;
        };
        match ProjectFolders::mutate(&paths, |folders| {
            let deleted = folders.delete_folder(id)?;
            Ok((deleted.name, true))
        }) {
            Ok(_) => {
                self.reload_folders();
                if self.selected_folder == Some(id) {
                    self.selected_folder = None;
                }
                self.folder_delete_confirmation = None;
                self.folders_error = None;
                self.notice = Some(Notice::success(self.lang.notice_folder_deleted()));
            }
            Err(error) => {
                self.folder_delete_confirmation = None;
                self.notice = Some(Notice::error(error.to_string()));
            }
        }
    }

    fn folder_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let selected = self
            .selected_folder
            .filter(|id| self.folders.folder(*id).is_some());
        let folders = self.folders.folders.clone();
        let mut choose: Option<Option<Uuid>> = None;
        let mut create = false;
        let mut edit = None;
        let mut delete = None;
        card_frame()
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                centered_wrapped_row(ui, |ui| {
                    let all_kind = if selected.is_none() {
                        PillKind::Primary
                    } else {
                        PillKind::Secondary
                    };
                    if Pill::new(lang.folders_all(), all_kind)
                        .height(36.0)
                        .show(ui)
                        .clicked()
                    {
                        choose = Some(None);
                    }
                    for folder in &folders {
                        let active = selected == Some(folder.id);
                        let label = truncate_middle(&folder.name, 30);
                        let kind = if active {
                            PillKind::Primary
                        } else {
                            PillKind::Secondary
                        };
                        if Pill::new(&label, kind)
                            .height(36.0)
                            .show(ui)
                            .on_hover_text(&folder.name)
                            .clicked()
                        {
                            choose = Some(Some(folder.id));
                        }
                    }
                    if Pill::new(lang.folder_new(), PillKind::Secondary)
                        .icon(Icon::Plus)
                        .height(36.0)
                        .show(ui)
                        .clicked()
                    {
                        create = true;
                    }
                    if let Some(id) = selected {
                        if Pill::new(lang.folder_edit(), PillKind::Ghost)
                            .icon(Icon::Pencil)
                            .height(36.0)
                            .show(ui)
                            .clicked()
                        {
                            edit = Some(id);
                        }
                        if Pill::new(lang.folder_delete(), PillKind::GhostDanger)
                            .icon(Icon::Trash)
                            .height(36.0)
                            .show(ui)
                            .clicked()
                        {
                            delete = Some(id);
                        }
                    }
                });
            });
        if let Some(choice) = choose {
            self.selected_folder = choice;
        }
        if create {
            self.open_folder_create();
        }
        if let Some(id) = edit {
            self.open_folder_edit(id);
        }
        if let Some(id) = delete {
            self.folder_delete_confirmation = Some(id);
        }
    }

    fn start_daemon(&mut self) {
        if self.requests.foreground_pending() != 0 {
            return;
        }
        let previous = match self.daemon {
            DaemonState::SettingUp => DaemonState::Unavailable,
            state => state,
        };
        self.daemon = DaemonState::Starting;
        self.startup_deadline = Some(Instant::now() + STARTUP_SILENCE_TIMEOUT);
        match leamp_cli_path() {
            Ok(program) => self.run_command(Action::StartDaemon, program, vec!["start".into()]),
            Err(error) => {
                self.daemon = previous;
                self.notice = Some(Notice::error(error));
            }
        }
    }

    fn expire_startup(&mut self) {
        if self.daemon == DaemonState::Starting
            && self
                .startup_deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.daemon = DaemonState::Unavailable;
            self.queued_add = None;
            self.notice = Some(Notice::error(self.lang.notice_startup_timeout()));
        }
    }

    fn setup(&mut self) {
        if self.requests.foreground_pending() != 0 {
            return;
        }
        let previous = self.daemon;
        self.daemon = DaemonState::SettingUp;
        match leamp_cli_path() {
            Ok(program) => self.run_command(Action::Setup, program, vec!["setup".into()]),
            Err(error) => {
                self.daemon = previous;
                self.notice = Some(Notice::error(error));
            }
        }
    }

    fn begin_stop(&mut self) {
        if self.daemon != DaemonState::Running
            || self.paths.is_none()
            || self.requests.foreground_pending() != 0
        {
            return;
        }
        self.daemon = DaemonState::Stopping;
        self.request(Action::Shutdown, Request::Shutdown);
    }

    /// Stops all LEAMP services and the daemon before exiting from the tray.
    ///
    /// Returns `true` once the window can really close instead of hiding.
    fn advance_tray_quit(&mut self) -> bool {
        if self.tray_quit == TrayQuitState::Idle {
            return false;
        }
        if self.paths.is_none() {
            return self.finish_tray_quit();
        }
        if self.tray_quit == TrayQuitState::Pending {
            match self.daemon {
                DaemonState::Stopped => return self.finish_tray_quit(),
                DaemonState::SettingUp | DaemonState::Starting | DaemonState::Stopping => {
                    return false;
                }
                DaemonState::Running | DaemonState::Checking | DaemonState::Unavailable => {
                    if self.requests.foreground_pending() != 0 {
                        return false;
                    }
                    self.tray_quit = TrayQuitState::ShutdownRequested;
                    self.daemon = DaemonState::Stopping;
                    self.request(Action::Shutdown, Request::Shutdown);
                    return false;
                }
            }
        }
        match self.daemon {
            DaemonState::Stopped | DaemonState::Unavailable => self.finish_tray_quit(),
            _ => false,
        }
    }

    fn finish_tray_quit(&mut self) -> bool {
        self.tray_quit = TrayQuitState::Idle;
        self.quit_requested = true;
        true
    }

    fn abort_tray_quit(&mut self) {
        if self.tray_quit != TrayQuitState::Idle {
            self.tray_quit = TrayQuitState::Idle;
            self.quit_requested = false;
            self.reveal_window = true;
        }
    }

    fn install_ca(&mut self) {
        if self.requests.foreground_pending() != 0 {
            return;
        }
        match leamp_cli_path() {
            Ok(program) => self.run_command(
                Action::InstallCa,
                program,
                vec!["ca".into(), "install".into()],
            ),
            Err(error) => self.notice = Some(Notice::error(error)),
        }
    }

    fn sync_hosts(&mut self) {
        if self.paths.is_none() {
            return;
        }
        match leamp_cli_path() {
            Ok(program) => self.run_command(
                Action::SyncHosts,
                program,
                vec!["hosts".into(), "sync".into()],
            ),
            Err(error) => self.notice = Some(Notice::error(error)),
        }
    }

    fn open_project_url(
        &mut self,
        hostname: &str,
        web_port: Option<u16>,
        public_url: Option<&str>,
    ) {
        let url = project_url(hostname, web_port, public_url);
        self.open_url(&url);
    }

    fn open_url(&mut self, url: &str) {
        let url = url.to_owned();
        let sender = self.sender.clone();
        thread::spawn(move || {
            if let Err(error) = launch_browser(&url) {
                let _ = sender.send(GuiEvent::BrowserError(error));
            }
        });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "sidebar owns the navigation rail and its docked footer"
    )]
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let status_label = self.connection_label();
        egui::Panel::left("navigation")
            .exact_size(RAIL_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(NAV)
                    .inner_margin(egui::Margin::symmetric(16, 20)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    brand::app_icon(ui, self.brand_texture.as_ref(), 30.0);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("LEAMP")
                            .size(BANNER_TITLE_SIZE)
                            .family(strong_family())
                            .color(Color32::WHITE),
                    );
                });
                ui.add_space(28.0);
                if rail_item(
                    ui,
                    lang.nav_projects(),
                    Icon::Folder,
                    matches!(
                        self.view,
                        View::Projects | View::AddProject | View::EditProject
                    ),
                )
                .clicked()
                {
                    self.leave_project_form();
                    self.view = View::Projects;
                }
                ui.add_space(4.0);
                if rail_item(ui, lang.nav_logs(), Icon::Terminal, self.view == View::Logs).clicked()
                {
                    self.leave_project_form();
                    self.view = View::Logs;
                }
                ui.add_space(4.0);
                if rail_item(
                    ui,
                    lang.nav_settings(),
                    Icon::Settings,
                    self.view == View::Settings,
                )
                .clicked()
                {
                    self.leave_project_form();
                    self.view = View::Settings;
                }
                egui::Panel::bottom("rail_footer")
                    .frame(egui::Frame::NONE)
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        ui.add_space(14.0);
                        let mut next_lang = self.lang;
                        ui.scope(|ui| {
                            ui.visuals_mut().override_text_color = Some(NAV_MUTED);
                            let widgets = &mut ui.style_mut().visuals.widgets;
                            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            widgets.inactive.bg_stroke = Stroke::NONE;
                            widgets.inactive.fg_stroke.color = NAV_MUTED;
                            widgets.hovered.weak_bg_fill = theme::NAV_HOVER;
                            widgets.hovered.bg_stroke = Stroke::NONE;
                            widgets.hovered.fg_stroke.color = Color32::WHITE;
                            widgets.active.weak_bg_fill = theme::NAV_HOVER;
                            widgets.active.bg_stroke = Stroke::NONE;
                            widgets.active.fg_stroke.color = Color32::WHITE;
                            widgets.open.weak_bg_fill = theme::NAV_HOVER;
                            widgets.open.bg_stroke = Stroke::NONE;
                            widgets.open.fg_stroke.color = Color32::WHITE;
                            ui.spacing_mut().interact_size.y = 36.0;
                            let mut popup_style = (*ui.ctx().style_of(egui::Theme::Light)).clone();
                            popup_style.visuals.window_fill = theme::SURFACE;
                            popup_style.visuals.panel_fill = theme::SURFACE;
                            popup_style.visuals.window_stroke =
                                Stroke::new(1.0, theme::BORDER_STRONG);
                            popup_style.visuals.widgets.hovered.bg_fill = SURFACE_MUTED;
                            popup_style.visuals.widgets.hovered.weak_bg_fill = SURFACE_MUTED;
                            popup_style.visuals.widgets.hovered.bg_stroke =
                                Stroke::new(1.0, theme::BORDER_STRONG);
                            popup_style.visuals.widgets.hovered.fg_stroke.color = INK;
                            popup_style.visuals.widgets.active.bg_fill = ACCENT_SOFT_PRESSED;
                            popup_style.visuals.widgets.active.weak_bg_fill = ACCENT_SOFT_PRESSED;
                            popup_style.visuals.widgets.active.bg_stroke =
                                Stroke::new(1.0, theme::FOCUS);
                            popup_style.visuals.widgets.active.fg_stroke.color = INK;
                            popup_style.visuals.selection.bg_fill = ACCENT_SOFT;
                            popup_style.visuals.selection.stroke = Stroke::new(1.0, theme::FOCUS);
                            egui::ComboBox::from_id_salt("language_select")
                                .selected_text(self.lang.initials())
                                .width(ui.available_width())
                                .popup_style(popup_style.into())
                                .show_ui(ui, |ui| {
                                    for lang in Lang::ALL {
                                        ui.selectable_value(&mut next_lang, lang, lang.initials());
                                    }
                                });
                        });
                        if next_lang != self.lang {
                            self.lang = next_lang;
                            if let TrayState::Ready(tray) = &self.tray {
                                tray.set_lang(self.lang);
                            }
                            if let Some(paths) = &self.paths {
                                self.lang.save(&paths.config);
                            }
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            status_mark(
                                ui,
                                if self.daemon_online() {
                                    SUCCESS
                                } else {
                                    STATUS_OFF
                                },
                            );
                            ui.label(medium(status_label).size(SMALL_SIZE).color(
                                if self.daemon_online() {
                                    Color32::WHITE
                                } else {
                                    NAV_MUTED
                                },
                            ));
                        });
                        ui.add_space(8.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(lang.nav_close_note())
                                    .size(SMALL_SIZE)
                                    .color(NAV_MUTED),
                            )
                            .wrap(),
                        );
                    });
            });
    }

    fn daemon_pill(&self) -> (&'static str, Icon, PillKind) {
        let lang = self.lang;
        if self.daemon_online() {
            let stopping = self.daemon == DaemonState::Stopping;
            (
                if stopping {
                    lang.op_stopping()
                } else {
                    lang.stop_leamp()
                },
                Icon::Stop,
                PillKind::Danger,
            )
        } else {
            match self.daemon {
                DaemonState::SettingUp => (lang.op_setup(), Icon::Settings, PillKind::Primary),
                DaemonState::Starting => (lang.op_starting(), Icon::Play, PillKind::Primary),
                DaemonState::Stopping => (lang.op_stopping(), Icon::Stop, PillKind::Primary),
                _ if self.setup_complete() => (lang.start_leamp(), Icon::Play, PillKind::Primary),
                _ => (lang.configure_leamp(), Icon::Settings, PillKind::Primary),
            }
        }
    }

    fn daemon_action(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let (label, icon, kind) = self.daemon_pill();
        if self.daemon_online() {
            let stopping = self.daemon == DaemonState::Stopping;
            let response = Pill::new(label, kind)
                .icon(icon)
                .min_width(158.0)
                .height(theme::COMMAND_HEIGHT)
                .enabled(self.requests.foreground_pending() == 0 && !stopping)
                .show(ui)
                .on_hover_text(lang.stop_hint());
            if response.clicked() {
                if self.projects.iter().any(|project| project.running) {
                    self.stop_confirmation = true;
                } else {
                    self.begin_stop();
                }
            }
        } else {
            let response = Pill::new(label, kind)
                .icon(icon)
                .min_width(158.0)
                .height(theme::COMMAND_HEIGHT)
                .enabled(
                    self.daemon != DaemonState::Checking
                        && self.requests.foreground_pending() == 0
                        && !self.daemon.is_busy(),
                )
                .show(ui);
            if response.clicked() {
                if self.setup_complete() {
                    self.start_daemon();
                } else {
                    self.setup();
                }
            }
        }
    }

    fn page_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        show_add_project: bool,
        show_global: bool,
    ) {
        let lang = self.lang;
        let mut open_add = false;
        if ui.available_width() < 700.0 {
            ui.vertical(|ui| {
                page_header(ui, title);
                if show_add_project || show_global {
                    ui.add_space(10.0);
                    centered_row(ui, |ui| {
                        if show_add_project {
                            open_add |= Pill::new(
                                lang.nav_add(),
                                if self.daemon_online() {
                                    PillKind::Primary
                                } else {
                                    PillKind::Secondary
                                },
                            )
                            .icon(Icon::Plus)
                            .show(ui)
                            .clicked();
                        }
                        if show_global {
                            self.daemon_action(ui);
                        }
                    });
                }
            });
        } else {
            centered_row(ui, |ui| {
                page_header(ui, title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if show_global {
                        self.daemon_action(ui);
                    }
                    if show_add_project {
                        ui.add_space(8.0);
                        open_add |= Pill::new(
                            lang.nav_add(),
                            if self.daemon_online() {
                                PillKind::Primary
                            } else {
                                PillKind::Secondary
                            },
                        )
                        .icon(Icon::Plus)
                        .show(ui)
                        .clicked();
                    }
                });
            });
        }
        if open_add {
            self.open_add_project();
        }
    }

    fn certificate_callout(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let ca_invalid = self.ca.as_ref().is_some_and(|ca| ca.valid == Some(false));
        let ca_untrusted = self
            .ca
            .as_ref()
            .is_some_and(|ca| !ca.trusted && ca.valid != Some(false));
        if ca_invalid || ca_untrusted {
            let (title, body) = if ca_invalid {
                (lang.ca_invalid_title(), lang.ca_invalid_body())
            } else {
                (lang.ca_callout_title(), lang.ca_callout_body())
            };
            let installable = ca_untrusted && self.requests.foreground_pending() == 0;
            let mut install = false;
            callout(ui, CalloutKind::Warning, Icon::Warning, |ui| {
                ui.vertical(|ui| {
                    ui.label(strong(title).size(SECTION_TITLE_SIZE).color(INK));
                    ui.add(
                        egui::Label::new(RichText::new(body).size(BODY_SIZE).color(INK_MUTED))
                            .wrap(),
                    );
                    if ca_untrusted {
                        ui.add_space(10.0);
                        install = Pill::new(lang.install_ca(), PillKind::Primary)
                            .icon(Icon::Download)
                            .height(36.0)
                            .enabled(installable)
                            .show(ui)
                            .clicked();
                    }
                });
            });
            if install {
                self.install_ca();
            }
            ui.add_space(14.0);
        }
        if let Some(error) = &self.ca_error {
            ui.colored_label(DANGER, lang.ca_load_failed());
            ui.collapsing(lang.technical_details(), |ui| {
                ui.label(error);
            });
            ui.add_space(14.0);
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the view owns the search card, empty state and the responsive ledger"
    )]
    fn projects(&mut self, ui: &mut egui::Ui) {
        if !self.projects_loaded {
            self.load_local_projects();
        }
        let lang = self.lang;
        self.page_toolbar(
            ui,
            lang.projects_title(),
            !(self.projects_loaded && self.projects.is_empty()),
            true,
        );
        ui.add_space(22.0);
        if self.daemon_online() {
            self.certificate_callout(ui);
        } else {
            callout(ui, CalloutKind::Warning, Icon::Warning, |ui| {
                ui.vertical(|ui| {
                    ui.label(strong(match self.daemon {
                        DaemonState::Checking => lang.checking_status(),
                        _ if self.needs_setup() => lang.setup_required(),
                        DaemonState::Stopped => lang.stopped_title(),
                        _ => lang.daemon_unavailable(),
                    }));
                    ui.label(RichText::new(self.offline_help()).color(INK_MUTED));
                });
            });
            ui.add_space(14.0);
        }
        if let Some(status) = &self.status
            && !status.restore_failures.is_empty()
        {
            callout(ui, CalloutKind::Warning, Icon::Warning, |ui| {
                ui.vertical(|ui| {
                    ui.label(strong(lang.restore_failures_title()));
                    for (name, error) in &status.restore_failures {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{name}: {error}"))
                                    .size(SMALL_SIZE)
                                    .color(INK_MUTED),
                            )
                            .wrap(),
                        );
                    }
                });
            });
            ui.add_space(14.0);
        }
        if !self.projects_loaded {
            if self.daemon_online() {
                if let Some(error) = &self.projects_error {
                    ui.colored_label(DANGER, lang.projects_load_failed());
                    ui.collapsing(lang.technical_details(), |ui| {
                        ui.label(error);
                    });
                } else {
                    ui.label(lang.loading_projects());
                }
            }
            return;
        }
        if let Some(error) = &self.projects_error {
            ui.colored_label(DANGER, lang.projects_load_failed());
            ui.collapsing(lang.technical_details(), |ui| {
                ui.label(error);
            });
        }
        if self.paths.is_some() || !self.folders.folders.is_empty() {
            self.folder_bar(ui);
            if let Some(error) = &self.folders_error {
                ui.add_space(10.0);
                callout(ui, CalloutKind::Danger, Icon::Warning, |ui| {
                    ui.vertical(|ui| {
                        ui.label(strong(lang.folders_load_failed()).color(DANGER));
                        ui.add(egui::Label::new(RichText::new(error).size(SMALL_SIZE)).wrap());
                    });
                });
            }
            ui.add_space(14.0);
        }
        if self
            .selected_folder
            .is_some_and(|id| self.folders.folder(id).is_none())
        {
            self.selected_folder = None;
        }
        let selected_folder = self.current_folder();
        let show_search = self.projects.len() > 5 || !self.project_search.is_empty();
        if show_search {
            card_frame()
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    let label = ui.label(
                        RichText::new(lang.search_projects())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    centered_row(ui, |ui| {
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::splat(theme::ICON_SIZE),
                            egui::Sense::hover(),
                        );
                        icons::paint(ui.painter(), rect, Icon::Search, INK_MUTED);
                        let clear_width = if self.project_search.is_empty() {
                            0.0
                        } else {
                            Pill::new(lang.clear_search(), PillKind::Ghost)
                                .height(36.0)
                                .measure(ui)
                                + ui.spacing().item_spacing.x
                        };
                        let field_width = (ui.available_width() - clear_width).max(120.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.project_search)
                                .frame(egui::Frame::NONE)
                                .desired_width(field_width)
                                .hint_text(lang.search_hint()),
                        )
                        .labelled_by(label.id);
                        if !self.project_search.is_empty()
                            && Pill::new(lang.clear_search(), PillKind::Ghost)
                                .height(36.0)
                                .show(ui)
                                .clicked()
                        {
                            self.project_search.clear();
                        }
                    });
                });
            ui.add_space(14.0);
        }
        if self.projects.is_empty() {
            if empty_card(
                ui,
                Icon::Folder,
                lang.empty_title(),
                if self.daemon_online() {
                    lang.empty_online()
                } else {
                    lang.empty_offline()
                },
                Some((lang.nav_add(), Icon::Plus)),
            ) {
                self.open_add_project();
            }
            return;
        }
        if let Some(folder) = &selected_folder
            && !self
                .projects
                .iter()
                .any(|item| folder.projects.contains(&item.project.id))
        {
            if empty_card(
                ui,
                Icon::Folder,
                &folder.name,
                lang.folder_empty(),
                Some((lang.folder_edit(), Icon::Pencil)),
            ) {
                self.open_folder_edit(folder.id);
            }
            return;
        }
        let needle = self.project_search.trim().to_lowercase();
        let projects = self
            .projects
            .iter()
            .filter(|item| {
                selected_folder
                    .as_ref()
                    .is_none_or(|folder| folder.projects.contains(&item.project.id))
            })
            .filter(|item| {
                needle.is_empty()
                    || item.project.name.to_lowercase().contains(&needle)
                    || item.project.hostname.to_lowercase().contains(&needle)
                    || item
                        .project
                        .path
                        .display()
                        .to_string()
                        .to_lowercase()
                        .contains(&needle)
            })
            .cloned()
            .collect::<Vec<_>>();
        if projects.is_empty() {
            ui.label(lang.no_search_results(&self.project_search));
            return;
        }
        if show_search || selected_folder.is_some() {
            ui.label(
                RichText::new(lang.projects_summary(
                    projects.iter().filter(|item| item.running).count(),
                    projects.len(),
                ))
                .color(INK_MUTED),
            );
            ui.add_space(6.0);
        }
        self.project_ledger(ui, &projects);
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        self.page_toolbar(ui, lang.nav_settings(), false, self.daemon_online());
        ui.add_space(22.0);
        self.settings_mcp(ui);
        ui.add_space(24.0);
        self.settings_environment(ui);
        ui.add_space(24.0);
        self.settings_shell(ui);
        ui.add_space(24.0);
        self.settings_maintenance(ui);
        ui.add_space(28.0);
        brand::logo(ui, self.logo_texture.as_ref(), 168.0);
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("LEAMP {}", env!("CARGO_PKG_VERSION")))
                .size(SMALL_SIZE)
                .color(INK_MUTED),
        );
    }

    fn settings_mcp(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        section_heading(ui, lang.settings_mcp_title(), lang.settings_mcp_body());
        ui.add_space(10.0);
        card_frame()
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                centered_row(ui, |ui| {
                    if self.mcp_path.is_some() {
                        icon_tile(ui, Icon::Terminal, ACCENT_SOFT, ACCENT_TEXT, 42.0);
                    } else {
                        icon_tile(ui, Icon::Warning, DANGER_SOFT, DANGER, 42.0);
                    }
                    ui.add_space(4.0);
                    let width = ui.available_width();
                    let title_height = text_height(
                        ui,
                        "leamp-mcp",
                        egui::FontId::new(BODY_SIZE, strong_family()),
                    );
                    let missing = (self.mcp_path.is_none()).then(|| lang.settings_mcp_missing());
                    let second_height = self.mcp_path.as_ref().map_or_else(
                        || {
                            wrapped_text_height(
                                ui,
                                missing.unwrap_or_default(),
                                egui::FontId::new(SMALL_SIZE, egui::FontFamily::Proportional),
                                width,
                            )
                        },
                        |path| {
                            text_height(
                                ui,
                                &truncate_middle(&path.display().to_string(), 58),
                                egui::FontId::new(MONO_SIZE, egui::FontFamily::Monospace),
                            )
                        },
                    );
                    let block_height = title_height + ui.spacing().item_spacing.y + second_height;
                    ui.allocate_ui_with_layout(
                        Vec2::new(width, block_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(width);
                            ui.label(strong("leamp-mcp").size(BODY_SIZE).color(INK));
                            if let Some(path) = &self.mcp_path {
                                let path = path.display().to_string();
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(truncate_middle(&path, 58))
                                            .monospace()
                                            .size(MONO_SIZE)
                                            .color(INK_MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&path);
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(lang.settings_mcp_missing())
                                            .size(SMALL_SIZE)
                                            .color(DANGER),
                                    )
                                    .wrap(),
                                );
                            }
                        },
                    );
                });
                ui.add_space(12.0);
                let configuration = mcp_configuration(self.mcp_path.as_deref());
                egui::Frame::NONE
                    .fill(SURFACE_MUTED)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(RADIUS_CONTROL)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new(&configuration)
                                .monospace()
                                .size(MONO_SIZE)
                                .color(INK),
                        );
                    });
                ui.add_space(12.0);
                if Pill::new(lang.settings_copy_mcp(), PillKind::Secondary)
                    .icon(Icon::Copy)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    ui.ctx().copy_text(configuration);
                    self.notice = Some(Notice::success(lang.settings_copied()));
                }
            });
    }

    fn settings_environment(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        section_heading(
            ui,
            lang.settings_environment_title(),
            lang.settings_read_only(),
        );
        ui.add_space(10.0);
        let config = self.global_config();
        let suffix = config.general.domain_suffix.trim_start_matches('.');
        let scheme = if config.general.https {
            "https"
        } else {
            "http"
        };
        let example = if suffix.is_empty() {
            format!("{scheme}://my-project")
        } else {
            format!("{scheme}://my-project.{suffix}")
        };
        let defaults = format!(
            "{} · PHP {} · {} · {}",
            web_label(config.defaults.web_server),
            config.defaults.php,
            lang.database_name(config.defaults.database),
            lang.cache_name(config.defaults.cache)
        );
        card_frame()
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::Grid::new("settings_environment")
                    .num_columns(2)
                    .spacing([28.0, 12.0])
                    .show(ui, |ui| {
                        settings_label(ui, lang.settings_domain_suffix());
                        ui.label(
                            RichText::new(if suffix.is_empty() {
                                "—".to_owned()
                            } else {
                                format!(".{suffix}")
                            })
                            .size(LABEL_SIZE)
                            .color(INK),
                        );
                        ui.end_row();

                        settings_label(ui, lang.settings_example_url());
                        ui.label(
                            RichText::new(example)
                                .monospace()
                                .size(MONO_SIZE)
                                .color(ACCENT_TEXT),
                        );
                        ui.end_row();

                        settings_label(ui, lang.settings_defaults());
                        ui.label(RichText::new(defaults).size(LABEL_SIZE).color(INK));
                        ui.end_row();

                        settings_label(ui, lang.settings_config_folder());
                        if let Some(paths) = &self.paths {
                            let path = paths.config.display().to_string();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(truncate_middle(&path, 54))
                                        .monospace()
                                        .size(MONO_SIZE)
                                        .color(INK_MUTED),
                                )
                                .truncate(),
                            )
                            .on_hover_text(path);
                        } else {
                            ui.label(RichText::new("—").size(LABEL_SIZE).color(INK_MUTED));
                        }
                        ui.end_row();
                    });
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "status, paths and actions share one card so every state stays visible together"
    )]
    fn settings_shell(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        section_heading(ui, lang.settings_shell_title(), lang.settings_shell_body());
        ui.add_space(10.0);
        let status = self.shell_integration.clone();
        let error = self.shell_integration_error.clone();
        let complete = status
            .as_ref()
            .is_some_and(|status| status.shims_installed && status.shell_configured);
        let ready = status.as_ref().is_some_and(ShellIntegrationStatus::ready);
        let partial = status
            .as_ref()
            .is_some_and(|status| status.shims_installed || status.shell_configured);
        let (icon, background, foreground) = if error.is_some() {
            (Icon::Warning, DANGER_SOFT, DANGER)
        } else if ready {
            (Icon::Check, SUCCESS_SOFT, SUCCESS)
        } else if complete {
            (Icon::Check, ACCENT_SOFT, ACCENT_TEXT)
        } else {
            (Icon::Terminal, SURFACE_MUTED, INK_MUTED)
        };
        let title = if error.is_some() {
            lang.settings_shell_unavailable()
        } else if status.is_none() {
            lang.settings_shell_checking()
        } else if ready {
            lang.settings_shell_active()
        } else if complete {
            lang.settings_shell_new_terminal()
        } else if partial {
            lang.settings_shell_incomplete()
        } else {
            lang.settings_shell_inactive()
        };
        let body = if let Some(error) = &error {
            error.as_str()
        } else if status.is_none() {
            lang.settings_shell_checking()
        } else if ready {
            lang.settings_shell_ready_body()
        } else if complete {
            lang.settings_shell_reload_body()
        } else {
            lang.settings_shell_inactive_body()
        };
        card_frame()
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                centered_row(ui, |ui| {
                    icon_tile(ui, icon, background, foreground, 42.0);
                    ui.add_space(4.0);
                    let width = ui.available_width();
                    let title_height =
                        text_height(ui, title, egui::FontId::new(BODY_SIZE, strong_family()));
                    let body_height = wrapped_text_height(
                        ui,
                        body,
                        egui::FontId::new(SMALL_SIZE, egui::FontFamily::Proportional),
                        width,
                    );
                    let block_height = title_height + ui.spacing().item_spacing.y + body_height;
                    ui.allocate_ui_with_layout(
                        Vec2::new(width, block_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(width);
                            ui.label(strong(title).size(BODY_SIZE).color(if error.is_some() {
                                DANGER
                            } else {
                                INK
                            }));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(body).size(SMALL_SIZE).color(INK_MUTED),
                                )
                                .wrap(),
                            );
                        },
                    );
                });
                if let Some(status) = &status {
                    ui.add_space(14.0);
                    egui::Grid::new("settings_shell_details")
                        .num_columns(2)
                        .spacing([28.0, 12.0])
                        .show(ui, |ui| {
                            settings_label(ui, lang.settings_shell_shim_dir());
                            let dir = status.shim_dir.display().to_string();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(truncate_middle(&dir, 54))
                                        .monospace()
                                        .size(MONO_SIZE)
                                        .color(INK_MUTED),
                                )
                                .truncate(),
                            )
                            .on_hover_text(dir);
                            ui.end_row();

                            settings_label(ui, lang.settings_shell_startup_file());
                            if let Some(file) = &status.shell_file {
                                let file = file.display().to_string();
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(truncate_middle(&file, 54))
                                            .monospace()
                                            .size(MONO_SIZE)
                                            .color(INK_MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(file);
                            } else {
                                ui.label(
                                    RichText::new(lang.settings_shell_user_path())
                                        .size(MONO_SIZE)
                                        .color(INK_MUTED),
                                );
                            }
                            ui.end_row();

                            settings_label(ui, lang.settings_shell_path_now());
                            ui.label(
                                RichText::new(if status.path_active {
                                    lang.settings_shell_loaded()
                                } else {
                                    lang.settings_shell_not_loaded()
                                })
                                .size(LABEL_SIZE)
                                .color(if status.path_active { SUCCESS } else { WARNING }),
                            );
                            ui.end_row();
                        });
                    ui.add_space(12.0);
                }
                let known = status.is_some() || error.is_some();
                let busy = self.requests.foreground_pending() != 0;
                centered_wrapped_row(ui, |ui| {
                    if complete {
                        if Pill::new(lang.settings_shell_reinstall(), PillKind::Secondary)
                            .icon(Icon::Refresh)
                            .height(36.0)
                            .enabled(!busy)
                            .show(ui)
                            .clicked()
                        {
                            self.install_shell_integration();
                        }
                        if Pill::new(lang.settings_shell_remove(), PillKind::GhostDanger)
                            .icon(Icon::Trash)
                            .height(36.0)
                            .enabled(!busy)
                            .show(ui)
                            .clicked()
                        {
                            self.shell_remove_confirmation = true;
                        }
                    } else if Pill::new(lang.settings_shell_install(), PillKind::Primary)
                        .icon(Icon::Download)
                        .height(36.0)
                        .enabled(!busy && known)
                        .show(ui)
                        .clicked()
                    {
                        self.install_shell_integration();
                    }
                    if Pill::new(lang.refresh(), PillKind::Ghost)
                        .icon(Icon::Refresh)
                        .height(36.0)
                        .enabled(self.requests.background_pending() == 0)
                        .show(ui)
                        .clicked()
                    {
                        self.refresh_shell_integration();
                    }
                });
            });
    }

    fn settings_maintenance(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        section_heading(ui, lang.maintenance_title(), lang.maintenance_body());
        ui.add_space(10.0);
        card_frame()
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                centered_wrapped_row(ui, |ui| {
                    if Pill::new(lang.refresh(), PillKind::Secondary)
                        .icon(Icon::Refresh)
                        .height(36.0)
                        .enabled(self.requests.background_pending() == 0 && self.paths.is_some())
                        .show(ui)
                        .clicked()
                    {
                        self.refresh_all();
                    }
                    if Pill::new(lang.sync_domains(), PillKind::Secondary)
                        .icon(Icon::Globe)
                        .height(36.0)
                        .enabled(self.requests.foreground_pending() == 0)
                        .show(ui)
                        .clicked()
                    {
                        self.sync_hosts();
                    }
                    if Pill::new(lang.repair_setup(), PillKind::Secondary)
                        .icon(Icon::Settings)
                        .height(36.0)
                        .enabled(self.requests.foreground_pending() == 0)
                        .show(ui)
                        .clicked()
                    {
                        self.setup();
                    }
                });
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "wide and stacked ledger share one row implementation"
    )]
    fn project_ledger(&mut self, ui: &mut egui::Ui, items: &[ProjectStatus]) {
        let lang = self.lang;
        let state_width = state_chip_width(
            ui,
            &[
                lang.badge_active(),
                lang.badge_stopped(),
                lang.badge_recovery(),
                lang.badge_unknown(),
            ],
        )
        .max(LEDGER_STATE_MIN_WIDTH);
        let required_width = LEDGER_NAME_WIDTH
            + LEDGER_DOMAIN_WIDTH
            + LEDGER_SERVICES_WIDTH
            + state_width
            + LEDGER_GAP * 4.0
            + LEDGER_ACTIONS_WIDTH;
        if ui.available_width() >= required_width {
            card_frame()
                .inner_margin(egui::Margin::same(0))
                .show(ui, |ui| {
                    ledger_header(ui, lang, state_width);
                    for (index, item) in items.iter().enumerate() {
                        if index > 0 {
                            let (line, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 1.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(line, 0, BORDER);
                        }
                        self.project_row_wide(ui, item, state_width);
                        if self.details.as_deref() == Some(&item.project.name) {
                            egui::Frame::NONE
                                .inner_margin(egui::Margin {
                                    left: 16,
                                    right: 16,
                                    top: 2,
                                    bottom: 14,
                                })
                                .show(ui, |ui| {
                                    self.project_details(ui, item);
                                });
                        }
                    }
                });
        } else {
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    ui.add_space(10.0);
                }
                let hover_id = ui.id().with(("project-card", &item.project.name));
                let previous: bool = ui.data(|data| data.get_temp(hover_id).unwrap_or(false));
                let tint = ui.ctx().animate_bool_with_time(hover_id, previous, 0.12);
                let fill = SURFACE.lerp_to_gamma(SURFACE_HOVER, tint);
                let transition = self
                    .project_transition
                    .as_ref()
                    .filter(|(name, _)| name == &item.project.name)
                    .map(|(_, transition)| *transition);
                let inner = card_frame()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(18, 16))
                    .show(ui, |ui| {
                        centered_row(ui, |ui| {
                            ui.label(strong(&item.project.name).size(BODY_SIZE).color(INK));
                            if let Some(transition) = transition {
                                transition_status(ui, lang, transition);
                            } else if item.recovery_needed {
                                recovery_chip_with_note(
                                    ui,
                                    lang.badge_recovery(),
                                    lang.recovery_hint(),
                                );
                            } else if self.daemon_online() {
                                state_chip(
                                    ui,
                                    item.running,
                                    lang.badge_active(),
                                    lang.badge_stopped(),
                                );
                            } else if self.projects_live {
                                state_chip_with_note(
                                    ui,
                                    item.running,
                                    lang.badge_active(),
                                    lang.badge_stopped(),
                                    lang.last_known_state(),
                                );
                            } else {
                                state_chip(ui, false, lang.badge_active(), lang.badge_unknown());
                            }
                        });
                        ui.add_space(2.0);
                        let domain = item.public_url.as_deref().unwrap_or(&item.project.hostname);
                        let domain_text = truncate_middle_to_width(
                            ui,
                            domain,
                            &egui::FontId::new(LABEL_SIZE, medium_family()),
                            ACCENT_TEXT,
                            ui.available_width(),
                        );
                        ui.add(
                            egui::Label::new(
                                medium(domain_text).size(LABEL_SIZE).color(ACCENT_TEXT),
                            )
                            .truncate(),
                        )
                        .on_hover_text(domain);
                        ui.label(
                            RichText::new(format!(
                                "PHP {} · {} · {}",
                                item.project.php,
                                web_label(item.project.web_server),
                                lang.database_name(item.project.database)
                            ))
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                        );
                        let path = item.project.path.display().to_string();
                        let path_text = truncate_middle_to_width(
                            ui,
                            &path,
                            &egui::FontId::new(MONO_SIZE, egui::FontFamily::Monospace),
                            INK_MUTED,
                            ui.available_width(),
                        );
                        ui.label(
                            RichText::new(path_text)
                                .size(MONO_SIZE)
                                .color(INK_MUTED)
                                .monospace(),
                        )
                        .on_hover_text(&path);
                        ui.add_space(10.0);
                        self.project_actions(ui, item, false);
                    });
                let hovered = ui.rect_contains_pointer(inner.response.rect);
                ui.data_mut(|data| data.insert_temp(hover_id, hovered));
                if self.details.as_deref() == Some(&item.project.name) {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin {
                            left: 18,
                            right: 18,
                            top: 0,
                            bottom: 10,
                        })
                        .show(ui, |ui| {
                            self.project_details(ui, item);
                        });
                }
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "wide row keeps its column layout in one place"
    )]
    fn project_row_wide(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, state_width: f32) {
        let lang = self.lang;
        let hover_id = ui.id().with(("project-row", &item.project.name));
        let previous: bool = ui.data(|data| data.get_temp(hover_id).unwrap_or(false));
        let tint = ui.ctx().animate_bool_with_time(hover_id, previous, 0.12);
        let fill = SURFACE.lerp_to_gamma(SURFACE_HOVER, tint);
        let cache = if item.project.supervisor.enabled {
            format!(
                "{} · {}",
                lang.cache_name(item.project.cache),
                lang.supervisor_tag()
            )
        } else {
            lang.cache_name(item.project.cache).to_owned()
        };
        let name = truncate_middle_to_width(
            ui,
            &item.project.name,
            &egui::FontId::new(BODY_SIZE, strong_family()),
            INK,
            LEDGER_NAME_WIDTH,
        );
        let name_meta = format!(
            "PHP {} · {}",
            item.project.php,
            web_label(item.project.web_server)
        );
        let name_height = text_height(ui, &name, egui::FontId::new(BODY_SIZE, strong_family()))
            + ui.spacing().item_spacing.y
            + text_height(
                ui,
                &name_meta,
                egui::FontId::new(SMALL_SIZE, egui::FontFamily::Proportional),
            );
        let domain = item
            .public_url
            .as_deref()
            .unwrap_or(&item.project.hostname)
            .to_owned();
        let domain_text = truncate_middle_to_width(
            ui,
            &domain,
            &egui::FontId::new(LABEL_SIZE, medium_family()),
            ACCENT_TEXT,
            LEDGER_DOMAIN_WIDTH,
        );
        let path = item.project.path.display().to_string();
        let path_text = truncate_middle_to_width(
            ui,
            &path,
            &egui::FontId::new(MONO_SIZE, egui::FontFamily::Monospace),
            INK_MUTED,
            LEDGER_DOMAIN_WIDTH,
        );
        let domain_height = text_height(
            ui,
            &domain_text,
            egui::FontId::new(LABEL_SIZE, medium_family()),
        ) + ui.spacing().item_spacing.y
            + text_height(
                ui,
                &path_text,
                egui::FontId::new(MONO_SIZE, egui::FontFamily::Monospace),
            );
        let database = lang.database_name(item.project.database).to_owned();
        let cache_text = truncate_middle_to_width(
            ui,
            &cache,
            &egui::FontId::new(SMALL_SIZE, egui::FontFamily::Proportional),
            INK_MUTED,
            LEDGER_SERVICES_WIDTH,
        );
        let services_height = text_height(
            ui,
            &database,
            egui::FontId::new(LABEL_SIZE, medium_family()),
        ) + ui.spacing().item_spacing.y
            + text_height(
                ui,
                &cache_text,
                egui::FontId::new(SMALL_SIZE, egui::FontFamily::Proportional),
            );
        let transition = self
            .project_transition
            .as_ref()
            .filter(|(name, _)| name == &item.project.name)
            .map(|(_, transition)| *transition);
        let state_height = if transition.is_some() {
            LEDGER_TRANSITION_HEIGHT
        } else {
            CHIP_HEIGHT
        };
        let inner = egui::Frame::NONE
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                centered_row(ui, |ui| {
                    centered_cell(ui, LEDGER_NAME_WIDTH, name_height, |ui| {
                        ui.add(egui::Label::new(strong(&name).color(INK)).truncate())
                            .on_hover_text(&item.project.name);
                        ui.label(RichText::new(&name_meta).size(SMALL_SIZE).color(INK_MUTED));
                    });
                    centered_cell(ui, LEDGER_DOMAIN_WIDTH, domain_height, |ui| {
                        ui.add(
                            egui::Label::new(
                                medium(&domain_text).size(LABEL_SIZE).color(ACCENT_TEXT),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&domain);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&path_text)
                                    .size(MONO_SIZE)
                                    .color(INK_MUTED)
                                    .monospace(),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&path);
                    });
                    centered_cell(ui, LEDGER_SERVICES_WIDTH, services_height, |ui| {
                        ui.label(medium(&database).size(LABEL_SIZE));
                        ui.add(
                            egui::Label::new(
                                RichText::new(&cache_text).size(SMALL_SIZE).color(INK_MUTED),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&cache);
                    });
                    centered_cell(ui, state_width, state_height, |ui| {
                        if let Some(transition) = transition {
                            transition_status(ui, lang, transition);
                        } else if item.recovery_needed {
                            recovery_chip(ui, lang.badge_recovery())
                                .on_hover_text(lang.recovery_hint());
                        } else if self.daemon_online() {
                            state_chip(ui, item.running, lang.badge_active(), lang.badge_stopped());
                        } else if self.projects_live {
                            state_chip(ui, item.running, lang.badge_active(), lang.badge_stopped())
                                .on_hover_text(lang.last_known_state());
                        } else {
                            state_chip(ui, false, lang.badge_active(), lang.badge_unknown());
                        }
                    });
                    self.project_actions(ui, item, true);
                });
            });
        let hovered = ui.rect_contains_pointer(inner.response.rect);
        ui.data_mut(|data| data.insert_temp(hover_id, hovered));
    }

    fn project_actions(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        if wide {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.project_crud_actions(ui, item, true);
                self.project_lifecycle_actions(ui, item, true);
            });
        } else {
            centered_wrapped_row(ui, |ui| {
                self.project_lifecycle_actions(ui, item, false);
                self.project_crud_actions(ui, item, false);
            });
        }
    }

    fn project_crud_actions(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        if wide {
            self.project_delete_action(ui, item, true);
            ui.add_space(6.0);
            self.project_edit_action(ui, item, true);
            self.project_move_action(ui, item, true);
            self.project_details_action(ui, item, true);
        } else {
            self.project_details_action(ui, item, false);
            self.project_edit_action(ui, item, false);
            self.project_move_action(ui, item, false);
            ui.add_space(6.0);
            self.project_delete_action(ui, item, false);
        }
    }

    fn project_move_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        let current = self
            .folders
            .folder_for(item.project.id)
            .map(|folder| folder.id);
        let folders = self.folders.folders.clone();
        let button = if wide {
            Pill::new("", PillKind::Ghost)
                .icon_only(Icon::Folder, lang.folder_move_to())
                .height(36.0)
                .show(ui)
                .on_hover_text(lang.folder_move_to())
        } else {
            Pill::new(lang.folder_move_to(), PillKind::Secondary)
                .icon(Icon::Folder)
                .height(36.0)
                .show(ui)
        };
        let mut choice: Option<Option<Uuid>> = None;
        let mut open_new = false;
        egui::Popup::menu(&button)
            .id(ui.id().with(("project-folder-menu", item.project.id)))
            .show(|ui| {
                ui.set_min_width(180.0);
                if ui
                    .selectable_label(current.is_none(), lang.folder_none())
                    .clicked()
                {
                    choice = Some(None);
                    ui.close();
                }
                for folder in &folders {
                    let label = truncate_middle(&folder.name, 34);
                    if ui
                        .selectable_label(current == Some(folder.id), &label)
                        .on_hover_text(&folder.name)
                        .clicked()
                    {
                        choice = Some(Some(folder.id));
                        ui.close();
                    }
                }
                if !folders.is_empty() {
                    ui.separator();
                }
                if ui.button(lang.folder_new()).clicked() {
                    open_new = true;
                    ui.close();
                }
            });
        if let Some(folder_id) = choice {
            self.assign_project_to_folder(item.project.id, folder_id);
        }
        if open_new {
            self.open_folder_create();
        }
    }

    fn project_details_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        let expanded = self.details.as_deref() == Some(&item.project.name);
        let chevron = if expanded {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        let details = if wide {
            Pill::new("", PillKind::Ghost)
                .icon_only(chevron, lang.project_details())
                .height(36.0)
                .show(ui)
                .on_hover_text(lang.project_details())
        } else {
            Pill::new(lang.project_details(), PillKind::Ghost)
                .icon(chevron)
                .height(36.0)
                .show(ui)
        };
        if details.clicked() {
            if expanded {
                self.clear_project_details();
            } else {
                self.clear_project_details();
                self.details = Some(item.project.name.clone());
                self.details_id = Some(item.project.id.to_string());
            }
        }
    }

    fn project_edit_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        let enabled = self.mutations_enabled();
        let edit = if wide {
            Pill::new("", PillKind::Ghost)
                .icon_only(Icon::Pencil, lang.action_edit())
                .height(36.0)
                .enabled(enabled)
                .show(ui)
                .on_hover_text(lang.action_edit())
        } else {
            Pill::new(lang.action_edit(), PillKind::Secondary)
                .icon(Icon::Pencil)
                .height(36.0)
                .enabled(enabled)
                .show(ui)
        };
        if edit.clicked() {
            self.edit_project_settings(&item.project);
        }
    }

    fn project_delete_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        let enabled = self.mutations_enabled();
        let delete = if wide {
            Pill::new("", PillKind::GhostDanger)
                .icon_only(Icon::Trash, lang.action_delete())
                .height(36.0)
                .enabled(enabled)
                .show(ui)
                .on_hover_text(lang.action_delete())
        } else {
            Pill::new(lang.action_delete(), PillKind::GhostDanger)
                .icon(Icon::Trash)
                .height(36.0)
                .enabled(enabled)
                .show(ui)
        };
        if delete.clicked() {
            self.remove_confirmation = Some(item.project.name.clone());
            self.remove_confirmation_id = Some(item.project.id.to_string());
        }
    }

    fn project_lifecycle_actions(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        if !self.daemon_ready() {
            return;
        }
        if let Some((name, _)) = &self.project_transition
            && name == &item.project.name
        {
            return;
        }
        if item.recovery_needed {
            // Cleanup must finish before a start can claim the project again.
            self.project_stop_action(ui, item, wide);
            return;
        }
        if item.running {
            self.project_stop_action(ui, item, wide);
            self.project_restart_action(ui, item, wide);
            self.project_open_action(ui, item, wide);
            self.project_mail_action(ui, item, wide);
        } else {
            let start = Pill::new(lang.action_start(), PillKind::Primary)
                .icon(Icon::Play)
                .height(36.0)
                .min_width(96.0)
                .enabled(self.mutations_enabled())
                .show(ui);
            if start.clicked() {
                self.project_transition =
                    Some((item.project.name.clone(), ProjectTransition::Starting));
                self.request(
                    Action::StartProject,
                    Request::ProjectStart {
                        name: item.project.name.clone(),
                    },
                );
            }
        }
    }

    fn project_stop_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        let hint = if item.recovery_needed {
            lang.recovery_hint()
        } else {
            lang.action_stop()
        };
        let stop = if wide {
            Pill::new("", PillKind::Secondary)
                .icon_only(Icon::Stop, hint)
                .height(36.0)
                .enabled(self.mutations_enabled())
                .show(ui)
                .on_hover_text(hint)
        } else {
            Pill::new(lang.action_stop(), PillKind::Secondary)
                .icon(Icon::Stop)
                .height(36.0)
                .enabled(self.mutations_enabled())
                .show(ui)
                .on_hover_text(hint)
        };
        if stop.clicked() {
            self.project_transition =
                Some((item.project.name.clone(), ProjectTransition::Stopping));
            self.request(
                Action::StopProject,
                Request::ProjectStop {
                    name: item.project.name.clone(),
                },
            );
        }
    }

    fn project_restart_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        let restart = if wide {
            Pill::new("", PillKind::Secondary)
                .icon_only(Icon::Refresh, lang.action_restart())
                .height(36.0)
                .enabled(self.mutations_enabled())
                .show(ui)
                .on_hover_text(lang.action_restart())
        } else {
            Pill::new(lang.action_restart(), PillKind::Secondary)
                .icon(Icon::Refresh)
                .height(36.0)
                .enabled(self.mutations_enabled())
                .show(ui)
        };
        if restart.clicked() {
            self.project_transition =
                Some((item.project.name.clone(), ProjectTransition::Restarting));
            self.request(
                Action::RestartProject,
                Request::ProjectRestart {
                    name: item.project.name.clone(),
                },
            );
        }
    }

    fn project_open_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let lang = self.lang;
        let open = if wide {
            Pill::new("", PillKind::Ghost)
                .icon_only(Icon::External, lang.action_open())
                .height(36.0)
                .show(ui)
                .on_hover_text(lang.action_open())
        } else {
            Pill::new(lang.action_open(), PillKind::Secondary)
                .icon(Icon::External)
                .height(36.0)
                .show(ui)
        };
        if open.clicked() {
            self.open_project_url(
                &item.project.hostname,
                item.project.web_port,
                item.public_url.as_deref(),
            );
        }
    }

    fn project_mail_action(&mut self, ui: &mut egui::Ui, item: &ProjectStatus, wide: bool) {
        let Some(url) = item.mail_web_url.as_deref() else {
            return;
        };
        let mail = if wide {
            Pill::new("", PillKind::Ghost)
                .icon_only(Icon::Mail, "Mailpit")
                .height(36.0)
                .show(ui)
                .on_hover_text("Mailpit")
        } else {
            Pill::new("Mailpit", PillKind::Secondary)
                .icon(Icon::Mail)
                .height(36.0)
                .show(ui)
        };
        if mail.clicked() {
            self.open_url(url);
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "metadata, environment disclosure and the destructive action share one panel"
    )]
    fn project_details(&mut self, ui: &mut egui::Ui, item: &ProjectStatus) {
        let lang = self.lang;
        let project = &item.project;
        ui.label(
            RichText::new(format!(
                "{} · {}",
                lang.profile_name(project.profile),
                project.document_root.display()
            ))
            .size(SMALL_SIZE)
            .color(INK_MUTED),
        );
        if !project.additional_domains.is_empty() {
            ui.label(
                RichText::new(format!(
                    "{}: {}",
                    lang.additional_domains_label(),
                    project.additional_domains.join(", ")
                ))
                .size(SMALL_SIZE)
                .color(INK_MUTED),
            );
        }
        ui.label(
            RichText::new(format!(
                "HTTP 127.0.0.1:{} · DB 127.0.0.1:{}",
                project
                    .web_port
                    .map_or_else(|| "-".to_owned(), |port| port.to_string()),
                project
                    .database_port
                    .map_or_else(|| "-".to_owned(), |port| port.to_string()),
            ))
            .size(SMALL_SIZE)
            .color(INK_MUTED),
        );
        ui.add_space(8.0);
        if self.environment.is_none() && self.environment_error.is_none() {
            let loading = self
                .requests
                .pending(&requests::Query::Environment(project.name.clone()));
            centered_row(ui, |ui| {
                if Pill::new(lang.reveal_environment(), PillKind::Secondary)
                    .height(36.0)
                    .enabled(self.mutations_enabled() && !loading)
                    .show(ui)
                    .clicked()
                {
                    self.request(
                        Action::LoadEnvironment(project.name.clone()),
                        Request::ProjectEnvironment {
                            name: project.name.clone(),
                        },
                    );
                }
                if loading {
                    ui.spinner();
                    ui.label(
                        RichText::new(lang.operation_busy())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                }
            });
        } else if let Some(values) = &self.environment {
            ui.label(
                RichText::new(lang.environment_help())
                    .size(SMALL_SIZE)
                    .color(INK_MUTED),
            );
            let mut dotenv = String::new();
            for (key, value) in values {
                let _ = writeln!(dotenv, "{key}={value}");
            }
            if Pill::new(lang.copy_environment(), PillKind::Secondary)
                .icon(Icon::Copy)
                .height(36.0)
                .show(ui)
                .clicked()
            {
                ui.ctx().copy_text(dotenv.clone());
            }
            ui.add_space(6.0);
            egui::Frame::NONE
                .fill(SURFACE_MUTED)
                .corner_radius(RADIUS_CONTROL)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.add(
                        egui::TextEdit::multiline(&mut dotenv)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .desired_rows(values.len().min(12))
                            .interactive(false)
                            .frame(egui::Frame::NONE),
                    );
                });
        } else if let Some(error) = &self.environment_error {
            ui.label(
                RichText::new(lang.environment_failed())
                    .size(SMALL_SIZE)
                    .color(DANGER),
            );
            ui.collapsing(lang.technical_details(), |ui| {
                ui.label(error);
            });
            if Pill::new(lang.refresh(), PillKind::Secondary)
                .height(36.0)
                .show(ui)
                .clicked()
            {
                self.environment_error = None;
            }
        }
        self.database_section(ui, project);
        ui.add_space(10.0);
        egui::CollapsingHeader::new(lang.advanced())
            .default_open(false)
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Node.js {} · Composer {}",
                            project.node, project.composer
                        ))
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                    )
                    .wrap(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(lang.project_options(
                            project.supervisor.enabled,
                            project.cron.len(),
                            project.mail,
                            project.autostart,
                        ))
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                ui.label(
                    strong(lang.php_settings_title())
                        .size(LABEL_SIZE)
                        .color(INK),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{} {} · {} {} · {} {} · {} {}s · {} {}",
                            lang.memory_limit_label(),
                            project.php_settings.memory_limit,
                            lang.upload_limit_label(),
                            project.php_settings.upload_max_filesize,
                            lang.post_limit_label(),
                            project.php_settings.post_max_size,
                            lang.max_execution_label(),
                            project.php_settings.max_execution_time,
                            lang.display_errors_label(),
                            if project.php_settings.display_errors {
                                lang.state_on()
                            } else {
                                lang.state_off()
                            },
                        ))
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                    )
                    .wrap(),
                );
                self.xdebug_section(ui, project);
                self.cms_section(ui, project);
            });
        ui.add_space(6.0);
    }

    fn load_xdebug(&mut self, name: &str) {
        self.xdebug_error = None;
        self.request(
            Action::LoadXdebug(name.to_owned()),
            Request::XdebugStatus {
                project: name.to_owned(),
            },
        );
    }

    #[expect(
        clippy::too_many_lines,
        reason = "xdebug status controls and diagnostics share one panel"
    )]
    fn xdebug_section(&mut self, ui: &mut egui::Ui, project: &Project) {
        let lang = self.lang;
        if self.xdebug_for.as_deref() != Some(project.name.as_str()) {
            self.xdebug_for = Some(project.name.clone());
            self.xdebug_state = None;
            self.xdebug_error = None;
        }
        let loading = self
            .requests
            .pending(&requests::Query::Xdebug(project.name.clone()));
        if self.daemon_ready()
            && self.requests.foreground_pending() == 0
            && self.xdebug_state.is_none()
            && self.xdebug_error.is_none()
            && !loading
        {
            self.load_xdebug(&project.name);
        }
        let enabled = self
            .xdebug_state
            .as_ref()
            .map_or(project.xdebug.enabled, |state| state.enabled);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(strong(lang.xdebug_title()).size(LABEL_SIZE).color(INK));
            ui.label(
                RichText::new(if enabled {
                    lang.badge_active()
                } else {
                    lang.badge_stopped()
                })
                .size(SMALL_SIZE)
                .color(if enabled { SUCCESS } else { INK_MUTED }),
            );
        });
        centered_row(ui, |ui| {
            if Pill::new(
                if enabled {
                    lang.xdebug_disable()
                } else {
                    lang.xdebug_enable()
                },
                PillKind::Secondary,
            )
            .height(36.0)
            .enabled(self.mutations_enabled() && !loading)
            .show(ui)
            .clicked()
            {
                let action = if enabled {
                    XdebugAction::Off
                } else {
                    XdebugAction::On
                };
                self.request(
                    Action::SetXdebug(project.name.clone()),
                    Request::XdebugSet {
                        project: project.name.clone(),
                        action,
                    },
                );
            }
            if Pill::new(lang.refresh(), PillKind::Ghost)
                .icon(Icon::Refresh)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .enabled(self.daemon_ready() && !loading)
                .show(ui)
                .clicked()
            {
                self.load_xdebug(&project.name);
            }
            if loading {
                ui.spinner();
            }
        });
        if let Some(error) = &self.xdebug_error {
            ui.add(egui::Label::new(RichText::new(error).size(SMALL_SIZE).color(DANGER)).wrap());
        }
        if let Some(state) = &self.xdebug_state {
            ui.add_space(4.0);
            egui::Grid::new(("xdebug-details", &project.name))
                .num_columns(2)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(lang.xdebug_effective_mode())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    ui.label(
                        RichText::new(&state.effective_mode)
                            .size(SMALL_SIZE)
                            .color(INK),
                    );
                    ui.end_row();
                    ui.label(
                        RichText::new(lang.xdebug_extension())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    ui.label(
                        RichText::new(if state.extension_available {
                            lang.xdebug_available()
                        } else {
                            lang.xdebug_unavailable()
                        })
                        .size(SMALL_SIZE)
                        .color(INK),
                    );
                    ui.end_row();
                    ui.label(
                        RichText::new(lang.xdebug_client())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{}:{} · {}",
                            state.client_host, state.client_port, state.start_with_request
                        ))
                        .size(SMALL_SIZE)
                        .color(INK),
                    );
                    ui.end_row();
                    ui.label(
                        RichText::new(lang.xdebug_output())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    let output = state.output_dir.display().to_string();
                    ui.add(
                        egui::Label::new(
                            RichText::new(truncate_middle(&output, 52))
                                .size(SMALL_SIZE)
                                .color(INK),
                        )
                        .truncate(),
                    )
                    .on_hover_text(output);
                    ui.end_row();
                });
            ui.add_space(4.0);
            ui.collapsing(lang.xdebug_diagnostics(), |ui| {
                for item in &state.diagnostics {
                    ui.horizontal_wrapped(|ui| {
                        let color = if item.level.eq_ignore_ascii_case("ERROR") {
                            DANGER
                        } else if item.level.eq_ignore_ascii_case("WARNING")
                            || item.level.eq_ignore_ascii_case("WARN")
                        {
                            WARNING
                        } else {
                            SUCCESS
                        };
                        ui.label(
                            RichText::new(&item.level)
                                .size(SMALL_SIZE)
                                .color(color)
                                .monospace(),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{}: {}", item.check, item.detail))
                                    .size(SMALL_SIZE)
                                    .color(INK),
                            )
                            .wrap(),
                        );
                    });
                    if let Some(fix) = &item.fix {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("  {fix}"))
                                    .size(SMALL_SIZE)
                                    .color(INK_MUTED),
                            )
                            .wrap(),
                        );
                    }
                }
            });
        }
    }

    fn load_cms(&mut self, name: &str) {
        self.cms_error = None;
        self.request(
            Action::LoadCms(name.to_owned()),
            Request::CmsConnectionPreview {
                project: name.to_owned(),
            },
        );
    }

    #[expect(
        clippy::too_many_lines,
        reason = "CMS preview, actions and status share one panel"
    )]
    fn cms_section(&mut self, ui: &mut egui::Ui, project: &Project) {
        if !matches!(
            project.profile,
            Profile::Wordpress | Profile::Drupal | Profile::ProcessWire
        ) {
            return;
        }
        let lang = self.lang;
        if self.cms_for.as_deref() != Some(project.name.as_str()) {
            self.cms_for = Some(project.name.clone());
            self.cms_report = None;
            self.cms_error = None;
        }
        let loading = self
            .requests
            .pending(&requests::Query::CmsConnection(project.name.clone()));
        if self.daemon_ready()
            && self.requests.foreground_pending() == 0
            && self.cms_report.is_none()
            && self.cms_error.is_none()
            && !loading
        {
            self.load_cms(&project.name);
        }
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(10.0);
        section_heading(ui, lang.cms_title(), lang.cms_body());
        ui.add_space(6.0);
        let report = self.cms_report.clone();
        centered_wrapped_row(ui, |ui| {
            if Pill::new(lang.cms_refresh(), PillKind::Ghost)
                .icon(Icon::Refresh)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .enabled(self.daemon_ready() && !loading)
                .show(ui)
                .clicked()
            {
                self.load_cms(&project.name);
            }
            if let Some(report) = &report {
                if report.applicable
                    && Pill::new(lang.cms_apply(), PillKind::Primary)
                        .height(theme::COMPACT_CONTROL_HEIGHT)
                        .enabled(self.mutations_enabled() && !report.applied && !loading)
                        .show(ui)
                        .clicked()
                {
                    self.cms_confirm = Some((project.name.clone(), CmsOperation::Apply));
                }
                if Pill::new(lang.cms_remove(), PillKind::Secondary)
                    .height(theme::COMPACT_CONTROL_HEIGHT)
                    .enabled(self.mutations_enabled() && report.applied && !loading)
                    .show(ui)
                    .clicked()
                {
                    self.cms_confirm = Some((project.name.clone(), CmsOperation::Remove));
                }
                if Pill::new(lang.cms_rollback(), PillKind::Secondary)
                    .height(theme::COMPACT_CONTROL_HEIGHT)
                    .enabled(self.mutations_enabled() && report.backup_available && !loading)
                    .show(ui)
                    .clicked()
                {
                    self.cms_confirm = Some((project.name.clone(), CmsOperation::Rollback));
                }
            }
            if loading {
                ui.spinner();
            }
        });
        if let Some(error) = &self.cms_error {
            ui.add(egui::Label::new(RichText::new(error).size(SMALL_SIZE).color(DANGER)).wrap());
        }
        if let Some(report) = &report {
            ui.add_space(4.0);
            egui::Grid::new(("cms-details", &project.name))
                .num_columns(2)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(lang.cms_target())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    let target = if report.target.is_empty() {
                        "-".to_owned()
                    } else {
                        report.target.clone()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(truncate_middle(&target, 52))
                                .size(SMALL_SIZE)
                                .color(INK)
                                .monospace(),
                        )
                        .truncate(),
                    )
                    .on_hover_text(target);
                    ui.end_row();
                    ui.label(
                        RichText::new(lang.cms_status_label())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{} · {} · {}",
                                if report.applicable {
                                    if report.applied {
                                        lang.cms_status_applied()
                                    } else {
                                        lang.cms_status_not_applied()
                                    }
                                } else {
                                    lang.cms_not_applicable()
                                },
                                if report.backup_available {
                                    lang.cms_backup()
                                } else {
                                    lang.cms_no_backup()
                                },
                                report.message
                            ))
                            .size(SMALL_SIZE)
                            .color(INK),
                        )
                        .wrap(),
                    );
                    ui.end_row();
                });
            if !report.block.is_empty() {
                ui.add_space(4.0);
                ui.collapsing(lang.cms_preview_label(), |ui| {
                    let mut block = report.block.clone();
                    egui::Frame::NONE
                        .fill(SURFACE_MUTED)
                        .corner_radius(RADIUS_CONTROL)
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut block)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(8)
                                    .interactive(false)
                                    .frame(egui::Frame::NONE),
                            );
                        });
                });
            }
        }
    }

    fn cms_confirm_ui(&mut self, context: &egui::Context) {
        let Some((project, operation)) = self.cms_confirm.clone() else {
            return;
        };
        let lang = self.lang;
        let busy = self.requests.foreground_pending() > 0;
        let ready = self.daemon_ready();
        let modal = egui::Modal::new(egui::Id::new("cms_confirm")).show(context, |ui| {
            ui.set_width(theme::MODAL_WIDTH);
            ui.label(strong(lang.cms_title()).size(SECTION_TITLE_SIZE));
            ui.add_space(6.0);
            let message = match operation {
                CmsOperation::Apply => lang.cms_confirm_apply(&project),
                CmsOperation::Remove => lang.cms_confirm_remove(&project),
                CmsOperation::Rollback => lang.cms_confirm_rollback(&project),
            };
            ui.add(egui::Label::new(RichText::new(message).color(INK_MUTED)).wrap());
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, kind) = match operation {
                    CmsOperation::Apply => (lang.cms_apply(), PillKind::Primary),
                    CmsOperation::Remove => (lang.cms_remove(), PillKind::Danger),
                    CmsOperation::Rollback => (lang.cms_rollback(), PillKind::Danger),
                };
                if Pill::new(label, kind)
                    .icon(if operation == CmsOperation::Apply {
                        Icon::Check
                    } else {
                        Icon::Warning
                    })
                    .height(36.0)
                    .enabled(!busy && ready)
                    .show(ui)
                    .clicked()
                {
                    self.cms_confirm = None;
                    let request = match operation {
                        CmsOperation::Apply => Request::CmsConnectionApply {
                            project: project.clone(),
                            confirm: true,
                        },
                        CmsOperation::Remove => Request::CmsConnectionRemove {
                            project: project.clone(),
                            confirm: true,
                        },
                        CmsOperation::Rollback => Request::CmsConnectionRollback {
                            project: project.clone(),
                            confirm: true,
                        },
                    };
                    self.request(Action::Cms(project.clone()), request);
                }
                if Pill::new(lang.cancel(), PillKind::Ghost)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    self.cms_confirm = None;
                }
            });
        });
        if modal.should_close() && !busy {
            self.cms_confirm = None;
        }
    }

    /// Resets per-project panel state; the section below issues the one load.
    fn prepare_database_panel(&mut self, project: &Project) {
        self.database_for = Some(project.name.clone());
        self.database_snapshots.clear();
        self.database_loaded = false;
        self.database_error = None;
        self.database_name.clear();
        self.database_safety = true;
        self.database_dialog = None;
        self.database_dialog_error = None;
        self.database_confirm = None;
    }

    fn load_snapshots(&mut self, name: &str) {
        self.database_error = None;
        self.request(
            Action::LoadSnapshots(name.to_owned()),
            Request::DatabaseSnapshotList {
                project: name.to_owned(),
            },
        );
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the snapshot table and its actions read as one panel"
    )]
    fn database_section(&mut self, ui: &mut egui::Ui, project: &Project) {
        let lang = self.lang;
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(
                strong(lang.database_management())
                    .size(SECTION_TITLE_SIZE)
                    .color(INK),
            );
            if project.database != Database::None {
                ui.label(
                    RichText::new(lang.database_name(project.database))
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                );
            }
        });
        if project.database == Database::None {
            ui.add(
                egui::Label::new(
                    RichText::new(lang.database_unavailable())
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                )
                .wrap(),
            );
            return;
        }
        if self.database_for.as_deref() != Some(&project.name) {
            self.prepare_database_panel(project);
        }
        // Derive loading from the owned request instead of mirroring it in a
        // second flag: a reply dropped by a newer mutation must re-arm the
        // automatic load instead of leaving a permanent spinner.
        let loading = self
            .requests
            .pending(&requests::Query::Snapshots(project.name.clone()));
        if self.daemon_ready()
            && self.requests.foreground_pending() == 0
            && !self.database_loaded
            && !loading
            && self.database_error.is_none()
        {
            self.load_snapshots(&project.name);
        }
        let enabled = self.mutations_enabled();
        ui.add_space(8.0);
        centered_row(ui, |ui| {
            let label = form_label(ui, lang.database_snapshot_name());
            let create = Pill::new(lang.database_create_snapshot(), PillKind::Primary)
                .icon(Icon::Plus)
                .height(theme::FIELD_HEIGHT)
                .enabled(enabled);
            let width = (ui.available_width() - create.measure(ui) - 10.0).clamp(150.0, 360.0);
            single_line_field(ui, &mut self.database_name, width, "before-update")
                .labelled_by(label.id);
            if create.show(ui).clicked() {
                let name = self.database_name.trim();
                let requested = (!name.is_empty()).then(|| name.to_owned());
                self.database_name.clear();
                self.database_error = None;
                self.request(
                    Action::DatabaseCreate(project.name.clone()),
                    Request::DatabaseSnapshotCreate {
                        project: project.name.clone(),
                        name: requested,
                    },
                );
            }
        });
        ui.add_space(6.0);
        centered_row(ui, |ui| {
            if Pill::new(lang.database_refresh(), PillKind::Ghost)
                .icon(Icon::Refresh)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .enabled(enabled && !loading)
                .show(ui)
                .clicked()
            {
                self.load_snapshots(&project.name);
            }
            if Pill::new(lang.database_export(), PillKind::Secondary)
                .icon(Icon::Download)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .enabled(enabled)
                .show(ui)
                .clicked()
            {
                self.database_dialog_error = None;
                self.database_dialog = Some(DatabaseDialog::Export {
                    project: project.name.clone(),
                    path: default_export_path(&project.name),
                    force: false,
                });
            }
            if Pill::new(lang.database_import(), PillKind::Secondary)
                .icon(Icon::Folder)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .enabled(enabled)
                .show(ui)
                .clicked()
            {
                self.database_dialog_error = None;
                self.database_dialog = Some(DatabaseDialog::Import {
                    project: project.name.clone(),
                    path: String::new(),
                    no_drop: false,
                    safety: self.database_safety,
                });
            }
            if Pill::new(lang.database_cleanup(), PillKind::GhostDanger)
                .icon(Icon::Trash)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .enabled(enabled && !self.database_snapshots.is_empty())
                .show(ui)
                .clicked()
            {
                self.database_confirm = Some(DatabaseConfirm::Cleanup {
                    project: project.name.clone(),
                });
            }
            if loading || self.requests.foreground_pending() > 0 {
                ui.spinner();
                ui.label(
                    RichText::new(if loading {
                        lang.database_loading()
                    } else {
                        lang.database_busy()
                    })
                    .size(SMALL_SIZE)
                    .color(INK_MUTED),
                );
            }
        });
        if let Some(error) = &self.database_error {
            ui.add_space(6.0);
            callout(ui, CalloutKind::Danger, Icon::Warning, |ui| {
                ui.vertical(|ui| {
                    ui.label(strong(lang.database_load_failed()).color(DANGER));
                    ui.add(
                        egui::Label::new(RichText::new(error).size(SMALL_SIZE).color(INK_MUTED))
                            .wrap(),
                    );
                });
            });
        }
        ui.add_space(6.0);
        ui.label(
            strong(lang.database_snapshots())
                .size(LABEL_SIZE)
                .color(INK),
        );
        let snapshots = self.database_snapshots.clone();
        if snapshots.is_empty() {
            if self.database_loaded {
                ui.label(
                    RichText::new(lang.database_empty())
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                );
            }
            return;
        }
        egui::Grid::new(("database-snapshots", &project.name))
            .num_columns(4)
            .spacing([18.0, 8.0])
            .striped(true)
            .show(ui, |ui| {
                for heading in [
                    lang.database_snapshot_column(),
                    lang.database_created_column(),
                    lang.database_size_column(),
                    lang.database_actions_column(),
                ] {
                    ui.label(strong(heading).size(SMALL_SIZE).color(INK_MUTED));
                }
                ui.end_row();
                for snapshot in &snapshots {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(medium(truncate_middle(&snapshot.name, 36)).color(INK))
                                .on_hover_text(&snapshot.name);
                            if snapshot.safety {
                                ui.label(
                                    RichText::new(lang.database_safety_tag())
                                        .size(SMALL_SIZE)
                                        .color(WARNING),
                                );
                            }
                        });
                        ui.label(
                            RichText::new(format!(
                                "{:?} {}",
                                snapshot.engine, snapshot.engine_version
                            ))
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                        );
                    });
                    ui.label(
                        RichText::new(snapshot.created_at.format("%Y-%m-%d %H:%M").to_string())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    ui.label(
                        RichText::new(human_size(snapshot.size_bytes))
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    centered_row(ui, |ui| {
                        if Pill::new(lang.database_restore(), PillKind::Secondary)
                            .height(theme::COMPACT_CONTROL_HEIGHT)
                            .enabled(enabled)
                            .show(ui)
                            .clicked()
                        {
                            self.database_safety = true;
                            self.database_confirm = Some(DatabaseConfirm::Restore {
                                project: project.name.clone(),
                                name: snapshot.name.clone(),
                                selector: SnapshotSelector::Name(snapshot.name.clone()),
                            });
                        }
                        if Pill::new(lang.action_delete(), PillKind::GhostDanger)
                            .icon(Icon::Trash)
                            .height(theme::COMPACT_CONTROL_HEIGHT)
                            .enabled(enabled)
                            .show(ui)
                            .clicked()
                        {
                            self.database_confirm = Some(DatabaseConfirm::Delete {
                                project: project.name.clone(),
                                name: snapshot.name.clone(),
                                selector: SnapshotSelector::Name(snapshot.name.clone()),
                            });
                        }
                    });
                    ui.end_row();
                }
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "every database dialog shares the same modal frame"
    )]
    fn database_dialog_ui(&mut self, context: &egui::Context) {
        let Some(dialog) = self.database_dialog.clone() else {
            return;
        };
        let lang = self.lang;
        let busy = self.requests.foreground_pending() > 0;
        let ready = self.daemon_ready();
        match dialog {
            DatabaseDialog::Export {
                project,
                mut path,
                mut force,
            } => {
                let modal =
                    egui::Modal::new(egui::Id::new("database_export")).show(context, |ui| {
                        ui.set_width(theme::MODAL_WIDTH);
                        ui.label(strong(lang.database_export_title()).size(SECTION_TITLE_SIZE));
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(lang.database_export_body()).color(INK_MUTED),
                            )
                            .wrap(),
                        );
                        ui.add_space(12.0);
                        let label = form_label(ui, lang.database_path());
                        single_line_field(ui, &mut path, ui.available_width().max(120.0), "")
                            .labelled_by(label.id);
                        ui.add_space(6.0);
                        let _ = check_row(ui, &mut force, lang.database_replace_existing());
                        if let Some(error) = &self.database_dialog_error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(error).size(SMALL_SIZE).color(DANGER));
                        }
                        ui.add_space(14.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Pill::new(lang.database_export(), PillKind::Primary)
                                .icon(Icon::Download)
                                .height(36.0)
                                .enabled(!busy && ready)
                                .show(ui)
                                .clicked()
                            {
                                if path.trim().is_empty() || !Path::new(path.trim()).is_absolute() {
                                    self.database_dialog_error =
                                        Some(lang.database_absolute_path().to_owned());
                                } else {
                                    self.database_dialog = None;
                                    self.database_dialog_error = None;
                                    self.request(
                                        Action::DatabaseExport(project.clone()),
                                        Request::DatabaseExport {
                                            project: project.clone(),
                                            destination: PathBuf::from(path.trim()),
                                            compression: None,
                                            overwrite: force,
                                        },
                                    );
                                }
                            }
                            if Pill::new(lang.cancel(), PillKind::Ghost)
                                .height(36.0)
                                .show(ui)
                                .clicked()
                            {
                                self.database_dialog = None;
                                self.database_dialog_error = None;
                            }
                        });
                    });
                if modal.should_close() && !busy {
                    self.database_dialog = None;
                    self.database_dialog_error = None;
                }
                if self.database_dialog.is_some() {
                    self.database_dialog = Some(DatabaseDialog::Export {
                        project,
                        path,
                        force,
                    });
                }
            }
            DatabaseDialog::Import {
                project,
                mut path,
                mut no_drop,
                mut safety,
            } => {
                let modal =
                    egui::Modal::new(egui::Id::new("database_import")).show(context, |ui| {
                        ui.set_width(theme::MODAL_WIDTH);
                        ui.label(strong(lang.database_import_title()).size(SECTION_TITLE_SIZE));
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(lang.database_import_body()).color(INK_MUTED),
                            )
                            .wrap(),
                        );
                        ui.add_space(12.0);
                        let label = form_label(ui, lang.database_path());
                        single_line_field(ui, &mut path, ui.available_width().max(120.0), "")
                            .labelled_by(label.id);
                        ui.add_space(6.0);
                        let _ = check_row(ui, &mut no_drop, lang.database_keep_existing());
                        let _ = check_row(ui, &mut safety, lang.database_safety_first());
                        if let Some(error) = &self.database_dialog_error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(error).size(SMALL_SIZE).color(DANGER));
                        }
                        ui.add_space(14.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Pill::new(lang.database_import(), PillKind::Danger)
                                .icon(Icon::Warning)
                                .height(36.0)
                                .enabled(!busy && ready)
                                .show(ui)
                                .clicked()
                            {
                                if path.trim().is_empty() || !Path::new(path.trim()).is_absolute() {
                                    self.database_dialog_error =
                                        Some(lang.database_absolute_path().to_owned());
                                } else {
                                    self.database_safety = safety;
                                    self.database_dialog = None;
                                    self.database_dialog_error = None;
                                    self.request(
                                        Action::DatabaseImport(project.clone()),
                                        Request::DatabaseImport {
                                            project: project.clone(),
                                            source: PathBuf::from(path.trim()),
                                            no_drop,
                                            safety_snapshot: safety,
                                            confirm: true,
                                        },
                                    );
                                }
                            }
                            if Pill::new(lang.cancel(), PillKind::Ghost)
                                .height(36.0)
                                .show(ui)
                                .clicked()
                            {
                                self.database_dialog = None;
                                self.database_dialog_error = None;
                            }
                        });
                    });
                if modal.should_close() && !busy {
                    self.database_dialog = None;
                    self.database_dialog_error = None;
                }
                if self.database_dialog.is_some() {
                    self.database_dialog = Some(DatabaseDialog::Import {
                        project,
                        path,
                        no_drop,
                        safety,
                    });
                }
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "restore and import confirmations share one auditable flow"
    )]
    fn database_confirm_ui(&mut self, context: &egui::Context) {
        let Some(confirm) = self.database_confirm.clone() else {
            return;
        };
        let lang = self.lang;
        let busy = self.requests.foreground_pending() > 0;
        let ready = self.daemon_ready();
        let modal = egui::Modal::new(egui::Id::new("database_confirm")).show(context, |ui| {
            ui.set_width(theme::MODAL_WIDTH);
            match &confirm {
                DatabaseConfirm::Restore {
                    project,
                    name,
                    selector,
                } => {
                    ui.label(strong(lang.database_restore_title()).size(SECTION_TITLE_SIZE));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(lang.database_restore_body(name, project))
                                .color(INK_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    let _ = check_row(ui, &mut self.database_safety, lang.database_safety_first());
                    if !self.database_safety {
                        ui.add(
                            egui::Label::new(
                                RichText::new(lang.database_no_safety())
                                    .size(SMALL_SIZE)
                                    .color(WARNING),
                            )
                            .wrap(),
                        );
                    }
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Pill::new(lang.database_restore(), PillKind::Danger)
                            .icon(Icon::Warning)
                            .height(36.0)
                            .enabled(!busy && ready)
                            .show(ui)
                            .clicked()
                        {
                            self.database_confirm = None;
                            self.request(
                                Action::DatabaseRestore(project.clone()),
                                Request::DatabaseSnapshotRestore {
                                    project: project.clone(),
                                    snapshot: selector.clone(),
                                    safety_snapshot: self.database_safety,
                                    confirm: true,
                                },
                            );
                        }
                        if Pill::new(lang.cancel(), PillKind::Ghost)
                            .height(36.0)
                            .show(ui)
                            .clicked()
                        {
                            self.database_confirm = None;
                        }
                    });
                }
                DatabaseConfirm::Delete {
                    project,
                    name,
                    selector,
                } => {
                    ui.label(strong(lang.database_delete_title()).size(SECTION_TITLE_SIZE));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(lang.database_delete_body(name, project))
                                .color(INK_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Pill::new(lang.action_delete(), PillKind::Danger)
                            .icon(Icon::Trash)
                            .height(36.0)
                            .enabled(!busy && ready)
                            .show(ui)
                            .clicked()
                        {
                            self.database_confirm = None;
                            self.request(
                                Action::DatabaseDelete(project.clone()),
                                Request::DatabaseSnapshotDelete {
                                    project: project.clone(),
                                    snapshot: selector.clone(),
                                    confirm: true,
                                },
                            );
                        }
                        if Pill::new(lang.cancel(), PillKind::Ghost)
                            .height(36.0)
                            .show(ui)
                            .clicked()
                        {
                            self.database_confirm = None;
                        }
                    });
                }
                DatabaseConfirm::Cleanup { project } => {
                    ui.label(strong(lang.database_cleanup_title()).size(SECTION_TITLE_SIZE));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(lang.database_cleanup_body(project)).color(INK_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Pill::new(lang.database_cleanup(), PillKind::Danger)
                            .icon(Icon::Trash)
                            .height(36.0)
                            .enabled(!busy && ready)
                            .show(ui)
                            .clicked()
                        {
                            self.database_confirm = None;
                            self.request(
                                Action::DatabaseCleanup(project.clone()),
                                Request::DatabaseSnapshotCleanup {
                                    project: project.clone(),
                                    confirm: true,
                                },
                            );
                        }
                        if Pill::new(lang.cancel(), PillKind::Ghost)
                            .height(36.0)
                            .show(ui)
                            .clicked()
                        {
                            self.database_confirm = None;
                        }
                    });
                }
            }
        });
        if modal.should_close() && !busy {
            self.database_confirm = None;
        }
    }

    fn load_logs(&mut self) {
        self.logs_loaded = true;
        let Some(paths) = self.paths.as_ref() else {
            self.logs_error = Some(self.lang.logs_load_failed().into());
            self.logs.clear();
            return;
        };
        match leamp_core::logs::list(paths) {
            Ok(entries) => {
                self.logs = entries;
                self.logs_error = None;
                if let Some(file) = self.log_file.clone() {
                    self.load_log_tail(&file);
                }
            }
            Err(error) => {
                self.logs.clear();
                self.logs_error = Some(error.to_string());
            }
        }
    }

    fn load_log_tail(&mut self, file: &str) {
        self.log_file = Some(file.to_owned());
        self.log_tail = None;
        self.log_tail_error = None;
        let Some(paths) = self.paths.as_ref() else {
            self.log_tail_error = Some(self.lang.logs_load_failed().into());
            return;
        };
        match leamp_core::logs::tail(paths, file, self.log_lines) {
            Ok(tail) => self.log_tail = Some(tail),
            Err(error) => self.log_tail_error = Some(error.to_string()),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "log list, selection and tail viewer share one page"
    )]
    fn logs_page(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        centered_row(ui, |ui| {
            page_header(ui, lang.logs_title());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Pill::new(lang.refresh(), PillKind::Secondary)
                    .icon(Icon::Refresh)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    self.logs_loaded = false;
                }
            });
        });
        ui.add(egui::Label::new(RichText::new(lang.logs_body()).color(INK_MUTED)).wrap());
        ui.add_space(16.0);
        if !self.logs_loaded {
            self.load_logs();
        }
        if let Some(error) = &self.logs_error {
            callout(ui, CalloutKind::Danger, Icon::Warning, |ui| {
                ui.vertical(|ui| {
                    ui.label(strong(lang.logs_load_failed()).color(DANGER));
                    ui.add(egui::Label::new(RichText::new(error).size(SMALL_SIZE)).wrap());
                });
            });
            return;
        }
        if self.logs.is_empty() {
            empty_card(
                ui,
                Icon::Terminal,
                lang.logs_title(),
                lang.logs_empty(),
                None,
            );
            return;
        }
        let entries = self.logs.clone();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(250.0);
                egui::ScrollArea::vertical()
                    .id_salt("logs_list")
                    .max_height(520.0)
                    .show(ui, |ui| {
                        for entry in &entries {
                            let selected = self.log_file.as_deref() == Some(entry.file.as_str());
                            let label = truncate_middle(&entry.file, 32);
                            let response = ui
                                .selectable_label(selected, RichText::new(label).size(SMALL_SIZE));
                            if response.on_hover_text(&entry.file).clicked() {
                                self.load_log_tail(&entry.file);
                            }
                            ui.label(
                                RichText::new(human_size(entry.bytes))
                                    .size(SMALL_SIZE)
                                    .color(INK_MUTED),
                            );
                            ui.add_space(4.0);
                        }
                    });
            });
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                let Some(file) = self.log_file.clone() else {
                    ui.label(
                        RichText::new(lang.logs_select())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    );
                    return;
                };
                ui.label(strong(file.clone()).size(LABEL_SIZE).color(INK));
                if let Some(error) = &self.log_tail_error {
                    ui.label(RichText::new(error).size(SMALL_SIZE).color(DANGER));
                    return;
                }
                if let Some(tail) = &self.log_tail {
                    if tail.truncated {
                        ui.label(
                            RichText::new(lang.logs_earlier_omitted())
                                .size(SMALL_SIZE)
                                .color(INK_MUTED),
                        );
                    }
                    let mut content = tail.content.clone();
                    egui::Frame::NONE
                        .fill(SURFACE_MUTED)
                        .corner_radius(RADIUS_CONTROL)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            egui::ScrollArea::vertical()
                                .id_salt("log_tail")
                                .max_height(440.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut content)
                                            .font(egui::TextStyle::Monospace)
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(18)
                                            .interactive(false)
                                            .frame(egui::Frame::NONE),
                                    );
                                });
                        });
                }
            });
        });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "adding and editing share one validated submission path"
    )]
    fn project_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let editing = self.edit_project.is_some();
        self.page_toolbar(
            ui,
            if editing {
                lang.edit_title()
            } else {
                lang.add_title()
            },
            false,
            true,
        );
        ui.add_space(22.0);
        if !self.daemon_online() {
            callout(ui, CalloutKind::Warning, Icon::Warning, |ui| {
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(strong(match self.daemon {
                            DaemonState::Checking => lang.checking_status(),
                            DaemonState::Starting => lang.op_starting(),
                            DaemonState::SettingUp => lang.op_setup(),
                            DaemonState::Stopped => lang.stopped_title(),
                            _ => lang.daemon_unavailable(),
                        }))
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(lang.stopped_add_body()).color(INK_MUTED))
                            .wrap(),
                    );
                });
            });
            if editing {
                return;
            }
            ui.add_space(14.0);
        }
        let mut submit = false;
        self.project_source_form(ui);
        ui.add_space(14.0);
        self.project_services_form(ui);
        ui.add_space(16.0);
        if editing {
            ui.add(
                egui::Label::new(
                    RichText::new(lang.edit_restart_note())
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                )
                .wrap(),
            );
            ui.add_space(8.0);
        }
        let submit_enabled = self.requests.foreground_pending() == 0
            && if editing {
                self.daemon_ready()
            } else {
                self.daemon_ready() || !self.daemon_online()
            };
        centered_row(ui, |ui| {
            if self.requests.foreground_pending() > 0 {
                ui.spinner();
                ui.label(RichText::new(lang.operation_busy()).color(INK_MUTED));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                submit = Pill::new(
                    if editing {
                        lang.save_changes()
                    } else {
                        lang.create_project()
                    },
                    PillKind::Primary,
                )
                .icon(Icon::Check)
                .height(theme::COMMAND_HEIGHT)
                .min_width(150.0)
                .enabled(submit_enabled)
                .show(ui)
                .clicked();
                if Pill::new(lang.cancel(), PillKind::Ghost)
                    .height(theme::COMMAND_HEIGHT)
                    .show(ui)
                    .clicked()
                {
                    self.form = AddProjectForm::default();
                    self.edit_project = None;
                    self.queued_add = None;
                    self.view = View::Projects;
                }
            });
        });
        if submit {
            if let Some(project) = self.edit_project.clone() {
                match self.form.to_request(lang) {
                    Ok(request) => {
                        self.form.error = None;
                        self.request(
                            Action::UpdateProject(project.name.clone()),
                            Request::ProjectUpdateIfCurrent {
                                expected: Box::new(project.clone()),
                                name: project.name,
                                input: request,
                            },
                        );
                    }
                    Err(error) => self.form.error = Some(error),
                }
            } else {
                match self.form.to_request(lang) {
                    Ok(request) => {
                        self.form.error = None;
                        if self.daemon_ready() {
                            self.request(Action::AddProject, Request::ProjectAdd(request));
                        } else {
                            self.queued_add = Some(request);
                            if !self.daemon.is_busy() {
                                if self.setup_complete() {
                                    self.start_daemon();
                                } else {
                                    self.setup();
                                }
                            }
                        }
                    }
                    Err(error) => self.form.error = Some(error),
                }
            }
        }
        if let Some(error) = &self.form.error {
            let anchored = error == lang.error_no_path() || error == lang.error_no_executable();
            if !anchored {
                ui.add_space(10.0);
                callout(ui, CalloutKind::Danger, Icon::Warning, |ui| {
                    ui.label(strong(format!("{}: {error}", lang.check_form())).color(DANGER));
                });
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "source fields and edit guidance share one form"
    )]
    fn project_source_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let editing = self.edit_project.is_some();
        let suffix = self.domain_suffix();
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let field_width =
                (ui.available_width() - theme::FORM_LABEL_WIDTH - theme::FORM_GRID_SPACING)
                    .clamp(180.0, 560.0);
            section_heading(ui, lang.source_title(), lang.source_body());
            if editing {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(lang.edit_identity_note())
                            .size(SMALL_SIZE)
                            .color(INK_MUTED),
                    )
                    .wrap(),
                );
            }
            ui.add_space(12.0);
            egui::Grid::new("add_project_form")
                .num_columns(2)
                .spacing([theme::FORM_GRID_SPACING, 13.0])
                .min_col_width(138.0)
                .show(ui, |ui| {
                    if editing {
                        let label = grid_form_label(ui, lang.path_label());
                        let path = self.form.path.clone();
                        ui.add(
                            egui::Label::new(
                                RichText::new(truncate_middle(&path, 58))
                                    .size(MONO_SIZE)
                                    .color(INK_MUTED)
                                    .monospace(),
                            )
                            .truncate(),
                        )
                        .labelled_by(label.id)
                        .on_hover_text(path);
                        ui.end_row();

                        let label = grid_form_label(ui, lang.name_label());
                        ui.add(egui::Label::new(
                            medium(&self.form.name).size(LABEL_SIZE).color(INK),
                        ))
                        .labelled_by(label.id);
                        ui.end_row();

                        let label = grid_form_label(ui, lang.host_label());
                        ui.add(egui::Label::new(
                            medium(&self.form.hostname)
                                .size(LABEL_SIZE)
                                .color(ACCENT_TEXT),
                        ))
                        .labelled_by(label.id);
                        ui.end_row();
                    } else {
                        let label = grid_form_label(ui, lang.path_label());
                        centered_row(ui, |ui| {
                            let browse = Pill::new(lang.browse(), PillKind::Secondary)
                                .height(theme::FIELD_HEIGHT);
                            let path_width = (field_width - browse.measure(ui) - 10.0).max(120.0);
                            let response = single_line_field(
                                ui,
                                &mut self.form.path,
                                path_width,
                                "~/Code/my-project",
                            )
                            .labelled_by(label.id);
                            if response.lost_focus() {
                                let path = self.form.source_path();
                                if path.is_dir() {
                                    self.form.detect_path(&path, &suffix);
                                }
                            }
                            if response.changed() {
                                self.form.error = None;
                            }
                            if browse.show(ui).clicked() {
                                self.picker = Some(DirectoryPicker::new(&self.form.path));
                            }
                        });
                        ui.end_row();
                        if self.form.error.as_deref() == Some(lang.error_no_path()) {
                            ui.label("");
                            ui.label(
                                RichText::new(lang.error_no_path())
                                    .size(SMALL_SIZE)
                                    .color(DANGER),
                            );
                            ui.end_row();
                        }

                        let label = grid_form_label(ui, lang.name_label());
                        single_line_field(ui, &mut self.form.name, field_width, "")
                            .labelled_by(label.id);
                        ui.end_row();

                        let label = grid_form_label(ui, lang.host_label());
                        single_line_field(ui, &mut self.form.hostname, field_width, "site.dev")
                            .labelled_by(label.id);
                        ui.end_row();
                        ui.label("");
                        ui.label(
                            RichText::new(lang.host_example())
                                .size(SMALL_SIZE)
                                .color(INK_MUTED),
                        );
                        ui.end_row();
                    }
                });
        });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "essential services and collapsed customization share one form"
    )]
    fn project_services_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let editing = self.edit_project.is_some();
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let field_width =
                (ui.available_width() - theme::FORM_LABEL_WIDTH - theme::FORM_GRID_SPACING)
                    .clamp(180.0, 560.0);
            section_heading(ui, lang.services_title(), lang.services_body());
            ui.add_space(12.0);
            egui::Grid::new("add_project_services")
                .num_columns(2)
                .spacing([theme::FORM_GRID_SPACING, 13.0])
                .min_col_width(138.0)
                .show(ui, |ui| {
                    self.basic_service_fields(ui, field_width);
                });
            ui.add_space(10.0);
            egui::CollapsingHeader::new(lang.personalize())
                .default_open(editing)
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    egui::Grid::new("add_project_personalize")
                        .num_columns(2)
                        .spacing([theme::FORM_GRID_SPACING, 13.0])
                        .min_col_width(138.0)
                        .show(ui, |ui| {
                            let label = grid_form_label(ui, lang.docroot_label());
                            single_line_field(ui, &mut self.form.document_root, field_width, "")
                                .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.profile_label());
                            egui::ComboBox::from_id_salt("profile")
                                .width(field_width)
                                .selected_text(lang.profile_name(self.form.profile))
                                .show_ui(ui, |ui| {
                                    for profile in [
                                        Profile::GenericPhp,
                                        Profile::Wordpress,
                                        Profile::Laravel,
                                        Profile::Symfony,
                                        Profile::Drupal,
                                        Profile::ProcessWire,
                                    ] {
                                        ui.selectable_value(
                                            &mut self.form.profile,
                                            profile,
                                            lang.profile_name(profile),
                                        );
                                    }
                                })
                                .response
                                .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.additional_domains_label());
                            multi_line_field(
                                ui,
                                &mut self.form.additional_domains,
                                field_width,
                                3,
                                lang.additional_domains_hint(),
                            )
                            .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.memory_limit_label());
                            single_line_field(ui, &mut self.form.memory_limit, field_width, "512M")
                                .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.upload_limit_label());
                            single_line_field(
                                ui,
                                &mut self.form.upload_max_filesize,
                                field_width,
                                "64M",
                            )
                            .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.post_limit_label());
                            single_line_field(ui, &mut self.form.post_max_size, field_width, "64M")
                                .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.max_execution_label());
                            single_line_field(
                                ui,
                                &mut self.form.max_execution_time,
                                field_width,
                                "300",
                            )
                            .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.display_errors_label());
                            check_row(
                                ui,
                                &mut self.form.display_errors,
                                lang.display_errors_label(),
                            )
                            .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, lang.xdebug_label());
                            check_row(ui, &mut self.form.xdebug, lang.xdebug_label())
                                .labelled_by(label.id);
                            ui.end_row();

                            let label = grid_form_label(ui, "Node.js");
                            egui::ComboBox::from_id_salt("node_version")
                                .width(field_width)
                                .selected_text(format!("Node.js {}", self.form.node))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.form.node,
                                        "24".into(),
                                        "Node.js 24 LTS",
                                    );
                                    ui.selectable_value(
                                        &mut self.form.node,
                                        "22".into(),
                                        "Node.js 22 LTS",
                                    );
                                    ui.selectable_value(
                                        &mut self.form.node,
                                        "20".into(),
                                        "Node.js 20 (EOL)",
                                    );
                                })
                                .response
                                .labelled_by(label.id);
                            ui.end_row();

                            let _ = grid_form_label(ui, lang.mail_title());
                            let _ = check_row(ui, &mut self.form.mail, lang.mail_check());
                            ui.end_row();

                            let label = grid_form_label(ui, lang.autostart_label());
                            check_row(ui, &mut self.form.autostart, lang.autostart_check())
                                .labelled_by(label.id);
                            ui.end_row();

                            self.supervisor_fields(ui, field_width);
                            self.cron_fields(ui, field_width);
                        });
                });
        });
    }

    fn basic_service_fields(&mut self, ui: &mut egui::Ui, field_width: f32) {
        let lang = self.lang;
        let label = grid_form_label(ui, lang.web_server_label());
        egui::ComboBox::from_id_salt("web_server")
            .width(field_width)
            .selected_text(web_label(self.form.web_server))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.form.web_server, WebServer::Nginx, "nginx");
                ui.selectable_value(&mut self.form.web_server, WebServer::Apache, "Apache");
            })
            .response
            .labelled_by(label.id);
        ui.end_row();

        let label = grid_form_label(ui, "PHP");
        egui::ComboBox::from_id_salt("php_version")
            .width(field_width)
            .selected_text(format!("PHP {}", self.form.php))
            .show_ui(ui, |ui| {
                for version in leamp_core::PHP_VERSIONS {
                    let bundled = leamp_core::runtime::RuntimeLayout::discover()
                        .php(version)
                        .is_ok();
                    ui.selectable_value(
                        &mut self.form.php,
                        version.into(),
                        format!(
                            "PHP {version} · {}",
                            lang.php_version_availability(version, bundled)
                        ),
                    );
                }
            })
            .response
            .labelled_by(label.id);
        ui.end_row();

        let label = grid_form_label(ui, lang.database_label());
        egui::ComboBox::from_id_salt("database")
            .width(field_width)
            .selected_text(lang.database_name(self.form.database))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.form.database, Database::None, lang.db_none());
                for (database, name) in [
                    (Database::Mariadb, "MariaDB"),
                    (Database::Mysql, "MySQL"),
                    (Database::Postgres, "PostgreSQL"),
                    (Database::Sqlite, "SQLite"),
                ] {
                    ui.selectable_value(&mut self.form.database, database, name);
                }
            })
            .response
            .labelled_by(label.id);
        ui.end_row();

        let label = grid_form_label(ui, lang.cache_label());
        egui::ComboBox::from_id_salt("cache")
            .width(field_width)
            .selected_text(lang.cache_name(self.form.cache))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.form.cache, Cache::None, lang.cache_none());
                ui.selectable_value(&mut self.form.cache, Cache::Redis, "Redis");
            })
            .response
            .labelled_by(label.id);
        ui.end_row();
    }

    fn supervisor_fields(&mut self, ui: &mut egui::Ui, field_width: f32) {
        let lang = self.lang;
        let _ = grid_form_label(ui, lang.supervisor_title());
        let _ = check_row(ui, &mut self.form.supervisor, lang.supervisor_check());
        ui.end_row();
        if !self.form.supervisor {
            return;
        }

        if self.form.has_worker_preset() {
            let _ = grid_form_label(ui, lang.supervisor_preset_label());
            ui.vertical(|ui| {
                service_chip(
                    ui,
                    lang.supervisor_title(),
                    if self.form.profile == Profile::Laravel {
                        "Laravel queue:work"
                    } else {
                        "Symfony messenger:consume async"
                    },
                    ACCENT_TEXT,
                );
                let _ = check_row(
                    ui,
                    &mut self.form.supervisor_custom,
                    lang.supervisor_custom(),
                );
            });
            ui.end_row();
        }

        if !self.form.has_worker_preset() || self.form.supervisor_custom {
            self.custom_supervisor_fields(ui, field_width);
        }
    }

    fn custom_supervisor_fields(&mut self, ui: &mut egui::Ui, field_width: f32) {
        let lang = self.lang;
        let label = grid_form_label(ui, lang.supervisor_executable());
        let response = single_line_field(
            ui,
            &mut self.form.supervisor_command,
            field_width,
            lang.supervisor_executable_hint(),
        )
        .labelled_by(label.id);
        if response.changed() {
            self.form.error = None;
        }
        ui.end_row();
        if self.form.error.as_deref() == Some(lang.error_no_executable()) {
            ui.label("");
            ui.label(
                RichText::new(lang.error_no_executable())
                    .size(SMALL_SIZE)
                    .color(DANGER),
            );
            ui.end_row();
        }

        let label = grid_form_label(ui, lang.supervisor_args());
        ui.vertical(|ui| {
            multi_line_field(
                ui,
                &mut self.form.supervisor_args,
                field_width,
                4,
                lang.supervisor_args_hint(),
            )
            .labelled_by(label.id);
            ui.label(
                RichText::new(lang.supervisor_args_note())
                    .size(SMALL_SIZE)
                    .color(INK_MUTED),
            );
        });
        ui.end_row();
    }

    fn cron_fields(&mut self, ui: &mut egui::Ui, field_width: f32) {
        let lang = self.lang;
        let _ = grid_form_label(ui, lang.cron_title());
        let _ = check_row(ui, &mut self.form.cron, lang.cron_check());
        ui.end_row();
        if !self.form.cron {
            return;
        }
        let label = grid_form_label(ui, lang.cron_lines());
        ui.vertical(|ui| {
            multi_line_field(
                ui,
                &mut self.form.cron_lines,
                field_width,
                3,
                "*/5 * * * * @php artisan schedule:run",
            )
            .labelled_by(label.id);
            ui.add(
                egui::Label::new(
                    RichText::new(lang.cron_note())
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                )
                .wrap(),
            );
        });
        ui.end_row();
    }

    fn show_notice(&mut self, context: &egui::Context) {
        let Some(notice) = self.notice.take() else {
            return;
        };
        if !notice.error && notice.created.elapsed() > TOAST_LIFETIME {
            return;
        }
        let mut dismissed = false;
        egui::Area::new(egui::Id::new("notice_toast"))
            .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-18.0, 18.0))
            .order(egui::Order::Foreground)
            .show(context, |ui| {
                dismissed = notice.toast(ui, self.lang);
            });
        if !dismissed {
            self.notice = Some(notice);
        }
    }

    fn remove_dialog(&mut self, context: &egui::Context) {
        let lang = self.lang;
        let Some(name) = self.remove_confirmation.clone() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("remove_project")).show(context, |ui| {
            ui.set_width(theme::MODAL_WIDTH);
            ui.label(strong(lang.delete_title()).size(SECTION_TITLE_SIZE));
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(RichText::new(lang.delete_body(&name)).color(INK_MUTED)).wrap(),
            );
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Pill::new(lang.delete_confirm(), PillKind::Danger)
                    .icon(Icon::Trash)
                    .height(36.0)
                    .enabled(self.mutations_enabled())
                    .show(ui)
                    .clicked()
                {
                    self.request(
                        Action::RemoveProject,
                        Request::ProjectRemove { name: name.clone() },
                    );
                }
                if Pill::new(lang.cancel(), PillKind::Ghost)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    self.remove_confirmation = None;
                    self.remove_confirmation_id = None;
                }
            });
        });
        if modal.should_close() && self.requests.foreground_pending() == 0 {
            self.remove_confirmation = None;
            self.remove_confirmation_id = None;
        }
    }

    fn shell_remove_dialog(&mut self, context: &egui::Context) {
        if !self.shell_remove_confirmation {
            return;
        }
        let lang = self.lang;
        let modal =
            egui::Modal::new(egui::Id::new("remove_shell_integration")).show(context, |ui| {
                ui.set_width(theme::MODAL_WIDTH);
                ui.label(strong(lang.settings_shell_remove_title()).size(SECTION_TITLE_SIZE));
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(lang.settings_shell_remove_body()).color(INK_MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Pill::new(lang.settings_shell_remove(), PillKind::Danger)
                        .icon(Icon::Trash)
                        .height(36.0)
                        .enabled(self.requests.foreground_pending() == 0)
                        .show(ui)
                        .clicked()
                    {
                        self.shell_remove_confirmation = false;
                        self.remove_shell_integration();
                    }
                    if Pill::new(lang.cancel(), PillKind::Ghost)
                        .height(36.0)
                        .show(ui)
                        .clicked()
                    {
                        self.shell_remove_confirmation = false;
                    }
                });
            });
        if modal.should_close() && self.requests.foreground_pending() == 0 {
            self.shell_remove_confirmation = false;
        }
    }

    fn stop_dialog(&mut self, context: &egui::Context) {
        if !self.stop_confirmation {
            return;
        }
        let lang = self.lang;
        let modal = egui::Modal::new(egui::Id::new("stop_leamp")).show(context, |ui| {
            ui.set_width(theme::MODAL_WIDTH);
            ui.label(strong(lang.stop_leamp()).size(SECTION_TITLE_SIZE));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(lang.stop_hint()).color(INK_MUTED)).wrap());
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Pill::new(lang.stop_leamp(), PillKind::Danger)
                    .icon(Icon::Stop)
                    .height(36.0)
                    .enabled(self.mutations_enabled())
                    .show(ui)
                    .clicked()
                {
                    self.stop_confirmation = false;
                    self.begin_stop();
                }
                if Pill::new(lang.cancel(), PillKind::Ghost)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    self.stop_confirmation = false;
                }
            });
        });
        if modal.should_close() && self.requests.foreground_pending() == 0 {
            self.stop_confirmation = false;
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the folder dialog keeps its field, validation, checklist and actions together"
    )]
    fn folder_dialog_ui(&mut self, context: &egui::Context) {
        let Some(mut dialog) = self.folder_dialog.take() else {
            return;
        };
        let lang = self.lang;
        let editing = dialog.folder_id.is_some();
        let projects = self
            .projects
            .iter()
            .map(|item| (item.project.id, item.project.name.clone()))
            .collect::<Vec<_>>();
        let mut submit = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("project_folder")).show(context, |ui| {
            ui.set_width(theme::MODAL_WIDTH);
            ui.label(
                strong(if editing {
                    lang.folder_edit()
                } else {
                    lang.folder_new()
                })
                .size(SECTION_TITLE_SIZE),
            );
            ui.add_space(10.0);
            ui.label(medium(lang.folder_name()).size(LABEL_SIZE).color(INK));
            ui.add_space(4.0);
            single_line_field(ui, &mut dialog.name, ui.available_width(), "");
            if let Some(error) = &dialog.error {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(RichText::new(error).size(SMALL_SIZE).color(DANGER)).wrap(),
                );
            }
            ui.add_space(14.0);
            ui.label(medium(lang.folder_projects()).size(LABEL_SIZE).color(INK));
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    RichText::new(lang.folder_projects_hint())
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            if projects.is_empty() {
                ui.label(
                    RichText::new(lang.empty_title())
                        .size(SMALL_SIZE)
                        .color(INK_MUTED),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("folder_projects_list")
                    .max_height(260.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (id, name) in &projects {
                            let mut checked = dialog.projects.contains(id);
                            let before = checked;
                            let _ = check_row(ui, &mut checked, name);
                            if checked != before {
                                if checked {
                                    dialog.projects.insert(*id);
                                } else {
                                    dialog.projects.remove(id);
                                }
                            }
                        }
                    });
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Pill::new(
                    if editing {
                        lang.save_changes()
                    } else {
                        lang.folder_create()
                    },
                    PillKind::Primary,
                )
                .icon(Icon::Check)
                .height(36.0)
                .show(ui)
                .clicked()
                {
                    submit = true;
                }
                if Pill::new(lang.cancel(), PillKind::Ghost)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
        if submit {
            match self.persist_folder_dialog(&dialog) {
                Ok(()) => {}
                Err(error) => {
                    dialog.error = Some(error);
                    self.folder_dialog = Some(dialog);
                }
            }
            return;
        }
        if cancel || modal.should_close() {
            self.folder_dialog = None;
        } else {
            self.folder_dialog = Some(dialog);
        }
    }

    fn folder_delete_dialog(&mut self, context: &egui::Context) {
        let Some(folder_id) = self.folder_delete_confirmation else {
            return;
        };
        let Some(folder) = self.folders.folder(folder_id).cloned() else {
            self.folder_delete_confirmation = None;
            return;
        };
        let lang = self.lang;
        let mut confirm = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("delete_project_folder")).show(context, |ui| {
            ui.set_width(theme::MODAL_WIDTH);
            ui.label(strong(lang.folder_delete()).size(SECTION_TITLE_SIZE));
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(lang.folder_delete_body(&folder.name)).color(INK_MUTED),
                )
                .wrap(),
            );
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Pill::new(lang.folder_delete(), PillKind::Danger)
                    .icon(Icon::Trash)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    confirm = true;
                }
                if Pill::new(lang.cancel(), PillKind::Ghost)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
        if confirm {
            self.delete_folder(folder_id);
        } else if cancel || modal.should_close() {
            self.folder_delete_confirmation = None;
        }
    }

    fn setup_complete(&self) -> bool {
        self.paths.as_ref().is_some_and(leamp_core::setup_complete)
    }

    fn needs_setup(&self) -> bool {
        self.paths.is_some() && !self.setup_complete()
    }

    fn connection_label(&self) -> &'static str {
        match self.daemon {
            DaemonState::Checking => self.lang.checking_status(),
            DaemonState::Running | DaemonState::Stopping => self.lang.nav_running(),
            DaemonState::SettingUp
            | DaemonState::Starting
            | DaemonState::Stopped
            | DaemonState::Unavailable
                if self.needs_setup() =>
            {
                self.lang.setup_required()
            }
            DaemonState::SettingUp => self.lang.op_setup(),
            DaemonState::Starting => self.lang.op_starting(),
            DaemonState::Stopped => self.lang.nav_stopped(),
            DaemonState::Unavailable => self.lang.daemon_unavailable(),
        }
    }

    fn offline_help(&self) -> &'static str {
        if self.needs_setup() {
            self.lang.setup_body()
        } else {
            self.lang.stopped_body()
        }
    }

    fn domain_suffix(&self) -> String {
        self.global_config().general.domain_suffix
    }

    fn global_config(&self) -> GlobalConfig {
        self.paths
            .as_ref()
            .filter(|paths| paths.config.join("config.toml").is_file())
            .and_then(|paths| GlobalConfig::load_or_create(paths).ok())
            .unwrap_or_default()
    }

    fn save_window_placement(&self, ctx: &egui::Context) {
        let Some(paths) = &self.paths else {
            return;
        };
        let (rect, minimized, maximized) = ctx.input(|input| {
            let viewport = input.viewport();
            (viewport.outer_rect, viewport.minimized, viewport.maximized)
        });
        if minimized == Some(true) {
            return;
        }
        let Some(rect) = rect else {
            return;
        };
        let placement = WindowPlacement {
            x: rect.min.x,
            y: rect.min.y,
            maximized: maximized.unwrap_or(false),
        };
        if let Err(error) = placement.save(&paths.config) {
            eprintln!("could not save the LEAMP window position: {error}");
        }
    }
}

impl eframe::App for LeampApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.center_on_first_frame
            && let Some(command) = egui::ViewportCommand::center_on_screen(ctx)
        {
            ctx.send_viewport_cmd(command);
            self.center_on_first_frame = false;
        }
        if matches!(self.tray, TrayState::Uninitialized) {
            self.tray = Tray::new(self.lang, ctx.clone(), self.tray_sender.clone())
                .map_or(TrayState::Unavailable, TrayState::Ready);
        }
        while let Ok(command) = self.tray_receiver.try_recv() {
            match command {
                TrayCommand::Open => {
                    self.reveal_window = true;
                }
                TrayCommand::Quit => {
                    if self.tray_quit == TrayQuitState::Idle {
                        self.tray_quit = TrayQuitState::Pending;
                    }
                }
            }
        }
        if self.reveal_window {
            self.reveal_window = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
        if self.advance_tray_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let close_requested = ctx.input(|input| input.viewport().close_requested());
        if close_requested {
            self.save_window_placement(ctx);
        }
        if matches!(self.tray, TrayState::Ready(_)) && !self.quit_requested && close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        self.receive_events();
        if self.tray_quit != TrayQuitState::Idle {
            context.request_repaint();
        }
        self.expire_startup();
        if self.requests.foreground_pending() == 0 {
            if self.ca_refresh_pending && self.daemon_online() {
                self.refresh_ca();
            }
            if self.shell_refresh_pending {
                self.refresh_shell_integration();
            }
        }
        if self.requests.background_pending() == 0 && self.last_refresh.elapsed() > REFRESH_INTERVAL
        {
            if self.daemon_online() && self.requests.foreground_pending() == 0 {
                self.request(Action::RefreshStatus, Request::Status);
                self.request(Action::LoadProjects, Request::ProjectList);
            } else {
                self.request(Action::RefreshStatus, Request::Status);
            }
            self.last_refresh = Instant::now();
        }
        if self.view == View::Settings && self.last_view != View::Settings {
            self.refresh_shell_integration();
        }
        if self.last_view != self.view {
            self.last_view = self.view;
            self.view_changed_at = Some(Instant::now());
        }
        let fade = self.view_changed_at.map_or(1.0, |changed| {
            (changed.elapsed().as_secs_f32() / VIEW_FADE_SECONDS).clamp(0.0, 1.0)
        });
        self.sidebar(ui);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(CANVAS)
                    .inner_margin(egui::Margin::symmetric(
                        theme::PAGE_MARGIN_X,
                        theme::PAGE_MARGIN_Y,
                    )),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.scope(|ui| {
                            ui.multiply_opacity(fade);
                            content_column(ui, |ui| match self.view {
                                View::Projects => self.projects(ui),
                                View::AddProject | View::EditProject => self.project_form(ui),
                                View::Logs => self.logs_page(ui),
                                View::Settings => self.settings(ui),
                            });
                        });
                        ui.add_space(24.0);
                    });
            });
        self.show_notice(&context);
        let suffix = self.domain_suffix();
        if let Some(picker) = self.picker.as_mut() {
            if let Some(path) = picker.show(&context, self.lang) {
                self.form.detect_path(&path, &suffix);
            }
            if !picker.open {
                self.picker = None;
            }
        }
        self.remove_dialog(&context);
        self.shell_remove_dialog(&context);
        self.stop_dialog(&context);
        self.folder_dialog_ui(&context);
        self.folder_delete_dialog(&context);
        self.database_dialog_ui(&context);
        self.database_confirm_ui(&context);
        self.cms_confirm_ui(&context);
        if fade < 1.0 {
            context.request_repaint_after(FADE_REPAINT_INTERVAL);
        } else {
            context.request_repaint_after(IDLE_REPAINT_INTERVAL);
        }
    }
}

#[derive(Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "form mirrors independent checkboxes"
)]
struct AddProjectForm {
    error: Option<String>,
    detected_path: Option<PathBuf>,
    detected_suffix: String,
    path: String,
    name: String,
    hostname: String,
    additional_domains: String,
    document_root: String,
    profile: Profile,
    php: String,
    database: Database,
    cache: Cache,
    memory_limit: String,
    upload_max_filesize: String,
    post_max_size: String,
    max_execution_time: String,
    display_errors: bool,
    xdebug: bool,
    supervisor: bool,
    supervisor_custom: bool,
    supervisor_command: String,
    supervisor_args: String,
    cron: bool,
    cron_lines: String,
    mail: bool,
    web_server: WebServer,
    node: String,
    autostart: bool,
}

impl Default for AddProjectForm {
    fn default() -> Self {
        Self {
            error: None,
            detected_path: None,
            detected_suffix: "dev".into(),
            path: String::new(),
            name: String::new(),
            hostname: String::new(),
            additional_domains: String::new(),
            document_root: ".".into(),
            profile: Profile::GenericPhp,
            php: "8.5".into(),
            database: Database::None,
            cache: Cache::None,
            memory_limit: "512M".into(),
            upload_max_filesize: "64M".into(),
            post_max_size: "64M".into(),
            max_execution_time: "300".into(),
            display_errors: true,
            xdebug: true,
            supervisor: false,
            supervisor_custom: false,
            supervisor_command: String::new(),
            supervisor_args: String::new(),
            cron: false,
            cron_lines: String::new(),
            mail: false,
            web_server: WebServer::Nginx,
            node: "24".into(),
            autostart: false,
        }
    }
}

impl AddProjectForm {
    fn from_project(project: &Project) -> Self {
        let preset = default_supervisor_command(project.profile);
        let supervisor_custom =
            project.supervisor.command != preset && !project.supervisor.command.is_empty();
        let (supervisor_command, supervisor_args) = if supervisor_custom {
            let mut command = project.supervisor.command.iter();
            (
                command.next().cloned().unwrap_or_default(),
                command.cloned().collect::<Vec<_>>().join("\n"),
            )
        } else {
            (String::new(), String::new())
        };
        let cron_entries = project
            .cron
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| {
                std::iter::once(entry.schedule.as_str())
                    .chain(entry.command.iter().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>();
        Self {
            error: None,
            detected_path: None,
            detected_suffix: "dev".into(),
            path: project.path.display().to_string(),
            name: project.name.clone(),
            hostname: project.hostname.clone(),
            additional_domains: project.additional_domains.join("\n"),
            document_root: project.document_root.display().to_string(),
            profile: project.profile,
            php: project.php.clone(),
            database: project.database,
            cache: project.cache,
            memory_limit: project.php_settings.memory_limit.clone(),
            upload_max_filesize: project.php_settings.upload_max_filesize.clone(),
            post_max_size: project.php_settings.post_max_size.clone(),
            max_execution_time: project.php_settings.max_execution_time.to_string(),
            display_errors: project.php_settings.display_errors,
            xdebug: project.xdebug.enabled,
            supervisor: project.supervisor.enabled,
            supervisor_custom,
            supervisor_command,
            supervisor_args,
            cron: !cron_entries.is_empty(),
            cron_lines: cron_entries.join("\n"),
            mail: project.mail,
            web_server: project.web_server,
            node: project.node.clone(),
            autostart: project.autostart,
        }
    }

    fn detect_path(&mut self, path: &Path, suffix: &str) {
        self.path = path.display().to_string();
        if self.detected_path.as_deref() == Some(path) {
            return;
        }
        let old_name = self
            .detected_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(sanitize_name)
            .unwrap_or_default();
        let old_domain = format!("{old_name}.{}", self.detected_suffix);
        if let Some(basename) = path.file_name().and_then(|name| name.to_str()) {
            if self.name.is_empty() || self.name == old_name {
                self.name = sanitize_name(basename);
            }
            if self.hostname.is_empty() || self.hostname == old_domain {
                self.hostname = format!("{}.{suffix}", self.name);
            }
        }
        self.profile = detect_profile(path);
        self.document_root = if matches!(self.profile, Profile::Laravel | Profile::Symfony)
            && path.join("public").is_dir()
        {
            "public".into()
        } else {
            ".".into()
        };
        self.detected_path = Some(path.to_path_buf());
        self.detected_suffix = suffix.into();
    }

    fn source_path(&self) -> PathBuf {
        self.path
            .trim()
            .strip_prefix("~/")
            .and_then(|relative| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(relative))
            })
            .unwrap_or_else(|| PathBuf::from(self.path.trim()))
    }

    fn has_worker_preset(&self) -> bool {
        !default_supervisor_command(self.profile).is_empty()
    }

    fn additional_domain_list(&self) -> Vec<String> {
        self.additional_domains
            .split(['\n', ','])
            .map(str::trim)
            .filter(|domain| !domain.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn php_settings(&self) -> Result<PhpSettings, String> {
        let max_execution_time = self
            .max_execution_time
            .trim()
            .parse::<u32>()
            .map_err(|error| format!("max_execution_time must be between 0 and 86400: {error}"))?;
        let settings = PhpSettings {
            memory_limit: self.memory_limit.trim().to_owned(),
            upload_max_filesize: self.upload_max_filesize.trim().to_owned(),
            post_max_size: self.post_max_size.trim().to_owned(),
            max_execution_time,
            display_errors: self.display_errors,
        };
        settings.validate().map_err(|error| error.to_string())?;
        Ok(settings)
    }

    fn to_request(&self, lang: Lang) -> Result<NewProject, String> {
        if self.path.trim().is_empty() {
            return Err(lang.error_no_path().into());
        }
        let mut cron_entries = Vec::new();
        for line in self
            .cron_lines
            .lines()
            .map(str::trim)
            .filter(|line| self.cron && !line.is_empty())
        {
            cron_entries
                .push(leamp_core::parse_cron_line(line).map_err(|error| error.to_string())?);
        }
        let mut supervisor_command = Vec::new();
        let custom_supervisor = !self.has_worker_preset() || self.supervisor_custom;
        if self.supervisor && custom_supervisor && !self.supervisor_command.trim().is_empty() {
            supervisor_command.push(self.supervisor_command.trim().to_owned());
            supervisor_command.extend(
                self.supervisor_args
                    .lines()
                    .map(str::trim)
                    .filter(|argument| !argument.is_empty())
                    .map(str::to_owned),
            );
        }
        if self.supervisor && custom_supervisor && supervisor_command.is_empty() {
            return Err(lang.error_no_executable().into());
        }
        let additional = self.additional_domain_list();
        let php_settings = self.php_settings()?;
        let request = NewProject {
            path: self.source_path(),
            name: nonempty(&self.name),
            hostname: nonempty(&self.hostname),
            additional_domains: (!additional.is_empty()).then_some(additional),
            document_root: nonempty(&self.document_root).map(PathBuf::from),
            profile: Some(self.profile),
            web_server: Some(self.web_server),
            php: Some(self.php.clone()),
            node: Some(self.node.clone()),
            composer: Some("2".into()),
            database: Some(self.database),
            cache: Some(self.cache),
            supervisor: SupervisorConfig {
                enabled: self.supervisor,
                command: supervisor_command,
            },
            cron: cron_entries,
            cron_preset: self.cron,
            clear_cron: false,
            mail: self.mail,
            web_port: None,
            database_port: None,
            php_settings: Some(php_settings),
            xdebug_enabled: Some(self.xdebug),
            autostart: self.autostart,
        };
        leamp_core::Project::from_new(request.clone(), &GlobalConfig::default())
            .map_err(|error| error.to_string())?;
        Ok(request)
    }
}

/// Maximum number of folders kept in the picker's back/forward history.
const PICKER_HISTORY_LIMIT: usize = 50;

struct DirectoryPicker {
    current: PathBuf,
    history: Vec<PathBuf>,
    history_position: usize,
    selected: Option<PathBuf>,
    open: bool,
    error: Option<String>,
}

impl DirectoryPicker {
    fn new(current: &str) -> Self {
        let requested = PathBuf::from(current);
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
        let current = if requested.is_dir() { requested } else { home };
        Self {
            history: vec![current.clone()],
            current,
            history_position: 0,
            selected: None,
            open: true,
            error: None,
        }
    }

    fn navigate_to(&mut self, directory: PathBuf) {
        if directory != self.current {
            self.history.truncate(self.history_position + 1);
            self.history.push(directory.clone());
            if self.history.len() > PICKER_HISTORY_LIMIT {
                self.history.remove(0);
            }
            self.history_position = self.history.len() - 1;
            self.current = directory;
        }
        self.selected = None;
        self.error = None;
    }

    /// Accepting uses the highlighted subfolder when present, otherwise the
    /// folder currently shown in the breadcrumb.
    fn accepted_path(&self) -> PathBuf {
        self.selected
            .clone()
            .unwrap_or_else(|| self.current.clone())
    }

    fn go_back(&mut self) {
        if self.history_position > 0 {
            self.history_position -= 1;
            self.restore_from_history();
        }
    }

    fn go_forward(&mut self) {
        if self.history_position + 1 < self.history.len() {
            self.history_position += 1;
            self.restore_from_history();
        }
    }

    fn restore_from_history(&mut self) {
        self.current = self.history[self.history_position].clone();
        self.selected = None;
        self.error = None;
    }

    fn show(&mut self, context: &egui::Context, lang: Lang) -> Option<PathBuf> {
        let mut selected = None;
        let mut navigate = None;
        let mut request_close = false;
        let mut accept = false;
        let modal = egui::Modal::new(egui::Id::new("source_folder_picker")).show(context, |ui| {
            ui.set_width((context.viewport_rect().width() - 60.0).clamp(320.0, 760.0));
            ui.label(strong(lang.picker_title()).size(SECTION_TITLE_SIZE));
            ui.add_space(10.0);
            ui.horizontal_top(|ui| {
                if let Some(path) = self.places_sidebar(ui, lang) {
                    navigate = Some(path);
                }
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    centered_row(ui, |ui| {
                        if icon_button(ui, Icon::ChevronLeft, 36.0, lang.picker_back())
                            .on_hover_text(lang.picker_back())
                            .clicked()
                        {
                            self.go_back();
                        }
                        if icon_button(ui, Icon::ChevronRight, 36.0, lang.picker_forward())
                            .on_hover_text(lang.picker_forward())
                            .clicked()
                        {
                            self.go_forward();
                        }
                        if icon_button(ui, Icon::ChevronUp, 36.0, lang.picker_parent())
                            .on_hover_text(lang.picker_parent())
                            .clicked()
                        {
                            navigate = self.current.parent().map(Path::to_path_buf);
                        }
                    });
                    ui.add_space(6.0);
                    if let Some(path) = self.breadcrumb(ui, lang) {
                        navigate = Some(path);
                    }
                    ui.add_space(8.0);
                    if let Some(error) = &self.error {
                        ui.colored_label(DANGER, error);
                        ui.add_space(4.0);
                    }
                    if let Some(path) = self.folder_list(ui, lang) {
                        navigate = Some(path);
                    }
                });
            });
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Pill::new(lang.picker_use(), PillKind::Primary)
                    .icon(Icon::Check)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    accept = true;
                    request_close = true;
                }
                if Pill::new(lang.cancel(), PillKind::Ghost)
                    .height(36.0)
                    .show(ui)
                    .clicked()
                {
                    request_close = true;
                }
            });
            if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                accept = true;
                request_close = true;
            }
        });
        if let Some(directory) = navigate {
            self.navigate_to(directory);
        }
        if accept {
            selected = Some(self.accepted_path());
        }
        if request_close || modal.should_close() {
            self.open = false;
        }
        selected
    }

    fn places_sidebar(&self, ui: &mut egui::Ui, lang: Lang) -> Option<PathBuf> {
        let mut navigate = None;
        egui::Frame::new()
            .fill(SURFACE_MUTED)
            .corner_radius(RADIUS_CONTROL)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(156.0);
                ui.set_min_height(392.0);
                ui.vertical(|ui| {
                    for (path, label) in picker_places(lang) {
                        if picker_row(ui, &label, self.current == path, None).clicked() {
                            navigate = Some(path);
                        }
                    }
                });
            });
        navigate
    }

    fn breadcrumb(&self, ui: &mut egui::Ui, lang: Lang) -> Option<PathBuf> {
        let mut navigate = None;
        centered_wrapped_row(ui, |ui| {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let segments = picker_breadcrumb(&self.current, home.as_deref(), lang);
            let count = segments.len();
            for (index, (path, label)) in segments.into_iter().enumerate() {
                if index > 0 {
                    ui.label(RichText::new("/").size(LABEL_SIZE).color(BORDER));
                }
                if index + 1 == count {
                    ui.label(
                        RichText::new(label)
                            .size(LABEL_SIZE)
                            .color(INK)
                            .family(strong_family()),
                    );
                } else if Pill::new(&label, PillKind::Ghost)
                    .height(36.0)
                    .show(ui)
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    navigate = Some(path);
                }
            }
        });
        navigate
    }

    fn folder_list(&mut self, ui: &mut egui::Ui, lang: Lang) -> Option<PathBuf> {
        let mut navigate = None;
        egui::ScrollArea::vertical()
            .max_height(300.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match child_directories(&self.current) {
                    Ok(directories) => {
                        self.error = None;
                        if directories.is_empty() {
                            ui.label(RichText::new(lang.picker_empty()).color(INK_MUTED));
                        }
                        for directory in directories {
                            let name = directory.file_name().map_or_else(
                                || directory.display().to_string(),
                                |name| name.to_string_lossy().into_owned(),
                            );
                            let chosen = self.selected.as_deref() == Some(directory.as_path());
                            let response = picker_row(ui, &name, chosen, Some(Icon::Folder))
                                .on_hover_text(lang.picker_open(&name));
                            if response.double_clicked() {
                                navigate = Some(directory);
                            } else if response.clicked() {
                                self.selected = Some(directory);
                            }
                        }
                    }
                    Err(error) => self.error = Some(error),
                }
            });
        navigate
    }
}

fn picker_places(lang: Lang) -> Vec<(PathBuf, String)> {
    let mut places = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        places.push((home.clone(), lang.picker_home().to_owned()));
        for (name, label) in [
            ("Desktop", lang.picker_desktop()),
            ("Documents", lang.picker_documents()),
            ("Downloads", lang.picker_downloads()),
        ] {
            let path = home.join(name);
            if path.is_dir() {
                places.push((path, label.to_owned()));
            }
        }
    }
    places.push((PathBuf::from("/"), "/".to_owned()));
    places
}

fn picker_breadcrumb(current: &Path, home: Option<&Path>, lang: Lang) -> Vec<(PathBuf, String)> {
    let mut ancestors = current.ancestors().collect::<Vec<_>>();
    ancestors.reverse();
    if let Some(index) =
        home.and_then(|home| ancestors.iter().position(|ancestor| *ancestor == home))
    {
        ancestors.drain(..index);
    }
    ancestors
        .into_iter()
        .map(|ancestor| {
            let label = if ancestor.parent().is_none() {
                "/".to_owned()
            } else if home == Some(ancestor) {
                lang.picker_home().to_owned()
            } else {
                ancestor.file_name().map_or_else(
                    || ancestor.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                )
            };
            (ancestor.to_path_buf(), label)
        })
        .collect()
}

fn picker_row(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    icon: Option<Icon>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), theme::COMPACT_CONTROL_HEIGHT),
        egui::Sense::click(),
    );
    let pressed = response.is_pointer_button_down_on();
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() && !selected,
        0.12,
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, RADIUS_CONTROL, ACCENT_SOFT);
        } else if pressed {
            painter.rect_filled(rect, RADIUS_CONTROL, theme::ACCENT_SOFT_PRESSED);
        } else if t > 0.0 {
            painter.rect_filled(
                rect,
                RADIUS_CONTROL,
                SURFACE.lerp_to_gamma(SURFACE_HOVER, t),
            );
        }
        let mut label_left = rect.left() + 10.0;
        if let Some(icon) = icon {
            crate::icons::paint(
                painter,
                egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 20.0, rect.center().y),
                    Vec2::splat(theme::ICON_SIZE),
                ),
                icon,
                if selected { ACCENT_TEXT } else { INK_MUTED },
            );
            label_left = rect.left() + 38.0;
        }
        painter.text(
            egui::pos2(label_left, rect.center().y),
            egui::Align2::LEFT_CENTER,
            picker_ellipsize(label, 52),
            egui::FontId::new(LABEL_SIZE, medium_family()),
            if selected { ACCENT_TEXT } else { INK },
        );
        if response.has_focus() {
            focus_ring(ui, rect, FOCUS);
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label.to_owned())
    });
    response
}

fn picker_ellipsize(label: &str, max_chars: usize) -> String {
    if label.chars().count() <= max_chars {
        return label.to_owned();
    }
    let mut shortened = label
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect::<String>();
    shortened.push('…');
    shortened
}

struct Notice {
    text: String,
    error: bool,
    created: Instant,
}

impl Notice {
    fn success(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: false,
            created: Instant::now(),
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: true,
            created: Instant::now(),
        }
    }

    fn toast(&self, ui: &mut egui::Ui, lang: Lang) -> bool {
        let (fill, color, icon) = if self.error {
            (DANGER_SOFT, DANGER, Icon::Warning)
        } else {
            (SUCCESS_SOFT, SUCCESS, Icon::Check)
        };
        let mut dismissed = false;
        egui::Frame::NONE
            .fill(SURFACE)
            .stroke(Stroke::new(1.0, BORDER_STRONG))
            .corner_radius(RADIUS_CARD)
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_max_width(380.0);
                centered_row(ui, |ui| {
                    icon_tile(ui, icon, fill, color, 26.0);
                    ui.add_space(2.0);
                    let max_text_width = (ui.available_width() - 80.0).clamp(120.0, 280.0);
                    let title_font = egui::FontId::new(LABEL_SIZE, strong_family());
                    let body_font = egui::FontId::new(LABEL_SIZE, egui::FontFamily::Proportional);
                    let small_font = egui::FontId::new(SMALL_SIZE, egui::FontFamily::Proportional);
                    let (block_width, block_height) = if self.error {
                        let body = ui.painter().layout(
                            self.text.clone(),
                            small_font,
                            INK_MUTED,
                            max_text_width,
                        );
                        (
                            max_text_width,
                            text_height(ui, lang.operation_failed(), title_font)
                                + ui.spacing().item_spacing.y
                                + body.size().y,
                        )
                    } else {
                        let galley =
                            ui.painter()
                                .layout(self.text.clone(), body_font, INK, max_text_width);
                        (galley.size().x.min(max_text_width), galley.size().y)
                    };
                    ui.allocate_ui_with_layout(
                        Vec2::new(block_width, block_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(block_width);
                            if self.error {
                                ui.label(
                                    strong(lang.operation_failed()).size(LABEL_SIZE).color(INK),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.text).size(SMALL_SIZE).color(INK_MUTED),
                                    )
                                    .wrap(),
                                );
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.text).size(LABEL_SIZE).color(INK),
                                    )
                                    .wrap(),
                                );
                            }
                        },
                    );
                    ui.add_space(4.0);
                    if icon_button(ui, Icon::Close, 36.0, lang.dismiss()).clicked() {
                        dismissed = true;
                    }
                });
            });
        dismissed
    }
}

fn settings_label(ui: &mut egui::Ui, label: &str) {
    ui.allocate_ui(Vec2::new(170.0, 0.0), |ui| {
        ui.set_max_width(170.0);
        ui.label(RichText::new(label).size(SMALL_SIZE).color(INK_MUTED));
    });
}

/// Centers and width-caps the working column on wide windows.
fn content_column<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width().min(theme::CONTENT_MAX_WIDTH);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 0.0),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    add(ui)
                },
            )
            .inner
        },
    )
    .inner
}

fn ledger_header(ui: &mut egui::Ui, lang: Lang, state_width: f32) {
    egui::Frame::NONE
        .fill(SURFACE_MUTED)
        .corner_radius(RADIUS_CARD)
        .inner_margin(egui::Margin::symmetric(16, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                header_cell(ui, lang.col_project(), LEDGER_NAME_WIDTH);
                header_cell(ui, lang.col_domain(), LEDGER_DOMAIN_WIDTH);
                header_cell(ui, lang.col_services(), LEDGER_SERVICES_WIDTH);
                header_cell(ui, lang.col_state(), state_width);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // A Label in a right-to-left layout anchors its galley to
                    // the widget's right edge; left-align the text inside the
                    // rect so it never paints past the ledger.
                    ui.add(
                        egui::Label::new(
                            RichText::new(lang.col_actions())
                                .size(SMALL_SIZE)
                                .family(strong_family())
                                .color(INK_MUTED),
                        )
                        .halign(egui::Align::LEFT),
                    );
                });
            });
        });
}

fn header_cell(ui: &mut egui::Ui, label: &str, width: f32) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 18.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            ui.add(
                egui::Label::new(
                    RichText::new(label)
                        .size(SMALL_SIZE)
                        .family(strong_family())
                        .color(INK_MUTED),
                )
                .wrap(),
            );
        },
    );
}

fn child_directories(path: &Path) -> Result<Vec<PathBuf>, String> {
    let mut directories = fs::read_dir(path)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|entry| entry.is_dir())
        .collect::<Vec<_>>();
    directories.sort_by_key(|directory| {
        directory
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    Ok(directories)
}

fn offline_project_status(project: Project) -> ProjectStatus {
    ProjectStatus {
        project,
        running: false,
        recovery_needed: false,
        restart_pending: false,
        mail_web_url: None,
        public_url: None,
    }
}

fn project_url(hostname: &str, web_port: Option<u16>, public_url: Option<&str>) -> String {
    public_url.map_or_else(
        || {
            web_port.map_or_else(
                || format!("https://{hostname}"),
                |port| format!("http://127.0.0.1:{port}"),
            )
        },
        str::to_owned,
    )
}

#[derive(Debug, PartialEq, Eq)]
struct BrowserCommand {
    program: String,
    args: Vec<String>,
}

fn browser_commands(url: &str, desktop: Option<&str>) -> Vec<BrowserCommand> {
    #[cfg(target_os = "macos")]
    {
        let _ = desktop;
        vec![BrowserCommand {
            program: "open".into(),
            args: vec![url.into()],
        }]
    }
    #[cfg(windows)]
    {
        let _ = desktop;
        vec![BrowserCommand {
            program: "cmd".into(),
            args: vec!["/C".into(), "start".into(), String::new(), url.into()],
        }]
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let mut commands = vec![
            BrowserCommand {
                program: "xdg-open".into(),
                args: vec![url.into()],
            },
            BrowserCommand {
                program: "gio".into(),
                args: vec!["open".into(), url.into()],
            },
        ];
        if desktop.is_some_and(|desktop| desktop.to_ascii_uppercase().contains("XFCE")) {
            commands.push(BrowserCommand {
                program: "exo-open".into(),
                args: vec!["--launch".into(), "WebBrowser".into(), url.into()],
            });
        }
        commands
    }
}

fn launch_browser(url: &str) -> Result<(), String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
    let commands = browser_commands(url, desktop.as_deref());
    let mut failures = Vec::new();
    for command in commands {
        let status = Command::new(&command.program)
            .args(&command.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match status {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => failures.push(format!("{} {status}", command.program)),
            Err(error) => failures.push(format!("{}: {error}", command.program)),
        }
    }
    Err(failures.join("; "))
}

fn program_filename(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn leamp_cli_path() -> Result<PathBuf, String> {
    let sibling = std::env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name(program_filename("leamp"));
    if sibling.is_file() {
        Ok(sibling)
    } else {
        Ok(PathBuf::from(program_filename("leamp")))
    }
}

fn find_program(name: &str) -> Option<PathBuf> {
    let name = program_filename(name);
    if let Ok(executable) = std::env::current_exe() {
        let sibling = executable.with_file_name(&name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|directory| directory.join(&name))
            .find(|candidate| candidate.is_file())
    })
}

fn mcp_configuration(path: Option<&Path>) -> String {
    let command = path.map_or_else(|| "leamp-mcp".to_owned(), |path| path.display().to_string());
    let command = serde_json::to_string(&command).unwrap_or_else(|_| "\"leamp-mcp\"".into());
    format!(
        "{{\n  \"mcpServers\": {{\n    \"leamp\": {{\n      \"command\": {command}\n    }}\n  }}\n}}"
    )
}

fn nonempty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn transition_label(lang: Lang, transition: ProjectTransition) -> &'static str {
    match transition {
        ProjectTransition::Starting => lang.transition_starting(),
        ProjectTransition::Stopping => lang.transition_stopping(),
        ProjectTransition::Restarting => lang.transition_restarting(),
    }
}

fn transition_status(ui: &mut egui::Ui, lang: Lang, transition: ProjectTransition) {
    let label = transition_label(lang, transition);
    let text = truncate_middle_to_width(
        ui,
        label,
        &egui::FontId::new(SMALL_SIZE, egui::FontFamily::Proportional),
        INK_MUTED,
        (ui.available_width() - 26.0).max(40.0),
    );
    compact_row(ui, LEDGER_TRANSITION_HEIGHT, |ui| {
        ui.add(egui::Spinner::new().size(14.0));
        ui.add(egui::Label::new(RichText::new(text).size(SMALL_SIZE).color(INK_MUTED)).truncate())
            .on_hover_text(label);
    });
}

fn web_label(server: WebServer) -> &'static str {
    match server {
        WebServer::Nginx => "nginx",
        WebServer::Apache => "Apache",
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "human-readable sizes do not need exact integer precision"
)]
fn human_size(bytes: u64) -> String {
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

fn database_home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
}

fn default_export_path(project: &str) -> String {
    database_home()
        .join(format!("{project}.sql"))
        .display()
        .to_string()
}

fn database_result_message(result: &DatabaseOperationResult) -> String {
    let mut message = result.message.clone();
    if let Some(snapshot) = &result.safety_snapshot {
        message.push_str(" Safety snapshot: ");
        message.push_str(&snapshot.name);
        message.push('.');
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_configuration_uses_the_resolved_binary_path() {
        assert!(mcp_configuration(None).contains("\"command\": \"leamp-mcp\""));
        let unix = mcp_configuration(Some(Path::new("/opt/LEAMP/leamp-mcp")));
        assert!(unix.contains("\"command\": \"/opt/LEAMP/leamp-mcp\""));
        let windows = mcp_configuration(Some(Path::new(r"C:\Tools\LEAMP\leamp-mcp.exe")));
        let parsed: serde_json::Value = serde_json::from_str(&windows).unwrap();
        assert_eq!(
            parsed["mcpServers"]["leamp"]["command"],
            r"C:\Tools\LEAMP\leamp-mcp.exe"
        );
    }

    #[test]
    fn selecting_folder_derives_project_fields() {
        let root = std::env::temp_dir().join(format!("leamp-gui-{}", std::process::id()));
        let project = root.join("My Project");
        fs::create_dir_all(project.join("public")).unwrap();
        fs::write(project.join("artisan"), "").unwrap();
        let mut form = AddProjectForm::default();
        assert_eq!(form.node, "24");
        form.detect_path(&project, "dev");
        assert_eq!(form.name, "my-project");
        assert_eq!(form.hostname, "my-project.dev");
        assert_eq!(form.document_root, "public");
        assert_eq!(form.profile, Profile::Laravel);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn late_status_reply_cannot_reverse_a_confirmed_shutdown() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        let old_status = app.requests.begin(Some(requests::Query::Status));
        let stop = app.requests.begin(None);
        app.daemon = DaemonState::Stopping;
        app.sender
            .send(GuiEvent::Response {
                ticket: stop,
                action: Action::Shutdown,
                result: Box::new(Ok(Response::Message("stopped".into()))),
            })
            .unwrap();
        app.sender
            .send(GuiEvent::Response {
                ticket: old_status,
                action: Action::RefreshStatus,
                result: Box::new(Ok(Response::Status(Status {
                    daemon_running: true,
                    ready: true,
                    phase: None,
                    gateway_running: true,
                    gateway_bind_address: None,
                    gateway_https_port: None,
                    project_count: 1,
                    active_projects: 1,
                    projects_needing_recovery: Vec::new(),
                    restore_failures: BTreeMap::default(),
                }))),
            })
            .unwrap();
        app.receive_events();
        assert_eq!(app.daemon, DaemonState::Stopped);
        assert!(app.status.is_none());
        assert_eq!(app.requests.background_pending(), 0);
    }

    #[test]
    fn shell_integration_status_moves_from_json_to_settings_state() {
        let mut app = LeampApp::state(None, Lang::English, None);
        let json = r#"{"shim_dir":"/home/dev/.local/share/leamp/bin","shims_installed":true,"missing_tools":[],"path_active":true,"shell_configured":true,"shell_file":"/home/dev/.zshrc"}"#;
        app.handle_command(Action::LoadShellIntegration, Ok(json.into()));
        let stored = app.shell_integration.as_ref().expect("status is stored");
        assert!(stored.ready());
        assert_eq!(stored.missing_tools, Vec::<String>::new());
        assert_eq!(
            stored.shell_file.as_deref(),
            Some(Path::new("/home/dev/.zshrc"))
        );

        app.handle_command(Action::LoadShellIntegration, Ok("not json".into()));
        assert!(app.shell_integration.is_none());
        assert!(app.shell_integration_error.is_some());
    }

    #[test]
    fn restoring_status_does_not_expire_while_daemon_answers() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Starting;
        app.startup_deadline = Some(Instant::now());
        app.handle_response(
            Action::RefreshStatus,
            Ok(Response::Status(test_status(false))),
        );
        assert_eq!(app.daemon, DaemonState::Starting);
        assert!(app.notice.is_none());
        assert!(
            app.startup_deadline
                .is_some_and(|deadline| deadline > Instant::now())
        );
        app.handle_response(
            Action::RefreshStatus,
            Ok(Response::Status(test_status(true))),
        );
        assert_eq!(app.daemon, DaemonState::Running);
        assert!(app.startup_deadline.is_none());
    }

    fn test_status(ready: bool) -> Status {
        Status {
            daemon_running: true,
            ready,
            phase: None,
            gateway_running: false,
            gateway_bind_address: None,
            gateway_https_port: None,
            project_count: 0,
            active_projects: 0,
            projects_needing_recovery: Vec::new(),
            restore_failures: BTreeMap::default(),
        }
    }

    #[test]
    fn status_phase_maps_directly_to_daemon_state() {
        let mut app = LeampApp::state(None, Lang::English, None);
        for (phase, expected) in [
            (DaemonPhase::Restoring, DaemonState::Starting),
            (DaemonPhase::Serving, DaemonState::Running),
            (DaemonPhase::Stopping, DaemonState::Stopping),
            (DaemonPhase::Stopped, DaemonState::Stopped),
        ] {
            app.daemon = DaemonState::Running;
            let mut status = test_status(false);
            status.phase = Some(phase);
            app.handle_response(Action::RefreshStatus, Ok(Response::Status(status)));
            assert_eq!(app.daemon, expected, "phase {phase:?}");
        }
        // An explicit stop in flight outranks a serving probe.
        let _shutdown = app.requests.begin(None);
        app.daemon = DaemonState::Stopping;
        let mut status = test_status(true);
        status.phase = Some(DaemonPhase::Serving);
        app.handle_response(Action::RefreshStatus, Ok(Response::Status(status)));
        assert_eq!(app.daemon, DaemonState::Stopping);
    }

    #[test]
    fn startup_deadline_recovers_controls_after_daemon_disappears() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Starting;
        app.startup_deadline = Some(Instant::now());
        app.handle_response(Action::RefreshStatus, Err("connection refused".into()));
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(app.notice.is_some());
        assert_eq!(app.requests.foreground_pending(), 0);
    }

    #[test]
    fn failed_project_refresh_exits_completed_transition_but_preserves_active_mutation() {
        let mut app = LeampApp::state(None, Lang::English, None);
        let mutation = app.requests.begin(None);
        app.project_transition = Some(("demo".into(), ProjectTransition::Starting));
        app.handle_response(Action::LoadProjects, Err("offline".into()));
        assert!(app.project_transition.is_some());
        assert!(app.requests.complete(mutation));
        app.handle_response(
            Action::LoadProjects,
            Ok(Response::Error {
                code: "IoError".into(),
                message: "offline".into(),
            }),
        );
        assert!(app.project_transition.is_none());
        assert!(app.projects_error.is_some());
    }

    #[test]
    fn background_failure_preserves_the_project_operation() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.project_transition = Some(("demo".into(), ProjectTransition::Starting));
        app.handle_response(
            Action::LoadCa,
            Ok(Response::Error {
                code: "IoError".into(),
                message: "unavailable".into(),
            }),
        );
        assert!(
            matches!(app.project_transition.as_ref(), Some((name, ProjectTransition::Starting)) if name == "demo")
        );
        assert!(app.ca_error.is_some());
    }

    #[test]
    fn confirmed_project_start_clears_the_transition_before_the_refresh() {
        let mut app = LeampApp::state(None, Lang::English, None);
        let mutation = app.requests.begin(None);
        app.project_transition = Some(("demo".into(), ProjectTransition::Starting));
        app.handle_response(
            Action::StartProject,
            Ok(Response::Message("started".into())),
        );
        // The confirmed mutation ends the row's transition immediately; the
        // refresh it triggers only updates data.
        assert!(app.project_transition.is_none());
        assert!(app.requests.complete(mutation));
        app.handle_response(Action::RefreshStatus, Err("offline".into()));
        assert!(app.project_transition.is_none());
    }

    fn test_source(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("leamp-gui-{label}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn test_paths(label: &str) -> Paths {
        let root = test_source(label);
        Paths {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime: root.join("runtime"),
        }
    }

    #[test]
    fn window_placement_round_trips() {
        let config = test_source("window-placement");
        let placement = WindowPlacement {
            x: 123.5,
            y: -45.0,
            maximized: true,
        };
        placement.save(&config).unwrap();
        assert_eq!(WindowPlacement::load(&config), Some(placement));
        fs::write(config.join("gui-window"), "not a position").unwrap();
        assert_eq!(WindowPlacement::load(&config), None);
        fs::remove_dir_all(config).unwrap();
    }

    #[test]
    fn add_form_is_usable_while_leamp_is_stopped() {
        let path = test_source("offline-add");
        let form = AddProjectForm {
            path: path.display().to_string(),
            ..Default::default()
        };
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Stopped;
        app.view = View::AddProject;
        app.form = form;
        assert_view_fits(
            &mut app,
            View::AddProject,
            4000.0,
            &[
                Lang::English.create_project(),
                Lang::English.cancel(),
                Lang::English.host_example(),
            ],
        );
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn offline_add_waits_for_a_reachable_daemon() {
        let path = test_source("offline-queue");
        let form = AddProjectForm {
            path: path.display().to_string(),
            ..Default::default()
        };
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Stopped;
        app.queued_add = Some(form.to_request(Lang::English).unwrap());
        app.handle_command(Action::StartDaemon, Ok("started".into()));
        assert!(
            app.queued_add.is_some(),
            "the project must wait for a reachable daemon"
        );
        app.handle_response(
            Action::RefreshStatus,
            Err("I/O error: No such file or directory (os error 2)".into()),
        );
        assert!(
            app.queued_add.is_some(),
            "a failed status probe must keep the project queued"
        );
        app.handle_response(
            Action::RefreshStatus,
            Ok(Response::Status(Status {
                daemon_running: true,
                ready: false,
                phase: None,
                gateway_running: false,
                gateway_bind_address: None,
                gateway_https_port: None,
                project_count: 0,
                active_projects: 0,
                projects_needing_recovery: Vec::new(),
                restore_failures: BTreeMap::default(),
            })),
        );
        assert!(
            app.queued_add.is_some(),
            "the project must wait until restoration finishes"
        );
        assert_eq!(app.daemon, DaemonState::Starting);
        app.handle_response(
            Action::RefreshStatus,
            Ok(Response::Status(Status {
                daemon_running: true,
                ready: true,
                phase: None,
                gateway_running: false,
                gateway_bind_address: None,
                gateway_https_port: None,
                project_count: 0,
                active_projects: 0,
                projects_needing_recovery: Vec::new(),
                restore_failures: BTreeMap::default(),
            })),
        );
        assert!(
            app.queued_add.is_none(),
            "the project is sent once the daemon is ready"
        );
        assert!(app.daemon_online());
        assert_eq!(app.daemon, DaemonState::Running);
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn daemon_state_reducer_keeps_explicit_and_in_flight_states() {
        assert_eq!(
            DaemonState::Stopped.after_status_error(),
            DaemonState::Stopped
        );
        assert_eq!(
            DaemonState::Starting.after_status_error(),
            DaemonState::Starting
        );
        assert_eq!(
            DaemonState::SettingUp.after_status_error(),
            DaemonState::SettingUp
        );
        assert_eq!(
            DaemonState::Stopping.after_status_error(),
            DaemonState::Stopping
        );
        assert_eq!(
            DaemonState::Checking.after_status_error(),
            DaemonState::Unavailable
        );
        assert_eq!(
            DaemonState::Running.after_status_error(),
            DaemonState::Unavailable
        );
        assert_eq!(
            DaemonState::Stopping.after_status_ok(),
            DaemonState::Stopping
        );
        assert_eq!(DaemonState::Stopped.after_status_ok(), DaemonState::Running);
        assert_eq!(
            DaemonState::Starting.after_status_ok(),
            DaemonState::Running
        );
        assert_eq!(
            DaemonState::Checking.after_status_not_ready(),
            DaemonState::Starting
        );
        assert_eq!(
            DaemonState::Stopped.after_status_not_ready(),
            DaemonState::Starting
        );
        assert_eq!(
            DaemonState::Stopping.after_status_not_ready(),
            DaemonState::Stopping
        );
    }

    #[test]
    fn daemon_state_reducer_completes_lifecycle_commands() {
        assert_eq!(
            DaemonState::Starting.after_start_ok(),
            DaemonState::Checking
        );
        assert_eq!(
            DaemonState::Starting.after_start_error(),
            DaemonState::Unavailable
        );
        assert_eq!(
            DaemonState::SettingUp.after_setup_error(),
            DaemonState::Unavailable
        );
        assert_eq!(DaemonState::Stopping.after_stop_ok(), DaemonState::Stopped);
        assert_eq!(
            DaemonState::Stopping.after_stop_rejected(),
            DaemonState::Running
        );
        assert_eq!(
            DaemonState::Stopping.after_stop_error(),
            DaemonState::Unavailable
        );
    }

    #[test]
    fn start_command_waits_for_a_status_probe_before_reporting_online() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Starting;
        app.handle_command(Action::StartDaemon, Ok("started".into()));
        assert_eq!(app.daemon, DaemonState::Checking);
        assert!(!app.daemon_online());
        app.handle_response(Action::RefreshStatus, Err("not ready".into()));
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(!app.daemon_online());
    }

    #[test]
    fn status_probe_does_not_cancel_a_shutdown_in_flight() {
        let mut app = LeampApp::state(None, Lang::English, None);
        let _shutdown = app.requests.begin(None);
        app.daemon = DaemonState::Stopping;
        app.handle_response(
            Action::RefreshStatus,
            Ok(Response::Status(Status {
                daemon_running: true,
                ready: true,
                phase: None,
                gateway_running: false,
                gateway_bind_address: None,
                gateway_https_port: None,
                project_count: 0,
                active_projects: 0,
                projects_needing_recovery: Vec::new(),
                restore_failures: BTreeMap::default(),
            })),
        );
        assert_eq!(app.daemon, DaemonState::Stopping);
        assert!(app.daemon_online());
    }

    #[test]
    fn externally_observed_stopping_recovers_when_the_daemon_exits() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        let mut status = test_status(false);
        status.phase = Some(DaemonPhase::Stopping);
        app.handle_response(Action::RefreshStatus, Ok(Response::Status(status)));
        assert_eq!(app.daemon, DaemonState::Stopping);
        app.handle_response(Action::RefreshStatus, Err("connection refused".into()));
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(!app.daemon_online());
    }

    #[test]
    fn externally_observed_stopping_yields_to_a_live_daemon() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        let mut status = test_status(false);
        status.phase = Some(DaemonPhase::Stopping);
        app.handle_response(Action::RefreshStatus, Ok(Response::Status(status)));
        assert_eq!(app.daemon, DaemonState::Stopping);
        let mut status = test_status(true);
        status.phase = Some(DaemonPhase::Serving);
        app.handle_response(Action::RefreshStatus, Ok(Response::Status(status)));
        assert_eq!(app.daemon, DaemonState::Running);
        assert!(app.daemon_online());

        app.daemon = DaemonState::Stopping;
        let mut status = test_status(false);
        status.phase = Some(DaemonPhase::Restoring);
        app.handle_response(Action::RefreshStatus, Ok(Response::Status(status)));
        assert_eq!(app.daemon, DaemonState::Starting);
    }

    #[test]
    fn failed_status_probe_keeps_our_own_shutdown_in_flight() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Stopping;
        let _shutdown = app.requests.begin(None);
        app.handle_response(Action::RefreshStatus, Err("connection reset".into()));
        assert_eq!(app.daemon, DaemonState::Stopping);
        assert!(app.daemon_online());
    }

    #[test]
    fn rejected_shutdown_returns_to_running() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Stopping;
        app.handle_response(
            Action::Shutdown,
            Ok(Response::Error {
                code: "daemon_busy".into(),
                message: "daemon busy".into(),
            }),
        );
        assert_eq!(app.daemon, DaemonState::Running);
        assert!(app.daemon_online());
    }

    #[test]
    fn unreachable_shutdown_reports_unavailable() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Stopping;
        app.handle_response(Action::Shutdown, Err("connection reset".into()));
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(!app.daemon_online());
    }

    #[test]
    fn confirmed_shutdown_marks_the_daemon_stopped() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Stopping;
        app.handle_response(Action::Shutdown, Ok(Response::Message("stopped".into())));
        assert_eq!(app.daemon, DaemonState::Stopped);
        assert!(!app.daemon_online());
    }

    #[test]
    fn tray_quit_stops_daemon_before_closing() {
        let root = test_source("tray-quit");
        let paths = test_paths("tray-quit-paths");
        let mut app = LeampApp::state(Some(paths), Lang::English, None);
        app.daemon = DaemonState::Running;
        app.tray_quit = TrayQuitState::Pending;
        assert!(!app.advance_tray_quit());
        assert_eq!(app.tray_quit, TrayQuitState::ShutdownRequested);
        assert_eq!(app.daemon, DaemonState::Stopping);
        assert!(!app.quit_requested);

        app.handle_response(Action::Shutdown, Ok(Response::Message("stopped".into())));
        assert_eq!(app.daemon, DaemonState::Stopped);
        assert!(app.advance_tray_quit());
        assert!(app.quit_requested);
        assert_eq!(app.tray_quit, TrayQuitState::Idle);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn tray_quit_waits_for_pending_operation_before_shutdown() {
        let root = test_source("tray-quit-pending");
        let paths = test_paths("tray-quit-pending-paths");
        let mut app = LeampApp::state(Some(paths), Lang::English, None);
        app.daemon = DaemonState::Running;
        app.tray_quit = TrayQuitState::Pending;
        let operation = app.requests.begin(None);
        assert!(!app.advance_tray_quit());
        assert_eq!(app.tray_quit, TrayQuitState::Pending);
        assert_eq!(app.daemon, DaemonState::Running);
        assert!(app.requests.complete(operation));
        assert!(!app.advance_tray_quit());
        assert_eq!(app.tray_quit, TrayQuitState::ShutdownRequested);
        assert_eq!(app.daemon, DaemonState::Stopping);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn tray_quit_waits_for_restoring_daemon_before_shutdown() {
        let root = test_source("tray-quit-restoring");
        let paths = test_paths("tray-quit-restoring-paths");
        let mut app = LeampApp::state(Some(paths), Lang::English, None);
        app.daemon = DaemonState::Starting;
        app.tray_quit = TrayQuitState::Pending;
        assert!(!app.advance_tray_quit());
        assert_eq!(app.tray_quit, TrayQuitState::Pending);
        assert_eq!(app.daemon, DaemonState::Starting);

        app.daemon = DaemonState::Running;
        assert!(!app.advance_tray_quit());
        assert_eq!(app.tray_quit, TrayQuitState::ShutdownRequested);
        assert_eq!(app.daemon, DaemonState::Stopping);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rejected_tray_quit_reopens_the_window() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.tray_quit = TrayQuitState::ShutdownRequested;
        app.daemon = DaemonState::Stopping;
        app.handle_response(
            Action::Shutdown,
            Ok(Response::Error {
                code: "daemon_busy".into(),
                message: "daemon busy".into(),
            }),
        );
        assert_eq!(app.daemon, DaemonState::Running);
        assert_eq!(app.tray_quit, TrayQuitState::Idle);
        assert!(!app.quit_requested);
        assert!(app.reveal_window);
    }

    #[test]
    fn unreachable_tray_shutdown_finishes_quitting() {
        let root = test_source("tray-quit-unreachable");
        let paths = test_paths("tray-quit-unreachable-paths");
        let mut app = LeampApp::state(Some(paths), Lang::English, None);
        app.tray_quit = TrayQuitState::ShutdownRequested;
        app.daemon = DaemonState::Stopping;
        app.handle_response(Action::Shutdown, Err("connection reset".into()));
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(app.advance_tray_quit());
        assert!(app.quit_requested);
        assert_eq!(app.tray_quit, TrayQuitState::Idle);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn edit_form_round_trips_editable_settings() {
        let path = test_source("edit-roundtrip");
        fs::create_dir_all(path.join("public")).unwrap();
        let project = Project::from_new(
            NewProject {
                path: path.clone(),
                name: Some("edit-roundtrip".into()),
                hostname: Some("edit-roundtrip.test".into()),
                additional_domains: Some(vec!["www.edit-roundtrip.test".into()]),
                web_port: Some(9_201),
                database_port: Some(33_201),
                document_root: Some(PathBuf::from("public")),
                profile: Some(Profile::Laravel),
                web_server: Some(WebServer::Apache),
                php: Some("8.4".into()),
                composer: Some("2".into()),
                node: Some("22".into()),
                database: Some(Database::Postgres),
                cache: Some(Cache::Redis),
                supervisor: SupervisorConfig {
                    enabled: true,
                    command: vec![
                        "@php".into(),
                        "artisan".into(),
                        "queue:work".into(),
                        "--queue=high".into(),
                    ],
                },
                cron: vec![
                    leamp_core::CronEntry {
                        enabled: true,
                        schedule: "0 3 * * *".into(),
                        command: vec!["@php".into(), "artisan".into(), "schedule:run".into()],
                    },
                    leamp_core::CronEntry {
                        enabled: false,
                        schedule: "0 4 * * *".into(),
                        command: vec!["@php".into(), "artisan".into(), "queue:prune".into()],
                    },
                ],
                cron_preset: false,
                clear_cron: false,
                mail: true,
                php_settings: Some(PhpSettings {
                    memory_limit: "1G".into(),
                    upload_max_filesize: "128M".into(),
                    post_max_size: "256M".into(),
                    max_execution_time: 120,
                    display_errors: false,
                }),
                xdebug_enabled: Some(false),
                autostart: true,
            },
            &GlobalConfig::default(),
        )
        .unwrap();
        assert_eq!(project.path, path.canonicalize().unwrap());
        let form = AddProjectForm::from_project(&project);
        assert_eq!(form.path, project.path.display().to_string());
        assert_eq!(form.name, "edit-roundtrip");
        assert_eq!(form.hostname, "edit-roundtrip.test");
        assert_eq!(form.php, "8.4");
        assert_eq!(form.database, Database::Postgres);
        assert_eq!(form.web_server, WebServer::Apache);
        assert_eq!(form.node, "22");
        assert_eq!(form.additional_domains, "www.edit-roundtrip.test");
        assert_eq!(form.memory_limit, "1G");
        assert_eq!(form.upload_max_filesize, "128M");
        assert_eq!(form.post_max_size, "256M");
        assert_eq!(form.max_execution_time, "120");
        assert!(!form.display_errors);
        assert!(!form.xdebug);
        assert!(form.supervisor && form.supervisor_custom);
        assert_eq!(form.supervisor_command, "@php");
        assert_eq!(form.supervisor_args, "artisan\nqueue:work\n--queue=high");
        assert!(form.cron);
        assert_eq!(form.cron_lines, "0 3 * * * @php artisan schedule:run");

        let request = form.to_request(Lang::English).unwrap();
        let updated = Project::from_update(&project, request, &GlobalConfig::default()).unwrap();
        assert_eq!(updated.id, project.id);
        assert_eq!(updated.php, project.php);
        assert_eq!(updated.database, project.database);
        assert_eq!(updated.web_server, project.web_server);
        assert_eq!(updated.supervisor.command, project.supervisor.command);
        assert_eq!(updated.cron.iter().filter(|entry| entry.enabled).count(), 1);
        assert!(updated.cron.iter().any(|entry| !entry.enabled));
        assert_eq!(updated.additional_domains, ["www.edit-roundtrip.test"]);
        assert_eq!(updated.php_settings.memory_limit, "1G");
        assert_eq!(updated.php_settings.max_execution_time, 120);
        assert!(!updated.php_settings.display_errors);
        assert!(!updated.xdebug.enabled);
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn disabling_cron_omits_hidden_commands() {
        let path = test_source("cron");
        let form = AddProjectForm {
            path: path.display().to_string(),
            cron: false,
            cron_lines: "not even a valid schedule".into(),
            ..Default::default()
        };
        let request = form.to_request(Lang::English).unwrap();
        assert_eq!(request.cron, Vec::new());
        assert!(!request.cron_preset);
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn symfony_worker_uses_the_shared_preset() {
        let path = test_source("symfony");
        let form = AddProjectForm {
            path: path.display().to_string(),
            profile: Profile::Symfony,
            supervisor: true,
            ..Default::default()
        };
        let request = form.to_request(Lang::English).unwrap();
        let project = leamp_core::Project::from_new(request, &GlobalConfig::default()).unwrap();
        assert_eq!(
            project.supervisor.command,
            default_supervisor_command(Profile::Symfony)
        );
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn folder_detection_respects_suffix_and_keeps_custom_identity() {
        let path = test_source("custom");
        let mut form = AddProjectForm::default();
        form.detect_path(&path, "test");
        assert_eq!(form.hostname.rsplit('.').next(), Some("test"));
        form.name = "custom-app".into();
        form.hostname = "custom-app.test".into();
        let next = path.join("another-folder");
        fs::create_dir_all(&next).unwrap();
        form.detect_path(&next, "test");
        assert_eq!(form.name, "custom-app");
        assert_eq!(form.hostname, "custom-app.test");
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn transport_failure_preserves_known_project_state() {
        let path = test_source("connection");
        let form = AddProjectForm {
            path: path.display().to_string(),
            ..Default::default()
        };
        let project = leamp_core::Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        app.projects.push(ProjectStatus {
            project,
            running: true,
            recovery_needed: false,
            restart_pending: false,
            mail_web_url: None,
            public_url: Some("https://connection.test:8443".into()),
        });
        app.handle_response(Action::RefreshStatus, Err("socket unavailable".into()));
        assert!(app.projects[0].running);
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(!app.daemon_online());
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn structured_status_error_leaves_checking_instead_of_spinning() {
        let mut app = LeampApp::state(None, Lang::English, None);
        assert_eq!(app.daemon, DaemonState::Checking);
        app.handle_response(
            Action::RefreshStatus,
            Ok(Response::Error {
                code: "Protocol".into(),
                message: "incompatible protocol version".into(),
            }),
        );
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(!app.daemon_online());
    }

    #[test]
    fn expired_startup_deadline_recovers_with_a_pending_command() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Starting;
        app.startup_deadline = Some(Instant::now());
        let _foreground = app.requests.begin(None);
        app.expire_startup();
        assert_eq!(app.daemon, DaemonState::Unavailable);
        assert!(app.notice.is_some());
    }

    #[test]
    fn stopped_domain_update_restarts_after_host_sync() {
        let path = test_source("host-sync-restart");
        let form = AddProjectForm {
            path: path.display().to_string(),
            name: "host-sync".into(),
            hostname: "host-sync.test".into(),
            ..Default::default()
        };
        let project = leamp_core::Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        app.projects_loaded = true;
        app.projects.push(ProjectStatus {
            project: project.clone(),
            running: true,
            recovery_needed: false,
            restart_pending: false,
            mail_web_url: None,
            public_url: None,
        });
        app.handle_response(
            Action::UpdateProject(project.name.clone()),
            Ok(Response::Project(ProjectStatus {
                project: project.clone(),
                running: false,
                recovery_needed: false,
                restart_pending: true,
                mail_web_url: None,
                public_url: None,
            })),
        );
        assert_eq!(
            app.restart_after_hosts_sync.as_deref(),
            Some(project.name.as_str())
        );
        assert!(!app.projects[0].running);
        app.handle_command(Action::SyncHosts, Ok("synced".into()));
        assert!(app.restart_after_hosts_sync.is_none());
        assert!(matches!(
            app.project_transition,
            Some((ref name, ProjectTransition::Starting)) if name == &project.name
        ));
        app.handle_response(
            Action::StartProject,
            Err("LEAMP could not restart the project".into()),
        );
        assert!(app.project_transition.is_none());
        assert!(!app.projects[0].running);
        assert!(app.notice.as_ref().is_some_and(|notice| notice.error));
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn restore_failures_are_visible_on_the_projects_page() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        app.projects_loaded = true;
        let mut status = test_status(true);
        status
            .restore_failures
            .insert("demo".into(), "web port 18000 is already in use".into());
        app.status = Some(status);
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.restore_failures_title())
        );
        assert!(
            labels
                .iter()
                .any(|label| label.contains("demo: web port 18000"))
        );
    }

    #[test]
    fn recovery_project_renders_only_the_cleanup_action() {
        let path = test_source("recovery");
        let form = AddProjectForm {
            path: path.display().to_string(),
            ..Default::default()
        };
        let project = leamp_core::Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        app.projects_loaded = true;
        app.projects.push(ProjectStatus {
            project: project.clone(),
            running: false,
            recovery_needed: true,
            restart_pending: false,
            mail_web_url: None,
            public_url: None,
        });
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.badge_recovery()),
            "Projects must show the recovery chip; rendered: {labels:?}"
        );
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.action_stop()),
            "Projects must offer the cleanup stop action; rendered: {labels:?}"
        );
        assert!(
            !labels
                .iter()
                .any(|label| label == Lang::English.action_start()),
            "Projects must not offer start while cleanup is pending; rendered: {labels:?}"
        );
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn projects_show_certificate_prompt_and_trust_action() {
        let mut app = LeampApp::state(None, Lang::English, None);
        assert_eq!(app.view, View::Projects);
        app.daemon = DaemonState::Running;
        app.projects_loaded = true;
        app.ca = Some(CaStatus {
            exists: true,
            trusted: false,
            system_trusted: false,
            browser_trusted: false,
            valid: Some(true),
            certificate: PathBuf::from("/tmp/leamp-ca.pem"),
        });
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.ca_callout_title())
        );
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.install_ca())
        );

        app.ca.as_mut().unwrap().valid = Some(false);
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.ca_invalid_title())
        );
        assert!(
            !labels
                .iter()
                .any(|label| label == Lang::English.install_ca())
        );
    }

    #[test]
    fn stale_snapshot_reply_does_not_touch_the_current_project() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.database_for = Some("b".into());
        app.database_loaded = false;
        app.handle_response(
            Action::LoadSnapshots("a".into()),
            Ok(Response::Snapshots(Vec::new())),
        );
        assert!(!app.database_loaded, "project A must not load project B");
        app.handle_response(
            Action::LoadSnapshots("a".into()),
            Ok(Response::Error {
                code: "IoError".into(),
                message: "failed".into(),
            }),
        );
        assert!(app.database_error.is_none(), "project A's error is not B's");
        app.handle_response(
            Action::LoadSnapshots("b".into()),
            Ok(Response::Snapshots(Vec::new())),
        );
        assert!(app.database_loaded);
        assert!(app.database_error.is_none());
    }

    #[test]
    fn stale_database_operation_keeps_the_current_panel_state() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.database_for = Some("b".into());
        app.database_error = Some("project B error".into());
        app.handle_response(
            Action::DatabaseCreate("a".into()),
            Ok(Response::DatabaseOperation(Box::new(
                DatabaseOperationResult::message("created"),
            ))),
        );
        assert_eq!(app.database_error.as_deref(), Some("project B error"));
    }

    #[test]
    fn reading_domain_suffix_does_not_perform_setup() {
        let base = test_source("first-run");
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        let app = LeampApp::state(Some(paths.clone()), Lang::English, None);
        assert_eq!(app.domain_suffix(), "dev");
        assert!(!app.setup_complete());
        assert!(!paths.config.join("config.toml").exists());
        fs::remove_dir_all(base).unwrap();
    }

    fn render_view(
        app: &mut LeampApp,
        view: View,
        width: f32,
        height: f32,
    ) -> (egui::Rect, egui::FullOutput) {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, height));
        let output =
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    app.sidebar(ui);
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(CANVAS).inner_margin(
                            egui::Margin::symmetric(theme::PAGE_MARGIN_X, theme::PAGE_MARGIN_Y),
                        ))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    content_column(ui, |ui| match view {
                                        View::Projects => app.projects(ui),
                                        View::AddProject | View::EditProject => {
                                            app.project_form(ui);
                                        }
                                        View::Logs => app.logs_page(ui),
                                        View::Settings => app.settings(ui),
                                    });
                                });
                        });
                },
            );
        (screen, output)
    }

    fn render_minimum_view(
        app: &mut LeampApp,
        view: View,
        height: f32,
    ) -> (egui::Rect, egui::FullOutput) {
        render_view(app, view, 840.0, height)
    }

    fn render_labels(app: &mut LeampApp, view: View, height: f32) -> Vec<String> {
        let (_, output) = render_minimum_view(app, view, height);
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    fn assert_view_fits(app: &mut LeampApp, view: View, height: f32, required: &[&str]) {
        assert_view_fits_at(app, view, 840.0, height, required);
    }

    fn assert_view_fits_at(
        app: &mut LeampApp,
        view: View,
        width: f32,
        height: f32,
        required: &[&str],
    ) {
        let form_path = app.form.path.clone();
        let (screen, output) = render_view(app, view, width, height);
        for label in required {
            let matches = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == *label => {
                        Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(
                !matches.is_empty(),
                "required action {label:?} must be rendered in {view:?}; rendered: {:?}",
                output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            );
            assert!(
                matches
                    .iter()
                    .all(|rect| rect.left() >= screen.left() && rect.right() <= screen.right()),
                "required action {label:?} must fit without horizontal scrolling in {view:?}"
            );
        }
        for shape in &output.shapes {
            let egui::Shape::Text(text) = &shape.shape else {
                continue;
            };
            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
            if rect.left() >= screen.left() && rect.right() <= screen.right() {
                continue;
            }
            // A single-line editor scrolls its own long value instead of widening
            // the form, so only the editor bounds must stay inside the window.
            let source_field = view == View::AddProject
                && !form_path.is_empty()
                && text.galley.job.text == form_path;
            assert!(
                source_field,
                "text {:?} overflows the {width} px window horizontally in {view:?}: {rect:?}",
                text.galley.job.text
            );
            assert!(
                shape.clip_rect.left() >= screen.left()
                    && shape.clip_rect.right() <= screen.right(),
                "the source folder field must stay inside the minimum window in {view:?}"
            );
            assert!(
                shape.clip_rect.width() < rect.width(),
                "the source folder field must clip the long path instead of widening the layout in {view:?}"
            );
        }
    }

    #[test]
    fn content_column_caps_and_centers_the_working_area() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1920.0, 800.0));
        let measured = std::cell::Cell::new(egui::Rect::NOTHING);
        let _ =
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::left("test-rail")
                        .exact_size(RAIL_WIDTH)
                        .show(ui, |_| {});
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(CANVAS).inner_margin(
                            egui::Margin::symmetric(theme::PAGE_MARGIN_X, theme::PAGE_MARGIN_Y),
                        ))
                        .show(ui, |ui| {
                            content_column(ui, |ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 10.0),
                                    egui::Sense::hover(),
                                );
                                measured.set(rect);
                            });
                        });
                },
            );
        let rect = measured.get();
        assert!(
            (rect.width() - theme::CONTENT_MAX_WIDTH).abs() < 0.5,
            "working column width was {}",
            rect.width()
        );
        let margin_x = f32::from(theme::PAGE_MARGIN_X);
        let inner_center = RAIL_WIDTH + margin_x + (1920.0 - RAIL_WIDTH - margin_x * 2.0) / 2.0;
        assert!(
            (rect.center().x - inner_center).abs() < 0.5,
            "working column center was {} instead of {inner_center}",
            rect.center().x
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one matrix covers every view, language and guardrail width"
    )]
    fn primary_actions_fit_the_minimum_window_in_all_languages() {
        let path = test_source("layout");
        let form = AddProjectForm {
            path: path.display().to_string(),
            ..Default::default()
        };
        let project = leamp_core::Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        for lang in Lang::ALL {
            let mut app = LeampApp::state(None, lang, None);
            app.daemon = DaemonState::Running;
            app.projects_loaded = true;
            app.projects.push(ProjectStatus {
                project: project.clone(),
                running: false,
                recovery_needed: false,
                restart_pending: false,
                mail_web_url: None,
                public_url: None,
            });
            let stop = lang.stop_leamp();
            assert_view_fits(
                &mut app,
                View::Projects,
                560.0,
                &[
                    lang.action_start(),
                    lang.project_details(),
                    lang.action_edit(),
                    lang.action_delete(),
                    lang.folder_move_to(),
                    stop,
                ],
            );
            app.details = Some(project.name.clone());
            assert_view_fits(
                &mut app,
                View::Projects,
                4000.0,
                &[lang.reveal_environment()],
            );
            assert_view_fits(&mut app, View::AddProject, 560.0, &[stop]);
            assert_view_fits(
                &mut app,
                View::AddProject,
                4000.0,
                &[lang.create_project(), lang.cancel()],
            );
            app.edit_project = Some(project.clone());
            app.form = AddProjectForm::from_project(&project);
            assert_view_fits(&mut app, View::EditProject, 560.0, &[stop]);
            assert_view_fits(
                &mut app,
                View::EditProject,
                4000.0,
                &[lang.save_changes(), lang.cancel()],
            );
            app.edit_project = None;
            app.form = AddProjectForm::default();
            app.details = None;
            app.shell_integration = Some(ShellIntegrationStatus {
                shim_dir: PathBuf::from("/home/developer/.local/share/leamp/bin"),
                shims_installed: true,
                missing_tools: Vec::new(),
                path_active: true,
                shell_configured: true,
                shell_file: Some(PathBuf::from("/home/developer/.config/fish/config.fish")),
            });
            assert_view_fits(
                &mut app,
                View::Settings,
                4000.0,
                &[
                    stop,
                    lang.settings_shell_title(),
                    lang.settings_shell_reinstall(),
                    lang.settings_shell_remove(),
                ],
            );
            assert_view_fits(
                &mut app,
                View::Settings,
                4000.0,
                &[
                    lang.settings_shell_title(),
                    lang.settings_shell_reinstall(),
                    lang.maintenance_title(),
                    lang.refresh(),
                    lang.sync_domains(),
                    lang.repair_setup(),
                ],
            );
            for width in [1280.0, 1920.0] {
                assert_view_fits_at(
                    &mut app,
                    View::Projects,
                    width,
                    800.0,
                    &[lang.action_start(), stop],
                );
                assert_view_fits_at(
                    &mut app,
                    View::AddProject,
                    width,
                    4000.0,
                    &[lang.create_project(), lang.cancel()],
                );
                app.edit_project = Some(project.clone());
                app.form = AddProjectForm::from_project(&project);
                assert_view_fits_at(
                    &mut app,
                    View::EditProject,
                    width,
                    4000.0,
                    &[lang.save_changes(), lang.cancel()],
                );
                app.edit_project = None;
                app.form = AddProjectForm::default();
                assert_view_fits_at(
                    &mut app,
                    View::Settings,
                    width,
                    4000.0,
                    &[
                        lang.maintenance_title(),
                        lang.refresh(),
                        lang.repair_setup(),
                    ],
                );
            }
        }
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn stopping_daemon_disables_mutations_until_serving() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        assert!(app.mutations_enabled());
        let pending = app.requests.begin(None);
        assert!(!app.mutations_enabled());
        assert!(app.requests.complete(pending));
        app.daemon = DaemonState::Stopping;
        assert!(!app.daemon_ready());
        assert!(app.daemon_online());
        assert!(!app.mutations_enabled());
        app.daemon = DaemonState::Running;
        assert!(app.mutations_enabled());
    }

    #[test]
    fn project_refresh_clears_stale_details_and_database_state() {
        let path = test_source("stale-selection");
        let form = AddProjectForm {
            path: path.display().to_string(),
            ..Default::default()
        };
        let old = Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        let replacement = Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        app.projects_loaded = true;
        app.details = Some(old.name.clone());
        app.details_id = Some(old.id.to_string());
        app.environment = Some(BTreeMap::from([("APP_KEY".into(), "old".into())]));
        app.database_for = Some(old.name.clone());
        app.database_loaded = true;
        app.database_error = Some("old error".into());
        app.database_confirm = Some(DatabaseConfirm::Cleanup {
            project: old.name.clone(),
        });
        app.remove_confirmation = Some(old.name.clone());
        app.remove_confirmation_id = Some(old.id.to_string());
        app.handle_response(
            Action::LoadProjects,
            Ok(Response::Projects(vec![ProjectStatus {
                project: old.clone(),
                running: false,
                recovery_needed: false,
                restart_pending: false,
                mail_web_url: None,
                public_url: None,
            }])),
        );
        assert_eq!(app.details.as_deref(), Some(old.name.as_str()));
        assert_eq!(app.details_id.as_deref(), Some(old.id.to_string().as_str()));
        assert!(app.environment.is_some());
        assert!(app.database_loaded);
        assert!(app.database_confirm.is_some());

        app.handle_response(
            Action::LoadProjects,
            Ok(Response::Projects(vec![ProjectStatus {
                project: replacement.clone(),
                running: false,
                recovery_needed: false,
                restart_pending: false,
                mail_web_url: None,
                public_url: None,
            }])),
        );
        assert!(app.details.is_none());
        assert!(app.details_id.is_none());
        assert!(app.environment.is_none());
        assert_eq!(app.database_for, None);
        assert!(!app.database_loaded);
        assert!(app.database_error.is_none());
        assert!(app.database_confirm.is_none());
        assert_eq!(app.remove_confirmation, None);

        app.details = Some(replacement.name.clone());
        app.details_id = Some(replacement.id.to_string());
        app.environment = Some(BTreeMap::from([("APP_KEY".into(), "old".into())]));
        app.database_for = Some(replacement.name.clone());
        app.remove_confirmation = Some(replacement.name.clone());
        app.remove_confirmation_id = Some(replacement.id.to_string());
        app.handle_response(
            Action::RemoveProject,
            Ok(Response::Message("removed".into())),
        );
        assert!(app.details.is_none());
        assert!(app.environment.is_none());
        assert!(app.database_for.is_none());
        assert!(app.remove_confirmation.is_none());
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn superseded_ca_and_shell_queries_are_retried() {
        let mut app = LeampApp::state(None, Lang::English, None);
        let ca_query = app.requests.begin(Some(requests::Query::Certificate));
        let shell_query = app.requests.begin(Some(requests::Query::ShellIntegration));
        let mutation = app.requests.begin(None);
        assert!(app.requests.complete(mutation));
        app.sender
            .send(GuiEvent::Response {
                ticket: ca_query,
                action: Action::LoadCa,
                result: Box::new(Ok(Response::Error {
                    code: "stale".into(),
                    message: "superseded".into(),
                })),
            })
            .unwrap();
        app.sender
            .send(GuiEvent::Command {
                ticket: shell_query,
                action: Action::LoadShellIntegration,
                result: Ok("{}".into()),
            })
            .unwrap();
        app.receive_events();
        assert!(app.ca_refresh_pending);
        assert!(app.shell_refresh_pending);

        app.handle_command(Action::InstallCa, Err("denied".into()));
        app.handle_command(Action::InstallShellIntegration, Err("denied".into()));
        assert!(!app.ca_refresh_pending);
        assert!(!app.shell_refresh_pending);
    }

    #[test]
    fn picker_history_walks_back_and_forward() {
        let mut picker = DirectoryPicker {
            current: PathBuf::from("/a"),
            history: vec![PathBuf::from("/a")],
            history_position: 0,
            selected: None,
            open: true,
            error: None,
        };
        picker.navigate_to(PathBuf::from("/a/b"));
        picker.navigate_to(PathBuf::from("/a/b/c"));
        picker.go_back();
        assert_eq!(picker.current, Path::new("/a/b"));
        picker.go_forward();
        assert_eq!(picker.current, Path::new("/a/b/c"));
        picker.go_back();
        picker.navigate_to(PathBuf::from("/a/x"));
        picker.go_forward();
        assert_eq!(picker.current, Path::new("/a/x"));
        picker.go_back();
        picker.go_back();
        picker.go_back();
        assert_eq!(picker.current, Path::new("/a"));
    }

    #[test]
    fn picker_accepts_the_highlighted_folder_before_the_current_folder() {
        let mut picker = DirectoryPicker {
            current: PathBuf::from("/a"),
            history: vec![PathBuf::from("/a")],
            history_position: 0,
            selected: Some(PathBuf::from("/a/project")),
            open: true,
            error: None,
        };
        assert_eq!(picker.accepted_path(), Path::new("/a/project"));
        picker.selected = None;
        assert_eq!(picker.accepted_path(), Path::new("/a"));
    }

    #[test]
    fn picker_history_stays_bounded() {
        let mut picker = DirectoryPicker {
            current: PathBuf::from("/a"),
            history: vec![PathBuf::from("/a")],
            history_position: 0,
            selected: None,
            open: true,
            error: None,
        };
        for index in 0..(PICKER_HISTORY_LIMIT + 10) {
            picker.navigate_to(PathBuf::from(format!("/a/{index}")));
        }
        assert_eq!(picker.history.len(), PICKER_HISTORY_LIMIT);
        let last_index = PICKER_HISTORY_LIMIT + 9;
        assert_eq!(picker.current, PathBuf::from(format!("/a/{last_index}")));
        for _ in 0..PICKER_HISTORY_LIMIT {
            picker.go_back();
        }
        let oldest_index = last_index - (PICKER_HISTORY_LIMIT - 1);
        assert_eq!(picker.current, PathBuf::from(format!("/a/{oldest_index}")));
    }

    #[test]
    fn picker_breadcrumb_collapses_to_home() {
        let home = Path::new("/home/dev");
        let labels = picker_breadcrumb(Path::new("/home/dev/sites/app"), Some(home), Lang::English)
            .into_iter()
            .map(|(_, label)| label)
            .collect::<Vec<_>>();
        assert_eq!(labels, ["Home", "sites", "app"]);
        let outside = picker_breadcrumb(Path::new("/srv/www"), Some(home), Lang::English);
        assert_eq!(outside.len(), 3);
        let at_home = picker_breadcrumb(Path::new("/home/dev"), Some(home), Lang::English);
        assert_eq!(at_home.len(), 1);
    }

    #[test]
    fn logs_view_lists_files_and_tails_the_selected_log() {
        let paths = test_paths("logs-view");
        let base = paths.state.parent().unwrap().to_path_buf();
        let logs = paths.state.join("logs/xdebug/demo");
        fs::create_dir_all(&logs).unwrap();
        fs::write(
            paths.state.join("logs/nginx-error.log"),
            "one\ntwo\nthree\n",
        )
        .unwrap();
        fs::write(logs.join("trace.xt"), "trace one\ntrace two\n").unwrap();
        let mut app = LeampApp::state(Some(paths), Lang::English, None);
        app.load_logs();
        assert_eq!(
            app.logs
                .iter()
                .map(|entry| entry.file.as_str())
                .collect::<Vec<_>>(),
            ["nginx-error.log", "xdebug/demo/trace.xt"]
        );
        app.load_log_tail("xdebug/demo/trace.xt");
        assert!(app.log_tail.as_ref().unwrap().content.contains("trace two"));
        app.view = View::Logs;
        let (_, output) = render_view(&mut app, View::Logs, 840.0, 560.0);
        let texts = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(
            texts.iter().any(|text| text.contains("nginx-error")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("trace two")),
            "{texts:?}"
        );
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one layout check covers the wide row, toolbar and icon shapes"
    )]
    fn wide_project_row_and_toolbar_keep_controls_vertically_centred() {
        let path = test_source("centred-row");
        let form = AddProjectForm {
            path: path.display().to_string(),
            ..Default::default()
        };
        let project = leamp_core::Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        app.projects_loaded = true;
        app.projects.push(ProjectStatus {
            project,
            running: false,
            recovery_needed: false,
            restart_pending: false,
            mail_web_url: None,
            public_url: None,
        });
        let (_, output) = render_view(&mut app, View::Projects, 1280.0, 800.0);
        let text_rect = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => {
                        Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing text {label:?}"))
        };
        let chip_label = text_rect("Stopped");
        let row_center = chip_label.center().y;
        let start_label = text_rect("Start");
        assert!((start_label.center().y - row_center).abs() < 0.51);
        let meta = text_rect("PHP 8.5 · nginx");
        let name_line = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with("leamp-gu") => {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                }
                _ => None,
            })
            .expect("project name");
        let name_block = name_line.union(meta);
        assert!((name_block.center().y - row_center).abs() < 0.51);
        let services_block = text_rect("No database").union(text_rect("No cache"));
        assert!((services_block.center().y - row_center).abs() < 0.51);
        let mut icon_count = 0;
        for shape in &output.shapes {
            let egui::Shape::Text(text) = &shape.shape else {
                continue;
            };
            let is_icon = text
                .galley
                .job
                .text
                .chars()
                .next()
                .is_some_and(|ch| ('\u{E000}'..='\u{F8FF}').contains(&ch));
            if is_icon {
                let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                if rect.left() < 800.0 || rect.top() <= 150.0 || rect.bottom() >= 250.0 {
                    continue;
                }
                icon_count += 1;
                assert!(
                    (rect.center().y - row_center).abs() < 0.51,
                    "icon {text:?} centre {} differs from row centre {row_center}",
                    rect.center().y,
                    text = text.galley.job.text,
                );
            }
        }
        assert!(icon_count >= 3, "icon shapes: {icon_count}");
        let chip_fill = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if (rect.rect.height() - CHIP_HEIGHT).abs() < 0.01
                        && (rect.rect.center().y - row_center).abs() < 0.51 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("state chip has the compact height and is centred");
        assert!((chip_fill.center().y - row_center).abs() < 0.51);
        let title = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.job.text == "Projects" && text.pos.x > 250.0 =>
                {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                }
                _ => None,
            })
            .expect("page title");
        let stop = text_rect("Stop LEAMP");
        assert!(
            (title.center().y - stop.center().y).abs() < 0.51,
            "title centre {} vs stop centre {}",
            title.center().y,
            stop.center().y
        );
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn toast_centres_icon_text_and_dismiss_control() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let notice = Notice::success("Configuration copied");
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(640.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = notice.toast(ui, Lang::English);
            },
        );
        let mut text = None;
        let mut check = None;
        let mut close = None;
        for shape in &output.shapes {
            let egui::Shape::Text(label) = &shape.shape else {
                continue;
            };
            let rect = egui::Rect::from_min_size(label.pos, label.galley.size());
            match label.galley.job.text.as_str() {
                "Configuration copied" => text = Some(rect),
                "\u{e06c}" => check = Some(rect),
                "\u{e1b2}" => close = Some(rect),
                _ => {}
            }
        }
        let text = text.expect("toast text");
        let check = check.expect("toast state icon");
        let close = close.expect("toast dismiss icon");
        assert!((text.center().y - check.center().y).abs() < 0.51);
        assert!((text.center().y - close.center().y).abs() < 0.51);
    }
    #[test]
    fn project_url_prefers_the_gateway_url_and_falls_back_to_local_port() {
        assert_eq!(
            project_url("demo.dev", Some(18000), Some("https://demo.dev:8443")),
            "https://demo.dev:8443"
        );
        assert_eq!(
            project_url("demo.dev", Some(18000), None),
            "http://127.0.0.1:18000"
        );
        assert_eq!(project_url("demo.dev", None, None), "https://demo.dev");
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    #[test]
    fn browser_commands_try_xdg_open_gio_and_xfce_fallback() {
        let commands = browser_commands("https://demo.dev", Some("XFCE"));
        let programs = commands
            .iter()
            .map(|command| command.program.as_str())
            .collect::<Vec<_>>();
        assert_eq!(programs, ["xdg-open", "gio", "exo-open"]);
        assert_eq!(commands[0].args, ["https://demo.dev"]);
        assert_eq!(commands[1].args, ["open", "https://demo.dev"]);
        assert_eq!(
            commands[2].args,
            ["--launch", "WebBrowser", "https://demo.dev"]
        );
        let generic = browser_commands("https://demo.dev", Some("GNOME"));
        assert_eq!(generic.len(), 2);
    }

    #[test]
    fn browser_failure_event_surfaces_an_error_notice() {
        let mut app = LeampApp::state(None, Lang::English, None);
        app.sender
            .send(GuiEvent::BrowserError("launcher failed".into()))
            .unwrap();
        app.receive_events();
        let notice = app.notice.as_ref().expect("browser error notice");
        assert!(notice.error);
        assert!(notice.text.contains("launcher failed"));
    }
    #[test]
    fn stopped_leamp_shows_persisted_projects_as_unverified() {
        let root = test_source("offline-projects");
        let paths = test_paths("offline-projects-paths");
        paths.create().unwrap();
        let form = AddProjectForm {
            path: root.display().to_string(),
            ..Default::default()
        };
        let project = leamp_core::Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        leamp_core::projects::save(&paths, &project).unwrap();
        let registry_root = paths.config.parent().unwrap().to_path_buf();
        let mut app = LeampApp::state(Some(paths), Lang::English, None);
        app.daemon = DaemonState::Unavailable;
        app.handle_response(Action::LoadProjects, Err("offline".into()));
        assert!(app.projects_error.is_none());
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(app.projects_loaded);
        assert!(!app.projects_live);
        assert_eq!(app.projects.len(), 1);
        assert!(labels.iter().any(|label| label == &project.name));
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.badge_unknown())
        );
        assert!(
            labels
                .iter()
                .all(|label| label != Lang::English.badge_active())
        );
        let (_, wide) = render_view(&mut app, View::Projects, 1280.0, 800.0);
        let wide_texts = wide
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(
            wide_texts
                .iter()
                .any(|label| *label == Lang::English.badge_unknown()),
            "{wide_texts:?}"
        );
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(registry_root).unwrap();
    }

    #[test]
    fn projects_loaded_online_keep_last_known_state_when_daemon_leaves() {
        let root = test_source("last-known-projects");
        let form = AddProjectForm {
            path: root.display().to_string(),
            ..Default::default()
        };
        let project = leamp_core::Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap();
        let mut app = LeampApp::state(None, Lang::English, None);
        app.daemon = DaemonState::Running;
        app.handle_response(
            Action::LoadProjects,
            Ok(Response::Projects(vec![ProjectStatus {
                project,
                running: true,
                recovery_needed: false,
                restart_pending: false,
                mail_web_url: None,
                public_url: None,
            }])),
        );
        assert!(app.projects_live);
        app.handle_response(Action::RefreshStatus, Err("socket unavailable".into()));
        assert_eq!(app.daemon, DaemonState::Unavailable);
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.badge_active())
        );
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.last_known_state())
        );
        assert!(
            labels
                .iter()
                .all(|label| label != Lang::English.badge_unknown())
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn missing_project_registry_is_empty_without_error_when_offline() {
        let paths = test_paths("missing-registry");
        let base = paths.config.parent().unwrap().to_path_buf();
        let mut app = LeampApp::state(Some(paths), Lang::English, None);
        app.daemon = DaemonState::Unavailable;
        app.handle_response(Action::LoadProjects, Err("offline".into()));
        assert!(app.projects_loaded);
        assert!(!app.projects_live);
        assert_eq!(app.projects.len(), 0);
        assert!(app.projects_error.is_none());
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.empty_title())
        );
        let _ = fs::remove_dir_all(base);
    }

    fn folder_test_project(source: &Path, name: &str) -> Project {
        let form = AddProjectForm {
            path: source.display().to_string(),
            name: name.into(),
            hostname: format!("{name}.test"),
            ..Default::default()
        };
        Project::from_new(
            form.to_request(Lang::English).unwrap(),
            &GlobalConfig::default(),
        )
        .unwrap()
    }

    #[test]
    fn folders_filter_projects_and_work_while_offline() {
        let base = test_source("folders-offline");
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let first_source = base.join("alpha");
        let second_source = base.join("beta");
        fs::create_dir_all(&first_source).unwrap();
        fs::create_dir_all(&second_source).unwrap();
        let alpha = folder_test_project(&first_source, "alpha");
        let beta = folder_test_project(&second_source, "beta");
        leamp_core::projects::save(&paths, &alpha).unwrap();
        leamp_core::projects::save(&paths, &beta).unwrap();
        let (work, empty) = ProjectFolders::mutate(&paths, |folders| {
            let work = folders.create("Work", &[alpha.id])?;
            let empty = folders.create("Empty", &[])?;
            Ok(((work, empty), true))
        })
        .unwrap();

        let mut app = LeampApp::state(Some(paths.clone()), Lang::English, None);
        app.daemon = DaemonState::Unavailable;
        app.handle_response(Action::LoadProjects, Err("offline".into()));
        assert!(app.projects_loaded && !app.projects_live);
        assert_eq!(app.folders.folders.len(), 2);

        app.selected_folder = Some(work.id);
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(labels.iter().any(|label| label == "alpha"));
        assert!(!labels.iter().any(|label| label == "beta"));
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.folders_all())
        );
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.folder_new())
        );
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.folder_edit())
        );
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.folder_delete())
        );
        assert!(
            labels
                .iter()
                .any(|label| label == &Lang::English.projects_summary(0, 1))
        );

        app.selected_folder = Some(empty.id);
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(
            labels
                .iter()
                .any(|label| label == Lang::English.folder_empty())
        );
        assert!(labels.iter().any(|label| label == "Empty"));
        assert!(!labels.iter().any(|label| label == "alpha"));

        app.selected_folder = Some(work.id);
        app.project_search = "beta".into();
        let labels = render_labels(&mut app, View::Projects, 560.0);
        assert!(labels.iter().any(|label| label.contains("beta")));
        assert!(!labels.iter().any(|label| label == "alpha"));
        app.project_search.clear();

        app.assign_project_to_folder(beta.id, Some(work.id));
        let folders = ProjectFolders::load(&paths).unwrap();
        let mut expected = vec![alpha.id, beta.id];
        expected.sort();
        assert_eq!(folders.folder(work.id).unwrap().projects, expected);
        assert!(app.notice.as_ref().is_some_and(|notice| !notice.error));
        app.selected_folder = Some(work.id);
        let labels = render_labels(&mut app, View::Projects, 1200.0);
        assert!(labels.iter().any(|label| label == "alpha"));
        assert!(labels.iter().any(|label| label == "beta"));

        app.assign_project_to_folder(alpha.id, None);
        app.assign_added_project_to_selected_folder(alpha.id);
        let folders = ProjectFolders::load(&paths).unwrap();
        assert_eq!(folders.folder(work.id).unwrap().projects.len(), 2);

        app.selected_folder = Some(empty.id);
        app.delete_folder(empty.id);
        assert!(app.selected_folder.is_none());
        assert_eq!(ProjectFolders::load(&paths).unwrap().folders.len(), 1);
        assert_eq!(leamp_core::projects::load(&paths).unwrap().len(), 2);
        assert!(app.notice.as_ref().is_some_and(|notice| !notice.error));

        app.selected_folder = Some(work.id);
        app.delete_folder(work.id);
        assert!(app.selected_folder.is_none());
        assert_eq!(ProjectFolders::load(&paths).unwrap().folders.len(), 0);
        assert_eq!(leamp_core::projects::load(&paths).unwrap().len(), 2);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one test covers validation, edits and concurrent assignment merges"
    )]
    fn folder_dialog_validates_names_and_updates_assignments() {
        let base = test_source("folders-dialog");
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let alpha_source = base.join("alpha");
        let beta_source = base.join("beta");
        fs::create_dir_all(&alpha_source).unwrap();
        fs::create_dir_all(&beta_source).unwrap();
        let alpha = folder_test_project(&alpha_source, "alpha");
        let beta = folder_test_project(&beta_source, "beta");
        leamp_core::projects::save(&paths, &alpha).unwrap();
        leamp_core::projects::save(&paths, &beta).unwrap();
        let mut app = LeampApp::state(Some(paths.clone()), Lang::English, None);
        app.daemon = DaemonState::Unavailable;
        app.handle_response(Action::LoadProjects, Err("offline".into()));

        app.open_folder_create();
        app.folder_dialog.as_mut().unwrap().name = "   ".into();
        let dialog = app.folder_dialog.clone().unwrap();
        let error = app.persist_folder_dialog(&dialog).unwrap_err();
        assert_eq!(error, Lang::English.folder_name_required());
        app.folder_dialog.as_mut().unwrap().name = "A/B".into();
        let dialog = app.folder_dialog.clone().unwrap();
        let error = app.persist_folder_dialog(&dialog).unwrap_err();
        assert_eq!(error, Lang::English.folder_name_invalid());
        app.folder_dialog.as_mut().unwrap().name = "x".repeat(65);
        let dialog = app.folder_dialog.clone().unwrap();
        let error = app.persist_folder_dialog(&dialog).unwrap_err();
        assert_eq!(error, Lang::English.folder_name_invalid());
        app.folder_dialog.as_mut().unwrap().name = "Work".into();
        app.folder_dialog
            .as_mut()
            .unwrap()
            .projects
            .insert(alpha.id);
        let dialog = app.folder_dialog.clone().unwrap();
        app.persist_folder_dialog(&dialog).unwrap();
        assert!(app.folder_dialog.is_none());
        let folder = app
            .folders
            .folders
            .iter()
            .find(|folder| folder.name == "Work")
            .cloned()
            .unwrap();
        assert_eq!(app.selected_folder, Some(folder.id));
        assert_eq!(folder.projects, vec![alpha.id]);

        app.open_folder_create();
        app.folder_dialog.as_mut().unwrap().name = "work".into();
        let dialog = app.folder_dialog.clone().unwrap();
        let error = app.persist_folder_dialog(&dialog).unwrap_err();
        assert_eq!(error, Lang::English.folder_name_exists());
        app.folder_dialog = None;

        app.open_folder_edit(folder.id);
        let mut dialog = app.folder_dialog.take().unwrap();
        assert!(dialog.projects.contains(&alpha.id));
        dialog.name = "Projects".into();
        dialog.projects.insert(beta.id);
        app.persist_folder_dialog(&dialog).unwrap();
        let updated = app.folders.folder(folder.id).unwrap();
        assert_eq!(updated.name, "Projects");
        let mut expected = vec![alpha.id, beta.id];
        expected.sort();
        assert_eq!(updated.projects, expected);

        app.open_folder_edit(folder.id);
        let mut dialog = app.folder_dialog.take().unwrap();
        dialog.projects.remove(&alpha.id);
        app.persist_folder_dialog(&dialog).unwrap();
        assert_eq!(
            app.folders.folder(folder.id).unwrap().projects,
            vec![beta.id]
        );

        app.open_folder_edit(folder.id);
        let dialog = app.folder_dialog.clone().unwrap();
        ProjectFolders::mutate(&paths, |folders| {
            let mut projects = folders.folder(folder.id).unwrap().projects.clone();
            projects.push(alpha.id);
            folders.set_projects(folder.id, &projects)?;
            Ok(((), true))
        })
        .unwrap();
        app.reload_folders();
        app.persist_folder_dialog(&dialog).unwrap();
        let mut expected = vec![alpha.id, beta.id];
        expected.sort();
        assert_eq!(app.folders.folder(folder.id).unwrap().projects, expected);

        app.open_folder_edit(folder.id);
        let dialog = app.folder_dialog.clone().unwrap();
        ProjectFolders::mutate(&paths, |folders| {
            folders.assign(alpha.id, None)?;
            Ok(((), true))
        })
        .unwrap();
        app.reload_folders();
        app.persist_folder_dialog(&dialog).unwrap();
        assert_eq!(
            app.folders.folder(folder.id).unwrap().projects,
            vec![beta.id]
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn folder_controls_fit_the_minimum_window_in_all_languages() {
        let paths = test_paths("folder-layout");
        paths.create().unwrap();
        let base = paths.config.parent().unwrap().to_path_buf();
        let source = base.join("layout-project");
        fs::create_dir_all(&source).unwrap();
        let project = folder_test_project(&source, "layout-project");
        leamp_core::projects::save(&paths, &project).unwrap();
        let folder = ProjectFolders::mutate(&paths, |folders| {
            let folder = folders.create("Work", &[project.id])?;
            Ok((folder, true))
        })
        .unwrap();
        for lang in Lang::ALL {
            let mut app = LeampApp::state(Some(paths.clone()), lang, None);
            app.daemon = DaemonState::Running;
            app.projects_loaded = true;
            app.projects.push(ProjectStatus {
                project: project.clone(),
                running: false,
                recovery_needed: false,
                restart_pending: false,
                mail_web_url: None,
                public_url: None,
            });
            app.folders = ProjectFolders::load(&paths).unwrap();
            app.selected_folder = Some(folder.id);
            assert_view_fits(
                &mut app,
                View::Projects,
                560.0,
                &[
                    lang.folders_all(),
                    lang.folder_new(),
                    lang.folder_edit(),
                    lang.folder_delete(),
                    lang.folder_move_to(),
                ],
            );
        }
        fs::remove_dir_all(base).unwrap();
    }
}
