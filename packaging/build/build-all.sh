#!/usr/bin/env bash
# Builds Mendy CAD for Linux, Windows and the browser, on an Ubuntu machine
# prepared by setup-host.sh, from the source folder it is in. What it makes
# goes into dist/:
#
#   mendy-cad-linux-x64.tar.gz
#   mendy-cad-windows-x64.zip, mendy-cad-windows-x64-setup.exe
#   mendy-cad-web.tar.gz            (the folder web/dist, as the site serves it)
#
# and, if the machine has the download page of setup-host.sh, also there:
# http://<this machine>:8080/ (latest/ is the newest build).
#
#   bash packaging/build/build-all.sh [linux] [windows] [web]    (all if none)
#
# The same as the GitHub workflows release.yml and web.yml did, except that
# Windows is cross-compiled with MinGW (x86_64-pc-windows-gnu): the Visual
# C++ tools only run on Windows.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
# One build at a time: two at once share target/ and the little memory.
exec 9>"$root/.build.lock"
if ! flock -n 9; then
  echo "Another build is running on this machine. Waiting for it to end..."
  flock 9
fi
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

want=("$@")
[ ${#want[@]} -eq 0 ] && want=(linux windows web)
has() { [[ " ${want[*]} " == *" $1 "* ]]; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
# Only what this build makes comes back: into a folder of its own (DIST,
# dist if not given), so that a build after it cannot take it away.
out=${DIST:-dist}
rm -rf "$out"
mkdir -p "$out"
out=$(cd "$out" && pwd)
export CARGO_PROFILE_RELEASE_STRIP=true
# Two jobs: the build machine is small, and the linker wants the memory.
jobs=${JOBS:-2}
echo "Mendy CAD $version: ${want[*]}"

if has linux; then
  echo "== Linux"
  cargo build --release --locked -p mendy-cad -j "$jobs"
  rm -rf pkg && mkdir -p pkg/mendy-cad
  cp target/release/mendy-cad pkg/mendy-cad/
  cp -r packaging/linux/install.sh packaging/linux/icons pkg/mendy-cad/
  tar -C pkg -czf "$out/mendy-cad-linux-x64.tar.gz" mendy-cad
  rm -rf pkg
fi

if has windows; then
  echo "== Windows"
  target=x86_64-pc-windows-gnu
  # The GCC and C++ runtimes go into the program, not beside it.
  RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static" \
    cargo build --release --locked -p mendy-cad -j "$jobs" --target "$target"
  exe=target/$target/release/mendy-cad.exe
  rm -rf pkg && mkdir -p pkg
  cp "$exe" pkg/
  # Any MinGW library it still asks for goes beside it, and what those ask
  # for in turn (libstdc++ wants libgcc and winpthread).
  todo=("$exe")
  while [ ${#todo[@]} -gt 0 ]; do
    file=${todo[0]}
    todo=("${todo[@]:1}")
    for dll in $(x86_64-w64-mingw32-objdump -p "$file" | sed -n 's/.*DLL Name: //p' | sort -u); do
      [ -f "pkg/$dll" ] && continue
      found=$(find /usr/lib/gcc/x86_64-w64-mingw32 /usr/x86_64-w64-mingw32/lib -name "$dll" 2>/dev/null | grep -m1 posix || find /usr/lib/gcc/x86_64-w64-mingw32 /usr/x86_64-w64-mingw32/lib -name "$dll" 2>/dev/null | head -n 1)
      if [ -n "$found" ]; then
        echo "   with $dll"
        cp "$found" pkg/
        todo+=("pkg/$dll")
      fi
    done
  done
  (cd pkg && zip -q -r "$out/mendy-cad-windows-x64.zip" .)
  # Made where the script is, so that its paths are found.
  (cd packaging/windows && makensis -V2 "-DVERSION=$version" "-DSOURCE=$root/pkg" "-DOUT=$out/mendy-cad-windows-x64-setup.exe" mendy-cad.nsi)
  rm -rf pkg
fi

if has web; then
  echo "== Browser"
  # The image with the wasm toolchain of the workflow web.yml.
  docker run --rm -v "$root":/work -w /work \
    ghcr.io/lzpel/cross-wasm32-unknown-unknown@sha256:4dc88df287da141e67588ba80ebf1d14d5cb24f5b05302c57b11b2a1e9bed1df \
    web/build.sh
  chown -R "$(id -u):$(id -g)" web
  cd web
  # The tool must be of exactly the version that the program was built with.
  v=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
  tool=wasm-bindgen-$v-x86_64-unknown-linux-musl
  [ -x "$tool/wasm-bindgen" ] || curl -sSfL "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$v/$tool.tar.gz" | tar xz
  out=target/wasm32-unknown-unknown/release
  rm -rf dist && mkdir -p dist
  "$tool/wasm-bindgen" --target web --no-typescript --out-dir dist --out-name mendy-web $out/mendy-web.wasm
  cp index.html dist/
  cp ../packaging/linux/icons/256.png dist/icon.png
  python3 pack.py
  tar -C dist -czf "$out/mendy-cad-web.tar.gz" .
  cd "$root"
fi

# On the download page of this machine (setup-host.sh), if it has one:
# a folder for each build, latest/ the newest, the last ten kept.
if [ -d /srv/mendy-builds ]; then
  where=/srv/mendy-builds/$version-$(date +%Y%m%d-%H%M)
  mkdir -p "$where"
  cp "$out"/* "$where/"
  ln -sfn "$where" /srv/mendy-builds/latest
  ls -1dt /srv/mendy-builds/*-*/ | tail -n +11 | xargs -r rm -rf
  ip=$(hostname -I 2>/dev/null | awk '{print $1}')
  echo "Download: http://${ip:-this-machine}:8080/$(basename "$where")/"
fi

echo "== Done"
ls -la "$out"
