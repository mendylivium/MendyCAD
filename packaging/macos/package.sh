#!/usr/bin/env bash
# Makes "Mendy CAD.app" and its disk image, on a Mac:
#
#   packaging/macos/package.sh <out.dmg> <folder with mendy-cad and gear-generator>...
#
# With two folders (Apple silicon and Intel) the programs are joined into one
# that runs on both. The signature is only ad hoc: there is no Apple developer
# account, so macOS asks before the first start (see the README).
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$1
shift
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
work=$(mktemp -d)
app="$work/dmg/Mendy CAD.app"
res="$app/Contents/Resources"
gear="$res/plugins/gear-generator"
mkdir -p "$app/Contents/MacOS" "$gear/icons"

join() { # <program> <to>
  local all=()
  for d in "${@:3}"; do all+=("$d/$1"); done
  lipo -create "${all[@]}" -output "$2"
  chmod 755 "$2"
  lipo -info "$2"
}
join mendy-cad "$app/Contents/MacOS/mendy-cad" "$@"
join gear-generator "$gear/gear-generator" "$@"
cp plugins/gear-generator/plugin.json "$gear/"
cp plugins/gear-generator/icons/*.png "$gear/icons/"
cp -R library "$res/library"
cp LICENSE.txt "$res/"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"

set="$work/mendy-cad.iconset"
mkdir "$set"
icons=packaging/linux/icons
for n in 16 32 128 256 512; do
  cp "$icons/$n.png" "$set/icon_${n}x$n.png"
done
cp "$icons/32.png" "$set/icon_16x16@2x.png"
cp "$icons/64.png" "$set/icon_32x32@2x.png"
cp "$icons/256.png" "$set/icon_128x128@2x.png"
cp "$icons/512.png" "$set/icon_256x256@2x.png"
iconutil -c icns "$set" -o "$res/mendy-cad.icns"

# What is within first, then the whole.
codesign --force --sign - "$gear/gear-generator"
codesign --force --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"

ln -s /Applications "$work/dmg/Applications"
mkdir -p "$(dirname "$out")"
rm -f "$out"
# (Now and then the disk image is still busy on the machines of GitHub.)
for try in 1 2 3 4 5; do
  hdiutil create -volname "Mendy CAD" -srcfolder "$work/dmg" -format UDZO -ov "$out" && break
  [ "$try" = 5 ] && exit 1
  sleep 5
done
rm -rf "$work"
ls -l "$out"
