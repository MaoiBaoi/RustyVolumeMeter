#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
OUT_DIR="${ROOT_DIR}/dist/macos"
mkdir -p "${OUT_DIR}"

cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml"

make_icns() {
  local src_png="$1"
  local out_icns="$2"
  local tmp_set
  tmp_set="$(mktemp -d)/icon.iconset"
  mkdir -p "${tmp_set}"

  for sz in 16 32 128 256 512; do
    sips -z "${sz}" "${sz}" "${src_png}" --out "${tmp_set}/icon_${sz}x${sz}.png" >/dev/null
    local sz2=$((sz * 2))
    sips -z "${sz2}" "${sz2}" "${src_png}" --out "${tmp_set}/icon_${sz}x${sz}@2x.png" >/dev/null || true
  done
  iconutil -c icns "${tmp_set}" -o "${out_icns}"
  rm -rf "$(dirname "${tmp_set}")"
}

make_app_bundle() {
  local app_name="$1"
  local bin_name="$2"
  local bundle_id="$3"
  local icon_png="$4"
  local lsui="$5"

  local app_dir="${OUT_DIR}/${app_name}.app"
  rm -rf "${app_dir}"
  mkdir -p "${app_dir}/Contents/MacOS" "${app_dir}/Contents/Resources"

  cp "${ROOT_DIR}/target/release/${bin_name}" "${app_dir}/Contents/MacOS/${bin_name}"
  chmod +x "${app_dir}/Contents/MacOS/${bin_name}"

  make_icns "${icon_png}" "${app_dir}/Contents/Resources/AppIcon.icns"

  cat > "${app_dir}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleExecutable</key><string>${bin_name}</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIdentifier</key><string>${bundle_id}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>${app_name}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSUIElement</key><${lsui}/>
</dict>
</plist>
EOF
}

make_app_bundle "RustyVolumeMeter" "RustyVolumeMeter" "dev.rustyfiles.volumemeter" "${ROOT_DIR}/assets/volumemeter.png" "true"
make_app_bundle "RustyVolumeMeter Settings" "RustyVolumeMeterSettings" "dev.rustyfiles.volumemeter.settings" "${ROOT_DIR}/assets/settings.png" "false"

echo "Created macOS .app bundles in ${OUT_DIR}"
