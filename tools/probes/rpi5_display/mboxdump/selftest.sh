#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/probes/rpi5_display/mboxdump/fixtures/**
# gate-reads: tools/probes/rpi5_display/mboxdump/mboxdump.py
# Self-test of mboxdump.py against the fixtures next to it.
# grep_text <text> <grep argument>...: grep over <text>, given to grep as a
# here-document. Through a pipe (printf ... | grep -q), a grep that stops at
# its first match leaves printf writing to a closed pipe: "write error:
# Broken pipe" on stderr, or a false status under pipefail. POSIX sh has no
# here-string.
grep_text() {
  _grep_text=$1
  shift
  grep "$@" <<GREP_TEXT_EOF
$_grep_text
GREP_TEXT_EOF
}
d=$(cd "$(dirname "$0")" && pwd)
f=$d/fixtures
n=0
bad=0

chk() { # name want_status want_text args...
	name=$1
	st=$2
	txt=$3
	shift 3
	n=$((n + 1))
	out=$(python3 -I "$d/mboxdump.py" "$@" 2>&1)
	rc=$?
	if [ "$rc" = "$st" ] && grep_text "$out" -qF -- "$txt"; then
		echo "ok   $name"
	else
		echo "FAIL $name (rc=$rc want $st, text '$txt')"
		echo "$out"
		bad=$((bad + 1))
	fi
}

chk help 0 "Input format" --help
chk answered 0 "bus_addr=0x3e000000 size=0xbd0800" "$f/allocate_answered.hex"
chk answered-clean 0 "0 flag(s)" "$f/allocate_answered.hex"
chk unanswered 0 "not answered (response bit clear)" "$f/allocate_unanswered.hex"
chk unanswered-strict 1 "1 flag(s)" --strict "$f/allocate_unanswered.hex"
chk short 0 "answered short: 4 of 8 bytes" "$f/allocate_short.hex"
chk truncated 2 "only 6 words given" "$f/truncated.hex"
chk badhex 2 "bad hex word" "$f/badhex.hex"
chk throttle 0 "throttled=0x50005(undervoltage,throttled,undervoltage-seen" "$f/multi_throttle.hex"
chk bare-hex 0 "FRAMEBUFFER_SET_DEPTH" "$f/multi_throttle.hex"
chk two-buffers 0 "buffer 1:" "$f/allocate_answered.hex" "$f/multi_throttle.hex"

n=$((n + 1))
if python3 -I "$d/mboxdump.py" </dev/null >/dev/null 2>&1; then
	echo "FAIL empty input accepted"
	bad=$((bad + 1))
else
	echo "ok   empty input rejected"
fi

echo "$n of $n checks, $bad failed"
[ "$bad" = 0 ]
