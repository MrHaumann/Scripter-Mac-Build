#!/bin/bash
# Invoked by the running app with a private download directory and the signed archive hash.
set -euo pipefail
pid="$1"
app="$2"
download="$3"
version="$4"
sha="$5"

[[ "$pid" =~ ^[1-9][0-9]*$ && "$sha" =~ ^[a-fA-F0-9]{64}$ ]] || exit 2
[[ "$download" = /*/scripter-mac-update-* && -d "$download" && ! -L "$download" && -O "$download" ]] || exit 2
stage=''
installed=0
log() { /usr/bin/logger -t Scripter-Update -- "$*" || true; }
cleanup() {
    if [[ -n "$stage" ]]; then
        if [[ "$installed" = 0 && -d "$stage/old.app" ]]; then
            if [[ ! -e "$app" && ! -L "$app" ]]; then
                /bin/mv -n "$stage/old.app" "$app" || true
            fi
            if [[ -d "$stage/old.app" ]]; then
                log "Tidligere app bevaret ved installationsstedet i ${stage##*/}/old.app"
                /bin/rm -rf -- "$download"
                return
            fi
        fi
        /bin/rm -rf -- "$stage"
    fi
    /bin/rm -rf -- "$download"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
fail() { log "$1"; exit 1; }
bundle_id() { /usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist"; }

for (( attempt=0; attempt<120; attempt++ )); do
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    /bin/sleep 1
done
if kill -0 "$pid" 2>/dev/null; then fail 'Scripter afsluttede ikke inden for ventetiden.'; fi

[[ "$app" = /*.app && -d "$app" && ! -L "$app" && "$(bundle_id "$app")" = dk.haumannstudios.scripter ]] ||
    fail 'Den installerede app blev flyttet eller ændret.'
parent="${app%/*}"
[[ -w "$parent" ]] || fail 'Der er ikke skrivetilladelse til Scripters mappe.'
archive="$download/update.zip"
[[ -f "$archive" && ! -L "$archive" ]] || fail 'Den hentede pakke mangler.'
actual="$(/usr/bin/shasum -a 256 <"$archive")" || fail 'Pakken kunne ikke læses.'
[[ "${actual%% *}" = "$sha" ]] || fail 'Pakken svarer ikke til den verificerede udgivelse.'

stage="$(/usr/bin/mktemp -d "$parent/.scripter-install.XXXXXX")" || fail 'Opdateringen kunne ikke klargøres.'
/usr/bin/ditto -x -k "$archive" "$stage" || fail 'Pakken kunne ikke udpakkes.'
new="$stage/Scripter.app"
[[ -d "$new" && ! -L "$new" && "$(bundle_id "$new")" = dk.haumannstudios.scripter ]] ||
    fail 'Pakken indeholder ikke Scripter.'
[[ "$(/usr/libexec/PlistBuddy -c 'Print :ScripterVersion' "$new/Contents/Info.plist")" = "$version" ]] ||
    fail 'Pakken har et andet versionsnummer end det signerede manifest.'
/usr/bin/lipo "$new/Contents/MacOS/Scripter" -verify_arch "$(/usr/bin/uname -m)" ||
    fail 'Pakken passer ikke til denne Mac.'
/usr/bin/codesign --verify --deep --strict "$new" || fail 'Appens kodesignatur kunne ikke kontrolleres.'

if /usr/bin/pgrep -x Scripter >/dev/null; then fail 'Scripter blev åbnet igen under opdateringen.'; fi
/bin/mv "$app" "$stage/old.app" || fail 'Den tidligere app kunne ikke flyttes.'
/bin/mv -n "$new" "$app" || fail 'Den nye app kunne ikke flyttes.'
[[ ! -e "$new" ]] || fail 'En anden fil blev oprettet på installationsstedet.'
installed=1
log "Scripter $version er installeret."
