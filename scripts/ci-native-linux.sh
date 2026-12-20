#!/bin/bash
set -euo pipefail
export PATH="/usr/lib/postgresql/18/bin:/usr/sbin:/opt/cargo/bin:$PATH"

run_step() {
    local label="$1"
    shift
    printf '\n===== BEGIN %s %s =====\n' "$label" "$(date -u +%FT%TZ)"
    if "$@"; then
        printf '===== PASS %s =====\n' "$label"
    else
        local rc=$?
        printf '===== FAIL %s exit=%d =====\n' "$label" "$rc"
        return "$rc"
    fi
}

install_package() {
    if command -v dpkg >/dev/null; then
        if dpkg-query -W -f='${Status}' leamp 2>/dev/null | grep -q 'install ok installed'; then
            sudo dpkg -r leamp
        fi
        sudo dpkg -i dist/*.deb
    else
        if pacman -Q leamp >/dev/null 2>&1; then
            sudo pacman -R --noconfirm leamp
        fi
        sudo pacman -U --noconfirm dist/*.pkg.tar.zst
    fi
}

remove_package() {
    if command -v dpkg >/dev/null; then
        sudo dpkg -r leamp
    else
        sudo pacman -R --noconfirm leamp
    fi
}

setup_preservation_sentinels() {
    marker="$HOME/.local/share/leamp/uninstall-preservation"
    mkdir -p "$HOME/.config/leamp" "$HOME/.local/state/leamp" "$(dirname "$marker")"
    printf 'keep\n' > "$marker"
    if ! id leamp_ci_second >/dev/null 2>&1; then
        sudo useradd --create-home leamp_ci_second
    fi
    second_home=$(getent passwd leamp_ci_second | cut -d: -f6)
    sudo mkdir -p \
        "$second_home/.config/leamp" \
        "$second_home/.local/share/leamp" \
        "$second_home/.local/state/leamp"
    printf 'keep\n' |
        sudo tee "$second_home/.local/share/leamp/uninstall-preservation" >/dev/null
}

assert_preserved_data() {
    test "$(cat "$HOME/.local/share/leamp/uninstall-preservation")" = keep
    test -d "$HOME/.config/leamp"
    second_home=$(getent passwd leamp_ci_second | cut -d: -f6)
    test "$(sudo cat "$second_home/.local/share/leamp/uninstall-preservation")" = keep
    sudo test -d "$second_home/.config/leamp"
    sudo test -d "$second_home/.local/state/leamp"
}

gui_smoke() {
    screenshot=/tmp/leamp-gui-smoke.png
    rm -f "$screenshot"
    cargo build -p leamp-gui --features screenshot
    timeout 90 xvfb-run -a env LIBGL_ALWAYS_SOFTWARE=1 \
        EFRAME_SCREENSHOT_TO="$screenshot" target/debug/leamp-gui
    test -s "$screenshot"
}

wayland_smoke() {
    screenshot=/tmp/leamp-gui-wayland-smoke.png
    rm -f "$screenshot"
    cargo build -p leamp-gui --features screenshot
    runtime_dir=$(mktemp -d /tmp/leamp-wayland.XXXXXX)
    chmod 700 "$runtime_dir"
    XDG_RUNTIME_DIR="$runtime_dir" weston --backend=headless-backend.so \
        --socket=leamp-wayland --width=800 --height=600 >/tmp/weston-smoke.log 2>&1 &
    weston_pid=$!
    for _ in $(seq 1 60); do
        [ -S "$runtime_dir/leamp-wayland" ] && break
        sleep 0.5
    done
    if [ ! -S "$runtime_dir/leamp-wayland" ]; then
        cat /tmp/weston-smoke.log >&2 || true
        kill "$weston_pid" 2>/dev/null || true
        rm -rf "$runtime_dir"
        return 1
    fi
    status=0
    XDG_RUNTIME_DIR="$runtime_dir" WAYLAND_DISPLAY=leamp-wayland \
        LIBGL_ALWAYS_SOFTWARE=1 EFRAME_SCREENSHOT_TO="$screenshot" \
        timeout 90 target/debug/leamp-gui || status=$?
    kill "$weston_pid" 2>/dev/null || true
    wait "$weston_pid" 2>/dev/null || true
    rm -rf "$runtime_dir"
    [ "$status" -eq 0 ] || return "$status"
    test -s "$screenshot"
}

wlroots_smoke() {
    screenshot=/tmp/leamp-gui-wlroots-smoke.png
    rm -f "$screenshot"
    cargo build -p leamp-gui --features screenshot
    runtime_dir=$(mktemp -d /tmp/leamp-wlroots.XXXXXX)
    chmod 700 "$runtime_dir"
    XDG_RUNTIME_DIR="$runtime_dir" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
        WLR_RENDERER_ALLOW_SOFTWARE=1 sway >/tmp/sway-smoke.log 2>&1 &
    sway_pid=$!
    display=""
    for _ in $(seq 1 60); do
        for candidate in "$runtime_dir"/wayland-[0-9]*; do
            if [ -S "$candidate" ]; then
                display=$(basename "$candidate")
                break
            fi
        done
        [ -n "$display" ] && break
        sleep 0.5
    done
    if [ -z "$display" ] || [ ! -S "$runtime_dir/$display" ]; then
        cat /tmp/sway-smoke.log >&2 || true
        kill "$sway_pid" 2>/dev/null || true
        rm -rf "$runtime_dir"
        return 1
    fi
    status=0
    XDG_RUNTIME_DIR="$runtime_dir" WAYLAND_DISPLAY="$display" \
        LIBGL_ALWAYS_SOFTWARE=1 EFRAME_SCREENSHOT_TO="$screenshot" \
        timeout 90 target/debug/leamp-gui || status=$?
    kill "$sway_pid" 2>/dev/null || true
    wait "$sway_pid" 2>/dev/null || true
    rm -rf "$runtime_dir"
    [ "$status" -eq 0 ] || return "$status"
    test -s "$screenshot"
}

ci_runtime_link() {
    sudo mkdir -p /usr/lib/leamp
    sudo ln -s "$PWD/packaging/runtime-root" /usr/lib/leamp/runtime
}

ci_runtime_unlink() {
    sudo rm -f /usr/lib/leamp/runtime
    sudo rmdir /usr/lib/leamp 2>/dev/null || true
}

run_step ci-inputs source scripts/ci-inputs.sh
run_step cargo-fmt cargo fmt --all --check
run_step cargo-clippy cargo clippy --workspace --all-targets -- -D warnings
run_step build-php-runtimes sh scripts/build-php-runtimes.sh
run_step stage-runtime sh scripts/stage-runtime.sh
export LD_LIBRARY_PATH="$PWD/packaging/runtime-root/lib"
run_step verify-runtime python3 scripts/verify-runtime.py packaging/runtime-root --all-php
run_step cargo-test cargo test --workspace
trap ci_runtime_unlink EXIT
run_step native-runtime-link ci_runtime_link
run_step native-unit-tests env LEAMP_RUNTIME_ROOT="$PWD/packaging/runtime-root" cargo test -p leamp-daemon -- --ignored
run_step native-runtime-unlink ci_runtime_unlink
trap - EXIT
run_step gui-smoke gui_smoke
run_step wayland-smoke wayland_smoke
run_step wlroots-smoke wlroots_smoke
run_step package sh scripts/build-native-package.sh
run_step install install_package
run_step acceptance python3 scripts/acceptance.py /usr/lib/leamp
run_step shell-integration bash scripts/test-shell-integration.sh /usr/lib/leamp
run_step purge-dry-run /usr/lib/leamp/leamp data purge --dry-run
run_step prepare-preservation setup_preservation_sentinels
run_step remove remove_package
run_step assert-preservation assert_preserved_data

assert_cleanup() {
    test ! -e /usr/lib/leamp
    test ! -e /var/lib/leamp
    test ! -e /usr/lib/localweb
    test ! -e /var/lib/localweb
    for database in "$HOME/.pki/nssdb" "$HOME/.local/share/pki/nssdb"; do
        [ -f "$database/cert9.db" ] || continue
        for common_name in \
            'LEAMP Development CA' \
            'Local Web Development CA' \
            'LocalWeb Development CA'; do
            if /usr/bin/certutil -L -d "sql:$database" -n "$common_name" >/dev/null 2>&1; then
                echo "LEAMP CA ($common_name) was retained in $database after removal" >&2
                return 1
            fi
        done
    done
    python3 - <<'PY'
from pathlib import Path
hosts = Path('/etc/hosts').read_text()
assert '# BEGIN LEAMP' not in hosts
assert '# BEGIN LOCAL WEB' not in hosts
assert '# BEGIN LOCALWEB' not in hosts
PY
}

write_checksums() {
    rm -f dist/SHA256SUMS
    sha256sum dist/* > dist/SHA256SUMS
}

run_step cleanup assert_cleanup
run_step checksums write_checksums
