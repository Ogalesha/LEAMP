# Changelog

All notable changes to LEAMP are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions use
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.9] - 2026-12-23

### Added

- Bundled Xdebug 3.5.3 as a Zend extension in every Linux PHP 8.0–8.5
  runtime, configured for trigger-based debugging on `127.0.0.1:9003` with
  `xdebug.mode=debug,develop`. CLI commands, workers and cron inherit project
  `XDEBUG_*` overrides, PHP-FPM pools forward those overrides and write
  traces/profiles under the project's state log directory.
- Runtime verification exercises Xdebug coverage mode on every PHP version,
  and acceptance checks Xdebug is loaded in both PHP-FPM and the project CLI.

### Fixed

- macOS and Windows native clippy builds no longer report dead-code and
  unnecessary-wraps diagnostics from the shared database startup helpers.

## [0.2.8] - 2026-12-23

### Added

- Bundled Linux PHP 8.0–8.5 runtimes now include Imagick 3.8.1 built against
  ImageMagick 7, with isolated ImageMagick configuration, policy, delegates and
  coder modules bundled in the private runtime. CLI commands, PHP-FPM workers,
  supervisors and cron jobs receive the matching runtime environment.
- Runtime verification exercises an actual Imagick PNG-to-JPEG roundtrip and
  acceptance checks run it through both PHP-FPM and the project CLI for every
  PHP/web/database combination.

### Fixed

- Shared MariaDB and MySQL startup now clears stale socket and PID endpoints,
  detects an exited transient service unit immediately instead of waiting for
  the full readiness timeout, retries once after a bounded failure, disables
  MySQL's optional X Plugin listener, and reports bounded, credential-redacted
  unit, journal and database-log diagnostics when startup still fails.

## [0.2.7] - 2026-12-23

### Fixed

- Quitting from the tray icon now stops every LEAMP project, service and
  daemon before exiting the desktop app, instead of leaving the service
  running in the background.

## [0.2.6] - 2026-12-23

### Fixed

- Manually dispatched tag builds can now verify their own native workflow
  checks when the original push-triggered run is unavailable, allowing the
  tagged release to be published without weakening commit or repository
  checks.

## [0.2.5] - 2026-12-22

### Fixed

- Legacy CA migration now serializes split and interrupted rename states
  under the migration lock, preventing transient incomplete-CA failures when
  multiple processes or threads start during an upgrade.

## [0.2.4] - 2026-12-22

### Fixed

- MCP log-option validation now rejects invalid integer values before
  resolving platform directories, keeping the contract test deterministic on
  macOS runners.
- MCP validation tests use a platform-appropriate absolute path, restoring
  native Windows regression checks.

## [0.2.3] - 2026-12-22

### Added

- `leamp ca repair` archives broken certificate material, revokes trust when
  the current certificate can be verified, generates a new CA and installs
  its trust. Certificate status now distinguishes absent, valid and
  incomplete/invalid material.

### Fixed

- Setup completion uses an explicit state marker validated against the
  global configuration and CA material. Partial setup failures are no longer
  reported as complete, while existing installations migrate automatically.
- The desktop clears project details, environment, database panels and
  destructive confirmations when a selected project disappears or is replaced
  with the same name.
- Failed CA and shell integration commands refresh derived status, and stale
  asynchronous replies are retried after mutations finish.
- MCP tools reject wrong argument types before side effects, including
  destructive boolean flags, optional strings and integer limits.
- Legacy CA migration is serialized across processes. Database administrator
  readiness uses the same 30-second budget as TCP, socket and PostgreSQL
  readiness waits.
- Mutating desktop controls are disabled while an externally observed
  shutdown is in progress.

## [0.2.2] - 2026-12-22

### Fixed

- Service readiness waits now allow up to 30 seconds for MariaDB, MySQL,
  PostgreSQL, PHP-FPM, Redis and Mailpit to accept connections and create
  their runtime sockets, preventing slow cold starts on loaded CI hosts from
  failing project starts.

## [0.2.1] - 2026-12-22

### Fixed

- The rolling-download publish workflow no longer fails when the latest
  successful main build belongs to an older release than the checked-out
  workspace. Stable release synchronization detects the installer version
  from the downloaded artifacts and leaves stable releases untouched while
  the workspace version differs.

## [0.2.0] - 2026-12-22

### Added

- MCP tools for initial or repair setup (`leamp_setup`), read-only global
  settings (`leamp_settings`), project editing (`leamp_project_update`), and
  shell integration status, install and guarded removal
  (`leamp_shell_integration_status`, `leamp_shell_integration_install`,
  `leamp_shell_integration_remove`). The catalogue now exposes 32 tools
  covering every functional desktop action.
- Offline `leamp_status` results include `setup_complete` and the next step.
- Shared project update merge logic in `leamp-core`, used by both the CLI and
  MCP, preserving omitted fields and explicit `false` values, database port
  rules, worker preset migration and custom worker commands, and cron
  replacement, preset and clear semantics.

### Changed

- `leamp_project_add` accepts a `profile`, expands a leading `~/` in the
  project path, and validates `supervisor_args` against
  `supervisor_command`.
- `leamp_daemon_start` waits for readiness with a 30-second silence timeout;
  a restoring daemon that keeps answering status extends the wait.
- `leamp_daemon_shutdown`, `leamp_project_remove` and
  `leamp_shell_integration_remove` now require `"confirm": true`, ending
  unconfirmed destructive MCP calls.
- README documents the full MCP tool set and the actions that remain
  desktop-only.

## [0.1.11] - 2026-12-22

### Fixed

- Windows and macOS test builds accept the inert daemon service backend without
  dead-code warnings, restoring native quality checks.
- Database proxy unit tests retry ephemeral loopback port allocation when a
  parallel test claims the just-released port, removing an intermittent failure.

## [0.1.10] - 2026-12-22

### Fixed

- Daemon unit tests now use an inert service backend, so route-sync and
  lifecycle tests no longer inspect or stop live services and remain
  deterministic when LEAMP is already running on the host.

## [0.1.9] - 2026-12-21

### Fixed

- Database operations now enforce the four-hour engine child-process budget
  while streaming dump/export output, feeding SQL through standard input, and
  running version or verification commands. Output pipes are drained
  concurrently, and a timed-out child is killed before returning the error.
- The desktop app no longer stays in the Stopping state when a daemon shutdown
  started outside the app finishes or a live daemon answers status again; an
  explicit stop requested from the app still takes precedence over probes.
- `leamp start` distinguishes a stopping daemon from project restoration, waits
  for shutdown to finish, and then starts the service instead of reporting a
  startup timeout.

## [0.1.8] - 2026-12-20

### Fixed

- Native Linux CI stages the bundled runtime at its installed path while the
  pre-install PHP 8.4 and PostgreSQL tests run, and the runtime diagnostics
  build without warnings on macOS and Windows.

## [0.1.7] - 2026-12-20

### Changed

- The product is now consistently written as LEAMP, including the desktop
  entry, Linux icon and bundle identifiers, the macOS application bundle and
  installer names, the Windows data root and scheduled task, the hosts and
  shell-integration markers, and the development CA name. Existing installs
  migrate automatically: the previous markers, data root, task, CA and
  application paths are still recognized and replaced during the upgrade.
- The desktop layout now caps the working column at 1160 px and centers it on
  wide windows, shares ledger columns between the header and rows, wraps or
  elides text instead of overflowing in every language, and right-aligns
  primary actions in forms, dialogs and pickers.
- Hover transitions use a 120 ms animation, status chips have a stable width,
  and the English running badge reads Active.
- The shipped blue and navy palette, spacing, ledger and motion rules are
  documented with measured contrast ratios.

### Fixed

- The rolling download publisher retires the pre-rename macOS package before
  promoting the normalized asset name, and a rolling-tag update that GitHub
  refuses no longer blocks the verified downloads.
- Text no longer overflows the ledger, banner, form and dialog layouts at the
  minimum window size, including Greek, Albanian and other long translations.
- Muted status text meets the contrast requirement on every surface.
- PHP runtime packages no longer keep the pre-rename `/usr/lib/localweb`
  `extension_dir` path, which prevented `redis`, `opcache` and PHP startup
  from loading cleanly. Runtime verification rejects stale paths and startup
  warnings before assembling a Debian package.
- `leamp doctor` and `leamp runtime list` report every bundled PHP version
  from the runtime manifest and flag missing `php.ini` files or extensions
  that fail during PHP startup.
- Project checks load the bundled `php.ini` before inspecting extensions and
  report PHP startup warnings with the underlying loader error instead of a
  misleading missing-extension message.

## [0.1.6] - 2026-11-18

### Added

- Project-aware shell integration installed by default: inside a registered
  project `php`, `node`, `npm`, `npx` and `composer` resolve to the project's
  runtimes, while shims fall back to system tools outside projects or when the
  daemon is stopped. Setup accepts `--no-shell-integration`, and Settings
  reports the integration state with install and remove controls.
- A UI-first README and quick start that describe day-to-day work without
  requiring terminal commands.
- Database-only snapshots for MariaDB, MySQL, PostgreSQL and SQLite projects
  on Ubuntu, Arch/Omarchy, macOS and Windows, with generated or named
  snapshots, newest-first listing, checksum and engine version verification,
  safety snapshots, restore, delete and cleanup.
- SQL export to plain, gzip or Zstandard files, with extension-based
  compression, atomic publication, no silent overwrite and `--stdout`
  streaming that keeps diagnostics on standard error.
- Confined SQL import with replacement by default, `--no-drop`, safety
  snapshots and preflight rejection of cross-database, administrator, shell,
  file-access and decompression-bomb input.
- Database Management in the project details view, with snapshot table,
  restore and import confirmations, progress and error reporting.
- `leamp db snapshot ...`, `leamp db export` and `leamp db import`
  commands with JSON output and non-interactive confirmations.
- MCP database tools for listing, creating, restoring, deleting and cleaning
  snapshots, plus export and import. Destructive calls require
  `"confirm": true`.
- Bundled runtime packaging and verification for `mariadb-dump`,
  `mysqldump`, `pg_dump` and `pg_restore`.
- Architecture and user documentation for snapshot storage, restore safety,
  import confinement, engine atomicity limits and troubleshooting.
- An optional daemon `phase` in status, so clients distinguish restoring,
  serving, stopping and stopped states.
- A recovery indicator in the project views, reporting which projects need an
  explicit cleanup stop before they can start again.

### Changed

- `leamp start` probes the daemon first and leaves an already-ready
  instance and its projects untouched; `--restart` explicitly replaces it.
- Restarting a running project performs an explicit stop followed by a
  guarded start, releasing project-owned services and shared configuration
  before replacement.
- Shared PHP-FPM, nginx, Apache and gateway units restart only when their
  rendered configuration changes, or when the unit is missing, inactive or
  unverifiable.
- Runtime resolution works while the daemon is restoring, so entering a
  project right after boot can use its PHP, Node and Composer runtimes;
  project mutations still wait for restoration.

### Fixed

- Database work is serialized with engine shutdown and project stops, so a
  long import or restore cannot race a stop.
- Startup waits for daemon progress instead of a fixed deadline; only a
  silent daemon expires the wait.
- Recovery projects require an explicit cleanup stop before Start or Restart,
  including from the GUI.
- Database and environment panels derive loading from pending requests and
  ignore stale project-scoped replies, so a superseded snapshot cannot leave
  a permanent spinner or flip another project's panel; the environment reveal
  button is disabled while its request is pending.
- A failed route write or gateway restart during service application is
  retried by maintenance with a forced gateway reload until routing catches
  up.
- Queued database operations re-read the project after acquiring their lock,
  so work queued behind a removal returns `ProjectNotFound` instead of using
  deleted configuration; successful removal also drops the project's lock
  entry.

### Security

- Database operations use project-scoped application credentials and private
  temporary password files; passwords are never passed on command lines or
  written to logs.
- Import validation rejects statements outside the project database before
  any object is dropped or changed.
- Snapshot directories and files are private to the current account, and
  incomplete or corrupt snapshots are never listed.
