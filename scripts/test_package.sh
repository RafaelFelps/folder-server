#!/usr/bin/env bash
# Installs, opens and removes the Linux files in dist/. Meant for CI: it uses sudo and apt.
# Needs xvfb and xdotool.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -z "${DISPLAY:-}" ]; then
    exec xvfb-run -a ./scripts/test_package.sh
fi

deb=$(ls "$PWD"/dist/folder-server-*-linux-*.deb)
tarball=$(ls "$PWD"/dist/folder-server-*-linux-portable.tar.gz)
work=$(mktemp -d)
app=
cleanup() {
    [ -z "$app" ] || kill "$app" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

ok() { echo "ok: $1"; }
fail() { echo "FAILED: $1" >&2; exit 1; }

# Opens the program with an empty home folder and waits for its window. Each run needs its own
# folder: the browser processes of the previous one may still be writing while they close.
opens() {
    local exe=$1 home=$2
    mkdir -p "$home"
    env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME HOME="$home" "$exe" &
    app=$!
    for _ in $(seq 60); do
        xdotool search --onlyvisible --name '^Folder Server$' >/dev/null 2>&1 && break
        kill -0 "$app" 2>/dev/null || fail "$exe closed by itself"
        sleep 0.5
    done
    sleep 5
    kill -0 "$app" 2>/dev/null || fail "$exe closed by itself"
    xdotool search --onlyvisible --name '^Folder Server$' >/dev/null || fail "$exe did not open its window"
    ok "$exe opens its window"
}

close() {
    kill "$app"
    wait "$app" 2>/dev/null || true
    app=
}

echo '== Package'
sudo apt-get install -y "$deb" >/dev/null
[ -x /usr/bin/folder-server ] || fail 'the program is installed'
[ -f /usr/share/applications/folder-server.desktop ] || fail 'the menu entry exists'
ok 'the package is installed, with its menu entry'
opens /usr/bin/folder-server "$work/home-package"
[ -d "$work/home-package/.local/share/folder-server" ] || fail 'browser data goes to the home folder'
ok 'browser data goes to the home folder'
close

echo '== Portable, with the libraries installed by the package'
tar -xzf "$tarball" -C "$work"
opens "$work/folder-server/folder-server" "$work/home-portable"
[ -d "$work/folder-server/data/webview" ] || fail 'browser data stays in the portable folder'
ok 'browser data stays in the portable folder'
leftovers=$(find "$work/home-portable" -ipath '*folder-server*')
[ -z "$leftovers" ] || fail "nothing of the app is written to the home folder: $leftovers"
ok 'nothing of the app is written to the home folder'
close

echo '== Removal'
sudo apt-get remove -y folder-server >/dev/null
[ ! -e /usr/bin/folder-server ] && [ ! -e /usr/share/applications/folder-server.desktop ] || fail 'the package is removed'
ok 'the package is removed'
