#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# build-cache-units.sh [--dry-run] <target-dir>
#
# The build cache keeps only the units the last runs used. This is the rule
# of the gate workflow's step "the build cache keeps only the units the last
# runs used", for both of cargo's build-dir layouts.
#
# A unit (one crate built for one feature set, profile and target) is in use
# when cargo read or wrote its record in the two days before the cache's last
# write. An unused unit loses its record, its outputs and its build-script
# directory; an incremental file goes when it was neither read nor written in
# those two days.
#
#   old layout  record        <profile>/.fingerprint/<package>-<hash>/
#               outputs       <profile>/deps/*-<hash>[.*]
#               build script  <profile>/build/<package>-<hash>/
#   new layout  record        <profile>/build/<package>/<hash>/fingerprint/
#               the unit      <profile>/build/<package>/<hash>/ (all of it:
#                             fingerprint/, out/, run/, ...); any
#                             <profile>/deps/*-<hash>[.*] goes with it
#
# Records are found at any depth (check.sh builds each feature set in a
# directory of its own under the cache). The last write is the newest file
# time that is not after now. Read times need a file system that keeps them,
# so nothing is removed on a noatime mount. Cargo builds a unit again when its
# record is gone: a wrong removal costs time, not a wrong result.
#
# --dry-run lists what would go and the bytes, and removes nothing.
#
# Environment:
#   YAKOGL_CACHE_MOUNT_OPTIONS  mount options of the cache's file system,
#                               instead of findmnt's (the self-test uses it)
#   TMPDIR                      where the scratch list goes

set -u
dry=0
t=
for a in "$@"; do
  case $a in
    --dry-run) dry=1 ;;
    -h | --help) sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "build-cache-units.sh: unknown option $a" >&2; exit 2 ;;
    *) if [ -n "$t" ]; then echo "build-cache-units.sh: one target dir only" >&2; exit 2; fi; t=$a ;;
  esac
done
if [ -z "$t" ]; then
  echo "usage: build-cache-units.sh [--dry-run] <target-dir>" >&2
  exit 2
fi
if [ ! -d "$t" ]; then
  echo "no build cache yet: nothing to remove"
  exit 0
fi
t=${t%/}

df -h --output=size,used,avail,pcent,target "$t"
opts=${YAKOGL_CACHE_MOUNT_OPTIONS-$(findmnt -no OPTIONS -T "$t")}
case ",$opts," in
  *,noatime,*)
    echo "the build cache's filesystem is mounted noatime: read times say nothing, nothing is removed"
    exit 0 ;;
esac

now=$(date +%s)
last=$(find "$t" -type f -printf '%T@\n' | awk -v now="$now" '$1 <= now && $1 > t { t = $1 } END { printf "%d", t }')
if [ "$last" -eq 0 ]; then
  echo "the build cache is empty: nothing to remove"
  exit 0
fi
cut=$((last - 2 * 86400))
echo "last write $(date -u -d "@$last" +%FT%TZ); a unit is in use when cargo read or wrote its record after $(date -u -d "@$cut" +%FT%TZ)"
used() { df --output=used -B1 "$t" | tail -n 1; }
before=$(used)

work=$(mktemp -d "${TMPDIR:-/tmp}/build-cache-units.XXXXXX") || exit 1
trap 'rm -rf -- "$work"' EXIT
dead=$work/units # one unit's directory per line
rm_list=$work/remove # NUL-separated paths to remove
inc_list=$work/incremental

# Record directories with no file read or written after the cut. The old
# layout's record is <profile>/.fingerprint/<package>-<hash>; the new one's is
# <profile>/build/<package>/<hash>/fingerprint, and the unit is its parent.
find "$t" -type f \( -path '*/.fingerprint/*' -o -path '*/build/*/fingerprint/*' \) -printf '%A@ %T@ %h\n' |
  awk -v cut="$cut" '
    function unit(d) {
      if (d ~ /\/\.fingerprint\/[^\/]+-[0-9a-f]+$/) return d
      if (d ~ /\/build\/[^\/]+\/[0-9a-f]+\/fingerprint$/) { sub(/\/fingerprint$/, "", d); return d }
      return ""
    }
    { d = substr($0, length($1) + length($2) + 3); u = unit(d); if (u == "") next
      seen[u] = 1; if ($1 > cut || $2 > cut) live[u] = 1 }
    END { for (u in seen) if (!(u in live)) print u }' > "$dead"

: > "$rm_list"
while IFS= read -r u; do
  [ -n "$u" ] || continue
  case $u in
    */.fingerprint/*) # old layout
      prof=${u%/.fingerprint/*}
      name=${u##*/}
      hash=${name##*-}
      printf '%s\0' "$prof/build/$name" >> "$rm_list" ;;
    *) # new layout
      hash=${u##*/}
      prof=${u%/build/*/*} ;;
  esac
  for f in "$prof"/deps/*-"$hash" "$prof"/deps/*-"$hash".*; do
    [ -e "$f" ] || [ -L "$f" ] && printf '%s\0' "$f" >> "$rm_list"
  done
  printf '%s\0' "$u" >> "$rm_list"
done < "$dead"

find "$t" -type f -path '*/incremental/*' ! -newerat "@$cut" ! -newermt "@$cut" -print0 > "$inc_list"
units=$(wc -l < "$dead")

if [ "$dry" -eq 1 ]; then
  tr '\0' '\n' < "$rm_list" | sed 's/^/would remove /'
  tr '\0' '\n' < "$inc_list" | sed 's/^/would remove /'
  bytes=$(cat "$rm_list" "$inc_list" | du -cb --files0-from=- 2>/dev/null | tail -n 1 | cut -f1)
  echo "would remove $units unused units and the incremental files as old: ${bytes:-0} bytes (dry run, nothing removed)"
  exit 0
fi

xargs -0 -r rm -rf -- < "$rm_list"
xargs -0 -r rm -f -- < "$inc_list"
find "$t" -type d -path '*/incremental/*' -empty -delete
echo "removed $units unused units and the incremental files as old: $(( (before - $(used)) / 1073741824 ))G"
df -h --output=size,used,avail,pcent,target "$t"
