# Platforms: macOS, Linux, Windows

The app is one GPUI binary. It is built and run **from source** with the run script of the OS; there are no installers or packages. This page lists, per OS, what to install, how to start it and **what was checked and what was not**. Where a line says "inferred" it comes from reading source or documentation, not from running anything.

| OS | Start | State |
|----|-------|-------|
| macOS | `./run-mac.sh` | the reference platform: everything in the README was checked here |
| Linux | `./run-linux.sh` | builds, passes its tests and runs in an Ubuntu 24.04 **aarch64** VM (X11 and a headless Wayland compositor); never run on a real desktop or on x86_64 (see "Linux: checked and not checked") |
| Windows | `.\run-windows.ps1` | **compiled with `cargo xwin check`, never run**: there is no Windows machine, so no Windows behaviour has been seen (see "Windows: compiled, not run") |

All three scripts check `rustup`, install the toolchain pinned in `rust-toolchain.toml`, set `BT_RUNTIME_DIR` to `.runtime` in the checkout (owner-only) and run `cargo run --locked --release -p blazing-telesram`.

## What every platform shares

- **Private storage.** The session, the cache, the downloaded media and the logs live under `BT_RUNTIME_DIR`. The app creates every directory and file it makes there **owner-only** (mode `0700`/`0600` on Unix; on Windows a protected ACL with one allow entry, below). The directory `BT_RUNTIME_DIR` points at is not rewritten by the app: the run scripts make it owner-only, and so should you if you set it yourself. This protects against **other accounts**, not against an administrator, `root`, SYSTEM or other processes of the same user: they can read the session file as the app can.
- **Downloads** go to the system Downloads folder: `$HOME/Downloads` on macOS, the Downloads known folder on Windows, `XDG_DOWNLOAD_DIR` on Linux (`~/Загрузки` on a Russian desktop). A file name is cleaned for the OS (on Windows `<>:"|?*` and control characters become `_`, trailing dots and spaces are dropped, reserved device names such as `CON` get a `_` prefix). A name that is taken becomes `name (1).ext`; the app never replaces a file.
- **Shortcuts.** The primary modifier is Cmd on macOS and Ctrl elsewhere: Ctrl+F search, Ctrl+Shift+L the log, Ctrl+A/C/V/X/Z in text fields, and Ctrl+Q quits on Linux. The label of the file-manager action is «Показать в Finder», «Показать в Проводнике» (Windows) or «Показать в папке» (Linux, where the file manager is not known).
- **Sign-in.** On macOS the sign-in page is a view inside the app. On Linux and Windows it is a window of its own, opened by a **helper process**: the same executable started with `--sign-in-helper`. It shows Yandex's sign-in page and prints the session cookies to a pipe when the sign-in is done. The cookies never appear in the command line, the environment, a file or a log. That keeps them from other accounts and from log readers, not from other processes of the same user (they can read process memory where the OS allows it). If the window cannot be opened, the app says so and quits; there is no cookie-paste fallback.

## Linux

### Install

Debian and Ubuntu names; other distributions are not verified (find the equivalents of the `pkg-config` modules below).

```bash
sudo apt-get install -y build-essential pkg-config libssl-dev libwebkit2gtk-4.1-dev libgtk-3-dev libasound2-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig1-dev \
  libvulkan1 mesa-vulkan-drivers xdg-utils fonts-noto-core fonts-noto-color-emoji
```

Then install Rust with `rustup` (the run script installs the pinned toolchain). No `cmake` is needed.

| Package | Why |
|---------|-----|
| `libwebkit2gtk-4.1-dev`, `libgtk-3-dev` | the sign-in window (WebKitGTK in GTK 3); linked into the one binary, so the app does not start without `libwebkit2gtk-4.1` |
| `libasound2-dev` | voice messages (ALSA; PulseAudio and PipeWire are reached through their ALSA plugins) |
| `libssl-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev`, `libx11-xcb-dev`, `libxcb1-dev`, `libfontconfig1-dev` | the build and the window (X11 and Wayland) |
| `libvulkan1`, `mesa-vulkan-drivers` (or your GPU vendor's Vulkan driver) | GPUI draws through Vulkan; there is no other renderer |
| `xdg-utils` | opening a video or a folder (`xdg-open`) |
| `fonts-noto-core` | Cyrillic and Latin text |
| `fonts-noto-color-emoji` (**recommended**) | colour emoji in the reaction chips. Without it some emoji draw in monochrome from a fallback font and some as an empty box (seen with the package removed: 😀 👍 ❤ monochrome, 🎉 a box); nothing crashes |

All of these were installed in the Linux VM and the build found nothing missing; which of them the build could do without was not bisected.

### Start

`./run-linux.sh`. Before it starts `cargo` it checks that `pkg-config` knows `webkit2gtk-4.1`, `gtk+-3.0`, `alsa`, `openssl`, `xkbcommon`, `wayland-client` and `fontconfig`, that the Vulkan loader (`libvulkan.so.1`, from `ldconfig -p`) is installed and that a Vulkan driver is installed (a `*.json` in `/usr/share/vulkan/icd.d`, `/etc/vulkan/icd.d`, `/usr/local/share/vulkan/icd.d` or `~/.local/share/vulkan/icd.d`; when `VK_DRIVER_FILES` is set, or else `VK_ICD_FILENAMES`, those directories are not looked at and at least one of the files it names must exist, so an empty value counts as no driver, as it does for the Vulkan loader). For every miss it prints the `apt install` line and exits without starting `cargo`.

**Vulkan.** The check says a loader and a driver are installed, **not that a Vulkan device works**. GPUI starts the GPU inside `Application::new()`, before any window, so with no working device it stops with its own panic and the app cannot show a hint. Recorded in the VM with `VK_DRIVER_FILES=/nonexistent`: exit status 101, no window, and on X11 stderr ends in `Unable to init GPU context` / `NoSupportedDeviceFound` (on Wayland `Unable to init GPU context: NoSupportedDeviceFound`). A machine whose driver has no Vulkan device ends the same way. Starting the binary by hand, not through `run-linux.sh`, skips the check. An installed driver in a place the loader reads but the check does not (for example under `$XDG_DATA_DIRS`) makes the script ask for packages you may not need; start the binary by hand then.

### Notifications

A new message in a window that is not in front shows a desktop notification through the freedesktop notification service (D-Bus `org.freedesktop.Notifications`), so a notification daemon must be running; GNOME Shell, KDE Plasma, `mako` and `dunst` are such daemons. With none running there are no notifications and nothing else changes. No `.desktop` file is needed.

**The click depends on the daemon.** `dunst` by default closes a notification on a left click without telling the app; to open the chat on a click set, in `dunstrc`:

```ini
mouse_left_click = do_action, close_current
```

GNOME Shell, KDE Plasma and `mako` are **inferred** to invoke the default action on a click; they were **not tested**. A daemon that restarts while the app runs was not tested either (whether the app's subscription survives is inferred).

### Unread badge

None on Linux. The only API that reaches a launcher needs an installed desktop entry and a matching window `app_id`, which is packaging; and the receiving side (dash-to-dock, KDE's task manager) is not available here to check. Stock GNOME shows no badge at all.

### Window and title bar

On Linux the window asks for client-side decorations; when the compositor then reports client decorations, the app draws its own 32 px title bar (title, minimise, maximise, close, drag to move, double click to maximise, resize at the edges). A compositor with a decoration server (sway, KDE, X11 with a window manager) may answer server-side, and then it draws the frame. **Never seen on a compositor without a decoration server** (GNOME's Mutter is the case it exists for): that path rests on reading GPUI's source. Under X11 with no window manager GPUI paints its first frame only after some event reaches the window; every real session has a window manager.

### Sound

Voice messages are decoded in the app and played through ALSA (`rodio`/`cpal`). With no usable output device the voice message reports that there is no output, and ALSA prints several `ALSA lib ...` lines on stderr first. **No voice message has been heard on Linux**: the VM has a sound card but no usable device.

### Linux: checked and not checked

Checked, in `bt-vm-linux` (Ubuntu 24.04, **aarch64**, 4 CPUs; not x86_64: the sources are the same but that target was not built):

- `cargo build --workspace --all-targets --locked` with no warnings; `cargo test --workspace --locked` (the GPUI test platform needs no window) with `TMPDIR` on tmpfs (`/dev/shm/<dir>`): on the VM's disk, which fsyncs for real, two `bt-chat-core` tests (`..._after_the_live_log_overflowed`, 300 durable writes against a 5 s deadline) time out and pass on tmpfs (see `docs/vm.md` and tasks 1.7), so on a slow disk they fail without a bug; `cargo clippy` with no new finding.
- The GPUI window renders over `lavapipe` on **X11** (with `openbox`) and on **Wayland** under headless **sway**; an X11 click reaches a handler. The Cyrillic line and colour emoji draw.
- The sign-in helper, on X11 (Xvfb + `openbox`) and on Wayland (headless sway): the app's waiting window and the helper's window both show; a local HTTPS test page that sets a `Session_id` cookie makes the helper hand the cookie to the app, which then tries to verify it (the test server refuses, so the sign-in ends in the app's verification failure; no cookie value reached a log or stderr); closing a window and Отмена (X11 only) end the helper and the app without leaving a process or a session file. A scratch helper also exited when its stdin was closed. **No real Yandex sign-in** was made on Linux.
- Notifications over a private session bus with `dunst` 1.9.2: a notification is shown, a real `xdotool` click on it (with the `dunst` setting above) reaches the app as a click, and withdrawing removes it; with no daemon the app reports that notifications are denied.
- Voice decoding against Opus files with a pre-skip, a short last granule, a non-zero gain and stereo (the frame counts agree with `ffprobe` and `opusinfo`).
- `run-linux.sh`'s preflight against shims for `cargo`, `pkg-config` and `ldconfig`.

Not checked: any real desktop (GNOME Wayland and X11 are the targets of the user's hand check), a client-decoration compositor, a Wayland pointer click (headless `sway` had no pointer), `weston` headless (GPUI does not start on it), GNOME/KDE/`mako` notifications, a restarted daemon, `xdg-open` and the file manager (`reveal` returned at once with no desktop to show it), a sound heard, a real sign-in, x86_64, any distribution other than Ubuntu 24.04.

## Windows

### Compiled, not run

**Nothing on Windows has been run.** The Windows hand checks were dropped by decision (2026-11-29): there is no Windows machine. The code is checked only by `cargo xwin check --workspace --all-targets --locked --target x86_64-pc-windows-msvc` (the dev profile) from the macOS VM, which proves it compiles. Everything below is written as **untested**, and a missing symbol at link time or a run-time error would show first on a real machine. Windows is not claimed to work.

### Install (from the documentation, untested)

- Visual Studio Build Tools with the MSVC toolchain and a Windows SDK (the `x86_64-pc-windows-msvc` target of `rustup`).
- The WebView2 Evergreen runtime for the sign-in window. Without it the app says «Не удалось открыть окно входа: установите WebView2 Runtime» (the message was tested only through the exit-code path, never on a machine without the runtime).
- For a **release** build, `fxc.exe` of the Windows SDK: GPUI compiles its shaders with it (`GPUI_FXC_PATH`, `where.exe fxc.exe`, or `C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\fxc.exe`), else its build script stops with "Failed to find fxc.exe" (read from the source, **not run**). `run-windows.ps1` builds in release.

`.\run-windows.ps1` sets `BT_RUNTIME_DIR` to `.runtime` and replaces its ACL with one protected rule for the current user.

### Untested on Windows

- **Private storage (ACL).** Files and directories the app creates under `BT_RUNTIME_DIR` get the descriptor `D:P(A;OICI;FA;;;OW)`: protected, one allow entry for `OW` (OWNER_RIGHTS, "whoever owns the object"). Not checked: that `icacls` shows one entry for a file and for a directory made inside it, and what `OW` means in an **elevated** process (the owner may then be the Administrators group, and the entry would grant every administrator). The fallback (the user's SID from the process token) is **not built**. The protection is against other accounts only, not against an administrator, SYSTEM or the same user's other processes.
- **Sign-in.** The helper window uses `tao` and WebView2 (the loader is linked statically, **inferred**, not checked with `dumpbin`). Not checked: that Yandex's sign-in page works there (third-party cookies, two-factor), that the cookie is read, and the message when the runtime is missing («Не удалось открыть окно входа: установите WebView2 Runtime»).
- **Notifications (toast).** WinRT toasts through the `windows` crate. The app registers its Application User Model ID under `HKCU\Software\Classes\AppUserModelId` with a display name only: **no Start-menu shortcut and no COM activator**. Not checked: that Windows shows the toast of an unpackaged process under that name, that a click reaches the app (it is **inferred** that a click on a toast that has moved to the Action Center may not), the replace-by-message and per-chat withdraw behaviour (a toast with the same Tag and Group replaces the earlier one; both are 16-character digests to fit the pre-1703 limit; from Microsoft's documentation only) and the notification limit.
- **Unread badge.** An overlay icon on the taskbar button (`ITaskbarList3::SetOverlayIcon`) with the number drawn into a 32×32 icon: one or two characters as they are, three or more («100», «999+») as «99+», because the overlay is a 16-pixel square. The label is set at once and set again when the shell sends the window `TaskbarButtonCreated` (the button was made late, or Explorer restarted), after the taskbar object is made again. Not checked: that the overlay appears at all, that the message reaches the window's subclass (which needs the Common Controls 6 manifest GPUI embeds), how it looks at 100 % and 200 % scale, and whether «99+» is legible at 16 pixels.
- **Files.** Claiming a download's final name (`MoveFileExW` without replace), `SHOpenFolderAndSelectItems` through the reveal action, the local time offset (UCRT), the Downloads known folder, and the Windows file-name rules.
- **Voice** (WASAPI through `cpal`): nothing was heard. **Shortcuts, the log font (Consolas), the window size** on a real display: not seen.

## macOS

Install `rustup` (the script installs the pinned toolchain). `./run-mac.sh` builds, wraps the binary in an application bundle (`scripts/bundle.sh`, ad-hoc signed) and starts the executable inside it: macOS notifications need a bundle. A plain `cargo run` still works and shows the Dock badge only. The unread badge is the Dock badge. Everything here was checked on macOS; see the README.

## Known limits

- The Linux and Windows sign-in is a window of its own, not a pane of the chat window.
- Notifications: macOS, Linux (a daemon is needed) and Windows (untested); an unread badge only on macOS (Dock) and Windows (untested): none on Linux.
- No installers, packages or automatic builds for any OS.
