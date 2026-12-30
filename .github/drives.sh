#!/bin/bash
# Makes small drives of every kind, fills them, and compares the fast scan of each with
# the normal one, file by file. Needs root: bash drives.sh <the compare example>
compare=$1; bad=0
work=$(mktemp -d); mkdir "$work/at"
check() {
  what=$1; fast=$2; shift 2
  rm -f "$work/drive"; truncate -s 600M "$work/drive"
  "$@" -q "$work/drive" || { echo "SKIP  $what"; return; }
  mount -o loop "$work/drive" "$work/at" || { echo "SKIP  $what can't be mounted"; return; }
  at=$work/at
  mkdir -p "$at/deep/er/still" "$at/many" "$at/on top"
  for i in $(seq 6000); do : > "$at/many/a rather long name to fill the blocks of this folder $i"; done
  rm "$at"/many/*7
  for i in $(seq 40); do head -c $((i * 9000)) /dev/urandom > "$at/deep/er/$i.bin"; ln "$at/deep/er/$i.bin" "$at/deep/$i again.bin"; done
  head -c 90M /dev/zero > "$at/big é.bin"; truncate -s 900M "$at/hole.bin"; echo hi > "$at/tiny.txt"
  ln -s deep "$at/link"; ln -s "$(printf 'x%.0s' $(seq 200))" "$at/long link"
  mkfifo "$at/pipe"; printf x > "$at/$(printf 'bad\377name')"
  setfattr -n user.note -v "$(printf 'y%.0s' $(seq 900))" "$at/tiny.txt" 2>/dev/null
  mkdir "$at/on top/below"; head -c 5M /dev/urandom > "$at/on top/below/hidden.bin"
  mount -t tmpfs none "$at/on top"
  mkdir "$at/self"; echo 1 > "$at/self/one"; mount --bind "$at/self" "$at/self"
  # Written just now, so not on the disk yet
  head -c 3M /dev/urandom > "$at/fresh.bin"
  "$compare" "$at" "$work/report"
  if grep -q 'not possible' "$work/report"; then got=no; else got=yes; fi
  odd=$(grep -E '^(only fast|only normal|other size): [1-9]' "$work/report")
  if [ "$got" = "$fast" ] && [ -z "$odd" ]; then echo "ok    $what (fast: $got)"; else echo "WRONG $what (fast: $got)"; cat "$work/report"; bad=1; fi
  umount "$at/self" "$at/on top" "$at"
}
check "ext4" yes mkfs.ext4
check "ext4 with small blocks" yes mkfs.ext4 -b 1024
check "ext4 with big inodes" yes mkfs.ext4 -I 1024
check "ext4 without 64 bits or check marks" yes mkfs.ext4 -O ^64bit,^metadata_csum
check "ext4 without groups together" yes mkfs.ext4 -O ^flex_bg
check "ext4 without the search tree" yes mkfs.ext4 -O ^dir_index
check "ext4 with quota" yes mkfs.ext4 -O quota,project
check "ext4 with big clusters" yes mkfs.ext4 -O bigalloc
check "ext4 with a table in every group" no mkfs.ext4 -O meta_bg,^resize_inode
check "ext4 with tiny files inside" no mkfs.ext4 -O inline_data
check "ext3" yes mkfs.ext3
check "ext3 with small blocks" yes mkfs.ext3 -b 1024
check "ext2" yes mkfs.ext2
check "ext2 with the oldest inodes" yes mkfs.ext2 -I 128
check "btrfs" no mkfs.btrfs
rm -r "$work"
exit $bad
