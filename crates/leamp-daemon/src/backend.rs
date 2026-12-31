//! Starts and stops managed services with the native process supervisor.
//!
//! Linux uses transient systemd user units; macOS uses launchd for the HTTPS
//! gateway (so it can own port 443) and daemon-owned child processes for the
//! remaining services.
//!
//! Unit tests use an inert backend so they never stop or inspect the developer's
//! live services. Native lifecycle tests call the platform modules directly;
//! full service integration is exercised by the acceptance suite.

use leamp_core::{LeampError, Result, runtime::RuntimeLayout};
use std::{collections::BTreeMap, path::Path};

#[cfg(any(test, windows, target_os = "macos"))]
#[path = "backend_identity.rs"]
mod identity;

/// Restarts (or starts) one managed service.
///
/// # Errors
///
/// Returns an error when the executable is missing or the service manager fails.
pub fn start_or_restart(unit: &str, executable: &Path, args: &[&str]) -> Result<()> {
    if !executable.is_file() {
        return Err(LeampError::RuntimeNotInstalled(
            executable.display().to_string(),
        ));
    }
    #[cfg(test)]
    {
        let _ = (unit, args);
        Ok(())
    }
    #[cfg(not(test))]
    {
        #[cfg(target_os = "macos")]
        {
            macos::start_or_restart(unit, executable, args)
        }
        #[cfg(windows)]
        {
            windows::start_or_restart(unit, executable, args)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::start_or_restart(unit, executable, args)
        }
    }
}

/// Starts a restart-on-exit worker inside the project directory.
///
/// # Errors
///
/// Returns an error when the worker cannot be supervised.
pub fn start_supervised(
    unit: &str,
    description: &str,
    working_directory: &Path,
    executable: &Path,
    worker_args: &[String],
    library_path: &str,
    environment: &BTreeMap<String, String>,
) -> Result<()> {
    if !executable.is_file() {
        return Err(LeampError::RuntimeNotInstalled(
            executable.display().to_string(),
        ));
    }
    #[cfg(test)]
    {
        let _ = (
            unit,
            description,
            working_directory,
            worker_args,
            library_path,
            environment,
        );
        Ok(())
    }
    #[cfg(not(test))]
    {
        #[cfg(target_os = "macos")]
        {
            let _ = (description, library_path);
            macos::start_supervised(
                unit,
                working_directory,
                executable,
                worker_args,
                environment,
            )
        }
        #[cfg(windows)]
        {
            let _ = description;
            windows::start_supervised(
                unit,
                working_directory,
                executable,
                worker_args,
                library_path,
                environment,
            )
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::start_supervised(
                unit,
                description,
                working_directory,
                executable,
                worker_args,
                library_path,
                environment,
            )
        }
    }
}

/// Stops one managed service if it is running.
///
/// # Errors
///
/// Returns an error when the service manager fails.
#[cfg_attr(
    test,
    allow(
        clippy::unnecessary_wraps,
        reason = "the inert unit-test backend always succeeds while the production backend can fail"
    )
)]
pub fn stop(unit: &str) -> Result<()> {
    #[cfg(test)]
    {
        let _ = unit;
        Ok(())
    }
    #[cfg(not(test))]
    {
        #[cfg(target_os = "macos")]
        {
            macos::stop(unit)
        }
        #[cfg(windows)]
        {
            windows::stop(unit)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::stop(unit)
        }
    }
}

/// Stops several managed services, batching native stop requests where possible.
///
/// Linux sends one `systemctl stop` job for every loaded unit instead of
/// spawning `systemctl show` and `systemctl stop` once per unit. Other
/// platforms fall back to stopping each unit in turn.
///
/// # Errors
///
/// Returns an error when the service manager fails to stop one or more units.
#[cfg(test)]
#[cfg_attr(
    test,
    allow(
        clippy::unnecessary_wraps,
        reason = "the inert unit-test backend always succeeds while the production backend can fail"
    )
)]
pub fn stop_many(units: &std::collections::BTreeSet<String>) -> Result<()> {
    let _ = units;
    Ok(())
}

/// Stops several managed services on Linux in one systemd transaction.
///
/// # Errors
///
/// Returns an error when systemd cannot inspect or stop the loaded units.
#[cfg(all(unix, not(target_os = "macos"), not(test)))]
pub fn stop_many(units: &std::collections::BTreeSet<String>) -> Result<()> {
    linux::stop_many(units)
}

/// Stops several managed services sequentially on macOS and Windows.
///
/// # Errors
///
/// Returns an error listing every unit that could not be stopped.
#[cfg(all(any(target_os = "macos", windows), not(test)))]
pub fn stop_many(units: &std::collections::BTreeSet<String>) -> Result<()> {
    let mut failures = Vec::new();
    for unit in units {
        let result = {
            #[cfg(target_os = "macos")]
            {
                macos::stop(unit)
            }
            #[cfg(windows)]
            {
                windows::stop(unit)
            }
        };
        if let Err(error) = result {
            failures.push(format!("stop {unit}: {error}"));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(LeampError::Service(failures.join("; ")))
    }
}

/// Discovers project service ownership independently of project configuration.
///
/// # Errors
/// Returns an error if the native service inventory cannot be read.
#[cfg_attr(
    test,
    allow(
        clippy::unnecessary_wraps,
        reason = "the inert unit-test backend always succeeds while the production backend can fail"
    )
)]
pub fn project_units(paths: &leamp_core::Paths) -> Result<std::collections::BTreeSet<String>> {
    #[cfg(test)]
    {
        let _ = paths;
        Ok(std::collections::BTreeSet::new())
    }
    #[cfg(not(test))]
    {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = paths;
            let output = std::process::Command::new("systemctl")
                .args([
                    "--user",
                    "list-units",
                    "--all",
                    "--type=service",
                    "--plain",
                    "--no-legend",
                    "leamp-project-*",
                    "localweb-project-*",
                ])
                .output()?;
            if !output.status.success() {
                return Err(LeampError::Service(format!(
                    "cannot inventory project services: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            Ok(String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| line.split_whitespace().next())
                .filter_map(project_unit_name)
                .map(str::to_owned)
                .collect())
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            let directory = paths.runtime.join("services");
            if !directory.exists() {
                return Ok(std::collections::BTreeSet::new());
            }
            let mut units = std::collections::BTreeSet::new();
            for entry in std::fs::read_dir(directory)? {
                let name = entry?.file_name();
                if let Some(unit) = name
                    .to_str()
                    .and_then(|name| name.strip_suffix(".pid"))
                    .and_then(project_unit_name)
                {
                    units.insert(unit.to_owned());
                }
            }
            Ok(units)
        }
    }
}

fn project_unit_name(name: &str) -> Option<&str> {
    let unit = name.strip_suffix(".service").unwrap_or(name);
    let project = unit
        .strip_prefix("leamp-project-")
        .or_else(|| unit.strip_prefix("localweb-project-"))?;
    let project = ["-redis", "-mailpit", "-supervisor"]
        .iter()
        .find_map(|suffix| project.strip_suffix(suffix))?;
    leamp_core::validate_name(project).ok()?;
    Some(unit)
}

/// Reports whether a transient service unit has already exited.
///
/// A failed `systemd-run --collect` unit can disappear or settle into a failed
/// state while its service is still waiting for a listener. Detecting that
/// avoids waiting the full readiness timeout for a process that is gone.
#[must_use]
pub fn unit_exited(unit: &str) -> bool {
    #[cfg(test)]
    {
        let _ = unit;
        false
    }
    #[cfg(not(test))]
    {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::unit_exited(unit)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            let _ = unit;
            false
        }
    }
}

/// Returns bounded native service-manager state for startup diagnostics.
#[must_use]
pub fn unit_diagnostic_state(unit: &str) -> String {
    #[cfg(test)]
    {
        let _ = unit;
        String::new()
    }
    #[cfg(not(test))]
    {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::diagnostic_state(unit)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            let _ = unit;
            String::new()
        }
    }
}

/// Returns the most recent journal lines for a native service unit.
#[must_use]
pub fn unit_journal_tail(unit: &str, lines: usize) -> String {
    #[cfg(test)]
    {
        let _ = (unit, lines);
        String::new()
    }
    #[cfg(not(test))]
    {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::journal_tail(unit, lines)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            let _ = (unit, lines);
            String::new()
        }
    }
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn systemd_property<'a>(output: &'a str, name: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == name).then_some(value.trim())
    })
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn systemd_loaded_units<'a>(units: &[&'a str], output: &str) -> Option<Vec<&'a str>> {
    let states = output
        .lines()
        .filter_map(|line| line.strip_prefix("LoadState="))
        .collect::<Vec<_>>();
    if states.len() != units.len() {
        return None;
    }
    Some(
        units
            .iter()
            .zip(states)
            .filter_map(|(unit, state)| {
                (state != "not-found" && !state.is_empty()).then_some(*unit)
            })
            .collect(),
    )
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn systemd_unit_exited_from_show(output: &str) -> bool {
    if systemd_property(output, "LoadState") == Some("not-found") {
        return true;
    }
    matches!(
        systemd_property(output, "ActiveState"),
        Some("failed" | "inactive" | "dead")
    ) || matches!(
        systemd_property(output, "SubState"),
        Some("failed" | "dead")
    )
}

/// Reports whether a managed service is currently running.
#[must_use]
pub fn is_active(unit: &str) -> bool {
    #[cfg(test)]
    {
        let _ = unit;
        false
    }
    #[cfg(not(test))]
    {
        #[cfg(target_os = "macos")]
        {
            macos::is_active(unit)
        }
        #[cfg(windows)]
        {
            windows::is_active(unit)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::is_active(unit)
        }
    }
}

/// Waits until a just-started service is stably active.
///
/// # Errors
///
/// Returns an error when the service exits during the settling window.
#[cfg_attr(
    test,
    allow(
        clippy::unnecessary_wraps,
        reason = "the inert unit-test backend always succeeds while the production backend can fail"
    )
)]
pub fn wait_active(unit: &str, service: &str) -> Result<()> {
    #[cfg(test)]
    {
        let _ = (unit, service);
        Ok(())
    }
    #[cfg(not(test))]
    {
        #[cfg(target_os = "macos")]
        {
            macos::wait_active(unit, service)
        }
        #[cfg(windows)]
        {
            windows::wait_active(unit, service)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            linux::wait_active(unit, service)
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    use super::{BTreeMap, LeampError, Path, Result, RuntimeLayout};
    #[cfg(not(test))]
    use super::{systemd_loaded_units, systemd_unit_exited_from_show};
    #[cfg(not(test))]
    use std::collections::BTreeSet;
    use std::{
        ffi::OsString,
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    #[cfg(not(test))]
    pub(super) fn unit_exited(unit: &str) -> bool {
        Command::new("systemctl")
            .args([
                "--user",
                "show",
                "--property=LoadState",
                "--property=ActiveState",
                "--property=SubState",
                unit,
            ])
            .output()
            .is_ok_and(|output| {
                output.status.success()
                    && systemd_unit_exited_from_show(&String::from_utf8_lossy(&output.stdout))
            })
    }

    #[cfg(not(test))]
    pub(super) fn diagnostic_state(unit: &str) -> String {
        Command::new("systemctl")
            .args([
                "--user",
                "show",
                "--property=LoadState",
                "--property=ActiveState",
                "--property=SubState",
                "--property=Result",
                "--property=ExecMainCode",
                "--property=ExecMainStatus",
                unit,
            ])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default()
    }

    #[cfg(not(test))]
    pub(super) fn journal_tail(unit: &str, lines: usize) -> String {
        Command::new("journalctl")
            .args([
                "--user",
                "-u",
                unit,
                "--no-pager",
                "-o",
                "short-iso",
                "-n",
                &lines.to_string(),
            ])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default()
    }

    pub(super) fn start_or_restart(unit: &str, executable: &Path, args: &[&str]) -> Result<()> {
        // A restart keeps the old transient ExecStart and environment. Recreate
        // the unit so changed executable paths and gateway arguments apply.
        stop(unit)?;
        let name = format!("--unit={unit}");
        let executable = executable
            .to_str()
            .ok_or_else(|| LeampError::Config("non-UTF-8 executable path".into()))?;
        let mut command = Command::new("systemd-run");
        let library_path = format!(
            "--setenv=LD_LIBRARY_PATH={}",
            RuntimeLayout::discover().library_path()
        );
        command.args([
            "--user",
            "--expand-environment=no",
            &name,
            "--collect",
            "--property=StartLimitIntervalSec=0",
        ]);
        // The gateway keeps its file capability: both NoNewPrivileges
        // and PrivateTmp (via a user namespace) would neutralise it.
        if matches!(unit, "leamp-gateway" | "localweb-gateway") {
            // The supervisor must recreate the HTTPS endpoint after a crash,
            // exactly like worker units do.
            command.args(gateway_restart_properties());
        } else {
            command.arg("--property=NoNewPrivileges=yes");
            command.arg("--property=PrivateTmp=yes");
        }
        command.arg(&library_path);
        for (key, value) in RuntimeLayout::discover().imagemagick_environment() {
            command.arg(format!("--setenv={key}={value}"));
        }
        for key in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_RUNTIME_DIR",
            "LEAMP_RUNTIME_ROOT",
            "LOCALWEB_RUNTIME_ROOT",
        ] {
            if let Some(value) = std::env::var_os(key) {
                let mut argument = OsString::from(format!("--setenv={key}="));
                argument.push(value);
                command.arg(argument);
            }
        }
        command.args(["--", executable]);
        command.args(args);
        let output = command.output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "systemd-run {unit}: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(())
    }

    pub(super) fn start_supervised(
        unit: &str,
        description: &str,
        working_directory: &Path,
        executable: &Path,
        worker_args: &[String],
        library_path: &str,
        environment: &BTreeMap<String, String>,
    ) -> Result<()> {
        let arguments = supervisor_systemd_args(
            unit,
            description,
            working_directory,
            executable,
            worker_args,
            library_path,
            environment,
        );
        let output = Command::new("systemd-run").args(arguments).output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "systemd-run {unit}: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        wait_active(unit, "background worker")
    }

    pub(super) fn stop(unit: &str) -> Result<()> {
        let output = Command::new("systemctl")
            .args(["--user", "show", "--property=LoadState", "--value", unit])
            .output()?;
        if String::from_utf8_lossy(&output.stdout).trim() == "not-found" {
            return Ok(());
        }
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "cannot inspect systemd unit {unit}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        // is-active is false during RestartSec, when a worker still has a
        // pending restart. Stop every loaded unit to cancel that job as well.
        run_command("systemctl", &["--user", "stop", unit])
    }

    #[cfg(not(test))]
    pub(super) fn stop_many(units: &BTreeSet<String>) -> Result<()> {
        if units.is_empty() {
            return Ok(());
        }
        let output = Command::new("systemctl")
            .args(["--user", "show", "--property=LoadState", "--"])
            .args(units)
            .output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "cannot inspect systemd units: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let names = units.iter().map(String::as_str).collect::<Vec<_>>();
        let Some(loaded) = systemd_loaded_units(&names, &stdout) else {
            // Unexpected output shape: fall back to the proven per-unit path.
            for unit in units {
                stop(unit)?;
            }
            return Ok(());
        };
        if loaded.is_empty() {
            return Ok(());
        }
        let output = Command::new("systemctl")
            .args(["--user", "stop", "--"])
            .args(&loaded)
            .output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "systemctl --user stop: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    }

    pub(super) fn is_active(unit: &str) -> bool {
        Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", unit])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    pub(super) fn wait_active(unit: &str, service: &str) -> Result<()> {
        for _ in 0..20 {
            if is_active(unit) {
                thread::sleep(Duration::from_millis(200));
                if is_active(unit) {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(LeampError::Service(format!(
            "{service} did not remain active in {unit}; inspect it with `journalctl --user -u {unit}`"
        )))
    }

    fn run_command(program: &str, args: &[&str]) -> Result<()> {
        let output = Command::new(program).args(args).output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "{program} {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(())
    }

    fn gateway_restart_properties() -> &'static [&'static str] {
        &["--property=Restart=always", "--property=RestartSec=2s"]
    }

    fn supervisor_systemd_args(
        unit: &str,
        description: &str,
        working_directory: &Path,
        executable: &Path,
        worker_args: &[String],
        library_path: &str,
        environment: &BTreeMap<String, String>,
    ) -> Vec<OsString> {
        let mut arguments = vec![
            OsString::from("--user"),
            OsString::from("--expand-environment=no"),
            OsString::from(format!("--unit={unit}")),
            OsString::from("--collect"),
            OsString::from(format!("--description=LEAMP worker for {description}")),
            OsString::from(format!(
                "--working-directory={}",
                working_directory.display()
            )),
            OsString::from("--property=NoNewPrivileges=yes"),
            OsString::from("--property=PrivateTmp=yes"),
            OsString::from("--property=Restart=always"),
            OsString::from("--property=RestartSec=2s"),
            OsString::from("--property=StartLimitIntervalSec=30s"),
            OsString::from("--property=StartLimitBurst=5"),
            OsString::from("--property=KillMode=control-group"),
        ];
        arguments.extend(
            environment
                .iter()
                .map(|(key, value)| OsString::from(format!("--setenv={key}={value}"))),
        );
        arguments.push(OsString::from(format!(
            "--setenv=LD_LIBRARY_PATH={library_path}"
        )));
        arguments.push(OsString::from(format!(
            "--setenv=LEAMP_PROJECT={description}"
        )));
        arguments.push(OsString::from(format!(
            "--setenv=LOCALWEB_PROJECT={description}"
        )));
        arguments.push(OsString::from("--"));
        arguments.push(executable.as_os_str().to_owned());
        arguments.extend(worker_args.iter().map(OsString::from));
        arguments
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct TestUnit(String);

        impl Drop for TestUnit {
            fn drop(&mut self) {
                let _ = stop(&self.0);
            }
        }

        #[test]
        #[ignore = "requires a systemd user session; creates only a temporary audit unit"]
        fn native_systemd_replaces_arguments_and_preserves_dollar_literals() {
            let unit = TestUnit(format!("leamp-audit-{}", uuid::Uuid::new_v4().simple()));
            let root = std::env::current_dir()
                .unwrap()
                .join("target")
                .join(&unit.0);
            std::fs::create_dir_all(&root).unwrap();
            let output = root.join("argv");
            let script = "import pathlib,sys,time; pathlib.Path(sys.argv[1]).write_text(sys.argv[2]); time.sleep(30)";
            for value in ["$HOME ${HOME} spaces; %literal", "updated arguments"] {
                start_or_restart(
                    &unit.0,
                    Path::new("/usr/bin/python3"),
                    &["-c", script, output.to_str().unwrap(), value],
                )
                .unwrap();
                for _ in 0..100 {
                    if std::fs::read_to_string(&output).is_ok_and(|text| text == value) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                assert_eq!(std::fs::read_to_string(&output).unwrap(), value);
            }
            stop(&unit.0).unwrap();
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        #[ignore = "requires a systemd user session; creates only a temporary audit unit"]
        fn native_systemd_stop_cancels_a_pending_worker_restart() {
            let unit = TestUnit(format!("leamp-audit-{}", uuid::Uuid::new_v4().simple()));
            let output = Command::new("systemd-run")
                .args([
                    "--user",
                    "--collect",
                    &format!("--unit={}", unit.0),
                    "--property=Restart=always",
                    "--property=RestartSec=60s",
                    "/bin/false",
                ])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let substate = || {
                let output = Command::new("systemctl")
                    .args(["--user", "show", "--property=SubState", "--value", &unit.0])
                    .output()
                    .unwrap();
                String::from_utf8_lossy(&output.stdout).trim().to_owned()
            };
            for _ in 0..100 {
                if substate() == "auto-restart" {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(substate(), "auto-restart");
            assert!(!is_active(&unit.0));
            stop(&unit.0).unwrap();
            assert_ne!(substate(), "auto-restart");
            assert!(!is_active(&unit.0));
        }

        #[test]
        #[ignore = "requires a systemd user session; creates only a temporary audit worker"]
        fn native_worker_preserves_environment_and_restarts_clean_exits() {
            let unit = TestUnit(format!("leamp-audit-{}", uuid::Uuid::new_v4().simple()));
            let root = std::env::temp_dir().join(format!("lw worker {}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&root).unwrap();
            let script = "import os,time; open('marker','a').write(os.environ['AUDIT_MARKER']+'\\n'); time.sleep(0.6)";
            let marker = "$HOME; literal value";
            start_supervised(
                &unit.0,
                "demo",
                &root,
                Path::new("/usr/bin/python3"),
                &["-c".into(), script.into()],
                "",
                &BTreeMap::from([("AUDIT_MARKER".into(), marker.into())]),
            )
            .unwrap();
            let file = root.join("marker");
            for _ in 0..200 {
                if std::fs::read_to_string(&file).is_ok_and(|value| value.lines().count() >= 2) {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            stop(&unit.0).unwrap();
            let value = std::fs::read_to_string(file).unwrap();
            assert!(
                value.lines().count() >= 2,
                "worker did not restart after exit 0"
            );
            assert!(value.lines().all(|line| line == marker));
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn gateway_units_restart_after_exit() {
            assert!(gateway_restart_properties().contains(&"--property=Restart=always"));
            assert!(gateway_restart_properties().contains(&"--property=RestartSec=2s"));
        }

        #[test]
        fn supervisor_arguments_never_pass_through_a_shell() {
            let arguments = supervisor_systemd_args(
                "leamp-project-demo-supervisor",
                "demo",
                Path::new("/tmp/demo project"),
                Path::new("/usr/bin/php8.5"),
                &["artisan".into(), "queue:work; touch /tmp/unsafe".into()],
                "/usr/lib/leamp/runtime/lib",
                &BTreeMap::from([("AUDIT_MARKER".into(), "$HOME; literal".into())]),
            );
            assert!(!arguments.iter().any(|argument| argument == "sh"));
            assert!(!arguments.iter().any(|argument| argument == "-c"));
            assert!(
                arguments
                    .iter()
                    .any(|argument| argument == "--setenv=AUDIT_MARKER=$HOME; literal")
            );
            assert!(
                arguments
                    .iter()
                    .any(|argument| argument == "--expand-environment=no")
            );
            assert!(
                arguments
                    .iter()
                    .any(|argument| argument == "queue:work; touch /tmp/unsafe")
            );
            assert!(
                arguments
                    .iter()
                    .any(|argument| argument == "--property=Restart=always")
            );
            assert!(
                arguments
                    .iter()
                    .any(|argument| argument == "--property=StartLimitBurst=5")
            );
            assert!(
                arguments
                    .iter()
                    .any(|argument| argument == "--working-directory=/tmp/demo project")
            );
        }
    }
}

#[cfg(windows)]
#[cfg_attr(
    test,
    allow(
        dead_code,
        reason = "platform implementations are bypassed by the inert unit-test backend"
    )
)]
mod windows {
    use super::{BTreeMap, LeampError, Path, Result, RuntimeLayout, identity::ProcessIdentity};
    use leamp_core::Paths;
    use std::{
        ffi::OsString,
        fs,
        os::windows::process::CommandExt as _,
        path::PathBuf,
        process::{Command, Stdio},
        sync::{
            Arc, Mutex, OnceLock,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::Duration,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn supervisors() -> &'static Mutex<BTreeMap<String, Arc<AtomicBool>>> {
        static SUPERVISORS: OnceLock<Mutex<BTreeMap<String, Arc<AtomicBool>>>> = OnceLock::new();
        SUPERVISORS.get_or_init(|| Mutex::new(BTreeMap::new()))
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn start_or_restart(unit: &str, executable: &Path, args: &[&str]) -> Result<()> {
        stop(unit)?;
        let arguments: Vec<OsString> = args.iter().map(OsString::from).collect();
        if matches!(unit, "leamp-gateway" | "localweb-gateway") {
            start_restarting(unit, executable, &arguments, None, &BTreeMap::new())?;
            return wait_active(unit, "HTTPS gateway");
        }
        let log = log_path(unit)?;
        let mut child = spawn_child(executable, &arguments, None, &log, &BTreeMap::new())?;
        if let Err(error) = write_pid(unit, child.id()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    pub(super) fn start_supervised(
        unit: &str,
        working_directory: &Path,
        executable: &Path,
        worker_args: &[String],
        _library_path: &str,
        environment: &BTreeMap<String, String>,
    ) -> Result<()> {
        stop(unit)?;
        let arguments: Vec<OsString> = worker_args.iter().map(OsString::from).collect();
        start_restarting(
            unit,
            executable,
            &arguments,
            Some(working_directory),
            environment,
        )?;
        wait_active(unit, "background worker")
    }

    /// Starts a supervisor thread that replaces the process after any exit.
    fn start_restarting(
        unit: &str,
        executable: &Path,
        arguments: &[OsString],
        working_directory: Option<&Path>,
        environment: &BTreeMap<String, String>,
    ) -> Result<()> {
        let environment = environment.clone();
        let executable = executable.to_path_buf();
        let arguments = arguments.to_vec();
        let working = working_directory.map(Path::to_path_buf);
        let cancel = Arc::new(AtomicBool::new(false));
        let unit_owned = unit.to_owned();
        let log = log_path(unit)?;
        lock(supervisors()).insert(unit.to_owned(), Arc::clone(&cancel));
        thread::spawn(move || {
            while !cancel.load(Ordering::SeqCst) {
                let child = {
                    // Stop cannot cancel the worker between the ownership check
                    // and recording the newly spawned child.
                    let owners = lock(supervisors());
                    if !owners
                        .get(&unit_owned)
                        .is_some_and(|owner| Arc::ptr_eq(owner, &cancel))
                        || cancel.load(Ordering::SeqCst)
                    {
                        break;
                    }
                    match spawn_child(
                        &executable,
                        &arguments,
                        working.as_deref(),
                        &log,
                        &environment,
                    ) {
                        Ok(mut child) => {
                            if write_pid(&unit_owned, child.id()).is_err() {
                                let _ = child.kill();
                                let _ = child.wait();
                                None
                            } else {
                                Some(child)
                            }
                        }
                        Err(_) => None,
                    }
                };
                if let Some(mut child) = child {
                    let _ = child.wait();
                }
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
                thread::sleep(Duration::from_secs(2));
            }
        });
        Ok(())
    }

    pub(super) fn stop(unit: &str) -> Result<()> {
        if let Some(cancel) = lock(supervisors()).remove(unit) {
            cancel.store(true, Ordering::SeqCst);
        }
        let path = pid_path(unit)?;
        let Ok(contents) = fs::read_to_string(&path) else {
            return Ok(());
        };
        let identity = ProcessIdentity::parse(&contents).ok_or_else(|| LeampError::Service(
            format!("Cannot verify service ownership in {}. Stop older LEAMP services before restarting.", path.display())
        ))?;
        let Some(_owned_process) = identity.hold() else {
            let _ = fs::remove_file(&path);
            return Ok(());
        };
        let output = leamp_core::process::terminate_tree(identity.pid)?;
        for _ in 0..100 {
            if !identity.is_current() {
                let _ = fs::remove_file(&path);
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        Err(LeampError::Service(format!(
            "{unit} did not stop: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }

    pub(super) fn is_active(unit: &str) -> bool {
        pid_path(unit)
            .ok()
            .and_then(|path| ProcessIdentity::load(&path))
            .is_some_and(ProcessIdentity::is_current)
    }

    pub(super) fn wait_active(unit: &str, service: &str) -> Result<()> {
        for _ in 0..20 {
            if is_active(unit) {
                thread::sleep(Duration::from_millis(200));
                if is_active(unit) {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        let logs = Paths::discover().map_or_else(
            |_| "the LEAMP log directory".into(),
            |paths| paths.state.join("logs").display().to_string(),
        );
        Err(LeampError::Service(format!(
            "{service} did not remain active in {unit}; inspect {logs}"
        )))
    }

    fn spawn_child(
        executable: &Path,
        args: &[OsString],
        working_directory: Option<&Path>,
        log_path: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<std::process::Child> {
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)?;
        let error_log = log.try_clone()?;
        let mut command = Command::new(executable);
        command
            .args(args)
            .envs(environment)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(error_log))
            .env("PATH", windows_path())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(working_directory) = working_directory {
            command.current_dir(working_directory);
        }
        for key in ["LEAMP_RUNTIME_ROOT", "LOCALWEB_RUNTIME_ROOT"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command.spawn().map_err(|error| {
            LeampError::Service(format!("cannot start {}: {error}", executable.display()))
        })
    }

    fn write_pid(unit: &str, pid: u32) -> Result<()> {
        let path = pid_path(unit)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        ProcessIdentity::save(&path, pid)
    }

    fn pid_path(unit: &str) -> Result<PathBuf> {
        Ok(Paths::discover()?
            .runtime
            .join("services")
            .join(format!("{unit}.pid")))
    }

    fn log_path(unit: &str) -> Result<PathBuf> {
        let logs = Paths::discover()?.state.join("logs");
        fs::create_dir_all(&logs)?;
        Ok(logs.join(format!("{unit}.log")))
    }

    fn windows_path() -> String {
        let inherited = std::env::var("PATH").unwrap_or_default();
        let libraries = RuntimeLayout::discover().library_path();
        if libraries.is_empty() {
            inherited
        } else {
            format!("{libraries};{inherited}")
        }
    }
}

#[cfg(target_os = "macos")]
#[cfg_attr(
    test,
    allow(
        dead_code,
        reason = "platform implementations are bypassed by the inert unit-test backend"
    )
)]
mod macos {
    use super::{BTreeMap, LeampError, Path, Result, RuntimeLayout, identity::ProcessIdentity};
    use leamp_core::{
        Paths,
        service::{GATEWAY_LABEL, LEGACY_GATEWAY_LABEL},
    };
    use std::{
        ffi::OsString,
        fs,
        os::unix::{fs::OpenOptionsExt as _, process::CommandExt as _},
        path::PathBuf,
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    /// Restart loop for supervised workers. Worker arguments never pass through
    /// the shell: they are positional parameters referenced as `"$@"`.
    const SUPERVISOR_LOOP: &str = r#"child=; shutdown() { trap - TERM INT HUP; if [ -n "$child" ]; then kill "$child" 2>/dev/null; sleep 1; kill -9 "$child" 2>/dev/null; fi; exit 0; }; trap shutdown TERM INT HUP; while :; do "$@" & child=$!; wait "$child"; sleep 2; done"#;

    pub(super) fn start_or_restart(unit: &str, executable: &Path, args: &[&str]) -> Result<()> {
        if matches!(unit, "leamp-gateway" | "localweb-gateway") {
            return start_gateway();
        }
        stop(unit)?;
        let arguments: Vec<OsString> = args.iter().map(OsString::from).collect();
        spawn(unit, executable, &arguments, None, false, &BTreeMap::new())
    }

    pub(super) fn start_supervised(
        unit: &str,
        working_directory: &Path,
        executable: &Path,
        worker_args: &[String],
        environment: &BTreeMap<String, String>,
    ) -> Result<()> {
        stop(unit)?;
        let arguments: Vec<OsString> = worker_args.iter().map(OsString::from).collect();
        spawn(
            unit,
            executable,
            &arguments,
            Some(working_directory),
            true,
            environment,
        )?;
        wait_active(unit, "background worker")
    }

    pub(super) fn stop(unit: &str) -> Result<()> {
        if matches!(unit, "leamp-gateway" | "localweb-gateway") {
            return stop_gateway();
        }
        let path = pid_path(unit)?;
        let Ok(contents) = fs::read_to_string(&path) else {
            return Ok(());
        };
        let identity = ProcessIdentity::parse(&contents).ok_or_else(|| LeampError::Service(
            format!("Cannot verify service ownership in {}. Stop older LEAMP services before restarting.", path.display())
        ))?;
        signal(identity, libc::SIGTERM)?;
        for _ in 0..200 {
            if !identity.is_current() {
                let _ = fs::remove_file(&path);
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        signal(identity, libc::SIGKILL)?;
        for _ in 0..100 {
            if !identity.is_current() {
                let _ = fs::remove_file(&path);
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        Err(LeampError::Service(format!("{unit} did not stop")))
    }

    pub(super) fn is_active(unit: &str) -> bool {
        if matches!(unit, "leamp-gateway" | "localweb-gateway") {
            return gateway_running();
        }
        pid_path(unit)
            .ok()
            .and_then(|path| ProcessIdentity::load(&path))
            .is_some_and(ProcessIdentity::is_current)
    }

    pub(super) fn wait_active(unit: &str, service: &str) -> Result<()> {
        for _ in 0..20 {
            if is_active(unit) {
                thread::sleep(Duration::from_millis(200));
                if is_active(unit) {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        let logs = Paths::discover().map_or_else(
            |_| "the LEAMP log directory".into(),
            |paths| paths.state.join("logs").display().to_string(),
        );
        Err(LeampError::Service(format!(
            "{service} did not remain active in {unit}; inspect {logs}"
        )))
    }

    fn spawn(
        unit: &str,
        executable: &Path,
        args: &[OsString],
        working_directory: Option<&Path>,
        supervised: bool,
        environment: &BTreeMap<String, String>,
    ) -> Result<()> {
        let paths = Paths::discover()?;
        let services = paths.runtime.join("services");
        fs::create_dir_all(&services)?;
        let logs = paths.state.join("logs");
        fs::create_dir_all(&logs)?;
        let log_path = logs.join(format!("{unit}.log"));
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&log_path)?;
        let error_log = log.try_clone()?;
        let mut command = if supervised {
            let mut command = Command::new("/bin/sh");
            command
                .arg("-c")
                .arg(SUPERVISOR_LOOP)
                .arg("leamp-supervisor")
                .arg(executable)
                .args(args);
            command
        } else {
            let mut command = Command::new(executable);
            command.args(args);
            command
        };
        command
            .process_group(0)
            .envs(environment)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(error_log))
            .env("PATH", macos_path())
            .env("LD_LIBRARY_PATH", RuntimeLayout::discover().library_path());
        if let Some(working_directory) = working_directory {
            command.current_dir(working_directory);
        }
        for key in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_RUNTIME_DIR",
            "LEAMP_RUNTIME_ROOT",
            "LOCALWEB_RUNTIME_ROOT",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        let mut child = command.spawn().map_err(|error| {
            LeampError::Service(format!(
                "cannot start {unit} ({}): {error}",
                executable.display()
            ))
        })?;
        let pid = child.id();
        if let Err(error) = ProcessIdentity::save(&services.join(format!("{unit}.pid")), pid) {
            if let Ok(group) = i32::try_from(pid) {
                // SAFETY: this unreaped child owns the group created above.
                unsafe { libc::kill(-group, libc::SIGKILL) };
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    fn gateway_labels() -> [&'static str; 2] {
        [GATEWAY_LABEL, LEGACY_GATEWAY_LABEL]
    }

    fn gateway_agent(label: &str) -> Result<PathBuf> {
        launch_agent(label)
    }

    fn start_gateway() -> Result<()> {
        let label = gateway_labels()
            .into_iter()
            .find(|label| gateway_agent(label).is_ok_and(|plist| plist.is_file()))
            .ok_or_else(|| {
                LeampError::Config(
                    "the gateway launch agent is missing; run `leamp setup` first".into(),
                )
            })?;
        let plist = gateway_agent(label)?;
        let domain = gui_domain();
        let target = format!("{domain}/{label}");
        // Reload the agent so launchd adopts the socket endpoint written for
        // this start. A kickstart alone would keep the previously loaded
        // socket address when the daemon selected a fallback endpoint.
        if gateway_loaded_label(label) {
            let output = Command::new("/bin/launchctl")
                .args(["bootout", &target])
                .output()?;
            if !output.status.success() {
                return Err(LeampError::Service(format!(
                    "launchctl could not unload the previous gateway: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
        }
        let plist = plist.to_string_lossy().into_owned();
        let output = Command::new("/bin/launchctl")
            .args(["bootstrap", &domain, &plist])
            .output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "launchctl could not bootstrap the gateway: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let output = Command::new("/bin/launchctl")
            .args(["kickstart", "-k", &target])
            .output()?;
        if !output.status.success() {
            return Err(LeampError::Service(format!(
                "launchctl could not start the gateway: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    }

    fn stop_gateway() -> Result<()> {
        for label in gateway_labels() {
            if !gateway_loaded_label(label) {
                continue;
            }
            let target = format!("{}/{}", gui_domain(), label);
            let output = Command::new("/bin/launchctl")
                .args(["bootout", &target])
                .output()?;
            if !output.status.success() {
                return Err(LeampError::Service(format!(
                    "launchctl could not stop the gateway: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
        }
        Ok(())
    }

    fn gateway_loaded_label(label: &str) -> bool {
        let target = format!("{}/{}", gui_domain(), label);
        Command::new("/bin/launchctl")
            .args(["print", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// Reports whether launchd currently runs the gateway process.
    ///
    /// A loaded agent can be waiting for a retry after an exit, so loading the
    /// label is not enough to call the gateway available.
    fn gateway_running() -> bool {
        gateway_labels().into_iter().any(|label| {
            let target = format!("{}/{}", gui_domain(), label);
            Command::new("/bin/launchctl")
                .args(["print", &target])
                .output()
                .is_ok_and(|output| {
                    output.status.success()
                        && launchd_state(&String::from_utf8_lossy(&output.stdout))
                            == Some("running")
                })
        })
    }

    fn launchd_state(output: &str) -> Option<&str> {
        output
            .lines()
            .find_map(|line| line.trim().strip_prefix("state =").map(str::trim))
    }

    fn pid_path(unit: &str) -> Result<PathBuf> {
        Ok(Paths::discover()?
            .runtime
            .join("services")
            .join(format!("{unit}.pid")))
    }

    fn launch_agent(label: &str) -> Result<PathBuf> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| LeampError::Config("HOME is unset".into()))?;
        Ok(home
            .join("Library/LaunchAgents")
            .join(format!("{label}.plist")))
    }

    fn gui_domain() -> String {
        format!("gui/{}", uid())
    }

    fn uid() -> u32 {
        // SAFETY: getuid has no preconditions and always succeeds.
        unsafe { libc::getuid() }
    }

    fn signal(identity: ProcessIdentity, signal: i32) -> Result<()> {
        if !identity.is_current() {
            return Ok(());
        }
        let pid = i32::try_from(identity.pid)
            .map_err(|error| LeampError::Service(format!("Invalid service process ID: {error}")))?;
        // SAFETY: getpgid only queries the positive, creation-time-checked PID.
        if unsafe { libc::getpgid(pid) } != pid {
            if !identity.is_current() {
                return Ok(());
            }
            return Err(LeampError::Service(
                "Cannot verify the service process group".into(),
            ));
        }
        // SAFETY: this verified process owns the group created by spawn.
        if unsafe { libc::kill(-pid, signal) } != 0 {
            let error = std::io::Error::last_os_error();
            if identity.is_current() {
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn macos_path() -> String {
        let inherited = std::env::var("PATH").unwrap_or_default();
        format!("/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/local/sbin:{inherited}")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn launchd_state_distinguishes_running_from_loaded() {
            let running = "gui/501/dev.leamp.gateway = {\n\tactive count = 1\n\tstate = running\n\tprogram = /usr/local/libexec/leamp/leamp-gateway\n}\n";
            assert_eq!(launchd_state(running), Some("running"));
            let waiting =
                "gui/501/dev.leamp.gateway = {\n\tactive count = 0\n\tstate = not running\n}\n";
            assert_eq!(launchd_state(waiting), Some("not running"));
            assert_ne!(launchd_state(waiting), Some("running"));
            assert_eq!(launchd_state("no state reported"), None);
        }
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::project_unit_name;

    #[test]
    fn inventory_only_accepts_owned_project_units() {
        for kind in ["redis", "mailpit", "supervisor"] {
            let unit = format!("leamp-project-demo-one-{kind}");
            assert_eq!(project_unit_name(&unit), Some(unit.as_str()));
            assert_eq!(
                project_unit_name(&format!("{unit}.service")),
                Some(unit.as_str())
            );
        }
        for kind in ["redis", "mailpit", "supervisor"] {
            let unit = format!("localweb-project-demo-one-{kind}");
            assert_eq!(project_unit_name(&unit), Some(unit.as_str()));
            assert_eq!(
                project_unit_name(&format!("{unit}.service")),
                Some(unit.as_str())
            );
        }
        for unit in [
            "redis.service",
            "leamp-project-demo-nginx.service",
            "leamp-project-../x-redis.service",
            "leamp-project--redis",
            "leamp-project-demo-redis.timer",
            "localweb-project-demo-nginx.service",
            "localweb-project-../x-redis.service",
            "localweb-project--redis",
            "localweb-project-demo-redis.timer",
        ] {
            assert_eq!(project_unit_name(unit), None, "{unit}");
        }
    }
}

#[cfg(test)]
mod test_backend_tests {
    use super::{
        is_active, project_units, start_or_restart, start_supervised, stop, systemd_loaded_units,
        systemd_unit_exited_from_show, wait_active,
    };
    use leamp_core::{LeampError, Paths};
    use std::{collections::BTreeMap, path::Path};

    #[test]
    fn systemd_exit_detection_reads_show_properties() {
        assert!(systemd_unit_exited_from_show(
            "LoadState=not-found\nActiveState=inactive\nSubState=dead\n"
        ));
        assert!(systemd_unit_exited_from_show(
            "LoadState=loaded\nActiveState=failed\nSubState=failed\n"
        ));
        assert!(systemd_unit_exited_from_show(
            "LoadState=loaded\nActiveState=inactive\nSubState=dead\n"
        ));
        assert!(!systemd_unit_exited_from_show(
            "LoadState=loaded\nActiveState=active\nSubState=running\n"
        ));
        assert!(!systemd_unit_exited_from_show(
            "LoadState=loaded\nActiveState=activating\nSubState=start\n"
        ));
        assert!(!systemd_unit_exited_from_show(""));
    }

    #[test]
    fn systemd_batch_stop_selects_only_loaded_units() {
        assert_eq!(
            systemd_loaded_units(
                &["a", "b", "c"],
                "LoadState=loaded\n\nLoadState=not-found\n\nLoadState=loaded\n"
            ),
            Some(vec!["a", "c"])
        );
        assert_eq!(
            systemd_loaded_units(&["a"], "LoadState=not-found\n"),
            Some(Vec::new())
        );
        assert_eq!(
            systemd_loaded_units(&["a", "b"], "LoadState=loaded\n"),
            None
        );
    }

    #[test]
    fn unit_tests_use_an_inert_service_backend() {
        let paths = Paths {
            config: "config".into(),
            data: "data".into(),
            state: "state".into(),
            runtime: "runtime".into(),
        };
        assert!(!is_active("leamp-gateway"));
        assert_eq!(project_units(&paths).unwrap().len(), 0);
        stop("leamp-gateway").unwrap();
        wait_active("leamp-gateway", "HTTPS gateway").unwrap();

        let missing = std::env::temp_dir().join("leamp-missing-runtime");
        let error = start_or_restart("leamp-gateway", &missing, &[]).unwrap_err();
        assert!(matches!(error, LeampError::RuntimeNotInstalled(_)));
        let error = start_supervised(
            "leamp-project-demo-supervisor",
            "demo",
            Path::new("."),
            &missing,
            &[],
            "",
            &BTreeMap::new(),
        )
        .unwrap_err();
        assert!(matches!(error, LeampError::RuntimeNotInstalled(_)));

        let executable = std::env::current_exe().unwrap();
        start_or_restart("leamp-gateway", &executable, &[]).unwrap();
        start_supervised(
            "leamp-project-demo-supervisor",
            "demo",
            Path::new("."),
            &executable,
            &[],
            "",
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(!is_active("leamp-gateway"));
    }
}
