#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/env/gate-warm-check.sh on the fixtures of
# tools/testdata/gate_warm_check/, where deps.toml marks GAMMA job_built (the
# entry the environment step builds): a warm layout (exit 0, one line); GAMMA
# missing (an image older than the entry: a warning, exit 0); BETA missing
# (nothing builds it: an error, exit 1); no layout at all; an ENTRY that is
# no board-less entry and no deps.toml (exit 2); with --base-toml, an entry
# the change adds or moves told from the image's fault; gate.yml reading
# the marks from the tree, never a list of its own; and a merge to main that
# changes deps.toml starting the image job; and a cold machine; and a board's
# tree a gate row names (DEQP_STAGE1): a warning in a job, an error without a
# stamp in the image job, built by the image job and build-gate-image.sh.
#
# gate-row: row: tools   gate-warm-check.sh (warm, cold, a base's own entries; fixtures)
# gate-row: run: bash tools/env/gate_warm_check_selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
check_sh=$here/gate-warm-check.sh
fix=$here/../testdata/gate_warm_check
tmp=$(mktemp -d) || exit 2
trap 'rm -rf "$tmp"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; [ -z "${2-}" ] || printf '%s\n' "$2"; fail=1; }
has() { # <what> <expected substring> <text>
  case "$3" in *"$2"*) ok "$1" ;; *) bad "$1: wanted '$2' in:" "$3" ;; esac
}
hasnt() { # <what> <unwanted substring> <text>
  case "$3" in *"$2"*) bad "$1: did not want '$2' in:" "$3" ;; *) ok "$1" ;; esac
}
run() { # <layout> [deps.toml [ARG...]]: sets out, rc, sum
  local layout=$1 toml=${2-$fix/deps.toml}
  shift; [ $# -gt 0 ] && shift
  : > "$tmp/summary.md"
  out=$(env -u CCFARM_DEPS_DIR CONNECTED_DEPS_DIR="$layout" DEPS_TOML="$toml" \
    GITHUB_STEP_SUMMARY="$tmp/summary.md" "$check_sh" "$@" 2>&1)
  rc=$?
  sum=$(cat "$tmp/summary.md")
}
# A layout where every entry the image prepares is present (made here: the
# markers are empty files, the fixture's deps.toml names them).
layout() {
  rm -rf "${tmp:?}/$1"
  mkdir -p "$tmp/$1/alpha" "$tmp/$1/beta/bin" "$tmp/$1/gamma"
  touch "$tmp/$1/alpha/ready" "$tmp/$1/beta/bin/beta" "$tmp/$1/gamma/ready"
}

# 1. warm: exit 0, one line, no summary
layout warm
start=$(date +%s)
run "$tmp/warm"
took=$(($(date +%s) - start))
[ "$rc" = 0 ] && ok "warm: exit 0" || bad "warm: exit $rc, wanted 0" "$out"
[ "$(printf '%s\n' "$out" | wc -l)" = 1 ] && ok "warm: one line" || bad "warm: wanted one line" "$out"
has "warm: counts five entries (the board's left out)" "all 5 entries" "$out"
[ -z "$sum" ] && ok "warm: no summary" || bad "warm: wrote a summary" "$sum"
[ "$took" -lt 10 ] && ok "warm: ${took} s (< 10 s)" || bad "warm: took ${took} s"

# 2. the step's own entry missing (the image is older than it): a warning, exit 0
layout old
rm "$tmp/old/gamma/ready"
run "$tmp/old"
[ "$rc" = 0 ] && ok "older image: exit 0 (the step builds it)" || bad "older image: exit $rc, wanted 0" "$out"
has "older image: ::warning:: names GAMMA and its path" \
  "::warning title=gate image older than its entries::GAMMA is missing ($tmp/old/gamma/ready)" "$out"
hasnt "older image: no ::error::" "::error" "$out"
has "older image: names the cause" "refresh: main" "$out"
has "older image: step summary lists GAMMA" "- \`GAMMA\`: \`$tmp/old/gamma/ready\`" "$sum"

# 3. an entry nothing in the job builds: an error, exit 1
layout cold
rm "$tmp/cold/beta/bin/beta"
run "$tmp/cold"
[ "$rc" = 1 ] && ok "cold: exit 1" || bad "cold: exit $rc, wanted 1" "$out"
has "cold: ::error:: names BETA and its path" \
  "::error title=cold gate machine::BETA is missing: expected $tmp/cold/beta/bin/beta" "$out"
[ "$(printf '%s\n' "$out" | grep -c '::error')" = 1 ] && ok "cold: one ::error:: line" ||
  bad "cold: wanted one ::error:: line" "$out"
has "cold: the image's fault" "the image's fault" "$out"
hasnt "cold: no warning" "::warning" "$out"
case "$out" in *ALPHA*|*GAMMA*|*BOARD_ONLY*) bad "cold: names an entry that is not missing" "$out" ;;
  *) ok "cold: names no other entry" ;; esac
has "cold: step summary lists BETA" "- \`BETA\`: \`$tmp/cold/beta/bin/beta\`" "$sum"

# 4. both kinds: exit 1, a warning for GAMMA and an error for BETA
rm "$tmp/cold/gamma/ready"
run "$tmp/cold"
[ "$rc" = 1 ] && ok "both: exit 1" || bad "both: exit $rc, wanted 1" "$out"
has "both: GAMMA a warning" "::warning title=gate image older than its entries::GAMMA" "$out"
has "both: BETA an error" "::error title=cold gate machine::BETA" "$out"

# 5. no layout at all: three errors (ALPHA, BETA, SCRATCH), one warning (GAMMA)
run "$tmp/nowhere"
[ "$rc" = 1 ] && ok "no layout: exit 1" || bad "no layout: exit $rc, wanted 1" "$out"
[ "$(printf '%s\n' "$out" | grep -c '::error')" = 3 ] && ok "no layout: three ::error:: lines" ||
  bad "no layout: wanted three ::error:: lines" "$out"
has "no layout: one built in the job" "1 of 5 entries are missing" "$out"

# 6. an ENTRY that is not a board-less entry: exit 2 (a workflow file from
# before the marks passes its list as ENTRY...)
run "$tmp/warm" "$fix/deps.toml" GAMMA NOSUCH BOARD_ONLY
[ "$rc" = 2 ] && ok "bad ENTRY: exit 2" || bad "bad ENTRY: exit $rc, wanted 2" "$out"
has "bad ENTRY: named" "NOSUCH BOARD_ONLY: not a board-less entry" "$out"

# 7. no deps.toml: exit 2, a clear message
run "$tmp/warm" "$tmp/no-such/deps.toml"
[ "$rc" = 2 ] && ok "no deps.toml: exit 2" || bad "no deps.toml: exit $rc, wanted 2" "$out"
has "no deps.toml: says so" "no readable deps.toml at $tmp/no-such/deps.toml" "$out"

# 8. ENTRY... are job-built too: BETA named (a workflow file's own list) is a warning
layout named
rm "$tmp/named/beta/bin/beta"
run "$tmp/named" "$fix/deps.toml" BETA
[ "$rc" = 0 ] && ok "named ENTRY: exit 0 (built in the job)" || bad "named ENTRY: exit $rc, wanted 0" "$out"
has "named ENTRY: BETA a warning" "::warning title=gate image older than its entries::BETA" "$out"

# 9. --base-toml: BETA, which the change adds and nothing builds, is the change's
# to fix (exit 1, named as such); GAMMA, added and marked, stays a warning
layout added
rm "$tmp/added/beta/bin/beta" "$tmp/added/gamma/ready"
run "$tmp/added" "$fix/deps.toml" --base-toml "$fix/base-deps.toml"
[ "$rc" = 1 ] && ok "added: exit 1" || bad "added: exit $rc, wanted 1" "$out"
has "added: ::error:: names BETA as the change's" \
  "::error title=entry the image lacks::BETA is added by this change" "$out"
has "added: says to mark it" "Mark each \`job_built = true\`" "$out"
hasnt "added: not the image's fault" "the image's fault" "$out"
has "added: GAMMA (marked) a warning" "::warning title=gate image older than its entries::GAMMA" "$out"
has "added: step summary lists BETA" "- \`BETA\`: \`$tmp/added/beta/bin/beta\`" "$sum"
# an entry the change moves to a new marker counts as the change's too
layout moved
rm "$tmp/moved/alpha/ready"
run "$tmp/moved" "$fix/deps.toml" --base-toml "$fix/base-deps.toml"
[ "$rc" = 1 ] && has "moved: ALPHA (a new marker) is the change's" \
  "::error title=entry the image lacks::ALPHA" "$out" || bad "moved: exit $rc, wanted 1" "$out"
# an entry the base has at the same marker is the image's fault
layout same
rm "$tmp/same/beta/bin/beta"
run "$tmp/same" "$fix/deps.toml" --base-toml "$fix/deps.toml"
[ "$rc" = 1 ] && has "same marker in the base: the image's fault" \
  "::error title=cold gate machine::BETA" "$out" || bad "same: exit $rc, wanted 1" "$out"
# a warm layout passes with a base too, and an unreadable base is exit 2
run "$tmp/warm" "$fix/deps.toml" --base-toml "$fix/base-deps.toml"
[ "$rc" = 0 ] && ok "warm with a base: exit 0" || bad "warm with a base: exit $rc" "$out"
run "$tmp/warm" "$fix/deps.toml" --base-toml "$tmp/no-such-base.toml"
[ "$rc" = 2 ] && has "no base file: exit 2, says so" "--base-toml needs a readable file" "$out" ||
  bad "no base file: exit $rc, wanted 2" "$out"

# 10. gate.yml keeps no list of its own: its warm checks and builds read the
# marks of the tree being tested (a workflow file older than the tree then
# cannot disagree with it, Land #26259), and the real deps.toml's marks load
# The environment steps live in one composite action (gate-env), shared by
# gate.yml and main-watch.yml; the checks read the workflow and the action.
gy=$tmp/gate-yml
cat "$here/../../.github/workflows/gate.yml" "$here/../../.github/actions/gate-env/action.yml" > "$gy"
gate=$(cat "$gy")
hasnt "gate.yml: no GATE_STEP_BUILDS list" "GATE_STEP_BUILDS" "$gate"
grep -q 'deps-env\.sh --build ' "$gy" && bad "gate.yml: a --build with its own names" "$(grep -n 'deps-env\.sh --build ' "$gy")" ||
  ok "gate.yml: no --build with its own names"
[ "$(grep -c 'tools/cts/deps-env\.sh --build-job$' "$here/../../.github/actions/gate-env/action.yml")" -eq 1 ] &&
  [ "$(grep -c 'uses: \./\.github/actions/gate-env$' "$here/../../.github/workflows/gate.yml")" -ge 2 ] &&
  ok "gate.yml: check and image build the marked entries through the one action" ||
  bad "gate.yml: check and image must both use the action, which holds --build-job"
# every call passes options with a quoted value each (--base-toml,
# --stamp), never an entry name of its own
calls=$(grep -E '^[^#]*tools/env/gate-warm-check\.sh' "$gy")
[ -n "$calls" ] &&
  ! grep -Evq 'tools/env/gate-warm-check\.sh( --[a-z-]+ "[^"]*")*$' <<<"$calls" &&
  ok "gate.yml: the warm check is given no list" || bad "gate.yml: the warm check is given a list" "$(grep -n gate-warm-check.sh "$gy")"
run "$tmp/warm" "$here/../cts/deps.toml"
[ "$rc" != 2 ] && ok "the real deps.toml's job_built marks load" || bad "the real deps.toml: exit 2" "$out"

# 11. a push to main whose landings change deps.toml makes the image's next
# generation (job `image`), so that a job-built entry it adds is missing only
# until that generation, not until the nightly (plan #374). A push whose
# landings change runner-update.sh does the same (push_range_selftest.py), so
# that a fix of the runner's update reaches the machines at once, and another
# push makes none. The workflow is read as YAML-ish text: python3 has no YAML
# parser in its standard library.
wf=$here/../../.github/workflows/gate.yml
out=$(python3 -I - "$wf" 2>&1 <<'PY'
import re, sys
s = open(sys.argv[1]).read()
def job(name):
    m = re.search(rf"^  {name}:\n((?:    .*\n|\n)+)", s, re.M)
    assert m, f"no job {name}"
    return m.group(1)
image = job("image")
cond = re.search(r"^    if: (.*)$", image, re.M).group(1)
assert re.search(r"^    needs: push-range$", image, re.M), "job image does not wait for push-range"
for part in ("github.event_name != 'pull_request'", "github.ref == 'refs/heads/main'", "!cancelled()",
             "(github.event_name != 'push' || needs.push-range.outputs.deps != 'false')"):
    assert part in cond, f"job image's condition lacks {part}: {cond}"
rng = job("push-range")
assert "deps: ${{ steps.range.outputs.deps }}" in rng and "tools/ci/push_range.py" in rng, "push-range gives no deps"
PY
) && ok "gate.yml: a push to main makes an image when its landings change deps.toml, and only then" ||
  bad "gate.yml: job image on a push to main" "$out"

# 10. cold machine: the job-built entries (ALPHA BETA GAMMA named) all missing
# are refused at once, each named with the generation; one missing is allowed
layout none3
rm -f "$tmp/none3/alpha/ready" "$tmp/none3/beta/bin/beta" "$tmp/none3/gamma/ready"
run "$tmp/none3" "$fix/deps.toml" ALPHA BETA GAMMA
[ "$rc" = 1 ] && ok "cold machine, all missing: exit 1" || bad "cold machine, all missing: exit $rc, wanted 1" "$out"
for e in ALPHA BETA GAMMA; do
  has "cold machine: names $e" "::error title=cold gate machine::$e is missing" "$out"
done
has "cold machine: generation unknown" "generation unknown" "$out"
hasnt "cold machine: nothing is left to build" "::warning" "$out"
has "cold machine: summary lists ALPHA" "- \`ALPHA\`" "$sum"
layout stamped3
rm -f "$tmp/stamped3/alpha/ready" "$tmp/stamped3/beta/bin/beta" "$tmp/stamped3/gamma/ready"
echo "abc123 deps.toml=x" > "$tmp/stamped3/.gate-generation"
run "$tmp/stamped3" "$fix/deps.toml" ALPHA BETA GAMMA
has "cold machine: generation of the stamp named" "generation abc123" "$out"
# an entry nothing builds, missing on a cold machine, is named too
layout cold_all
rm -f "$tmp/cold_all/alpha/ready" "$tmp/cold_all/beta/bin/beta" "$tmp/cold_all/gamma/ready"
run "$tmp/cold_all" "$fix/deps.toml" ALPHA
[ "$rc" = 1 ] && ok "cold machine, BETA too: exit 1" || bad "cold machine, BETA too: exit $rc, wanted 1" "$out"
has "cold machine: still names ALPHA" "::error title=cold gate machine::ALPHA is missing" "$out"
has "cold machine: names BETA, which nothing builds" "::error title=cold gate machine::BETA is missing" "$out"
run "$tmp/cold_all" "$fix/deps.toml" ALPHA --base-toml "$fix/base-deps.toml"
[ "$rc" = 2 ] && ok "an option after an ENTRY is refused: exit 2" || bad "option after ENTRY: exit $rc" "$out"
run "$tmp/cold_all" "$fix/deps.toml" --base-toml "$fix/base-deps.toml" ALPHA
has "cold machine with a base: names the change's own BETA" "::error title=entry the image lacks::BETA" "$out"
layout one3
rm "$tmp/one3/gamma/ready"
run "$tmp/one3" "$fix/deps.toml" ALPHA BETA GAMMA
[ "$rc" = 0 ] && ok "one of three missing: allowed" || bad "one of three missing: exit $rc, wanted 0" "$out"
has "one of three missing: a warning" "::warning title=gate image older than its entries::GAMMA" "$out"
layout all3
run "$tmp/all3" "$fix/deps.toml" ALPHA BETA GAMMA
[ "$rc" = 0 ] && ok "none missing: allowed" || bad "none missing: exit $rc, wanted 0" "$out"

# 12. a board's tree a gate row names: DEQP_STAGE1 is one of check.sh's
# ROW_PATHS, and is in the image beside the board-less entries. A job warns
# and goes ahead; the image job (--stamp) fails and stamps nothing.
cp "$fix/deps.toml" "$tmp/rows.toml"
cat >> "$tmp/rows.toml" <<'EOF'

[[dep]]
name = "DEQP_STAGE1"
path = "stage1"
marker = "stage1/lib.a"
board = "imx8mp"
EOF
layout rows
run "$tmp/rows" "$tmp/rows.toml"
[ "$rc" = 0 ] && ok "row's tree missing, a job: exit 0" || bad "row's tree missing: exit $rc, wanted 0" "$out"
has "row's tree missing: a warning names it" \
  "::warning title=gate image lacks a row's tree::DEQP_STAGE1 is missing ($tmp/rows/stage1/lib.a)" "$out"
has "row's tree missing: in the step summary" "- \`DEQP_STAGE1\`: \`$tmp/rows/stage1/lib.a\`" "$sum"
hasnt "row's tree missing: a board entry no row names is not" "BOARD_ONLY" "$out"
run "$tmp/rows" "$tmp/rows.toml" --stamp c0ffee
[ "$rc" = 1 ] && ok "row's tree missing, the image job: exit 1" || bad "row's tree, --stamp: exit $rc, wanted 1" "$out"
has "row's tree missing, the image job: an error" "::error title=gate image lacks a row's tree::DEQP_STAGE1" "$out"
[ ! -e "$tmp/rows/.gate-generation" ] && ok "row's tree missing: no stamp" || bad "row's tree missing: stamped"
mkdir -p "$tmp/rows/stage1" && touch "$tmp/rows/stage1/lib.a"
run "$tmp/rows" "$tmp/rows.toml" --stamp c0ffee
[ "$rc" = 0 ] && [ -e "$tmp/rows/.gate-generation" ] && ok "row's tree there: stamped" ||
  bad "row's tree there, --stamp: exit $rc" "$out"
hasnt "row's tree there: nothing named" "DEQP_STAGE1" "$out"

# 13. the image makes the row's tree: the image job (the action, before its
# warm check) and build-gate-image.sh, which fails when it cannot. For now the
# full run on main builds it too (the input board-trees, issue #33911): the
# nightly and a dispatch on main, no other run
act=$here/../../.github/actions/gate-env/action.yml
out=$(python3 -I - "$act" 2>&1 <<'PY'
import re, sys
steps = re.split(r"^    - name: ", open(sys.argv[1]).read(), flags=re.M)[1:]
def cond(s):
    return re.search(r"^      if: (.*)$", s, re.M).group(1)
calls = [i for i, s in enumerate(steps) if re.search(r"^[^#\n]*tools/cts/deps-env\.sh --build-image( \|\|)?$", s, re.M)]
build = [i for i in calls if cond(steps[i]) == "inputs.warm-check == 'after'"]
full = [i for i in calls if cond(steps[i]) == "inputs.warm-check != 'after' && inputs.board-trees == 'true'"]
stamp = [i for i, s in enumerate(steps) if "gate-warm-check.sh --stamp" in s]
assert len(build) == 1 and len(stamp) == 1 and build[0] < stamp[0], "no --build-image step before the stamp"
assert len(full) == 1 and len(calls) == 2, "--build-image runs under another condition"
warm = [i for i, s in enumerate(steps) if "--base-toml" in s]
assert len(warm) == 1 and warm[0] < full[0], "the full run's --build-image comes before the warm check"
PY
) && ok "the image job builds the rows' trees before it stamps, a job that checks only with board-trees" ||
  bad "gate-env: --build-image" "$out"
out=$(python3 -I - "$act" "$wf" "${wf%/*}/main-watch.yml" 2>&1 <<'PY'
import re, sys
act, gate, watch = (open(p).read() for p in sys.argv[1:])
inp = re.search(r"^  board-trees:\n((?:    .*\n)+)", act, re.M).group(1)
assert "default: 'false'" in inp, "board-trees is not off by default"
given = re.findall(r"^ +board-trees: (.*)$", gate, re.M)
assert given == ["${{ (github.event_name == 'schedule' || github.event_name == 'workflow_dispatch') "
                 "&& github.ref == 'refs/heads/main' }}"], f"gate.yml gives board-trees: {given}"
check = re.search(r"^  check:\n((?:    .*\n|\n)+)", gate, re.M).group(1)
assert check.index("board-trees: ") < check.index("tools/check.sh 2>&1"), "not before check.sh, in job check"
assert "board-trees" not in watch, "main-watch.yml gives board-trees"
PY
) && ok "gate.yml: only the nightly and a dispatch on main build the rows' trees in job check, before check.sh" ||
  bad "gate.yml: board-trees" "$out"
# build-gate-image.sh on a tree of stand-ins: its calls, and a failed
# --build-image failing it
img=$tmp/image
mkdir -p "$img/tools/env" "$img/tools/cts"
cp "$here/build-gate-image.sh" "$img/tools/env/"
printf '#!/bin/sh\nexit 0\n' > "$img/tools/setup-gate-host.sh"
cat > "$img/tools/cts/deps-env.sh" <<'EOF'
#!/bin/sh
echo "$*" >> "$IMG/calls"
case ${1-} in
  --layout) echo "$IMG/layout" ;;
  "") echo "PVR_FW_BLOB=$IMG/layout/blob.h" ;;
  --build-image) exit "${STAGE_RC:-0}" ;;
esac
EOF
chmod +x "$img/tools/setup-gate-host.sh" "$img/tools/cts/deps-env.sh"
: > "$img/blob"
out=$(IMG=$img "$img/tools/env/build-gate-image.sh" --pvr-fw-blob "$img/blob" 2>&1); rc=$?
[ "$rc" = 0 ] && grep -qx -- --build-image "$img/calls" && ok "build-gate-image.sh builds the rows' trees" ||
  bad "build-gate-image.sh: exit $rc, calls: $(cat "$img/calls")" "$out"
out=$(IMG=$img STAGE_RC=1 "$img/tools/env/build-gate-image.sh" --pvr-fw-blob "$img/blob" 2>&1); rc=$?
[ "$rc" != 0 ] && ok "build-gate-image.sh fails when a row's tree is not made" ||
  bad "build-gate-image.sh passed without the row's tree" "$out"

if [ "$fail" = 0 ]; then echo "gate_warm_check_selftest: PASS"; else echo "gate_warm_check_selftest: FAIL"; fi
exit "$fail"
