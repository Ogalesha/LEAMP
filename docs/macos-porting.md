# macOS porting

Status: **implemented, not yet validated on Apple hardware.** The macOS code
paths below compile in the `macos-smoke` workflow and are kept cfg-gated so the
Linux product is unchanged, but no step has been exercised on a real Mac yet.
Use the checklist at the end before declaring the port supported.

## Contract to reproduce

macOS must keep the same guarantees the Linux packages already provide:

- one privileged pass installs HTTPS trust and exact hostnames, and the same
  pass can be fully undone;
- uninstall removes every system artifact LEAMP created — launch jobs,
  trust anchor, `/etc/hosts` block, runtime directory — preserves per-user
  data until `leamp data purge` is run explicitly, and never touches
  project source directories;
- the gateway owns the local HTTPS endpoint, the daemon runs per user, and project services
  (web server, PHP-FPM, databases, workers) stop with the product.

## Implementation map

| Area | macOS implementation |
| --- | --- |
| Trust store | `crates/leamp-core/src/platform.rs`: `TrustStore::Macos` installs with `security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain`, verifies by SHA-1 fingerprint (`openssl x509` + `security find-certificate -Z`), and removes with `security delete-certificate -c "LEAMP Development CA"`. The trust copy lives at `/Library/Application Support/LEAMP/`. |
| Privileges | `crates/leamp-core/src/privilege.rs`: one helper, two launchers. Linux keeps `pkexec`; macOS runs `osascript -e 'do shell script "…" with administrator privileges'`. Stdin becomes a mode-0600 temp file; the invoking uid and the user's runtime directory travel as `LEAMP_INVOKING_UID` and `LEAMP_RUNTIME_DIR`. CLI and MCP both call this module. |
| Helper | `crates/leamp-helper`: accepts `LEAMP_INVOKING_UID` instead of `PKEXEC_UID` on macOS, resolves the home with `dscl`, guards the runtime directory under `$TMPDIR` instead of `/run/user`, writes the registry to `/usr/local/var/lib/leamp/users`, and routes CA work through `TrustStore`. `set-gateway-cap` is a no-op because capabilities do not exist on macOS. |
| Service manager | `crates/leamp-daemon/src/backend.rs`: Linux keeps transient `systemd-run --user` units; macOS spawns daemon-owned children with pidfiles under `$TMPDIR/leamp/services`, logs under `~/.local/state/leamp/logs`, and a `/bin/sh` restart loop for workers. Arguments never pass through the shell for systemd-run; the macOS loop receives them as positional parameters (`"$@"`). |
| Gateway | Runs as a per-user LaunchAgent (`dev.leamp.gateway`), not a root LaunchDaemon. The plist declares `Sockets → LeampHTTPS` at the daemon-selected loopback address and port so launchd owns the privileged port; the daemon rewrites the plist before every activation, then boots out and bootstraps the agent so a changed endpoint takes effect. The gateway takes the socket with `launch_activate_socket("LeampHTTPS")` and falls back to a plain bind when started manually. Liveness requires launchd state `running`, not merely a loaded label. |
| Daemon lifecycle | `crates/leamp-core/src/service.rs`: `restart_daemon`, `set_autostart` and `write_user_units` abstract systemd and launchd. `leamp setup` writes `~/Library/LaunchAgents/dev.leamp.daemon.plist` and `dev.leamp.gateway.plist`; the daemon agent uses `KeepAlive → SuccessfulExit=false` so `leamp shutdown` is not undone, and the gateway agent restarts on crash. |
| Runtime paths | `Paths::discover` uses `$TMPDIR/leamp` when `XDG_RUNTIME_DIR` is absent. The registry and uninstaller treat `/private/var/folders/...` as valid. |
| Runtimes | No darwin bundle: `RuntimeLayout` probes Homebrew (`/opt/homebrew`, then `/usr/local`) for `php@X`/`php`, `node@X`/`node`, `nginx`, `httpd`, `mariadb`, `mysql`, `postgresql@14…17`, `redis`, `mailpit` and Composer's PHAR. nginx/Apache/MariaDB/MySQL/PostgreSQL configuration helpers expose the Homebrew `etc`/`share`/`lib` directories instead of the Linux runtime root. |
| hosts and DNS | Same managed block in `crates/leamp-core/src/hosts.rs`; the uninstaller flushes `dscacheutil` and `mDNSResponder` after removal. |
| Packaging | `packaging/macos/build-pkg.sh` builds a universal `dist/leamp-<version>-macos-universal.pkg` on macOS with `pkgbuild`: CLI, `leampd`, gateway, helper and MCP server under `/usr/local/libexec/leamp`, a `leamp` symlink, `leamp-uninstall`, and the GUI as `/Applications/LEAMP.app` (Info.plist plus a generated `.icns` icon). The installer is unsigned. |
| Uninstall | `packaging/macos/uninstall.sh` boots out both LaunchAgents/socket jobs, kills prefix processes, removes the hosts block, the CA, its trust copy, `/Applications/LEAMP.app`, receipts and the DNS cache. Per-user data can be deleted explicitly with `leamp data purge`; project sources are never touched. |
| CI | `.github/workflows/macos-smoke.yml` runs `cargo check --workspace --all-targets` and the portable core/gui tests on `macos-latest`. The `macos-package` job in `native-builds.yml` lipo-links universal binaries, runs `scripts/macos-smoke.sh` (CLI, daemon socket, MCP status) and builds the `.pkg`, checking the payload contains the GUI. |

## First run on a MacBook

```sh
# 1. Toolchain and runtimes (Homebrew, Apple silicon paths shown).
brew install php@8.5 nginx httpd mariadb mysql postgresql@17 redis mailpit node composer librsvg

# 2. Build and install the package.
cargo build --release --workspace
sh packaging/macos/build-pkg.sh
sudo installer -pkg dist/leamp-<version>-macos-universal.pkg -target /

# 3. Per-user setup (each privileged step asks for an administrator password).
leamp setup          # LaunchAgents, CA in ~/.local/share/leamp, path registry
leamp ca install     # System keychain trust
leamp project add ~/Sites/my-project --name my-project --php 8.5 --web-server nginx
leamp start
open https://my-project.dev
```

The daemon and gateway logs live in `~/.local/state/leamp/logs/`
(`daemon.log`, `gateway.log`, `leamp-<service>.log`).

## Known gaps and risks

- **No hardware run yet.** The gateway socket-activation path, launchd
  enable/disable semantics, `security` fingerprint checks and the `osascript`
  quoting must be exercised on the target Mac.
- **Homebrew is a prerequisite.** Runtimes are detected, never installed
  automatically; missing formulae surface as `runtime is not installed`
  errors naming the component.
- **Additional browsers.** Some browsers keep their own trust store. Add
  support if the acceptance run needs one of them.
- **`$TMPDIR` lifetime.** The OS may purge it between sessions; the daemon
  recreates its directories on start. If it proves unreliable under sleep,
  move the runtime under `~/Library/Caches/leamp/run`.
- **Formula layout drift.** nginx MIME paths, Apache module directories and
  PostgreSQL `share` names are probed but not guaranteed across Homebrew
  versions; adjust the helpers in `runtime.rs` if a probe misses.
- **Notarization.** Gatekeeper will warn on an unsigned `.pkg`; signing and
  notarization are outside this change.

## Verify on this repository (no Mac needed)

- `cargo check --target aarch64-apple-darwin` does not link here because
  `ring` needs a Darwin C toolchain, so compilation is proven by the
  `macos-smoke` workflow instead.
- `cargo fmt --check` parses every macOS module, including cfg-gated code.
- `sh -n packaging/macos/uninstall.sh` and `sh -n packaging/macos/build-pkg.sh`
  validate script syntax.
- `scripts/macos-smoke.sh` (CLI, daemon socket, MCP status) runs on macOS;
  the `macos-package` CI job exercises it on every push.

## Uninstall parity checklist (run on hardware)

1. `launchctl print gui/$UID/dev.leamp.daemon` and
   `launchctl print gui/$UID/dev.leamp.gateway` fail; both plists are gone
   from `~/Library/LaunchAgents`.
2. No process runs from `/usr/local/libexec/leamp`.
3. `/etc/hosts` has no `# BEGIN LEAMP` block; DNS cache flushed.
4. `security find-certificate -c "LEAMP Development CA"` finds nothing in
   `/Library/Keychains/System.keychain`, and
   `/Library/Application Support/LEAMP` is gone.
5. `/usr/local/libexec/leamp`, `/usr/local/var/lib/leamp`,
   `/usr/local/var/log/leamp` and `/Applications/LEAMP.app` are gone;
   `pkgutil --pkg-info io.leamp.pkg` and
   `pkgutil --pkg-info dev.leamp.pkg` both report "No receipt".
6. Per user: `~/.config/leamp`, `~/.local/share/leamp`,
   `~/.local/state/leamp` and `~/Library/LaunchAgents/dev.leamp.*.plist`
   are gone; `$TMPDIR/leamp` removed when still present.
7. The registry sweep removes only paths listed in
   `/usr/local/var/lib/leamp/users/<uid>.paths` that sit under the user's
   home or the per-user temp directory — project source folders survive.
8. Reinstalling the `.pkg` reproduces a working environment (trust + hosts +
   gateway) from a clean state.
