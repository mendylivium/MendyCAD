#!/usr/bin/env bash
# From this computer: sends the source to the build machine, builds there
# (build-all.sh) and brings what it made back into dist/ here.
#
#   packaging/build/remote.sh [setup] [linux] [windows] [web]
#
#   setup   first prepare the build machine (setup-host.sh); once is enough
#
# The machine, its user and password are in .env at the top of the source
# (see .env.example; .env is not in git). Without a password there, ssh asks
# for it, or uses a key of yours.
set -euo pipefail
cd "$(dirname "$0")/../.."
if [ -f .env ]; then
  set -a
  # shellcheck disable=SC1091
  . ./.env
  set +a
fi
host=${BUILD_USER:-root}@${BUILD_HOST:-192.168.88.230}
dir=${BUILD_DIR:-mendy-cad}
# The password, given to ssh by a helper only this user can read, and gone
# when done.
askpass=""
if [ -n "${BUILD_PASSWORD:-}" ]; then
  askpass=$(mktemp)
  chmod 700 "$askpass"
  printf '#!/bin/sh\nprintf "%%s\\n" "$BUILD_PASSWORD"\n' > "$askpass"
  export BUILD_PASSWORD SSH_ASKPASS="$askpass" SSH_ASKPASS_REQUIRE=force DISPLAY="${DISPLAY:-none}"
fi
# One connection for all the steps, so the password is asked once.
sock=$(mktemp -u /tmp/mendy-build-XXXXXX)
ssh_opts=(-o ControlMaster=auto -o ControlPath="$sock" -o ControlPersist=600 -o StrictHostKeyChecking=accept-new)
trap 'ssh "${ssh_opts[@]}" -O exit "$host" 2>/dev/null || true; [ -n "$askpass" ] && rm -f "$askpass"' EXIT
run() { ssh "${ssh_opts[@]}" "$host" "$@"; }

steps=()
setup=false
for a in "$@"; do
  if [ "$a" = setup ]; then setup=true; else steps+=("$a"); fi
done

echo "== Sending the source to $host:$dir"
# What git knows of (tracked, or new and not ignored): no build folders.
git ls-files -z --cached --others --exclude-standard | tar --null -T - -czf - | run "mkdir -p '$dir' && tar -xzf - -C '$dir'"

if $setup; then
  echo "== Preparing the build machine"
  run "bash '$dir/packaging/build/setup-host.sh'"
fi

# Only "setup": nothing to build yet.
if $setup && [ ${#steps[@]} -eq 0 ]; then
  exit 0
fi

echo "== Building: ${steps[*]:-linux windows web}"
# This build's own output folder there, taken away once it is here.
out=out/$(date +%Y%m%d-%H%M%S)-$$
run "cd '$dir' && DIST='$out' bash packaging/build/build-all.sh ${steps[*]:-}"

echo "== Bringing back what was made"
rm -rf dist
mkdir -p dist
run "tar -C '$dir/$out' -cf - ." | tar -xf - -C dist
run "rm -rf '$dir/$out'"
ls -la dist
