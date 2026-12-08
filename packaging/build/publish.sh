#!/usr/bin/env bash
# From this computer, after remote.sh: puts what is in dist/ online, as the
# GitHub workflows did. remote.sh itself uploads nothing: try the files in
# dist/ first (the Windows installer on a Windows PC), then run this.
#
#   packaging/build/publish.sh release   a GitHub release of the tag of this
#                                       version (v<version>), with the files
#                                       for Linux and Windows (needs gh)
#   packaging/build/publish.sh web       the browser version on the branch
#                                       web-app, which the website serves
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
repo=$(git remote get-url origin)

# Nothing goes online without a yes.
sure() {
  echo "$1"
  read -r -p "Upload it now? (y/N) " yes
  [ "$yes" = y ] || [ "$yes" = Y ] || { echo "Nothing was uploaded."; exit 0; }
}

case "${1:-}" in
  release)
    files=(dist/mendy-cad-linux-x64.tar.gz dist/mendy-cad-windows-x64.zip dist/mendy-cad-windows-x64-setup.exe)
    for f in "${files[@]}"; do [ -f "$f" ] || { echo "$f is missing: run remote.sh first." >&2; exit 1; }; done
    git rev-parse -q --verify "refs/tags/v$version" >/dev/null || { echo "There is no tag v$version." >&2; exit 1; }
    ls -la "${files[@]}"
    sure "A GitHub release v$version with the files above."
    gh release create "v$version" "${files[@]}" --title "Mendy CAD v$version" --generate-notes
    ;;
  web)
    [ -f dist/mendy-cad-web.tar.gz ] || { echo "dist/mendy-cad-web.tar.gz is missing: run remote.sh web first." >&2; exit 1; }
    ls -la dist/mendy-cad-web.tar.gz
    sure "The browser version v$version, on the branch web-app (it goes live on the website)."
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    mkdir "$work/site"
    tar -xzf dist/mendy-cad-web.tar.gz -C "$work/site"
    # Keep the build before: a page opened a moment ago still asks for it.
    if git clone -q --depth 1 --branch web-app "$repo" "$work/previous" 2>/dev/null; then
      old=$(grep -o 'build-[0-9a-f]\{12\}' "$work/previous/index.html" | head -n 1 || true)
      if [ -n "$old" ] && [ ! -d "$work/site/$old" ] && [ -d "$work/previous/$old" ]; then cp -r "$work/previous/$old" "$work/site/"; fi
    fi
    cd "$work/site"
    git init -q -b web-app
    git add -A
    git commit -q -m "Mendy CAD in the browser, v$version"
    git push -f "$repo" web-app
    ;;
  *)
    echo "Say what: release or web." >&2
    exit 1
    ;;
esac
