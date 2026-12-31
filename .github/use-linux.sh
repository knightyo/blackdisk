#!/bin/bash
# Uses the installed app and the AppImage on Linux with a real mouse, and takes pictures.
# Only for a computer that is thrown away afterwards: it allows the password question.
# Run it in a session with a screen of 1240x800: dbus-run-session -- xvfb-run ... bash use-linux.sh
bad=0
fail() { echo "WRONG $1"; bad=1; }
look() { xdotool mousemove "$1" "$2" click 1; sleep "$3"; import -window root "shots/$4.png"; }
window() { for _ in $(seq 60); do xdotool search --name '^Blackdisk$' > /dev/null && return; sleep 0.5; done; fail "no window"; }
scans() { ls ~/.local/share/app.blackdisk.desktop/history/ 2> /dev/null | grep -c -- "-1$1-"; }
allow() {
  printf '[blackdisk]\nIdentity=unix-user:*\nAction=%s\nResultAny=yes\nResultInactive=yes\nResultActive=yes\n' "$1" | sudo tee /etc/polkit-1/localauthority/50-local.d/blackdisk.pkla > /dev/null
  sleep 2
}
mkdir -p shots

# Nobody can type a password here, which is the same as saying no
blackdisk & app=$!
window; sleep 5; import -window root shots/1-home.png
look 995 316 25 2-normal-scan
[ "$(scans 0)" = 1 ] || fail "the normal scan after a no"
look 44 260 3 3-files
look 44 304 3 4-types
look 44 216 3 5-tree
look 44 348 3 8-duplicates
look 44 128 3 9-how-much
look 730 427 45 10-free-up-space
kill -0 $app || fail "the app closed"
kill $app; sleep 1

# This tool reports an error even when it found it
pkaction --verbose --action-id app.blackdisk.desktop.read-drive | grep -- --read-drive || fail "the question isn't installed"
allow app.blackdisk.desktop.read-drive
time pkexec --disable-internal-agent /usr/bin/blackdisk --read-drive / < <(sleep 20) > list.bin
ls -l list.bin; [ "$(head -c 8 list.bin)" = BLKDISK1 ] || fail "the list from the other copy"
pkexec --disable-internal-agent /usr/bin/blackdisk < /dev/null > /dev/null 2>&1; code=$?
[ $code = 5 ] || [ $code = 127 ] || fail "the whole app started as administrator ($code)"
blackdisk & app=$!
window; sleep 4
look 995 316 6 6-fast-scan
[ "$(scans 1)" = 1 ] || fail "the fast scan"
ps -o rss,user,args -e | grep -iE 'blackdisk|webkit' | grep -v grep
pgrep -f -- --read-drive && fail "the other copy is still there"
kill $app; sleep 1

file=$(ls src-tauri/target/release/bundle/appimage/*.AppImage); chmod +x "$file"
allow org.freedesktop.policykit.exec
"$PWD/$file" & sleep 9
look 995 316 9 7-appimage-fast-scan
[ "$(scans 1)" = 2 ] || fail "the fast scan of the AppImage"
pkill -x blackdisk
[ $bad = 0 ] && echo "everything works"
exit $bad
