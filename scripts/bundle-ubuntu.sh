#!/bin/sh
# Build a package for Ubuntu and Debian into target/. Usage: scripts/bundle-ubuntu.sh [--debug]
set -eu
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-target}
if [ "${1:-}" = "--debug" ]; then
    cargo build --locked -p shaku
    bin=$target/debug/shaku
else
    cargo build --locked -p shaku --profile dist
    bin=$target/dist/shaku
fi
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(dpkg --print-architecture)
root=$target/deb
share=$root/usr/share
rm -rf "$root"
install -D -m 755 "$bin" "$root/usr/bin/shaku"
install -D -m 644 crates/shaku/icon/icon.png "$share/icons/hicolor/256x256/apps/shaku.png"
install -D -m 644 crates/shaku/icon/icon.svg "$share/icons/hicolor/scalable/apps/shaku.svg"
mkdir -p "$share/doc/shaku" "$share/applications" "$share/mime/packages" "$root/DEBIAN"
python3 scripts/licenses.py "$share/doc/shaku/licenses.txt"
cat > "$share/doc/shaku/copyright" <<'TEXT'
Shaku is free software under the GNU General Public License, version 3 only.
Its text is in /usr/share/common-licenses/GPL-3, and the source at https://github.com/sql-hkr/shaku
The licences of everything that is linked in are in licenses.txt.
TEXT
# The name is that of the window (`with_app_id`), by which the desktop finds the icon.
cat > "$share/applications/shaku.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Shaku
GenericName=2D CAD
GenericName[ja]=2次元CAD
Comment=Draw, check and print drawings
Comment[ja]=図面の作成、確認、印刷
Exec=shaku %F
Icon=shaku
Categories=Graphics;2DGraphics;VectorGraphics;Engineering;
MimeType=application/x-shaku;application/x-jww;image/vnd.dxf;image/vnd.dwg;
StartupWMClass=shaku
DESKTOP
# The system knows DXF and DWG already.
cat > "$share/mime/packages/shaku.xml" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-shaku">
    <comment>Shaku drawing</comment>
    <comment xml:lang="ja">Shakuの図面</comment>
    <glob pattern="*.shaku"/>
  </mime-type>
  <mime-type type="application/x-jww">
    <comment>Jw_cad drawing</comment>
    <comment xml:lang="ja">Jw_cadの図面</comment>
    <glob pattern="*.jww"/>
  </mime-type>
</mime-info>
XML
# Only the C library is linked. The rest is opened while running, for X11 or Wayland and for Vulkan or OpenGL.
libc=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)
cat > "$root/DEBIAN/control" <<CONTROL
Package: shaku
Version: $version
Architecture: $arch
Maintainer: sql-hkr <sql-hkr@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= ${libc#GLIBC_}), libgcc-s1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libvulkan1 | libegl1
Recommends: curl, fonts-noto-cjk, fonts-dejavu-core, cups-client, xdg-utils, xdg-desktop-portal, zenity, mesa-vulkan-drivers | libegl-mesa0
Section: graphics
Priority: optional
Homepage: https://github.com/sql-hkr/shaku
Description: light and fast 2D CAD
 Draws with a command line like that of AutoCAD, and with AI through MCP.
 Reads and writes the JWW files of Jw_cad and DXF, reads DWG, and writes PDF.
CONTROL
deb=$target/shaku-$version-ubuntu-$arch.deb
dpkg-deb --root-owner-group -Zxz --build "$root" "$deb" > /dev/null
echo "$deb"
