#!/usr/bin/env bash
# Build the Tauri updater manifest only from artifacts we can actually publish.
set -euo pipefail

dist=${1:?usage: updater-manifest.sh DIST MACOS_RESULT}
macos_result=${2:?missing macOS job result}
base="https://github.com/${GITHUB_REPOSITORY:?}/releases/download/${GITHUB_REF_NAME:?}"

die() { echo "::error::$*" >&2; exit 1; }

# Reject absent or ambiguous artifacts instead of picking an arbitrary file.
one_artifact() {
  local pattern=$1
  local -a matches
  mapfile -d '' -t matches < <(find "$dist" -type f -name "$pattern" -print0)
  (( ${#matches[@]} == 1 )) || die "Expected exactly one $pattern, found ${#matches[@]}"
  [[ -s "${matches[0]}" ]] || die "Empty artifact: ${matches[0]}"
  printf '%s' "${matches[0]}"
}

entry() {
  local path=$1
  [[ -s "$path.sig" ]] || die "Missing or empty updater signature: $path.sig"
  jq -n --arg url "$base/$(basename "$path")" --rawfile sig "$path.sig" \
    '{url: $url, signature: $sig}'
}

exe=$(one_artifact '*-setup.exe')
windows=$(entry "$exe")
platforms=$(jq -n --argjson w "$windows" '{"windows-x86_64": $w}')

# The existing policy allows Linux/Windows-only releases when a Mac runner
# is unavailable. Do not silently downgrade an otherwise successful Mac
# build, or publish a partial set of Mac artifacts.
if [[ "$macos_result" == success ]] || \
   [[ -n "$(find "$dist" -type f \( -name '*.dmg' -o -name '*.app.tar.gz' -o -name '*.app.tar.gz.sig' \) -print -quit)" ]]; then
  one_artifact '*.dmg' > /dev/null
  app=$(one_artifact '*.app.tar.gz')
  mac=$(entry "$app")
  # Tauri expects a gzip tar archive containing the actual .app directory.
  archive_entries=$(tar -tzf "$app") || die "Invalid Mac updater archive: $app"
  grep -Eq '^(\./)?[^/]+\.app/Contents/' <<<"$archive_entries" || die "Missing .app/Contents in updater archive: $app"
  platforms=$(jq --argjson m "$mac" '. + {"darwin-aarch64": $m, "darwin-x86_64": $m}' <<<"$platforms")
else
  echo "::warning::macOS job result: $macos_result; publishing Windows/Linux only, without Mac updater entries" >&2
fi

jq -n --arg v "${GITHUB_REF_NAME#v}" --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --argjson p "$platforms" \
  '{version: $v, pub_date: $date, notes: "", platforms: $p}' > "$dist/latest.json"
