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
# changes deps.toml starting the image job alone; and gate_generations.py
# counting the green image job of a run still going (a local server stands
# for the API).
#
# gate-row: row: tools   gate-warm-check.sh (warm, cold, a base's own entries, gate_generations.py; fixtures)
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

# 9b. gate_generations.py counts the green image job of a run that is still
# going (the nightly's check job runs hours after its image job ended green):
# a local server stands for the API, and answers a request filtered to
# finished runs without that run, as GitHub does. With the filter the
# answer was the older, unstamped job: the generation unknown.
head=$(git -C "$here" rev-parse HEAD 2>/dev/null) || head=
if [ -n "$head" ] && python3 -I "$here/gate_generations.py" --stamps "$head" >/dev/null 2>&1; then
  python3 -I - "$tmp/api-port" "$head" <<'PY' &
import http.server, json, sys
head = sys.argv[2]
runs = [{"id": 10, "event": "schedule", "status": "in_progress", "head_sha": head},
        {"id": 11, "event": "workflow_dispatch", "status": "completed", "head_sha": head},
        {"id": 12, "event": "schedule", "status": "completed", "head_sha": "0" * 40}]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if "/actions/workflows/gate.yml/runs" in self.path:
            want = "completed" if "status=completed" in self.path else None
            body = {"workflow_runs": [r for r in runs if want in (None, r["status"])]}
        elif "/actions/runs/10/" in self.path:
            body = {"jobs": [{"name": "image", "conclusion": "success"},
                             {"name": "check", "conclusion": None}]}
        elif "/actions/runs/" in self.path:
            body = {"jobs": [{"name": "image", "conclusion": "success"}]}
        else:
            self.send_error(404); return
        data = json.dumps(body).encode()
        self.send_response(200); self.send_header("Content-Length", str(len(data)))
        self.end_headers(); self.wfile.write(data)
    def log_message(self, *a): pass
s = http.server.HTTPServer(("127.0.0.1", 0), H)
open(sys.argv[1] + ".tmp", "w").write(str(s.server_address[1]))
__import__("os").rename(sys.argv[1] + ".tmp", sys.argv[1])
s.serve_forever()
PY
  api_pid=$!
  for _ in $(seq 50); do [ -s "$tmp/api-port" ] && break; sleep 0.1; done
  gens=$(GITHUB_API_URL="http://127.0.0.1:$(cat "$tmp/api-port" 2>/dev/null)" GITHUB_REPOSITORY=o/r \
    GITHUB_TOKEN=fixture timeout 60 python3 -I "$here/gate_generations.py" 2>&1)
  grc=$?
  kill "$api_pid" 2>/dev/null; wait "$api_pid" 2>/dev/null
  [ "$grc" = 0 ] && [ "$gens" = "$(printf '%s\n%s' "$head" "$head")" ] &&
    ok "gate_generations: a running nightly's green image job is a generation" ||
    bad "gate_generations: wanted $head twice (the running run's and the finished one's), exit $grc" "$gens"
else
  ok "gate_generations: HEAD does not stamp here (the change is not committed yet): case left out"
fi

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
# --generations, --stamp), never an entry name of its own
calls=$(grep -E '^[^#]*tools/env/gate-warm-check\.sh' "$gy")
[ -n "$calls" ] &&
  ! grep -Evq 'tools/env/gate-warm-check\.sh( --[a-z-]+ "[^"]*")*$' <<<"$calls" &&
  ok "gate.yml: the warm check is given no list" || bad "gate.yml: the warm check is given a list" "$(grep -n gate-warm-check.sh "$gy")"
run "$tmp/warm" "$here/../cts/deps.toml"
[ "$rc" != 2 ] && ok "the real deps.toml's job_built marks load" || bad "the real deps.toml: exit 2" "$out"

# 11. a merge to main that changes deps.toml makes the image's next
# generation at once (job `image` alone, never the rows), so that a job-built
# entry it adds is missing only until that generation, not until the nightly
# (plan #374). The workflow is read as YAML-ish text: python3 has no YAML
# parser in its standard library.
wf=$here/../../.github/workflows/gate.yml
python3 -I - "$wf" <<'PY' && ok "gate.yml: a deps.toml merge to main starts job image alone" ||
import re, sys
s = open(sys.argv[1]).read()
on = re.search(r"^on:\n((?:  .*\n|\s*#.*\n|\n)+)", s, re.M).group(1)
push = re.search(r"^  push:\n((?:    .*\n)+)", on, re.M)
assert push, "no push trigger"
assert re.search(r"branches: \[main\]", push.group(1)), "push is not limited to main"
assert re.search(r"paths: \[tools/cts/deps\.toml\]", push.group(1)), "push is not limited to deps.toml"
def job_if(name):
    m = re.search(rf"^  {name}:\n(?:    #.*\n)*    if: (.*)$", s, re.M)
    assert m, f"job {name} has no if"
    return m.group(1)
assert "github.event_name != 'push'" in job_if("check"), "job check runs on a push"
assert "github.event_name != 'pull_request'" in job_if("image") and "refs/heads/main" in job_if("image"), \
    "job image does not run on main's push"
assert "format('image-{0}', github.sha)" in s, "a push's run shares the nightly's concurrency group"
PY
  bad "gate.yml: a deps.toml merge to main must start job image alone" "$(python3 -I - "$wf" 2>&1 <<'PY'
import re, sys
s = open(sys.argv[1]).read()
print(re.search(r"^on:\n(?:.*\n){0,12}", s, re.M).group(0))
PY
)"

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
layout one3
rm "$tmp/one3/gamma/ready"
run "$tmp/one3" "$fix/deps.toml" ALPHA BETA GAMMA
[ "$rc" = 0 ] && ok "one of three missing: allowed" || bad "one of three missing: exit $rc, wanted 0" "$out"
has "one of three missing: a warning" "::warning title=gate image older than its entries::GAMMA" "$out"
layout all3
run "$tmp/all3" "$fix/deps.toml" ALPHA BETA GAMMA
[ "$rc" = 0 ] && ok "none missing: allowed" || bad "none missing: exit $rc, wanted 0" "$out"

if [ "$fail" = 0 ]; then echo "gate_warm_check_selftest: PASS"; else echo "gate_warm_check_selftest: FAIL"; fi
exit "$fail"
