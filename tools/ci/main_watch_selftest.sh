#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Pins tools/ci/main_watch.py (the skip-when-unchanged step of
# .github/workflows/main-watch.yml) on fixture answers of the API:
#   passed-gate    a nightly success of the tip: run=false
#   passed-watch   a main-watch success of the tip: run=false
#   dispatch       a run by hand counts too
#   other-sha      a success of an older commit: run=true
#   pull-request   a success of a pull request run with the tip's sha: run=true
#   other-branch   a success on another branch: run=true
#   failed         a failed run of the tip: run=true
#   none           no run at all: run=true
#   unreadable     a file that is not JSON: run=true (never hide a red main)
# and the shell of the workflow's rows step, run with a stand-in for check.sh:
# check.sh gets the step's words, and of the step's env only the YAKOGL_*
# names, so neither token nor UNTIL_MIN.
set -u
cd "$(dirname "$0")/../.." || exit 2
d=$(mktemp -d "${TMPDIR:-/tmp}/main-watch.XXXXXX") || exit 2
trap 'rm -rf "$d"' EXIT
tip=1111111111111111111111111111111111111111
old=2222222222222222222222222222222222222222
fixture() { # name sha branch event conclusion
  printf '{"workflow_runs":[{"head_sha":"%s","head_branch":"%s","event":"%s","conclusion":"%s"}]}' "$2" "$3" "$4" "$5" > "$d/$1.json"
}
fixture passed-gate "$tip" main schedule success
fixture passed-watch "$tip" main schedule success
fixture dispatch "$tip" main workflow_dispatch success
fixture other-sha "$old" main schedule success
fixture pull-request "$tip" main pull_request success
fixture other-branch "$tip" feature schedule success
fixture failed "$tip" main schedule failure
echo '{"workflow_runs":[]}' > "$d/none.json"
echo 'not json' > "$d/unreadable.json"
fails=0
expect() { # case expected
  got=$(python3 -I tools/ci/main_watch.py --tip "$tip" --runs "$d/$1.json" 2>/dev/null)
  if [ "$got" = "run=$2" ]; then echo "ok   $1: run=$2"; else echo "FAIL $1: expected run=$2, got '$got'"; fails=$((fails + 1)); fi
}
expect passed-gate false
expect passed-watch false
expect dispatch false
expect other-sha true
expect pull-request true
expect other-branch true
expect failed true
expect none true
expect unreadable true
# a success in one of two answers is enough
got=$(python3 -I tools/ci/main_watch.py --tip "$tip" --runs "$d/failed.json" --runs "$d/passed-gate.json" 2>/dev/null)
[ "$got" = run=false ] && echo "ok   two answers" || { echo "FAIL two answers: '$got'"; fails=$((fails + 1)); }
# no tip: run
got=$(env -u GITHUB_SHA python3 -I tools/ci/main_watch.py --runs "$d/passed-gate.json" 2>/dev/null)
[ "$got" = run=true ] && echo "ok   no tip" || { echo "FAIL no tip: '$got'"; fails=$((fails + 1)); }
# the rows step as the runner starts it (bash -e), in a directory where
# check.sh and the record's fetch are stand-ins: with a reads record and without
python3 -I - "$d" <<'EOS' || fails=$((fails + 1))
import os
import re
import subprocess
import sys

text = open(".github/workflows/main-watch.yml").read()
steps = [s for s in re.split(r"^      (?=- )", text, flags=re.M) if 'tools/check.sh --no-clippy --until "$until"' in s]
if len(steps) != 1:
    sys.exit("FAIL %d steps of main-watch.yml run the rows, expected one" % len(steps))
head, body = steps[0].split("\n        run: |\n")
env_of = dict(re.findall(r"^          (\w+): (.*)$", head, re.M))
script = re.sub(r"^ {10}", "", re.match(r"(?:          .*\n|\n)*", body).group(0), flags=re.M)
failed = 0


def check(name, got, want):
    global failed
    print("%s %s" % ("ok  " if got == want else "FAIL", name))
    if got != want:
        failed = 1
        print("     got %r, want %r" % (got, want))


def stand_in(name, content):
    os.makedirs(os.path.dirname(name), exist_ok=True)
    with open(name, "w") as f:
        f.write(content)
    os.chmod(name, 0o755)


for record in (True, False):
    case = "a reads record" if record else "no reads record"
    d = "%s/step-%d" % (sys.argv[1], record)
    stand_in(d + "/tools/check.sh", '#!/usr/bin/env bash\nprintf "%s\\n" "$@" > words\nenv -0 > env\n')
    # the record's fetch needs the token the step was given; no earlier passes
    stand_in(d + "/tools/ci/fetch_reads_record.py",
             "import os, sys\n"
             "if %r and '--workflow' not in sys.argv and os.environ.get('GH_TOKEN'):\n"
             "    open(sys.argv[1], 'w').write('{\"commit\": \"abc\"}')\n"
             "else:\n"
             "    raise SystemExit(1)\n" % record)
    env = {"PATH": os.environ["PATH"], "RUNNER_TEMP": d, "MW_T0": "1000", "GITHUB_OUTPUT": d + "/output"}
    env.update((k, v.strip('"') if "${{" not in v else "x") for k, v in env_of.items())
    r = subprocess.run(["bash", "-e", "-c", script], cwd=d, env=env, capture_output=True, text=True)
    check("the rows step's shell ends well (%s)" % case, r.returncode, 0)
    if r.returncode:
        print(r.stdout + r.stderr)
        continue
    got = dict(x.split("=", 1) for x in open(d + "/env").read().split("\0") if x)
    check("check.sh gets the step's words (%s)" % case, open(d + "/words").read().split(),
          ["--no-clippy", "--until", str(1000 + 50 * 60), "--carry", "build/main-watch/passes.json",
           "--changed", "abc" if record else "HEAD"])
    check("no token and no UNTIL_MIN in the rows' environment (%s)" % case,
          sorted(k for k in ("GH_TOKEN", "GITHUB_TOKEN", "UNTIL_MIN") if k in got), [])
    check("of the step's env only YAKOGL_* reaches the rows (%s)" % case,
          sorted(k for k in env_of if k in got), sorted(k for k in env_of if k.startswith("YAKOGL_")))
    check("the record reaches the rows (%s)" % case, "YAKOGL_CHECK_READS" in got, record)
sys.exit(failed)
EOS
[ "$fails" -eq 0 ] && { echo "main_watch selftest: ok"; exit 0; }
echo "main_watch selftest: $fails failed"
exit 1
