#!/usr/bin/env bash
set -euo pipefail

ARCH="$(uname -m)"
if [[ "$ARCH" != "arm64" ]]; then
  echo "ERROR: Expected arm64 runner, got '$ARCH'" >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
cd "$REPO_ROOT"

export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN="stable"

VERSION="$(grep -E '^version = "' Cargo.toml | head -n 1 | sed -E 's/version = "([^"]+)"/\1/')"
if [[ -z "$VERSION" ]]; then
  echo "ERROR: Could not extract version from Cargo.toml" >&2
  exit 1
fi
echo "==> Building granos v${VERSION} for macOS ARM64 (Apple Silicon)"

export MACOSX_DEPLOYMENT_TARGET=11.0
cargo xtask bundle ofv_grain --release

VST3_BUNDLE="target/bundled/granos.vst3"
CLAP_BUNDLE="target/bundled/granos.clap"

if [[ ! -d "$VST3_BUNDLE" || ! -d "$CLAP_BUNDLE" ]]; then
  echo "ERROR: Missing expected bundles under target/bundled/" >&2
  ls -la target/bundled || true
  exit 1
fi

patch_plist() {
  local plist="$1"
  local bundle_id="$2"
  local pb="/usr/libexec/PlistBuddy"

  set_or_add() {
    local key="$1"
    local type="$2"
    local val="$3"
    if "$pb" -c "Print :${key}" "$plist" >/dev/null 2>&1; then
      "$pb" -c "Set :${key} ${val}" "$plist"
    else
      "$pb" -c "Add :${key} ${type} ${val}" "$plist"
    fi
  }

  set_or_add "CFBundleIdentifier" "string" "$bundle_id"
  set_or_add "CFBundleShortVersionString" "string" "$VERSION"
  set_or_add "CFBundleVersion" "string" "$VERSION"
  set_or_add "NSHumanReadableCopyright" "string" "Copyright (c) OFV Audio"
  set_or_add "LSMinimumSystemVersion" "string" "11.0"
  set_or_add "NSHighResolutionCapable" "bool" "true"
}

echo "==> Patching Info.plist metadata"
patch_plist "$VST3_BUNDLE/Contents/Info.plist" "com.ofvaudio.granos.vst3"
patch_plist "$CLAP_BUNDLE/Contents/Info.plist" "com.ofvaudio.granos.clap"

echo "==> Deep ad-hoc code signing and strict verification"
codesign --force --deep --sign - "$VST3_BUNDLE"
codesign --force --deep --sign - "$CLAP_BUNDLE"
codesign --verify --deep --strict --verbose=2 "$VST3_BUNDLE"
codesign --verify --deep --strict --verbose=2 "$CLAP_BUNDLE"

echo "==> Verifying binary architectures and dynamic dependencies"
VST3_BIN="$VST3_BUNDLE/Contents/MacOS/granos"
CLAP_BIN="$CLAP_BUNDLE/Contents/MacOS/granos"

VST3_ARCH="$(lipo -archs "$VST3_BIN")"
CLAP_ARCH="$(lipo -archs "$CLAP_BIN")"
echo "    VST3 archs: $VST3_ARCH"
echo "    CLAP archs: $CLAP_ARCH"
if [[ "$VST3_ARCH" != "arm64" || "$CLAP_ARCH" != "arm64" ]]; then
  echo "ERROR: Expected arm64-only binaries" >&2
  exit 1
fi

VST3_DEPS="$(otool -L "$VST3_BIN")"
echo "$VST3_DEPS"
if echo "$VST3_DEPS" | grep -qE '/opt/homebrew|/usr/local'; then
  echo "ERROR: VST3 links against non-system Homebrew/local libraries!" >&2
  exit 1
fi

CLAP_DEPS="$(otool -L "$CLAP_BIN")"
if echo "$CLAP_DEPS" | grep -qE '/opt/homebrew|/usr/local'; then
  echo "ERROR: CLAP links against non-system Homebrew/local libraries!" >&2
  exit 1
fi

echo "==> Running live macOS VST3 dlopen / GetPluginFactory check"
python3 - <<'PY'
import ctypes, sys

path = "target/bundled/granos.vst3/Contents/MacOS/granos"
lib = ctypes.CDLL(path)

bundle_entry = lib.bundleEntry
bundle_entry.argtypes = [ctypes.c_void_p]
bundle_entry.restype = ctypes.c_bool

get_factory = lib.GetPluginFactory
get_factory.argtypes = []
get_factory.restype = ctypes.c_void_p

bundle_exit = lib.bundleExit
bundle_exit.argtypes = []
bundle_exit.restype = ctypes.c_bool

entered = bundle_entry(None)
print(f"    bundleEntry(None) = {entered}")
if not entered:
    sys.exit("ERROR: bundleEntry returned false")

factory = get_factory()
print(f"    GetPluginFactory() = {hex(factory or 0)}")
if not factory:
    sys.exit("ERROR: GetPluginFactory returned null")

exited = bundle_exit()
print(f"    bundleExit() = {exited}")
if not exited:
    sys.exit("ERROR: bundleExit returned false")
PY

echo "==> Building non-relocatable macOS .pkg installer"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

disable_relocation() {
  local plist="$1"
  python3 - "$plist" <<'PY'
import plistlib, sys
path = sys.argv[1]
with open(path, "rb") as f:
    data = plistlib.load(f)
for item in data:
    if isinstance(item, dict):
        item["BundleIsRelocatable"] = False
with open(path, "wb") as f:
    plistlib.dump(data, f)
print(f"    component plist ({path}): {len(data)} component(s)")
PY
}

DIST_DIR="$REPO_ROOT/dist"
mkdir -p "$DIST_DIR"

# Stage VST3
VST3_ROOT="$WORK_DIR/vst3_root"
VST3_SCRIPTS="$WORK_DIR/vst3_scripts"
mkdir -p "$VST3_ROOT/Library/Audio/Plug-Ins/VST3" "$VST3_SCRIPTS"
cp -R "$VST3_BUNDLE" "$VST3_ROOT/Library/Audio/Plug-Ins/VST3/granos.vst3"

cat > "$VST3_SCRIPTS/postinstall" <<'EOF'
#!/bin/sh
VST3_DIR="/Library/Audio/Plug-Ins/VST3"
rm -rf "$VST3_DIR/ofv_grain.vst3" "$VST3_DIR/grano.vst3"
if [ -d "$VST3_DIR/granos.vst3" ]; then
  /usr/bin/xattr -cr "$VST3_DIR/granos.vst3" || true
  /bin/chmod -R a+rX "$VST3_DIR/granos.vst3" || true
fi
exit 0
EOF
chmod +x "$VST3_SCRIPTS/postinstall"

VST3_PLIST="$WORK_DIR/vst3_components.plist"
pkgbuild --analyze --root "$VST3_ROOT" "$VST3_PLIST"
disable_relocation "$VST3_PLIST"

pkgbuild \
  --root "$VST3_ROOT" \
  --component-plist "$VST3_PLIST" \
  --scripts "$VST3_SCRIPTS" \
  --identifier "com.ofvaudio.granos.vst3.pkg" \
  --version "$VERSION" \
  --install-location "/" \
  "$WORK_DIR/granos-vst3.pkg"

# Stage CLAP
CLAP_ROOT="$WORK_DIR/clap_root"
CLAP_SCRIPTS="$WORK_DIR/clap_scripts"
mkdir -p "$CLAP_ROOT/Library/Audio/Plug-Ins/CLAP" "$CLAP_SCRIPTS"
cp -R "$CLAP_BUNDLE" "$CLAP_ROOT/Library/Audio/Plug-Ins/CLAP/granos.clap"

cat > "$CLAP_SCRIPTS/postinstall" <<'EOF'
#!/bin/sh
CLAP_DIR="/Library/Audio/Plug-Ins/CLAP"
rm -rf "$CLAP_DIR/ofv_grain.clap" "$CLAP_DIR/grano.clap"
if [ -d "$CLAP_DIR/granos.clap" ]; then
  /usr/bin/xattr -cr "$CLAP_DIR/granos.clap" || true
  /bin/chmod -R a+rX "$CLAP_DIR/granos.clap" || true
fi
exit 0
EOF
chmod +x "$CLAP_SCRIPTS/postinstall"

CLAP_PLIST="$WORK_DIR/clap_components.plist"
pkgbuild --analyze --root "$CLAP_ROOT" "$CLAP_PLIST"
disable_relocation "$CLAP_PLIST"

pkgbuild \
  --root "$CLAP_ROOT" \
  --component-plist "$CLAP_PLIST" \
  --scripts "$CLAP_SCRIPTS" \
  --identifier "com.ofvaudio.granos.clap.pkg" \
  --version "$VERSION" \
  --install-location "/" \
  "$WORK_DIR/granos-clap.pkg"

# Installer resources (bilingual ES/EN)
RES_DIR="$WORK_DIR/resources"
mkdir -p "$RES_DIR"

cat > "$RES_DIR/welcome.html" <<EOF
<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><style>
body { font-family: -apple-system, sans-serif; font-size: 13px; color: #222; }
h2 { margin-bottom: 6px; }
</style></head>
<body>
<h2>granos v${VERSION} (macOS Apple Silicon / ARM64)</h2>
<p><strong>Español:</strong> Este instalador instala <b>granos</b> (VST3 y CLAP) para Macs con Apple Silicon (M1/M2/M3/M4), compatible con <b>Ableton Live</b> y <b>FL Studio</b>.</p>
<ul>
  <li>VST3: <code>/Library/Audio/Plug-Ins/VST3/granos.vst3</code></li>
  <li>CLAP: <code>/Library/Audio/Plug-Ins/CLAP/granos.clap</code></li>
</ul>
<hr>
<p><strong>English:</strong> This installer places <b>granos</b> (VST3 and CLAP) for Apple Silicon Macs (M1/M2/M3/M4), ready for <b>Ableton Live</b> and <b>FL Studio</b>.</p>
</body>
</html>
EOF

cat > "$RES_DIR/conclusion.html" <<EOF
<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><style>
body { font-family: -apple-system, sans-serif; font-size: 13px; color: #222; }
h2 { margin-bottom: 6px; }
</style></head>
<body>
<h2>Instalación completada / Installation Complete</h2>
<p><strong>Español:</strong></p>
<ul>
  <li><b>Ableton Live:</b> Settings → Plug-Ins → activa <i>Use VST3 Plug-In System Folders</i> y pulsa <i>Rescan</i>.</li>
  <li><b>FL Studio:</b> Options → Manage plugins → pulsa <i>Find installed plugins</i> y busca <b>granos</b>.</li>
</ul>
<p><strong>English:</strong></p>
<ul>
  <li><b>Ableton Live:</b> Settings → Plug-Ins → enable <i>Use VST3 Plug-In System Folders</i> and click <i>Rescan</i>.</li>
  <li><b>FL Studio:</b> Options → Manage plugins → click <i>Find installed plugins</i> and search for <b>granos</b>.</li>
</ul>
</body>
</html>
EOF

DIST_XML="$WORK_DIR/Distribution.xml"
cat > "$DIST_XML" <<EOF
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="2">
  <title>granos ${VERSION} (macOS ARM64)</title>
  <options customize="always" require-scripts="false" hostArchitectures="arm64"/>
  <volume-check>
    <allowed-os-versions>
      <os-version min="11.0"/>
    </allowed-os-versions>
  </volume-check>
  <welcome file="welcome.html"/>
  <conclusion file="conclusion.html"/>
  <choices-outline>
    <line choice="choice_vst3"/>
    <line choice="choice_clap"/>
  </choices-outline>
  <choice id="choice_vst3" visible="true" title="VST3 (Ableton Live / FL Studio)" description="Installs granos.vst3 to /Library/Audio/Plug-Ins/VST3">
    <pkg-ref id="com.ofvaudio.granos.vst3.pkg"/>
  </choice>
  <choice id="choice_clap" visible="true" title="CLAP" description="Installs granos.clap to /Library/Audio/Plug-Ins/CLAP">
    <pkg-ref id="com.ofvaudio.granos.clap.pkg"/>
  </choice>
  <pkg-ref id="com.ofvaudio.granos.vst3.pkg" version="${VERSION}" onConclusion="none">granos-vst3.pkg</pkg-ref>
  <pkg-ref id="com.ofvaudio.granos.clap.pkg" version="${VERSION}" onConclusion="none">granos-clap.pkg</pkg-ref>
</installer-gui-script>
EOF

FINAL_PKG="$DIST_DIR/granos-v${VERSION}-macos-arm64.pkg"
productbuild \
  --distribution "$DIST_XML" \
  --package-path "$WORK_DIR" \
  --resources "$RES_DIR" \
  "$FINAL_PKG"

echo "==> Verifying final .pkg payload"
EXPAND_DIR="$WORK_DIR/expanded"
pkgutil --expand-full "$FINAL_PKG" "$EXPAND_DIR"
VST3_EXPANDED="$EXPAND_DIR/granos-vst3.pkg/Payload/Library/Audio/Plug-Ins/VST3/granos.vst3/Contents/MacOS/granos"
CLAP_EXPANDED="$EXPAND_DIR/granos-clap.pkg/Payload/Library/Audio/Plug-Ins/CLAP/granos.clap/Contents/MacOS/granos"
if [[ ! -f "$VST3_EXPANDED" || ! -f "$CLAP_EXPANDED" ]]; then
  echo "ERROR: Expected plugin binaries missing inside expanded .pkg payload!" >&2
  find "$EXPAND_DIR" -maxdepth 6
  exit 1
fi

(cd "$DIST_DIR" && shasum -a 256 "$(basename "$FINAL_PKG")" > "$(basename "$FINAL_PKG").sha256")
ls -lh "$DIST_DIR"
cat "${FINAL_PKG}.sha256"
echo "==> Done: $FINAL_PKG"
