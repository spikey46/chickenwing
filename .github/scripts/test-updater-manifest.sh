#!/usr/bin/env bash
set -euo pipefail
script="$(dirname "$(realpath "$0")")/updater-manifest.sh"
export GITHUB_REPOSITORY=spikey46/chickenwing GITHUB_REF_NAME=v0.4.6
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
mkdir -p dist/windows dist/macos
printf 'test installer' > dist/windows/ChickenWing-x64-setup.exe
printf 'test win signature' > dist/windows/ChickenWing-x64-setup.exe.sig
# The refusals below are the point of this test: shown as plain lines, not as GitHub annotations.
run() { bash "$script" dist "$1" 2>&1 | sed -E 's/^::(error|warning)::/(expected \1) /'; }
expect_failure() {
  if run "$1"; then echo "Unexpected success: $1" >&2; exit 1; fi
}

# On a runner failure, Linux/Windows-only release is intentional.
run failure
jq -e '.version=="0.4.6" and (.platforms | keys)==["windows-x86_64"]' dist/latest.json
# A reported successful Mac build without all outputs must fail.
expect_failure success
printf 'test dmg' > dist/macos/ChickenWing-universal.dmg
expect_failure success
# A partial Mac download must also fail even if the build ended unsuccessfully.
expect_failure failure
mkdir -p ChickenWing.app/Contents
printf 'test binary' > ChickenWing.app/Contents/test
tar -czf dist/macos/ChickenWing.app.tar.gz ChickenWing.app
expect_failure success
printf 'test mac signature' > dist/macos/ChickenWing.app.tar.gz.sig
run success
jq -e '
  (.platforms | keys)==["darwin-aarch64","darwin-x86_64","windows-x86_64"]
  and .platforms["darwin-aarch64"]==.platforms["darwin-x86_64"]
  and .platforms["darwin-aarch64"].signature=="test mac signature"
  and (.platforms["darwin-aarch64"].url | endswith("/v0.4.6/ChickenWing.app.tar.gz"))
  and .platforms["windows-x86_64"].signature=="test win signature"
' dist/latest.json
cp dist/macos/ChickenWing.app.tar.gz dist/macos/duplicate.app.tar.gz
expect_failure success
rm dist/macos/duplicate.app.tar.gz
tar -czf dist/macos/ChickenWing.app.tar.gz dist/windows
expect_failure success
printf 'not a gzip archive' > dist/macos/ChickenWing.app.tar.gz
expect_failure success
rm dist/windows/ChickenWing-x64-setup.exe.sig
expect_failure failure
echo "Updater manifest regression tests passed"
