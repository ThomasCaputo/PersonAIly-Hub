#!/usr/bin/env bash
# Builds the Linux release packages (AppImage, .deb, .rpm and a portable .tar.gz)
# collected in `release/` with their SHA-256 checksums and updater metadata.
#
# Just like `scripts/release.ps1` on Windows:
# - Remaps local source, Cargo, rustup and home paths so the binaries do not
#   contain anything specific to the build machine, then scans them for leaks.
# - Signs the AppImage for the in-app updater (tauri-plugin-updater) when
#   TAURI_SIGNING_PRIVATE_KEY is set (required unless `--unsigned` is passed).
# - Extracts release notes from the matching `## [<version>]` section of
#   CHANGELOG.md.
#
# Usage, from the repository root:
#   ./scripts/release-linux.sh              # signed release (for CI / publishing)
#   ./scripts/release-linux.sh --unsigned   # unsigned local build for testing

set -euo pipefail

UNSIGNED=false
for arg in "$@"; do
  case "$arg" in
    --unsigned) UNSIGNED=true ;;
    *) echo "Unknown option: $arg" >&2; exit 1 ;;
  esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME_DIR="${RUSTUP_HOME:-$HOME/.rustup}"

# Most specific prefixes first; 0x1F separates flags in CARGO_ENCODED_RUSTFLAGS.
SEP=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${ROOT}=personaily-hub${SEP}--remap-path-prefix=${CARGO_HOME_DIR}=cargo${SEP}--remap-path-prefix=${RUSTUP_HOME_DIR}=rustup${SEP}--remap-path-prefix=${HOME}=user"
unset RUSTFLAGS

if [ "$UNSIGNED" = false ] && [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  echo "TAURI_SIGNING_PRIVATE_KEY is not set: the updater needs signed AppImages (pass --unsigned for a local test build)." >&2
  exit 1
fi

VERSION="$(node -e 'const c = JSON.parse(require("fs").readFileSync("apps/desktop/src-tauri/tauri.conf.json","utf8")); console.log(c.version);')"
PUBKEY="$(node -e 'const c = JSON.parse(require("fs").readFileSync("apps/desktop/src-tauri/tauri.conf.json","utf8")); console.log(c.plugins?.updater?.pubkey ?? "");')"

if [ "$UNSIGNED" = false ] && ! [[ "$PUBKEY" =~ ^[A-Za-z0-9+/=]{40,}$ ]]; then
  echo "plugins.updater.pubkey in tauri.conf.json is not a valid public key." >&2
  exit 1
fi

# Extract release notes from CHANGELOG.md (same format as scripts/release.ps1).
mkdir -p target
node -e '
const fs = require("fs");
const version = process.argv[1];
const changelog = fs.readFileSync("CHANGELOG.md", "utf8");
const esc = version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const match = changelog.match(new RegExp(`^## \\[${esc}\\][^\\r\\n]*\\r?\\n([\\s\\S]*?)(?=^## \\[|$)`, "m"));
if (!match) {
  console.error(`CHANGELOG.md has no section for ${version}`);
  process.exit(1);
}
fs.writeFileSync("target/release-notes.md", match[1].trim() + "\n", "utf8");
' "$VERSION"

# Allows linuxdeploy/appimagetool to run in containers and CI runners without FUSE.
export APPIMAGE_EXTRACT_AND_RUN=1

node scripts/build-server.mjs

BUILD_ARGS=(--config src-tauri/tauri.bundle.conf.json)
if [ "$UNSIGNED" = false ]; then
  BUILD_ARGS+=(--config src-tauri/tauri.release.conf.json)
fi
npm run tauri -w desktop -- build "${BUILD_ARGS[@]}"

APP_BIN="$ROOT/target/release/personaily-hub"
SERVER_BIN="$ROOT/target/release/app-server"
[ -f "$APP_BIN" ] || { echo "personaily-hub binary not found in target/release" >&2; exit 1; }
[ -f "$SERVER_BIN" ] || { echo "app-server binary not found in target/release" >&2; exit 1; }

# Scan uncompressed artifacts for machine-specific data (username, home path, hostname).
node -e '
const fs = require("fs");
const os = require("os");
const path = require("path");

const needles = [...new Set([
  process.env.USER,
  process.env.HOME,
  os.hostname(),
].filter((n) => n && n.length >= 3))];

function walk(dir, acc = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(full, acc);
    else if (entry.isFile()) acc.push(full);
  }
  return acc;
}

const files = [
  process.argv[1],
  process.argv[2],
  ...walk(path.join(process.cwd(), "apps/desktop/dist")),
];

const leaks = [];
for (const file of files) {
  const buf = fs.readFileSync(file).toString("latin1").toLowerCase();
  for (const needle of needles) {
    if (buf.includes(needle.toLowerCase())) {
      leaks.push(`${file} contains "${needle}"`);
    }
  }
}
if (leaks.length > 0) {
  for (const l of leaks) console.error(l);
  console.error("machine-specific data found in the build");
  process.exit(1);
}
console.log(`Scan: no user name, home path or hostname in ${files.length} files.`);
' "$APP_BIN" "$SERVER_BIN"

OUT="$ROOT/release"
rm -rf "$OUT"
mkdir -p "$OUT"

# Collect Tauri Linux bundles (.AppImage, .deb, .rpm) if built.
APPIMAGE_SRC="$(find "$ROOT/target/release/bundle/appimage" -maxdepth 1 -name '*.AppImage' 2>/dev/null | head -n 1 || true)"
DEB_SRC="$(find "$ROOT/target/release/bundle/deb" -maxdepth 1 -name '*.deb' 2>/dev/null | head -n 1 || true)"
RPM_SRC="$(find "$ROOT/target/release/bundle/rpm" -maxdepth 1 -name '*.rpm' 2>/dev/null | head -n 1 || true)"

APPIMAGE_NAME="PersonAIly-Hub_${VERSION}_amd64.AppImage"
DEB_NAME="PersonAIly-Hub_${VERSION}_amd64.deb"
RPM_NAME="PersonAIly-Hub_${VERSION}_x86_64.rpm"
TARBALL_NAME="PersonAIly-Hub_${VERSION}_linux-x64.tar.gz"

if [ -n "$APPIMAGE_SRC" ]; then
  cp "$APPIMAGE_SRC" "$OUT/$APPIMAGE_NAME"
  chmod +x "$OUT/$APPIMAGE_NAME"
fi
if [ -n "$DEB_SRC" ]; then
  cp "$DEB_SRC" "$OUT/$DEB_NAME"
fi
if [ -n "$RPM_SRC" ]; then
  cp "$RPM_SRC" "$OUT/$RPM_NAME"
fi

# Portable archive: works on any distro (Arch, Gentoo, Nix, custom setups) without installing a package.
PORTABLE_DIR="$ROOT/target/portable-linux/personaily-hub-${VERSION}"
rm -rf "$ROOT/target/portable-linux"
mkdir -p "$PORTABLE_DIR"
cp "$APP_BIN" "$PORTABLE_DIR/personaily-hub"
cp "$SERVER_BIN" "$PORTABLE_DIR/app-server"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$PORTABLE_DIR/"
chmod +x "$PORTABLE_DIR/personaily-hub" "$PORTABLE_DIR/app-server"
tar -C "$ROOT/target/portable-linux" -czf "$OUT/$TARBALL_NAME" "personaily-hub-${VERSION}"
rm -rf "$ROOT/target/portable-linux"

# Updater metadata for Linux AppImage (merged with Windows in GitHub Actions release workflow).
if [ "$UNSIGNED" = false ]; then
  SIG_SRC="${APPIMAGE_SRC}.sig"
  if [ -z "$APPIMAGE_SRC" ] || [ ! -f "$SIG_SRC" ]; then
    echo "updater signature ${SIG_SRC} not found" >&2
    exit 1
  fi
  REPO="https://github.com/ThomasCaputo/personaily-hub"
  node -e '
  const fs = require("fs");
  const [version, sigPath, appImageName, repo, outDir] = process.argv.slice(1);
  const signature = fs.readFileSync(sigPath, "utf8").trim();
  const notes = fs.readFileSync("target/release-notes.md", "utf8").trim();
  const platform = {
    signature,
    url: `${repo}/releases/download/v${version}/${appImageName}`,
  };
  fs.writeFileSync(`${outDir}/updater-linux.json`, JSON.stringify({ "linux-x86_64": platform }, null, 2) + "\n", "utf8");
  const latest = {
    version,
    notes,
    pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
    platforms: { "linux-x86_64": platform },
  };
  fs.writeFileSync(`${outDir}/latest.json`, JSON.stringify(latest, null, 2) + "\n", "utf8");
  ' "$VERSION" "$SIG_SRC" "$APPIMAGE_NAME" "$REPO" "$OUT"
fi

(
  cd "$OUT"
  shopt -s nullglob
  FILES=(*.AppImage *.deb *.rpm *.tar.gz)
  if [ "${#FILES[@]}" -gt 0 ]; then
    sha256sum "${FILES[@]}" > SHA256SUMS-linux.txt
    cp SHA256SUMS-linux.txt SHA256SUMS.txt
  fi
)

ls -lh "$OUT"
