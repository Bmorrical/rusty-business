#!/usr/bin/env bash
# Builds the Windows installer, from this checkout alone.
#
#   scripts/windows-app.sh   builds the installer and its checksum
#
# Run it in Git Bash on 64-bit Windows, the way the Release workflow does.
#
# Brad, 2026-11-17: "this should be must easier for the user to boot up, run
# it in isolation, one command to rule it all, start a makefile"
#
# Everything it fetches or builds stays in apps/desktop/src-tauri/target,
# which git ignores: its own Rust and Node, each pinned by version and
# checksum, in target/windows/tools. It changes no setting of this computer's,
# and it clears the settings a shell may hold that change what is built.
# Three things come from outside the folder. Microsoft's C++ build tools,
# which Rust needs on Windows, and Strawberry Perl, which sets up the build of
# the OpenSSL that encrypts the boards, are already on GitHub's Windows
# computers. The installer maker Tauri fetches and checks itself, and keeps it
# in this account's local app data folder.
#
# The installer carries the engine: llama.cpp's `llama-server.exe`, the Vulkan
# build from llama.cpp's own releases, pinned below by checksum. That build
# holds a part for each kind of processor and picks one as it starts, and it
# runs on the processor alone where the computer has no Vulkan. Beside it go
# the three Microsoft C++ libraries it needs, copied from the build tools, so
# a Windows that never had them installed still starts it. The app starts the
# engine from the installer's folder, and looks on the computer only when the
# folder lacks it.
#
# Safe to run again: what is already fetched and still matches its pin is
# kept.
set -euo pipefail
cd "$(dirname "$0")/.."

fail() {
  echo "$1" >&2
  exit 1
}

[ "$#" -eq 0 ] || fail "scripts/windows-app.sh takes nothing after its name."
case "$(uname -s)/$(uname -m)" in
  MINGW64_NT-*/x86_64 | MSYS_NT-*/x86_64) ;;
  *) fail "The Windows installer is built on 64-bit Windows, in Git Bash." ;;
esac

RUST=1.100.0
RUSTUP=1.29.3
RUSTUP_SHA256=38027d51d69a5d05493627a0634dbea52d6cd793c8f072d2373d3f4163eec7db
NODE=22.23.3
NODE_SHA256=2b0ff57b049cda1bbcea2240eec20467018713c1efe1f7360c2681859b90ed71
LLAMA_TAG=b12590
LLAMA_SHA256=4f11b151fb05e7e0b068893094e8db2406f9a258b3018020d2167c21322803b4

EXE=Rusty-Business-windows-x64-setup.exe
DESKTOP=apps/desktop
TAURI=$DESKTOP/src-tauri
WORK=$(pwd -P)/$TAURI/target/windows
SYSTEM=$(cygpath -u "${SYSTEMROOT:-${SystemRoot:-C:\\Windows}}")/System32

# What a shell may hold that would change the build: Rust's and Cargo's
# settings, Node's and npm's, Tauri's, OpenSSL's and Perl's, the C compiler's
# and linker's, and a CARGO_TARGET_DIR that would put the build somewhere else.
while IFS= read -r name; do
  case "$name" in
    CARGO* | RUST* | NODE* | NPM* | npm_* | TAURI* | VITE* | CC | CXX | CC_* | CXX_* | CFLAGS* | CXXFLAGS* | \
      CPPFLAGS* | LDFLAGS* | AR | CL | _CL_ | LINK | _LINK_ | INCLUDE | LIB | LIBPATH | VCINSTALLDIR | VCToolsInstallDir | \
      OPENSSL* | PERL*)
      unset "$name"
      ;;
  esac
done < <(compgen -e)
export PATH=/mingw64/bin:/usr/bin:/bin:$SYSTEM:$SYSTEM/Wbem:$SYSTEM/WindowsPowerShell/v1.0

# Windows has no OpenSSL of its own, so the boards' cipher builds one from its
# source, and a Perl script sets up that build. Git Bash's own Perl lacks
# modules the script needs, so the build is given Strawberry Perl, from where
# its installer and GitHub's Windows computers put it.
perl_exe=/c/Strawberry/perl/bin/perl.exe
[ -f "$perl_exe" ] || fail "OpenSSL, which encrypts the boards, is set up with Perl, and Git Bash's own Perl lacks what it needs. Install Strawberry Perl in C:\\Strawberry, then run this again."
export OPENSSL_SRC_PERL
OPENSSL_SRC_PERL=$(cygpath -w "$perl_exe")

mkdir -p "$WORK/downloads" "$WORK/tools"

# `check SUM FILE` is true when the file's SHA-256 is SUM.
check() {
  [ "$(sha256sum "$2" | cut -c1-64)" = "$1" ]
}

# `fetch URL SUM NAME` downloads into target/windows/downloads, over HTTPS
# only, and keeps the file only when its checksum is the one pinned here.
fetch() {
  if [ -f "$WORK/downloads/$3" ] && check "$2" "$WORK/downloads/$3"; then
    return
  fi
  rm -f "$WORK/downloads/$3" "$WORK/downloads/$3.part"
  echo "Downloading $1"
  curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' --tlsv1.2 \
    --output "$WORK/downloads/$3.part" "$1"
  check "$2" "$WORK/downloads/$3.part" || fail "$1 is not the file pinned in scripts/windows-app.sh."
  mv "$WORK/downloads/$3.part" "$WORK/downloads/$3"
}

# --- The tools: Node and Rust of the folder's own ---------------------------

node_home=$WORK/tools/node-$NODE
if [ ! -f "$node_home/node.exe" ]; then
  fetch "https://nodejs.org/dist/v$NODE/node-v$NODE-win-x64.zip" "$NODE_SHA256" node.zip
  rm -rf "$WORK/tools/node-$NODE" "$WORK/tools/node-v$NODE-win-x64"
  # Windows' own tar reads a .zip; Git Bash has no unzip.
  "$SYSTEM/tar.exe" -xf "$(cygpath -w "$WORK/downloads/node.zip")" -C "$(cygpath -w "$WORK/tools")"
  mv "$WORK/tools/node-v$NODE-win-x64" "$node_home"
fi

# Rust is a Windows program, so it is told its folders the Windows way.
export RUSTUP_HOME CARGO_HOME
RUSTUP_HOME=$(cygpath -w "$WORK/tools/rustup")
CARGO_HOME=$(cygpath -w "$WORK/tools/cargo")
export RUSTUP_TOOLCHAIN=$RUST
cargo_bin=$WORK/tools/cargo/bin
if [ ! -f "$cargo_bin/rustup.exe" ]; then
  fetch "https://static.rust-lang.org/rustup/archive/$RUSTUP/x86_64-pc-windows-msvc/rustup-init.exe" \
    "$RUSTUP_SHA256" rustup-init.exe
  # --no-modify-path: the account's own PATH is left as it is.
  "$WORK/downloads/rustup-init.exe" -y --quiet --no-modify-path --profile minimal --default-toolchain none
fi
"$cargo_bin/rustup.exe" toolchain list | grep -q "^$RUST-" ||
  "$cargo_bin/rustup.exe" toolchain install "$RUST" --profile minimal --no-self-update

export PATH=$cargo_bin:$node_home:$PATH
export npm_config_cache npm_config_userconfig
npm_config_cache=$(cygpath -w "$WORK/tools/npm-cache")
npm_config_userconfig=$(cygpath -w "$WORK/tools/npmrc")
export npm_config_audit=false npm_config_fund=false npm_config_update_notifier=false

# --- The engine: llama.cpp's llama-server, pinned by checksum ----------------

rm -rf "$TAURI/engine"
mkdir -p "$TAURI/engine"
fetch "https://github.com/ggml-org/llama.cpp/releases/download/$LLAMA_TAG/llama-$LLAMA_TAG-bin-win-vulkan-x64.zip" "$LLAMA_SHA256" llama-server.zip
# Windows' own tar reads a .zip; Git Bash has no unzip.
"$SYSTEM/tar.exe" -xf "$(cygpath -w "$WORK/downloads/llama-server.zip")" -C "$(cygpath -w "$TAURI/engine")"
[ -f "$TAURI/engine/llama-server.exe" ] || fail "The llama.cpp download holds no llama-server.exe."

# --- The engine's runtime: Microsoft's C++ libraries --------------------------

# llama-server is built with Microsoft's C++ tools and needs three of their
# runtime libraries. Windows has them only once some program has installed
# them, so the engine carries its own, beside it. They are read from the
# build tools this script already needs, which keep copies meant to go out
# with a program, and nothing there is changed. With more than one set of
# tools, the newest runtime is taken. Folder 42 is Windows' own number for
# the folder that holds the build tools' installer.
vswhere="$(cygpath -u -F 42)/Microsoft Visual Studio/Installer/vswhere.exe"
[ -f "$vswhere" ] || fail "The build needs Microsoft's C++ build tools, and found no vswhere.exe."
runtime=$("$vswhere" -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 \
  -find 'VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\vcruntime140.dll' | tr -d '\r' | sort -V | tail -n 1)
[ -n "$runtime" ] || fail "Microsoft's C++ build tools hold no runtime to carry. Add their C++ redistributable part."
runtime=$(dirname "$(cygpath -u "$runtime")")
for library in msvcp140.dll vcruntime140.dll vcruntime140_1.dll; do
  [ -f "$runtime/$library" ] || fail "Microsoft's C++ build tools hold no $library."
  cp "$runtime/$library" "$TAURI/engine/$library"
done

# --- The installer ----------------------------------------------------------

APP=$(node -p "require('./$TAURI/tauri.conf.json').productName")
VERSION=$(node -p "require('./$TAURI/tauri.conf.json').version")

(cd "$DESKTOP" && { [ -d node_modules ] || npm ci; } && npm run tauri -- build --bundles nsis --config src-tauri/windows-bundle.json)

built="$TAURI/target/release/bundle/nsis/${APP}_${VERSION}_x64-setup.exe"
[ -f "$built" ] || fail "Tauri made no $built."
# The engine, and the libraries it needs, must be in what Tauri packed, or the
# app would start none. Tauri puts what the installer carries beside the
# program it built.
packed="$TAURI/target/release/engine"
[ -f "$packed/llama-server.exe" ] || fail "Tauri left no llama-server.exe for the installer."
for library in llama-server-impl.dll ggml-base.dll ggml-cpu-x64.dll msvcp140.dll vcruntime140.dll vcruntime140_1.dll; do
  [ -f "$packed/$library" ] || fail "Tauri left llama-server.exe without $library."
done
rm -f "$WORK/$EXE" "$WORK/$EXE.sha256"
cp "$built" "$WORK/$EXE"
# Written out by hand: Git Bash's sha256sum marks the name with a *, and the
# line here must read the same as the Mac's.
printf '%s  %s\n' "$(sha256sum "$WORK/$EXE" | cut -c1-64)" "$EXE" >"$WORK/$EXE.sha256"
echo "Built $WORK/$EXE"
