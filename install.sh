#!/bin/sh
# Installs the Flow OS desktop kit for the current user: the Appearance app, Installed Apps, RGB
# Lighting, OS Switcher, and the Mac-style dock with its Launchpad and GNOME-style top bar. Nothing
# outside your home folder is changed. (OS Switcher asks for your password when you first open it.)
#   ./install.sh              install (downloads WhiteSur icons and gtk4-layer-shell if missing)
#   ./install.sh --uninstall  put Flow's look, top bar and taskbar back, then remove the apps
set -e
here="$(cd "$(dirname "$0")" && pwd)"
# RGB Lighting and OS Switcher are written in Rust: build them wherever Rust and GTK's build files
# are (this may be a container, before switching to the host below). Without them the other apps
# install as usual.
if [ "$1" != "--uninstall" ] && command -v cargo >/dev/null \
   && pkg-config --exists gtk4 libadwaita-1 2>/dev/null; then
  echo "Building RGB Lighting..."
  (cd "$here/flow-rgb" && cargo build --release --quiet)
  echo "Building OS Switcher..."
  (cd "$here/flow-switcher" && cargo build --release --quiet)
fi
if [ -n "$CONTAINER_ID" ] && command -v distrobox-host-exec >/dev/null; then
  exec distrobox-host-exec sh "$here/install.sh" "$@"     # Flow apps run on the host
fi
BIN="$HOME/.local/bin"; APPS="$HOME/.local/share/applications"
DOCKLIB="$HOME/.local/share/flow-dock/lib"; ICONS="$HOME/.local/share/icons"

if [ "$1" = "--uninstall" ]; then
  [ -x "$BIN/flow-appearance" ] && python3 "$BIN/flow-appearance" --apply flow || true
  # Wait until Flow's shell has its top bar and taskbar again before the dock is removed.
  [ -x "$BIN/flow-dock" ] && python3 "$BIN/flow-dock" --show-taskbar || true
  rm -f "$BIN/flow-dock" "$BIN/flow-appearance" "$BIN/flow-apps" "$APPS/org.flowos.Appearance.desktop" \
        "$APPS/org.flowos.InstalledApps.desktop" "$ICONS/hicolor/scalable/apps/org.flowos.Appearance.svg" \
        "$ICONS/hicolor/scalable/apps/org.flowos.InstalledApps.svg" "$HOME/.config/autostart/flow-dock.desktop" \
        "$HOME/.config/autostart/flow-appearance-login.desktop" \
        "$BIN/flow-rgb" "$APPS/org.flowos.RGB.desktop" "$ICONS/hicolor/scalable/apps/org.flowos.RGB.svg" \
        "$HOME/.config/autostart/flow-rgb-restore.desktop" \
        "$BIN/flow-switcher" "$APPS/org.flowos.Switcher.desktop" \
        "$ICONS/hicolor/scalable/apps/org.flowos.Switcher.svg" \
        "$ICONS/hicolor/symbolic/apps/org.flowos.Switcher-symbolic.svg"
  rm -rf "$HOME/.local/share/flow-desktop-kit" "$HOME/.local/share/flow-switcher" "$HOME/.cache/flow-switcher"
  # The pointer override (a "FlowOS-Cursors" theme in the home folder), only if Appearance wrote it.
  if head -1 "$ICONS/FlowOS-Cursors/index.theme" 2>/dev/null | grep -q "^# Written by Flow Appearance"; then
    rm -rf "$ICONS/FlowOS-Cursors"
  fi
  if [ -f /etc/udev/rules.d/60-flow-rgb.rules ]; then
    echo "RGB Lighting's access rule stays; to remove it: sudo rm /etc/udev/rules.d/60-flow-rgb.rules"
  fi
  if [ -x /usr/local/libexec/flow-switcher-helper ]; then
    echo "OS Switcher's permission and the space it set aside stay; to remove them:"
    echo "  sudo /usr/local/libexec/flow-switcher-helper remove"
  fi
  echo "Removed. Flow's look, top bar, taskbar, Super key and pointer are back."
  echo "(WhiteSur icons and the macOS/We10XOS pointers stay in $ICONS; delete them if you like.)"
  exit 0
fi

# gtk4-layer-shell, from the Arch mirror, checked against pacman's signed package list.
if [ ! -e "$DOCKLIB/libgtk4-layer-shell.so.0" ] && [ ! -e /usr/lib/libgtk4-layer-shell.so.0 ]; then
  echo "Getting gtk4-layer-shell…"
  tmp="$(mktemp -d)"; url="$(pacman -Sp gtk4-layer-shell)"; pkg="$(basename "$url" | sed 's/-x86_64.pkg.tar.zst$//')"
  curl -fsSL -o "$tmp/pkg.tar.zst" "$url"
  want="$(bsdtar -xOf /var/lib/pacman/sync/extra.db "$pkg/desc" | awk '/%SHA256SUM%/{getline;print}')"
  got="$(sha256sum "$tmp/pkg.tar.zst" | cut -d' ' -f1)"
  [ -n "$want" ] && [ "$want" = "$got" ] || { echo "gtk4-layer-shell checksum mismatch, stopping"; exit 1; }
  mkdir -p "$tmp/x" "$DOCKLIB/girepository-1.0"; bsdtar -xf "$tmp/pkg.tar.zst" -C "$tmp/x"
  cp -a "$tmp/x/usr/lib/"libgtk4-layer-shell.so* "$DOCKLIB/"
  cp "$tmp/x/usr/lib/girepository-1.0/Gtk4LayerShell-1.0.typelib" "$DOCKLIB/girepository-1.0/"
  rm -rf "$tmp"
fi

# WhiteSur icons, from the author's GitHub (only icon files are copied; no downloaded code runs).
if [ ! -d "$ICONS/WhiteSur" ]; then
  echo "Getting WhiteSur icons…"
  tmp="$(mktemp -d)"
  curl -fsSL https://codeload.github.com/vinceliuice/WhiteSur-icon-theme/tar.gz/refs/heads/master | tar -xz -C "$tmp"
  bash "$here/whitesur-install.sh" "$tmp/WhiteSur-icon-theme-master"
  rm -rf "$tmp"
fi

# Pointer themes: macOS (ful1e5/apple_cursor) and a Windows look (yeyushengfan258/We10XOS-cursors).
if [ ! -d "$ICONS/macOS/cursors" ]; then
  echo "Getting macOS pointers…"
  tmp="$(mktemp -d)"
  curl -fsSL https://github.com/ful1e5/apple_cursor/releases/download/v2.0.1/macOS.tar.xz | tar -xJ -C "$tmp"
  rm -rf "$ICONS/macOS"; cp -a "$tmp/macOS" "$ICONS/macOS"; cp "$tmp/LICENSE" "$ICONS/macOS/LICENSE"
  rm -rf "$tmp"
fi
if [ ! -d "$ICONS/We10XOS-cursors/cursors" ]; then
  echo "Getting Windows-style pointers…"
  tmp="$(mktemp -d)"
  curl -fsSL https://codeload.github.com/yeyushengfan258/We10XOS-cursors/tar.gz/refs/heads/master | tar -xz -C "$tmp"
  rm -rf "$ICONS/We10XOS-cursors"; cp -a "$tmp/We10XOS-cursors-master/dist" "$ICONS/We10XOS-cursors"
  cp "$tmp/We10XOS-cursors-master/LICENSE" "$ICONS/We10XOS-cursors/LICENSE"
  rm -rf "$tmp"
fi

install -Dm755 "$here/flow-dock" "$BIN/flow-dock"
install -Dm755 "$here/flow-appearance" "$BIN/flow-appearance"
install -Dm755 "$here/flow-apps" "$BIN/flow-apps"
install -Dm644 "$here/org.flowos.Appearance.svg" "$ICONS/hicolor/scalable/apps/org.flowos.Appearance.svg"
install -Dm644 "$here/org.flowos.InstalledApps.svg" "$ICONS/hicolor/scalable/apps/org.flowos.InstalledApps.svg"
# A copy of this script, so Installed Apps can uninstall the kit.
install -Dm755 "$here/install.sh" "$HOME/.local/share/flow-desktop-kit/install.sh"
mkdir -p "$APPS"
sed "s|^Exec=.*|Exec=$BIN/flow-appearance|" "$here/org.flowos.Appearance.desktop" > "$APPS/org.flowos.Appearance.desktop"
sed "s|^Exec=.*|Exec=$BIN/flow-apps|" "$here/org.flowos.InstalledApps.desktop" > "$APPS/org.flowos.InstalledApps.desktop"
if [ -x "$here/flow-rgb/target/release/flow-rgb" ]; then
  install -Dm755 "$here/flow-rgb/target/release/flow-rgb" "$BIN/flow-rgb"
  install -Dm644 "$here/flow-rgb/org.flowos.RGB.svg" "$ICONS/hicolor/scalable/apps/org.flowos.RGB.svg"
  sed "s|^Exec=.*|Exec=$BIN/flow-rgb|" "$here/flow-rgb/org.flowos.RGB.desktop" > "$APPS/org.flowos.RGB.desktop"
else
  echo "RGB Lighting skipped: it needs Rust to build. On Flow OS: sudo pacman -S rust pkgconf, then run this again."
fi
# The helper is only copied beside the app here. "Allow" in OS Switcher installs it, with your password.
if [ -x "$here/flow-switcher/target/release/flow-switcher" ]; then
  install -Dm755 "$here/flow-switcher/target/release/flow-switcher" "$BIN/flow-switcher"
  install -Dm755 "$here/flow-switcher/target/release/flow-switcher-helper" \
    "$HOME/.local/share/flow-switcher/flow-switcher-helper"
  install -Dm644 "$here/flow-switcher/org.flowos.Switcher.svg" "$ICONS/hicolor/scalable/apps/org.flowos.Switcher.svg"
  install -Dm644 "$here/flow-switcher/org.flowos.Switcher-symbolic.svg" \
    "$ICONS/hicolor/symbolic/apps/org.flowos.Switcher-symbolic.svg"
  sed "s|^Exec=.*|Exec=$BIN/flow-switcher|" "$here/flow-switcher/org.flowos.Switcher.desktop" \
    > "$APPS/org.flowos.Switcher.desktop"
else
  echo "OS Switcher skipped: it needs Rust to build. On Flow OS: sudo pacman -S rust pkgconf, then run this again."
fi
gtk-update-icon-cache -q -t "$ICONS/hicolor" 2>/dev/null || true
update-desktop-database "$APPS" 2>/dev/null || true

# A pointer picked earlier: (re)apply it, so it also shows from the start of the next session.
[ -f "$HOME/.config/autostart/flow-appearance-login.desktop" ] && python3 "$BIN/flow-appearance" --login || true

# A dock that is already running switches to the new version now, not at the next sign-in.
old="$(pgrep -f "python3 $BIN/flow-dock\$" || true)"
if [ -n "$old" ]; then
  kill $old 2>/dev/null || true
  sleep 1
  if command -v systemd-run >/dev/null; then
    setsid systemd-run --user --scope --quiet --collect --unit "flow-dock-$(date +%s)" "$BIN/flow-dock" \
      >/dev/null 2>&1 </dev/null &
  else
    setsid "$BIN/flow-dock" >/dev/null 2>&1 </dev/null &
  fi
  echo "Restarted the dock."
fi
echo "Installed. Open \"Appearance\" from the Start menu."
