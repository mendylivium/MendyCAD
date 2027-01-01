#!/bin/sh
# Add Mendy CAD to the applications menu of the current user, and its files
# (.mcpart, .mcasm, .mcdrw) to the file manager: opened by a
# double-click, shown with a picture of the model.
#   ./install.sh            install the mendy-cad next to this script
#   ./install.sh <program>  only make a menu entry for that program
#   ./install.sh --remove   undo
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=$HOME/.local/bin/mendy-cad
# The plugins that come with it (Gear Generator), where it looks for them.
plugins=$HOME/.local/lib/mendy-cad/plugins
# The parts of the Design Library that come with it.
library=$HOME/.local/lib/mendy-cad/library
entry=$data/applications/mendy-cad.desktop
types=$data/mime/packages/mendy-cad.xml
thumbnails=$data/thumbnailers/mendy-cad.thumbnailer
sizes="16 24 32 48 64 128 256 512"

refresh() {
    update-mime-database "$data/mime" >/dev/null 2>&1 || true
    update-desktop-database "$data/applications" >/dev/null 2>&1 || true
    gtk-update-icon-cache -q -t -f "$data/icons/hicolor" >/dev/null 2>&1 || true
}

if [ "${1:-}" = "--remove" ]; then
    rm -f "$bin" "$entry" "$types" "$thumbnails"
    rm -rf "$plugins" "$library"
    for s in $sizes; do rm -f "$data/icons/hicolor/${s}x${s}/apps/mendy-cad.png"; done
    refresh
    echo "Mendy CAD was removed."
    exit 0
fi

if [ $# -gt 0 ]; then
    [ -f "$1" ] || { echo "No such program: $1" >&2; exit 1; }
    program=$(CDPATH= cd -- "$(dirname -- "$1")" && pwd)/$(basename -- "$1")
else
    [ -f "$here/mendy-cad" ] || { echo "mendy-cad is not next to this script." >&2; exit 1; }
    mkdir -p "$(dirname "$bin")"
    install -m 755 "$here/mendy-cad" "$bin"
    program=$bin
    if [ -d "$here/plugins" ]; then
        rm -rf "$plugins"
        mkdir -p "$plugins"
        cp -R "$here/plugins/." "$plugins/"
    fi
    if [ -d "$here/library" ]; then
        mkdir -p "$library"
        cp -R "$here/library/." "$library/"
    fi
fi

mkdir -p "$data/applications"
for s in $sizes; do
    dir=$data/icons/hicolor/${s}x${s}/apps
    mkdir -p "$dir"
    install -m 644 "$here/icons/$s.png" "$dir/mendy-cad.png"
done
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Mendy CAD
Comment=Parametric 3D part modeler
Exec="$program" %f
Icon=mendy-cad
Terminal=false
Categories=Graphics;Engineering;
StartupWMClass=mendy-cad
MimeType=application/x-mendy-cad-part;application/x-mendy-cad-assembly;application/x-mendy-cad-drawing;
EOF

mkdir -p "$(dirname "$types")" "$(dirname "$thumbnails")"
cat > "$types" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-mendy-cad-part">
    <comment>Mendy CAD Part</comment>
    <sub-class-of type="application/json"/>
    <icon name="mendy-cad"/>
    <glob pattern="*.mcpart"/>
    <glob pattern="*.mendy"/>
  </mime-type>
  <mime-type type="application/x-mendy-cad-assembly">
    <comment>Mendy CAD Assembly</comment>
    <sub-class-of type="application/json"/>
    <icon name="mendy-cad"/>
    <glob pattern="*.mcasm"/>
    <glob pattern="*.mendyasm"/>
  </mime-type>
  <mime-type type="application/x-mendy-cad-drawing">
    <comment>Mendy CAD Drawing</comment>
    <sub-class-of type="application/json"/>
    <icon name="mendy-cad"/>
    <glob pattern="*.mcdrw"/>
    <glob pattern="*.mendydrw"/>
  </mime-type>
</mime-info>
EOF
# File managers run thumbnailers shut in, without the home folder, so not the
# program itself: the picture is on the second line of the file (preview.rs).
cat > "$thumbnails" <<'EOF'
[Thumbnailer Entry]
TryExec=base64
Exec=/bin/sh -c 'sed -n "2{p;q}" "$1" | grep "^  .preview.: " | cut -d: -f2 | tr -dc A-Za-z0-9+/= | base64 -d > "$2"' sh %i %o
MimeType=application/x-mendy-cad-part;application/x-mendy-cad-assembly;application/x-mendy-cad-drawing;
EOF
refresh
echo "Mendy CAD was added to the applications menu."
