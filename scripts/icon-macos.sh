#!/bin/sh
# Make everything in crates/shaku/icon and docs/banner.svg from scripts/icon.py. Only needed when that or the version changes.
set -eu
cd "$(dirname "$0")/../crates/shaku/icon"
draw=../../../scripts/icon.py
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/Shaku.iconset"
python3 -I $draw icon > icon.svg
python3 -I $draw small > icon-small.svg
python3 -I $draw banner > ../../../docs/banner.svg
cat > "$tmp/png.js" <<'JS'
ObjC.import('AppKit')
function run(args) { // drawing, pixels, file, and again
    while (args.length) {
        const [from, size, to] = args.splice(0, 3), n = Number(size)
        const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null, n, n, 8, 4, true, false, $.NSDeviceRGBColorSpace, 0, 0)
        $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep))
        $.NSImage.alloc.initWithContentsOfFile(from).drawInRect($.NSMakeRect(0, 0, n, n))
        if (!rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $()).writeToFileAtomically(to, true)) throw new Error(to)
    }
}
JS
set --
for s in 16 32 128 256 512; do
    d=$((s * 2))
    [ $s -le 32 ] && one=icon-small.svg || one=icon.svg
    [ $d -le 32 ] && two=icon-small.svg || two=icon.svg
    set -- "$@" "$PWD/$one" $s "$tmp/Shaku.iconset/icon_${s}x$s.png" "$PWD/$two" $d "$tmp/Shaku.iconset/icon_${s}x$s@2x.png"
done
for s in 16 20 24 32 40 48 64 256; do # for Windows, at 100 to 200 %
    [ $s -le 32 ] && one=icon-small.svg || one=icon.svg
    set -- "$@" "$PWD/$one" $s "$tmp/$s.png"
done
osascript -l JavaScript "$tmp/png.js" "$@"
python3 -I $draw ico "$tmp"/[0-9]*.png > Shaku.ico
iconutil -c icns -o Shaku.icns "$tmp/Shaku.iconset"
cp "$tmp/Shaku.iconset/icon_256x256.png" icon.png
ls -l
