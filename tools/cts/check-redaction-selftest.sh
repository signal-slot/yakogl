#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# One of the AM62P GLES3 stage's tools' self-tests, on fixtures or a
# throwaway tree. Host only, no board.
# gate-row: row: tools   check-redaction-selftest.sh (the record redaction check on a throwaway tree)
# gate-row: run: no_board_env bash tools/cts/check-redaction-selftest.sh
#
# check-redaction-selftest.sh - tools/cts/check-redaction.py on a throwaway
# git repository in $TMPDIR (plan #388, criterion c7).
#
#   tools/cts/check-redaction-selftest.sh
#
# The classes the script adds to tools/redact-diff-scan.py (ipv6, usb-serial,
# ssh-host, each with its path:line and class checked), one inherited class
# (ipv4), the evasions the first version missed (a user@host split by
# adjacent empty quotes, quoted fragments, a quoted host, a quoted command
# word, an address and a serial split by quotes, $'...' quoting, an escaped
# @, a $VAR user before a literal host, a login given by -l), the masking,
# placeholders that must pass ($VAR, ${VAR}, <name>,
# example.invalid, the documentation ranges, ::1, 2001:db8::1, github.com,
# the same placeholders quoted, and an apostrophe in prose),
# the file-list mode, the default origin/main...HEAD range, a commit that
# only adds placeholders (exit 0), a range git cannot read (exit 2), and
# the tool's own two files scanned line by line (regex sources, comments
# and fixture-building lines included).
#
# The flagged values are made up and assembled at run time, so this file
# holds none of them as a literal (tools/release/redaction-scan.py scans the
# whole tree, this file included): the ssh forms that must be flagged are
# put together by concatenation, and the two placeholder lines that any
# credential or login scan would read as one are appended to the fixture at
# run time. Never put a real address, host name, serial or password here.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
S="$here/check-redaction.py"
T=$(mktemp -d "${TMPDIR:-$here}/check-redaction-selftest.XXXXXX")
trap 'rm -rf "$T"' EXIT

fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

# Made-up values, assembled so that no literal of them is in this file.
o10=10
# Each name is split by an empty variable or built around ${AT}: the
# scanner reads shell quoting away, so a "" or '' split no longer hides a
# value from it (that was the first version's gap), and a user written as
# a variable no longer hides the host after it.
E=""
AT="@"
PRIV4="${o10}.0.2.7"                        # a private address (RFC 5737's 192.0.2.7, first octet changed)
V6="fd00:${E}:1234:5:6:7"                   # a ULA address
LL6="fe80:${E}:7"                           # a link-local address
SER="ID_SERIAL_SHORT${E}=A1B2C3D4E5"        # a udev serial property
ISER="iSerial 3 ${E}FAKE0123456"            # an lsusb serial string
ULINK="usb-Fake_Bridge_Y_${E}ABCD1234-if00" # a usb-serial by-id link tail
SSHBAD="ssh root${AT}host-1.lab.invalid2"
SCPBAD="scp a.bin pi${AT}made-up-box:/x"
# Shell-quoting and other evasions, each one missed by the first version:
# the quotes, the escape or the placeholder user are all that hide the value.
QS1="ssh root''${AT}''made-up-box2"         # user@host split by adjacent empty quotes
QS2="scp x \"ro\"ot${AT}\"made-up-box3\":/y" # quoted fragments
QS3="ssh pi${AT}'made-up-box4'"             # a quoted host
QS4="s''sh pi${AT}made-up-box5"             # a quoted command word
QS5="addr ${o10}\".\"0.2'.7'"               # an address split by quotes
QS6="ID_SERIAL_SHORT${E}=\"A1B2\"'C3D4E5'"   # a serial split by quotes
QS7="ssh pi${AT}\$'made-up-box6'"           # ANSI-C quoting, $'...'
QS8="ssh root\\${AT}made-up-box7"            # an escaped @
QS9="ssh \$USER${AT}made-up-box8"            # a placeholder user, literal host
QS10="ssh -p 2222 -l root ${E}made-up-box9" # the login as -l, not user@
# Raspberry Pi board serial forms and a MAC address, assembled at run time.
H16="10000000${E}abcdef12"
PS1="Serial		: ${H16}"                   # /proc/cpuinfo
PS2="28:${H16:0:8}"                         # vcgencmd otp_dump serial row
PS3="console=tty1 serialno=${H16}"          # kernel command line
PS4="bcm2709.serial=0x${H16:8}"             # kernel command line, 0x form
MACB="smsc95xx.macaddr=dc:a6:${E}32:01:02:03" # the CM4's MAC on the command line
USR="us""er"; PWK="pass""word"

g() { git -C "$T/repo" -c user.name=t -c user.email=t@example.invalid "$@"; }
mkdir "$T/repo"
g init -q -b main
echo base > "$T/repo/f.txt"
g add -A; g commit -q -m base
g update-ref refs/remotes/origin/main HEAD

{
  echo "clean line"                          #  1
  echo "addr $PRIV4 here"                    #  2 ipv4
  echo "v6 $V6"                              #  3 ipv6
  echo "ll $LL6"                             #  4 ipv6
  echo "$SER"                                #  5 usb-serial
  echo "$ISER"                               #  6 usb-serial
  echo "link $ULINK"                         #  7 usb-serial
  echo "$SSHBAD"                             #  8 ssh-host
  echo "$SCPBAD"                             #  9 ssh-host
  echo "$QS1"                                # 10 ssh-host
  echo "$QS2"                                # 11 ssh-host
  echo "$QS3"                                # 12 ssh-host
  echo "$QS4"                                # 13 ssh-host
  echo "$QS5"                                # 14 ipv4
  echo "$QS6"                                # 15 usb-serial
  echo "$QS7"                                # 16 ssh-host
  echo "$QS8"                                # 17 ssh-host
  echo "$QS9"                                # 18 ssh-host
  echo "$QS10"                               # 19 ssh-host
  echo "$PS1"                                # 20 pi-serial
  echo "$PS2"                                # 21 pi-serial
  echo "$PS3"                                # 22 pi-serial
  echo "$PS4"                                # 23 pi-serial
  echo "$MACB"                               # 24 mac
} > "$T/repo/g.txt"
g add -A; g commit -q -m hits

run() { (cd "$T/repo" && python3 "$S" "$@"); }

# 1. The default range over the hits commit: exit 1, one line per class.
set +e; out=$(run 2>&1); rc=$?; set -e
[ "$rc" = 1 ] && ok "default range: exit 1" || bad "default range: rc=$rc, want 1"
chk() { # <line> <class>
  grep -q "^g.txt:$1: $2: " <<<"$out" && ok "g.txt:$1 $2" \
    || { bad "g.txt:$1 $2 missing"; echo "$out"; }
}
chk 2 ipv4; chk 3 ipv6; chk 4 ipv6
chk 5 usb-serial; chk 6 usb-serial; chk 7 usb-serial
chk 8 ssh-host; chk 9 ssh-host
chk 10 ssh-host; chk 11 ssh-host; chk 12 ssh-host; chk 13 ssh-host
chk 14 ipv4; chk 15 usb-serial
chk 16 ssh-host; chk 17 ssh-host; chk 18 ssh-host; chk 19 ssh-host
chk 20 pi-serial; chk 21 pi-serial; chk 22 pi-serial; chk 23 pi-serial
grep -q "^g.txt:24: " <<<"$out" && ok "g.txt:24 MAC address" || { bad "g.txt:24 MAC missing"; echo "$out"; }
grep -q "^g.txt:1:" <<<"$out" && bad "clean line flagged" || ok "clean line passes"

# 2. Nothing is printed in full.
leak=0
for v in "$PRIV4" "$V6" "$LL6" A1B2C3D4E5 FAKE0123456 "$ULINK" "$H16" "${H16:8}" "dc:a6:${E}32:01:02:03" host-1.lab.invalid2 made-up-box \
         made-up-box2 made-up-box3 made-up-box4 made-up-box5 made-up-box6 \
         made-up-box7 made-up-box8 made-up-box9 C3D4E5; do
  case "$out" in *"$v"*) leak=1 ;; esac
done
[ "$leak" = 0 ] && ok "matches are masked" || bad "a match is printed in full"

# 3. Placeholders: every line of the fixture must pass.
cat > "$T/repo/h.txt" <<'EOT'
ssh root@$BOARD_HOST
ssh "root"@"$BOARD_HOST"
ssh root''@''example.invalid
ssh pi@$'<board>'
ssh $USER@<board>
ssh "${U}"@"${BOARD_HOST}"
ssh -l root $BOARD_HOST
ssh -p 2222 -l "$U" "${BOARD_HOST}" 'uname -a'
the board's ssh login is root@<board>, isn't it
ssh torizon@<board>
ssh root@example.invalid
ssh git@github.com
addr 192.0.2.5 and 2001:db8::1 and ::1 and std::vector::new
token=$TOKEN
ID_SERIAL_SHORT=$SERIAL
ssh pi@$RETERMINAL_HOST
ssh "pi"@"${RETERMINAL_HOST}" 'uname -a'
RETERMINAL_UART=$RETERMINAL_UART RETERMINAL_CONSOLE_LOG=$RETERMINAL_CONSOLE_LOG
Serial		: 0000000000000000
Serial		: <serial>
28:00000000
console=tty1 serialno=<serial> serial=0x00000000
EOT
# The three placeholder lines this file must not hold as literals (a
# credential key with a value of its own, twice, and a login at a dotted
# address): the two PWK lines append a shell-variable value and an empty
# brace value, and the USR line an ssh to a documentation-range address.
printf '%s=$PW\n' "$PWK" >> "$T/repo/h.txt"
printf '%s=${BOARD_PW}\n' "$PWK" >> "$T/repo/h.txt"
printf 'ssh %s@192.0.2.9\n' "$USR" >> "$T/repo/h.txt"
set +e; out=$(run --files h.txt 2>&1); rc=$?; set -e
[ "$rc" = 0 ] && [ -z "$out" ] && ok "placeholders pass (--files mode)" \
  || { bad "placeholders: rc=$rc"; echo "$out"; }
set +e; out=$(run --files g.txt 2>/dev/null); rc=$?; set -e
[ "$rc" = 1 ] && ok "files mode flags g.txt" || bad "files mode: rc=$rc, want 1"

# 4. A commit that only adds placeholders: exit 0 over its range.
g add -A; g commit -q -m placeholders
set +e; out=$(run "HEAD~1...HEAD" 2>&1); rc=$?; set -e
[ "$rc" = 0 ] && ok "placeholder commit range clean" || { bad "range: rc=$rc"; echo "$out"; }

# 5. A range git cannot read: exit 2.
set +e; run "no-such-rev" >/dev/null 2>&1; rc=$?; set -e
[ "$rc" = 2 ] && ok "bad range: exit 2" || bad "bad range: rc=$rc, want 2"

# 6. The tool's own two files, line by line: every regex source, comment
# and fixture line must pass the tool itself. An earlier revision failed
# this with its own printf fixture line, where the host token read
# `192.0.2.9\n`, past the placeholder check; an earlier one failed the
# whole-tree scan with a committed fixture line assigning `password` a
# `$PW`-style value, which the release scan's password class reads. Never
# put such an assignment here as a literal.
for f in "$here/check-redaction.py" "$here/check-redaction-selftest.sh"; do
  set +e; out=$(python3 "$S" --files "$f" 2>&1); rc=$?; set -e
  [ "$rc" = 0 ] && ok "clean: $(basename "$f")" \
    || { bad "flags its own file: rc=$rc"; echo "$out"; }
done

# 7. A directory argument is scanned file by file, recursively.
mkdir -p "$T/dclean/a/b" "$T/ddirty/a/b" "$T/dempty"
echo "clean line" > "$T/dclean/a/b/x.txt"
echo "clean line" > "$T/ddirty/top.txt"
printf 'ok\ntail %s\n' "100.64.${E}1.2" > "$T/ddirty/a/b/y.log"
set +e; out=$(python3 "$S" "$T/dclean" 2>&1); rc=$?; set -e
[ "$rc" = 0 ] && [ -z "$out" ] && ok "clean directory: exit 0" || { bad "clean dir: rc=$rc"; echo "$out"; }
set +e; out=$(python3 "$S" "$T/dempty" 2>&1); rc=$?; set -e
[ "$rc" = 0 ] && ok "empty directory: exit 0" || bad "empty dir: rc=$rc"
set +e; out=$(python3 "$S" "$T/dclean" "$T/ddirty" 2>&1); rc=$?; set -e
[ "$rc" = 1 ] && grep -q "^$T/ddirty/a/b/y.log:2: " <<<"$out" \
  && ok "dirty nested file: exit 1 with path:line" || { bad "dirty dir: rc=$rc"; echo "$out"; }
echo "x $(printf '/dev/tty%s' "USB${E}0")" > "$T/ddirty/a/z.txt"
set +e; out=$(python3 "$S" "$T/ddirty" 2>&1); rc=$?; set -e
[ "$rc" = 1 ] && grep -q "^$T/ddirty/a/z.txt:1: " <<<"$out" \
  && ok "tty path in a directory: exit 1 with path:line" || { bad "tty dir: rc=$rc"; echo "$out"; }
ln -s "$T/ddirty" "$T/dclean/link"
set +e; python3 "$S" "$T/dclean" >/dev/null 2>&1; rc=$?; set -e
[ "$rc" = 0 ] && ok "symlinks are not followed" || bad "symlink followed: rc=$rc"
# (in the throwaway repository, as every range is: the range is git's)
set +e; run "$T/no-such-dir" >/dev/null 2>&1; rc=$?; set -e
[ "$rc" = 2 ] && ok "missing path stays a bad range: exit 2" || bad "missing path: rc=$rc"

# 8. An existing regular file given as a positional argument is scanned.
echo "clean line" > "$T/pclean.txt"
printf 'ok\nhost %s\n' "10.1.${E}2.3" > "$T/pdirty.txt"
set +e; out=$(python3 "$S" "$T/pclean.txt" 2>&1); rc=$?; set -e
[ "$rc" = 0 ] && [ -z "$out" ] && ok "clean file argument: exit 0" || { bad "clean file: rc=$rc"; echo "$out"; }
set +e; out=$(python3 "$S" "$T/pdirty.txt" 2>&1); rc=$?; set -e
[ "$rc" = 1 ] && grep -q "^$T/pdirty.txt:2: " <<<"$out" \
  && ok "file argument with an address: exit 1 with path:line" || { bad "dirty file: rc=$rc"; echo "$out"; }
set +e; out=$(python3 "$S" "$T/pclean.txt" "$T/ddirty" 2>&1); rc=$?; set -e
[ "$rc" = 1 ] && grep -q "^$T/ddirty/a/b/y.log:2: " <<<"$out" \
  && ok "file and directory in one call: exit 1" || { bad "file+dir: rc=$rc"; echo "$out"; }
set +e; out=$(python3 "$S" "$T/pclean.txt" "$T/dclean" 2>&1); rc=$?; set -e
[ "$rc" = 0 ] && ok "clean file and directory in one call: exit 0" || { bad "file+dir clean: rc=$rc"; echo "$out"; }

if [ "$fail" = 0 ]; then echo "check-redaction selftest: all ok"; else echo "check-redaction selftest: FAILED"; fi
exit "$fail"
