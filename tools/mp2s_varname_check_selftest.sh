#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mp2s_varname_check_selftest.sh - tools/mp2s_varname_check.sh without a board.
#
#   tools/mp2s_varname_check_selftest.sh
#
# Fixtures: a clean trio (exit 0), a collision with ST's env and with the deny
# list (exit 1), a set mismatch both ways (exit 1), ST's variables only read
# (exit 0), set (exit 1), restored (exit 0) and not quite restored (exit 1).
# Then the real tree (exit 0).
set -u
here=$(cd "$(dirname "$0")" && pwd)
chk=$here/mp2s_varname_check.sh
tmp=$(mktemp -d "${TMPDIR:-/var/tmp}/mp2s_vn.XXXXXX") || exit 2
trap 'rm -rf "$tmp"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

# run <name> <want-rc> <grep-pattern-or-empty> args...
run() {
	local name=$1 want=$2 pat=$3 out rc
	shift 3
	out=$(bash "$chk" "$@" 2>&1); rc=$?
	if [ "$rc" != "$want" ]; then bad "$name: exit $rc, want $want: $out"; return; fi
	if [ -n "$pat" ] && ! grep -q -- "$pat" <<<"$out"; then
		bad "$name: output lacks '$pat': $out"; return
	fi
	ok "$name"
}

printf 'bootcmd=run bootcmd_stm32mp\nboot_targets=mmc0\nbootdelay=1\n' >"$tmp/st.txt"
cat >"$tmp/note.md" <<'EOF'
## 3. The counted default

| variable | written by | meaning |
|---|---|---|
| `mp2s_left` | runner | count |
| `mp2s_ok` | script | check |

## 7. The interface contract

### Variables

Section 3's table.
EOF
cat >"$tmp/s.cmd" <<'EOF'
# comment: setenv bootcount 1
setenv mp2s_left 2
setexpr mp2s_left ${mp2s_left} - 1
if size mmc 0:1 /x; then setenv mp2s_ok 1; fi
echo setenv bootcmd x
EOF
run clean 0 'ok (2 names' -s "$tmp/s.cmd" -n "$tmp/note.md" -f "$tmp/st.txt"

# collision with the deny list and with ST's env
sed 's/^echo.*/setenv bootcount 0\nenv set altbootcmd x/' "$tmp/s.cmd" >"$tmp/s_col.cmd"
run deny-collision 1 'deny list: bootcount' -s "$tmp/s_col.cmd" -n "$tmp/note.md" -f "$tmp/st.txt"
run deny-collision-altbootcmd 1 'deny list: altbootcmd' -s "$tmp/s_col.cmd" -n "$tmp/note.md" -f "$tmp/st.txt"
printf 'mp2s_ok=1\n' >"$tmp/st_col.txt"
run st-collision 1 'fixture): mp2s_ok' -s "$tmp/s.cmd" -n "$tmp/note.md" -f "$tmp/st_col.txt"

# set mismatch, both directions
{ cat "$tmp/s.cmd"; echo 'setenv mp2s_extra 1'; } >"$tmp/s_more.cmd"
run script-only 1 'not listed in the note: mp2s_extra' -s "$tmp/s_more.cmd" -n "$tmp/note.md" -f "$tmp/st.txt"
sed 's/^| `mp2s_ok`.*/&\n| `mp2s_ghost` | script | none |/' "$tmp/note.md" >"$tmp/note_more.md"
run note-only 1 'never set by the script: mp2s_ghost' -s "$tmp/s.cmd" -n "$tmp/note_more.md" -f "$tmp/st.txt"
run missing-input 2 '' -s "$tmp/none.cmd" -n "$tmp/note.md" -f "$tmp/st.txt"

# ST's variables that are only read: listed in the note or not
{ cat "$tmp/s.cmd"; echo 'echo ${bootdelay} ${boot_targets} ${bootcmd}'; } >"$tmp/s_read.cmd"
sed 's/^| `mp2s_ok`.*/&\n| `bootdelay`, `boot_targets` | ST | read |/' "$tmp/note.md" >"$tmp/note_read.md"
run st-read-only 0 'restore: none' -s "$tmp/s_read.cmd" -n "$tmp/note_read.md" -f "$tmp/st.txt"
run st-listed-never-read 1 'never set by the script: bootdelay' -s "$tmp/s.cmd" -n "$tmp/note_read.md" -f "$tmp/st.txt"

# ST's variable set, by the script or (as the note says) by the runner
{ cat "$tmp/s_read.cmd"; echo 'setenv bootdelay 0'; } >"$tmp/s_set.cmd"
run st-set 1 'fixture): bootdelay' -s "$tmp/s_set.cmd" -n "$tmp/note_read.md" -f "$tmp/st.txt"
{ cat "$tmp/s.cmd"; echo 'test -n x && setenv bootdelay'; } >"$tmp/s_del.cmd"
run st-delete-after-and 1 'fixture): bootdelay' -s "$tmp/s_del.cmd" -n "$tmp/note.md" -f "$tmp/st.txt"
sed 's/| ST | read |/| the runner | written |/' "$tmp/note_read.md" >"$tmp/note_runner.md"
run st-written-by-runner 1 'fixture): bootdelay' -s "$tmp/s_read.cmd" -n "$tmp/note_runner.md" -f "$tmp/st.txt"

# a restore of the value the note says is saved, and what is not one
cat >"$tmp/note_rest.md" <<'EOF'
## 3. The counted default

| variable | written by | meaning |
|---|---|---|
| `mp2s_left` | runner | count |
| `mp2s_ok` | script | check |
| `mp2s_saved` | the runner | the `boot_targets` value before, restored at the end |
| `boot_targets` | the runner, the script | ST's |
EOF
# rest <name> <want-rc> <pattern> <line added to the script>...
rest() {
	local name=$1 want=$2 pat=$3
	shift 3
	{ cat "$tmp/s.cmd"; echo 'setenv mp2s_saved'; printf '%s\n' "$@"; } >"$tmp/s_rest.cmd"
	run "$name" "$want" "$pat" -s "$tmp/s_rest.cmd" -n "$tmp/note_rest.md" -f "$tmp/st.txt"
}
back='setenv boot_targets "${mp2s_saved}"'
rest restore 0 'restore: boot_targets' "$back"
rest restore-and-literal 1 'deny list: boot_targets' "$back" 'setenv boot_targets usb0'
rest restore-with-more 1 'deny list: boot_targets' 'setenv boot_targets "x ${mp2s_saved}"'
rest restore-other-source 1 'deny list: boot_targets' 'setenv boot_targets "${mp2s_left}"'
rest restore-source-rewritten 1 'deny list: boot_targets' 'setenv mp2s_saved usb0' "$back"
rest restore-other-target 1 'deny list: bootcmd' "$back" 'setenv bootcmd "${mp2s_saved}"'
rest restore-by-setexpr 1 'deny list: boot_targets' 'setexpr boot_targets "${mp2s_saved}"'

# the real tree: clean, boot_prefixes accepted as a restore
run real-tree 0 'restore: boot_prefixes'
# ... and not once the script sets it, or another of ST's, to anything else
live=$here/../driver/tools/mp2-standalone/mp2-standalone.cmd
for v in boot_prefixes bootcmd; do
	{ cat "$live"; echo "setenv $v /x/"; } >"$tmp/live_set.cmd"
	run "real-tree-sets-$v" 1 "fixture): $v" -s "$tmp/live_set.cmd"
done

[ "$fail" = 0 ] && echo "mp2s_varname_check_selftest: all ok"
exit "$fail"
