#!/usr/bin/env bash
# Installs the disk image as a person would, opens Mendy CAD and a file from
# the Finder, takes pictures and quits. For the workflow: nobody here has a Mac.
#
#   packaging/macos/test.sh <mendy-cad.dmg> <a part file> <folder for pictures>
set -uo pipefail
dmg=$1 part=$2 pics=$3
mkdir -p "$pics"
fail() { echo "::error::$1"; screencapture -x "$pics/failed.png"; cat ~/Library/Logs/DiagnosticReports/mendy-cad* 2>/dev/null | head -80; exit 1; }
running() { pgrep -f 'Mendy CAD.app/Contents/MacOS/mendy-cad$' >/dev/null; }

hdiutil attach -nobrowse "$dmg" >/dev/null || fail "The disk image does not open."
rm -rf "/Applications/Mendy CAD.app"
cp -R "/Volumes/Mendy CAD/Mendy CAD.app" /Applications/ || fail "It cannot be copied to Applications."
hdiutil detach "/Volumes/Mendy CAD" >/dev/null
echo "What macOS says of a downloaded copy:"
spctl --assess --verbose=4 "/Applications/Mendy CAD.app" 2>&1 || true

open "/Applications/Mendy CAD.app" || fail "It does not start."
sleep 25
running || fail "It ended after the start."
screencapture -x "$pics/1-start.png"

open -a "Mendy CAD" "$part" || fail "The file is not handed over."
sleep 20
running || fail "It ended when a file was opened."
screencapture -x "$pics/2-part.png"

# A second one while it runs, by its type: a double-click.
cp "$part" "$pics/Second.mcpart"
open "$pics/Second.mcpart" || fail "Files of ours do not open with it."
sleep 15
running || fail "It ended at the second file."
screencapture -x "$pics/3-second.png"
rm -f "$pics/Second.mcpart"

# Cmd for Ctrl: the view from the front, then a new document.
# (Held for a moment, as by a hand. By code: 18 is the 1 above the letters,
# 45 is N; as a character the 1 would come from the number pad.)
key() { osascript -e 'tell application "System Events"' -e "key down $2" -e "delay 0.4" -e "key code $1" -e "delay 0.4" -e "key up $2" -e "end tell" || echo "(No keys can be sent here.)"; }
key 18 command
sleep 6
screencapture -x "$pics/4-front.png"
key 45 command
sleep 6
screencapture -x "$pics/5-new.png"
running || fail "It ended at a key."

ps -o rss=,command= -p "$(pgrep -f 'Mendy CAD.app/Contents/MacOS/mendy-cad$' | head -1)"
osascript -e 'tell application "Mendy CAD" to quit' || true
for i in $(seq 20); do running || break; sleep 1; done
if running; then
  screencapture -x "$pics/6-quit.png"
  pkill -f 'Mendy CAD.app/Contents/MacOS/mendy-cad$'
  fail "Quit did not end it."
fi
echo "Started, opened two files and quit."
