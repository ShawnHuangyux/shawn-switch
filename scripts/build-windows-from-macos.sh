#!/usr/bin/env bash
# Cross-build a Windows x64 NSIS installer with the existing, verified tools.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"
if [[ "$(uname -s)" != Darwin ]]; then
  echo "This script requires macOS. On Windows use pnpm tauri build --bundles nsis."
  exit 1
fi

if ! command -v clang-cl >/dev/null 2>&1 && command -v brew >/dev/null 2>&1; then
  export PATH="$(brew --prefix llvm)/bin:$PATH"
fi
for tool in node pnpm cargo-xwin rustc clang-cl llvm-lib llvm-rc makensis; do
  command -v "$tool" >/dev/null 2>&1 || { echo "Missing prerequisite: $tool"; exit 1; }
done

tool_dir="$(mktemp -d "${TMPDIR:-/tmp}/cc-switch-windows-tools.XXXXXX")"
trap 'rm -rf "$tool_dir"' EXIT
export CC_SWITCH_RUST_LLD="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/rust-lld"
[[ -x "$CC_SWITCH_RUST_LLD" ]] || { echo "Rust linker unavailable"; exit 1; }
# cargo-xwin supplies -flavor link. Rust's gcc-ld/lld-link shim already selects
# that flavor and rejects the extra arguments; invoke the generic linker instead.
cat > "$tool_dir/lld-link" <<'EOF'
#!/bin/sh
set -eu
if [ "${1:-}" = "-flavor" ]; then
  exec "$CC_SWITCH_RUST_LLD" "$@"
fi
exec "$CC_SWITCH_RUST_LLD" -flavor link "$@"
EOF
chmod +x "$tool_dir/lld-link"
export PATH="$tool_dir:$PATH"

# Reuse the pre-existing nested SDK layout when present. Otherwise cargo-xwin
# manages its normal cache and license flow; this script does not accept licenses.
if [[ -z "${XWIN_CACHE_DIR:-}" && -f "$HOME/Library/Caches/cargo-xwin/xwin/xwin/DONE" ]]; then
  export XWIN_CACHE_DIR="$HOME/Library/Caches/cargo-xwin/xwin"
fi

# The macOS Tauri CLI rejects --bundles nsis before examining the target. A
# configuration overlay selects NSIS without changing the project's defaults.
# Run the already-installed renderer directly so a different global pnpm does
# not bootstrap another package manager during an otherwise offline build.
node node_modules/@tauri-apps/cli/tauri.js build \
  --runner cargo-xwin --target x86_64-pc-windows-msvc \
  --config '{"build":{"beforeBuildCommand":"node node_modules/vite/bin/vite.js build"},"bundle":{"targets":["nsis"]}}' --ci -- --locked
