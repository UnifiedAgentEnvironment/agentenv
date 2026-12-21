#!/usr/bin/env bash
set -euo pipefail

: "${TARGET:?TARGET is required}"
host=$(rustc -vV | sed -n 's/^host: //p')
if [[ "$host" != "$TARGET" ]]; then
  echo "Expected native target $TARGET, got $host" >&2
  exit 1
fi

cargo build --release --locked --target "$TARGET"
extension=""
if [[ "$TARGET" == *-windows-* ]]; then extension=".exe"; fi
asset="agentenv-${TARGET}${extension}"
mkdir -p dist
cp "target/$TARGET/release/agentenv${extension}" "dist/$asset"
node -e 'const fs=require("fs"),crypto=require("crypto"),p=process.argv[1]; console.log(crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex"), p)' "dist/$asset" > "dist/$asset.sha256"
