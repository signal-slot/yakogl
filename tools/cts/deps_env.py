#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The implementation of tools/cts/deps-env.sh; read its header for the interface.

The entries come from tools/cts/deps.toml (DEPS_TOML names another file, for
the self-test). Run through deps-env.sh, which supplies python3 -I.
"""
import hashlib
import http.client
import os
import re
import shutil
import socket
import ssl
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # Python < 3.11
    sys.exit("deps-env.sh: python3 >= 3.11 (tomllib) is required")

BOARDS = ("am62p", "imx8mp", "rpi_4b", "rpi_5", "nanopc_t6", "verdin_imx95", "ok3572_c")
HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
TOML = Path(os.environ.get("DEPS_TOML") or HERE / "deps.toml")
KEYS = {"name", "aliases", "path", "command", "marker", "board", "create", "requires",
        "build", "note", "inputs", "packages", "rustup_target", "job_built", "also"}
INPUT_KEYS = {"url", "sha256", "sha256_from"}
FAMILIES = ("apt", "portage", "brew")
# Seconds before the second, third and fourth try of a download that was cut.
FETCH_WAITS = (5, 20, 60)
# Lines of a failed build's log printed before its 'failed' line.
TAIL_LINES = 200


class FetchError(Exception):
    """An input that cannot be had or does not match its digest."""


def die(msg, rc=2):
    print(f"deps-env.sh: {msg}", file=sys.stderr)
    sys.exit(rc)


def load():
    try:
        with open(TOML, "rb") as f:
            deps = tomllib.load(f).get("dep", [])
    except (OSError, tomllib.TOMLDecodeError) as e:
        die(f"{TOML}: {e}")
    seen = set()
    for d in deps:
        name = d.get("name") or die(f"{TOML}: an entry has no name")
        if bad := set(d) - KEYS:
            die(f"{TOML}: {name}: unknown key(s) {sorted(bad)}")
        for n in [name, *d.get("aliases", [])]:
            if n in seen:
                die(f"{TOML}: {n} is named twice")
            seen.add(n)
        if sum(k in d for k in ("path", "command", "rustup_target")) != 1:
            die(f"{TOML}: {name}: exactly one of path, command and rustup_target")
        if "path" in d and "marker" not in d:
            die(f"{TOML}: {name}: a path needs a marker")
        if d.get("board", "*") not in (*BOARDS, "*"):
            die(f"{TOML}: {name}: unknown board {d['board']!r}")
        for i in d.get("inputs", []):
            if bad := set(i) - INPUT_KEYS:
                die(f"{TOML}: {name}: unknown input key(s) {sorted(bad)}")
            if "url" not in i or sum(k in i for k in INPUT_KEYS - {"url"}) != 1:
                die(f"{TOML}: {name}: an input needs a url and one of sha256, sha256_from")
        if bad := set(d.get("packages", {})) - set(FAMILIES):
            die(f"{TOML}: {name}: unknown package family {sorted(bad)}")
        if "job_built" in d:
            if d["job_built"] is not True:
                die(f"{TOML}: {name}: job_built is true or absent")
            if "board" in d or "build" not in d:
                die(f"{TOML}: {name}: job_built needs a board-less entry with a build")
    by_name = {d["name"]: d for d in deps}
    for d in deps:
        for r in d.get("requires", []):
            if r not in by_name:
                die(f"{TOML}: {d['name']}: requires unknown entry {r}")
    return deps, by_name


# connected's dependency layout for this project (`<data_dir>/deps/yakogl`).
HOME_LAYOUT = ".local/share/connected/deps/yakogl"
# The directory the layout had before the farm tool was renamed connected.
# Temporary: the CI machines still hold their trees there, because each
# generation of their image is made from the one before it, back to an image
# built before 2026-10-26. Read only on a machine without HOME_LAYOUT. It goes
# when an image built fresh by tools/env/gate-image.sh is live and a gate log
# shows "layout   .../.local/share/connected/deps/yakogl" (issue #25361).
OLD_HOME_LAYOUT = ".local/share/ccfarm/deps/yakogl"


def layout():
    """The layout directory: the one connected gives a turn
    (CONNECTED_DEPS_DIR), else ~/HOME_LAYOUT."""
    if os.environ.get("CONNECTED_DEPS_DIR"):
        return Path(os.environ["CONNECTED_DEPS_DIR"])
    home = Path.home() / HOME_LAYOUT
    old = Path.home() / OLD_HOME_LAYOUT
    return old if not home.is_dir() and old.is_dir() else home


def job_built(deps):
    """The entries the gate job builds when its machine lacks them (`job_built
    = true`): `--build-job`'s set and the warm check's (gate-warm-check.sh)."""
    return [d for d in deps if d.get("job_built")]


def image_entries(deps):
    """The entries of one board that the gate image holds too (--build-image,
    and gate-warm-check.sh): those a gate row names as `$NAME`. The names a
    row may write are tools/check.sh's ROW_PATHS lines (tools/check_rows.py
    refuses another), so no second list is kept."""
    rows = (ROOT / "tools" / "check.sh").read_text()
    named = set(re.findall(r"^ROW_PATHS\[(\w+)\]=", rows, re.M))
    return [d for d in deps if d["name"] in named and d.get("board", "*") != "*"]


def in_set(d, board):
    b = d.get("board")
    return b is None or (board != "" and b in ("*", board))


def resolve(d, deps, board):
    """The (value, marker) of an entry; board-less use of a {board} path is an error."""
    if "command" in d:
        p = shutil.which(d["command"]) or f"/usr/bin/{d['command']}"
        return p, p
    if "rustup_target" in d:
        # Installed per toolchain: the sysroot of the rustc in effect
        # (RUSTUP_TOOLCHAIN, else the default) holds lib/rustlib/<target>/lib
        # only when `rustup target add` has run for it.
        # The gate builds with rustup's toolchains, so the rustup shim
        # ~/.cargo/bin/rustc is asked first (it honours RUSTUP_TOOLCHAIN): the
        # CI shell may not have ~/.cargo/bin on PATH at this step (runner C's
        # login shell never has it), and a distro rustc on PATH would answer
        # for the wrong toolchain.
        shim = os.path.expanduser("~/.cargo/bin/rustc")
        rustc = shim if os.access(shim, os.X_OK) else (shutil.which("rustc") or "rustc")
        try:
            root = subprocess.run([rustc, "--print", "sysroot"], capture_output=True,
                                  text=True, check=True).stdout.strip()
        except (OSError, subprocess.CalledProcessError):
            root = "/nonexistent-rustc-sysroot"
        p = f"{root}/lib/rustlib/{d['rustup_target']}/lib"
        return p, p
    if "{board}" in d["path"] + d["marker"]:
        if not board:
            die(f"{d['name']} is per board: name one (--board)")
    sub = lambda s: s.replace("{board}", board)
    marker = deps if d["marker"] == "." else deps / sub(d["marker"])
    return str(deps / sub(d["path"])), str(marker)


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def expected_sha(i):
    if "sha256" in i:
        return i["sha256"].lower()
    name = i["url"].rsplit("/", 1)[1]
    if "sha256_from" in i:
        rel, key = i["sha256_from"].rsplit(":", 1)
        for line in (ROOT / rel).read_text().splitlines():
            if line.startswith(key + ":"):
                return line.split(":", 1)[1].strip().lower()
        raise FetchError(f"no '{key}:' line in {rel}")
    raise FetchError(f"{name}: no pinned digest")  # load() rules this out


def worth_another_try(url, e):
    """Whether a failed download may succeed when asked again: a transfer that
    was cut or a server that was busy, not an answer that stays the same."""
    if url.startswith("file:"):
        return False
    if isinstance(e, urllib.error.HTTPError):
        return e.code in (408, 429) or e.code >= 500
    # Everything else the network raises; an error of the local file (a full
    # disk) is a plain OSError and stays as it is.
    return isinstance(e, (urllib.error.URLError, ConnectionError, TimeoutError, ssl.SSLError,
                          http.client.HTTPException))


def fetch(i, deps):
    dest = deps / "downloads" / i["url"].rsplit("/", 1)[1]
    want = expected_sha(i)
    if dest.is_file() and sha256_of(dest) == want:
        return
    dest.parent.mkdir(parents=True, exist_ok=True)
    part = dest.with_name(dest.name + ".part")
    print(f"fetch    {i['url']}")
    for tries, wait in enumerate((*FETCH_WAITS, None), 1):
        try:
            with urllib.request.urlopen(i["url"]) as r, open(part, "wb") as f:
                shutil.copyfileobj(r, f)
            break
        except (OSError, http.client.HTTPException) as e:
            part.unlink(missing_ok=True)
            if not worth_another_try(i["url"], e):
                raise FetchError(str(e)) from e
            if wait is None:
                raise FetchError(f"{e} ({tries} tries)") from e
            print(f"again    {i['url']}: {e}; next try in {wait} s", flush=True)
            time.sleep(wait)
    got = sha256_of(part)
    if got != want:
        part.unlink()
        raise FetchError(f"sha256 {got}, expected {want}")
    part.rename(dest)


def utc():
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def new_log(deps, name):
    """A new file <layout>/logs/<NAME>-<utc>.log for one build (-2, -3, ... when
    the same entry is built twice within a second)."""
    d = deps / "logs"
    d.mkdir(parents=True, exist_ok=True)
    stem = f"{name}-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}"
    for n in range(1, 1000):
        p = d / (f"{stem}.log" if n == 1 else f"{stem}-{n}.log")
        try:
            p.touch(exist_ok=False)
            return p
        except FileExistsError:
            continue
    die(f"{d}: no free log name for {stem}")


def print_tail(log, n=TAIL_LINES):
    """The last n lines of a build's log, framed by its path."""
    lines = log.read_bytes().decode(errors="replace").splitlines()
    shown = lines[-n:]
    print(f"---- last {len(shown)} of {len(lines)} line(s) of {log}")
    for line in shown:
        print(line)
    print(f"---- end of {log}", flush=True)


def build(d, by_name, deps, board, done):
    """Make an entry; True when it is usable afterwards. Never touches a present one."""
    name = d["name"]
    _, marker = resolve(d, deps, board)
    if name in done:
        return done[name]
    done[name] = False
    if os.path.exists(marker):
        print(f"present  {name}  {marker}")
        done[name] = True
        return True
    for r in d.get("requires", []):
        if not build(by_name[r], by_name, deps, board, done):
            print(f"failed   {name}: needs {r}")
            return False
    if "build" not in d:
        print(f"nobuild  {name}: {d.get('note', 'no build recipe')}")
        return False
    print(f"build    {name}")
    for i in d.get("inputs", []):
        try:
            fetch(i, deps)
        except (OSError, FetchError) as e:
            print(f"failed   {name}: {i['url']}: {e}")
            return False
    env = {**os.environ, "DEPS": str(deps), "CONNECTED_DEPS_DIR": str(deps), "BOARD_NAME": board}
    # The whole output goes to a log in the layout, not to the CI log (a
    # qemu or dEQP build is thousands of lines); a failed build prints the
    # log's tail and path, so the CI log says why it failed.
    log = new_log(deps, name)
    t0 = time.monotonic()
    print(f"{utc()} start    {name}  log {log}", flush=True)
    with open(log, "wb") as f:
        rc = subprocess.run(["bash", "-eu", "-o", "pipefail", "-c", d["build"]], cwd=ROOT, env=env,
                            stdout=f, stderr=subprocess.STDOUT).returncode
    print(f"{utc()} end      {name}  exit {rc}  {time.monotonic() - t0:.0f} s", flush=True)
    if rc != 0:
        print_tail(log)
        print(f"failed   {name}: the build exited {rc}")
        return False
    if not os.path.exists(marker):
        print_tail(log)
        print(f"failed   {name}: the build finished but {marker} is not there")
        return False
    print(f"built    {name}  {marker}")
    done[name] = True
    return True


def main(argv):
    mode, board, names = "env", "", []
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--check":
            mode = "check"
        elif a == "--present":
            mode = "present"
        elif a == "--layout":
            mode = "layout"
        elif a == "--build":
            mode = "build"
        elif a == "--build-missing":
            mode = "build-missing"
        elif a == "--build-job":
            mode = "build-job"
        elif a == "--build-image":
            mode = "build-image"
        elif a == "--packages":
            mode = "packages"
            if not args:
                die("--packages needs a family (" + " | ".join(FAMILIES) + ")")
            names = [args.pop(0)]
        elif a == "--board":
            if not args:
                die("--board needs a board name")
            board = args.pop(0)
        elif a.startswith("-"):
            die(f"unknown option {a}")
        elif mode == "build":
            names.append(a)
        elif not board:
            board = a
        else:
            die(f"unexpected argument {a}")
    if board not in ("", *BOARDS):
        die(f"unknown board '{board}' (" + " | ".join(BOARDS) + ")")
    if mode == "build" and not names:
        die("--build needs at least one entry name")

    all_deps, by_name = load()
    for d in all_deps:
        for a in d.get("aliases", []):
            by_name.setdefault(a, d)

    if mode == "packages":
        fam = names[0]
        if fam not in FAMILIES:
            die(f"unknown package family '{fam}' (" + " | ".join(FAMILIES) + ")")
        seen = {}
        for d in all_deps:
            for p in d.get("packages", {}).get(fam, []):
                seen.setdefault(p)
        print("\n".join(seen))
        return 0

    deps = layout()
    if mode == "layout":
        print(deps)
        return 0
    if mode in ("build", "build-missing", "build-job", "build-image"):
        deps.mkdir(parents=True, exist_ok=True)
    elif not deps.is_dir():
        die(f"no dependency layout at {deps} on {socket.gethostname()}", 1)
    sel = [d for d in all_deps if in_set(d, board)]

    if mode == "build":
        try:
            sel = [by_name[n] for n in names]
        except KeyError as e:
            die(f"unknown entry {e.args[0]}")
    if mode == "build-job":
        if board:
            die("--build-job takes no board: its entries are board-less")
        sel = job_built(all_deps)
    if mode == "build-image":
        if board:
            die("--build-image takes no board: each entry names its own")
        dones, bad = {}, []
        for d in image_entries(all_deps):
            b = d["board"]
            if not build(d, by_name, deps, b, dones.setdefault(b, {})):
                bad.append(d["name"])
        if bad:
            print(f"deps-env.sh: not made: {' '.join(bad)}")
            return 1
        return 0
    if mode in ("build", "build-missing", "build-job"):
        done = {}
        bad = [d["name"] for d in sel if not build(d, by_name, deps, board, done)]
        if bad:
            print(f"deps-env.sh: not made: {' '.join(bad)}")
            return 1
        return 0

    missing = 0
    if mode == "check":
        print(f"layout   {deps}")
    for d in sel:
        value, marker = resolve(d, deps, board)
        if mode == "check":
            ok = os.path.exists(marker)
            print(f"{'ok' if ok else 'missing':<9}{d['name']}  {marker}")
            missing += not ok
            continue
        if mode == "present" and not os.path.exists(marker):
            continue
        if d.get("create"):
            os.makedirs(value, exist_ok=True)
        for n in (d["name"], *d.get("aliases", [])):
            print(f"{n}={value}")
        # Extra exports of the entry: a variable for a path of the same tree,
        # printed only when that tree has its `when` directory/file.
        for x in d.get("also", []):
            if (deps / x["when"]).exists():
                print(f"{x['name']}={deps / x['path']}")
    if missing:
        print(f"deps-env.sh: {missing} entr{'y' if missing == 1 else 'ies'} missing in {deps}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
