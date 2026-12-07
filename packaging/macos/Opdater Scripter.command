#!/bin/bash
# Double-click to replace an installed Scripter bundle. Manuscripts and preferences are outside it.
set -euo pipefail

app_id=dk.haumannstudios.scripter
source_dir="$(cd "$(dirname "$0")" && pwd -P)"
source_app="$source_dir/Scripter.app"
work=
destination=
installed=0

say() {
    /usr/bin/osascript - "$1" <<'APPLESCRIPT' >/dev/null 2>&1 || true
on run argv
    display dialog (item 1 of argv) with title "Scripter-opdatering" buttons {"OK"} default button "OK"
end run
APPLESCRIPT
}

cleanup() {
    [[ -n "$work" ]] || return 0
    if [[ -d "$work/old.app" && "$installed" == 0 ]]; then
        if [[ -e "$destination" || -L "$destination" ]] || ! /bin/mv "$work/old.app" "$destination"; then
            say "Opdateringen blev afbrudt. Den tidligere app er bevaret i den midlertidige opdateringsmappe."
            return 0
        fi
    fi
    /bin/rm -rf -- "$work"
}
fail() { say "$1"; exit 1; }
bundle_id() { /usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist" 2>/dev/null; }

trap cleanup EXIT
trap 'exit 1' HUP INT TERM

if /usr/bin/pgrep -x Scripter >/dev/null; then
    fail "Luk Scripter helt, og dobbeltklik på Opdater Scripter igen."
fi
[[ -d "$source_app" && ! -L "$source_app" && "$(bundle_id "$source_app")" == "$app_id" ]] ||
    fail "Scripter.app mangler. Pak hele opdateringen ud igen."
/usr/bin/codesign --verify --deep --strict "$source_app" ||
    fail "Opdateringen kunne ikke kontrolleres. Bed om en ny kopi af filen."

target_dir=
for directory in /Applications "$HOME/Applications" "$HOME/Downloads"; do
    candidate="$directory/Scripter.app"
    if [[ -e "$candidate" || -L "$candidate" ]]; then
        [[ -d "$candidate" && ! -L "$candidate" && "$(bundle_id "$candidate")" == "$app_id" ]] ||
            fail "Der ligger en anden fil med navnet Scripter.app. Opdateringen har ikke ændret den."
        target_dir="$directory"
        break
    fi
done
if [[ -z "$target_dir" ]]; then
    if [[ -w /Applications ]]; then
        target_dir=/Applications
    else
        target_dir="$HOME/Applications"
        /bin/mkdir -p "$target_dir" || fail "Opdateringen kunne ikke oprette mappen Programmer."
    fi
fi
[[ -w "$target_dir" ]] || fail "Du har ikke tilladelse til at erstatte Scripter i den mappe, hvor den ligger."
destination="$target_dir/Scripter.app"
work="$(/usr/bin/mktemp -d "$target_dir/.scripter-update.XXXXXX")" ||
    fail "Der kunne ikke oprettes plads til opdateringen."
/usr/bin/ditto "$source_app" "$work/new.app" || fail "Scripter kunne ikke kopieres."
/usr/bin/codesign --verify --deep --strict "$work/new.app" || fail "Den kopierede app kunne ikke kontrolleres."

# Check again before replacing, in case the old app opened while the new bundle was copied.
if /usr/bin/pgrep -x Scripter >/dev/null; then
    fail "Luk Scripter helt, og dobbeltklik på Opdater Scripter igen."
fi
if [[ -e "$destination" || -L "$destination" ]]; then
    [[ -d "$destination" && ! -L "$destination" && "$(bundle_id "$destination")" == "$app_id" ]] ||
        fail "Der ligger en anden fil på installationsstedet. Opdateringen har ikke ændret den."
    /bin/mv "$destination" "$work/old.app" || fail "Den gamle Scripter kunne ikke flyttes."
fi
# -n is supported by macOS mv. If another installer created the destination, the staged
# bundle remains and cleanup keeps the old copy for recovery.
/bin/mv -n "$work/new.app" "$destination" || fail "Scripter kunne ikke erstattes."
[[ ! -e "$work/new.app" ]] || fail "En anden installation har taget pladsen. Opdateringen er ikke gennemført."
installed=1
# This is the verified installer copy inside the unpacked download, not the installed app.
case "$(basename "$source_dir")" in
    Scripter-opdatering*) [[ "$source_app" == "$destination" ]] || /bin/rm -rf -- "$source_app" || true ;;
esac
/usr/bin/open -R "$destination" || true
say "Scripter er opdateret. Åbn den markerede Scripter.app."
