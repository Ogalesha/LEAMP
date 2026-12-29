# Security

The daemon, GUI, gateway, web servers, PHP, databases, and caches all run as the desktop user, never as root. The privileged helper is short-lived, accepts only a fixed set of operations, validates every input, and never runs a shell command.

The helper can install or remove the LEAMP CA, synchronize the exact managed `/etc/hosts` block, register user-owned cleanup paths, and grant the low-port capability to the dedicated gateway binary. It rejects non-loopback host mappings, invalid domains, unexpected arguments, symlinked privileged files, and any certificate that is not the LEAMP CA. Managed services run with restricted privileges; the gateway is the only unit with the narrow capability required to bind its local HTTPS port, and it still runs as an unprivileged user process.

LEAMP never stops or rewrites an unrelated listener. The gateway uses a dedicated loopback address and falls back to an explicitly reported high port only if its preferred binding fails. The helper validates that managed host mappings remain inside loopback. LEAMP does not inspect, signal or reconfigure another listener.

The CA private key is created with mode `0600`, stays in the user's data directory, and is never sent to the helper or written to logs. Only the public root certificate goes into the system trust store. Existing CA material is never silently replaced.

On Linux, the unprivileged CLI also imports that public root into the current user's browser trust store. It invokes the platform certificate utility with explicit arguments, verifies that the stored certificate bytes match the LEAMP CA, and never sends the private key. Package removal deletes the LEAMP entry from every registered user trust store.

The daemon socket and configuration directories are user-only. Database credentials live in restricted per-project secret files and never appear in general configuration or logs. Managed databases and caches listen on loopback or Unix sockets only.

The private runtime uses native inputs, checksum-verified official PHP source archives, and verified Composer/Mailpit downloads. PHP 8.0 and 8.1 are end-of-life compatibility versions and receive no upstream security fixes; PHP 8.2 receives security fixes only until 31 Dec 2026. PHP 8.0 also requires the legacy OpenSSL 1.1.1 ABI, so its bundled compatibility library is not maintained upstream. Avoid these legacy combinations for security-sensitive work and use a currently supported PHP branch. Build checks verify hashes in `runtime-manifest.json`; runtime diagnostics do not repeat hash verification. Compare downloaded packages with their accompanying SHA-256 before installation.

No user-controlled project value is ever interpolated into a shell command. Native processes start from executable paths with argument arrays. Supervisor arguments are stored as an array, capped and validated as non-empty single-line values, and passed straight to `systemd-run`; `sh -c` is never involved. Relative supervisor executables must resolve inside the project directory.

Uninstall stops owned `leamp-*` and pre-rename `localweb-*` services and executables below `/usr/lib/leamp` or `/usr/lib/localweb`, then removes system integration and every LEAMP-generation CA trust copy. Per-user configuration, databases and private CA keys are preserved. `leamp data purge` deletes that account's data after confirmation.
