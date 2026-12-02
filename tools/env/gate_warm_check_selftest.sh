#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/env/gate-warm-check.sh on the fixtures in
# tools/testdata/gate_warm_check/: a warm tree, a tree missing one entry, a
# missing deps.toml.

set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
chk=$here/gate-warm-check.sh
fx=$here/../testdata/gate_warm_check
work=$(mktemp -d "${TMPDIR:-/tmp}/gate_warm_check_selftest.XXXXXX") || exit 1
trap 'rm -rf -- "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

out=$(GATE_WARM_LAYOUT=$fx/warm "$chk" "$fx/deps.toml" 2>&1); rc=$?
if [ $rc -eq 0 ] && [[ $out == *warm* ]] && [ "$(wc -l <<<"$out")" -eq 1 ]; then ok "warm tree: exit 0, one line"; else bad "warm tree: rc=$rc $out"; fi

cp -r "$fx/warm" "$work/cold"
rm "$work/cold/mp2-qemu/bin/qemu-system-aarch64"
out=$(GITHUB_STEP_SUMMARY=$work/sum GATE_WARM_LAYOUT=$work/cold "$chk" "$fx/deps.toml" 2>&1); rc=$?
if [ $rc -eq 1 ] && [[ $out == ::error::*MP2_QEMU*"$work/cold/mp2-qemu/bin/qemu-system-aarch64"* ]] \
  && [[ $out != *HOST_DEQP_CTS* ]] && grep -q MP2_QEMU "$work/sum"; then
  ok "one entry missing: exit 1, named with its path, summary written"
else bad "missing entry: rc=$rc $out"; fi

out=$(GATE_WARM_LAYOUT=$fx/warm "$chk" "$work/none.toml" 2>&1); rc=$?
if [ $rc -eq 2 ] && [[ $out == *"no readable deps.toml"* ]]; then ok "missing deps.toml: exit 2 with a message"; else bad "no toml: rc=$rc $out"; fi

[ $fail -eq 0 ] && echo "gate_warm_check_selftest: all ok"
exit $fail
