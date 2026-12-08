#!/bin/bash
# Builds Aflos in release and installs it for this user (no root): aflos and
# mesh-node in ~/.local/bin, Aflos's icons and a .desktop entry. The Linux
# counterpart of build.ps1 + aflos.iss.
#
# mesh-node comes from a Mesh-Node checkout next to this one, or from
# $MESH_NODE; without one, Aflos installs without its own network.
#
#   installer/install-linux.sh              build and install
#   ./install-linux.sh                      in an unpacked release: install it
#   installer/install-linux.sh --uninstall  remove them, and everything Aflos keeps:
#                                           your identity, accounts, chats, settings
#
# WhatsApp and Discord (aflos-wa, aflos-dc) were bundled until 0.7.0; an
# earlier install's copies are removed. Other networks are integrations now.
#
# Upgrading from Mesh (before the rename): its mesh, mesh-wa, mesh-dc, menu
# entry and icon are removed, and ~/.local/bin/mesh is left as a link to
# aflos, which Mesh 0.3.1's updater starts after installing. Aflos copies
# Mesh's accounts and settings on its first start and keeps the old ones.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
bin="$HOME/.local/bin"
share="${XDG_DATA_HOME:-$HOME/.local/share}"
apps="$share/applications"
icons="$share/icons/hicolor"
configs="${XDG_CONFIG_HOME:-$HOME/.config}"
sizes="16 32 48 64 128 256 512"

# Our link from an earlier install (never someone else's ~/.local/bin/mesh).
ours_mesh_link() { [[ -L "$bin/mesh" && "$(readlink "$bin/mesh")" == aflos ]]; }

if [[ "${1:-}" == --uninstall ]]; then
  rm -fv "$bin/aflos" "$bin/mesh-node" "$bin/mesh-fx" "$apps/aflos.desktop" "$icons/scalable/apps/aflos.svg"
  for s in $sizes; do rm -fv "$icons/${s}x${s}/apps/aflos.png"; done
  if ours_mesh_link; then rm -fv "$bin/mesh"; fi
  # Everything Aflos keeps (and Mesh's folders from before the rename), and
  # the "keep unlocked" keys in the keyring. Not an AFLOS_DATA folder of your own.
  rm -rf "$share/aflos" "$share/aflos.migrating" "$share/mesh" "$configs/aflos" "$configs/aflos.migrating" "$configs/mesh"
  rm -rf "${TMPDIR:-/tmp}"/aflos-update-*
  if command -v secret-tool > /dev/null; then secret-tool clear service mesh-node || true; fi
  echo "Aflos and everything it kept here are removed."
  exit 0
fi

here=$(cd "$(dirname "$0")" && pwd)
if [[ -x "$here/aflos" ]]; then
  # An unpacked release download: the binaries sit beside this script.
  app="$here/aflos" engine="$here/mesh-node" fx="$here/mesh-fx" hicolor="$here/hicolor"
else
  (cd "$root" && cargo build --release -p aflos)
  node="${MESH_NODE:-$root/../Mesh-Node}"
  engine="$node/target/release/mesh-node" fx="$node/target/release/mesh-fx"
  if [[ -f "$node/Cargo.toml" ]]; then
    (cd "$node" && cargo build --release -p mesh-node -p mesh-fx)
  fi
  app="$root/target/release/aflos" hicolor="$root/crates/aflos/assets/hicolor"
fi

mkdir -p "$bin" "$apps"
install -m755 "$app" "$bin/aflos"
# Over a Mesh install (its menu entry is the sign): drop its files, and point
# its ~/.local/bin/mesh at aflos, which Mesh 0.3.1's updater starts after
# installing. Without a Mesh install, a mesh that's there is left alone.
if [[ -e "$apps/mesh.desktop" ]] || ours_mesh_link; then
  rm -f "$bin/mesh-wa" "$bin/mesh-dc" "$apps/mesh.desktop" "$icons/256x256/apps/mesh.png"
  ln -sfn aflos "$bin/mesh"
fi
rm -f "$bin/aflos-wa" "$bin/aflos-dc"
if [[ -x "$engine" ]]; then
  install -m755 "$engine" "$bin/mesh-node"
  # Voice plugins' host, found beside mesh-node (SPEC-voice-quality).
  if [[ -x "$fx" ]]; then
    install -m755 "$fx" "$bin/mesh-fx"
  fi
else
  echo "mesh-node not installed: no Mesh-Node checkout (set MESH_NODE)" >&2
fi
for s in $sizes; do
  install -Dm644 "$hicolor/${s}x${s}/apps/aflos.png" "$icons/${s}x${s}/apps/aflos.png"
done
install -Dm644 "$hicolor/scalable/apps/aflos.svg" "$icons/scalable/apps/aflos.svg"
cat > "$apps/aflos.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Aflos
GenericName=Chat client
Comment=Encrypted. Decentralized. Yours.
Exec="$bin/aflos"
Icon=aflos
StartupWMClass=aflos
Terminal=false
Categories=Network;InstantMessaging;Chat;
EOF
update-desktop-database "$apps" 2>/dev/null || true
# A newer folder date makes the desktop rescan the icons. (No icon-theme.cache
# here: a cache in your home folder goes stale and hides other apps' icons.)
touch "$icons"
echo "installed to $bin"
echo "Aflos is for people 18 and over (see TERMS.md)."
