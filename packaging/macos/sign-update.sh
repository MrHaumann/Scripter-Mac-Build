#!/usr/bin/env bash
# Sign a Universal Scripter archive and prepare the three assets for the mac-feed release.
set -euo pipefail
if [[ $# != 3 || "$(uname -s)" != Darwin ]]; then
    echo 'Brug: bash packaging/macos/sign-update.sh UNIVERSAL_ZIP PRIVAT_NØGLE UDGIVELSESMAPPE' >&2
    exit 2
fi
archive="$1"
key="$2"
out="$3"
openssl="${SCRIPTER_OPENSSL:-openssl}"
mkdir -p "$out"
out="$(cd "$out" && pwd -P)"

info="$(unzip -p "$archive" Scripter.app/Contents/Info.plist | plutil -convert xml1 -o - -- -)"
id="$(printf '%s' "$info" | plutil -extract CFBundleIdentifier raw -o - -- -)"
version="$(printf '%s' "$info" | plutil -extract ScripterVersion raw -o - -- -)"
[[ "$id" = dk.haumannstudios.scripter && "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
    { echo 'Arkivet indeholder ingen stabil Scripter-udgave.' >&2; exit 2; }

name="scripter-$version-macos-universal.zip"
for asset in "$name" mac-update.json mac-update.sig; do
    [[ ! -e "$out/$asset" && ! -L "$out/$asset" ]] || { echo "Filen findes allerede: $out/$asset" >&2; exit 2; }
done
stage="$(mktemp -d "$out/.sign-scripter.XXXXXX")"
trap 'rm -rf -- "$stage"' EXIT
cp "$archive" "$stage/$name"
size="$(stat -f %z "$stage/$name")"
[[ "$size" -gt 0 && "$size" -le 268435456 ]]
hash="$(shasum -a 256 <"$stage/$name")"
printf '{"app":"%s","version":"%s","size":%s,"sha256":"%s"}\n' \
    "$id" "$version" "$size" "${hash%% *}" >"$stage/mac-update.json"
"$openssl" pkeyutl -sign -rawin -inkey "$key" -in "$stage/mac-update.json" -out "$stage/mac-update.sig"
[[ "$(stat -f %z "$stage/mac-update.sig")" = 64 ]] || { echo 'Signaturen skal være Ed25519.' >&2; exit 2; }
mv -n "$stage/$name" "$stage/mac-update.json" "$stage/mac-update.sig" "$out/"
[[ ! -e "$stage/$name" && ! -e "$stage/mac-update.json" && ! -e "$stage/mac-update.sig" ]]
printf '%s\n' "$out/$name" "$out/mac-update.json" "$out/mac-update.sig"
