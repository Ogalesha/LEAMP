# Changelog

All notable changes to LEAMP are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions use
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.26] - 2027-01-01

### Security

- Updated `zbus` and `zbus_macros` from 5.19.2 to 5.19.3 to address
  RUSTSEC-2026-0752, a deadlock that could stop a D-Bus service from answering
  calls. This restores the RustSec dependency audit gate.

## [0.4.25] - 2027-01-01

### Fixed

- Nginx generated configs now set `client_max_body_size` from each project's
  `post_max_size`, so uploads above Nginx's default 1 MB limit reach PHP.
- PHP handlers in Apache and Nginx are case-insensitive, preventing files with
  uppercase `.PHP` extensions from being served as static source code.
- Publication cleanup retries on later runs: a no-op republication removes
  stale candidate/obsolete assets while retaining the newest previous bundle,
  and delete failures after a verified publication (such as transient GitHub
  HTTP 500 responses) are reported as warnings instead of failing the workflow.
- Saving a project-folder dialog merges explicit membership additions and
  removals with the latest stored folder state, preserving concurrent CLI/MCP
  assignments instead of overwriting them. Folder storage also enforces
  private `0700` permissions on the configuration directory it creates.
- Clarified the project-folder README wording for folder and project selectors
  and moved the web-server security notes out of the runtime table.

## [0.4.24] - 2026-12-31

### Fixed

- Replaced `assert!(value.is_empty())` and negated empty assertions in tests
  with `assert_eq!`/`assert_ne!` equivalents so stable Clippy's
  `assert_is_empty` lint passes with `-D warnings` on main and tagged builds.
  `UpdateOptions` now derives `PartialEq`/`Eq` so the empty update test can
  compare against `Default` directly.

## [0.4.23] - 2026-12-31

### Added

- One-level project folders in the Projects view, stored locally in
  `config/project-folders.toml` and usable while LEAMP is stopped. The folder
  bar selects **All projects** or one folder while keeping the existing ledger
  and stacked project list; dialogs create, rename and delete folders with a
  project checklist, and each project row has a **Move to folder** menu.
  Deleting a folder keeps its projects, removing a project clears its folder
  reference, and a project added while a folder is selected joins that folder.
- CLI `leamp project folder list|create|rename|delete|assign|unassign` and six
  matching MCP tools (`leamp_project_folders_list`,
  `leamp_project_folder_create`, `leamp_project_folder_update`,
  `leamp_project_folder_delete`, `leamp_project_folder_assign`,
  `leamp_project_folder_unassign`) with `--json` output, folder name/id
  selection and `confirm: true` for MCP deletion. The MCP server now exposes
  43 tools.
- Folder copy is localized in all 14 interface languages, with tests covering
  core persistence and locking, GUI filtering and dialogs, CLI and MCP
  operations, and minimum-window layout.

### Changed

- README now expands the LEAMP acronym (Local Environment, Any server,
  Multiple databases, PHP), lists ProcessWire among the supported
  applications, and aligns default `.dev` domain examples, exact certificate
  scope and desktop/CLI/MCP wording with the website. It also documents
  project folders, their CLI/MCP parity and the updated MCP tool count.

### Fixed

- Apache virtual hosts now honor project `.htaccess` files with
  `AllowOverride All` and load the bundled modules commonly required by them
  (`mod_headers`, `mod_expires`, `mod_deflate`/`mod_filter`, `mod_env`,
  `mod_alias`, `mod_access_compat`), while both Apache and Nginx deny
  sensitive dependency metadata, configuration/backup/database extensions,
  configuration PHP files and direct PHP execution under `site/`, `sites/`,
  `vendor/` and uploads. Hidden files other than `.well-known` remain denied,
  and generated web configs set `ServerSignature Off`, `server_tokens off`
  and disable directory listings/multiviews. Native Linux web-server tests
  cover both servers with `.htaccess`, `composer.json`, `.ini` files,
  `site/config.php` and normal application routes.
- Quitting from the tray now asks systemd to stop all loaded LEAMP units in
  one batch instead of spawning `systemctl show` and `systemctl stop` for each
  unit sequentially, and background responses wake the desktop immediately
  so **Quit and stop LEAMP** closes without the previous multi-second delay.

## [0.4.22] - 2026-12-30

### Fixed

- Removed the redundant stable-release synchronization from the `main`
  download publication workflow. Stable releases are created and normalized
  only by the tag build release job, eliminating a concurrent-upload race
  where both jobs rewrote the same `v0.4.21` release assets and the tag
  release job failed while the publisher completed it later.
- Added a workflow regression test ensuring stable release publication stays
  owned by the tag release job.

## [0.4.21] - 2026-12-30

### Fixed

- Updated the native acceptance smoke test to expect all 37 MCP tools and to
  verify the certificate repair/remove and account data purge tools after the
  MCP parity additions. The previous hard-coded count broke the tagged
  `v0.4.20` Ubuntu and Arch acceptance jobs.

## [0.4.20] - 2026-12-30

### Added

- The Projects view now loads the persisted project registry from disk even
  when LEAMP is stopped or unavailable. Offline rows and cards show the
  existing project details with an **Unverified** state chip while daemon-only
  actions wait for **Start LEAMP**; online responses replace the snapshot with
  live state, and last-known state is preserved when a previously online
  daemon disappears.
- The project registry scanner and writer moved into `leamp-core` so the
  desktop app and daemon share the same validation and loading rules.

### Fixed

- Clicking the system tray icon or choosing **Open** from its menu now
  restores, unminimizes and focuses the desktop window reliably, including
  while the window is hidden in the tray and LEAMP is stopped.

## [0.4.19] - 2026-12-30

### Added

- MCP tools `leamp_ca_repair`, `leamp_ca_remove` and `leamp_data_purge` close
  the remaining CLI parity gaps: certificate repair and trust removal plus
  account data purge (with `dry_run` preview and explicit `confirm` for
  deletion). The README now lists all 37 tools and their safety requirements.

### Fixed

- The project **Open** action (and Mailpit) now launches the default browser
  from a background thread with fallbacks for Linux desktops (`xdg-open`,
  `gio open`, and XFCE `exo-open --launch WebBrowser`). If every launcher
  fails, the desktop app shows an error toast instead of failing silently.
  URL selection and launcher fallbacks are covered by regression tests.

## [0.4.18] - 2026-12-30

### Fixed

- Icon-only buttons in the wide project ledger, folder picker and toast now
  keep a square compact visual inside the shared 44 px pointer target with the
  icon centred on both axes.
- Status and recovery chips use a compact 28 px height with centred text and
  status mark instead of inheriting the default horizontal-row height.
- Horizontal action rows now share the 44 px interactive height so page
  titles, labels, fields, spinners and pills stay vertically centred together.
  Field-adjacent Browse and Create snapshot buttons match the field height.
- Wide ledger columns, stacked card headers, empty-state actions, folder
  picker breadcrumbs, toast messages and settings status cards now centre
  their content consistently; the icon-and-text toast and settings headers
  also centre multi-line text blocks vertically.
- Added regression coverage for pill/icon-button geometry, chip sizing,
  centred rows and cells, wide ledger alignment and toast centring.

## [0.4.17] - 2026-12-30

### Fixed

- Restored the Unix-only guard on the MariaDB/MySQL rendered-config socket
  test, which had been accidentally moved onto the new database port-range
  test and made Windows regressions fail while the Linux builds passed.

## [0.4.16] - 2026-12-30

### Fixed

- Shared MariaDB, MySQL and PostgreSQL loopback service ports moved from
  `33071`-`33073` to `23071`-`23073`, below Linux's default ephemeral client
  port range (`32768`-`60999`). This prevents a transient outgoing connection
  from occupying port `33072` while a stopped MySQL server restarts, which
  caused the Arch native acceptance run to fail with "MySQL exited before
  becoming ready". Project database proxy ports remain `19000`-`19999`, and
  database operation contexts now use the shared port constants directly.
- Shared database startup retries up to three attempts with a short delay
  after clearing stale socket and PID files.

## [0.4.15] - 2026-12-30

### Security

- Updated `zbus` and `zbus_macros` to 5.19.2, `zvariant` to 5.15.2 and
  `zvariant_utils` to 4.2.1 to address RUSTSEC-2026-0740 and
  RUSTSEC-2026-0741 found by `cargo audit` in the tagged release pipeline.

## [0.4.14] - 2026-12-29

### Fixed

- Download publication now accepts SHA-256 Git object IDs (64-character
  commit SHAs) as well as SHA-1 repositories. The `workflow_run` publisher
  previously rejected the new SHA-256 repository as having no verified main
  build, leaving the rolling release absent after a successful native build.

## [0.4.13] - 2026-12-29

### Fixed

- The macOS installer and macOS smoke workflows now use the available
  `macos-15-intel` GitHub-hosted runner pool instead of the capacity-limited
  arm64 pool. This prevents runner-acquisition cancellations from blocking the
  universal macOS build and rolling downloads. The installer still builds and
  lipo-combines both `aarch64-apple-darwin` and `x86_64-apple-darwin` binaries.

## [0.4.12] - 2026-12-29

### Fixed

- README no longer links to a nonexistent stable-release page; download links
  now describe the rolling pre-release for the latest verified `main` build
  and its version, source commit and `SHA256SUMS`.
- Guidance now matches the current app: login autostart defaults, MCP
  configuration using the resolved `leamp-mcp` path, and validation status for
  the current package.
- The macOS installer now exposes `leamp-mcp` in `/usr/local/bin`, and the
  uninstaller removes it.
- The desktop AI-assistant configuration uses the resolved `leamp-mcp` binary
  path, with JSON escaping, so portable Windows extracts and macOS installs
  work without editing `PATH`.
- Rolling release notes state that stable releases remain separately available
  only when published.

## [0.4.11] - 2026-12-29

### Removed

- Removed the **Create a new site** workflow and guided site recipes from the
  desktop app, CLI (`leamp new`), MCP (`leamp_site_create`; MCP now exposes 34
  tools) and daemon. LEAMP now only registers project folders that already
  exist on disk and never downloads archives, runs Composer scaffolding or
  creates application files.
- Removed recipe staging journals, database rollback helpers and recipe-
  specific translations and regression tests.

### Changed

- **Add project** opens directly on the single project form with no
  "I already have the site" / "Create a new site" buttons.
- The **Local domain** field now shows `site.dev` as its placeholder and a
  localized example beneath it.

## [0.4.10] - 2026-12-29

### Changed

- README is now English-only on GitHub and gives complete visibility to every
  capability: guided site recipes, managed CMS connections, additional
  domains, PHP settings, Xdebug diagnostics, logs, database snapshots and SQL
  files, shell integration, MCP tools, 14 interface languages, tray and
  shutdown behavior, and the recovery guarantees added in recent releases.
- README tagline is now English-only on GitHub: **Simple by default, complete
  when needed.**

## [0.4.9] - 2026-12-29

### Fixed

- `leamp data purge --dry-run` can inspect existing directories without a
  clean-shutdown marker; the verified marker remains mandatory before any
  real deletion. This lets the native CI dry-run step inspect leftover runtime
  directories after acceptance.
- Shortened all remaining temporary test roots that create Unix sockets so
  macOS tests stay under the `sun_path` limit.

## [0.4.8] - 2026-12-29

### Fixed

- Test Unix socket paths now use short temporary roots so they stay under
  macOS's `sun_path` length limit, fixing the native macOS workspace test
  regression.
- The macOS package workflow now reports failing test names and panic details
  as annotations when workspace regressions fail.

## [0.4.7] - 2026-12-29

### Fixed

- Completed interface translations for all 14 languages across new-site
  recipes, PHP settings, Xdebug, CMS connection management, logs, restore
  failure notices and timeout messages. These screens no longer fall back to
  English/Italian-only labels when another language is selected.
- Localized the PHP error display on/off summary values and added regression
  tests covering every language, recipe description and language-persistence
  round trip.

## [0.4.6] - 2026-12-29

### Fixed

- Cross-platform Clippy now passes with current stable Rust on macOS and
  Windows: removed platform-unfulfilled lint expectations, avoided a
  Windows-only `unused_self` warning and simplified an update branch flagged
  by the new `ifs_as_logical_ops` lint.
- The CLI runs its async dispatch on an explicit 8 MiB thread stack so the
  large Clap command tree no longer overflows the default Windows stack in
  debug builds (including `leamp integration status`).

## [0.4.5] - 2026-12-29

### Fixed

- Full native Linux acceptance now passes end to end: the acceptance script
  fetches the additional-domain URL correctly and re-seeds the preconfigured
  host fixtures after CLI project updates rewrite the managed hosts block.
- `leamp data purge` allows an empty account with nothing to delete while
  still requiring the verified clean-shutdown marker before removing any
  existing LEAMP data directory.

## [0.4.4] - 2026-12-29

### Added

- Per-engine database lifecycle serialization for shared MariaDB, MySQL and
  PostgreSQL servers, covering database operations, project start/stop and
  new-site provisioning without blocking unrelated engines or SQLite.
- Durable recipe staging journals with pre-existence tracking for external
  database objects. Startup recovery cleans incomplete sibling staging
  directories and generated state; failed recipes remove only databases and
  users created by that attempt, preserving pre-existing preserved data.
- Persistent restore-failure state and retry during startup planning, plus
  doctor and status visibility until a successful start or explicit stop.
- Backward-compatible `restart_pending` on project status responses,
  persisted by the daemon and consumed by the desktop app, CLI and MCP to
  restart running projects after host synchronization.
- Clean-shutdown marker written only after verified service shutdown;
  `leamp data purge` refuses to delete data until that marker is present.
- Doctor diagnostics for corrupt service secrets and leftover recipe
  journals, alongside per-file port reconciliation that preserves ports for
  unreadable project configurations.

### Changed

- Database operations on the same shared engine are serialized while
  different engines and SQLite remain concurrent.
- Project updates in the desktop apply the daemon's returned status
  immediately, and MCP status preserves structured daemon errors instead of
  reporting a generic unexpected response.

### Fixed

- Concurrent database operations can no longer restart a shared engine
  underneath an active dump, restore or import.
- Failed new-site recipes and daemon crashes no longer leave orphaned
  database accounts or staging directories behind.
- Restore failures and pending host-sync restarts survive daemon restarts,
  and explicit stops or successful starts clear them.
- `leamp data purge` no longer risks deleting data while stale native
  services could still be running after a daemon crash.
- One corrupt service secret no longer aborts port reconciliation, and a
  corrupt project configuration no longer releases its reserved ports.

## [0.4.3] - 2026-12-29

### Changed

- Database operations now hold a per-project lock and an engine-operation
  lease instead of the daemon-wide mutation lock. Starting or stopping an
  unrelated project no longer waits for a long snapshot, export or import;
  shutdown reports an explicit busy error while a database operation is active.
- Editing domains on a running project now persists the new configuration and
  leaves the project stopped until hosts are synchronized. The desktop app,
  CLI and MCP synchronize domains and restart the project automatically if it
  was running before the edit.
- Failed startup restoration is reported in daemon status, `leamp status`,
  `leamp doctor` and the desktop Projects page until a later successful start
  clears it.
- Disabled or removed Mailpit/Redis features release their persisted port
  reservations while preserving database credentials and data.

### Fixed

- Shared PostgreSQL is no longer stopped and restarted on every project start
  or database operation when the server is already active and ready.
- A failed repair of a project previously marked running now moves it to
  recovery instead of leaving a stale running state.
- `leamp data purge` only proceeds when the daemon endpoint is definitely
  absent; protocol, permission and timeout errors no longer risk deleting data
  under a live daemon.
- CLI `leamp start` no longer restarts the daemon on ambiguous status-probe
  failures, and the desktop app leaves the initial Checking state on a
  structured status error and honours startup deadlines while a lifecycle
  command is pending.
- Database restore/import writes a durable recovery marker until verified
  completion; daemon startup cleans transient temporary files. New-site
  recipes stage in a sibling directory, publish with an atomic rename and
  clean generated secret/SQLite state on failure.

## [0.4.2] - 2026-12-29

### Added

- **Altro (PHP vuoto)** / **Other (empty PHP)** new-site recipe in the
  desktop app, `leamp new other` and MCP `leamp_site_create` (`recipe:
  "other"`). It creates an absent or empty folder without downloading
  archives, running Composer or writing files, and registers a generic PHP
  project with document root `.`.
- The empty PHP recipe supports every database choice, including no database
  (its default), plus the complete project environment variables for
  databases, Redis and Mailpit.

### Changed

- The new-site recipe heading now reads "Choose a starting point" / "Scegli
  il punto di partenza" and the recipe picker shows **Altro (PHP vuoto)** in
  Italian. Network-download notes are replaced by an empty-folder note when
  that recipe is selected.

## [0.4.1] - 2026-12-29

### Changed

- The desktop app opens directly on Projects, which keeps certificate
  warnings and the certificate trust action alongside the offline setup
  guidance and global start/stop controls.

### Removed

- The desktop Overview page and its navigation item; its project preview
  duplicated the full Projects page.

## [0.4.0] - 2026-12-29

### Added

- Guided new-site recipes for Laravel and Symfony alongside WordPress, Drupal
  and ProcessWire. The CLI (`leamp new laravel|symfony`), MCP
  (`leamp_site_create`) and desktop recipe picker share the same staging path.
- Laravel recipes create the application with the bundled PHP/Composer
  runtime, configure `.env` with `APP_URL`, database, optional Redis and Mailpit
  settings, generate an application key when needed and run database migrations
  against the project database.
- Symfony recipes create the skeleton, install the web application pack,
  configure `.env.local` with `APP_SECRET`, `DEFAULT_URI`, `DATABASE_URL` and
  optional Redis/Mailpit settings, and add a starter home controller and
  template so the new site responds on `/`.
- Recipe database support now includes SQLite for Laravel and Symfony, with
  MariaDB, MySQL and PostgreSQL configured through their standard URL or
  environment formats.

## [0.3.0] - 2026-12-28

### Added

- Projects can declare additional local domains. Each domain receives a
  managed hosts entry, an nginx/Apache server name and alias, a gateway route
  and a subject alternative name in the project certificate. Conflicts are
  checked across all domains and the CLI, MCP and desktop edit form manage the
  list.
- Guided new-site recipes for WordPress, Drupal and ProcessWire download the
  official archives with the built-in HTTPS client and archive extractor,
  create the site folder safely, register the project and configure the
  matching CMS database connection. WordPress and Drupal recipes apply the
  connection block automatically; ProcessWire sites finish setup in their
  browser installer and then apply the block from project details.
- Managed CMS database connection blocks for WordPress, Drupal and
  ProcessWire with preview, apply, remove and backup restore operations. The
  original configuration file is backed up privately before the block is
  written, marker state is validated and both the CLI (`leamp cms connection`)
  and MCP (`leamp_cms_connection`) require explicit confirmation for changes.
- Per-project Xdebug switch with `leamp xdebug on|off|toggle|status`, MCP
  `leamp_xdebug` and desktop details controls. Status reports the effective
  mode, extension availability, trigger, client endpoint, output directory and
  actionable diagnostics, including project environment overrides.
- Shared project PHP settings for `memory_limit`, upload and request limits,
  maximum execution time and error display. Values are validated once and
  applied to PHP-FPM pools, CLI commands, workers and scheduled tasks from the
  desktop form, CLI flags and MCP fields.
- Logs page in the desktop app and `leamp logs [file] [--lines N] [--json]`
  with shared core listing and tailing, including nested Xdebug output files.
  The MCP `leamp_logs` tool uses the same implementation and rejects path
  escapes and symbolic links.
- New CLI and MCP operations: `leamp new <recipe> <path>`, `leamp xdebug ...`,
  `leamp cms connection ...`, `leamp_site_create`, `leamp_xdebug` and
  `leamp_cms_connection`. MCP now exposes 35 tools.
- The desktop add-project flow separates existing sites from new-site recipes,
  keeps **Customize** collapsed for advanced settings, and splits project
  details into essentials and an **Advanced** section.
- Runtime environment values now include `LEAMP_DB_*` connection variables
  alongside the existing `DB_*` values, and are passed consistently to
  PHP-FPM pools, CLI commands, workers and cron jobs.

### Changed

- PHP-FPM pool rendering forwards project environment values, validates
  variable names, applies shared PHP limits and defaults `XDEBUG_MODE` from
  the project switch while preserving explicit project overrides.
- Additional-domain certificates are reissued when the requested SAN set
  changes, and gateway route entries can reference a shared project
  certificate.
- README introduction now states the "Simple by default, complete when needed"
  product principle and documents recipes, domains, PHP settings, Xdebug,
  CMS blocks and logs.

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
