#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/mali/snir_pairs.sh with a stubbed shim, nir_refs.sh and cargo: it
# fails and names the shim when there is none, fails on 0 pairs, and a run
# that measures pairs leaves no .nir.sha in tools/mali/testdata.
#
# tools/mali/snir_pairs.sh: fails with a message on a missing shim or 0
# pairs, and leaves no .nir.sha in tools/mali/testdata (stubs, no cargo).
# gate-row: row: tools   mali snir_pairs.sh loud-failure self-test
# gate-row: run: tools/mali/snir_pairs-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/snir-pairs-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
checks_sites check
failed=0
check() {
  checks_ran
  if [ "$2" = ok ]; then echo "  ok    $1"; else failed=$((failed + 1)); echo "  FAIL  $1"; fi
}
mkdir -p "$tmp/bin" "$tmp/shim/inst/lib64" "$tmp/empty"
: >"$tmp/shim/inst/lib64/libpanfrost_noop_drm_shim.so"
printf '#!/bin/sh\necho "test result: ok. stub cargo"\n' >"$tmp/bin/cargo"
# stub nir_refs: writes one pair's text (and its sha into --sha-dir) unless NONE=1
cat >"$tmp/nir_refs" <<'S'
#!/bin/sh
while [ $# -gt 0 ]; do case $1 in --texts) t=$2; shift 2;; --sha-dir) s=$2; shift 2;; *) shift;; esac; done
[ -n "${NONE:-}" ] && { echo "0 written, 0 unchanged, 0 no draw, 0 errors"; exit 0; }
mkdir -p "$t/p1" "$s"; : >"$t/p1/vs.ssa.nir"; : >"$s/p1.nir.sha"
echo "1 written, 0 unchanged, 0 no draw, 0 errors"
S
chmod +x "$tmp/bin/cargo" "$tmp/nir_refs"
run() { env PATH="$tmp/bin:$PATH" SNIR_PAIRS_NIR_REFS="$tmp/nir_refs" MESA_SHIM_WORK= CONNECTED_DEPS_DIR= "$HERE/snir_pairs.sh" "$@" 2>&1; }
before=$(cd "$HERE/.." && git status --porcelain --untracked-files=all -- mali/testdata | sort)

out=$(run --build-dir "$tmp/empty"); rc=$?
check "missing shim: non-zero" "$([ $rc -ne 0 ] && echo ok)"
check "missing shim: names the shim and its command" "$(case $out in *libpanfrost_noop_drm_shim*drm_shim_ref.sh*) echo ok;; esac)"
out=$(NONE=1 run --build-dir "$tmp/shim"); rc=$?
check "0 pairs: non-zero" "$([ $rc -ne 0 ] && echo ok)"
check "0 pairs: says so" "$(case $out in *"pairs: 0"*) echo ok;; esac)"
out=$(run --build-dir "$tmp/shim"); rc=$?
check "pairs measured: exit 0" "$([ $rc -eq 0 ] && echo ok)"
after=$(cd "$HERE/.." && git status --porcelain --untracked-files=all -- mali/testdata | sort)
check "no .nir.sha left in tools/mali/testdata" "$([ "$before" = "$after" ] && echo ok)"

if ! checks_end || [ "$failed" -ne 0 ]; then
  echo "snir_pairs-selftest: $failed checks failed" >&2
  exit 1
fi
echo "snir_pairs-selftest: all checks passed"
