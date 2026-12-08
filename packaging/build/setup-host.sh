#!/usr/bin/env bash
# Prepares an Ubuntu machine to build Mendy CAD for Linux, Windows and the
# browser (see build-all.sh). Run it once, as root, on the build machine:
#
#   bash setup-host.sh
#
# It installs the compilers and tools, Rust with the Windows and wasm
# targets, Docker (for the browser version), swap if the machine has little
# memory (linking the program needs more than 4 GB), and a page to download
# the builds from: http://<this machine>:8080/
set -euo pipefail

if [ "$(id -u)" -ne 0 ]; then
  echo "Run this as root." >&2
  exit 1
fi
export DEBIAN_FRONTEND=noninteractive

apt-get update
apt-get install -y --no-install-recommends \
  build-essential g++ pkg-config cmake git curl ca-certificates xz-utils zip unzip rsync python3 \
  libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev \
  mingw-w64 nsis \
  docker.io nginx

# The Windows compilers in their POSIX threads flavour: the C++ standard
# library of OCCT needs std::thread.
update-alternatives --set x86_64-w64-mingw32-gcc /usr/bin/x86_64-w64-mingw32-gcc-posix || true
update-alternatives --set x86_64-w64-mingw32-g++ /usr/bin/x86_64-w64-mingw32-g++-posix || true

# Rust, with the targets of the Windows and the browser builds.
if ! command -v rustup >/dev/null; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
# shellcheck disable=SC1091
. "$HOME/.cargo/env"
rustup toolchain install stable --profile minimal
rustup default stable
rustup target add x86_64-pc-windows-gnu wasm32-unknown-unknown

# Docker runs the image the browser version is built in.
systemctl enable --now docker 2>/dev/null || service docker start || true
if ! docker info >/dev/null 2>&1; then
  echo "Docker does not run here. In a Proxmox container, turn on nesting (Options > Features > Nesting) and run this again." >&2
fi

# Swap, so that linking does not run out of memory.
mem=$(awk '/MemTotal/ {print int($2/1024/1024)}' /proc/meminfo)
if [ "$mem" -lt 8 ] && ! swapon --show | grep -q .; then
  if fallocate -l 6G /swapfile 2>/dev/null && chmod 600 /swapfile && mkswap /swapfile && swapon /swapfile; then
    grep -q '^/swapfile' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
  else
    rm -f /swapfile
    echo "No swap could be made here (a container cannot have its own). Give the machine 8 GB of memory, or swap from its host." >&2
  fi
fi

# A page on the local network to download the builds from (build-all.sh
# puts each build there): http://<this machine>:8080/
mkdir -p /srv/mendy-builds
cat > /etc/nginx/sites-available/mendy-builds <<'NGINX'
server {
    listen 8080;
    root /srv/mendy-builds;
    autoindex on;
    autoindex_exact_size off;
    autoindex_localtime on;
    # Installers are downloaded, not opened.
    location ~ \.(exe|zip|gz)$ { add_header Content-Disposition attachment; }
}
NGINX
ln -sf /etc/nginx/sites-available/mendy-builds /etc/nginx/sites-enabled/mendy-builds
nginx -t
systemctl enable --now nginx 2>/dev/null || service nginx start || true
systemctl reload nginx 2>/dev/null || service nginx reload || true

echo "Ready: $(rustc --version), $(x86_64-w64-mingw32-g++ --version | head -1), $(makensis -VERSION 2>/dev/null || echo 'no makensis')"
