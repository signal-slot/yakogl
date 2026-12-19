#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# am62p-ramlog install.sh / undo.sh against a fake boot directory: the
# reservation names the given address and size, a second install changes
# nothing, undo gives back the original bytes, a missing address or size is
# refused. A fake dtc stands in for the compiler.
#
# The AM62P RAM-ring reservation (am62p-ramlog/install.sh and undo.sh) on a
# fake boot directory: the overlay names the given region, a second install
# changes nothing, undo restores the bytes, a missing address or size is refused.
# gate-row: row: tools   selftest_am62p_ramlog_reserve.sh (the AM62P RAM-ring reservation install/undo on a fake boot directory)
# gate-row: run: selftest_row tools/cts/selftest_am62p_ramlog_reserve.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)/am62p-ramlog
work=$(mktemp -d "${TMPDIR:-/tmp}/am62p-ramlog.XXXXXX")
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
cat >"$work/dtc" <<'SH'
#!/bin/sh
# fake dtc: copy the source to the -o file
while [ $# -gt 0 ]; do case $1 in -o) out=$2; shift 2;; -*) shift;; *) in=$1; shift;; esac; done
cp "$in" "$out"
SH
chmod +x "$work/dtc"
export DTC=$work/dtc

snap() { (cd "$1" && find . -type f | sort | xargs -r sha256sum; find . -type d | sort); }
run() { AM62P_BOOT_DIR=$1 "${@:2}"; }

for case_ in with-txt no-txt no-overlays-dir; do
	b=$work/$case_; mkdir -p "$b"
	case $case_ in
	with-txt) mkdir "$b/overlays"; echo x >"$b/overlays/other.dtbo"
		printf 'fdt_overlays=a.dtbo b.dtbo\nother=1' >"$b/overlays.txt" ;;
	no-txt) mkdir "$b/overlays" ;;
	esac
	echo kept >"$b/Image"
	snap "$b" >"$work/orig"
	run "$b" "$here/install.sh" --addr 0x9c000000 --size 0x400000 >/dev/null
	grep -q 'yakogl-ramlog@9c000000' "$b/overlays/yakogl-ramlog.dts" || fail "$case_: address not in overlay"
	grep -q 'reg = <0x0 0x9c000000 0x0 0x400000>;' "$b/overlays/yakogl-ramlog.dts" || fail "$case_: reg wrong"
	grep -q '^fdt_overlays=.*yakogl-ramlog.dtbo' "$b/overlays.txt" || fail "$case_: not listed"
	[ -s "$b/overlays/yakogl-ramlog.dtbo" ] || fail "$case_: no dtbo"
	snap "$b" >"$work/one"
	run "$b" "$here/install.sh" --addr 0x9c000000 --size 0x400000 >/dev/null
	snap "$b" >"$work/two"
	cmp -s "$work/one" "$work/two" || fail "$case_: second install changed files"
	if [ "$case_" = with-txt ]; then
		grep -qx 'fdt_overlays=a.dtbo b.dtbo yakogl-ramlog.dtbo' "$b/overlays.txt" || fail "with-txt: line not extended"
	fi
	run "$b" "$here/undo.sh" >/dev/null
	snap "$b" >"$work/after"
	cmp -s "$work/orig" "$work/after" || fail "$case_: undo did not restore the tree"
	run "$b" "$here/undo.sh" >/dev/null   # idempotent
done
cmp -s <(printf 'fdt_overlays=a.dtbo b.dtbo\nother=1') "$work/with-txt/overlays.txt" || fail "overlays.txt bytes differ"

b=$work/refuse; mkdir -p "$b"
for args in "" "--addr 0x9c000000" "--size 0x400000" "--addr 0x9c000000 --size 0" "--addr zz --size 0x1000" "--addr 0x9c000001 --size 0x1000"; do
	# shellcheck disable=SC2086
	if run "$b" "$here/install.sh" $args >/dev/null 2>&1; then fail "install accepted: '$args'"; fi
done
[ -z "$(ls -A "$b")" ] || fail "a refused install wrote files"
echo "selftest_am62p_ramlog_reserve: ok"
