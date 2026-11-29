#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

if [[ "$(uname -s)" != Linux ]]; then
  echo "run-linux.sh supports Linux only" >&2
  exit 1
fi

if ! command -v rustup >/dev/null; then
  echo "rustup not found: install it, then rerun" >&2
  exit 1
fi

# Preflight, before cargo (design D7 "Missing system libraries", D10 risk "Vulkan is mandatory on
# Linux"): a missing WebKitGTK stops the binary in the dynamic loader and a missing Vulkan loader or
# driver stops GPUI before any window, neither can say what to install, and the build's own
# pkg-config error names a .pc file, not a package. The package names are Debian/Ubuntu's; other
# distributions are not verified. This checks that a loader and a driver are installed, not that a
# Vulkan device works. The module list is the one the build needs (task 0.1).
missing_what=()
missing_packages=()

if command -v pkg-config >/dev/null; then
  while read -r module package; do
    if ! pkg-config --exists "$module"; then
      missing_what+=("pkg-config module $module")
      missing_packages+=("$package")
    fi
  done <<'MODULES'
webkit2gtk-4.1 libwebkit2gtk-4.1-dev
gtk+-3.0 libgtk-3-dev
alsa libasound2-dev
openssl libssl-dev
xkbcommon libxkbcommon-dev
wayland-client libwayland-dev
fontconfig libfontconfig1-dev
MODULES
else
  missing_what+=("pkg-config itself (the libraries are not checked)")
  missing_packages+=(pkg-config)
fi

# ldconfig is in /sbin, which a non-root PATH on Debian may lack.
ldconfig_cmd=$(command -v ldconfig || true)
if [[ -z $ldconfig_cmd && -x /sbin/ldconfig ]]; then
  ldconfig_cmd=/sbin/ldconfig
fi

vulkan_driver_present() {
  local files file dir
  local -a named
  # The loader takes the files named by VK_DRIVER_FILES (else VK_ICD_FILENAMES) instead of the
  # directories, even when the variable is empty: then it sees no driver at all.
  if [[ -n ${VK_DRIVER_FILES+set} ]]; then
    files=$VK_DRIVER_FILES
  elif [[ -n ${VK_ICD_FILENAMES+set} ]]; then
    files=$VK_ICD_FILENAMES
  else
    files=
    for dir in /usr/share/vulkan/icd.d /etc/vulkan/icd.d /usr/local/share/vulkan/icd.d \
      "${HOME:-/nonexistent}/.local/share/vulkan/icd.d"; do
      if compgen -G "$dir/*.json" >/dev/null; then
        return 0
      fi
    done
    return 1
  fi
  IFS=: read -r -a named <<<"$files"
  for file in "${named[@]}"; do
    [[ -n $file && -e $file ]] && return 0
  done
  return 1
}

vulkan_missing=0
if [[ -z $ldconfig_cmd ]]; then
  echo "ldconfig not found: the Vulkan loader is not checked" >&2
else
  loaders=$("$ldconfig_cmd" -p 2>/dev/null || true)
  if [[ ! $loaders =~ (^|[[:space:]])libvulkan\.so\.1[[:space:]] ]]; then
    missing_what+=("the Vulkan loader (libvulkan.so.1)")
    vulkan_missing=1
  fi
fi
if ! vulkan_driver_present; then
  missing_what+=("a Vulkan driver (an ICD .json file)")
  vulkan_missing=1
fi
if ((vulkan_missing)); then
  missing_packages+=(libvulkan1 mesa-vulkan-drivers)
fi

if ((${#missing_what[@]} > 0)); then
  echo "missing before the build can run:" >&2
  printf '  %s\n' "${missing_what[@]}" >&2
  echo "on Debian/Ubuntu install them with:" >&2
  echo "  sudo apt install ${missing_packages[*]}" >&2
  exit 1
fi

# Install the toolchain pinned in rust-toolchain.toml when missing.
rustup toolchain install --no-self-update

export BT_RUNTIME_DIR="$PWD/.runtime"
mkdir -p -m 700 "$BT_RUNTIME_DIR"

exec cargo run --locked --release -p blazing-telesram "$@"
