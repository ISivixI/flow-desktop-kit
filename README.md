# Flow Desktop Kit

A GNOME look for Flow OS: a Mac-style dock with magnification, a GNOME-style top bar, a Launchpad on
the Super key, and one simple **Appearance** app to set it all up, or to put Flow's own look back.

> This is an unofficial community project. It isn't made by or affiliated with the Flow OS team.

![The Appearance app](docs/appearance.png)

![The top bar](docs/topbar.png)

## What you get

- **Appearance**: one window to switch between *GNOME with Mac dock* and *Flow classic*, then
  fine-tune light/dark, accent colour, window buttons, font, icons, pointer, dock and top bar.
- **Mac-style dock**: replaces Flow's taskbar. WhiteSur icons, magnification, running-app dots,
  pinned apps you can drag to reorder, Trash, and a right-click menu.
- **Launchpad**: press **Super** (or click the grid icon on the dock) for a full-screen app grid with
  search. Type to search, Enter opens the first match, Esc or a click on empty space closes it.
- **GNOME-style top bar**: replaces Flow's top bar.
  - Left: workspace dots (click for the Launchpad, scroll to switch workspace) and the app you're
    using (click for New Window / Quit).
  - Middle: the clock (click for a calendar and your notifications).
  - Right: tray icons, Flow's performance mode (Normal, Gaming, Energy Saver, Minimal), then Wi-Fi,
    volume and power, which open Flow's quick settings. Scroll there to change the volume.
- **Hide on maximize**: maximize a window and the dock and top bar slide away. Push the pointer to
  the bottom edge for the dock, or rest it at the top edge for the bar.
- **Pointers**: Flow, GNOME, macOS or Windows-style, in Normal or Large.
- **Installed Apps**: every app on the PC in one list, with search, sizes, Open and **Uninstall**.
  Uninstall always asks first and uses the right tool for each kind of app:

  | Kind of app | How it's removed |
  | --- | --- |
  | Flatpak | `flatpak uninstall`. Deleting its settings and data is a separate, opt-in tick box that shows how much space they use. |
  | Velotic Store Essentials, makers' installers | Flow's own `flow-store-helper remove` (asks for your password when needed) |
  | Android apps | Flow's `flow-android-remove` |
  | Windows programs | Their own uninstaller, via `flow-exe --uninstaller` |
  | Small apps in your home folder | Menu entry and program moved to the Trash, so you can restore them |
  | This kit | Its own uninstaller |

  Apps that came with Flow OS are listed too, but have no Uninstall button: Flow needs some of them.
- **RGB Lighting** (written in Rust): set the colour and effect of fans and LED strips on an ASRock
  motherboard's RGB headers (Polychrome RGB, USB `26ce:01a2`). 14 effects (Static, Breathing,
  Flash, Colour cycle, Rainbow, Wave and more), colour swatches or any colour, a speed slider, one
  look for every header or each header on its own. Changes show at once and come back at sign-in.
  The first time, **Allow access** adds a one-line system rule (it asks for your password) so your
  account can talk to the lighting controller.

![RGB Lighting](docs/rgb-lighting.png)

- **OS Switcher** (written in Rust): finds the other systems on this PC (Windows, Fedora, Bazzite and
  more) and goes straight to one, with no boot menu. **Switch** saves your open apps to disk so they
  are there when you return. **Restart** closes them. It's also in the top bar, next to the
  performance mode.

![OS Switcher](docs/os-switcher.png)

![OS Switcher in the top bar](docs/os-switcher-topbar.png)

![Dock and top bar settings](docs/appearance-dock-topbar.png)

![Performance mode menu](docs/performance-mode.png)

## Install

You need Flow OS on its normal **Wayfire** desktop. Everything else the kit needs (Python, GTK 4 and
libadwaita) comes with Flow.

1. Download this repository: click **Code → Download ZIP** above and unzip it, or run
   `git clone https://github.com/ISivixI/flow-desktop-kit.git`.
2. Open a terminal in the folder and run:

   ```sh
   ./install.sh
   ```

3. Open **Appearance** from the Start menu and pick **GNOME with Mac dock**.

Installed Apps, RGB Lighting and OS Switcher also appear in the Start menu. RGB Lighting and OS
Switcher are built from source when Rust is available; on Flow OS, `sudo pacman -S rust pkgconf`
before running the installer.

The installer only writes to your home folder and never asks for a password. (OS Switcher and RGB
Lighting ask for it when you first open them.) If they're missing it downloads:
- [gtk4-layer-shell](https://github.com/wmww/gtk4-layer-shell), from the Arch mirror, checked against
  pacman's signed package list
- the [WhiteSur icons](https://github.com/vinceliuice/WhiteSur-icon-theme) (only the icon files are
  copied; no downloaded code is run)
- the [macOS](https://github.com/ful1e5/apple_cursor) and
  [We10XOS](https://github.com/yeyushengfan258/We10XOS-cursors) pointer themes

Running `./install.sh` again updates an existing install and restarts the dock.

## Remove

Pick **Flow classic** in Appearance to go back to Flow's own look at any time. To remove the kit
completely:

```sh
./install.sh --uninstall
```

This puts Flow's look, top bar, taskbar, Super key and pointer back, then removes the apps. The
downloaded icon and pointer themes stay in `~/.local/share/icons`; delete them if you like.

## Using the dock

| Action | What happens |
| --- | --- |
| Click | Opens the app, or brings its window to the front. Clicking the front app minimizes it; an app with several windows cycles through them. |
| Middle-click | Opens a new window |
| Right-click | New Window, Keep in / Remove from Dock, Quit, Dock Settings |
| Drag a pinned icon | Moves it along the dock |
| Apps (grid icon) | Opens the Launchpad (Flow's Start menu is still on Ctrl+Esc) |

## Known limits

- If you change light/dark in **Flow's own Settings**, Flow rewrites its crimson GTK styling. Pick
  *GNOME with Mac dock* in Appearance again to fix it. Switching modes in Appearance is safe.
- Flow's own window frames (for apps that don't draw their own title bar) keep their Windows-style
  buttons. The Window buttons setting affects GTK and libadwaita apps.
- If your graphics driver fails (for example when an NVIDIA PC wakes from sleep), Flow starts its
  light desktop with "basic display", where the CPU draws the screen. To stay smooth, the
  dock's panel and the Launchpad then turn solid (so the wallpaper behind them isn't redrawn every
  frame), the dock draws with GTK's CPU renderer at up to 60 frames a second, and the Launchpad
  appears without its fade. Magnification stays on. Window dots,
  hide on maximize and workspaces need Flow's normal Wayfire desktop.
- In Flow's light desktop the Large pointer size doesn't apply; the pointer style does.

## How it works

- Flow's shell reads the parts it shows from `FLOW_NATIVE_PARTS`. The dock restarts it without
  `taskbar` and `bar` (`flow-dock --hide-taskbar`; `--show-taskbar` puts them all back), in its own
  systemd scope, so stopping the dock never takes Flow's shell down with it.
- Windows, workspaces and actions come from Wayfire's IPC socket. The top bar opens Flow's own
  panels with `flow-shell ipc call control toggle` and `notifications toggle`, and switches modes
  with `flow-mode`.
- Tray icons use the standard StatusNotifierItem protocol. If Flow's shell isn't providing the tray
  service, the dock does.
- Super: the dock points the `<super>` entry of Wayfire's `command/bindings` at the Launchpad, over
  D-Bus (`org.flowos.Dock`, action `launchpad`). If the dock isn't running, Super falls back to
  Flow's Start menu.
- Pointer: Flow tells every program (its light desktop, its shell, Xwayland apps like Steam) to use
  the pointer theme `FlowOS-Cursors`. Appearance puts a theme of that name in
  `~/.local/share/icons` that points at the pointer you picked, and home-folder themes come first,
  so your pointer shows from the start of each session. It's also set live through Wayfire's
  `input/cursor_theme`, gsettings and GTK's settings.ini. Picking Flow's pointer, or uninstalling,
  removes it.
- When a maximized window is restored, Wayfire scales it by how much the free screen area changed.
  Hiding the dock and bar changes that, so the dock puts restored windows back at their exact size.
- Settings live in `~/.config/flow-dock/config.json`, and the dock reloads them live. The GNOME look
  writes `~/.config/gtk-{3,4}.0/gtk.css` and gsettings; Flow's originals are backed up in
  `~/.local/share/flow-appearance/flow-backup`, and *Flow classic* restores them exactly.

Built and tested on Flow OS with Wayfire, December 2026 (OS Switcher: see below).

### RGB Lighting

- It finds the controller under `/sys/class/hidraw`, and talks to it with 64-byte HID reports. It only
  *reads* the controller's tables (which headers are in use, LED counts, red/green order) and *sets
  zones* (effect, colour, speed); it never rewrites the controller's own configuration.
- Access: `/etc/udev/rules.d/60-flow-rgb.rules` tags the controller `uaccess`, so the person signed
  in at the screen (not every account) can use it.
- Your choice is kept in `~/.config/flow-rgb/settings.json` and put back at sign-in by
  `flow-rgb --restore`. From a terminal: `flow-rgb --probe`, `flow-rgb --set all static ff0000`.

### OS Switcher

> New: tested in a virtual PC with Fedora, not yet on Flow OS itself or with NVIDIA graphics. Save
> your work before your first Switch.

- It reads the boot entries your motherboard keeps (UEFI) and sets `BootNext`: which one starts next,
  one time only. The normal boot order is never changed.
- **Allow** installs a small helper at `/usr/local/libexec/flow-switcher-helper`, and a rule in
  `/etc/polkit-1/rules.d/49-flow-switcher.rules` that lets your account run it without a password
  while you're signed in at the screen. The helper can only choose the next system, set up Switch, and
  undo both.
- **Switch** hibernates Flow, then restarts instead of switching off. It needs disk space about the
  size of your memory. If that isn't there yet, **Set up** makes a swap file in `/var/lib/flow-switcher`,
  adds it to `/etc/fstab`, and adds the `resume` step to the files that start Flow. If the new startup
  files don't check out, it puts everything back.
- Linux can't hibernate while Secure Boot is on. Restart still works then.
- Before it hibernates, it disconnects the disks another system could write to (the boot partition,
  Windows disks, USB disks) and connects them again when you return. If one is in use, it stops and
  tells you which.
- While Flow is saved, don't change its own partition from the other system.
- To come back, restart the other system and pick Flow as usual. On Windows, turn off Fast Startup if
  you want to open Windows disks in Flow.
- From a terminal: `flow-switcher --list`. To undo Allow and Set up:
  `sudo /usr/local/libexec/flow-switcher-helper remove`.

## Credits and licence

- Appearance app icon and the dock's default icons: [WhiteSur icon theme](https://github.com/vinceliuice/WhiteSur-icon-theme)
  by vinceliuice (GPL-3.0). `whitesur-install.sh` follows WhiteSur's own install steps.
- [gtk4-layer-shell](https://github.com/wmww/gtk4-layer-shell) (MIT).
- Pointers: [apple_cursor](https://github.com/ful1e5/apple_cursor) and
  [We10XOS-cursors](https://github.com/yeyushengfan258/We10XOS-cursors) (GPL-3.0).

- RGB Lighting's knowledge of the ASRock Polychrome USB protocol comes from studying
  [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB)'s controller source; the implementation is
  the kit's own.

The kit itself is released under the [GNU General Public License v3.0](LICENSE).
