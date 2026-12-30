#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# A pull request's gate run starts with the rows that failed in its
# previous one: tools/ci/last_failed_rows.py, tools/gate/first.sh and the
# steps of gate.yml that join them.
#
# - last_failed_rows.py against a server of fixtures on 127.0.0.1: the
#   newest failed run of this pull request is taken, not this run, another
#   branch's, a fork's or another pull request's; its labels are whole; no
#   previous run, no artifact, an expired one, a log without a failed row, a
#   broken archive, an answer of another shape and an API error each give an
#   empty file, one line and exit 0;
# - check.sh's demo rows: a repeated failure starts first and ends the run; a
#   named reader runs after its writer; an unknown label, and one that is
#   shell or a pattern, does nothing; when the earlier failures pass, every
#   row has the verdict it has without the file;
# - the plan of the real rows holds the same rows with and without the file;
# - the lanes of the real rows, and random row lists of the two shapes
#   first.sh keeps, with random rows named and skipped: every row that reads
#   a lane finds the writer it finds without the file, every row is planned,
#   and the count of skipped rows is the same;
# - gate.yml: a pull request's steps only, and the job's limit is 300 min.
# gate-row: row: tools   a pull request's gate starts with the rows that failed in its previous run
# gate-row: run: bash tools/ci/last_failed_rows_selftest.sh
set -u
cd "$(dirname "$0")/../.." || exit 2
top=$PWD
mkdir -p build/check || exit 2
t=$(mktemp -d "$top/build/check/first-selftest.XXXXXX") || exit 2
trap 'rm -rf "$t"' EXIT
bad=0
check() { # <name> <status>
  if [ "$2" -eq 0 ]; then echo "ok    $1"; else echo "FAIL  $1"; bad=$((bad + 1)); fi
}
same() { # <name> <got> <want>
  [ "$2" = "$3" ]
  check "$1" $?
  [ "$2" = "$3" ] || diff <(printf '%s\n' "$3") <(printf '%s\n' "$2") | head -20
}

# The runs of the gate and of its demo rows, all at once.
gate() { # <out> <file of first rows or -> <arguments>...
  local out=$1 first=$2
  shift 2
  mkdir -p "$out.d/target"
  [ "$first" = - ] || export YAKOGL_CHECK_FIRST=$first
  timeout 600 env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS -u YAKOGL_CHECK_READS -u YAKOGL_CHECK_NO_CLIPPY \
    YAKOGL_CHECK_MEM_BUDGET_MB=999999 CARGO_TARGET_DIR="$out.d/target" tools/check.sh "$@" > "$out.raw" 2>&1
  echo "rc=$?" >> "$out.raw"
  sed -E 's/\x1b\[[0-9;]*m//g; s/ \[[0-9]+s\]$//' "$out.raw" > "$out"
}
reader="demo    reads the lane's file"
writer="demo    writes the lane's file"
printf '%s\n' "demo    fails" > "$t/repeat.rows"
printf '%s\n' "demo    row b" "$reader" > "$t/passes.rows"
# shellcheck disable=SC2016  # the labels are text
printf '%s\n' "demo    gone" '$(touch '"$t"'/evaluated)' '`touch '"$t"'/evaluated`' '*' 'demo    .*' '@' 'x]' "demo    row" > "$t/unknown.rows"
: > "$t/empty.rows"
# of the real rows: this self-test's, and one that is no row
plan_first="tools   a pull request's gate starts with the rows that failed in its previous run"
printf '%s\n' "tools   no such row" "$plan_first" > "$t/plan.rows"
demo() { gate "$1" "$2" "${@:3}" --pool-demo "$1.d"; }
(demo "$t/control" - --jobs 4) &
(demo "$t/empty" "$t/empty.rows" --jobs 4) &
(demo "$t/repeat" "$t/repeat.rows" --jobs 4 --stop-at-failure) &
(demo "$t/passes" "$t/passes.rows" --jobs 4) &
(demo "$t/passes1" "$t/passes.rows" --jobs 1) &
(demo "$t/unknown" "$t/unknown.rows" --jobs 4) &
(export YAKOGL_CHECK_PLAN=weight; gate "$t/plan-control" - --no-clippy) &
(export YAKOGL_CHECK_PLAN=1; gate "$t/plan" "$t/plan.rows" --no-clippy) &
wait
# the lanes of the real rows, `<uses>` a line, for the lane check below
sed -nE 's/^plan .*\tweight [0-9]+; uses (.*)$/\1/p' "$t/plan-control" > "$t/real.uses"
sed -i 's/\tweight [0-9]*; uses .*//' "$t/plan-control"

rows() { grep -E '^(ok|FAIL|gap|left|skip|plan) ' "$1"; }
line() { grep -nxF -- "$2" "$1" | head -1 | cut -d: -f1; }
same "repeat: the row that failed again is the only one that ran" \
  "$(rows "$t/repeat" | grep -vE '^(gap|left) ')" "FAIL  demo    fails"
same "repeat: every other row is named as left, not as passed" \
  "$(rows "$t/repeat" | grep -c '^left .*(not started: a row failed')" "$(rows "$t/control" | grep -vcE '^gap |demo    fails')"
check "repeat: the run is red" "$(grep -qx 'rc=1' "$t/repeat"; echo $?)"
for c in empty unknown; do
  same "$c: every row and verdict in the usual order" "$(rows "$t/$c" | grep -v '^gap')" "$(rows "$t/control" | grep -v '^gap')"
done
check "unknown: no label was evaluated" "$([ ! -e "$t/evaluated" ]; echo $?)"
check "unknown: the log says none was started first" \
  "$(grep -q '^check\.sh: started first: 0 row(s) .* of 8 named' "$t/unknown"; echo $?)"
check "no file, an empty file: nothing is said" "$(! grep -q 'started first' "$t/control" "$t/empty"; echo $?)"
for c in passes passes1; do
  same "$c: the earlier failures pass: every row ran, with the same verdict" "$(rows "$t/$c" | sort)" "$(rows "$t/control" | sort)"
  w=$(line "$t/$c" "ok    $writer") r=$(line "$t/$c" "ok    $reader") p=$(line "$t/$c" "ok    demo    passes")
  [ -n "$w" ] && [ -n "$r" ] && [ -n "$p" ] && [ "$w" -lt "$r" ] && [ "$r" -lt "$p" ]
  check "$c: the reader's writer, then the reader, then the others" $?
done
same "plan: the same rows, each once" "$(rows "$t/plan" | sort)" "$(rows "$t/plan-control" | sort)"
check "plan: the real rows are there" "$([ "$(grep -c '^plan ' "$t/plan")" -gt 100 ]; echo $?)"
same "plan: the named row is first" "$(grep -m1 '^plan ' "$t/plan")" "plan  $plan_first"
same "plan: the others keep the script's order" "$(grep '^plan ' "$t/plan" | grep -vxF "plan  $plan_first")" \
  "$(grep '^plan ' "$t/plan-control" | grep -vxF "plan  $plan_first")"

# The lanes: random row lists through the gate's own step, first.sh and
# declare.sh, in the plan mode.
cat > "$t/lanes.sh" <<'LANES'
# <cases>: lines `case <first labels, by commas>`, `row <label> <0|1 wanted> <uses>`, `end`
set -u
ONLY='' UNTIL='' CARRY_FILE='' CARRY_REPLAY=0 STOP_AT_FAILURE=0 NO_CLIPPY=0 CHANGED_BASE='' LOCAL=0 EVERY_ROW=0
YAKOGL_CHECK_PLAN=1 ROWS=/nonexistent FIRST_FILE='' rc=0
. tools/gate/log.sh; . tools/gate/select.sh; . tools/gate/declare.sh; . tools/gate/step.sh
declare -A WANT=()
queue_line() { printf '%s\n' "$*"; }
wanted() { [ "${WANT[${1-${label-}}]}" -eq 1 ]; }
script_row_wanted() { return 1; }
while read -r kw a b c; do
  case "$kw" in
  case)
    FIRST_FILE=$2
    tr , '\n' <<<"$a" | grep -vx none > "$2"
    . tools/gate/first.sh
    LANE_SKIPPED=() LANE_SEEN=() WANT=() skips=0
    echo "case" ;;
  row) WANT[$a]=$b; ROW_SCOPES=''; ROW_USES=$c; step "$a" true ;;
  end) [ "$FIRST_PHASE" -eq 0 ] || first_replay; echo "skips $skips" ;;
  esac
done < "$1"
LANES
cat > "$t/lanes.py" <<'PY'
import random, subprocess, sys
t = sys.argv[1]
rnd = random.Random(35220)
def one_lane(seen):
    """A row uses one lane; a lane has any number of writers."""
    l, k = rnd.choice("xyz"), rnd.random()
    return ["w:" + l] if k < .4 else ["r:" + l] if k < .8 and l in seen else []
def one_writer(seen):
    """A row uses any lanes; a lane has one writer."""
    return [("r:" if l in seen else "w:") + l for l in "xyz" if rnd.random() < .5]
def make(shape):
    lists = []
    for _ in range(rnd.randint(4, 14)):
        lists.append(shape({u[2:] for r in lists for u in r if u[0] == "w"}))
    return mark(lists)
def mark(lists, named=.25):
    rows = [("r%d" % i, int(rnd.random() < .6), u) for i, u in enumerate(lists)]
    return rows, [r[0] for r in rows if rnd.random() < named]
# the checkout (tree) is no row's to make
real = [[u for u in l.split() if u[2:] != "tree"] for l in open(t + "/real.uses")]
real = [u for u in real if u]
if not any(u[0] == "r" for r in real for u in r):
    sys.exit("no real row reads a lane: the plan was not read")
cases = [make(s) for _ in range(250) for s in (one_lane, one_writer)] + [mark(real, .1) for _ in range(60)]
def text(rows, first):
    return "case %s\n%send\n" % (",".join(first) or "none", "".join("row %s %d %s\n" % (l, w, " ".join(u)) for l, w, u in rows))
open(t + "/cases", "w").write("".join(text(r, []) + text(r, f) for r, f in cases))
p = subprocess.run(["bash", t + "/lanes.sh", t + "/cases", t + "/lane.rows"], capture_output=True, text=True)
if p.returncode or p.stderr:
    sys.exit("lanes.sh: %d %s" % (p.returncode, p.stderr[:500]))
runs = [[l.strip() for l in c.splitlines()] for c in p.stdout.split("case\n")[1:]]
def read(rows, out):
    """What each planned row finds in the lanes it reads, by its last start,
    and the starts, and the skips."""
    uses, holds, found, starts = {l: u for l, _, u in rows}, {}, {}, []
    for l in out:
        if l.startswith("plan "):
            l = l.split()[1]
            starts.append(l)
            found.setdefault(l, []).append({u[2:]: holds.get(u[2:]) for u in uses[l] if u[0] == "r"})
            holds.update({u[2:]: l for u in uses[l] if u[0] == "w"})
    return found, starts, [l for l in out if l.startswith("skips ")]
bad = again = moved = 0
for (rows, first), a, b in zip(cases, runs[::2], runs[1::2]):
    (fa, sa, ka), (fb, sb, kb) = read(rows, a), read(rows, b)
    wanted = [l for l, w, _ in rows if w]
    reads_ok = all(x in fa[l] for l in fb if l in fa for x in fb[l])
    front = [l for l in wanted if l in first]
    ok = set(fa) == set(fb) and set(wanted) <= set(fb) and ka == kb and reads_ok
    # the named rows come before every row that was put off: all that starts
    # before the last of them is named or a writer
    if front:
        writers = {l for l, _, u in rows if any(x[0] == "w" for x in u)}
        ok = ok and all(l in first or l in writers for l in sb[:max(sb.index(l) for l in front)])
    again += len(sb) > len(set(sb))
    moved += sa != sb
    if not ok:
        bad += 1
        if bad < 3: print("case", rows, "first", first, "\n without", sa, ka, "\n with   ", sb, kb)
print("%d cases, %d in another order, %d with a writer run again, %d bad" % (len(cases), moved, again, bad))
sys.exit(bad > 0 or len(runs) != 2 * len(cases) or moved < 100)
PY
python3 -I "$t/lanes.py" "$t"
check "lanes: every reader finds its writer and no row is lost, in the real rows and in random lists" $?

# last_failed_rows.py against fixtures.
cat > "$t/api.py" <<'PY'
import http.server, io, json, os, subprocess, sys, threading, urllib.parse, zipfile
t, bad = sys.argv[1], 0
SHA = "gate-" + "a" * 40
LONG = "tools   push_range.py: a push run on main covers the landings"
def log(*rows):
    return "ok    fmt [1s]\n\x1b[31mFAIL  noise [2s]\x1b[0m\n" + "".join("\x1b[31mcheck.sh: failed: %s\x1b[0m\n" % r for r in rows) + "check.sh: 1 ok\n"
def zipped(text, name="gate-ci.log"):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        z.writestr("check-times/x", "x")
        z.writestr(name, text)
    return b.getvalue()
def run(i, **kw):
    return dict({"id": i, "event": "pull_request", "conclusion": "failure", "head_branch": "topic/a&b",
                 "head_repository": {"full_name": "o/r"}, "pull_requests": [{"number": 7}]}, **kw)
def art(i, **kw):
    return dict({"id": i, "name": SHA, "expired": False, "size_in_bytes": 10,
                 "archive_download_url": "%s/dl/%d" % (base, i)}, **kw)
state = {}
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        u = urllib.parse.urlsplit(self.path)
        state["asked"].append(self.path)
        code, body, head = 200, b"", {}
        if state.get("status"): code = state["status"]
        elif u.path == "/repos/o/r/actions/workflows/gate.yml/runs":
            q = dict(urllib.parse.parse_qsl(u.query))
            ok = (q["event"], q["branch"], q["status"]) == ("pull_request", "topic/a&b", "failure")
            body = json.dumps({"workflow_runs": state["runs"] if ok else []}).encode()
        elif u.path.endswith("/artifacts"):
            body = json.dumps({"artifacts": state["arts"].get(int(u.path.split("/")[-2]), [])}).encode()
        elif u.path.startswith("/dl/"): code, head = 302, {"Location": base + "/blob" + u.path[3:]}
        elif u.path.startswith("/blob/"):
            if self.headers.get("Authorization"): state["leak"] = True
            body = state["zips"][int(u.path.split("/")[-1])]
        else: code = 404
        self.send_response(code)
        for k, v in head.items(): self.send_header(k, v)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
base = "http://127.0.0.1:%d" % srv.server_port
threading.Thread(target=srv.serve_forever, daemon=True).start()
def case(name, want, runs=(), arts={}, zips={}, says="", api=None, **kw):
    global bad
    state.clear()
    state.update(runs=list(runs), arts=arts, zips=zips, asked=[], **kw)
    out = t + "/api.rows"
    open(out, "w").write("stale\n")
    env = {k: v for k, v in os.environ.items() if "proxy" not in k.lower()}
    env.update(GITHUB_API_URL=api or base, GITHUB_REPOSITORY="o/r", GITHUB_RUN_ID="100", GH_TOKEN="t", PR="7", HEAD_REF="topic/a&b")
    p = subprocess.run([sys.executable, "-I", "tools/ci/last_failed_rows.py", out], env=env, capture_output=True, text=True)
    got = open(out).read().splitlines()
    ok = got == want and p.returncode == 0 and p.stdout.count("\n") == 1 and says in p.stdout and not p.stderr and "leak" not in state
    bad += not ok
    print("%s last_failed_rows.py: %s" % ("ok   " if ok else "FAIL ", name))
    if not ok: print("   got", got, p.returncode, p.stdout, p.stderr)
good = dict(arts={90: [art(1)]}, zips={1: zipped(log("cargo fmt --check", LONG, "cargo fmt --check"))})
case("the labels of the previous failed run, whole, each once", ["cargo fmt --check", LONG], [run(90)], says="run 90", **good)
case("the newest one, not this run", ["new"], [run(80), run(100), run(90)],
     {80: [art(1)], 90: [art(2)], 100: [art(3)]}, {1: zipped(log("old")), 2: zipped(log("new")), 3: zipped(log("own"))})
case("a run that names no pull request is told by its branch", ["cargo fmt --check", LONG], [run(90, pull_requests=[])], **good)
case("no previous run", [], says="no earlier failed run")
for what, kw in (("another branch", {"head_branch": "b"}), ("a fork", {"head_repository": {"full_name": "f/r"}}),
                 ("a fork that is gone", {"head_repository": None}), ("another pull request", {"pull_requests": [{"number": 8}]}),
                 ("another event", {"event": "push"}), ("a cancelled run", {"conclusion": "cancelled"})):
    case("not the run of " + what, [], [run(90, **kw)], says="no earlier failed run", **good)
case("no artifact", [], [run(90)], says="kept no gate log")
case("an expired artifact, and another one", [], [run(90)], {90: [art(1, expired=True), art(2, name="gate-reads")]}, says="kept no gate log")
case("an artifact that is too large is not fetched", [], [run(90)], {90: [art(1, size_in_bytes=1 << 40)]}, says="too large")
case("an artifact without the log", [], [run(90)], {90: [art(1)]}, {1: zipped("x", "other")}, says="no gate log")
case("a log that names no failed row", [], [run(90)], {90: [art(1)]}, {1: zipped(log())}, says="names no failed row")
case("a label that is not one printable line of a label's length", ["fine"], [run(90)], {90: [art(1)]},
     {1: zipped(log("a\tb", "c\x07", "x" * 501, "fine"))})
case("a broken archive", [], [run(90)], {90: [art(1)]}, {1: b"not a zip"}, says="cannot be read")
case("an answer of another shape", [], [None, 3], says="cannot be read")
case("an API error", [], says="cannot be read", status=500)
case("no permission", [], says="cannot be read", status=403)
case("no server", [], says="cannot be read", api="http://127.0.0.1:1")
sys.exit(bad > 0)
PY
python3 -I "$t/api.py" "$t"
check "last_failed_rows.py" $?

# gate.yml
python3 -I - <<'PY'
import re, sys
text = open(".github/workflows/gate.yml").read()
job = re.search(r"^  check:\n((?:    .*\n|\n)+)", text, re.M).group(1)
steps = re.split(r"^      (?=- )", job, flags=re.M)
bad = 0
def check(name, ok):
    global bad
    bad += not ok
    print("%s gate.yml: %s" % ("ok   " if ok else "FAIL ", name))
code = lambda s: "\n".join(l for l in s.splitlines() if not l.lstrip().startswith("#"))
finds = [i for i, s in enumerate(steps) if "tools/ci/last_failed_rows.py" in code(s)]
uses = [i for i, s in enumerate(steps) if "YAKOGL_CHECK_FIRST=" in code(s)]
check("one step finds the rows, a later one hands them to check.sh", len(finds) == len(uses) == 1 and finds < uses)
check("both on a pull request only", all(re.search(r"^        if: .*&& github\.event_name == 'pull_request'$", steps[i], re.M) for i in finds + uses))
check("the check job's limit is 300 minutes", re.findall(r"^    timeout-minutes: (.*)$", job, re.M) == ["300"])
sys.exit(bad > 0)
PY
check "gate.yml" $?
echo "last_failed_rows_selftest: $bad failed"
[ "$bad" -eq 0 ]
