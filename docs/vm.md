# Running the project in the Tart VM

Hard rule: `cargo`, `bt-probe`, the app and every check run **only inside a Tart VM**: `bt-vm` (macOS guest) for everything, `bt-vm-linux` (Ubuntu guest, section 5) for the Linux checks. Never on the host, never open GUI windows on the host. `git` and `openspec` run on the host.

## 1. Starting the VM (main session / human only)

Agents never start, stop or restart the VM. The main session or a human owns it.

```bash
mkdir -p .runtime/vm
tart run bt-vm --no-graphics --net-bridged=<host interface> > .runtime/vm/bt-vm-run.log 2>&1
```

- `<host interface>` is the host network interface that carries the internet (the Wi-Fi or Ethernet one); `tart run bt-vm --net-bridged=list` shows the available interfaces.
- Run it as a long-lived process owned by something that outlives the shell (a supervised service, `launchd`, a dedicated terminal). A `tart run ... &` from a short-lived agent shell dies with that shell and SIGTERMs the VM.
- Why bridged: with the default shared NAT the VM resolved DNS but had no outbound TCP while the host ran a full-tunnel VPN. After a restart with the command above, outbound HTTPS worked (`curl` to `https://yandex.ru` returned 302, to `1.1.1.1` 301).
- Unconfirmed: `tart ip bt-vm` still reported a shared-NAT address after that restart, so it is not known whether bridging took effect or the restart alone fixed the network. If the network breaks again, retry the same restart before digging further.

## 2. Checks

```bash
tart list | grep bt-vm                    # is it running?
tart exec bt-vm curl -sS -m 10 -o /dev/null -w '%{http_code}\n' https://yandex.ru   # network from inside; expect 200/30x
```

The VM has no `route`, `ifconfig` or `ping`; use `curl` for connectivity. If the VM is stopped, report it to the main session and wait.

## 3. Per-agent workflow

Every agent uses its own `~/bt/src-<name>`; never the shared `~/bt/src`. `tart exec` has no `~/.cargo/bin` in `PATH`, hence `$VM`.

```bash
cd <your worktree>                        # absolute path
N=<YourName>
VM="export PATH=\$HOME/.cargo/bin:\$PATH; cd ~/bt/src-$N; "

# Sync tracked + untracked, no ignored files
tart exec bt-vm sh -c "rm -rf ~/bt/src-$N && mkdir -p ~/bt/src-$N"
git ls-files -co --exclude-standard -z | xargs -0 tar -cf - | tart exec -i bt-vm sh -c "tar -xf - -C ~/bt/src-$N"

# cargo: always --locked (--offline works too)
tart exec bt-vm sh -c "$VM cargo test --workspace --locked"
tart exec bt-vm sh -c "$VM cargo clippy --workspace --all-targets --locked"
tart exec bt-vm sh -c "$VM cargo build --locked --release -p yandex-proto --bin bt-probe"
tart exec bt-vm sh -c "$VM cargo build --locked --release -p blazing-telesram"
# the application bundle (notifications need it; signs ad-hoc, prints the executable's path)
tart exec bt-vm sh -c "$VM scripts/bundle.sh"

# bt-probe; the VM session lives in ~/bt/.runtime
tart exec bt-vm sh -c "$VM BT_RUNTIME_DIR=\$HOME/bt/.runtime ./target/release/bt-probe me"
```

Remove `~/bt/src-$N` when the task is done.

### Windows cross-check (compile only)

`bt-vm` checks code for `x86_64-pc-windows-msvc` through `cargo-xwin`; this proves compilation, not behaviour (details and limits: `openspec/changes/add-cross-platform-support/research.md`, Results W1 to W7). Installed once, 2026-11-28 (do not repeat; agents never reinstall it):

```bash
rustup target add --toolchain 1.100.0 x86_64-pc-windows-msvc
brew install llvm lld                                  # keg-only: clang-cl, llvm-rc, llvm-lib, lld-link are not on PATH by default
cd ~ && cargo +1.100.0 install cargo-xwin --locked     # 0.24.2; `+1.100.0` because ~ has no rust-toolchain.toml
```

The first `cargo xwin` run downloads the MSVC CRT and Windows SDK into `~/Library/Caches/cargo-xwin` (about 1.1 GB, no prompt). Use it with the keg-only tools on `PATH`:

```bash
VMX="export PATH=/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:/opt/homebrew/bin:\$HOME/.cargo/bin:\$PATH; cd ~/bt/src-$N; "
tart exec bt-vm sh -c "$VMX cargo xwin check --workspace --all-targets --locked --keep-going --target x86_64-pc-windows-msvc"
```

- Dev profile only: `--release` fails inside `gpui` on a Mac host (its build script picks the Windows code by the host OS).
- `--keep-going` lists the errors of every crate; without it cargo stops at the first failing one.
- Check does not find link-time errors (an undefined `localtime_r` is only reported by `cargo xwin build`).
- Windows-only crates were fetched with network; an `--offline` run was not tried.
- Disk: the VM disk is small (46 GB; LLVM 1.9 GB, xwin cache 1.1 GB, the `target` of one workspace for this target 2 GB). Remove `~/bt/src-$N` when done.

## 4. Running the app and screenshots

Writes are limited to the self chat through `BT_WRITE_ONLY_CHAT`. `<self chat id>` is the account's self-chat id (not committed; ask the main session or look in the VM's `~/bt/.runtime`).

```bash
C=<self chat id>
timeout 15 tart exec bt-vm sh -c "cd ~/bt/src-$N && BT_LOG=debug BT_WRITE_ONLY_CHAT=$C BT_RUNTIME_DIR=\$HOME/bt/.runtime nohup ./target/release/blazing-telesram > ~/bt/app-$N.out 2>&1 < /dev/null &"   # rc=124 is normal
sleep 15; .runtime/vm/shot.sh NAME        # screencapture in the VM -> .runtime/vm/NAME.png
tart exec bt-vm sh -c 'f=$(ls -t ~/bt/.runtime/logs/* | head -1); tail -5 $f'
tart exec bt-vm sh -c 'pkill -f target/release/blazing-telesram'
# the same from the bundle (target/release/Blazing\ Telesram.app), with notifications; run it after scripts/bundle.sh
timeout 15 tart exec bt-vm sh -c "cd ~/bt/src-$N && BT_LOG=debug BT_WRITE_ONLY_CHAT=$C BT_RUNTIME_DIR=\$HOME/bt/.runtime nohup \"target/release/Blazing Telesram.app/Contents/MacOS/blazing-telesram\" > ~/bt/app-$N.out 2>&1 < /dev/null &"
tart exec bt-vm sh -c 'pkill -f Contents/MacOS/blazing-telesram'
```

Run the binary built in your own `~/bt/src-$N`. Do not use `.runtime/vm/launch.sh`: it deploys a host-built binary.

osascript helpers live in `~/bt/*.js` inside the VM (check each script's arguments). `tart exec` starts the command directly, with no shell, so a `~` would be expanded by the host's shell; the commands therefore go through `sh -c` and use `$HOME` of the guest user, the arguments follow the script text:

```bash
tart exec bt-vm sh -c 'osascript -l JavaScript "$HOME/bt/click.js" "$@"' sh X Y
tart exec bt-vm sh -c 'osascript -l JavaScript "$HOME/bt/rclick.js" "$@"' sh X Y            # right click
tart exec bt-vm sh -c 'osascript -l JavaScript "$HOME/bt/scroll.js" "$@"' sh X Y LINES TIMES
tart exec bt-vm sh -c 'osascript -l JavaScript "$HOME/bt/type.js" "$@"' sh 'текст' [return] # unicode text
tart exec bt-vm sh -c 'osascript -l JavaScript "$HOME/bt/typek.js" "$@"' sh text 0.05       # key codes, a-z only
```

Offline toggle (to test offline behaviour); always turn it back on:

```bash
tart exec bt-vm sudo networksetup -setnetworkserviceenabled Ethernet off
tart exec bt-vm sudo networksetup -setnetworkserviceenabled Ethernet on
```

## 5. Linux VM `bt-vm-linux` (Linux checks of `add-cross-platform-support`)

Ubuntu 24.04 LTS, **aarch64** (it runs natively on the Apple-silicon host; it is **not** x86_64, so the target is `aarch64-unknown-linux-gnu`, and what builds and passes here says nothing about a binary for `x86_64-unknown-linux-gnu`), 4 CPUs, 8 GB RAM, 40 GB disk (the guest filesystem is already grown to it: `df -h /` shows 36 GB), user `admin` with passwordless `sudo`, outbound HTTPS works. The main session created it (`tart clone ghcr.io/cirruslabs/ubuntu:latest bt-vm-linux`, `tart set bt-vm-linux --disk-size 40`) and runs it as a service; agents never start, stop or create it, same as `bt-vm`. `tart exec bt-vm-linux ...` works like for `bt-vm`.

Installed once (2026-11-29; agents do not repeat it). The package line is design D4 of `add-cross-platform-support` plus the display and test tools:

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libssl-dev libwebkit2gtk-4.1-dev libgtk-3-dev libasound2-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig1-dev \
  libvulkan1 mesa-vulkan-drivers xdg-utils fonts-noto-core fonts-noto-color-emoji \
  xvfb weston sway scrot grim dbus dunst libdbus-1-dev clang lld
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
rustup toolchain install 1.100.0 --profile minimal -c rustfmt -c clippy && rustup default 1.100.0   # the repo's rust-toolchain.toml
```

Versions found (pkg-config): webkit2gtk-4.1 2.52.6, gtk+-3.0 3.24.41, alsa 1.2.11, openssl 3.0.13, xkbcommon 1.6.0, wayland-client 1.22.0, fontconfig 2.15.0, dbus-1 1.14.10; weston 13.0.0, sway 1.9, dunst 1.9.2; `lavapipe` is in `mesa-vulkan-drivers` (`/usr/share/vulkan/icd.d/lvp_icd.json`). `pkg-config --modversion vulkan` has no answer (no `libvulkan-dev` is installed and none is needed). `cmake` is not installed (design D4).

Added later (2026-11-29, `add-cross-platform-support` S0.7): `xdotool` 3.20160805 (`sudo apt-get install -y xdotool`), to click on a notification daemon's window under `Xvfb`. A notification check needs a private session bus and a display, all in one `dbus-run-session`:

```bash
dbus-run-session -- sh -c 'Xvfb :77 -screen 0 800x600x24 & sleep 1; export DISPLAY=:77; dunst & sleep 1; <the program under test>; <xdotool mousemove 600 80 click 1>'
```

`dunst` places its window at the top right (about x 490 to 790, y from 50 at 800x600). Its default left click only dismisses (`NotificationClosed` reason 2); `-config` with `mouse_left_click = do_action, close_current` makes it send `ActionInvoked("default")`. With no daemon running the bus tries to start `dunst` from its activation file and a call fails after under a second.

Also added (2026-11-29, S0.3 and S0.5): `openbox` and `wmctrl` (`sudo apt-get install -y openbox wmctrl`). **A GPUI window under bare `Xvfb` stays black until some event reaches it** (no window manager sends the first focus or configure event), so an X11 screenshot or click check starts `openbox &` after `Xvfb`; `wmctrl -c <title>` closes a window the way a title-bar button does (plain `xdotool windowquit` does nothing without a window manager). A Wayland check uses headless `sway` (`WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman`, `swaymsg '[title="..."] kill'` closes a window); `weston` headless does not start GPUI. Do not hand a `mkfifo` write end (`exec 9<>fifo`) to the programs a driver script starts, or stdin never reaches EOF: start them with `9>&-`.

Per-agent workflow (the same shape as section 3; the guest `tar` is GNU, `$HOME/.cargo/bin` is not on the `tart exec` `PATH`):

```bash
cd <your worktree>                        # absolute path
N=<YourName>
VML="export PATH=\$HOME/.cargo/bin:\$PATH; cd ~/bt/src-$N; "

tart exec bt-vm-linux sh -c "rm -rf ~/bt/src-$N && mkdir -p ~/bt/src-$N"
git ls-files -co --exclude-standard -z | xargs -0 tar -cf - | tart exec -i bt-vm-linux sh -c "tar -xf - -C ~/bt/src-$N"

tart exec bt-vm-linux sh -c "$VML cargo build --workspace --all-targets --locked"
tart exec bt-vm-linux sh -c "$VML cargo test --workspace --locked"
tart exec bt-vm-linux sh -c "$VML cargo clippy --workspace --all-targets --locked"
```

Remove `~/bt/src-$N` when the task is done (the `target` of the workspace is several GB; the disk is 40 GB). The Linux VM has no signed-in session and no `.runtime`: nothing that needs the live account runs here without the main session's go-ahead (one live slot at a time).

Two things found on 2026-11-29 that cost hours if forgotten:

- **`cargo` cannot reach crates.io from this VM until the MTU is lowered.** `curl`, `apt` and `git` work, but `cargo fetch` (its own TLS stack) sat on "transfer too slow ... 0 bytes" forever: `strace` showed the TCP connection made over IPv4 and the server never answering the TLS hello (the IPv6 attempts fail at once with `ENETUNREACH`, a red herring: preferring IPv4 in `/etc/gai.conf` changed nothing). Fix, per boot (it is not persistent): `tart exec bt-vm-linux sudo ip link set dev enp0s1 mtu 1280`; after it `cargo fetch --locked` finishes in seconds. Probable cause: a larger TLS hello is dropped on the host's VPN path **[INFERENCE: only the MTU change was tested]**.
- **The disk fsyncs for real, so tests that write durably a lot are slow:** a `dd oflag=dsync` write takes 8 ms. Two `bt-chat-core` tests (`..._after_the_live_log_overflowed`, 300 durable writes against a 5 s deadline) time out on the disk and pass with `TMPDIR=/dev/shm/<dir>` (tmpfs); run `cargo test` that way when they matter.
