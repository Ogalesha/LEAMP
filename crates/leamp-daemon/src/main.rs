use anyhow::{Context, Result};
use leamp_core::{
    CaStatus, DaemonPhase, Diagnostic, Envelope, ExecutionSpec, GatewayRoute, GlobalConfig,
    LeampError, MAX_MESSAGE_BYTES, NewProject, PROTOCOL_VERSION, Paths, Project, ProjectStatus,
    Request, Response, Status, WebServer, atomic_write, certificate::CaPaths,
    runtime::RuntimeLayout,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    net::{Ipv4Addr, TcpListener},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::{Mutex, watch},
};
use tracing::{error, info, warn};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// How often the cron loop wakes up to run due scheduled tasks.
const CRON_TICK_INTERVAL: Duration = Duration::from_secs(30);
/// Standard HTTPS port used on a LEAMP-owned loopback address.
const GATEWAY_HTTPS_PORT: u16 = 443;
/// First dedicated IPv4 loopback host considered on Linux.
#[cfg(all(unix, not(target_os = "macos")))]
const GATEWAY_LOOPBACK_START: u8 = 2;
/// Last dedicated IPv4 loopback host considered on Linux.
#[cfg(all(unix, not(target_os = "macos")))]
const GATEWAY_LOOPBACK_END: u8 = 254;
/// First unprivileged HTTPS fallback port. The selected port is loopback-only.
const GATEWAY_FALLBACK_START: u16 = 8_443;
/// Last unprivileged HTTPS fallback port considered by `LEAMP`.
const GATEWAY_FALLBACK_END: u16 = 8_499;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
struct GatewayState {
    #[serde(default)]
    schema_version: u16,
    #[serde(default = "default_gateway_bind_address")]
    bind_address: Ipv4Addr,
    https_port: u16,
}

const fn default_gateway_bind_address() -> Ipv4Addr {
    Ipv4Addr::LOCALHOST
}

mod backend;
mod database;
mod proxy;
mod services;
use proxy::DbProxy;
use services::{Services, is_active, php_unit, service_needs_restart, write_generated};

/// Observed running set plus the state of its desired-state file.
///
/// Running entries back `Status` and `ProjectList`; recovery entries require
/// service reconstruction. A completed stop updates memory before writing
/// `active-projects.json`, so a failed write can never
/// make a stopped project look active. `RetryNeeded` asks the maintenance loop to
/// retry the write.
struct RunningState {
    projects: BTreeMap<String, ProjectRuntime>,
    persistence: Persistence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectRuntime {
    Running,
    RecoveryNeeded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Persistence {
    Committed,
    RetryNeeded,
}

impl RunningState {
    fn new() -> Self {
        Self {
            projects: BTreeMap::new(),
            persistence: Persistence::Committed,
        }
    }

    fn contains(&self, name: &str) -> bool {
        self.projects.get(name) == Some(&ProjectRuntime::Running)
    }

    fn count(&self) -> usize {
        self.projects
            .values()
            .filter(|state| **state == ProjectRuntime::Running)
            .count()
    }

    fn snapshot(&self) -> BTreeSet<String> {
        self.projects
            .iter()
            .filter(|(_, state)| **state == ProjectRuntime::Running)
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn needs_recovery(&self, name: &str) -> bool {
        self.projects.get(name) == Some(&ProjectRuntime::RecoveryNeeded)
    }

    /// Whether stopping this project can still release services, either
    /// because it is running or because a previous cleanup failed.
    fn requires_stop(&self, name: &str) -> bool {
        matches!(
            self.projects.get(name),
            Some(ProjectRuntime::Running | ProjectRuntime::RecoveryNeeded)
        )
    }

    fn recovery_snapshot(&self) -> BTreeSet<String> {
        self.projects
            .iter()
            .filter(|(_, state)| **state == ProjectRuntime::RecoveryNeeded)
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn mark_recovery(&mut self, paths: &Paths, names: &BTreeSet<String>) -> leamp_core::Result<()> {
        for name in names {
            self.projects
                .insert(name.clone(), ProjectRuntime::RecoveryNeeded);
        }
        self.persistence = Persistence::RetryNeeded;
        self.persist(paths)
    }

    fn forget(&mut self, name: &str) {
        self.projects.remove(name);
    }

    fn replace_running(&mut self, active: BTreeSet<String>) {
        self.projects
            .retain(|_, state| *state == ProjectRuntime::RecoveryNeeded);
        self.projects.extend(
            active
                .into_iter()
                .map(|name| (name, ProjectRuntime::Running)),
        );
    }

    /// Commits an observed set: memory first, then the desired-state file.
    ///
    /// A failed write keeps the new observed state and marks it dirty so the
    /// maintenance loop can retry without reporting stale running projects.
    fn commit(&mut self, paths: &Paths, active: BTreeSet<String>) -> leamp_core::Result<()> {
        self.replace_running(active);
        self.persistence = Persistence::RetryNeeded;
        self.persist(paths)
    }

    /// Records a set whose file write already succeeded.
    ///
    /// Only call this after [`Self::persist`] (or an equivalent write)
    /// succeeded; it trusts the caller and never touches the file.
    fn set_committed_after_write(&mut self, active: BTreeSet<String>) {
        self.replace_running(active);
        self.persistence = Persistence::Committed;
    }

    /// Writes the observed set and marks it committed on success.
    fn persist(&mut self, paths: &Paths) -> leamp_core::Result<()> {
        persist_running(paths, &self.snapshot())?;
        self.persistence = Persistence::Committed;
        Ok(())
    }

    /// Forces a write after boot so the file matches what actually restarted.
    fn force_persist(&mut self, paths: &Paths) -> leamp_core::Result<()> {
        self.persistence = Persistence::RetryNeeded;
        self.persist(paths)
    }

    /// Retries a failed write, if needed.
    fn reconcile(&mut self, paths: &Paths) -> leamp_core::Result<()> {
        if self.persistence == Persistence::RetryNeeded {
            self.persist(paths)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartMode {
    Start,
    Restore,
}

struct State {
    paths: Paths,
    config: GlobalConfig,
    running: Mutex<RunningState>,
    /// Serializes mutations. The phase itself is mirrored in `phase` so a
    /// status probe never waits for restoration to release this lock.
    operations: Mutex<()>,
    phase: std::sync::atomic::AtomicU8,
    db_proxies: Mutex<BTreeMap<String, DbProxy>>,
    database_locks: Mutex<BTreeMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
    /// Database operations that currently hold a project lock, mapped to their
    /// engine. Used to keep shared engines alive while mutations continue.
    database_operations: std::sync::Mutex<BTreeMap<String, leamp_core::Database>>,
    /// Projects whose most recent daemon-start restoration failed.
    restore_failures: std::sync::Mutex<BTreeMap<String, String>>,
    /// Running projects stopped by a domain update until hosts are synced.
    pending_host_sync: std::sync::Mutex<BTreeMap<String, String>>,
    cron_jobs: Mutex<BTreeMap<(String, usize), tokio::task::JoinHandle<()>>>,
    cron_last_minute: Mutex<BTreeMap<(String, usize), i64>>,
    /// A committed project mutation could not rewrite the derived gateway
    /// route table. Maintenance retries until the file and gateway catch up.
    ///
    /// Every writer runs while holding `operations`, which is what makes the
    /// load-then-store sequence safe; a new writer must take that lock too.
    routes_dirty: AtomicBool,
    shutdown: watch::Sender<bool>,
}

impl State {
    fn phase(&self) -> DaemonPhase {
        daemon_phase(self.phase.load(Ordering::Acquire))
    }

    fn set_phase(&self, phase: DaemonPhase) {
        self.phase.store(phase as u8, Ordering::Release);
    }

    async fn begin_operation(&self) -> leamp_core::Result<tokio::sync::MutexGuard<'_, ()>> {
        let guard = self.operations.lock().await;
        match self.phase() {
            DaemonPhase::Restoring => Err(LeampError::Service(
                "LEAMP could not finish starting; check its daemon log".into(),
            )),
            DaemonPhase::Serving => Ok(guard),
            DaemonPhase::Stopping | DaemonPhase::Stopped => Err(LeampError::Service(
                "LEAMP is stopping; start it again before changing projects".into(),
            )),
        }
    }

    /// Acquires the mutation lock for execution resolution when one is needed.
    ///
    /// Resolution can run during restoration because project definitions are
    /// already final and no mutation may be admitted before the serving phase.
    /// The shims it installs are per-project and idempotent, so waiting for a
    /// long restore would only break `php`, `node` and `composer` invocations
    /// made while the daemon reports progress. While serving, resolution still
    /// serializes with mutations; a stopped daemon rejects it.
    async fn begin_resolution(
        &self,
    ) -> leamp_core::Result<Option<tokio::sync::MutexGuard<'_, ()>>> {
        if self.phase() == DaemonPhase::Restoring {
            return Ok(None);
        }
        let guard = self.operations.lock().await;
        match self.phase() {
            DaemonPhase::Restoring | DaemonPhase::Serving => Ok(Some(guard)),
            DaemonPhase::Stopping | DaemonPhase::Stopped => Err(LeampError::Service(
                "LEAMP is stopping; start it again before resolving runtimes".into(),
            )),
        }
    }

    /// Checks the phase gate for read-only requests.
    ///
    /// Reads never take the mutation lock: project files are replaced
    /// atomically, so a reader sees either the previous or the next
    /// definition. Restoration is included because project definitions are
    /// final while it runs; a stopping daemon still rejects the read.
    fn begin_read(&self) -> leamp_core::Result<()> {
        match self.phase() {
            DaemonPhase::Restoring | DaemonPhase::Serving => Ok(()),
            DaemonPhase::Stopping | DaemonPhase::Stopped => Err(LeampError::Service(
                "LEAMP is stopping; start it again before reading project settings".into(),
            )),
        }
    }

    pub(crate) fn start_database_operation(&self, name: &str, engine: leamp_core::Database) {
        self.database_operations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(name.to_owned(), engine);
    }

    pub(crate) fn finish_database_operation(&self, name: &str) {
        self.database_operations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(name);
    }

    fn database_engine_busy(&self, engine: leamp_core::Database) -> bool {
        self.database_operations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .any(|active| *active == engine)
    }

    fn has_database_operations(&self) -> bool {
        !self
            .database_operations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    }

    fn record_restore_failure(&self, name: &str, error: &LeampError) {
        let mut failures = self
            .restore_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        failures.insert(name.to_owned(), error.to_string());
        if let Err(error) = persist_restore_failures(&self.paths, &failures) {
            warn!(%error, "could not persist project restore failure state");
        }
    }

    fn clear_restore_failure(&self, name: &str) {
        let changed = {
            let mut failures = self
                .restore_failures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            failures.remove(name).is_some()
        };
        if changed {
            let failures = self
                .restore_failures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            if let Err(error) = persist_restore_failures(&self.paths, &failures) {
                warn!(%error, "could not persist project restore failure state");
            }
        }
    }

    fn record_pending_host_sync(&self, name: &str, error: &str) {
        let mut pending = self
            .pending_host_sync
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.insert(name.to_owned(), error.to_owned());
        if let Err(error) = persist_pending_host_sync(&self.paths, &pending) {
            warn!(%error, "could not persist pending host synchronization state");
        }
    }

    fn clear_pending_host_sync(&self, name: &str) {
        let changed = {
            let mut pending = self
                .pending_host_sync
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            pending.remove(name).is_some()
        };
        if changed {
            let pending = self
                .pending_host_sync
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            if let Err(error) = persist_pending_host_sync(&self.paths, &pending) {
                warn!(%error, "could not persist pending host synchronization state");
            }
        }
    }

    fn is_pending_host_sync(&self, name: &str) -> bool {
        self.pending_host_sync
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(name)
    }
}

const fn daemon_phase(code: u8) -> DaemonPhase {
    match code {
        0 => DaemonPhase::Restoring,
        1 => DaemonPhase::Serving,
        2 => DaemonPhase::Stopping,
        _ => DaemonPhase::Stopped,
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    use std::io::IsTerminal as _;
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("leampd=info")),
        )
        .init();
    let paths = Paths::discover()?;
    paths.create()?;
    let mut listener = leamp_core::transport::DaemonListener::bind(&paths)
        .await
        .context("bind daemon endpoint")?;
    preflight_persisted_state(&paths);
    let setup_marker = leamp_core::setup_marker(&paths);
    let setup_marker_existed = setup_marker.exists();
    let legacy_setup = leamp_core::legacy_setup_complete(&paths);
    let config = GlobalConfig::load_or_create(&paths)?;
    CaPaths::new(&paths).ensure_ca()?;
    if legacy_setup {
        leamp_core::mark_setup_complete(&paths)?;
    } else if !setup_marker_existed {
        leamp_core::mark_setup_required(&paths)?;
    }
    ensure_project_ports(&paths)?;
    initialize_gateway_endpoint(&paths)?;
    let RestorePlan {
        restore,
        failures: restore_failures,
        pending_host_sync,
    } = prepare_restore_plan(&paths)?;
    let state = Arc::new(State {
        paths,
        config,
        running: Mutex::new(RunningState::new()),
        operations: Mutex::new(()),
        phase: std::sync::atomic::AtomicU8::new(DaemonPhase::Restoring as u8),
        db_proxies: Mutex::new(BTreeMap::new()),
        database_operations: std::sync::Mutex::new(BTreeMap::new()),
        restore_failures: std::sync::Mutex::new(restore_failures),
        pending_host_sync: std::sync::Mutex::new(pending_host_sync),
        cron_jobs: Mutex::new(BTreeMap::new()),
        cron_last_minute: Mutex::new(BTreeMap::new()),
        database_locks: Mutex::new(BTreeMap::new()),
        routes_dirty: AtomicBool::new(false),
        shutdown: watch::channel(false).0,
    });
    let boot_guard = state.operations.lock().await;
    let startup = restore_services(&state, restore, boot_guard);
    tokio::pin!(startup);
    let mut restoring = true;
    info!(endpoint = %listener.path().display(), "daemon listening");
    let mut shutdown = state.shutdown.subscribe();
    let result = loop {
        if *shutdown.borrow() {
            break Ok(());
        }
        tokio::select! {
            result = &mut startup, if restoring => {
                restoring = false;
                if let Err(error) = result {
                    // A half-restored daemon must not leave units behind while
                    // the service manager restarts it. Best effort only: the
                    // next boot re-inventories every project-owned unit.
                    let cleanup_state = Arc::clone(&state);
                    let cleanup =
                        tokio::task::spawn_blocking(move || shutdown_services(&cleanup_state))
                            .await
                            .map_err(|error| join_failed(&error))
                            .and_then(std::convert::identity);
                    if let Err(cleanup) = cleanup {
                        error!(%cleanup, "could not clean up after a failed restoration");
                    }
                    break Err(error);
                }
                tokio::spawn(cron_loop(Arc::clone(&state)));
                info!("project restoration complete");
            }
            incoming = listener.accept() => {
                match incoming {
                    Ok(stream) => {
                        let state = Arc::clone(&state);
                        tokio::spawn(async move {
                            if let Err(err) = serve(stream, state).await {
                                error!(%err, "client request failed");
                            }
                        });
                    }
                    Err(error) => {
                        error!(%error, "daemon endpoint accept failed; retrying");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
            // Do not drop restoration halfway. A shutdown that arrives while
            // projects are being restored is handled after the restore future
            // commits its observed state; mutations already queue on the phase
            // lock, so this arm cannot strand an accepted request.
            _ = shutdown.changed(), if !restoring => break Ok(()),
        }
    };
    listener.cleanup()?;
    info!("daemon stopped");
    result
}

/// Cleans transient operation files and reports persisted recovery state.
fn preflight_persisted_state(paths: &Paths) {
    if let Err(error) = leamp_core::clear_shutdown_marker(paths) {
        warn!(%error, "could not clear the clean-shutdown marker");
    }
    if let Err(error) = database::cleanup_stale_temp(paths) {
        warn!(%error, "could not clean stale LEAMP temporary files");
    }
    for warning in (Services { paths }).reconcile_service_ports() {
        warn!("{warning}");
    }
    for recovery in database::pending_database_recoveries(paths) {
        warn!(
            project = %recovery.project_name,
            operation = %recovery.operation,
            safety_snapshot = recovery.safety_snapshot.as_deref().unwrap_or("none"),
            "previous database operation needs recovery; run `leamp doctor`"
        );
    }
}

async fn restore_services(
    state: &Arc<State>,
    restore: BTreeSet<String>,
    _operations: tokio::sync::MutexGuard<'_, ()>,
) -> Result<()> {
    // The listener remains responsive to read-only probes. Mutations queue
    // behind this guard until restoration has committed its result.
    for name in restore {
        if let Err(error) = start_project_locked(state, &name, StartMode::Restore).await {
            error!(project = %name, %error, "project restore failed");
            state.record_restore_failure(&name, &error);
        }
    }
    let active = state.running.lock().await.snapshot();
    let task_state = Arc::clone(state);
    let recovery = tokio::task::spawn_blocking(move || -> leamp_core::Result<BTreeSet<String>> {
        let mut recovery = BTreeSet::new();
        for unit in backend::project_units(&task_state.paths)? {
            let belongs_to_active = active.iter().any(|name| {
                ["redis", "mailpit", "supervisor"]
                    .iter()
                    .any(|kind| unit == format!("leamp-project-{name}-{kind}"))
            });
            if !belongs_to_active {
                backend::stop(&unit)?;
            }
        }
        for project in load_projects(&task_state.paths)? {
            if !active.contains(&project.name)
                && let Err(error) = stop_project_owned_services(&project)
            {
                warn!(project = %project.name, %error, "inactive project cleanup needs recovery");
                recovery.insert(project.name);
            }
        }
        if active.is_empty() {
            shutdown_services(&task_state)?;
        } else {
            apply_services(&task_state, &active)?;
        }
        Ok(recovery)
    })
    .await
    .map_err(|error| join_failed(&error))??;
    if let Err(error) = state
        .running
        .lock()
        .await
        .mark_recovery(&state.paths, &recovery)
    {
        error!(%error, "could not persist projects needing recovery; will retry");
    }
    if let Err(error) = state.running.lock().await.force_persist(&state.paths) {
        error!(%error, "could not persist restored projects; will retry");
    }
    state.set_phase(DaemonPhase::Serving);
    Ok(())
}

async fn serve<S>(mut stream: S, state: Arc<State>) -> Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut bytes = Vec::new();
    {
        let reader = BufReader::new(&mut stream);
        reader
            .take((MAX_MESSAGE_BYTES + 1) as u64)
            .read_until(b'\n', &mut bytes)
            .await?
    };
    let mut shutdown = false;
    let response = if bytes.len() > MAX_MESSAGE_BYTES {
        Response::Error {
            code: "Protocol".into(),
            message: "request too large".into(),
        }
    } else {
        match serde_json::from_slice::<Envelope<Request>>(&bytes) {
            Ok(envelope) if envelope.version == PROTOCOL_VERSION => {
                shutdown = matches!(&envelope.payload, Request::Shutdown);
                dispatch(envelope.payload, &state).await
            }
            Ok(_) => Response::Error {
                code: "Protocol".into(),
                message: "incompatible protocol version".into(),
            },
            Err(err) => Response::Error {
                code: "Protocol".into(),
                message: err.to_string(),
            },
        }
    };
    reply(&mut stream, response, shutdown, &state.shutdown).await
}

async fn reply<S>(
    stream: &mut S,
    response: Response,
    shutdown_requested: bool,
    shutdown: &watch::Sender<bool>,
) -> Result<()>
where
    S: tokio::io::AsyncWrite + Unpin,
{
    // A failed shutdown leaves services and desired state available for a
    // retry. A successful one must finish even if the client disconnected.
    let stop = shutdown_requested && !matches!(&response, Response::Error { .. });
    let mut data = serde_json::to_vec(&Envelope {
        version: PROTOCOL_VERSION,
        payload: response,
    })?;
    data.push(b'\n');
    let written = stream.write_all(&data).await;
    if stop {
        shutdown.send_replace(true);
    }
    written?;
    Ok(())
}

async fn dispatch(request: Request, state: &Arc<State>) -> Response {
    match execute(request, state).await {
        Ok(response) => response,
        Err(error) => Response::Error {
            code: error.code().into(),
            message: error.to_string(),
        },
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "protocol dispatch keeps request handling auditable in one match"
)]
async fn execute(request: Request, state: &Arc<State>) -> leamp_core::Result<Response> {
    match request {
        Request::Status => {
            let projects = load_projects(&state.paths)?;
            let gateway_running = is_active("leamp-gateway");
            let gateway_endpoint = load_gateway_endpoint(&state.paths);
            let running = state.running.lock().await;
            let phase = state.phase();
            Ok(Response::Status(Status {
                daemon_running: true,
                // Derived from the phase so the two wire fields can never
                // disagree while restoration or shutdown is in flight.
                ready: phase == DaemonPhase::Serving,
                phase: Some(phase),
                gateway_running,
                gateway_bind_address: gateway_endpoint.map(|endpoint| endpoint.bind_address),
                gateway_https_port: gateway_endpoint.map(|endpoint| endpoint.https_port),
                project_count: projects.len(),
                active_projects: running.count(),
                projects_needing_recovery: running.recovery_snapshot().into_iter().collect(),
                restore_failures: state
                    .restore_failures
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone(),
            }))
        }
        Request::Shutdown => {
            let _operations = state.begin_operation().await?;
            if state.has_database_operations() {
                return Err(LeampError::Service(
                    "a database operation is in progress; wait for it to finish before shutting down"
                        .into(),
                ));
            }
            state.set_phase(DaemonPhase::Stopping);
            cancel_all_cron(state).await;
            let proxies = std::mem::take(&mut *state.db_proxies.lock().await);
            for (_, proxy) in proxies {
                proxy.stop().await;
            }
            let result = {
                let state = Arc::clone(state);
                tokio::task::spawn_blocking(move || shutdown_services(&state))
                    .await
                    .map_err(|error| join_failed(&error))
                    .and_then(std::convert::identity)
            };
            match result {
                Ok(()) => {
                    let mut running = state.running.lock().await;
                    // One immediate retry closes the window where a crash could
                    // restore projects the user just stopped; the maintenance
                    // loop keeps retrying afterwards.
                    if running.commit(&state.paths, BTreeSet::new()).is_err()
                        && let Err(retry) = running.reconcile(&state.paths)
                    {
                        state.set_phase(DaemonPhase::Serving);
                        return Err(LeampError::Service(format!(
                            "LEAMP stopped its services but could not save the stopped state: {retry}; it will keep retrying"
                        )));
                    }
                    drop(running);
                    if let Err(error) = leamp_core::mark_shutdown_clean(&state.paths) {
                        state.set_phase(DaemonPhase::Serving);
                        return Err(LeampError::Service(format!(
                            "LEAMP stopped its services but could not record the clean shutdown marker: {error}; run `leamp shutdown` again before purging data"
                        )));
                    }
                    state.set_phase(DaemonPhase::Stopped);
                    Ok(Response::Message(leamp_core::copy::LEAMP_STOPPED.into()))
                }
                Err(error) => {
                    let active = state.running.lock().await.snapshot();
                    require_recovery(state, &active).await;
                    state.set_phase(DaemonPhase::Serving);
                    error!(%error, "shutdown left services running; desired state was preserved");
                    Err(error)
                }
            }
        }
        Request::ProjectList => {
            let running = state.running.lock().await;
            let pending = state
                .pending_host_sync
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let gateway_endpoint = active_gateway_endpoint(&state.paths);
            Ok(Response::Projects(
                load_projects(&state.paths)?
                    .into_iter()
                    .map(|project| {
                        let active = running.contains(&project.name);
                        let recovery_needed = running.needs_recovery(&project.name);
                        let restart_pending = pending.contains_key(&project.name);
                        let mail_web_url = mail_web_url(&state.paths, &project);
                        ProjectStatus {
                            public_url: gateway_endpoint
                                .map(|endpoint| gateway_url(&project.hostname, endpoint)),
                            project,
                            running: active,
                            recovery_needed,
                            restart_pending,
                            mail_web_url,
                        }
                    })
                    .collect(),
            ))
        }
        Request::ProjectGet { name } => {
            let project = find_project(&state.paths, &name)?;
            let (running, recovery_needed) = {
                let running = state.running.lock().await;
                (running.contains(&name), running.needs_recovery(&name))
            };
            let restart_pending = state.is_pending_host_sync(&name);
            let mail_web_url = mail_web_url(&state.paths, &project);
            Ok(Response::Project(ProjectStatus {
                public_url: active_gateway_endpoint(&state.paths)
                    .map(|endpoint| gateway_url(&project.hostname, endpoint)),
                project,
                running,
                recovery_needed,
                restart_pending,
                mail_web_url,
            }))
        }
        Request::ProjectAdd(input) => {
            let _operations = state.begin_operation().await?;
            let mut project = Project::from_new(input, &state.config)?;
            for owned in [
                &state.paths.config,
                &state.paths.data,
                &state.paths.state,
                &state.paths.runtime,
            ] {
                if project.path.starts_with(owned.canonicalize()?) {
                    return Err(LeampError::Config(
                        "source folders must be outside LEAMP-owned directories".into(),
                    ));
                }
            }
            let projects = load_projects(&state.paths)?;
            if projects.iter().any(|p| p.name == project.name) {
                return Err(LeampError::Config(format!(
                    "project name already exists: {}",
                    project.name
                )));
            }
            if let Some(domain) = conflicting_domain(&projects, &project, None) {
                return Err(LeampError::DomainConflict(domain));
            }
            assign_project_ports(&projects, &mut project)?;
            save_project(&state.paths, &project)?;
            // The project file is committed. Route material is derived from
            // it, so a refresh failure must not turn the add into an error.
            let routes_ready = sync_gateway_routes(state).await;
            Ok(Response::Project(ProjectStatus {
                public_url: routes_ready
                    .then(|| active_gateway_endpoint(&state.paths))
                    .flatten()
                    .map(|endpoint| gateway_url(&project.hostname, endpoint)),
                project,
                running: false,
                recovery_needed: false,
                restart_pending: false,
                mail_web_url: None,
            }))
        }
        Request::ProjectUpdate { name, input } => {
            update_project_request(state, name, input, None).await
        }
        Request::ProjectUpdateIfCurrent {
            name,
            input,
            expected,
        } => update_project_request(state, name, input, Some(*expected)).await,
        Request::ProjectRemove { name } => {
            let database_lock = database::lock_project(state, &name).await;
            let _database_guard = database_lock.lock().await;
            let _operations = state.begin_operation().await?;
            let project = find_project(&state.paths, &name)?;
            let was_running = state.running.lock().await.contains(&name);
            // Stop first so an active project never keeps serving with a
            // configuration that no longer exists.
            stop_project_locked(state, &name).await?;
            let services = Services {
                paths: &state.paths,
            };
            if let Err(error) = services.retire_project_service_ports(&project) {
                warn!(project = %name, %error, "could not release project service ports");
            }
            database::clear_database_recovery(&state.paths, project.id);
            state.clear_restore_failure(&name);
            state.clear_pending_host_sync(&name);
            fs::remove_file(state.paths.project_file(project.id))?;
            state.database_locks.lock().await.remove(&name);
            state
                .cron_last_minute
                .lock()
                .await
                .retain(|(project, _), _| project != &name);
            cleanup_project_runtime(&state.paths, &project);
            // The removal is committed. A route failure only leaves derived
            // state stale; maintenance retries it.
            sync_gateway_routes(state).await;
            Ok(Response::Message(leamp_core::copy::project_removed(
                &name,
                was_running,
            )))
        }
        Request::ProjectStart { name } => {
            let database_lock = database::lock_project(state, &name).await;
            let _database_guard = database_lock.lock().await;
            start_project(state, &name).await?;
            running_message(state, &name)
        }
        Request::ProjectRestart { name } => {
            let database_lock = database::lock_project(state, &name).await;
            let _database_guard = database_lock.lock().await;
            restart_project(state, &name).await?;
            running_message(state, &name)
        }
        Request::ProjectStop { name } => {
            let _ = find_project(&state.paths, &name)?;
            let database_lock = database::lock_project(state, &name).await;
            let _database_guard = database_lock.lock().await;
            stop_project(state, &name).await?;
            Ok(Response::Message(format!("{name} is stopped")))
        }
        Request::ProjectEnvironment { name } => {
            state.begin_read()?;
            let project = find_project(&state.paths, &name)?;
            let services = Services {
                paths: &state.paths,
            };
            Ok(Response::Environment(services.environment(&project)?))
        }
        Request::XdebugStatus { project } => {
            state.begin_read()?;
            let project = find_project(&state.paths, &project)?;
            let running = state.running.lock().await.contains(&project.name);
            Ok(Response::Xdebug(Box::new(xdebug_state(
                state, &project, running,
            ))))
        }
        Request::XdebugSet { project, action } => {
            let database_lock = database::lock_project(state, &project).await;
            let _database_guard = database_lock.lock().await;
            let _operations = state.begin_operation().await?;
            let existing = find_project(&state.paths, &project)?;
            let enabled = action.apply(existing.xdebug.enabled);
            if enabled == existing.xdebug.enabled {
                let running = state.running.lock().await.contains(&project);
                return Ok(Response::Xdebug(Box::new(xdebug_state(
                    state, &existing, running,
                ))));
            }
            let input = leamp_core::update_input(
                &existing,
                leamp_core::UpdateOptions {
                    xdebug: Some(enabled),
                    ..Default::default()
                },
            )?;
            let response = update_project_locked(state, &project, input, Some(existing)).await?;
            let Response::Project(status) = response else {
                return Err(LeampError::Protocol(
                    "unexpected project update response".into(),
                ));
            };
            Ok(Response::Xdebug(Box::new(xdebug_state(
                state,
                &status.project,
                status.running,
            ))))
        }
        Request::CmsConnectionPreview { project } => {
            state.begin_read()?;
            let project = find_project(&state.paths, &project)?;
            Ok(Response::CmsConnection(Box::new(leamp_core::cms::inspect(
                &state.paths,
                &project,
            )?)))
        }
        Request::CmsConnectionApply { project, confirm } => {
            require_cms_confirmation(confirm)?;
            let _operations = state.begin_operation().await?;
            let project = find_project(&state.paths, &project)?;
            Ok(Response::CmsConnection(Box::new(leamp_core::cms::apply(
                &state.paths,
                &project,
            )?)))
        }
        Request::CmsConnectionRemove { project, confirm } => {
            require_cms_confirmation(confirm)?;
            let _operations = state.begin_operation().await?;
            let project = find_project(&state.paths, &project)?;
            Ok(Response::CmsConnection(Box::new(leamp_core::cms::remove(
                &state.paths,
                &project,
            )?)))
        }
        Request::CmsConnectionRollback { project, confirm } => {
            require_cms_confirmation(confirm)?;
            let _operations = state.begin_operation().await?;
            let project = find_project(&state.paths, &project)?;
            Ok(Response::CmsConnection(Box::new(
                leamp_core::cms::rollback(&state.paths, &project)?,
            )))
        }
        request @ (Request::DatabaseSnapshotCreate { .. }
        | Request::DatabaseSnapshotList { .. }
        | Request::DatabaseSnapshotRestore { .. }
        | Request::DatabaseSnapshotDelete { .. }
        | Request::DatabaseSnapshotCleanup { .. }
        | Request::DatabaseExport { .. }
        | Request::DatabaseImport { .. }) => database::execute(request, state).await,
        Request::RuntimeList => Ok(Response::Diagnostics(runtime_diagnostics())),
        Request::ResolveExecution { name } => {
            let _operations = state.begin_resolution().await?;
            let project = find_project(&state.paths, &name)?;
            execution_spec(state, &project)
        }
        Request::ResolveExecutionAt { path } => {
            let _operations = state.begin_resolution().await?;
            let projects = load_projects(&state.paths)?;
            let project = leamp_core::project_containing(&projects, &path).ok_or_else(|| {
                LeampError::ProjectNotFound(format!("no LEAMP project contains {}", path.display()))
            })?;
            execution_spec(state, project)
        }
        Request::CaStatus => Ok(Response::Ca(ca_status(&state.paths)?)),
        Request::Doctor => Ok(Response::Diagnostics(doctor(state))),
    }
}

async fn update_project_request(
    state: &Arc<State>,
    name: String,
    input: NewProject,
    expected: Option<Project>,
) -> leamp_core::Result<Response> {
    // A long dump or restore must finish before its database
    // configuration can be replaced or its project removed.
    let database_lock = database::lock_project(state, &name).await;
    let _database_guard = database_lock.lock().await;
    let _operations = state.begin_operation().await?;
    update_project_locked(state, &name, input, expected).await
}

/// Applies a project configuration replacement while the caller holds the
/// database and mutation locks.
async fn update_project_locked(
    state: &Arc<State>,
    name: &str,
    input: NewProject,
    expected: Option<Project>,
) -> leamp_core::Result<Response> {
    let existing = find_project(&state.paths, name)?;
    if expected
        .as_ref()
        .is_some_and(|expected| expected != &existing)
    {
        return Err(LeampError::Config(
            "The project changed while you were editing it. Reload its settings and try again."
                .into(),
        ));
    }
    let mut updated = Project::from_update(&existing, input, &state.config)?;
    let projects = load_projects(&state.paths)?;
    if let Some(domain) = conflicting_domain(&projects, &updated, Some(existing.id)) {
        return Err(LeampError::DomainConflict(domain));
    }
    let mut used: BTreeSet<u16> = projects
        .iter()
        .filter(|project| project.id != existing.id)
        .flat_map(|project| [project.web_port, project.database_port])
        .flatten()
        .collect();
    resolve_project_ports(&mut updated, &mut used, PortCheck::Persisted)?;
    let services = Services {
        paths: &state.paths,
    };
    services.check_project(&updated)?;
    let (was_running, requires_stop) = {
        let running = state.running.lock().await;
        (running.contains(name), running.requires_stop(name))
    };
    if requires_stop {
        stop_project_locked(state, name).await?;
    }
    if let Err(error) = save_project(&state.paths, &updated) {
        if was_running {
            let recovery = start_project_locked(state, name, StartMode::Start).await;
            return Err(combine_rollback(error, recovery));
        }
        return Err(error);
    }
    let running = was_running
        && match start_project_locked(state, name, StartMode::Start).await {
            Ok(()) => true,
            Err(LeampError::HostMapping(error)) => {
                // The updated configuration is valid but cannot start until
                // the new domains are synchronized in the hosts file. Keep
                // the saved configuration and leave the project cleanly
                // stopped so the caller can sync hosts and restart it.
                if !state.running.lock().await.needs_recovery(name) {
                    state.record_pending_host_sync(name, &error);
                    sync_gateway_routes(state).await;
                }
                false
            }
            Err(error) => {
                let mut message =
                    format!("could not start {name} with the updated settings: {error}");
                match save_project(&state.paths, &existing) {
                    Err(restore) => {
                        message.push_str("; the previous settings could not be restored: ");
                        message.push_str(&restore.to_string());
                    }
                    Ok(()) => match start_project_locked(state, name, StartMode::Start).await {
                        Ok(()) => message
                            .push_str("; the previous settings and running project were restored"),
                        Err(recovery) => {
                            message.push_str("; the previous settings were restored but the project could not be restarted: ");
                            message.push_str(&recovery.to_string());
                        }
                    },
                }
                return Err(LeampError::Service(message));
            }
        };
    if let Err(error) = services.clear_disabled_service_ports(&updated) {
        warn!(%error, project = %name, "could not clear disabled service ports");
    }
    remap_cron_history(
        &mut *state.cron_last_minute.lock().await,
        &existing,
        &updated,
    );
    let recovery_needed = state.running.lock().await.needs_recovery(name);
    let restart_pending = state.is_pending_host_sync(name);
    Ok(Response::Project(ProjectStatus {
        public_url: active_gateway_endpoint(&state.paths)
            .map(|endpoint| gateway_url(&updated.hostname, endpoint)),
        mail_web_url: mail_web_url(&state.paths, &updated),
        project: updated,
        running,
        recovery_needed,
        restart_pending,
    }))
}

fn require_cms_confirmation(confirm: bool) -> leamp_core::Result<()> {
    if confirm {
        Ok(())
    } else {
        Err(LeampError::Config(
            "Confirmation is required to change the CMS configuration.".into(),
        ))
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one function builds the complete Xdebug status and diagnostics report"
)]
fn xdebug_state(state: &State, project: &Project, running: bool) -> leamp_core::XdebugState {
    let configured_mode = project
        .environment
        .get("XDEBUG_MODE")
        .map(|value| value.trim().to_owned());
    let setting_mode = if project.xdebug.enabled {
        "debug,develop"
    } else {
        "off"
    };
    let effective_mode = configured_mode
        .clone()
        .unwrap_or_else(|| setting_mode.to_owned());
    let effective_enabled = effective_mode
        .split(',')
        .any(|part| !part.trim().is_empty() && !part.trim().eq_ignore_ascii_case("off"));
    let mut start_with_request = "trigger".to_owned();
    let mut client_host = "127.0.0.1".to_owned();
    let mut client_port = 9003_u16;
    if let Some(config) = project.environment.get("XDEBUG_CONFIG") {
        for token in config.split_whitespace() {
            let Some((key, value)) = token.split_once('=') else {
                continue;
            };
            match key {
                "client_host" => value.clone_into(&mut client_host),
                "client_port" => {
                    if let Ok(port) = value.parse::<u16>() {
                        client_port = port;
                    }
                }
                "start_with_request" => value.clone_into(&mut start_with_request),
                _ => {}
            }
        }
    }
    let output_dir = state.paths.state.join("logs/xdebug").join(&project.name);
    let services = Services {
        paths: &state.paths,
    };
    let extension_available = xdebug_extension_available(&services, &project.php);
    let mut diagnostics = Vec::new();
    if extension_available {
        diagnostics.push(Diagnostic {
            level: "OK".into(),
            check: "Xdebug extension".into(),
            detail: format!("PHP {} can load Xdebug", project.php),
            fix: None,
        });
    } else {
        diagnostics.push(Diagnostic {
            level: "ERROR".into(),
            check: "Xdebug extension".into(),
            detail: format!("PHP {} cannot load Xdebug", project.php),
            fix: Some(
                "Use a LEAMP bundled runtime or enable Xdebug in the PHP installation".into(),
            ),
        });
    }
    if let Some(override_mode) = &configured_mode {
        if override_mode == setting_mode {
            diagnostics.push(Diagnostic {
                level: "OK".into(),
                check: "Xdebug mode".into(),
                detail: format!("Effective mode is {effective_mode}"),
                fix: None,
            });
        } else {
            diagnostics.push(Diagnostic {
                level: "WARNING".into(),
                check: "Xdebug mode".into(),
                detail: format!(
                    "Project environment sets XDEBUG_MODE={override_mode}, overriding the project switch"
                ),
                fix: Some(
                    "Remove XDEBUG_MODE from the project environment or align it with the Xdebug switch"
                        .into(),
                ),
            });
        }
    } else {
        diagnostics.push(Diagnostic {
            level: "OK".into(),
            check: "Xdebug mode".into(),
            detail: if effective_enabled {
                format!("Enabled with mode {effective_mode}")
            } else {
                "Disabled (mode off)".into()
            },
            fix: None,
        });
    }
    if effective_enabled {
        let address = format!("{client_host}:{client_port}");
        let reachable = address.parse().is_ok_and(|socket| {
            std::net::TcpStream::connect_timeout(&socket, Duration::from_millis(150)).is_ok()
        });
        if reachable {
            diagnostics.push(Diagnostic {
                level: "OK".into(),
                check: "Debug listener".into(),
                detail: format!("IDE listener reachable at {address}"),
                fix: None,
            });
        } else {
            diagnostics.push(Diagnostic {
                level: "WARNING".into(),
                check: "Debug listener".into(),
                detail: format!("No listener is accepting connections on {address}"),
                fix: Some("Start the IDE debug listener before triggering a debug session".into()),
            });
        }
    } else {
        diagnostics.push(Diagnostic {
            level: "OK".into(),
            check: "Debug listener".into(),
            detail: "Not used while Xdebug mode is off".into(),
            fix: None,
        });
    }
    diagnostics.push(Diagnostic {
        level: "OK".into(),
        check: "Xdebug output".into(),
        detail: if output_dir.is_dir() {
            format!("Traces and profiles: {}", output_dir.display())
        } else {
            format!(
                "{} will be created when the project starts",
                output_dir.display()
            )
        },
        fix: None,
    });
    if !running {
        diagnostics.push(Diagnostic {
            level: "OK".into(),
            check: "Project state".into(),
            detail: "Project is stopped; Xdebug settings apply on next start".into(),
            fix: None,
        });
    }
    leamp_core::XdebugState {
        project: project.name.clone(),
        enabled: project.xdebug.enabled,
        effective_enabled,
        effective_mode,
        extension_available,
        start_with_request,
        client_host,
        client_port,
        output_dir,
        running,
        diagnostics,
    }
}

fn xdebug_extension_available(services: &Services<'_>, version: &str) -> bool {
    let runtime = RuntimeLayout::discover();
    let bundled = runtime
        .root()
        .join("php")
        .join(version)
        .join("lib/extensions");
    if bundled.join("xdebug.so").is_file() || bundled.join("xdebug.dll").is_file() {
        return true;
    }
    let Ok((php, _)) = services.php_binaries(version) else {
        return false;
    };
    let mut command = std::process::Command::new(php);
    command.env("LD_LIBRARY_PATH", runtime.library_path());
    for (key, value) in runtime.imagemagick_environment() {
        command.env(key, value);
    }
    if let Some(ini) = services.php_ini(version) {
        command.arg("-n").arg("-c").arg(ini);
    }
    command.arg("-m");
    command.output().is_ok_and(|output| {
        output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line.trim().eq_ignore_ascii_case("xdebug"))
    })
}

fn ca_status(paths: &Paths) -> leamp_core::Result<CaStatus> {
    let ca = CaPaths::new(paths);
    let exists = ca.cert.is_file() && ca.key.is_file();
    let valid = ca.ca_pair_state().unwrap_or(Some(false));
    let system_trusted =
        valid == Some(true) && leamp_core::platform::TrustStore::detect()?.trusted(&ca.cert);
    let browser_trusted = valid == Some(true) && leamp_core::platform::browser_ca_trusted(&ca.cert);
    Ok(CaStatus {
        exists,
        trusted: system_trusted && browser_trusted,
        system_trusted,
        browser_trusted,
        valid,
        certificate: ca.cert,
    })
}

fn running_message(state: &State, name: &str) -> leamp_core::Result<Response> {
    let project = find_project(&state.paths, name)?;
    let direct = project.web_port.map_or_else(
        || "an unknown direct port".to_owned(),
        |port| format!("http://127.0.0.1:{port}"),
    );
    Ok(Response::Message(
        if let Some(endpoint) = active_gateway_endpoint(&state.paths) {
            format!(
                "{name} is running at {direct} and {}",
                gateway_url(&project.hostname, endpoint)
            )
        } else {
            format!("{name} is running at {direct}")
        },
    ))
}

#[cfg(unix)]
fn install_shim(link: &std::path::Path, target: &std::path::Path) -> leamp_core::Result<()> {
    use std::os::unix::fs::symlink;
    let temp = link.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    symlink(target, &temp)?;
    if let Err(error) = fs::rename(&temp, link) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(windows)]
fn install_shim(link: &std::path::Path, target: &std::path::Path) -> leamp_core::Result<()> {
    let script = format!("@echo off\r\n\"{}\" %*\r\n", target.display());
    atomic_write(&link.with_extension("cmd"), script.as_bytes(), 0)
}

async fn start_project(state: &Arc<State>, name: &str) -> leamp_core::Result<()> {
    let _operations = state.begin_operation().await?;
    start_project_locked(state, name, StartMode::Start).await
}

async fn restart_project(state: &Arc<State>, name: &str) -> leamp_core::Result<()> {
    let _operations = state.begin_operation().await?;
    cancel_project_cron(state, name).await;
    // A restart of a running project is an explicit stop followed by a start.
    // The stop releases every project-owned unit and rewrites shared
    // configuration, and the subsequent start re-runs the port guard against
    // the now-empty running set. Recovery projects stay refused until their
    // own cleanup stop, because they are not marked running.
    if state.running.lock().await.contains(name) {
        stop_project_locked(state, name).await?;
    }
    start_project_locked(state, name, StartMode::Start).await
}

/// Starts one project while the caller holds the `operations` lock.
///
/// The fast path returns early when the project is already recorded as
/// running and every owned unit is active; it deliberately skips the HTTP
/// health check, so `Start` on a broken-but-running app is a no-op and a
/// `Restart` is required to re-validate it.
async fn start_project_locked(
    state: &Arc<State>,
    name: &str,
    mode: StartMode,
) -> leamp_core::Result<()> {
    let project = find_project(&state.paths, name)?;
    if !project.enabled {
        return Err(LeampError::Config("project is disabled".into()));
    }
    let recovery = state.running.lock().await.needs_recovery(name);
    if recovery && mode != StartMode::Restore {
        return Err(LeampError::Service(format!(
            "{name} needs cleanup after a failed stop; stop it before starting it again"
        )));
    }
    let old = state.running.lock().await.snapshot();
    let proxy_ready = services::database_service_port(project.database).is_none()
        || state
            .db_proxies
            .lock()
            .await
            .get(name)
            .is_some_and(DbProxy::is_running);
    if old.contains(name) && proxy_ready && Services::project_is_active(&project) {
        state.clear_restore_failure(name);
        state.clear_pending_host_sync(name);
        return Ok(());
    }
    let mut next = old.clone();
    next.insert(name.to_owned());
    let fresh = !old.contains(name);
    if fresh
        && !recovery
        && mode != StartMode::Restore
        && let Some(port) = project.web_port
        && !port_available(port)
    {
        return Err(LeampError::Config(format!(
            "web port {port} for {name} is already in use"
        )));
    }
    let needs_proxy = !state
        .db_proxies
        .lock()
        .await
        .get(name)
        .is_some_and(DbProxy::is_running);
    if needs_proxy {
        stop_db_proxy(state, name).await;
        if let Err(error) = start_db_proxy(state, &project).await {
            return Err(combine_rollback(
                error,
                rollback_start(state, &project, name, &old, fresh).await,
            ));
        }
    }
    let setup = {
        let state = Arc::clone(state);
        let project = project.clone();
        let next = next.clone();
        tokio::task::spawn_blocking(move || setup_project_services(&state, &project, &next))
            .await
            .map_err(|error| join_failed(&error))
    };
    let setup = match setup {
        Ok(result) => result,
        Err(error) => {
            return Err(combine_rollback(
                error,
                rollback_start(state, &project, name, &old, fresh).await,
            ));
        }
    };
    if let Err(error) = setup {
        return Err(combine_rollback(
            error,
            rollback_start(state, &project, name, &old, fresh).await,
        ));
    }
    if let Err(error) = health_check(&project).await {
        return Err(combine_rollback(
            error,
            rollback_start(state, &project, name, &old, fresh).await,
        ));
    }
    if let Err(error) = persist_running(&state.paths, &next) {
        return Err(combine_rollback(
            error,
            rollback_start(state, &project, name, &old, fresh).await,
        ));
    }
    state.running.lock().await.set_committed_after_write(next);
    state.clear_restore_failure(name);
    state.clear_pending_host_sync(name);
    Ok(())
}

fn setup_project_services(
    state: &State,
    project: &Project,
    next: &BTreeSet<String>,
) -> leamp_core::Result<()> {
    let services = Services {
        paths: &state.paths,
    };
    services.check_project(project)?;
    let domains: Vec<String> = project.domains().map(str::to_owned).collect();
    CaPaths::new(&state.paths).ensure_leaf_for_domains(&project.hostname, &domains)?;
    let gateway_address = load_gateway_endpoint(&state.paths)
        .map_or(Ipv4Addr::LOCALHOST, |endpoint| endpoint.bind_address);
    if let Some(domain) = domains
        .iter()
        .find(|domain| !hosts_has_domain(domain, gateway_address))
    {
        return Err(LeampError::HostMapping(format!(
            "{domain} must map to {gateway_address} in the managed /etc/hosts block; run `leamp hosts sync` and start the project again"
        )));
    }
    services.ensure_database(project)?;
    if project.cache == leamp_core::Cache::Redis {
        services.start_redis(project)?;
    }
    if project.mail {
        services.start_mailpit(project)?;
    }
    apply_services(state, next)?;
    services.start_supervisor(project)?;
    Ok(())
}

async fn rollback_start(
    state: &Arc<State>,
    project: &Project,
    name: &str,
    old: &BTreeSet<String>,
    fresh: bool,
) -> leamp_core::Result<()> {
    if fresh {
        stop_db_proxy(state, name).await;
    }
    let task_state = Arc::clone(state);
    let project = project.clone();
    let mut affected = old.clone();
    affected.insert(name.to_owned());
    let task_name = name.to_owned();
    let old = old.clone();
    let rollback = tokio::task::spawn_blocking(move || {
        rollback_start_services(&task_state, &project, &task_name, &old, fresh)
    })
    .await
    .map_err(|error| join_failed(&error))
    .and_then(std::convert::identity);
    apply_rollback_state(state, name, &affected, fresh, rollback).await
}

/// Applies the state transition for a completed start-rollback attempt.
///
/// A failed rollback keeps every affected project in `RecoveryNeeded`; a clean
/// fresh rollback forgets the project; a clean rollback of a previously
/// Running project marks only that project for recovery because its services
/// were repaired partially.
async fn apply_rollback_state(
    state: &Arc<State>,
    name: &str,
    affected: &BTreeSet<String>,
    fresh: bool,
    rollback: leamp_core::Result<()>,
) -> leamp_core::Result<()> {
    if rollback.is_err() {
        require_recovery(state, affected).await;
    } else if fresh {
        state.running.lock().await.forget(name);
    } else {
        require_recovery(state, &BTreeSet::from([name.to_owned()])).await;
    }
    rollback
}

/// Marks projects that need a cleanup stop before they can start again.
///
/// The set is intentionally coarse: a failed rewrite may have restarted PHP
/// or a shared web server, so every project sharing those services loses its
/// known-good running state. Narrowing it would need per-service dependency
/// tracking and many more edge cases.
async fn require_recovery(state: &Arc<State>, names: &BTreeSet<String>) {
    for name in names {
        cancel_project_cron(state, name).await;
        stop_db_proxy(state, name).await;
    }
    if let Err(error) = state
        .running
        .lock()
        .await
        .mark_recovery(&state.paths, names)
    {
        error!(%error, "could not persist projects needing recovery; will retry");
    }
}

fn rollback_start_services(
    state: &State,
    project: &Project,
    _name: &str,
    old: &BTreeSet<String>,
    fresh: bool,
) -> leamp_core::Result<()> {
    let mut failures = Vec::new();
    record(
        &mut failures,
        "restore previous web configuration",
        apply_services(state, old),
    );
    if fresh {
        if project.cache == leamp_core::Cache::Redis {
            record(&mut failures, "stop Redis", Services::stop_redis(project));
        }
        if project.mail {
            record(
                &mut failures,
                "stop Mailpit",
                Services::stop_mailpit(project),
            );
        }
        record(
            &mut failures,
            "stop worker",
            Services::stop_supervisor(project),
        );
    }
    if !active_uses_database(state, old, leamp_core::Database::Mariadb) {
        record(
            &mut failures,
            "stop MariaDB",
            services::stop_database_engine(leamp_core::Database::Mariadb),
        );
    }
    if !active_uses_database(state, old, leamp_core::Database::Mysql) {
        record(
            &mut failures,
            "stop MySQL",
            services::stop_database_engine(leamp_core::Database::Mysql),
        );
    }
    if !active_uses_database(state, old, leamp_core::Database::Postgres) {
        record(
            &mut failures,
            "stop PostgreSQL",
            services::stop_database_engine(leamp_core::Database::Postgres),
        );
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(LeampError::Service(failures.join("; ")))
    }
}

fn combine_rollback(primary: LeampError, rollback: leamp_core::Result<()>) -> LeampError {
    match rollback {
        Ok(()) => primary,
        Err(rollback) => {
            LeampError::Service(format!("{primary}; rollback also failed: {rollback}"))
        }
    }
}

fn record(failures: &mut Vec<String>, label: &str, result: leamp_core::Result<()>) {
    if let Err(error) = result {
        failures.push(format!("{label}: {error}"));
    }
}

fn join_failed(error: &tokio::task::JoinError) -> LeampError {
    LeampError::Service(format!("background task failed: {error}"))
}

async fn stop_project(state: &Arc<State>, name: &str) -> leamp_core::Result<()> {
    let _operations = state.begin_operation().await?;
    stop_project_locked(state, name).await
}

async fn stop_project_locked(state: &Arc<State>, name: &str) -> leamp_core::Result<()> {
    let project = find_project(&state.paths, name)?;
    cancel_project_cron(state, name).await;
    let mut active = state.running.lock().await.snapshot();
    let was_running = active.remove(name);
    let recovery = state.running.lock().await.needs_recovery(name);
    if !was_running && !recovery {
        let project_owned = project.clone();
        let stopped =
            tokio::task::spawn_blocking(move || stop_project_owned_services(&project_owned))
                .await
                .map_err(|error| join_failed(&error))
                .and_then(std::convert::identity);
        stop_db_proxy(state, name).await;
        if stopped.is_err() {
            require_recovery(state, &BTreeSet::from([name.to_owned()])).await;
        } else {
            state.clear_restore_failure(name);
            state.clear_pending_host_sync(name);
        }
        return stopped;
    }
    let state_owned = Arc::clone(state);
    let project_owned = project.clone();
    let active_owned = active.clone();
    let stopped = tokio::task::spawn_blocking(move || {
        stop_project_services(&state_owned, &project_owned, &active_owned)
    })
    .await
    .map_err(|error| join_failed(&error))
    .and_then(std::convert::identity);
    if let Err(error) = stopped {
        // The failed rewrite may already have restarted PHP or a shared web
        // server. Its other projects cannot retain a known-good running state.
        let mut affected = active;
        affected.insert(name.to_owned());
        require_recovery(state, &affected).await;
        error!(project = %name, %error, "project stop failed; recovery is required");
        return Err(error);
    }
    stop_db_proxy(state, name).await;
    let mut running = state.running.lock().await;
    running.forget(name);
    // One immediate retry closes the window where a crash could restore a
    // project the user just stopped; the maintenance loop keeps retrying.
    if running.commit(&state.paths, active).is_err()
        && let Err(retry) = running.reconcile(&state.paths)
    {
        error!(project = %name, %retry, "could not persist stopped project; will retry");
        return Err(LeampError::Service(format!(
            "{name} is stopped, but LEAMP could not save that state: {retry}. It will retry automatically."
        )));
    }
    state.clear_restore_failure(name);
    state.clear_pending_host_sync(name);
    Ok(())
}

async fn start_db_proxy(state: &Arc<State>, project: &Project) -> leamp_core::Result<()> {
    let Some(target) = services::database_service_port(project.database) else {
        return Ok(());
    };
    let listen = project
        .database_port
        .ok_or_else(|| LeampError::Config(format!("{} has no database port", project.name)))?;
    let proxy = DbProxy::start(listen, target).await.map_err(|error| {
        LeampError::Service(format!(
            "cannot bind database port {listen} for {}: {error}",
            project.name
        ))
    })?;
    state
        .db_proxies
        .lock()
        .await
        .insert(project.name.clone(), proxy);
    Ok(())
}

async fn stop_db_proxy(state: &Arc<State>, name: &str) {
    let proxy = state.db_proxies.lock().await.remove(name);
    if let Some(proxy) = proxy {
        proxy.stop().await;
    }
}

fn stop_project_services(
    state: &State,
    project: &Project,
    active: &BTreeSet<String>,
) -> leamp_core::Result<()> {
    let mut failures = Vec::new();
    record(
        &mut failures,
        "stop project-owned services",
        stop_project_owned_services(project),
    );
    record(
        &mut failures,
        "rewrite web configuration",
        apply_services(state, active),
    );
    if !failures.is_empty() {
        return Err(LeampError::Service(format!(
            "project stop completed with errors: {}",
            failures.join("; ")
        )));
    }
    if !active_uses_database(state, active, leamp_core::Database::Mariadb)
        && let Err(error) = services::stop_database_engine(leamp_core::Database::Mariadb)
    {
        warn!(%error, "could not stop the shared MariaDB service");
    }
    if !active_uses_database(state, active, leamp_core::Database::Mysql)
        && let Err(error) = services::stop_database_engine(leamp_core::Database::Mysql)
    {
        warn!(%error, "could not stop the shared MySQL service");
    }
    if !active_uses_database(state, active, leamp_core::Database::Postgres)
        && let Err(error) = services::stop_database_engine(leamp_core::Database::Postgres)
    {
        warn!(%error, "could not stop the shared PostgreSQL service");
    }
    Ok(())
}

fn stop_project_owned_services(project: &Project) -> leamp_core::Result<()> {
    let mut failures = Vec::new();
    record(
        &mut failures,
        "stop worker",
        Services::stop_supervisor(project),
    );
    if project.cache == leamp_core::Cache::Redis {
        record(&mut failures, "stop Redis", Services::stop_redis(project));
    }
    if project.mail {
        record(
            &mut failures,
            "stop Mailpit",
            Services::stop_mailpit(project),
        );
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(LeampError::Service(failures.join("; ")))
    }
}

/// Removes project-scoped runtime artifacts after its configuration is gone.
///
/// Source files and database data are intentionally retained. Every path here
/// is owned by `LEAMP` and can be regenerated on the next start.
fn cleanup_project_runtime(paths: &Paths, project: &Project) {
    let services = paths.runtime.join("services");
    for directory in [
        services.join("shims").join(&project.name),
        services.join(format!("redis-{}", project.name)),
        services.join(format!("mailpit-{}", project.name)),
        paths.state.join("logs/xdebug").join(&project.name),
    ] {
        remove_project_path(&directory, true);
    }
    for unit in [
        services::supervisor_unit(project),
        services::redis_unit(project),
        services::mailpit_unit(project),
    ] {
        remove_project_path(&services.join(format!("{unit}.pid")), false);
    }
    for file in [
        paths
            .config
            .join("generated/redis")
            .join(format!("{}.conf", project.name)),
        paths
            .state
            .join("logs")
            .join(format!("{}-cron.log", project.name)),
        paths
            .state
            .join("logs")
            .join(format!("{}-redis.log", project.name)),
        paths
            .state
            .join("logs")
            .join(format!("leamp-project-{}-supervisor.log", project.name)),
        paths
            .state
            .join("logs")
            .join(format!("leamp-project-{}-redis.log", project.name)),
        paths
            .state
            .join("logs")
            .join(format!("leamp-project-{}-mailpit.log", project.name)),
    ] {
        remove_project_path(&file, false);
    }
}

fn remove_project_path(path: &std::path::Path, directory: bool) {
    let result = if directory {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match result {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => warn!(
            path = %path.display(),
            %error,
            "could not clean project runtime artifact"
        ),
    }
}

fn load_restore_failures(paths: &Paths) -> BTreeMap<String, String> {
    load_string_map(paths, "restore-failures.json")
}

fn persist_restore_failures(
    paths: &Paths,
    failures: &BTreeMap<String, String>,
) -> leamp_core::Result<()> {
    persist_string_map(paths, "restore-failures.json", failures)
}

fn load_pending_host_sync(paths: &Paths) -> BTreeMap<String, String> {
    load_string_map(paths, "pending-host-sync.json")
}

fn persist_pending_host_sync(
    paths: &Paths,
    pending: &BTreeMap<String, String>,
) -> leamp_core::Result<()> {
    persist_string_map(paths, "pending-host-sync.json", pending)
}

fn load_string_map(paths: &Paths, name: &str) -> BTreeMap<String, String> {
    let file = paths.state.join(name);
    let Ok(bytes) = fs::read(&file) else {
        return BTreeMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        warn!(path = %file.display(), %error, "ignoring invalid LEAMP recovery state");
        BTreeMap::new()
    })
}

fn persist_string_map(
    paths: &Paths,
    name: &str,
    values: &BTreeMap<String, String>,
) -> leamp_core::Result<()> {
    let file = paths.state.join(name);
    if values.is_empty() {
        return match fs::remove_file(&file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        };
    }
    let encoded =
        serde_json::to_vec_pretty(values).map_err(|error| LeampError::Config(error.to_string()))?;
    atomic_write(&file, &encoded, 0o600)
}

struct RestorePlan {
    restore: BTreeSet<String>,
    failures: BTreeMap<String, String>,
    pending_host_sync: BTreeMap<String, String>,
}

fn prepare_restore_plan(paths: &Paths) -> leamp_core::Result<RestorePlan> {
    let configured_projects = load_projects(paths)?;
    let configured_names: BTreeSet<_> = configured_projects
        .iter()
        .map(|project| project.name.clone())
        .collect();
    let mut restore = load_desired_running(paths)?;
    let mut restore_failures = load_restore_failures(paths);
    let failure_count = restore_failures.len();
    restore_failures.retain(|name, _| configured_names.contains(name));
    if restore_failures.len() != failure_count
        && let Err(error) = persist_restore_failures(paths, &restore_failures)
    {
        warn!(%error, "could not prune persisted restore failures");
    }
    restore.extend(restore_failures.keys().cloned());
    let mut pending_host_sync = load_pending_host_sync(paths);
    let pending_count = pending_host_sync.len();
    pending_host_sync.retain(|name, _| configured_names.contains(name));
    if pending_host_sync.len() != pending_count
        && let Err(error) = persist_pending_host_sync(paths, &pending_host_sync)
    {
        warn!(%error, "could not prune persisted pending host synchronization state");
    }
    restore.extend(
        configured_projects
            .iter()
            .filter(|project| project.autostart && project.enabled)
            .map(|project| project.name.clone()),
    );
    Ok(RestorePlan {
        restore,
        failures: restore_failures,
        pending_host_sync,
    })
}

fn load_desired_running(paths: &Paths) -> leamp_core::Result<BTreeSet<String>> {
    let file = paths.state.join("active-projects.json");
    if !file.is_file() {
        return Ok(BTreeSet::new());
    }
    match serde_json::from_slice::<BTreeSet<String>>(&fs::read(&file)?) {
        Ok(running) => Ok(running),
        Err(error) => {
            warn!(
                path = %file.display(),
                %error,
                "ignoring invalid active project state; boot will rewrite it"
            );
            Ok(BTreeSet::new())
        }
    }
}

fn persist_running(paths: &Paths, running: &BTreeSet<String>) -> leamp_core::Result<()> {
    let encoded = serde_json::to_vec_pretty(running)
        .map_err(|error| LeampError::Config(error.to_string()))?;
    atomic_write(&paths.state.join("active-projects.json"), &encoded, 0o600)
}

/// First port of the fixed direct web range for projects.
const WEB_PORT_START: u16 = 18_000;
/// Last port of the fixed direct web range for projects.
const WEB_PORT_END: u16 = 18_999;
/// First port of the fixed database proxy range for projects.
const DATABASE_PORT_START: u16 = 19_000;
/// Last port of the fixed database proxy range for projects.
const DATABASE_PORT_END: u16 = 19_999;

fn gateway_state_file(paths: &Paths) -> std::path::PathBuf {
    paths.state.join("gateway-state.json")
}

fn legacy_gateway_state_file(paths: &Paths) -> std::path::PathBuf {
    paths.runtime.join("gateway-state.json")
}

fn load_gateway_endpoint(paths: &Paths) -> Option<GatewayState> {
    let bytes = fs::read(gateway_state_file(paths)).ok()?;
    let state: GatewayState = serde_json::from_slice(&bytes).ok()?;
    (state.schema_version == 1 && state.bind_address.is_loopback() && state.https_port != 0)
        .then_some(state)
}

fn load_legacy_gateway_endpoint(paths: &Paths) -> Option<GatewayState> {
    let bytes = fs::read(legacy_gateway_state_file(paths)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn persist_gateway_endpoint(paths: &Paths, endpoint: GatewayState) -> leamp_core::Result<()> {
    let bytes = serde_json::to_vec_pretty(&endpoint)
        .map_err(|error| LeampError::Config(error.to_string()))?;
    atomic_write(&gateway_state_file(paths), &bytes, 0o600)?;
    match fs::remove_file(legacy_gateway_state_file(paths)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn active_gateway_endpoint(paths: &Paths) -> Option<GatewayState> {
    is_active("leamp-gateway")
        .then(|| load_gateway_endpoint(paths))
        .flatten()
}

fn gateway_url(hostname: &str, endpoint: GatewayState) -> String {
    if endpoint.https_port == GATEWAY_HTTPS_PORT {
        format!("https://{hostname}")
    } else {
        format!("https://{hostname}:{}", endpoint.https_port)
    }
}

fn initialize_gateway_endpoint(paths: &Paths) -> leamp_core::Result<GatewayState> {
    let gateway_active = is_active("leamp-gateway");
    if let Some(endpoint) = load_gateway_endpoint(paths)
        && (gateway_active || !endpoint_in_use(endpoint))
    {
        return Ok(endpoint);
    }
    if gateway_active || load_legacy_gateway_endpoint(paths).is_some() {
        Services::stop("leamp-gateway")?;
    }
    let endpoint = choose_gateway_endpoint(
        |address| {
            !endpoint_in_use(GatewayState {
                schema_version: 1,
                bind_address: address,
                https_port: GATEWAY_HTTPS_PORT,
            })
        },
        port_available_at,
    )?;
    persist_gateway_endpoint(paths, endpoint)?;
    Ok(endpoint)
}

fn select_gateway_endpoint(
    paths: &Paths,
    gateway_active: bool,
) -> leamp_core::Result<GatewayState> {
    if let Some(endpoint) = load_gateway_endpoint(paths)
        && (gateway_active || !endpoint_in_use(endpoint))
    {
        return Ok(endpoint);
    }
    initialize_gateway_endpoint(paths)
}

fn choose_gateway_endpoint(
    mut standard_available: impl FnMut(Ipv4Addr) -> bool,
    mut fallback_available: impl FnMut(Ipv4Addr, u16) -> bool,
) -> leamp_core::Result<GatewayState> {
    #[cfg(all(unix, not(target_os = "macos")))]
    for host in GATEWAY_LOOPBACK_START..=GATEWAY_LOOPBACK_END {
        let address = Ipv4Addr::new(127, 0, 0, host);
        if standard_available(address) {
            return Ok(GatewayState {
                schema_version: 1,
                bind_address: address,
                https_port: GATEWAY_HTTPS_PORT,
            });
        }
    }
    if standard_available(Ipv4Addr::LOCALHOST) {
        return Ok(GatewayState {
            schema_version: 1,
            bind_address: Ipv4Addr::LOCALHOST,
            https_port: GATEWAY_HTTPS_PORT,
        });
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    let fallback_address = Ipv4Addr::new(127, 0, 0, GATEWAY_LOOPBACK_START);
    #[cfg(any(not(unix), target_os = "macos"))]
    let fallback_address = Ipv4Addr::LOCALHOST;
    for port in GATEWAY_FALLBACK_START..=GATEWAY_FALLBACK_END {
        if fallback_available(fallback_address, port) {
            return Ok(GatewayState {
                schema_version: 1,
                bind_address: fallback_address,
                https_port: port,
            });
        }
    }
    Err(LeampError::Service(format!(
        "no isolated LEAMP HTTPS endpoint is available on loopback port 443 or in {GATEWAY_FALLBACK_START}-{GATEWAY_FALLBACK_END}"
    )))
}

fn port_available(port: u16) -> bool {
    port_available_at(Ipv4Addr::LOCALHOST, port)
}

fn port_available_at(address: Ipv4Addr, port: u16) -> bool {
    TcpListener::bind((address, port)).is_ok()
}

fn endpoint_in_use(endpoint: GatewayState) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from((endpoint.bind_address, endpoint.https_port)),
        Duration::from_millis(100),
    )
    .is_ok()
}

fn allocate_port(start: u16, end: u16, used: &BTreeSet<u16>) -> leamp_core::Result<u16> {
    for port in start..=end {
        if !used.contains(&port) && port_available(port) {
            return Ok(port);
        }
    }
    Err(LeampError::Service(format!(
        "no free LEAMP port is available in {start}-{end}"
    )))
}

fn save_project(paths: &Paths, project: &Project) -> leamp_core::Result<()> {
    let contents =
        toml::to_string_pretty(project).map_err(|error| LeampError::Config(error.to_string()))?;
    atomic_write(&paths.project_file(project.id), contents.as_bytes(), 0o600)
}

/// Whether an explicit port must also be free right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PortCheck {
    /// Reject a port another process already owns (used when adding a project).
    Available,
    /// Keep persisted ports even when a leftover `LEAMP` unit still holds
    /// them (used at boot and when editing an existing project).
    Persisted,
}

/// Rejects duplicate ports before any allocation rewrites a project file.
fn validate_project_ports(projects: &[Project]) -> leamp_core::Result<()> {
    let mut used_web = BTreeSet::new();
    let mut used_database = BTreeSet::new();
    for project in projects {
        if let Some(port) = project.web_port
            && !used_web.insert(port)
        {
            return Err(LeampError::Config(format!(
                "duplicate web port {port}; edit the project configuration"
            )));
        }
        if let Some(port) = project.database_port
            && !used_database.insert(port)
        {
            return Err(LeampError::Config(format!(
                "duplicate database port {port}; edit the project configuration"
            )));
        }
        if project.web_port.is_some() && project.web_port == project.database_port {
            return Err(LeampError::Config(
                "web and database ports must differ".into(),
            ));
        }
    }
    if used_web.intersection(&used_database).next().is_some() {
        return Err(LeampError::Config(
            "a web port is also assigned as a database port; edit the project configuration".into(),
        ));
    }
    Ok(())
}

fn ensure_project_ports(paths: &Paths) -> leamp_core::Result<()> {
    let mut projects = load_projects(paths)?;
    validate_project_ports(&projects)?;
    for index in 0..projects.len() {
        // Resolve against the other projects only, so a project's own ports
        // are never reported as a conflict. Resolved ports are written back
        // into `projects` so later iterations see them.
        let mut used: BTreeSet<u16> = projects
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .flat_map(|(_, project)| [project.web_port, project.database_port])
            .flatten()
            .collect();
        let before = (projects[index].web_port, projects[index].database_port);
        resolve_project_ports(&mut projects[index], &mut used, PortCheck::Persisted)?;
        if (projects[index].web_port, projects[index].database_port) != before {
            save_project(paths, &projects[index])?;
        }
    }
    Ok(())
}

fn assign_project_ports(projects: &[Project], project: &mut Project) -> leamp_core::Result<()> {
    let mut used: BTreeSet<u16> = projects
        .iter()
        .flat_map(|item| [item.web_port, item.database_port])
        .flatten()
        .collect();
    resolve_project_ports(project, &mut used, PortCheck::Available)
}

/// Resolves the direct web and database ports of one project against the
/// ports owned by the other projects.
///
/// Existing ports are kept when unique; missing ports are allocated from the
/// fixed `LEAMP` ranges. `check` decides whether an explicitly provided port
/// must also be bindable right now.
fn resolve_project_ports(
    project: &mut Project,
    used: &mut BTreeSet<u16>,
    check: PortCheck,
) -> leamp_core::Result<()> {
    if let Some(port) = project.web_port {
        if used.contains(&port) {
            return Err(LeampError::Config(format!(
                "web port {port} is already assigned to another project"
            )));
        }
        if check == PortCheck::Available && !port_available(port) {
            return Err(LeampError::Config(format!(
                "web port {port} is already in use"
            )));
        }
        used.insert(port);
    } else {
        // `used` only lists other projects, so reserve this project's own
        // database port explicitly while choosing a web port.
        let mut reserved = used.clone();
        reserved.extend(project.database_port);
        let port = allocate_port(WEB_PORT_START, WEB_PORT_END, &reserved)?;
        project.web_port = Some(port);
        used.insert(port);
    }
    if services::database_service_port(project.database).is_some() {
        if let Some(port) = project.database_port {
            if used.contains(&port) {
                return Err(LeampError::Config(format!(
                    "database port {port} is already assigned to another project"
                )));
            }
            if check == PortCheck::Available && !port_available(port) {
                return Err(LeampError::Config(format!(
                    "database port {port} is already in use"
                )));
            }
            used.insert(port);
        } else {
            // Likewise, keep the web port out of the database range choice.
            let mut reserved = used.clone();
            reserved.extend(project.web_port);
            let port = allocate_port(DATABASE_PORT_START, DATABASE_PORT_END, &reserved)?;
            project.database_port = Some(port);
            used.insert(port);
        }
    } else {
        project.database_port = None;
    }
    if project.web_port == project.database_port {
        return Err(LeampError::Config(
            "web and database ports must differ".into(),
        ));
    }
    Ok(())
}

fn shutdown_services(state: &State) -> leamp_core::Result<()> {
    let mut failures = Vec::new();
    if let Err(error) = write_routes(state, &BTreeSet::new()) {
        failures.push(error.to_string());
    }
    match load_projects(&state.paths) {
        Ok(projects) => {
            for project in projects {
                if let Err(error) = Services::stop_supervisor(&project) {
                    failures.push(error.to_string());
                }
                if project.cache == leamp_core::Cache::Redis
                    && let Err(error) = Services::stop_redis(&project)
                {
                    failures.push(error.to_string());
                }
                if project.mail
                    && let Err(error) = Services::stop_mailpit(&project)
                {
                    failures.push(error.to_string());
                }
            }
        }
        Err(error) => failures.push(format!("could not inspect project-owned services: {error}")),
    }
    // A malformed or deleted project file must not hide a live worker, Redis
    // or Mailpit instance. Native inventory retains the ownership boundary.
    match backend::project_units(&state.paths) {
        Ok(units) => {
            for unit in units {
                record(
                    &mut failures,
                    &format!("stop {unit}"),
                    Services::stop(&unit),
                );
            }
        }
        Err(error) => failures.push(error.to_string()),
    }
    for version in leamp_core::PHP_VERSIONS {
        if let Err(error) = Services::stop(&php_unit(version)) {
            failures.push(error.to_string());
        }
    }
    for unit in ["leamp-gateway", "leamp-nginx", "leamp-apache"] {
        if let Err(error) = Services::stop(unit) {
            failures.push(error.to_string());
        }
    }
    for database in [
        leamp_core::Database::Mariadb,
        leamp_core::Database::Mysql,
        leamp_core::Database::Postgres,
    ] {
        if let Err(error) = services::stop_database_engine(database) {
            failures.push(error.to_string());
        }
    }
    if !is_active("leamp-gateway") {
        let _ = fs::remove_file(legacy_gateway_state_file(&state.paths));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(LeampError::Service(format!(
            "shutdown completed with errors: {}",
            failures.join("; ")
        )))
    }
}

fn active_uses_database(
    state: &State,
    active: &BTreeSet<String>,
    database: leamp_core::Database,
) -> bool {
    if state.database_engine_busy(database) {
        return true;
    }
    load_projects(&state.paths).is_ok_and(|projects| {
        projects
            .iter()
            .any(|project| active.contains(&project.name) && project.database == database)
    })
}

/// Applies shared PHP, web server, and gateway configuration for `active`.
///
/// Callers must hold `operations`: `routes_dirty` is a read-modify-write flag
/// shared with `sync_gateway_routes`.
fn apply_services(state: &State, active: &BTreeSet<String>) -> leamp_core::Result<()> {
    let services = Services {
        paths: &state.paths,
    };
    let projects: Vec<_> = load_projects(&state.paths)?
        .into_iter()
        .filter(|p| active.contains(&p.name))
        .collect();
    let versions: BTreeSet<_> = projects.iter().map(|p| p.php.clone()).collect();
    for version in &versions {
        services.start_php(version, &projects)?;
    }
    for version in leamp_core::PHP_VERSIONS {
        if !versions.contains(version) {
            Services::stop(&php_unit(version))?;
        }
    }
    let has_nginx = projects.iter().any(|p| p.web_server == WebServer::Nginx);
    let has_apache = projects.iter().any(|p| p.web_server == WebServer::Apache);
    if has_nginx {
        let config = services.render_nginx(&projects)?;
        if service_needs_restart(config.changed, is_active("leamp-nginx")) {
            let config_str = config
                .path
                .to_str()
                .ok_or_else(|| LeampError::Config("non-UTF-8 nginx config path".into()))?;
            let runtime = RuntimeLayout::discover();
            let nginx = runtime.nginx()?;
            let prefix = runtime.nginx_prefix();
            let prefix_str = prefix
                .to_str()
                .ok_or_else(|| LeampError::Config("non-UTF-8 nginx prefix".into()))?;
            Services::start_or_restart(
                "leamp-nginx",
                &nginx,
                &["-p", prefix_str, "-c", config_str, "-g", "daemon off;"],
            )?;
        }
    } else {
        Services::stop("leamp-nginx")?;
    }
    if has_apache {
        let config = services.render_apache(&projects)?;
        if service_needs_restart(config.changed, is_active("leamp-apache")) {
            let config_str = config
                .path
                .to_str()
                .ok_or_else(|| LeampError::Config("non-UTF-8 Apache config path".into()))?;
            let runtime = RuntimeLayout::discover();
            let apache = runtime.apache()?;
            Services::start_or_restart(
                "leamp-apache",
                &apache,
                &["-f", config_str, "-DFOREGROUND"],
            )?;
        }
    } else {
        Services::stop("leamp-apache")?;
    }
    let force_gateway = state.routes_dirty.load(Ordering::Acquire);
    let routes_changed = match write_routes(state, active) {
        Ok(changed) => changed,
        Err(error) => {
            state.routes_dirty.store(true, Ordering::Release);
            return Err(error);
        }
    };
    match start_gateway(state, routes_changed || force_gateway) {
        Ok(()) => {
            state.routes_dirty.store(false, Ordering::Release);
            Ok(())
        }
        Err(error) => {
            state.routes_dirty.store(true, Ordering::Release);
            Err(error)
        }
    }
}

/// Rewrites derived routes after a committed project mutation.
///
/// A failure schedules a maintenance retry; it must not turn an add or remove
/// that already changed project files into an error. Returns whether the route
/// file and any active gateway are current.
///
/// Callers must hold `operations` so the `routes_dirty` load-then-store
/// cannot race another writer.
async fn sync_gateway_routes(state: &Arc<State>) -> bool {
    let active = state.running.lock().await.snapshot();
    let force_gateway = state.routes_dirty.load(Ordering::Acquire);
    let task_state = Arc::clone(state);
    let result = tokio::task::spawn_blocking(move || {
        refresh_gateway_routes(&task_state, &active, force_gateway)
    })
    .await
    .map_err(|error| join_failed(&error))
    .and_then(std::convert::identity);
    match result {
        Ok(()) => {
            state.routes_dirty.store(false, Ordering::Release);
            true
        }
        Err(error) => {
            state.routes_dirty.store(true, Ordering::Release);
            error!(%error, "could not refresh gateway routes; will retry");
            false
        }
    }
}

/// Rewrites routes after a project disappears and reloads an active gateway.
///
/// The gateway reads its route table only at startup, so removing a stopped
/// project still requires a restart when the gateway is already running.
fn refresh_gateway_routes(
    state: &State,
    active: &BTreeSet<String>,
    force_gateway: bool,
) -> leamp_core::Result<()> {
    let routes_changed = write_routes(state, active)?;
    if is_active("leamp-gateway") {
        start_gateway(state, routes_changed || force_gateway)?;
    }
    Ok(())
}

fn start_gateway(state: &State, routes_changed: bool) -> leamp_core::Result<()> {
    let gateway = std::env::current_exe()?
        .with_file_name(format!("leamp-gateway{}", std::env::consts::EXE_SUFFIX));
    let gateway_active = is_active("leamp-gateway");
    // A running gateway already loaded the same routes and persisted endpoint.
    // Missing endpoint state means the running instance cannot be trusted to
    // match this configuration, so it is recreated like an inactive unit.
    let gateway_current = gateway_active && load_gateway_endpoint(&state.paths).is_some();
    if !service_needs_restart(routes_changed, gateway_current) {
        return Ok(());
    }
    let mut endpoint = select_gateway_endpoint(&state.paths, gateway_active)?;
    if let Err(primary) = start_gateway_service(&state.paths, &gateway, endpoint) {
        if endpoint.https_port != GATEWAY_HTTPS_PORT {
            return Err(primary);
        }
        Services::stop("leamp-gateway")?;
        let fallback_port = (GATEWAY_FALLBACK_START..=GATEWAY_FALLBACK_END)
            .find(|port| port_available_at(endpoint.bind_address, *port))
            .ok_or_else(|| {
                LeampError::Service(format!(
                    "standard HTTPS endpoint failed ({primary}); no fallback port is free in {GATEWAY_FALLBACK_START}-{GATEWAY_FALLBACK_END}"
                ))
            })?;
        endpoint.https_port = fallback_port;
        start_gateway_service(&state.paths, &gateway, endpoint).map_err(|fallback| {
            LeampError::Service(format!(
                "standard HTTPS endpoint failed ({primary}); fallback failed ({fallback})"
            ))
        })?;
    }
    persist_gateway_endpoint(&state.paths, endpoint)?;
    if endpoint.https_port != GATEWAY_HTTPS_PORT {
        warn!(
            standard_port = GATEWAY_HTTPS_PORT,
            fallback_port = endpoint.https_port,
            bind_address = %endpoint.bind_address,
            "standard HTTPS binding is unavailable; using a loopback fallback without modifying other services"
        );
    } else if endpoint.bind_address != Ipv4Addr::LOCALHOST {
        info!(
            bind_address = %endpoint.bind_address,
            "gateway isolated on a dedicated loopback address"
        );
    }
    Ok(())
}

fn start_gateway_service(
    paths: &Paths,
    gateway: &std::path::Path,
    endpoint: GatewayState,
) -> leamp_core::Result<()> {
    #[cfg(target_os = "macos")]
    leamp_core::service::write_gateway_agent(paths, endpoint.bind_address, endpoint.https_port)?;
    #[cfg(not(target_os = "macos"))]
    let _ = paths;
    let bind_address = endpoint.bind_address.to_string();
    let https_port = endpoint.https_port.to_string();
    Services::start_or_restart(
        "leamp-gateway",
        gateway,
        &["--bind-address", &bind_address, "--https-port", &https_port],
    )?;
    services::wait_for_unit_active("leamp-gateway", "HTTPS gateway")
}

fn write_routes(state: &State, active: &BTreeSet<String>) -> leamp_core::Result<bool> {
    let mut routes = Vec::new();
    let ca = CaPaths::new(&state.paths);
    for project in load_projects(&state.paths)? {
        let upstream_port = active
            .contains(&project.name)
            .then_some(project.web_port)
            .flatten();
        let domains: Vec<String> = project.domains().map(str::to_owned).collect();
        ca.ensure_leaf_for_domains(&project.hostname, &domains)?;
        for domain in domains {
            let certificate_hostname =
                (domain != project.hostname).then(|| project.hostname.clone());
            routes.push(GatewayRoute {
                hostname: domain,
                upstream_port,
                certificate_hostname,
            });
        }
    }
    let bytes =
        serde_json::to_vec_pretty(&routes).map_err(|e| LeampError::Config(e.to_string()))?;
    write_generated(
        &state.paths.runtime.join("gateway-routes.json"),
        &bytes,
        0o600,
    )
}

fn hosts_has_domain(domain: &str, address: Ipv4Addr) -> bool {
    #[cfg(windows)]
    let path = match leamp_core::platform::windows_system_directory() {
        Ok(directory) => directory.join("drivers/etc/hosts"),
        Err(_) => return false,
    };
    #[cfg(not(windows))]
    let path = std::path::PathBuf::from("/etc/hosts");
    let Ok(contents) = fs::read_to_string(path) else {
        return false;
    };
    let expected_address = address.to_string();
    let mut managed = false;
    for line in contents.lines() {
        if line == leamp_core::hosts::BEGIN {
            managed = true;
            continue;
        }
        if line == leamp_core::hosts::END {
            managed = false;
        }
        let mut fields = line.split_whitespace();
        if managed
            && fields.next() == Some(expected_address.as_str())
            && fields.next() == Some(domain)
            && fields.next().is_none()
        {
            return true;
        }
    }
    false
}

async fn health_check(project: &Project) -> leamp_core::Result<()> {
    use tokio::{
        net::TcpStream,
        time::{sleep, timeout},
    };
    let port = project
        .web_port
        .ok_or_else(|| LeampError::Config(format!("{} has no direct web port", project.name)))?;
    let mut last_status = None;
    for _ in 0..20 {
        if let Ok(Ok(stream)) = timeout(
            Duration::from_secs(1),
            TcpStream::connect(("127.0.0.1", port)),
        )
        .await
            && let Ok(Some(status)) = probe_http_status(stream, &project.hostname).await
        {
            last_status = Some(status);
            if healthy_status(status) {
                return Ok(());
            }
        }
        sleep(Duration::from_millis(150)).await;
    }
    let detail = match last_status {
        Some(500) => format!(
            "returned HTTP 500. Check the app's logs and connection settings (`leamp env {}`)",
            project.name
        ),
        Some(404) => "returned HTTP 404. Check the document root and app routes".into(),
        Some(status) => {
            format!("returned HTTP {status}. Check the app, web server and PHP-FPM logs")
        }
        None => {
            "did not return a valid HTTP response. Check the web server and PHP-FPM logs".into()
        }
    };
    Err(LeampError::Service(format!("{} {detail}", project.name)))
}

/// Sends a minimal HTTP/1.1 request and returns the status code from a
/// bounded, CRLF-terminated status line. Responses that do not start with a
/// supported HTTP version or exceed 512 bytes without a line ending are
/// rejected instead of being treated as healthy.
async fn probe_http_status(
    mut stream: tokio::net::TcpStream,
    hostname: &str,
) -> leamp_core::Result<Option<u16>> {
    use tokio::{io::AsyncBufReadExt as _, io::AsyncWriteExt as _, time::timeout};
    let request = format!(
        "GET / HTTP/1.1\r\nHost: {hostname}\r\nUser-Agent: LEAMP health check\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await?;
    let mut reader = tokio::io::BufReader::new(stream.take(512));
    let mut line = String::new();
    let read = timeout(Duration::from_secs(2), reader.read_line(&mut line)).await;
    let Ok(Ok(read)) = read else {
        return Ok(None);
    };
    if read == 0 || !line.ends_with("\r\n") {
        return Ok(None);
    }
    Ok(status_code(line.as_bytes()))
}

fn status_code(line: &[u8]) -> Option<u16> {
    if line.len() > 512 {
        return None;
    }
    let line = std::str::from_utf8(line).ok()?.trim_end_matches("\r\n");
    let mut fields = line.split_ascii_whitespace();
    let version = fields.next()?;
    if version != "HTTP/1.0" && version != "HTTP/1.1" {
        return None;
    }
    fields.next()?.parse::<u16>().ok()
}

/// 2xx/3xx and authentication challenges (401/403) mean the web server is
/// reachable and the application answered; 404/5xx, malformed responses and
/// timeouts are not usable for a freshly started project.
fn healthy_status(status: u16) -> bool {
    matches!(status, 200..=399 | 401 | 403)
}

#[cfg(test)]
fn healthy_response(response: &[u8]) -> bool {
    let Some(end) = response.windows(2).position(|window| window == b"\r\n") else {
        return false;
    };
    status_code(&response[..=end + 1]).is_some_and(healthy_status)
}

async fn cron_loop(state: Arc<State>) {
    let mut ticker = tokio::time::interval(CRON_TICK_INTERVAL);
    let mut shutdown = state.shutdown.subscribe();
    loop {
        if *shutdown.borrow() {
            break;
        }
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = ticker.tick() => cron_tick(&state).await,
        }
    }
}

fn remap_cron_history(
    history: &mut BTreeMap<(String, usize), i64>,
    old: &Project,
    updated: &Project,
) {
    let mut previous = BTreeMap::new();
    history.retain(|(name, index), minute| {
        if name == &old.name {
            previous.insert(*index, *minute);
            false
        } else {
            true
        }
    });
    let mut used = BTreeSet::new();
    for (index, entry) in updated.cron.iter().enumerate() {
        if let Some((old_index, _)) = old
            .cron
            .iter()
            .enumerate()
            .find(|(old_index, old_entry)| !used.contains(old_index) && *old_entry == entry)
        {
            used.insert(old_index);
            if let Some(minute) = previous.get(&old_index) {
                history.insert((updated.name.clone(), index), *minute);
            }
        }
    }
}

async fn cron_tick(state: &Arc<State>) {
    // Register due jobs under the same lock as stop/remove. Otherwise a tick
    // could launch a job from an obsolete running-project snapshot after stop.
    let Ok(_operations) = state.begin_operation().await else {
        return;
    };
    if let Err(error) = state.running.lock().await.reconcile(&state.paths) {
        error!(%error, "could not persist the observed running projects; will retry");
    }
    if state.routes_dirty.load(Ordering::Acquire) {
        sync_gateway_routes(state).await;
    }
    let now = chrono::Local::now();
    let projects = match load_projects(&state.paths) {
        Ok(projects) => projects,
        Err(error) => {
            error!(%error, "cron tick could not list projects");
            return;
        }
    };
    let running = state.running.lock().await.snapshot();
    // A panicking job cannot execute its normal completion cleanup.
    state
        .cron_jobs
        .lock()
        .await
        .retain(|_, job| !job.is_finished());
    for project in projects {
        if !running.contains(&project.name) || project.cron.is_empty() {
            continue;
        }
        for (index, entry) in project.cron.iter().enumerate() {
            if !entry.enabled || !leamp_core::cron_matches(&entry.schedule, &now) {
                continue;
            }
            let key = (project.name.clone(), index);
            let minute = now.timestamp().div_euclid(60);
            let mut last = state.cron_last_minute.lock().await;
            if last.get(&key) == Some(&minute) {
                continue;
            }
            let mut jobs = state.cron_jobs.lock().await;
            if jobs.contains_key(&key) {
                continue;
            }
            last.insert(key.clone(), minute);
            drop(last);
            let task_state = Arc::clone(state);
            let project = project.clone();
            let entry = entry.clone();
            let task_key = key.clone();
            let task = tokio::spawn(async move {
                run_cron_entry(&task_state, &project, &entry).await;
                task_state.cron_jobs.lock().await.remove(&task_key);
            });
            jobs.insert(key, task);
        }
    }
}

async fn cancel_project_cron(state: &State, name: &str) {
    let handles = {
        let mut jobs = state.cron_jobs.lock().await;
        let keys: Vec<_> = jobs
            .keys()
            .filter(|(project, _)| project == name)
            .cloned()
            .collect();
        keys.into_iter()
            .filter_map(|key| jobs.remove(&key))
            .collect::<Vec<_>>()
    };
    for handle in &handles {
        handle.abort();
    }
    for handle in handles {
        let _ = handle.await;
    }
}

async fn cancel_all_cron(state: &State) {
    let jobs = std::mem::take(&mut *state.cron_jobs.lock().await);
    for handle in jobs.values() {
        handle.abort();
    }
    for (_, handle) in jobs {
        let _ = handle.await;
    }
}

async fn run_cron_entry(state: &State, project: &Project, entry: &leamp_core::CronEntry) {
    let log_path = state
        .paths
        .state
        .join(format!("logs/{}-cron.log", project.name));
    let started = chrono::Local::now()
        .format("%Y-%m-%dT%H:%M:%S%z")
        .to_string();
    let summary = execute_cron_entry(state, project, entry).await;
    let line = match &summary {
        Ok(detail) => format!("[{started}] {detail}\n"),
        Err(error) => format!("[{started}] failed: {error}\n"),
    };
    if let Err(error) = append_cron_log(&log_path, &line).await {
        error!(project = %project.name, %error, "cron log append failed");
    }
    if let Err(error) = summary {
        error!(project = %project.name, %error, "cron entry failed");
    }
}

async fn execute_cron_entry(
    state: &State,
    project: &Project,
    entry: &leamp_core::CronEntry,
) -> leamp_core::Result<String> {
    const OUTPUT_CAP: usize = 65_536;
    if entry.command.is_empty() {
        return Err(leamp_core::LeampError::Config(
            "cron entry has no command".into(),
        ));
    }
    let services = Services {
        paths: &state.paths,
    };
    let executable = if entry.command[0] == "@php" {
        services.php_binaries(&project.php)?.0
    } else {
        let requested = std::path::PathBuf::from(&entry.command[0]);
        let candidate = if requested.is_absolute() {
            requested.clone()
        } else {
            project.path.join(&requested)
        };
        let resolved = candidate.canonicalize().map_err(|error| {
            leamp_core::LeampError::Config(format!(
                "cannot resolve cron executable {}: {error}",
                candidate.display()
            ))
        })?;
        if !requested.is_absolute() && !resolved.starts_with(&project.path) {
            return Err(leamp_core::LeampError::Config(
                "relative cron executable escapes the project directory".into(),
            ));
        }
        resolved
    };
    let runtime = RuntimeLayout::discover();
    let args = if entry.command[0] == "@php" {
        services.php_command_args_for(project, &entry.command[1..])
    } else {
        entry.command[1..].to_vec()
    };
    let mut environment = BTreeMap::new();
    if let Ok(service_environment) = services.environment(project) {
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
    for (key, value) in runtime.imagemagick_environment() {
        environment.insert(key.to_owned(), value);
    }
    let mut command = tokio::process::Command::new(&executable);
    command
        .args(args)
        .current_dir(&project.path)
        .envs(&environment)
        .env("LD_LIBRARY_PATH", runtime.library_path());
    let output = leamp_core::process::output(&mut command, OUTPUT_CAP).await?;
    let truncated = output.stdout.len() > OUTPUT_CAP || output.stderr.len() > OUTPUT_CAP;
    let code = output.status.code().unwrap_or(-1);
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    combined.push_str(&String::from_utf8_lossy(&output.stderr));
    let tail: Vec<&str> = combined.lines().rev().take(5).collect();
    let tail: Vec<&str> = tail.into_iter().rev().collect();
    let suffix = if truncated { " [output truncated]" } else { "" };
    Ok(format!("exit={code} {}{suffix}", tail.join(" | ")))
}

async fn append_cron_log(path: &std::path::Path, line: &str) -> leamp_core::Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    file.write_all(line.as_bytes()).await?;
    Ok(())
}

fn mail_web_url(paths: &Paths, project: &Project) -> Option<String> {
    if !project.mail {
        return None;
    }
    Services { paths }
        .environment(project)
        .ok()?
        .get("MAIL_WEB_URL")
        .cloned()
}

#[derive(Default)]
struct ProjectScan {
    projects: Vec<Project>,
    issues: Vec<ProjectIssue>,
}

struct ProjectIssue {
    path: std::path::PathBuf,
    message: String,
}

/// Reads every usable project file and reports the rest without failing the set.
///
/// One corrupt file must not take the daemon, status reporting or unrelated
/// projects down. Doctor exposes the skipped files so they can be repaired.
fn scan_projects(paths: &Paths) -> leamp_core::Result<ProjectScan> {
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
        let parsed = (|| -> leamp_core::Result<Project> {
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

fn load_projects(paths: &Paths) -> leamp_core::Result<Vec<Project>> {
    Ok(scan_projects(paths)?.projects)
}

fn find_project(paths: &Paths, name: &str) -> leamp_core::Result<Project> {
    load_projects(paths)?
        .into_iter()
        .find(|project| project.name == name)
        .ok_or_else(|| LeampError::ProjectNotFound(name.into()))
}

/// Returns the first domain of `project` already used by another project.
fn conflicting_domain(
    projects: &[Project],
    project: &Project,
    ignore_id: Option<uuid::Uuid>,
) -> Option<String> {
    let mut used = BTreeSet::new();
    for existing in projects {
        if Some(existing.id) == ignore_id {
            continue;
        }
        for domain in existing.domains() {
            used.insert(domain.to_owned());
        }
    }
    project
        .domains()
        .find(|domain| used.contains(*domain))
        .map(str::to_owned)
}

/// Builds the runtime specification shared by name and path resolution.
fn execution_spec(state: &State, project: &Project) -> leamp_core::Result<Response> {
    let services = Services {
        paths: &state.paths,
    };
    let (php, _) = services.php_binaries(&project.php)?;
    let (node, npm_cli) = Services::node_binaries(&project.node)
        .map_or((None, None), |(node, npm)| (Some(node), Some(npm)));
    let shim_dir = state
        .paths
        .runtime
        .join("services/shims")
        .join(&project.name);
    fs::create_dir_all(&shim_dir)?;
    install_shim(&shim_dir.join("php"), &php)?;
    let leamp =
        std::env::current_exe()?.with_file_name(format!("leamp{}", std::env::consts::EXE_SUFFIX));
    if leamp.is_file() {
        install_shim(&shim_dir.join("composer"), &leamp)?;
        install_shim(&shim_dir.join("node"), &leamp)?;
        install_shim(&shim_dir.join("npm"), &leamp)?;
        install_shim(&shim_dir.join("npx"), &leamp)?;
    }
    let runtime = RuntimeLayout::discover();
    let phar = runtime.composer(&project.composer).ok();
    let bundled = php.starts_with(runtime.root());
    let php_ini = services.php_ini(&project.php);
    let mut environment = BTreeMap::new();
    if let Ok(service_environment) = services.environment(project) {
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
    if bundled {
        for (key, value) in runtime.imagemagick_environment() {
            environment.insert(key.to_owned(), value);
        }
    }
    Ok(Response::Execution(ExecutionSpec {
        project_path: project.path.clone(),
        project_name: project.name.clone(),
        php,
        composer_phar: phar,
        node,
        npm_cli,
        shim_dir,
        library_path: bundled.then(|| runtime.library_path()),
        php_ini,
        php_settings_args: project.php_settings.cli_arguments(),
        environment,
    }))
}

#[expect(
    clippy::too_many_lines,
    reason = "the ordered Doctor checklist stays auditable in one function"
)]
fn doctor(state: &State) -> Vec<Diagnostic> {
    let mut checks = Vec::new();
    let detail = if cfg!(target_os = "macos") {
        "macOS".to_owned()
    } else {
        let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
        release
            .lines()
            .find(|line| line.starts_with("PRETTY_NAME="))
            .unwrap_or("unknown")
            .into()
    };
    checks.push(Diagnostic {
        level: "OK".into(),
        check: "Operating system".into(),
        detail,
        fix: None,
    });
    checks.push(Diagnostic {
        level: "OK".into(),
        check: "daemon socket".into(),
        detail: state.paths.socket().display().to_string(),
        fix: None,
    });
    let gateway_endpoint = active_gateway_endpoint(&state.paths);
    let selected_gateway = load_gateway_endpoint(&state.paths);
    checks.push(Diagnostic {
        level: if gateway_endpoint.is_some() {
            "OK"
        } else {
            "WARNING"
        }
        .into(),
        check: "HTTPS gateway".into(),
        detail: gateway_endpoint.map_or_else(
            || "stopped; it starts when the first project starts".into(),
            |endpoint| {
                format!(
                    "listening on {}:{}",
                    endpoint.bind_address, endpoint.https_port
                )
            },
        ),
        fix: gateway_endpoint
            .is_none()
            .then(|| "Start a project with `leamp project start NAME`".into()),
    });
    if selected_gateway.is_some_and(|endpoint| endpoint.https_port != GATEWAY_HTTPS_PORT) {
        checks.push(Diagnostic {
            level: "WARNING".into(),
            check: "standard HTTPS port".into(),
            detail: "standard binding is unavailable; LEAMP leaves its owner untouched".into(),
            fix: Some(format!(
                "Use the HTTPS URL shown by LEAMP with its fallback port ({GATEWAY_FALLBACK_START}-{GATEWAY_FALLBACK_END})"
            )),
        });
    } else if let Some(endpoint) =
        selected_gateway.filter(|endpoint| endpoint.bind_address != Ipv4Addr::LOCALHOST)
    {
        checks.push(Diagnostic {
            level: "OK".into(),
            check: "HTTPS isolation".into(),
            detail: format!(
                "LEAMP owns {}:443; services on 127.0.0.1 remain untouched",
                endpoint.bind_address
            ),
            fix: None,
        });
    } else {
        checks.push(Diagnostic {
            level: "OK".into(),
            check: "standard HTTPS port".into(),
            detail: if gateway_endpoint
                .is_some_and(|endpoint| endpoint.https_port == GATEWAY_HTTPS_PORT)
            {
                "owned by the LEAMP gateway".into()
            } else {
                "available for LEAMP".into()
            },
            fix: None,
        });
    }
    let ca = CaPaths::new(&state.paths);
    let ca_state = ca.ca_pair_state().unwrap_or(Some(false));
    let ca_exists = ca.cert.is_file() && ca.key.is_file();
    let system_ca_trusted = ca_state == Some(true)
        && leamp_core::platform::TrustStore::detect().is_ok_and(|store| store.trusted(&ca.cert));
    let browser_ca_trusted =
        ca_state == Some(true) && leamp_core::platform::browser_ca_trusted(&ca.cert);
    let ca_trusted = system_ca_trusted && browser_ca_trusted;
    checks.push(Diagnostic {
        level: if ca_trusted { "OK" } else { "WARNING" }.into(),
        check: "HTTPS certificate".into(),
        detail: if ca_trusted {
            "HTTPS certificate trusted by the system and Chromium browsers".into()
        } else if ca_state == Some(false) {
            "HTTPS certificate material is incomplete or invalid".into()
        } else if system_ca_trusted {
            "HTTPS certificate trusted by the system, but not Chromium browsers".into()
        } else if browser_ca_trusted {
            "HTTPS certificate trusted by Chromium browsers, but not the system".into()
        } else if ca_exists {
            "HTTPS certificate is not trusted".into()
        } else {
            "HTTPS certificate is missing".into()
        },
        fix: (!ca_trusted).then(|| {
            if ca_state == Some(false) {
                "Run `leamp ca repair`".into()
            } else {
                "Run `leamp ca install`".into()
            }
        }),
    });
    let expected_address =
        selected_gateway.map_or(Ipv4Addr::LOCALHOST, |endpoint| endpoint.bind_address);
    let scan = scan_projects(&state.paths).unwrap_or_else(|error| {
        checks.push(Diagnostic {
            level: "ERROR".into(),
            check: "project files".into(),
            detail: error.to_string(),
            fix: Some("Check the project configuration directory permissions".into()),
        });
        ProjectScan::default()
    });
    for issue in scan.issues {
        checks.push(Diagnostic {
            level: "ERROR".into(),
            check: "project file".into(),
            detail: format!("{}: {}", issue.path.display(), issue.message),
            fix: Some("Fix or remove this file; LEAMP ignores it until it is valid".into()),
        });
    }
    let missing_hosts = scan
        .projects
        .into_iter()
        .flat_map(|project| {
            project
                .domains()
                .filter(|domain| !hosts_has_domain(domain, expected_address))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    checks.push(Diagnostic {
        level: if missing_hosts.is_empty() {
            "OK"
        } else {
            "WARNING"
        }
        .into(),
        check: "Local domains".into(),
        detail: if missing_hosts.is_empty() {
            format!("All local domains point to {expected_address}")
        } else {
            format!("missing: {}", missing_hosts.join(", "))
        },
        fix: (!missing_hosts.is_empty()).then(|| "Run `leamp hosts sync`".into()),
    });
    let database_recoveries = database::pending_database_recoveries(&state.paths);
    if !database_recoveries.is_empty() {
        let summary = database_recoveries
            .iter()
            .map(|recovery| {
                format!(
                    "{} ({}, safety snapshot: {})",
                    recovery.project_name,
                    recovery.operation,
                    recovery.safety_snapshot.as_deref().unwrap_or("none")
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        checks.push(Diagnostic {
            level: "WARNING".into(),
            check: "database recovery".into(),
            detail: format!(
                "an interrupted database operation needs review: {summary}; markers are in {}",
                state.paths.state.join("database-recovery").display()
            ),
            fix: Some(
                "Restore the referenced safety snapshot if needed, then run a successful restore/import or remove the stale marker"
                    .into(),
            ),
        });
    }
    let restore_failures = state
        .restore_failures
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if !restore_failures.is_empty() {
        let detail = restore_failures
            .iter()
            .map(|(name, error)| format!("{name}: {error}"))
            .collect::<Vec<_>>()
            .join("; ");
        checks.push(Diagnostic {
            level: "WARNING".into(),
            check: "project restore".into(),
            detail,
            fix: Some(
                "Review the daemon log and start the project manually; a successful start clears this warning"
                    .into(),
            ),
        });
    }
    let pending_host_sync = state
        .pending_host_sync
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if !pending_host_sync.is_empty() {
        let detail = pending_host_sync
            .iter()
            .map(|(name, error)| format!("{name}: {error}"))
            .collect::<Vec<_>>()
            .join("; ");
        checks.push(Diagnostic {
            level: "WARNING".into(),
            check: "project restart pending".into(),
            detail,
            fix: Some(
                "Run `leamp hosts sync`, then start the project again to clear this warning".into(),
            ),
        });
    }
    let service_secret_errors = (Services {
        paths: &state.paths,
    })
    .service_secret_errors();
    if !service_secret_errors.is_empty() {
        checks.push(Diagnostic {
            level: "ERROR".into(),
            check: "service secrets".into(),
            detail: service_secret_errors.join("; "),
            fix: Some(
                "Repair or remove the invalid project secret file without changing healthy secrets"
                    .into(),
            ),
        });
    }
    let recovery = state
        .running
        .try_lock()
        .map(|running| running.recovery_snapshot())
        .unwrap_or_default();
    if !recovery.is_empty() {
        checks.push(Diagnostic {
            level: "WARNING".into(),
            check: "project recovery".into(),
            detail: format!(
                "cleanup required: {}",
                recovery.into_iter().collect::<Vec<_>>().join(", ")
            ),
            fix: Some("Run `leamp project stop NAME`, then start it again".into()),
        });
    }
    let running = state
        .running
        .try_lock()
        .map(|running| running.snapshot())
        .unwrap_or_default();
    let inactive = running
        .into_iter()
        .filter_map(|name| find_project(&state.paths, &name).ok())
        .filter(|project| !Services::project_is_active(project))
        .map(|project| project.name)
        .collect::<Vec<_>>();
    if !inactive.is_empty() {
        checks.push(Diagnostic {
            level: "WARNING".into(),
            check: "project services".into(),
            detail: format!(
                "recorded as running but not all services are active: {}",
                inactive.join(", ")
            ),
            fix: Some(
                "Run `leamp project restart NAME` or stop and start the project again".into(),
            ),
        });
    }
    checks.extend(runtime_diagnostics());
    checks
}

fn runtime_diagnostics() -> Vec<Diagnostic> {
    runtime_diagnostics_for(&RuntimeLayout::discover())
}

fn runtime_diagnostics_for(runtime: &RuntimeLayout) -> Vec<Diagnostic> {
    let mut checks = Vec::new();
    #[cfg(any(target_os = "macos", windows))]
    let php_versions = {
        checks.push(Diagnostic {
            level: "OK".into(),
            check: "runtime source".into(),
            detail: if cfg!(windows) {
                "Native tools from Scoop, Chocolatey or PATH"
            } else {
                "Homebrew-managed native tools"
            }
            .into(),
            fix: None,
        });
        vec!["8.5".to_owned()]
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let php_versions = match runtime.manifest() {
        Ok(manifest) => {
            checks.push(Diagnostic {
                level: "OK".into(),
                check: "runtime source".into(),
                detail: format!(
                    "{} components for {}",
                    manifest.components.len(),
                    manifest.target
                ),
                fix: None,
            });
            manifest_php_versions(&manifest)
        }
        Err(error) => {
            checks.push(Diagnostic {
                level: "ERROR".into(),
                check: "runtime source".into(),
                detail: error.to_string(),
                fix: Some("Reinstall the complete LEAMP package".into()),
            });
            vec!["8.5".to_owned()]
        }
    };
    checks.push(availability_diagnostic(
        "nginx",
        runtime.nginx().map(|_| ()),
    ));
    checks.push(availability_diagnostic(
        "Apache",
        runtime.apache().map(|_| ()),
    ));
    for version in &php_versions {
        checks.push(php_diagnostic(runtime, version));
    }
    checks.push(availability_diagnostic(
        "Composer 2",
        runtime.composer("2").map(|_| ()),
    ));
    checks.push(availability_diagnostic(
        "Node.js + npm",
        runtime.node().and(runtime.npm_cli()).map(|_| ()),
    ));
    checks.push(availability_diagnostic(
        "MariaDB",
        runtime.mariadb().map(|_| ()),
    ));
    checks.push(availability_diagnostic(
        "MySQL",
        runtime.mysql().map(|_| ()),
    ));
    checks.push(availability_diagnostic(
        "PostgreSQL",
        runtime.postgres().map(|_| ()),
    ));
    checks.push(availability_diagnostic(
        "Redis",
        runtime.redis().map(|_| ()),
    ));
    checks.push(availability_diagnostic(
        "Mailpit",
        runtime.mailpit().map(|_| ()),
    ));
    checks
}

#[cfg(not(any(target_os = "macos", windows)))]
fn manifest_php_versions(manifest: &leamp_core::runtime::RuntimeManifest) -> Vec<String> {
    let bundled: BTreeSet<&str> = manifest
        .components
        .iter()
        .filter_map(|component| component.name.strip_prefix("php-"))
        .collect();
    let versions: Vec<String> = leamp_core::PHP_VERSIONS
        .iter()
        .copied()
        .filter(|version| bundled.contains(version))
        .map(str::to_owned)
        .collect();
    if versions.is_empty() {
        vec!["8.5".into()]
    } else {
        versions
    }
}

fn availability_diagnostic(component: &str, result: leamp_core::Result<()>) -> Diagnostic {
    let available = result.is_ok();
    Diagnostic {
        level: if available { "OK" } else { "ERROR" }.into(),
        check: component.into(),
        detail: result.map_or_else(|error| error.to_string(), |()| "available".into()),
        fix: if available {
            None
        } else {
            Some("Install the missing component (or reinstall the complete LEAMP package)".into())
        },
    }
}

fn php_diagnostic(runtime: &RuntimeLayout, version: &str) -> Diagnostic {
    let label = format!(
        "PHP {version} {}",
        if cfg!(windows) { "CLI/CGI" } else { "CLI/FPM" }
    );
    let (php, _) = match runtime.php(version) {
        Ok(binaries) => binaries,
        Err(error) => return availability_diagnostic(&label, Err(error)),
    };
    if let Err(detail) = php_startup_error(runtime, version, &php) {
        return Diagnostic {
            level: "ERROR".into(),
            check: label,
            detail,
            fix: Some("Reinstall the complete LEAMP package".into()),
        };
    }
    Diagnostic {
        level: "OK".into(),
        check: label,
        detail: "available".into(),
        fix: None,
    }
}

fn php_startup_error(
    runtime: &RuntimeLayout,
    version: &str,
    php: &std::path::Path,
) -> std::result::Result<(), String> {
    let config = runtime.root().join("php").join(version).join("etc/php.ini");
    if !config.is_file() {
        #[cfg(any(target_os = "macos", windows))]
        return Ok(());
        #[cfg(not(any(target_os = "macos", windows)))]
        return Err(format!(
            "PHP configuration is missing: {}",
            config.display()
        ));
    }
    let output = {
        let mut command = std::process::Command::new(php);
        command
            .arg("-n")
            .arg("-c")
            .arg(&config)
            .args(["-r", "exit(0);"])
            .env("LD_LIBRARY_PATH", runtime.library_path());
        for (key, value) in runtime.imagemagick_environment() {
            command.env(key, value);
        }
        command
            .output()
            .map_err(|error| format!("could not start PHP {version}: {error}"))?
    };
    if output.status.success() && output.stdout.is_empty() && output.stderr.is_empty() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let message = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("PHP reported a startup failure");
    let detail = if message.chars().count() > 180 {
        format!("{}...", message.chars().take(180).collect::<String>())
    } else {
        message.to_owned()
    };
    Err(format!("PHP configuration failed to load: {detail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project_fixture() -> (std::path::PathBuf, Paths, Project) {
        let base = std::env::temp_dir().join(format!("lw-project-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("run"),
        };
        paths.create().unwrap();
        let source = base.join("source");
        fs::create_dir(&source).unwrap();
        let input = serde_json::from_value(serde_json::json!({"path": source, "name": "demo", "hostname": "demo.test", "autostart": false})).unwrap();
        let project = Project::from_new(input, &GlobalConfig::default()).unwrap();
        (base, paths, project)
    }

    #[tokio::test]
    async fn stale_conditional_update_is_rejected_before_configuration_or_services_change() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let mut outdated = project.clone();
        outdated.mail = !project.mail;
        let input = serde_json::from_value(
            serde_json::json!({"path": project.path, "name": project.name, "mail": true, "autostart": false}),
        )
        .unwrap();
        let state = test_state(paths);
        let response = dispatch(
            Request::ProjectUpdateIfCurrent {
                name: project.name.clone(),
                input,
                expected: Box::new(outdated),
            },
            &state,
        )
        .await;
        let Response::Error { message, .. } = response else {
            panic!("stale edit was accepted");
        };
        assert!(message.contains("changed while you were editing"));
        assert_eq!(find_project(&state.paths, &project.name).unwrap(), project);
        assert_eq!(
            fs::read_dir(state.paths.config.join("generated"))
                .unwrap()
                .count(),
            0
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cron_edits_preserve_reordered_entries_and_release_changed_entries() {
        let (base, _, mut project) = project_fixture();
        let first = leamp_core::parse_cron_line("* * * * * @php first.php").unwrap();
        let second = leamp_core::parse_cron_line("* * * * * @php second.php").unwrap();
        project.cron = vec![first.clone(), second.clone()];
        let mut updated = project.clone();
        updated.cron = vec![
            second,
            first,
            leamp_core::parse_cron_line("* * * * * @php changed.php").unwrap(),
        ];
        let mut history = BTreeMap::from([
            ((project.name.clone(), 0), 10),
            ((project.name.clone(), 1), 11),
            (("other".into(), 0), 12),
        ]);
        remap_cron_history(&mut history, &project, &updated);
        assert_eq!(history.get(&(project.name.clone(), 0)), Some(&11));
        assert_eq!(history.get(&(project.name.clone(), 1)), Some(&10));
        assert!(!history.contains_key(&(project.name.clone(), 2)));
        assert_eq!(history.get(&("other".into(), 0)), Some(&12));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn persisted_projects_are_validated_without_requiring_the_source() {
        let (base, paths, mut project) = project_fixture();
        fs::remove_dir(&project.path).unwrap();
        save_project(&paths, &project).unwrap();
        assert_eq!(load_projects(&paths).unwrap().len(), 1);
        project.name = "../../outside".into();
        save_project(&paths, &project).unwrap();
        assert_eq!(load_projects(&paths).unwrap(), Vec::<Project>::new());
        assert_eq!(scan_projects(&paths).unwrap().issues.len(), 1);
        project.name = "demo".into();
        project.schema_version = 999;
        save_project(&paths, &project).unwrap();
        assert_eq!(load_projects(&paths).unwrap(), Vec::<Project>::new());
        assert_eq!(scan_projects(&paths).unwrap().issues.len(), 1);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn corrupt_desired_running_state_is_treated_as_empty() {
        let (base, paths, _) = project_fixture();
        fs::write(paths.state.join("active-projects.json"), b"{not json").unwrap();
        assert!(load_desired_running(&paths).unwrap().is_empty());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn route_rewrites_after_removal_cover_running_and_stopped_projects() {
        let (base, paths, mut project) = project_fixture();
        project.web_port = Some(WEB_PORT_START);
        let mut other = project.clone();
        other.id = uuid::Uuid::new_v4();
        other.name = "other".into();
        other.hostname = "other.test".into();
        other.web_port = Some(WEB_PORT_START + 1);
        save_project(&paths, &project).unwrap();
        save_project(&paths, &other).unwrap();
        let state = State {
            paths,
            config: GlobalConfig::default(),
            running: Mutex::new(RunningState::new()),
            operations: Mutex::new(()),
            phase: std::sync::atomic::AtomicU8::new(DaemonPhase::Serving as u8),
            db_proxies: Mutex::new(BTreeMap::new()),
            database_locks: Mutex::new(BTreeMap::new()),
            database_operations: std::sync::Mutex::new(BTreeMap::new()),
            restore_failures: std::sync::Mutex::new(BTreeMap::new()),
            pending_host_sync: std::sync::Mutex::new(BTreeMap::new()),
            cron_jobs: Mutex::new(BTreeMap::new()),
            cron_last_minute: Mutex::new(BTreeMap::new()),
            routes_dirty: AtomicBool::new(false),
            shutdown: watch::channel(false).0,
        };
        assert!(
            write_routes(
                &state,
                &BTreeSet::from([project.name.clone(), other.name.clone()]),
            )
            .unwrap()
        );
        assert_eq!(gateway_routes(&state.paths).len(), 2);
        assert!(
            !write_routes(
                &state,
                &BTreeSet::from([project.name.clone(), other.name.clone()]),
            )
            .unwrap(),
            "identical routes must not restart the gateway"
        );

        fs::remove_file(state.paths.project_file(project.id)).unwrap();
        assert!(write_routes(&state, &BTreeSet::from([other.name.clone()])).unwrap());
        let routes = gateway_routes(&state.paths);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].hostname, other.hostname);
        assert_eq!(routes[0].upstream_port, other.web_port);

        fs::remove_file(state.paths.project_file(other.id)).unwrap();
        assert!(write_routes(&state, &BTreeSet::new()).unwrap());
        assert!(gateway_routes(&state.paths).is_empty());
        fs::remove_dir_all(base).unwrap();
    }

    fn test_state(paths: Paths) -> Arc<State> {
        Arc::new(State {
            paths,
            config: GlobalConfig::default(),
            running: Mutex::new(RunningState::new()),
            operations: Mutex::new(()),
            phase: std::sync::atomic::AtomicU8::new(DaemonPhase::Serving as u8),
            db_proxies: Mutex::new(BTreeMap::new()),
            database_locks: Mutex::new(BTreeMap::new()),
            database_operations: std::sync::Mutex::new(BTreeMap::new()),
            restore_failures: std::sync::Mutex::new(BTreeMap::new()),
            pending_host_sync: std::sync::Mutex::new(BTreeMap::new()),
            cron_jobs: Mutex::new(BTreeMap::new()),
            cron_last_minute: Mutex::new(BTreeMap::new()),
            routes_dirty: AtomicBool::new(false),
            shutdown: watch::channel(false).0,
        })
    }

    #[tokio::test]
    async fn project_add_writes_routes_for_a_stopped_project() {
        let (base, paths, _) = project_fixture();
        let source = base.join("added");
        fs::create_dir(&source).unwrap();
        let state = test_state(paths);
        let input = serde_json::from_value(serde_json::json!({
            "path": source,
            "name": "added",
            "hostname": "added.test",
            "autostart": false
        }))
        .unwrap();
        let response = execute(Request::ProjectAdd(input), &state).await.unwrap();
        let Response::Project(status) = response else {
            panic!("expected a project response");
        };
        assert!(!status.running);
        assert!(!status.recovery_needed);
        let routes = gateway_routes(&state.paths);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].hostname, "added.test");
        assert_eq!(routes[0].upstream_port, None);
        assert!(!state.routes_dirty.load(Ordering::Acquire));
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn project_remove_succeeds_and_retries_after_route_failure() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        let _lock = database::lock_project(&state, "demo").await;
        let routes = state.paths.runtime.join("gateway-routes.json");
        fs::create_dir(&routes).unwrap();
        let response = execute(
            Request::ProjectRemove {
                name: "demo".into(),
            },
            &state,
        )
        .await
        .unwrap();
        assert!(matches!(response, Response::Message(_)));
        find_project(&state.paths, "demo").unwrap_err();
        assert!(state.database_locks.lock().await.is_empty());
        assert!(state.routes_dirty.load(Ordering::Acquire));
        fs::remove_dir(&routes).unwrap();
        sync_gateway_routes(&state).await;
        assert!(!state.routes_dirty.load(Ordering::Acquire));
        assert!(gateway_routes(&state.paths).is_empty());
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn queued_database_operation_sees_a_removed_project() {
        let (base, paths, mut project) = project_fixture();
        project.database = leamp_core::Database::Sqlite;
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        let lock = database::lock_project(&state, &project.name).await;
        let guard = lock.lock().await;
        let task_state = Arc::clone(&state);
        let name = project.name.clone();
        let queued = tokio::spawn(async move {
            database::execute(Request::DatabaseSnapshotList { project: name }, &task_state).await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        fs::remove_file(state.paths.project_file(project.id)).unwrap();
        state.database_locks.lock().await.remove(&project.name);
        drop(guard);
        let error = queued
            .await
            .unwrap()
            .expect_err("queued operation ran after project removal");
        assert!(matches!(error, LeampError::ProjectNotFound(_)), "{error:?}");
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn apply_services_marks_stale_routes_for_maintenance_retry() {
        let (base, paths, _) = project_fixture();
        let state = test_state(paths);
        let routes = state.paths.runtime.join("gateway-routes.json");
        fs::create_dir(&routes).unwrap();
        let task_state = Arc::clone(&state);
        let result =
            tokio::task::spawn_blocking(move || apply_services(&task_state, &BTreeSet::new()))
                .await
                .unwrap();
        result.expect_err("route write failure was hidden");
        assert!(state.routes_dirty.load(Ordering::Acquire));

        fs::remove_dir(&routes).unwrap();
        assert!(sync_gateway_routes(&state).await);
        assert!(!state.routes_dirty.load(Ordering::Acquire));
        assert!(gateway_routes(&state.paths).is_empty());
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn database_requests_require_the_serving_phase() {
        let (base, paths, mut project) = project_fixture();
        project.database = leamp_core::Database::Sqlite;
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        state.set_phase(DaemonPhase::Restoring);
        let denied = dispatch(
            Request::DatabaseSnapshotList {
                project: "demo".into(),
            },
            &state,
        )
        .await;
        let Response::Error { code, message } = denied else {
            panic!("database request bypassed the restoration phase");
        };
        assert_eq!(code, "ServiceStartFailed");
        assert!(message.contains("could not finish starting"));
        state.set_phase(DaemonPhase::Serving);
        let allowed = execute(
            Request::DatabaseSnapshotList {
                project: "demo".into(),
            },
            &state,
        )
        .await
        .unwrap();
        assert!(matches!(allowed, Response::Snapshots(_)));
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn status_and_project_list_expose_recovery_projects() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        state
            .running
            .lock()
            .await
            .projects
            .insert("demo".into(), ProjectRuntime::RecoveryNeeded);
        let status = execute(Request::Status, &state).await.unwrap();
        let Response::Status(status) = status else {
            panic!("expected a status response");
        };
        assert_eq!(status.active_projects, 0);
        assert_eq!(status.projects_needing_recovery, vec!["demo".to_owned()]);
        let list = execute(Request::ProjectList, &state).await.unwrap();
        let Response::Projects(items) = list else {
            panic!("expected a project list");
        };
        assert_eq!(items.len(), 1);
        assert!(!items[0].running);
        assert!(items[0].recovery_needed);
        let get = execute(
            Request::ProjectGet {
                name: "demo".into(),
            },
            &state,
        )
        .await
        .unwrap();
        let Response::Project(item) = get else {
            panic!("expected a project response");
        };
        assert!(!item.running);
        assert!(item.recovery_needed);
        assert!(
            doctor(&state)
                .iter()
                .any(|check| check.check == "project recovery" && check.level == "WARNING")
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn doctor_reports_running_projects_with_inactive_services() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        state
            .running
            .lock()
            .await
            .projects
            .insert(project.name.clone(), ProjectRuntime::Running);
        assert!(
            doctor(&state)
                .iter()
                .any(|check| check.check == "project services" && check.level == "WARNING")
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn failed_repair_marks_previously_running_project_for_recovery() {
        let (base, paths, _) = project_fixture();
        let state = test_state(paths);
        state
            .running
            .lock()
            .await
            .projects
            .insert("demo".into(), ProjectRuntime::Running);
        let old = state.running.lock().await.snapshot();
        apply_rollback_state(&state, "demo", &old, false, Ok(()))
            .await
            .expect("rollback transition succeeds");
        let running = state.running.lock().await;
        assert!(!running.contains("demo"));
        assert!(running.needs_recovery("demo"));
        assert!(running.snapshot().is_empty());
        drop(running);

        let (fresh_base, fresh_paths, _) = project_fixture();
        let fresh_state = test_state(fresh_paths);
        fresh_state
            .running
            .lock()
            .await
            .projects
            .insert("fresh".into(), ProjectRuntime::Running);
        apply_rollback_state(
            &fresh_state,
            "fresh",
            &BTreeSet::from(["fresh".into()]),
            true,
            Ok(()),
        )
        .await
        .expect("fresh rollback transition succeeds");
        assert!(!fresh_state.running.lock().await.contains("fresh"));
        assert!(!fresh_state.running.lock().await.needs_recovery("fresh"));
        fs::remove_dir_all(base).unwrap();
        fs::remove_dir_all(fresh_base).unwrap();
    }

    #[tokio::test]
    async fn failed_restore_is_visible_in_status_and_doctor_until_cleared() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let state = test_state(paths.clone());
        state.set_phase(DaemonPhase::Restoring);
        let guard = state.operations.lock().await;
        restore_services(&state, BTreeSet::from(["missing".into()]), guard)
            .await
            .unwrap();
        assert_eq!(state.phase(), DaemonPhase::Serving);
        let Response::Status(status) = execute(Request::Status, &state).await.unwrap() else {
            panic!("expected status response");
        };
        assert!(
            status
                .restore_failures
                .get("missing")
                .is_some_and(|error| error.contains("not found")),
            "{:?}",
            status.restore_failures
        );
        assert!(
            doctor(&state)
                .iter()
                .any(|check| { check.check == "project restore" && check.level == "WARNING" })
        );
        assert!(paths.state.join("restore-failures.json").is_file());
        assert!(load_restore_failures(&paths).contains_key("missing"));
        state.clear_restore_failure("missing");
        let Response::Status(status) = execute(Request::Status, &state).await.unwrap() else {
            panic!("expected status response");
        };
        assert!(status.restore_failures.is_empty());
        assert!(!paths.state.join("restore-failures.json").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn recovery_projects_require_an_explicit_stop_before_start() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        state
            .running
            .lock()
            .await
            .projects
            .insert("demo".into(), ProjectRuntime::RecoveryNeeded);
        let response = dispatch(
            Request::ProjectStart {
                name: "demo".into(),
            },
            &state,
        )
        .await;
        let Response::Error { code, message } = response else {
            panic!("recovery project started without cleanup");
        };
        assert_eq!(code, "ServiceStartFailed");
        assert!(message.contains("needs cleanup"));
        assert!(state.running.lock().await.needs_recovery("demo"));
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn restarting_a_recovery_project_still_requires_an_explicit_stop() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        state
            .running
            .lock()
            .await
            .projects
            .insert("demo".into(), ProjectRuntime::RecoveryNeeded);
        let response = dispatch(
            Request::ProjectRestart {
                name: "demo".into(),
            },
            &state,
        )
        .await;
        let Response::Error { message, .. } = response else {
            panic!("recovery project restarted without cleanup");
        };
        assert!(message.contains("needs cleanup"));
        assert!(state.running.lock().await.needs_recovery("demo"));
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn restarting_a_stopped_project_applies_the_web_port_guard() {
        let (base, paths, mut project) = project_fixture();
        let reserved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = reserved.local_addr().unwrap().port();
        project.web_port = Some(port);
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        let response = dispatch(
            Request::ProjectRestart {
                name: project.name.clone(),
            },
            &state,
        )
        .await;
        let Response::Error { code, message } = response else {
            panic!("restart accepted an occupied web port");
        };
        assert_eq!(code, "InvalidConfiguration");
        assert!(message.contains("already in use"), "{message}");
        assert!(state.running.lock().await.snapshot().is_empty());
        drop(reserved);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn recovery_projects_require_a_stop_before_update() {
        let mut running = RunningState::new();
        running
            .projects
            .insert("demo".into(), ProjectRuntime::RecoveryNeeded);
        assert!(!running.contains("demo"));
        assert!(running.needs_recovery("demo"));
        assert!(running.requires_stop("demo"));
        running
            .projects
            .insert("other".into(), ProjectRuntime::Running);
        assert!(running.requires_stop("other"));
        assert!(!running.requires_stop("missing"));
    }

    #[test]
    fn failed_recovery_persist_keeps_retry_state_and_entries() {
        let (base, paths, _) = project_fixture();
        let file = paths.state.join("active-projects.json");
        fs::create_dir(&file).unwrap();
        let mut running = RunningState::new();
        assert!(
            running
                .mark_recovery(&paths, &BTreeSet::from(["demo".into()]))
                .is_err()
        );
        assert!(running.needs_recovery("demo"));
        assert_eq!(running.persistence, Persistence::RetryNeeded);
        fs::remove_dir(&file).unwrap();
        running.reconcile(&paths).unwrap();
        assert_eq!(running.persistence, Persistence::Committed);
        fs::remove_dir_all(base).unwrap();
    }

    fn gateway_routes(paths: &Paths) -> Vec<GatewayRoute> {
        serde_json::from_slice(&fs::read(paths.runtime.join("gateway-routes.json")).unwrap())
            .unwrap()
    }

    #[test]
    fn ca_status_exposes_incomplete_material_as_invalid() {
        let base = std::env::temp_dir().join(format!("leamp-ca-status-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let missing = ca_status(&paths).unwrap();
        assert!(!missing.exists && missing.valid.is_none());
        let ca = CaPaths::new(&paths);
        ca.ensure_ca().unwrap();
        std::fs::remove_file(&ca.key).unwrap();
        let partial = ca_status(&paths).unwrap();
        assert!(!partial.exists);
        assert_eq!(partial.valid, Some(false));
        let invalid = {
            std::fs::write(&ca.key, b"not a key").unwrap();
            ca_status(&paths).unwrap()
        };
        assert!(invalid.exists);
        assert_eq!(invalid.valid, Some(false));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn stopped_projects_stay_stopped_when_persistence_fails_then_recovers() {
        let (base, paths, _) = project_fixture();
        let file = paths.state.join("active-projects.json");
        fs::create_dir(&file).unwrap();
        let mut running = RunningState::new();
        running.set_committed_after_write(BTreeSet::from(["demo".into()]));
        assert!(running.commit(&paths, BTreeSet::new()).is_err());
        assert!(!running.contains("demo"));
        assert_eq!(running.persistence, Persistence::RetryNeeded);
        fs::remove_dir(&file).unwrap();
        running.reconcile(&paths).unwrap();
        assert_eq!(running.persistence, Persistence::Committed);
        assert!(load_desired_running(&paths).unwrap().is_empty());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn failed_stop_needs_recovery_instead_of_becoming_an_idempotent_start() {
        let (base, paths, _) = project_fixture();
        let mut running = RunningState::new();
        running.set_committed_after_write(BTreeSet::from(["demo".into(), "other".into()]));
        running
            .mark_recovery(&paths, &BTreeSet::from(["demo".into()]))
            .unwrap();
        assert!(!running.contains("demo"));
        assert!(running.needs_recovery("demo"));
        assert!(running.contains("other"));
        assert_eq!(
            load_desired_running(&paths).unwrap(),
            BTreeSet::from(["other".into()])
        );
        running.set_committed_after_write(BTreeSet::from(["demo".into(), "other".into()]));
        assert!(running.contains("demo"));
        assert!(!running.needs_recovery("demo"));
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn shutdown_phase_rejects_new_operations_and_cancels_all_jobs() {
        let (base, paths, _) = project_fixture();
        let state = State {
            paths,
            config: GlobalConfig::default(),
            running: Mutex::new(RunningState::new()),
            operations: Mutex::new(()),
            phase: std::sync::atomic::AtomicU8::new(DaemonPhase::Serving as u8),
            db_proxies: Mutex::new(BTreeMap::new()),
            database_locks: Mutex::new(BTreeMap::new()),
            database_operations: std::sync::Mutex::new(BTreeMap::new()),
            restore_failures: std::sync::Mutex::new(BTreeMap::new()),
            pending_host_sync: std::sync::Mutex::new(BTreeMap::new()),
            cron_jobs: Mutex::new(BTreeMap::new()),
            cron_last_minute: Mutex::new(BTreeMap::new()),
            routes_dirty: AtomicBool::new(false),
            shutdown: watch::channel(false).0,
        };
        let job = tokio::spawn(std::future::pending());
        let cancelled = job.abort_handle();
        state.cron_jobs.lock().await.insert(("demo".into(), 0), job);
        state.set_phase(DaemonPhase::Stopping);
        state.begin_operation().await.unwrap_err();
        cancel_all_cron(&state).await;
        assert!(cancelled.is_finished());
        assert!(state.cron_jobs.lock().await.is_empty());
        state.set_phase(DaemonPhase::Stopped);
        state.begin_operation().await.unwrap_err();
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    fn install_fake_php_runtime(paths: &Paths, version: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let root = paths.data.join("runtimes/php").join(version);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("sbin")).unwrap();
        fs::write(
            root.join("bin/php"),
            format!("#!/bin/sh\nprintf '{version}'"),
        )
        .unwrap();
        fs::write(
            root.join("sbin/php-fpm"),
            format!("#!/bin/sh\nprintf 'PHP {version}.0 (fpm-fcgi)\\n'"),
        )
        .unwrap();
        for path in [root.join("bin/php"), root.join("sbin/php-fpm")] {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn resolution_runs_during_restoration_while_mutations_wait() {
        let (base, paths, mut project) = project_fixture();
        project.php = "8.2".into();
        save_project(&paths, &project).unwrap();
        install_fake_php_runtime(&paths, &project.php);
        let state = test_state(paths);
        state.set_phase(DaemonPhase::Restoring);
        let guard = state.operations.lock().await;
        assert!(
            state.begin_resolution().await.unwrap().is_none(),
            "restoring resolution must not wait for the mutation lock"
        );

        for request in [
            Request::ResolveExecution {
                name: project.name.clone(),
            },
            Request::ResolveExecutionAt {
                path: project.path.join("nested"),
            },
        ] {
            let response = tokio::time::timeout(Duration::from_secs(2), execute(request, &state))
                .await
                .expect("resolution must not wait for restoration")
                .unwrap();
            let Response::Execution(spec) = response else {
                panic!("expected an execution spec");
            };
            assert_eq!(spec.project_name, project.name);
            assert_eq!(spec.project_path, project.path);
        }

        let input = serde_json::from_value(serde_json::json!({
            "path": base.join("added"), "name": "added",
            "hostname": "added.test", "autostart": false
        }))
        .unwrap();
        tokio::time::timeout(
            Duration::from_millis(10),
            execute(Request::ProjectAdd(input), &state),
        )
        .await
        .expect_err("mutations must wait for restoration");

        drop(guard);
        state.set_phase(DaemonPhase::Stopped);
        let rejected = dispatch(
            Request::ResolveExecution {
                name: project.name.clone(),
            },
            &state,
        )
        .await;
        assert!(matches!(rejected, Response::Error { .. }));
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn environment_read_skips_the_mutation_lock_but_respects_the_phase() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        state.set_phase(DaemonPhase::Restoring);
        let guard = state.operations.lock().await;
        let environment = tokio::time::timeout(
            Duration::from_secs(2),
            dispatch(
                Request::ProjectEnvironment {
                    name: project.name.clone(),
                },
                &state,
            ),
        )
        .await
        .expect("a read must not wait for restoration");
        assert!(matches!(environment, Response::Environment(_)));
        state.set_phase(DaemonPhase::Stopping);
        let rejected = dispatch(
            Request::ProjectEnvironment {
                name: project.name.clone(),
            },
            &state,
        )
        .await;
        let Response::Error { message, .. } = rejected else {
            panic!("a stopping daemon must reject reads");
        };
        assert!(message.contains("stopping"), "{message}");
        drop(guard);
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn startup_answers_status_while_mutations_wait_for_restoration() {
        let (base, paths, project) = project_fixture();
        let state = Arc::new(State {
            paths,
            config: GlobalConfig::default(),
            running: Mutex::new(RunningState::new()),
            operations: Mutex::new(()),
            phase: std::sync::atomic::AtomicU8::new(DaemonPhase::Restoring as u8),
            db_proxies: Mutex::new(BTreeMap::new()),
            database_locks: Mutex::new(BTreeMap::new()),
            database_operations: std::sync::Mutex::new(BTreeMap::new()),
            restore_failures: std::sync::Mutex::new(BTreeMap::new()),
            pending_host_sync: std::sync::Mutex::new(BTreeMap::new()),
            cron_jobs: Mutex::new(BTreeMap::new()),
            cron_last_minute: Mutex::new(BTreeMap::new()),
            routes_dirty: AtomicBool::new(false),
            shutdown: watch::channel(false).0,
        });
        let guard = state.operations.lock().await;
        let status = tokio::time::timeout(Duration::from_secs(2), execute(Request::Status, &state))
            .await
            .unwrap()
            .unwrap();
        let Response::Status(status) = status else {
            panic!("expected a status response");
        };
        assert!(!status.ready);
        assert_eq!(status.phase, Some(DaemonPhase::Restoring));
        let input = serde_json::from_value(serde_json::json!({"path":project.path,"name":"queued","hostname":"queued.test","autostart":false})).unwrap();
        let mutation = execute(Request::ProjectAdd(input), &state);
        tokio::pin!(mutation);
        tokio::time::timeout(Duration::from_millis(10), &mut mutation)
            .await
            .unwrap_err();
        assert_eq!(load_projects(&state.paths).unwrap(), Vec::<Project>::new());
        state.set_phase(DaemonPhase::Serving);
        // `ready` is derived from the phase, so leaving restoration is enough;
        // there is no separate flag to keep in sync.
        let status = execute(Request::Status, &state).await.unwrap();
        let Response::Status(status) = status else {
            panic!("expected a status response");
        };
        assert!(status.ready);
        assert_eq!(status.phase, Some(DaemonPhase::Serving));
        drop(guard);
        assert!(matches!(mutation.await.unwrap(), Response::Project(_)));
        assert_eq!(load_projects(&state.paths).unwrap().len(), 1);
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn stopping_cron_only_cancels_the_selected_projects_tasks() {
        let (base, paths, _) = project_fixture();
        let state = State {
            paths,
            config: GlobalConfig::default(),
            running: Mutex::new(RunningState::new()),
            operations: Mutex::new(()),
            phase: std::sync::atomic::AtomicU8::new(DaemonPhase::Serving as u8),
            db_proxies: Mutex::new(BTreeMap::new()),
            database_locks: Mutex::new(BTreeMap::new()),
            database_operations: std::sync::Mutex::new(BTreeMap::new()),
            restore_failures: std::sync::Mutex::new(BTreeMap::new()),
            pending_host_sync: std::sync::Mutex::new(BTreeMap::new()),
            cron_jobs: Mutex::new(BTreeMap::new()),
            cron_last_minute: Mutex::new(BTreeMap::new()),
            routes_dirty: AtomicBool::new(false),
            shutdown: watch::channel(false).0,
        };
        let selected = tokio::spawn(std::future::pending());
        let other = tokio::spawn(std::future::pending());
        let selected_handle = selected.abort_handle();
        let other_handle = other.abort_handle();
        state
            .cron_jobs
            .lock()
            .await
            .extend([(("demo".into(), 0), selected), (("other".into(), 0), other)]);
        cancel_project_cron(&state, "demo").await;
        assert!(selected_handle.is_finished());
        assert!(!other_handle.is_finished());
        assert_eq!(state.cron_jobs.lock().await.len(), 1);
        cancel_project_cron(&state, "other").await;
        assert!(other_handle.is_finished());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn invalid_environment_is_rejected_before_command_execution() {
        let (base, _, mut project) = project_fixture();
        for (key, value) in [
            ("", "x"),
            ("BAD=NAME", "x"),
            ("BAD\nNAME", "x"),
            ("1BAD", "x"),
            ("VALID_NAME", "bad\0value"),
        ] {
            project.environment = BTreeMap::from([(key.into(), value.into())]);
            assert!(project.validate().is_err());
        }
        project.environment =
            BTreeMap::from([("VALID_NAME".into(), "$HOME; literal value".into())]);
        project.validate().unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn port_migration_respects_custom_database_ports_in_the_web_range() {
        let (base, paths, mut project) = project_fixture();
        project.web_port = Some(DATABASE_PORT_START);
        project.database = leamp_core::Database::Mariadb;
        project.database_port = Some(WEB_PORT_START);
        save_project(&paths, &project).unwrap();
        project.id = uuid::Uuid::new_v4();
        project.name = "second".into();
        project.hostname = "second.test".into();
        project.web_port = None;
        project.database_port = None;
        project.database = leamp_core::Database::None;
        save_project(&paths, &project).unwrap();
        ensure_project_ports(&paths).unwrap();
        assert_ne!(
            find_project(&paths, "second").unwrap().web_port,
            Some(WEB_PORT_START)
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn automatic_database_port_skips_the_explicit_web_port() {
        let (base, _, mut project) = project_fixture();
        project.database = leamp_core::Database::Mariadb;
        // Parallel tests can claim the port between the availability scan and
        // the assignment check; retry with a fresh port instead of failing CI.
        let mut attempts = 0;
        loop {
            project.web_port = Some(
                allocate_port(DATABASE_PORT_START, DATABASE_PORT_END, &BTreeSet::new()).unwrap(),
            );
            match assign_project_ports(&[], &mut project) {
                Ok(()) => break,
                Err(error) if attempts < 5 && error.to_string().contains("already in use") => {
                    attempts += 1;
                }
                Err(error) => panic!("{error}"),
            }
        }
        assert_ne!(project.web_port, project.database_port);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn port_resolution_distinguishes_persisted_from_bindable_ports() {
        let (base, _, mut project) = project_fixture();
        project.database = leamp_core::Database::None;
        // A port this process already owns must survive a boot/edit but be
        // rejected when it is being assigned to a newly added project.
        let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = busy.local_addr().unwrap().port();
        project.web_port = Some(port);
        let mut used = BTreeSet::new();
        resolve_project_ports(&mut project, &mut used, PortCheck::Persisted).unwrap();
        assert_eq!(project.web_port, Some(port));
        assert_eq!(used, BTreeSet::from([port]));

        let mut candidate = project.clone();
        let mut free = BTreeSet::new();
        assert!(resolve_project_ports(&mut candidate, &mut free, PortCheck::Available).is_err());

        // A port another project already owns is a conflict in either mode.
        let mut taken = BTreeSet::from([port]);
        assert!(resolve_project_ports(&mut candidate, &mut taken, PortCheck::Persisted).is_err());
        assert_eq!(candidate.web_port, Some(port));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn allocated_database_port_avoids_the_projects_own_web_port() {
        let (base, _, mut project) = project_fixture();
        project.web_port = Some(DATABASE_PORT_START);
        project.database = leamp_core::Database::Mariadb;
        project.database_port = None;
        let mut used = BTreeSet::new();
        resolve_project_ports(&mut project, &mut used, PortCheck::Persisted).unwrap();
        assert_eq!(project.web_port, Some(DATABASE_PORT_START));
        assert!(project.database_port.is_some());
        assert_ne!(project.database_port, project.web_port);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn duplicate_ports_are_reported_before_allocation() {
        let (base, _, mut first) = project_fixture();
        first.web_port = Some(WEB_PORT_START);
        first.database_port = Some(WEB_PORT_START);
        let error = validate_project_ports(&[first.clone()]).unwrap_err();
        assert!(error.to_string().contains("must differ"), "{error}");
        first.database_port = Some(DATABASE_PORT_START);
        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4();
        second.name = "second".into();
        second.hostname = "second.test".into();
        second.database_port = Some(DATABASE_PORT_START + 1);
        second.web_port = Some(WEB_PORT_START);
        let error = validate_project_ports(&[first, second]).unwrap_err();
        assert!(error.to_string().contains("duplicate web port"), "{error}");
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn failed_shutdown_keeps_the_daemon_available() {
        let shutdown = watch::channel(false).0;
        reply(
            &mut tokio::io::sink(),
            Response::Error {
                code: "ServiceStartFailed".into(),
                message: "service stop failed".into(),
            },
            true,
            &shutdown,
        )
        .await
        .unwrap();
        assert!(!*shutdown.borrow());
    }

    #[tokio::test]
    async fn successful_shutdown_finishes_when_the_client_disconnects() {
        let shutdown = watch::channel(false).0;
        let (mut server, client) = tokio::io::duplex(64);
        drop(client);
        reply(
            &mut server,
            Response::Message("stopped".into()),
            true,
            &shutdown,
        )
        .await
        .unwrap_err();
        assert!(
            *shutdown.subscribe().borrow(),
            "late subscribers must observe shutdown too"
        );
    }

    #[test]
    fn active_project_state_roundtrips_with_private_file() {
        let base = std::env::temp_dir().join(format!("leamp-state-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let expected = BTreeSet::from(["first".to_owned(), "second".to_owned()]);
        persist_running(&paths, &expected).unwrap();
        assert_eq!(load_desired_running(&paths).unwrap(), expected);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                fs::metadata(paths.state.join("active-projects.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        };
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cleanup_removes_only_project_runtime_artifacts() {
        use leamp_core::{Cache, Database, NewProject, Profile, SupervisorConfig};

        let base = std::env::temp_dir().join(format!("leamp-cleanup-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let source = base.join("source");
        fs::create_dir_all(source.join("public")).unwrap();
        fs::write(source.join("index.php"), "<?php").unwrap();
        fs::create_dir_all(paths.data.join("projects/demo")).unwrap();
        fs::write(paths.data.join("projects/demo/database.sqlite"), "data").unwrap();
        let project = Project::from_new(
            NewProject {
                path: source.clone(),
                name: Some("demo".into()),
                hostname: Some("demo.test".into()),
                additional_domains: None,
                web_port: Some(9_123),
                database_port: None,
                document_root: Some("public".into()),
                profile: Some(Profile::GenericPhp),
                web_server: Some(WebServer::Nginx),
                php: Some("8.4".into()),
                composer: Some("2".into()),
                node: Some("24".into()),
                database: Some(Database::Sqlite),
                cache: Some(Cache::Redis),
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
        let services = paths.runtime.join("services");
        let shims = services.join("shims/demo");
        fs::create_dir_all(&shims).unwrap();
        fs::write(shims.join("php"), "#!/bin/sh").unwrap();
        let redis_dir = services.join("redis-demo");
        fs::create_dir_all(&redis_dir).unwrap();
        fs::write(redis_dir.join("redis.conf"), "port 0").unwrap();
        let mailpit_dir = services.join("mailpit-demo");
        fs::create_dir_all(&mailpit_dir).unwrap();
        fs::write(mailpit_dir.join("mailpit.db"), "mail").unwrap();
        let redis_config = paths.config.join("generated/redis/demo.conf");
        fs::create_dir_all(redis_config.parent().unwrap()).unwrap();
        fs::write(&redis_config, "port 0").unwrap();
        let logs = paths.state.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let xdebug_dir = logs.join("xdebug/demo");
        fs::create_dir_all(&xdebug_dir).unwrap();
        let log_files = [
            logs.join("demo-cron.log"),
            logs.join("demo-redis.log"),
            logs.join("leamp-project-demo-supervisor.log"),
            logs.join("leamp-project-demo-redis.log"),
            logs.join("leamp-project-demo-mailpit.log"),
        ];
        for log in &log_files {
            fs::write(log, "log").unwrap();
        }
        let pid_files = [
            services.join("leamp-project-demo-supervisor.pid"),
            services.join("leamp-project-demo-redis.pid"),
            services.join("leamp-project-demo-mailpit.pid"),
        ];
        for pid in &pid_files {
            fs::write(pid, "1").unwrap();
        }

        cleanup_project_runtime(&paths, &project);

        assert!(!shims.exists());
        assert!(!redis_dir.exists());
        assert!(!mailpit_dir.exists());
        assert!(!redis_config.exists());
        assert!(!xdebug_dir.exists());
        assert!(log_files.iter().all(|log| !log.exists()));
        assert!(pid_files.iter().all(|pid| !pid.exists()));
        assert_eq!(
            fs::read_to_string(source.join("index.php")).unwrap(),
            "<?php"
        );
        assert_eq!(
            fs::read_to_string(paths.data.join("projects/demo/database.sqlite")).unwrap(),
            "data"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn health_check_rejects_server_errors() {
        assert!(healthy_response(
            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"
        ));
        assert!(healthy_response(b"HTTP/1.0 204 No Content\r\n"));
        assert!(healthy_response(b"HTTP/1.1 302 Found\r\n"));
        assert!(healthy_response(b"HTTP/1.1 401 Unauthorized\r\n"));
        assert!(healthy_response(b"HTTP/1.1 403 Forbidden\r\n"));
        assert!(!healthy_response(b"HTTP/1.1 404 Not Found\r\n"));
        assert!(!healthy_response(b"HTTP/1.1 500 Internal Server Error\r\n"));
        assert!(!healthy_response(b"HTTP/1.1 502 Bad Gateway\r\n"));
        assert!(!healthy_response(b"HTTP/1.1 503 Service Unavailable\r\n"));
        assert!(!healthy_response(b"garbage"));
        assert!(!healthy_response(b""));
        assert!(!healthy_response(b"HTTP/2 200 OK\r\n"));
        assert!(!healthy_response(b"HTTP/1.1 nope Bad\r\n"));
        assert!(!healthy_response(b"HTTP/1.1 200 OK"));
        assert!(!healthy_response(
            format!("HTTP/1.1 200 {}\r\n", "a".repeat(600)).as_bytes()
        ));
    }

    #[tokio::test]
    async fn failed_start_reports_app_status_and_connection_help() {
        let (base, _, mut project) = project_fixture();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        project.web_port = Some(listener.local_addr().unwrap().port());
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            for _ in 0..20 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0u8; 512];
                assert!(socket.read(&mut request).await.unwrap() > 0);
                socket
                    .write_all(b"HTTP/1.1 500 Internal Server Error\r\n\r\n")
                    .await
                    .unwrap();
            }
        });
        let error = health_check(&project).await.unwrap_err().to_string();
        assert!(error.contains("demo returned HTTP 500"), "{error}");
        assert!(error.contains("app's logs"), "{error}");
        assert!(error.contains("leamp env demo"), "{error}");
        server.await.unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn probe_reads_a_fragmented_status_line() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 512];
            assert!(socket.read(&mut request).await.unwrap() > 0);
            socket.write_all(b"HTTP/1.1 20").await.unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            socket
                .write_all(b"0 OK\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        assert_eq!(
            probe_http_status(stream, "example.test").await.unwrap(),
            Some(200)
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn probe_returns_the_failure_status() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 512];
            assert!(socket.read(&mut request).await.unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\n\r\n")
                .await
                .unwrap();
        });
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let status = probe_http_status(stream, "example.test").await.unwrap();
        assert_eq!(status, Some(500));
        assert!(!healthy_status(status.unwrap()));
        server.await.unwrap();
    }

    #[test]
    fn gateway_url_includes_only_nonstandard_ports() {
        assert_eq!(
            gateway_url(
                "demo.test",
                GatewayState {
                    schema_version: 1,
                    bind_address: Ipv4Addr::new(127, 0, 0, 2),
                    https_port: 443,
                }
            ),
            "https://demo.test"
        );
        assert_eq!(
            gateway_url(
                "demo.test",
                GatewayState {
                    schema_version: 1,
                    bind_address: Ipv4Addr::new(127, 0, 0, 2),
                    https_port: 8_443,
                }
            ),
            "https://demo.test:8443"
        );
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn gateway_prefers_a_free_dedicated_loopback_address() {
        let endpoint = choose_gateway_endpoint(
            |address| address == Ipv4Addr::new(127, 0, 0, 4),
            |_, _| false,
        )
        .unwrap();
        assert_eq!(endpoint.bind_address, Ipv4Addr::new(127, 0, 0, 4));
        assert_eq!(endpoint.https_port, GATEWAY_HTTPS_PORT);
    }

    #[test]
    fn gateway_uses_a_high_port_only_after_standard_endpoints_fail() {
        let endpoint =
            choose_gateway_endpoint(|_| false, |_, port| port == GATEWAY_FALLBACK_START + 2)
                .unwrap();
        assert_eq!(endpoint.https_port, GATEWAY_FALLBACK_START + 2);
        assert!(endpoint.bind_address.is_loopback());
    }

    #[test]
    fn port_probe_detects_a_listening_socket() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let endpoint = GatewayState {
            schema_version: 1,
            bind_address: Ipv4Addr::LOCALHOST,
            https_port: port,
        };
        assert!(endpoint_in_use(endpoint));
        drop(listener);
        assert!(!endpoint_in_use(endpoint));
    }

    #[test]
    fn allocate_port_skips_busy_and_reserved_ports() {
        let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let busy_port = busy.local_addr().unwrap().port();
        let reserved = if busy_port == WEB_PORT_START {
            WEB_PORT_START + 1
        } else {
            WEB_PORT_START
        };
        let used = BTreeSet::from([reserved]);
        let chosen = allocate_port(WEB_PORT_START, WEB_PORT_END, &used).unwrap();
        assert_ne!(chosen, busy_port);
        assert!(!used.contains(&chosen));
    }

    #[test]
    fn persist_failure_is_reported_instead_of_silently_ignored() {
        let base = std::env::temp_dir().join(format!("leamp-persist-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(base.join("config")).unwrap();
        fs::create_dir_all(base.join("data")).unwrap();
        fs::create_dir_all(base.join("runtime")).unwrap();
        fs::write(base.join("state"), b"not a directory").unwrap();
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        assert!(persist_running(&paths, &BTreeSet::from(["demo".to_owned()])).is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn rollback_errors_are_combined_with_the_primary_error() {
        let primary = LeampError::Config("primary".into());
        let combined = combine_rollback(
            primary,
            Err(LeampError::Service("compensation failed".into())),
        );
        let message = combined.to_string();
        assert!(message.contains("primary"));
        assert!(message.contains("compensation failed"));
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    #[test]
    fn manifest_php_versions_follows_bundled_components() {
        let component = |name: &str| leamp_core::runtime::RuntimeComponent {
            name: name.into(),
            version: "fixture".into(),
            provider: "fixture".into(),
            source: "fixture".into(),
            sha256: "0".repeat(64),
        };
        let manifest = leamp_core::runtime::RuntimeManifest {
            schema_version: 1,
            target: "ubuntu-fixture-amd64".into(),
            built_at: "1970-01-01T00:00:00Z".into(),
            components: vec![
                component("php-8.5"),
                component("php-8.4"),
                component("php-8.2"),
                component("nginx"),
            ],
        };
        assert_eq!(
            manifest_php_versions(&manifest),
            vec!["8.2".to_owned(), "8.4".to_owned(), "8.5".to_owned()]
        );
        let fallback = leamp_core::runtime::RuntimeManifest {
            components: vec![component("php")],
            ..manifest
        };
        assert_eq!(manifest_php_versions(&fallback), vec!["8.5".to_owned()]);
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    #[test]
    fn runtime_list_reports_bundled_components() {
        use std::os::unix::fs::PermissionsExt as _;

        let base = std::env::temp_dir().join(format!("leamp-diagnostics-{}", uuid::Uuid::new_v4()));
        let root = base.join("runtime");
        let touch = |relative: &str| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"").unwrap();
        };
        for relative in [
            "nginx/sbin/nginx",
            "apache/bin/apache2",
            "composer/2/composer.phar",
            "node/bin/node",
            "node/npm/bin/npm-cli.js",
            "mariadb/bin/mariadbd",
            "mariadb/bin/mariadb-install-db",
            "mariadb/bin/mariadb",
            "mysql/bin/mysqld",
            "mysql/bin/mysql",
            "postgres/bin/postgres",
            "postgres/bin/initdb",
            "postgres/bin/psql",
            "redis/bin/redis-server",
            "redis/bin/redis-cli",
            "mailpit/bin/mailpit",
            "php/8.4/sbin/php-fpm",
            "php/8.4/etc/php.ini",
            "php/8.5/sbin/php-fpm",
            "php/8.5/etc/php.ini",
        ] {
            touch(relative);
        }
        let script = |relative: &str, body: &str| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        };
        script("php/8.4/bin/php", "exit 0");
        script(
            "php/8.5/bin/php",
            "printf '%s\\n' 'PHP Warning: PHP Startup: Unable to load dynamic library' >&2\nexit 0",
        );
        let target = match leamp_core::platform::TrustStore::detect().unwrap() {
            leamp_core::platform::TrustStore::Ubuntu => "ubuntu-fixture-amd64",
            leamp_core::platform::TrustStore::Arch => "arch-fixture-amd64",
        };
        let components: Vec<_> = ["php-8.5", "php-8.4"]
            .into_iter()
            .map(|name| {
                serde_json::json!({
                    "name": name,
                    "version": "fixture",
                    "provider": "fixture",
                    "source": "fixture",
                    "sha256": "0".repeat(64),
                })
            })
            .collect();
        let manifest = serde_json::json!({
            "schema_version": 1,
            "target": target,
            "built_at": "1970-01-01T00:00:00Z",
            "components": components,
        });
        fs::write(root.join("runtime-manifest.json"), manifest.to_string()).unwrap();

        let checks = runtime_diagnostics_for(&RuntimeLayout::from_root(root));
        let names: Vec<_> = checks.iter().map(|check| check.check.as_str()).collect();
        assert_eq!(
            names,
            [
                "runtime source",
                "nginx",
                "Apache",
                "PHP 8.4 CLI/FPM",
                "PHP 8.5 CLI/FPM",
                "Composer 2",
                "Node.js + npm",
                "MariaDB",
                "MySQL",
                "PostgreSQL",
                "Redis",
                "Mailpit",
            ]
        );
        let broken = checks
            .iter()
            .filter(|check| check.level == "ERROR")
            .collect::<Vec<_>>();
        assert_eq!(broken.len(), 1, "{checks:?}");
        assert_eq!(broken[0].check, "PHP 8.5 CLI/FPM");
        assert!(
            broken[0]
                .detail
                .contains("PHP configuration failed to load"),
            "{:?}",
            broken[0]
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    #[test]
    fn php_diagnostic_reports_a_missing_php_ini() {
        let base = std::env::temp_dir().join(format!("leamp-php-ini-{}", uuid::Uuid::new_v4()));
        let root = base.join("runtime");
        for relative in ["php/8.4/bin/php", "php/8.4/sbin/php-fpm"] {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"").unwrap();
        }
        let diagnostic = php_diagnostic(&RuntimeLayout::from_root(root), "8.4");
        assert_eq!(diagnostic.level, "ERROR");
        assert_eq!(diagnostic.check, "PHP 8.4 CLI/FPM");
        assert!(diagnostic.detail.contains("PHP configuration is missing"));
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn runtime_list_reports_bundled_components() {
        let checks = runtime_diagnostics();
        assert_eq!(checks.len(), 11);
        assert_eq!(checks[0].check, "runtime source");
        let names: Vec<_> = checks.iter().skip(1).map(|c| c.check.as_str()).collect();
        assert_eq!(
            names,
            [
                "nginx",
                "Apache",
                if cfg!(windows) {
                    "PHP 8.5 CLI/CGI"
                } else {
                    "PHP 8.5 CLI/FPM"
                },
                "Composer 2",
                "Node.js + npm",
                "MariaDB",
                "MySQL",
                "PostgreSQL",
                "Redis",
                "Mailpit"
            ]
        );
    }

    #[tokio::test]
    async fn project_add_publishes_routes_for_additional_domains_and_rejects_conflicts() {
        let (base, paths, _) = project_fixture();
        let source = base.join("added-extra");
        fs::create_dir(&source).unwrap();
        let state = test_state(paths);
        let input = serde_json::from_value(serde_json::json!({
            "path": source,
            "name": "added-extra",
            "hostname": "added-extra.test",
            "additional_domains": ["alias.added-extra.test"],
            "autostart": false
        }))
        .unwrap();
        let response = execute(Request::ProjectAdd(input), &state).await.unwrap();
        let Response::Project(status) = response else {
            panic!("expected a project response");
        };
        assert_eq!(
            status.project.additional_domains,
            ["alias.added-extra.test"]
        );
        let routes = gateway_routes(&state.paths);
        assert_eq!(routes.len(), 2);
        assert!(
            routes
                .iter()
                .any(|route| route.hostname == "added-extra.test")
        );
        let alias = routes
            .iter()
            .find(|route| route.hostname == "alias.added-extra.test")
            .unwrap();
        assert_eq!(
            alias.certificate_hostname.as_deref(),
            Some("added-extra.test")
        );
        assert!(
            state
                .paths
                .data
                .join("certs/sites/added-extra.test.crt")
                .is_file()
        );

        let other_source = base.join("other-site");
        fs::create_dir(&other_source).unwrap();
        let conflicting = serde_json::from_value(serde_json::json!({
            "path": other_source,
            "name": "other-site",
            "hostname": "other-site.test",
            "additional_domains": ["alias.added-extra.test"],
            "autostart": false
        }))
        .unwrap();
        let response = dispatch(Request::ProjectAdd(conflicting), &state).await;
        let Response::Error { code, .. } = response else {
            panic!("conflicting additional domain was accepted");
        };
        assert_eq!(code, "DomainConflict");
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one lifecycle test covers preview, denial, apply, remove and rollback"
    )]
    async fn cms_connection_requests_preview_apply_backup_remove_and_rollback() {
        let (base, paths, mut project) = project_fixture();
        let original = "<?php\ndefine( 'DB_NAME', 'old' );\ndefine( 'DB_USER', 'old' );\ndefine( 'DB_PASSWORD', 'old' );\ndefine( 'DB_HOST', 'localhost' );\n/* That\'s all, stop editing! Happy publishing. */\nrequire_once ABSPATH . 'wp-settings.php';\n";
        fs::write(project.path.join("wp-config.php"), original).unwrap();
        project.profile = leamp_core::Profile::Wordpress;
        project.database = leamp_core::Database::Mariadb;
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);

        let preview = execute(
            Request::CmsConnectionPreview {
                project: project.name.clone(),
            },
            &state,
        )
        .await
        .unwrap();
        let Response::CmsConnection(report) = preview else {
            panic!("expected a CMS report");
        };
        assert!(report.applicable);
        assert!(!report.applied);
        assert!(!report.backup_available);

        let denied = dispatch(
            Request::CmsConnectionApply {
                project: project.name.clone(),
                confirm: false,
            },
            &state,
        )
        .await;
        let Response::Error { code, .. } = denied else {
            panic!("apply without confirmation was accepted");
        };
        assert_eq!(code, "InvalidConfiguration");
        assert_eq!(
            fs::read_to_string(project.path.join("wp-config.php")).unwrap(),
            original
        );

        let applied = execute(
            Request::CmsConnectionApply {
                project: project.name.clone(),
                confirm: true,
            },
            &state,
        )
        .await
        .unwrap();
        let Response::CmsConnection(report) = applied else {
            panic!("expected a CMS report");
        };
        assert!(report.applied);
        assert!(report.backup_available);
        let content = fs::read_to_string(project.path.join("wp-config.php")).unwrap();
        assert!(content.contains(leamp_core::cms::BEGIN_MARKER));
        assert!(
            state
                .paths
                .data
                .join("cms-connections")
                .join(project.id.to_string())
                .join("original")
                .is_file()
        );

        let removed = execute(
            Request::CmsConnectionRemove {
                project: project.name.clone(),
                confirm: true,
            },
            &state,
        )
        .await
        .unwrap();
        let Response::CmsConnection(report) = removed else {
            panic!("expected a CMS report");
        };
        assert!(!report.applied);
        assert!(report.backup_available);
        assert_eq!(
            fs::read_to_string(project.path.join("wp-config.php")).unwrap(),
            original
        );

        execute(
            Request::CmsConnectionApply {
                project: project.name.clone(),
                confirm: true,
            },
            &state,
        )
        .await
        .unwrap();
        fs::write(project.path.join("wp-config.php"), "manual change").unwrap();
        let rolled_back = execute(
            Request::CmsConnectionRollback {
                project: project.name.clone(),
                confirm: true,
            },
            &state,
        )
        .await
        .unwrap();
        let Response::CmsConnection(report) = rolled_back else {
            panic!("expected a CMS report");
        };
        assert!(!report.applied);
        assert_eq!(
            fs::read_to_string(project.path.join("wp-config.php")).unwrap(),
            original
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn xdebug_status_reports_overrides_and_noop_set_preserves_state() {
        let (base, paths, mut project) = project_fixture();
        project
            .environment
            .insert("XDEBUG_MODE".into(), "off".into());
        save_project(&paths, &project).unwrap();
        let state = test_state(paths);
        let status = execute(
            Request::XdebugStatus {
                project: project.name.clone(),
            },
            &state,
        )
        .await
        .unwrap();
        let Response::Xdebug(xdebug) = status else {
            panic!("expected an Xdebug response");
        };
        assert!(xdebug.enabled);
        assert!(!xdebug.effective_enabled);
        assert_eq!(xdebug.effective_mode, "off");
        assert!(
            xdebug
                .diagnostics
                .iter()
                .any(|item| item.check == "Xdebug mode" && item.level == "WARNING")
        );

        let noop = execute(
            Request::XdebugSet {
                project: project.name.clone(),
                action: leamp_core::XdebugAction::On,
            },
            &state,
        )
        .await
        .unwrap();
        let Response::Xdebug(status) = noop else {
            panic!("expected an Xdebug response");
        };
        assert!(status.enabled);
        assert_eq!(status.effective_mode, "off");
        fs::remove_dir_all(base).unwrap();
    }
    #[tokio::test]
    async fn persisted_restore_failures_and_pending_host_sync_survive_restart_planning() {
        let (base, paths, project) = project_fixture();
        save_project(&paths, &project).unwrap();
        persist_running(&paths, &BTreeSet::from(["demo".to_string()])).unwrap();
        let state = test_state(paths.clone());
        state.record_restore_failure("demo", &LeampError::Service("port busy".into()));
        state.record_pending_host_sync("demo", "sync hosts first");
        assert!(paths.state.join("restore-failures.json").is_file());
        assert!(paths.state.join("pending-host-sync.json").is_file());

        let Response::Project(status) = execute(
            Request::ProjectGet {
                name: "demo".into(),
            },
            &state,
        )
        .await
        .unwrap() else {
            panic!("expected project response");
        };
        assert!(status.restart_pending);
        let Response::Projects(list) = execute(Request::ProjectList, &state).await.unwrap() else {
            panic!("expected projects response");
        };
        assert!(list[0].restart_pending);

        let plan = prepare_restore_plan(&state.paths).unwrap();
        assert!(plan.restore.contains("demo"));
        assert!(
            plan.failures
                .get("demo")
                .is_some_and(|error| error.contains("port busy")),
            "{:?}",
            plan.failures
        );
        assert_eq!(
            plan.pending_host_sync.get("demo").map(String::as_str),
            Some("sync hosts first")
        );

        let stopped = dispatch(
            Request::ProjectStop {
                name: "demo".into(),
            },
            &state,
        )
        .await;
        assert!(matches!(stopped, Response::Message(_)));
        assert!(!load_restore_failures(&state.paths).contains_key("demo"));
        assert!(!load_pending_host_sync(&state.paths).contains_key("demo"));
        assert!(!paths.state.join("restore-failures.json").exists());
        assert!(!paths.state.join("pending-host-sync.json").exists());

        state.record_restore_failure("ghost", &LeampError::Service("gone".into()));
        let plan = prepare_restore_plan(&state.paths).unwrap();
        assert!(!plan.failures.contains_key("ghost"));
        assert!(!load_restore_failures(&state.paths).contains_key("ghost"));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn doctor_reports_corrupt_service_secrets() {
        let (base, paths, _) = project_fixture();
        let state = test_state(paths.clone());
        let bad_secret = paths
            .data
            .join("databases/projects/00000000-0000-0000-0000-000000000001.toml");
        fs::create_dir_all(bad_secret.parent().unwrap()).unwrap();
        fs::write(&bad_secret, "schema_version = [").unwrap();
        let checks = doctor(&state);
        assert!(
            checks.iter().any(|check| {
                check.check == "service secrets"
                    && check.level == "ERROR"
                    && check
                        .detail
                        .contains("00000000-0000-0000-0000-000000000001.toml")
            }),
            "{checks:?}"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn successful_shutdown_records_clean_marker_and_preflight_clears_it() {
        let (base, paths, _) = project_fixture();
        let state = test_state(paths.clone());
        let response = dispatch(Request::Shutdown, &state).await;
        assert!(matches!(response, Response::Message(_)));
        assert!(leamp_core::shutdown_completed_cleanly(&state.paths));
        assert_eq!(state.phase(), DaemonPhase::Stopped);
        preflight_persisted_state(&state.paths);
        assert!(!leamp_core::shutdown_completed_cleanly(&state.paths));
        fs::remove_dir_all(base).unwrap();
    }
}
