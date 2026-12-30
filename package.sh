#!/usr/bin/env bash
# Builds the Linux release files into dist/: the .deb package and the portable .tar.gz.
#
# Needs the Rust toolchain, dpkg-dev and libwebkit2gtk-4.1-dev. The files only run on systems
# with the same or a newer glibc, so releases are built on the oldest supported Ubuntu.
set -euo pipefail
cd "$(dirname "$0")"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || { echo 'Version not found in Cargo.toml.' >&2; exit 1; }
arch=$(dpkg --print-architecture)
name="folder-server-$version-linux"

cargo build --release --locked
exe=target/release/folder-server

mkdir -p dist
rm -f dist/folder-server-*-linux*
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Portable
portable="$work/folder-server"
install -Dm755 "$exe" "$portable/folder-server"
install -Dm644 linux/portable.txt "$portable/portable.txt"
tar -C "$work" --owner=0 --group=0 -czf "dist/$name-portable.tar.gz" folder-server

# Package
root="$work/deb"
install -Dm755 "$exe" "$root/usr/bin/folder-server"
install -Dm644 linux/folder-server.desktop "$root/usr/share/applications/folder-server.desktop"
install -Dm644 assets/icon-256.png "$root/usr/share/icons/hicolor/256x256/apps/folder-server.png"
mkdir -p "$root/usr/share/doc/folder-server"
{
    printf 'Folder Server\nSource: https://github.com/RafaelFelps/folder-server\n\n'
    printf 'The interface components come from Rust/UI, under this license:\n\n'
    cat src/ui/LICENSE
} > "$root/usr/share/doc/folder-server/copyright"

# dpkg-shlibdeps finds the packages of the libraries the executable uses.
mkdir -p "$work/debian" "$root/DEBIAN"
printf 'Source: folder-server\n\nPackage: folder-server\nArchitecture: any\n' > "$work/debian/control"
depends=$(cd "$work" && dpkg-shlibdeps -O deb/usr/bin/folder-server | sed -n 's/^shlibs:Depends=//p')
[ -n "$depends" ] || { echo 'The dependencies could not be found.' >&2; exit 1; }

cat > "$root/DEBIAN/control" <<EOF
Package: folder-server
Version: $version
Architecture: $arch
Maintainer: Rafael Felipe da Silva <48489919+RafaelFelps@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $depends
Recommends: xdg-desktop-portal | zenity
Section: net
Priority: optional
Homepage: https://github.com/RafaelFelps/folder-server
Description: Share a folder on your local network
 Pick a folder, start the server, and any device on the same network can
 browse and download its files from a web browser. Uploads are optional.
EOF
dpkg-deb --root-owner-group --build "$root" "dist/$name-$arch.deb"

ls -lh dist
