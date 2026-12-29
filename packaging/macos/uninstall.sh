#!/bin/sh
# LEAMP macOS uninstaller (draft).
#
# Stops everything LEAMP owns and drops its system integration. Per-user
# data (projects, databases, configurations and private CA keys) is never
# deleted automatically: package removal is not consent to destroy it.
# Use `leamp data purge` from each account instead. Project source
# directories are never touched.
#
# Run as root:  sudo leamp-uninstall
#
# NOT YET VALIDATED ON APPLE HARDWARE. See docs/macos-porting.md for the
# parity checklist that must pass before this script is shipped.

set -eu

[ "$(id -u)" = 0 ] || {
    echo "leamp-uninstall must run as root: sudo leamp-uninstall" >&2
    exit 1
}

PREFIX=/usr/local
LIBEXEC=$PREFIX/libexec/leamp
LEGACY_LIBEXEC=$PREFIX/libexec/localweb
VARDIR=$PREFIX/var/lib/leamp
LEGACY_VARDIR=$PREFIX/var/lib/localweb
LOGDIR=$PREFIX/var/log/leamp
LEGACY_LOGDIR=$PREFIX/var/log/localweb

# 1. Stop and remove launchd jobs. The gateway and daemon are per-user
#    LaunchAgents; the system daemon paths are swept for older drafts.
for label in dev.leamp.gateway dev.localweb.gateway; do
    launchctl bootout "system/$label" 2>/dev/null || true
done
rm -f /Library/LaunchDaemons/dev.leamp.*.plist /Library/LaunchDaemons/dev.localweb.*.plist

for home in /Users/*; do
    [ -d "$home" ] || continue
    user=${home##*/}
    [ "$user" = Shared ] && continue
    uid=$(id -u "$user" 2>/dev/null || true)
    [ -n "$uid" ] || continue
    for label in dev.leamp.daemon dev.leamp.gateway dev.localweb.daemon dev.localweb.gateway; do
        launchctl bootout "gui/$uid/$label" 2>/dev/null || true
    done
    rm -f "$home/Library/LaunchAgents/dev.leamp."*.plist
    rm -f "$home/Library/LaunchAgents/dev.localweb."*.plist
done

# 2. Kill any process still running from either install prefix.
pkill -f "^$LIBEXEC/" 2>/dev/null || true
pkill -f "^$LEGACY_LIBEXEC/" 2>/dev/null || true

# 3. Remove only the per-user launchd integration. Application state and any
#    private CA material stay in place until the user explicitly runs
#    `leamp data purge`.
for home in /Users/*; do
    [ -d "$home" ] || continue
    user=${home##*/}
    [ "$user" = Shared ] && continue
    rm -f -- "$home/Library/LaunchAgents/dev.leamp."*.plist
    rm -f -- "$home/Library/LaunchAgents/dev.localweb."*.plist
done

# 4. Drop the managed /etc/hosts block, preserving everything else.
if [ -f /etc/hosts ]; then
    awk '
        /^# BEGIN LEAMP - DO NOT EDIT$/ || /^# BEGIN LOCAL WEB - DO NOT EDIT$/ || /^# BEGIN LOCALWEB - DO NOT EDIT$/ { skip=1; next }
        /^# END LEAMP$/ || /^# END LOCAL WEB$/ || /^# END LOCALWEB$/ { skip=0; next }
        !skip { print }
    ' /etc/hosts > /etc/hosts.leamp-tmp &&
        cat /etc/hosts.leamp-tmp > /etc/hosts &&
        rm -f /etc/hosts.leamp-tmp
fi

# 5. Drop every LEAMP-generation CA from the system keychain and remove its
#    trust copies. Keep unrelated certificates untouched.
for common_name in \
    "LEAMP Development CA" \
    "Local Web Development CA" \
    "LocalWeb Development CA"; do
    security delete-certificate -c "$common_name" /Library/Keychains/System.keychain 2>/dev/null || true
done
rm -rf -- \
    "/Library/Application Support/LEAMP" \
    "/Library/Application Support/Local Web" \
    "/Library/Application Support/LocalWeb"

# 6. Remove installed files, system state and receipts.
rm -f -- "$PREFIX/bin/leamp" "$PREFIX/bin/leamp-mcp" "$PREFIX/bin/leamp-uninstall" \
    "$PREFIX/bin/localweb" "$PREFIX/bin/localweb-mcp" "$PREFIX/bin/localweb-uninstall"
rm -rf -- \
    "$LIBEXEC" "$VARDIR" "$LOGDIR" \
    "$LEGACY_LIBEXEC" "$LEGACY_VARDIR" "$LEGACY_LOGDIR" \
    "/Applications/LEAMP.app" "/Applications/Local Web.app" "/Applications/LocalWeb.app"
pkgutil --forget io.leamp.pkg 2>/dev/null || true
pkgutil --forget dev.leamp.pkg 2>/dev/null || true
pkgutil --forget io.localweb.pkg 2>/dev/null || true
pkgutil --forget dev.localweb.pkg 2>/dev/null || true

# 7. Flush the DNS cache so removed hostnames stop resolving immediately.
dscacheutil -flushcache 2>/dev/null || true
killall -HUP mDNSResponder 2>/dev/null || true

echo "LEAMP removed. Per-user data and project source directories were preserved."
