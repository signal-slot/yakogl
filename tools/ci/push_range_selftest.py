#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   push_range.py: a push run on main covers the landings since the last finished one
# gate-row: run: python3 -I tools/ci/push_range_selftest.py
"""Self-test of tools/ci/push_range.py and of the jobs of gate.yml that use it.

Run: python3 -I tools/ci/push_range_selftest.py

The API's answers are fixtures (push_range.get is replaced); the commits are
made in an object directory of their own whose alternates are the
repository's objects, so nothing is written into the repository:

    fork    a commit beside the landings
    base -- one (LICENSE) -- two (SECURITY.md, deps.toml) -- three (NOTICE)

and three has the tree of HEAD: `tools/check.sh --changed base` on this tree
sees the diff of the three landings.

- the base: the newest push run whose check job gave every picked row a
  verdict, success or failure; not a cancelled one, one whose check job was
  skipped or ended before its rows, another event's or branch's, nor this run;
- every row when no run finished, the API fails, or the base is not an
  ancestor of the pushed commit or not in the clone;
- deps: deps.toml changed in the range; true when the range is not known;
- check.sh's plan with the arguments the script gives, and a record in which
  one row read each landing's file: three landings plan the union of their
  rows and no other; a range that changes nothing plans no row and exits 0;
  no base plans every row;
- gate.yml: the push trigger has no path filter, the check job runs on a
  push, the step's name is RAN_STEP, the push runs are one group nothing
  cancels, and the pull request's step and group are as they were;
- --nightly: the newest finished run of every row, a schedule's or a
  dispatch's, never a push's; an empty base when it is not known; gate.yml
  hands it to check.sh in the run of every row, which has RAN_STEP too;
- the push step's shell, run with a stand-in for check.sh: check.sh gets the
  script's words, and of the step's env only the YAKOGL_* names, never ARGS.
"""
import contextlib
import importlib.util
import io
import json
import os
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
os.chdir(ROOT)
spec = importlib.util.spec_from_file_location("push_range", "tools/ci/push_range.py")
pr = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pr)

FAILS = []


def check(name, got, want=True):
    print("%s %s" % ("ok  " if got == want else "FAIL", name))
    if got != want:
        FAILS.append(name)
        print("     got %r, want %r" % (got, want))


def git(*args, stdin=None, env=None):
    return subprocess.run(("git",) + args, input=stdin, env=env, check=True,
                          capture_output=True, text=True).stdout.strip()


def make_commits(tmp):
    """The commits of the header, by name."""
    objects = git("rev-parse", "--path-format=absolute", "--git-path", "objects")
    os.mkdir(tmp + "/objects")
    os.environ.update(GIT_OBJECT_DIRECTORY=tmp + "/objects", GIT_ALTERNATE_OBJECT_DIRECTORIES=objects,
                      GIT_AUTHOR_NAME="selftest", GIT_AUTHOR_EMAIL="selftest@invalid",
                      GIT_COMMITTER_NAME="selftest", GIT_COMMITTER_EMAIL="selftest@invalid")
    env = dict(os.environ, GIT_INDEX_FILE=tmp + "/index")
    git("read-tree", "HEAD", env=env)

    def tree(old_files):
        """HEAD's tree with another content in each of old_files."""
        git("read-tree", "HEAD", env=env)
        for f in old_files:
            blob = git("hash-object", "-w", "--stdin", stdin="before the landing: %s\n" % f)
            git("update-index", "--add", "--cacheinfo", "100644,%s,%s" % (blob, f), env=env)
        return git("write-tree", env=env)

    c = {}
    c["base"] = git("commit-tree", tree(["LICENSE", "SECURITY.md", pr.DEPS, "NOTICE"]), "-m", "base")
    c["one"] = git("commit-tree", tree(["SECURITY.md", pr.DEPS, "NOTICE"]), "-p", c["base"], "-m", "one")
    c["two"] = git("commit-tree", tree(["NOTICE"]), "-p", c["one"], "-m", "two")
    c["three"] = git("commit-tree", tree([]), "-p", c["two"], "-m", "three")
    c["runner"] = git("commit-tree", tree([pr.IMAGE[1]]), "-p", c["three"], "-m", "runner")
    c["fork"] = git("commit-tree", tree(["LICENSE"]), "-p", c["base"], "-m", "fork")
    return c


# a run's check job: its steps' conclusions, as the API gives them
RAN = [{"name": "tools/check.sh ...", "conclusion": "success"}, {"name": pr.RAN_STEP, "conclusion": "success"}]
RED = [{"name": "tools/check.sh ...", "conclusion": "failure"}, {"name": pr.RAN_STEP, "conclusion": "success"}]
CUT = [{"name": "the gate environment", "conclusion": "failure"}, {"name": pr.RAN_STEP, "conclusion": "failure"}]


def run(number, sha, conclusion="success", steps=RAN, event="push", branch="main"):
    return {"id": 1000 + number, "run_number": number, "head_sha": sha, "conclusion": conclusion,
            "event": event, "head_branch": branch, "steps": steps}


def ask(runs, head, own="1999", *opts):
    """The script's two outputs for the API's `runs` (None: it cannot be read)."""
    def fake_get(path):
        if runs is None:
            raise OSError("HTTP Error 403: Forbidden")
        m = re.fullmatch(r"/repos/o/r/actions/runs/(\d+)/jobs\?per_page=50", path)
        if m:
            steps = next(r for r in runs if r["id"] == int(m.group(1)))["steps"]
            return {"jobs": [{"name": "image", "steps": RAN}, {"name": "check", "steps": steps}]}
        m = re.fullmatch(r"/repos/o/r/actions/workflows/gate\.yml/runs"
                         r"\?branch=main&event=(push|schedule|workflow_dispatch)&status=(success|failure)&per_page=30", path)
        assert m, path
        return {"workflow_runs": [r for r in runs if r["conclusion"] == m.group(2)]}
    pr.get = fake_get
    os.environ.update(GITHUB_REPOSITORY="o/r", GITHUB_RUN_ID=own)
    out = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
        rc = pr.main(["--head", head, *opts])
    assert rc == 0
    return dict(line.split("=", 1) for line in out.getvalue().splitlines())


EVERY = {"args": "--no-clippy", "deps": "true"}


def since(sha, deps):
    return {"args": "--no-clippy --changed " + sha, "deps": deps}


def base_cases(c):
    base, one, two, three = c["base"], c["one"], c["two"], c["three"]
    check("three landings: since the last finished run", ask([run(1, base)], three), since(base, "true"))
    check("the newest finished run", ask([run(1, base), run(2, two)], three), since(two, "false"))
    check("a landing that changes runner-update.sh makes an image too",
          ask([run(1, three)], c["runner"]), since(three, "true"))
    check("a failed run finished", ask([run(1, base), run(2, one, "failure", RED)], three), since(one, "true"))
    check("a cancelled run did not", ask([run(1, base), run(2, two, "cancelled", [])], three), since(base, "true"))
    check("nor one that ended before its rows", ask([run(1, base), run(2, two, "failure", CUT)], three),
          since(base, "true"))
    check("nor one whose check job was skipped (the image alone)", ask([run(1, base), run(2, two, steps=[])], three),
          since(base, "true"))
    check("nor another event's or branch's", ask([run(1, base), run(2, two, event="schedule"),
                                                  run(3, two, branch="topic")], three), since(base, "true"))
    check("nor this run", ask([run(1, base), run(2, two)], three, own="1002"), since(base, "true"))
    check("no finished run: every row", ask([run(2, two, "cancelled", [])], three), EVERY)
    check("the API fails: every row", ask(None, three), EVERY)
    check("not an ancestor: every row", ask([run(1, base), run(2, c["fork"])], three), EVERY)
    check("not in the clone: every row", ask([run(1, base), run(2, "1" * 40)], three), EVERY)


def nightly_cases(c):
    def base(runs, own="1999"):
        return ask(runs, c["three"], own, "--nightly")

    night = [run(1, c["base"], event="schedule"), run(2, c["one"], "failure", RED, "workflow_dispatch"),
             run(3, c["two"])]
    check("--nightly: the newest finished run of every row, no push run", base(night), {"base": c["one"]})
    check("--nightly: not this run", base(night, own="1002"), {"base": c["base"]})
    check("--nightly: not one that was cut", base(night[:1] + [run(4, c["two"], "failure", CUT, "schedule")]),
          {"base": c["base"]})
    check("--nightly: none finished: an empty base", base(night[2:]), {"base": ""})
    check("--nightly: the API fails: an empty base", base(None), {"base": ""})
    check("--nightly: not an ancestor: an empty base", base([run(1, c["fork"], event="schedule")]), {"base": ""})


def plan_cases(c, tmp):
    """check.sh's plans with the script's arguments."""
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("YAKOGL_CHECK_", "GITHUB_")) and k not in ("MAKEFLAGS", "CARGO_MAKEFLAGS", "MESA_V3D_TREE")}
    # an empty target directory: check.sh looks through the whole of the host's
    os.mkdir(tmp + "/target")
    env.update(CARGO_TARGET_DIR=tmp + "/target")

    def check_sh(args, **more):
        r = subprocess.run(["tools/check.sh"] + args, env=dict(env, **more), stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, text=True, errors="replace")
        return r.returncode, re.sub(r"\x1b\[[0-9;]*m", "", r.stdout)

    # the plan of every row reads no record: beside the listing
    with ThreadPoolExecutor() as pool:
        every = pool.submit(check_sh, ask([], c["three"])["args"].split(), YAKOGL_CHECK_PLAN="1")
        _, defs = check_sh([], YAKOGL_CHECK_ROW_DEFS="1")
        every = every.result()
    labels = [ln.split("\t")[1] for ln in defs.splitlines() if ln.startswith("rowdef\t")]
    tools = [x for x in labels if x.startswith("tools   ")]
    check("this tree lists its rows", len(tools) > 4)
    if len(tools) <= 4:
        return
    reads = dict(zip(tools, ("LICENSE", "SECURITY.md", "NOTICE", "CONTRIBUTING.md")))
    json.dump({"commit": git("rev-parse", "HEAD"),
               "rows": {x: {"files": [reads.get(x, "README.md")], "dirs": [], "git": []} for x in labels}},
              open(tmp + "/record.json", "w"))

    args = [ask([run(1, c[base])], c["three"])["args"].split() for base in ("base", "three")]
    with ThreadPoolExecutor() as pool:
        union, nothing = pool.map(lambda a: check_sh(a, YAKOGL_CHECK_PLAN="1", YAKOGL_CHECK_READS=tmp + "/record.json"),
                                  args)

    def rows(out, mark):
        return sorted(ln[6:] for ln in out.splitlines() if ln.startswith(mark + "  "))

    def status(out):
        """0, or 1 on a host that lacks an input of a row (a gap is no pass)."""
        return 0 if ", 0 failed, 0 gap(s) " in out else 1

    check("three landings: the union of their rows, no other",
          (union[0], rows(union[1], "plan")), (status(union[1]), sorted(tools[:3])))
    check("a range that reaches nothing: no row, green", (nothing[0], rows(nothing[1], "plan")), (status(nothing[1]), []))
    log = nothing[1].splitlines()
    check("its log ends with the summary, as the step after it asks",
          any(re.match(r"check\.sh: [0-9]+ ok, [0-9]+ failed, ", ln) for ln in log[-2:]))
    # a row with no input here is a gap, not a plan line
    check("no finished run: no row is skipped",
          (rows(every[1], "skip"), set(tools[:4]) <= set(rows(every[1], "plan"))), ([], True))


def workflow_cases():
    text = open(".github/workflows/gate.yml").read()

    def job(name):
        m = re.search(r"^  %s:\n((?:    .*\n|\n)+)" % name, text, re.M)
        return m.group(1) if m else ""

    def steps_with(needle):
        return [s for s in re.split(r"^      (?=- )", job("check"), flags=re.M) if needle in s]

    check("every push to main starts the workflow", "\n  push:\n    branches: [main]\n  schedule:" in text)
    check("job check runs on a push", re.search(r"^    if: (.*)$", job("check"), re.M).group(1),
          "github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository")
    check("the push runs are one group, only a pull request's is cancelled",
          ("group: gate-${{ github.event_name == 'pull_request' && github.event.pull_request.number || "
           "github.event_name == 'push' && 'push-main' || github.sha }}\n"
           "  cancel-in-progress: ${{ github.event_name == 'pull_request' }}\n") in text)
    check("the step push_range.py looks for is in job check", len(steps_with("- name: %s\n" % pr.RAN_STEP)), 1)
    push = steps_with("tools/check.sh $push_args")
    check("one step runs the rows of a push, on a push only, and starts every row",
          (len(push), "github.event_name == 'push'" in "".join(push), "--stop-at-failure" in "".join(push)),
          (1, True, False))
    ran = "".join(steps_with("- name: %s\n" % pr.RAN_STEP))
    check("that step runs on a push and in the run of every row, after both", (
        "if: always() && steps.seen.outputs.run == 'true' && github.event_name != 'pull_request'\n" in ran,
        text.index(pr.RAN_STEP) > text.index("YAKOGL_CHECK_EMPTY_TARGETS: prove")), (True, True))
    full = "".join(steps_with("YAKOGL_CHECK_EMPTY_TARGETS: prove"))
    asks = steps_with("tools/ci/push_range.py --nightly >>")
    check("the run of every row gets the last such run's commit",
          (len(asks), "      id: nightly\n" in "      " + "".join(asks)[2:],
           "YAKOGL_CHECK_ORDER_BASE: ${{ steps.nightly.outputs.base }}\n" in full), (1, True, True))
    mine = steps_with('tools/check.sh --no-clippy --stop-at-failure --changed "$base"')
    check("a pull request's rows are picked from its merge base, by its own step",
          (len(mine), "github.event_name == 'pull_request'\n" in "".join(mine),
           'base=$(git merge-base "origin/$BASE_REF" HEAD)' in "".join(mine)), (1, True, True))
    check("push_range.py is asked on a push only",
          [bool(re.search(r"if: .*github\.event_name == 'push'\n", s)) for s in steps_with("tools/ci/push_range.py >>")],
          [True])


def push_step_cases(tmp):
    """The push step's shell as the runner starts it (bash -e), in a directory
    where check.sh, gate-run.sh and the reads record's fetch are stand-ins."""
    step = next((s for s in re.split(r"^      (?=- )", open(".github/workflows/gate.yml").read(), flags=re.M)
                 if "tools/check.sh $push_args" in s), None)
    if step is None:
        return  # workflow_cases has failed for it
    env_of = dict(re.findall(r"^          (\w+): (.*)$", step.split("\n        run: |\n")[0], re.M))
    script = re.sub(r"^ {10}", "", step.split("\n        run: |\n")[1], flags=re.M)

    def stand_in(name, body):
        os.makedirs(os.path.dirname(name), exist_ok=True)
        with open(name, "w") as f:
            f.write(body)
        os.chmod(name, 0o755)

    d = tmp + "/step"
    stand_in(d + "/tools/check.sh", '#!/usr/bin/env bash\nprintf "%s\\n" "$@" > words\nenv -0 > env\n')
    stand_in(d + "/tools/ci/fetch_reads_record.py", "raise SystemExit(1)\n")
    stand_in(d + "/runner/gate-run.sh", '#!/usr/bin/env bash\nshift\nexec "$@"\n')
    for words in (since("1" * 40, "true")["args"], EVERY["args"]):
        env = {"PATH": os.environ["PATH"], "RUNNER_TEMP": d + "/runner"}
        env.update((k, words if "steps.range.outputs.args" in v else "x") for k, v in env_of.items())
        r = subprocess.run(["bash", "-e", "-c", script], cwd=d, env=env, capture_output=True, text=True)
        check("the push step's shell ends well (%s)" % words.split()[-1], r.returncode, 0)
        if r.returncode:
            print(r.stderr)
            return
        got = dict(x.split("=", 1) for x in open(d + "/env").read().split("\0") if x)
        check("check.sh gets the script's words", open(d + "/words").read().split(), words.split())
        check("no ARGS in the rows' environment", "ARGS" in got, False)
        check("of the step's env only YAKOGL_* reaches the rows",
              sorted(k for k in env_of if k in got), sorted(k for k in env_of if k.startswith("YAKOGL_")))


with tempfile.TemporaryDirectory() as tmp:
    commits = make_commits(tmp)
    workflow_cases()
    push_step_cases(tmp)
    base_cases(commits)
    nightly_cases(commits)
    plan_cases(commits, tmp)
print("push_range_selftest: %d failed" % len(FAILS))
sys.exit(1 if FAILS else 0)
