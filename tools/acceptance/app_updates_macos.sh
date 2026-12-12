#!/bin/sh
# Actual SDK lifecycle in an OWNED macOS26 VM, never a user's installed app.
# Usage: sh app_updates_macos.sh FIRST_PORTABLE_ZIP SECOND_FEED NEW_OWNED_WORK
set -eu
first=$1
feed=$2
work=$3
case "$work" in /*) ;; *) echo 'Work directory must be absolute' >&2; exit 2;; esac
test ! -e "$work"
mkdir -p "$work"
printf 'Owned private Velopack fixture\n' > "$work/OWNED-UPDATE-FIXTURE"
mkdir "$work/installed" "$work/user-data"
mkdir -p "$work/user-data/AetherFlow/Models"
model="$work/user-data/AetherFlow/Models/sentinel.bin"
preferences="$work/user-data/AetherFlow/preferences-sentinel.txt"
printf 'MODEL SENTINEL KEEP\n' > "$model"
printf 'PREFERENCES SENTINEL KEEP\n' > "$preferences"
model_hash=$(/usr/bin/openssl dgst -sha256 "$model")
preferences_hash=$(/usr/bin/openssl dgst -sha256 "$preferences")
/usr/bin/ditto -x -k "$first" "$work/installed"
count=0
for candidate in "$work/installed/"*.app; do
    if test -d "$candidate"; then app=$candidate; count=$((count+1)); fi
done
test "$count" -eq 1
test ! -L "$app"
executable="$app/Contents/MacOS/software_update_acceptance"
"$executable" --probe "$work/first.json" --model-sentinel "$model" --preference-sentinel "$preferences" > "$work/first.log" 2>&1
test "$(/usr/bin/plutil -extract installed_version raw -o - "$work/first.json")" = '1.2.36'
test "$(/usr/bin/plutil -extract marker raw -o - "$work/first.json")" = '1.2.36'
"$executable" --update-from "$feed" --receipt "$work/armed.json" --restart-receipt "$work/after.json" --model-sentinel "$model" --preference-sentinel "$preferences" > "$work/update.log" 2>&1
attempt=0
while test ! -f "$work/after.json" && test "$attempt" -lt 120; do
    /bin/sleep 1
    attempt=$((attempt+1))
done
test -f "$work/after.json"
test "$(/usr/bin/plutil -extract installed_version raw -o - "$work/after.json")" = '1.2.37'
test "$(/usr/bin/plutil -extract marker raw -o - "$work/after.json")" = '1.2.37'
test "$(/usr/bin/openssl dgst -sha256 "$model")" = "$model_hash"
test "$(/usr/bin/openssl dgst -sha256 "$preferences")" = "$preferences_hash"
# macOS portable-app uninstall is removal of the owned app bundle. Keep the
# application-support sibling tree, and never touch ~/Applications or another app.
case "$app" in "$work"/installed/*.app) ;; *) exit 3;; esac
/bin/rm -rf -- "$app"
test ! -e "$app"
test "$(/usr/bin/openssl dgst -sha256 "$model")" = "$model_hash"
test "$(/usr/bin/openssl dgst -sha256 "$preferences")" = "$preferences_hash"
printf '{"status":"passed","native_two_version_update":true,"models_preserved":true,"preferences_preserved":true,"uninstall_preserved_models":true,"fixture_testing_only":true,"scope":"Unsigned owned Mac SDK fixture; app removal uninstall, no production trust/GPU claim"}\n' > "$work/LIFECYCLE-RECEIPT.json"
/bin/cat "$work/LIFECYCLE-RECEIPT.json"
