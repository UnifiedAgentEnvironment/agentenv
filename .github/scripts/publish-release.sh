#!/usr/bin/env bash
set -euo pipefail

: "${RELEASE_TAG:?RELEASE_TAG is required}"
bash "$(dirname "$0")/validate-release.sh"
targets=(
  aarch64-apple-darwin x86_64-apple-darwin
  x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
  x86_64-pc-windows-msvc.exe aarch64-pc-windows-msvc.exe
)
files=()
for target in "${targets[@]}"; do
  asset="dist/agentenv-$target"
  test -s "$asset"
  test -s "$asset.sha256"
  read -r expected _ < "$asset.sha256"
  actual=$(sha256sum "$asset")
  if [[ "$expected" != "${actual%% *}" ]]; then
    echo "Checksum mismatch for $asset." >&2
    exit 1
  fi
  files+=("$asset" "$asset.sha256")
done

cp install.sh install.ps1 dist/
files+=(dist/install.sh dist/install.ps1)
if gh release view "$RELEASE_TAG" >/dev/null 2>&1; then
  gh release upload "$RELEASE_TAG" "${files[@]}" --clobber
  gh release edit "$RELEASE_TAG" --notes-file RELEASE-NOTES.md
else
  flags=()
  if [[ "$RELEASE_TAG" == *-* ]]; then flags+=(--prerelease); fi
  gh release create "$RELEASE_TAG" "${files[@]}" --verify-tag --title "$RELEASE_TAG" --notes-file RELEASE-NOTES.md "${flags[@]}"
fi
