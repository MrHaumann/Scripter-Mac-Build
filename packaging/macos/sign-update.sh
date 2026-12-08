#!/usr/bin/env bash
# Sign a Universal Scripter archive and prepare the three assets for the mac-feed release.
set -euo pipefail
if [[ $# != 4 || "$(uname -s)" != Darwin ]]; then
    echo 'Brug: bash packaging/macos/sign-update.sh UNIVERSAL_ZIP PRIVAT_NØGLE UDGIVELSESMAPPE VERSIONSNOTER.txt' >&2
    exit 2
fi
archive="$1"
key="$2"
out="$3"
notes="$4"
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
python3 - "$id" "$version" "$size" "${hash%% *}" "$notes" >"$stage/mac-update.json" <<'PY'
import json
import sys

app, version, size, sha256, filename = sys.argv[1:]
with open(filename, "rb") as source:
    data = source.read(4001)
if len(data) > 4000:
    sys.exit("Versionsnoterne må højst fylde 4000 UTF-8-byte.")
notes = data.decode("utf-8").strip()
if not notes:
    sys.exit("Angiv versionsnoter, som brugeren kan læse før opdateringen.")
print(json.dumps(dict(app=app, version=version, size=int(size), sha256=sha256, notes=notes), ensure_ascii=True))
PY
"$openssl" pkeyutl -sign -rawin -inkey "$key" -in "$stage/mac-update.json" -out "$stage/mac-update.sig"
[[ "$(stat -f %z "$stage/mac-update.sig")" = 64 ]] || { echo 'Signaturen skal være Ed25519.' >&2; exit 2; }
mv -n "$stage/$name" "$stage/mac-update.json" "$stage/mac-update.sig" "$out/"
[[ ! -e "$stage/$name" && ! -e "$stage/mac-update.json" && ! -e "$stage/mac-update.sig" ]]
printf '%s\n' "$out/$name" "$out/mac-update.json" "$out/mac-update.sig"
