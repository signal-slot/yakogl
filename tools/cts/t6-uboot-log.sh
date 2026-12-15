#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# t6-uboot-log.sh - copy a redacted NanoPC-T6 U-Boot record into tools/cts/log
# (plan #408, item t6-log-tool).
#
#   tools/cts/t6-uboot-log.sh [--exclude NAME]... RECORD-DIR DATE NAME SHA8
#
#   RECORD-DIR  a board record, e.g. records/nanopc-t6/<YYYYMMDD-HHMM>-<name>-<sha8>/
#               (gitignored; it is only read, never changed)
#   DATE        YYYY-MM-DD or YYYY-MM (the log directory's date)
#   NAME        lower-case letters, digits and '-' (e.g. s2, gl-test)
#   SHA8        the image commit, 8 lower-case hex digits
#   --exclude NAME  leave out every file of that base name (a glob, e.g.
#               answers.txt); repeatable
#
# The destination is tools/cts/log/<DATE>-t6-uboot-<NAME>-<SHA8>/ (the
# directory T6_UBOOT_LOG_ROOT names instead of tools/cts/log, for the
# selftest). Every regular text file under RECORD-DIR (any depth: the
# console uart.log and image.log, typed.log, record.txt, answers.txt,
# verdict.txt, the prompt-go and prompt-reads output) is copied to the same
# relative path through tools/cts/console-redact.py (dotted quads, UART
# paths, home paths and MAC addresses are replaced). Binary files (a NUL
# byte), symbolic links and other non-regular entries are left out and
# named on stderr.
#
# The copy is built in a hidden scratch directory beside the destination
# and refused (exit 1, the scratch directory removed, nothing left behind)
# if any file or path name of it still matches
#   - the acceptance grep (grep -Ei): the serial bridge's URL scheme, a USB
#     or ACM tty path, a ':'-joined MAC, a tailnet address start (100.64/10);
#   - a UUID (8-4-4-4-12 hex digits, any case; a boot_id line too);
#   - tools/cts/t6-redact-check.sh (serial numbers, host names, the values
#     of BOARD_HOST, BOARD_USER, BOARD_UART, T6_UART and T6_HOST, ...).
# A refusal names the file and the kind, never the matched text. To land a
# refused record, copy the record, edit the copy by hand (or leave the file
# out with --exclude) and run this tool on the edited copy.
# Only a clean copy is renamed into place. An existing destination (even an
# empty directory) is never overwritten or changed.
#
# One command makes a whole session slice (a slice.txt, COMMIT, README.txt,
# SHA256SUMS, a .license beside every file but slice.txt, one directory per
# record):
#
#   tools/cts/t6-uboot-log.sh --slice --commit SHA40 [--note TEXT | --readme FILE]
#       [--sums FILE] [--exclude NAME]... DATE NAME SHA8 RECORD-DIR...
#
#   DATE        YYYY-MM-DD; NAME, SHA8 as above; SHA40 starts with SHA8
#   RECORD-DIR  one or more records; each is copied, redacted, to
#               <slice>/<its base name>/ (two with one base name: exit 2)
#   --note/--readme  README.txt's text (redacted too); default: one line
#   --sums FILE  SHA256SUMS's lines (the sha256 of the images, redacted as
#               text); default: the sha256 of the slice's record files
# slice.txt is board=t6, set=uboot, result=none. The slice goes through the
# same refusals as below, then `python3 -I tools/cts/slices.py check`; a
# failed check refuses it (exit 1). Existing slices are never touched.
#
# Exit: 0 copied; 1 refused (a secret survived the redaction); 2 usage, a
# bad argument, no text file to copy or a failed copy; 3 the destination
# already exists.
set -u
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
redactor=$here/console-redact.py
checker=$here/t6-redact-check.sh

usage() {
  sed -n '4,/^set -u$/p' "$0" | sed -e '/^set -u$/d' -e 's/^# \{0,1\}//'
}
die() { echo "t6-uboot-log: $*" >&2; exit 2; }

excludes=() slice=0 commit="" note="" readme="" sums=""
while [ $# -gt 0 ]; do
  case "$1" in
    -h | --help) usage; exit 0 ;;
    --exclude)
      [ $# -ge 2 ] && [ -n "$2" ] || die "--exclude needs a NAME"
      excludes+=("$2"); shift 2 ;;
    --slice) slice=1; shift ;;
    --commit)
      [ $# -ge 2 ] || die "--commit needs a 40-hex sha"
      commit=$2; shift 2 ;;
    --note)
      [ $# -ge 2 ] || die "--note needs a TEXT"
      note=$2; shift 2 ;;
    --readme)
      [ $# -ge 2 ] || die "--readme needs a FILE"
      readme=$2; shift 2 ;;
    --sums)
      [ $# -ge 2 ] || die "--sums needs a FILE"
      sums=$2; shift 2 ;;
    --) shift; break ;;
    -*) die "unknown option: $1" ;;
    *) break ;;
  esac
done
if [ "$slice" = 0 ]; then
  [ -z "$commit$note$readme$sums" ] || die "--commit, --note, --readme and --sums are for --slice"
  if [ $# -ne 4 ]; then
    echo "t6-uboot-log: usage: t6-uboot-log.sh [--exclude NAME]... RECORD-DIR DATE NAME SHA8" >&2
    exit 2
  fi
  recs=("$1"); date=$2 name=$3 sha=$4
else
  if [ $# -lt 4 ]; then
    echo "t6-uboot-log: usage: t6-uboot-log.sh --slice --commit SHA40 [--note TEXT|--readme FILE] [--sums FILE] [--exclude NAME]... DATE NAME SHA8 RECORD-DIR..." >&2
    exit 2
  fi
  date=$1 name=$2 sha=$3; shift 3
  recs=("$@")
  [[ $commit =~ ^[0-9a-f]{40}$ ]] || die "--commit is not a full 40-hex sha"
  [ -z "$note" ] || [ -z "$readme" ] || die "--note and --readme exclude each other"
  [ -z "$readme" ] || [ -f "$readme" ] || die "no such --readme file: $readme"
  [ -z "$sums" ] || [ -f "$sums" ] || die "no such --sums file: $sums"
fi

[[ $date =~ ^20[0-9]{2}-(0[1-9]|1[0-2])(-(0[1-9]|[12][0-9]|3[01]))?$ ]] || die "DATE is not YYYY-MM-DD or YYYY-MM: $date"
[[ $name =~ ^[a-z0-9]([a-z0-9-]*[a-z0-9])?$ ]] || die "NAME is not lower-case letters, digits and '-': $name"
[[ $sha =~ ^[0-9a-f]{8}$ ]] || die "SHA8 is not 8 lower-case hex digits: $sha"
[ -f "$redactor" ] || die "missing $redactor"
[ -f "$checker" ] || die "missing $checker"
if [ "$slice" = 1 ]; then
  [ "${commit:0:8}" = "$sha" ] || die "--commit does not start with SHA8"
  [[ $date =~ ^20[0-9]{2}-[0-9]{2}-[0-9]{2}$ ]] || die "a slice needs DATE as YYYY-MM-DD"
fi

root=${T6_UBOOT_LOG_ROOT:-$here/log}
[ -d "$root" ] || die "no log directory: $root"
root=$(cd "$root" && pwd)
dest=$root/$date-t6-uboot-$name-$sha
rrecs=() seen=" "
for rec in "${recs[@]}"; do
  [ -L "$rec" ] && die "refusing a symbolic link as RECORD-DIR: $rec"
  [ -d "$rec" ] || die "no such record directory: $rec"
  rec=$(cd "$rec" && pwd)
  case "$rec/" in "$dest"/* | "$root"/*) die "RECORD-DIR lies inside the log directory: $rec" ;; esac
  if [ "$slice" = 1 ]; then
    rb=${rec##*/}
    [[ $rb =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || die "a record directory name needs letters, digits, '.', '_' and '-': $rb"
    case "$seen" in *" $rb "*) die "two records have the name $rb" ;; esac
    seen="$seen$rb "
  fi
  rrecs+=("$rec")
done
if [ -e "$dest" ] || [ -L "$dest" ]; then
  echo "t6-uboot-log: the destination exists, left as it is: $dest" >&2
  exit 3
fi

stage=$(mktemp -d "$root/.t6-uboot-log.XXXXXX") || die "cannot make a scratch directory in $root"
trap 'rm -rf "$stage"' EXIT HUP INT TERM
fail_copy() { echo "t6-uboot-log: $*" >&2; exit 2; }

if [ "$slice" = 1 ]; then out=$stage/${dest##*/}; else out=$stage/out; fi
mkdir "$out" || fail_copy "mkdir failed"
ncopied=0 nskipped=0

# copy_record RECORD-DIR OUTDIR: every text file, redacted, same relative path
copy_record() {
  local rec=$1 odir=$2 src rel base x skip
  # the file list, NUL-separated; find fails closed
  find "$rec" -mindepth 1 -print0 > "$stage/.list" 2> "$stage/.find.err" ||
    fail_copy "the record listing failed: $(head -n 1 "$stage/.find.err")"
  while IFS= read -r -d '' src; do
    rel=${src#"$rec"/}
    base=${rel##*/}
    if [ -L "$src" ]; then
      echo "t6-uboot-log: skipped (symbolic link): $rel" >&2; nskipped=$((nskipped + 1)); continue
    fi
    [ -d "$src" ] && continue
    if [ ! -f "$src" ]; then
      echo "t6-uboot-log: skipped (not a regular file): $rel" >&2; nskipped=$((nskipped + 1)); continue
    fi
    skip=0
    for x in ${excludes[@]+"${excludes[@]}"}; do
      # shellcheck disable=SC2053  # the exclude NAME is a glob on purpose
      [[ $base == $x ]] && skip=1
    done
    if [ "$skip" = 1 ]; then
      echo "t6-uboot-log: skipped (--exclude): $rel" >&2; nskipped=$((nskipped + 1)); continue
    fi
    [ -r "$src" ] || fail_copy "cannot read: $rel"
    if ! tr -d '\000' < "$src" | cmp -s - "$src"; then
      echo "t6-uboot-log: skipped (binary): $rel" >&2; nskipped=$((nskipped + 1)); continue
    fi
    mkdir -p "$odir/$(dirname "$rel")" || fail_copy "mkdir failed for $rel"
    python3 -I "$redactor" < "$src" > "$odir/$rel" || fail_copy "the redactor failed on $rel"
    ncopied=$((ncopied + 1))
  done < "$stage/.list"
}

if [ "$slice" = 0 ]; then
  copy_record "${rrecs[0]}" "$out"
  [ "$ncopied" -gt 0 ] || fail_copy "no text file to copy in ${rrecs[0]}"
else
  for rec in "${rrecs[@]}"; do
    n0=$ncopied
    mkdir "$out/${rec##*/}" || fail_copy "mkdir failed"
    copy_record "$rec" "$out/${rec##*/}"
    [ "$ncopied" -gt "$n0" ] || fail_copy "no text file to copy in $rec"
  done
  # the slice's own files; every text goes through the redactor and the
  # refusals below like a record file
  lic1='SPDX-License-Identifier: Apache-2.0'
  lic2='SPDX-FileCopyrightText: 2026 Signal Slot, Inc.'
  sname=${dest##*/}
  label="NanoPC-T6 U-Boot session $name"
  printf '%s\n' "$commit" > "$out/COMMIT"
  if [ -n "$readme" ]; then python3 -I "$redactor" < "$readme" > "$out/README.txt" || fail_copy "the redactor failed on --readme"
  elif [ -n "$note" ]; then printf '%s\n' "$note" | python3 -I "$redactor" > "$out/README.txt" || fail_copy "the redactor failed on --note"
  else printf 'Record of our %s: %d record(s) copied and redacted by tools/cts/t6-uboot-log.sh.\n' "$label" "${#rrecs[@]}" > "$out/README.txt"; fi
  {
    printf '# %s\n' "$lic1"
    printf '# %s\n' "$lic2"
    printf '# %s: what ran, against which commit, when (tools/cts/log/README.md, "The slice format")\n' "$sname"
    printf 'board=t6\nset=uboot\ncommit=%s\ndate=%s\nresult=none\n' "$commit" "$date"
  } > "$out/slice.txt"
  if [ -n "$sums" ]; then python3 -I "$redactor" < "$sums" > "$out/SHA256SUMS" || fail_copy "the redactor failed on --sums"
    sumsdesc="the sha256 of the images built for it"
  else
    (cd "$out" && find . -type f ! -name '*.license' ! -name SHA256SUMS ! -name COMMIT ! -name README.txt ! -name slice.txt -print0 |
      sort -z | xargs -0 sha256sum | sed 's|  \./|  |') > "$out/SHA256SUMS" || fail_copy "sha256sum failed"
    sumsdesc="the sha256 of its record files"
  fi
  desc_of() {
    case $1 in
      COMMIT) echo "the commit the images were built from" ;;
      README.txt) echo "what the session did" ;;
      SHA256SUMS) echo "$sumsdesc" ;;
      *) echo "copied and redacted by tools/cts/t6-uboot-log.sh" ;;
    esac
  }
  while IFS= read -r f; do
    f=${f#./}
    case $f in *.license) continue ;; esac
    b=${f##*/}
    case $f in
      COMMIT | README.txt | SHA256SUMS) d=$(desc_of "$f") ;;
      */*) d="copied and redacted by tools/cts/t6-uboot-log.sh" ;;
      *) d="" ;;
    esac
    [ "$f" = slice.txt ] && continue
    printf '%s\n%s\nRecord of our %s, %s.\n' "$lic1" "$lic2" "$label" "$d" > "$out/$f.license"
  done < <(cd "$out" && find . -type f -print | sort)
fi

# refusals: the acceptance grep and UUIDs over contents and path names,
# then t6-redact-check.sh; the matched text is never printed
acc='rfc2217'"://"'|/dev/''tty(USB|ACM)|([0-9a-f]{2}:){5}[0-9a-f]{2}|100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.'
uuid='[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
refused=0
refuse() { echo "t6-uboot-log: REFUSED $1: $2" >&2; refused=1; }
for kind in acc uuid; do
  pat=${!kind}
  label=$([ "$kind" = acc ] && echo "acceptance grep" || echo "uuid")
  while IFS= read -r f; do
    refuse "${f#"$out/"}" "$label"
  done < <(grep -rEil -- "$pat" "$out")
  (cd "$out" && find . -mindepth 1) > "$stage/.names"
  if grep -Eiq -- "$pat" "$stage/.names"; then refuse "(a path name)" "$label"; fi
done
chk=$(bash "$checker" "$out" 2>&1)
case $? in
  0) ;;
  1) while IFS= read -r l; do
       case "$l" in "REDACT $out/"*) l=${l#"REDACT $out/"}; refuse "${l%%: *}" "t6-redact-check ${l##*: }" ;;
         *) refuse "(checker)" "$l" ;; esac
     done <<< "$chk" ;;
  *) refuse "(checker)" "t6-redact-check.sh could not run: $(head -n 1 <<< "$chk")" ;;
esac
if [ "$slice" = 1 ] && [ "$refused" = 0 ]; then
  sc=$(python3 -I "$here/slices.py" check "$out" 2>&1) || {
    while IFS= read -r l; do refuse "(slices.py check)" "${l#"$out": }"; done <<< "$sc"
  }
fi
if [ "$refused" = 1 ]; then
  echo "t6-uboot-log: refused, nothing written to $root" >&2
  exit 1
fi

# into place: never over an existing entry
if [ -e "$dest" ] || [ -L "$dest" ]; then
  echo "t6-uboot-log: the destination appeared meanwhile, left as it is: $dest" >&2
  exit 3
fi
mv -n -T "$out" "$dest" 2>/dev/null
if [ -d "$out" ]; then
  echo "t6-uboot-log: the destination appeared meanwhile, left as it is: $dest" >&2
  exit 3
fi
echo "t6-uboot-log: $ncopied file(s) copied, $nskipped skipped, into $dest"
exit 0
