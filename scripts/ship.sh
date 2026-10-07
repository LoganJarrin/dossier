#!/usr/bin/env bash
# Rebuild Dossier, sign it with a stable local identity, replace
# /Applications/Dossier.app, and relaunch it.
set -euo pipefail
cd "$(dirname "$0")/.."

swap_free=$(sysctl -n vm.swapusage | sed -E 's/.*free = ([0-9.]+)M.*/\1/')
echo "swap free: ${swap_free}M"

# Refuse to build on a Node with the Brotli RCE (CVE-2026-111497).
node scripts/check-brotli-cve.mjs

# The owner's bundle identifier lives in the git-ignored
# src-tauri/tauri.local.conf.json, merged over tauri.conf.json when present.
BUILD_ARGS=(--bundles app)
LOCAL_CONF=src-tauri/tauri.local.conf.json
if [ -f "$LOCAL_CONF" ]; then
  echo "merging $LOCAL_CONF"
  BUILD_ARGS+=(--config "$LOCAL_CONF")
fi
pnpm tauri build "${BUILD_ARGS[@]}"

# Keep the build cache small. Tests run with the release profile
# (pnpm test:rs), so a debug tree is only stale weight; and each change of
# build flags leaves an old incremental copy of the app crate that Cargo never
# deletes. Keep only the newest incremental folder per crate.
prune_target() {
  local t=src-tauri/target
  rm -rf "$t/debug"
  local inc="$t/release/incremental"
  [ -d "$inc" ] || return 0
  for crate in $(ls "$inc" | sed -E 's/-[^-]+$//' | sort -u); do
    ls -dt "$inc/$crate"-* 2>/dev/null | tail -n +2 | xargs rm -rf
  done
}
prune_target
echo "build cache: $(du -sh src-tauri/target | cut -f1)"

APP=src-tauri/target/release/bundle/macos/Dossier.app
DEST=/Applications/Dossier.app

# The macOS keychain trusts an app by its code signature. An ad-hoc signature
# changes on every build, so saved Google logins and API keys would prompt or
# fail after each ship. A self-signed certificate keeps the signature stable,
# but it has no Team ID, so macOS still ties each keychain item to the exact
# build and prompts again after every ship. An Apple Development certificate
# carries a Team ID, and items unlocked with "Always Allow" then stay unlocked
# for every later build. Prefer that, then the local identity;
# docs/SIGNING.md explains both. The Apple Development identity's name comes
# from DOSSIER_SIGN_IDENTITY, else from the git-ignored personal/signing.env,
# which sets that variable.
SIGNING_ENV=personal/signing.env
if [ -z "${DOSSIER_SIGN_IDENTITY:-}" ] && [ -f "$SIGNING_ENV" ]; then
  # shellcheck source=/dev/null
  . "$SIGNING_ENV"
fi
APPLE_IDENTITY="${DOSSIER_SIGN_IDENTITY:-}"
LOCAL_IDENTITY="Dossier Local Signing"
VALID=$(security find-identity -v -p codesigning 2>/dev/null || true)
ALL=$(security find-identity -p codesigning 2>/dev/null || true)
if [ -n "$APPLE_IDENTITY" ] && grep -qF "\"${APPLE_IDENTITY}" <<<"$VALID"; then
  IDENTITY=$(grep -F "\"${APPLE_IDENTITY}" <<<"$VALID" | head -1 | awk '{print $2}')
  echo "signing with '${APPLE_IDENTITY}' (Team ID) so keychain items stay unlocked across rebuilds"
elif grep -qF "\"${LOCAL_IDENTITY}\"" <<<"$ALL"; then
  IDENTITY="${LOCAL_IDENTITY}"
  echo "signing with '${LOCAL_IDENTITY}'; macOS may ask once per keychain item after this ship"
  echo "  (a valid Apple Development certificate named in DOSSIER_SIGN_IDENTITY or $SIGNING_ENV stops that; see docs/SIGNING.md)"
else
  IDENTITY=""
  cat >&2 <<EOF
warning: no signing identity found in your keychain; leaving the ad-hoc signature.
         macOS will treat this build as a new app and may prompt for, or refuse, access to the
         Google logins and API keys Dossier saved earlier. See docs/SIGNING.md, then run pnpm ship again.
EOF
fi
if [ -n "$IDENTITY" ]; then
  codesign --force --deep --timestamp=none --sign "${IDENTITY}" "$APP"
  codesign --verify --deep --strict "$APP"
fi

# Quit the installed copy if it is running (only that exact binary).
pkill -f "^${DEST}/Contents/MacOS/dossier" 2>/dev/null && sleep 1 || true

rm -rf "$DEST"
ditto "$APP" "$DEST"
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true
open "$DEST"

# The installed copy is the one that runs; the bundle left in the build folder
# is only a duplicate, so drop it to save disk. The rest of the release tree
# stays because the release-profile tests reuse it.
rm -rf src-tauri/target/release/bundle
echo "build cache after install: $(du -sh src-tauri/target | cut -f1)"
echo "Dossier updated and relaunched."
