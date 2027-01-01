#!/bin/sh
# Build Shaku.app into target/, and with --dmg the disk image that people download.
# Usage: scripts/bundle-macos.sh [--debug] [--dmg]
set -eu
cd "$(dirname "$0")/.."
debug= dmg=
for a; do
    case $a in
        --debug) debug=1 ;;
        --dmg) dmg=1 ;;
        *) echo "unknown: $a" >&2; exit 2 ;;
    esac
done
if [ "$debug" ]; then
    cargo build -p shaku
    bin=target/debug/shaku
else
    cargo build -p shaku --profile dist
    bin=target/dist/shaku
fi
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/Shaku.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# Not over the old one: macOS stops a program whose file changes while it runs.
cp "$bin" "$app/Contents/MacOS/shaku.new"
mv -f "$app/Contents/MacOS/shaku.new" "$app/Contents/MacOS/shaku"
cp crates/shaku/icon/Shaku.icns "$app/Contents/Resources/"
scripts/licenses.py "$app/Contents/Resources/licenses.txt"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Shaku</string>
<key>CFBundleDisplayName</key><string>Shaku</string>
<key>CFBundleIdentifier</key><string>org.shaku-cad.shaku</string>
<key>CFBundleExecutable</key><string>shaku</string>
<key>CFBundleIconFile</key><string>Shaku</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleLocalizations</key><array><string>en</string><string>ja</string></array>
</dict></plist>
PLIST
codesign --force --sign - "$app" 2>/dev/null || true
touch "$app" # or the Finder goes on showing the icon it had before
echo "$app"
if [ "$dmg" ]; then
    image=target/shaku-$version-macos-$(lipo -archs "$app/Contents/MacOS/shaku").dmg
    root=target/dmg
    rm -rf "$root"
    mkdir "$root"
    ditto "$app" "$root/Shaku.app"
    # To drag the app onto.
    ln -s /Applications "$root/Applications"
    # Now and then macOS still holds the disk it has just filled, and says "Resource busy".
    for wait in 5 15 0; do
        hdiutil create -quiet -ov -volname Shaku -fs HFS+ -format ULMO -srcfolder "$root" "$image" && break
        [ $wait != 0 ] || exit 1
        sleep $wait
    done
    rm -rf "$root"
    echo "$image"
fi
