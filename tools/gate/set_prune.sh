#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# usage: tools/gate/set_prune.sh <gate-target> --free-below <GiB>
#                                [--keep <build>]...
#
# Frees disk between the rows of a full gate run by removing whole build
# directories, <gate-target>/set/<build>, that no row is using. check.sh's
# cargo (tools/gate/cargo.sh) builds every feature set, profile and target in
# a directory of its own there, and the units of two builds share nothing; a
# full run makes about a hundred of them (34 test feature sets, 47 clippy
# sets, the packages' and the release builds), so the target grows with each
# new one until the disk is full (docs/ci.md 3.7). A directory removed here
# is built again by the next row that uses it: no row is left out, skipped
# or changed, it only compiles again.
#
# Nothing happens while the target's filesystem has <GiB> or more free.
# Below it, the build directories go least recently used first (the mtime of
# their hold file, below) until the filesystem has <GiB> free again or none
# is left that may go. A directory stays when:
#   - a process holds it: cargo (tools/gate/cargo.sh, gate_set_hold) takes a
#     shared flock on <gate-target>/set/.held/<build> before it builds there
#     and keeps it until the process that ran it ends (the row's script, or
#     the row's process for check.sh's own cargo rows, which run the test
#     binaries they built). This script takes that lock exclusively without
#     waiting and removes the directory while it holds it, so a build that
#     starts meanwhile waits and then builds in an empty directory;
#   - it is named by --keep (check.sh: the builds of rows that write a lane,
#     whose outputs a later row reads without building them, as the api
#     coverage rows read the yakogl-capi archive);
#   - it is not a cargo target directory (no CACHEDIR.TAG, no
#     .rustc_info.json), or it is a symbolic link.
# <gate-target> itself (the builds with no feature set of their own) is never
# touched here; tools/env/gate_prune.sh prunes inside a target.
#
# Prints one line for each directory removed and one summary line, only when
# it acted. Exit 2: bad arguments or a target it refuses (/, $HOME, the
# repository or a directory holding one of them).

set -u

die() { echo "set_prune.sh: $*" >&2; exit 2; }
usage() {
  sed -n '5,6p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

target='' threshold=''
declare -A keep=()
while [ $# -gt 0 ]; do
  case $1 in
  --free-below)
    [ $# -ge 2 ] || die "--free-below needs a number of GiB"
    threshold=$2
    shift
    [[ $threshold =~ ^[0-9]+$ ]] || die "--free-below '$threshold' is not a whole number of GiB"
    ;;
  --keep)
    [ $# -ge 2 ] || die "--keep needs a build name"
    [ -z "$2" ] || keep[$2]=1
    shift
    ;;
  -h | --help) usage ;;
  -*) die "unknown option $1" ;;
  *)
    [ -z "$target" ] || die "one target directory only"
    target=$1
    ;;
  esac
  shift
done
[ -n "$target" ] && [ -n "$threshold" ] || usage
[ -d "$target" ] || die "'$target' is not a directory"
root=$(realpath "$target") || die "cannot resolve '$target'"
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
repo=$(realpath "$(git -C "$here" rev-parse --show-toplevel 2>/dev/null || echo "$here")")
protected=("/" "$repo")
[ -n "${HOME-}" ] && protected+=("$(realpath "$HOME")")
for p in "${protected[@]}"; do
  case "$p/" in "$root"/*) die "refusing '$root': it is or contains '$p'" ;; esac
done
[ -d "$root/set" ] || exit 0

free_kib() { df -Pk "$root" | awk 'NR==2 { print $4 }'; }
limit=$((threshold * 1024 * 1024))
free=$(free_kib)
[[ $free =~ ^[0-9]+$ ]] || die "cannot read the free space of '$root'"
[ "$free" -lt "$limit" ] || exit 0

held=$root/set/.held
mkdir -p "$held" || die "cannot make '$held'"
free0=$free freed=0 count=0 busy=0 kept=0
# the build directories, least recently used first: the hold file's mtime
# (cargo touches it at each build), else the directory's own
while IFS= read -r b; do
  [ "$free" -lt "$limit" ] || break
  d=$root/set/$b
  if [ -n "${keep[$b]-}" ]; then kept=$((kept + 1)); continue; fi
  [ ! -L "$d" ] && [ -d "$d" ] || continue
  [ -f "$d/CACHEDIR.TAG" ] || [ -f "$d/.rustc_info.json" ] || continue
  exec {fd}>> "$held/$b" || continue
  if ! flock -xn "$fd"; then
    exec {fd}>&-
    busy=$((busy + 1))
    continue
  fi
  kb=$(du -skP "$d" 2>/dev/null | awk '{ print $1 }')
  [[ ${kb-} =~ ^[0-9]+$ ]] || kb=0
  if rm -rf -- "$d"; then
    freed=$((freed + kb)) count=$((count + 1))
    echo "set_prune.sh: removed set/$b ($((kb / 1024)) MiB)"
  fi
  exec {fd}>&-
  free=$(free_kib)
done < <(
  for d in "$root"/set/*/; do
    [ -d "$d" ] || continue
    b=$(basename "$d")
    if [ -e "$held/$b" ]; then t=$(stat -c %Y "$held/$b"); else t=$(stat -c %Y "$d"); fi
    printf '%s\t%s\n' "$t" "$b"
  done | sort -n -k1,1 | cut -f2-
)
echo "set_prune.sh: $((free0 / 1024 / 1024)) GiB free was below $threshold GiB: removed $count set(s), freed $((freed / 1024)) MiB; $((free / 1024 / 1024)) GiB free now ($busy in use, $kept kept)"
exit 0
