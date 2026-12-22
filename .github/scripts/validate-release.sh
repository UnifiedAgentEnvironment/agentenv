#!/usr/bin/env bash
set -euo pipefail

: "${RELEASE_TAG:?RELEASE_TAG is required}"

# Release tags follow the package version and use three numeric components.
number='(0|[1-9][0-9]*)'
identifier='[0-9A-Za-z-]+'
version_pattern="^${number}\\.${number}\\.${number}(-${identifier}(\\.${identifier})*)?$"
if [[ ! "$RELEASE_TAG" =~ $version_pattern ]]; then
  echo "Release tag must use MAJOR.MINOR.PATCH, optionally followed by a prerelease suffix." >&2
  exit 1
fi

if [[ "$RELEASE_TAG" == *-* ]]; then
  IFS=. read -r -a identifiers <<< "${RELEASE_TAG#*-}"
  for part in "${identifiers[@]}"; do
    if [[ "$part" =~ ^0[0-9]+$ ]]; then
      echo "Numeric prerelease identifiers must not contain leading zeros." >&2
      exit 1
    fi
  done
fi

package_version=$(awk '
  /^\[package\][[:space:]]*$/ { in_package = 1; next }
  /^\[/ { in_package = 0 }
  in_package && /^version[[:space:]]*=/ { split($0, fields, "\""); print fields[2]; exit }
' Cargo.toml)
if [[ -z "$package_version" || "$RELEASE_TAG" != "$package_version" ]]; then
  echo "Release tag $RELEASE_TAG must match Cargo.toml package version ${package_version:-<missing>}." >&2
  exit 1
fi
