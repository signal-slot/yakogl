#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# runner_update_selftest.sh -- tools/env/runner-update.sh against fake
# releases read by file:// URLs, in a HOME of its own; and the workflows' jobs
# that run it.
#
# gate-row: row: tools   runner-update.sh (install, no-op, upgrade, bad digest, apt locks; fake releases)
# gate-row: run: bash tools/env/runner_update_selftest.sh
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
export HOME=$t/home
mkdir -p "$HOME"
unset GITHUB_TOKEN GITHUB_ACTIONS APT_CONFIG

fail() { echo "FAIL: $*" >&2; exit 1; }

# release <version> [<sha256 to publish>]: a fake runner archive and its query
release() {
    local v=$1 d=$t/rel-$1 sha
    mkdir -p "$d/tree/bin"
    printf '#!/bin/sh\necho %s\n' "$v" > "$d/tree/bin/Runner.Listener"
    printf '#!/bin/sh\necho "started %s $*"\n' "$v" > "$d/tree/run.sh"
    printf '#!/bin/sh\napt-get update && apt-get install -y zlib1g || exit 1\n' \
        > "$d/tree/bin/installdependencies.sh"
    chmod +x "$d/tree/bin/"* "$d/tree/run.sh"
    tar -czf "$d/runner.tar.gz" -C "$d/tree" .
    sha=${2:-$(sha256sum "$d/runner.tar.gz" | cut -d' ' -f1)}
    cat > "$d/release.json" <<EOF
{"tag_name": "v$v", "assets": [{"name": "actions-runner-linux-x64-$v.tar.gz",
 "digest": "sha256:$sha", "browser_download_url": "file://$d/runner.tar.gz"}]}
EOF
}
update() { RUNNER_RELEASE_URL=file://$t/rel-$1/release.json bash "$here/runner-update.sh" "${@:2}"; }
started() { "$HOME/actions-runner/run.sh" --jitconfig x; }

# an image of the old layout: the runner unpacked into ~/actions-runner itself
release 2.0.0
mkdir -p "$HOME/actions-runner"
cp -a "$t/rel-2.0.0/tree/." "$HOME/actions-runner/"
echo KEEP=1 > "$HOME/actions-runner/.env"

release 2.9.0
update 2.9.0
[ "$(started)" = "started 2.9.0 --jitconfig x" ] || fail "upgrade does not start 2.9.0"
[ -x "$HOME/actions-runner/bin/Runner.Listener" ] || fail "the runner in use was removed"
[ "$(cat "$HOME/actions-runner-2.9.0/.env")" = KEEP=1 ] || fail ".env not carried over"

update 2.9.0 | grep -q 'nothing to do' || fail "the same release was installed again"
update 2.0.0 | grep -q 'nothing to do' || fail "an older release was installed"

# 2.10.0 sorts after 2.9.0 as a version, not as a string
release 2.10.0
update 2.10.0
[ "$(started)" = "started 2.10.0 --jitconfig x" ] || fail "2.10.0 not started"
[ -d "$HOME/actions-runner-2.9.0" ] || fail "the release in use was removed"
release 2.11.0
update 2.11.0
[ ! -e "$HOME/actions-runner-2.9.0" ] || fail "a release no longer used was kept"

release 2.12.0 "$(printf '0%.0s' $(seq 64))"
if update 2.12.0 2>/dev/null; then fail "a wrong sha256 was accepted"; fi
[ "$(started)" = "started 2.11.0 --jitconfig x" ] || fail "a refused release changed run.sh"

# --install-deps while the machine's own daily update holds apt's locks. The
# apt-get here does what apt 3.2.1 does: update fails at once on the lock of
# the lists it uses, whatever DPkg::Lock::Timeout says; install waits for the
# dpkg lock only with that setting.
mkdir "$t/bin"
printf '#!/bin/sh\nexec "$@"\n' > "$t/bin/sudo"
cat > "$t/bin/apt-get" <<'EOF'
#!/bin/sh
conf=$(cat "${APT_CONFIG:-/dev/null}")
[ ! -e "$HOME/apt-broken" ] || { echo "E: 100% broken" >&2; exit 100; }
case "$1" in
    update)
        case "$conf" in *'Dir::State::lists "'/*) ;; *)
            echo "E: Could not get lock /var/lib/apt/lists/lock." >&2; exit 100 ;; esac ;;
    install)
        case "$conf" in *'DPkg::Lock::Timeout "'[1-9]*) ;; *)
            echo "E: Could not get lock /var/lib/dpkg/lock-frontend." >&2; exit 100 ;; esac ;;
esac
EOF
chmod +x "$t/bin/"*
release 2.13.0
PATH=$t/bin:$PATH update 2.13.0 --install-deps || fail "apt's locks held by another process"
[ "$(started)" = "started 2.13.0 --jitconfig x" ] || fail "2.13.0 not started"

# a failure stays a failure, and a GitHub job's annotation names its part
release 2.14.0
touch "$HOME/apt-broken"
if PATH=$t/bin:$PATH GITHUB_ACTIONS=true update 2.14.0 --install-deps > "$t/out" 2>&1; then
    fail "a failed package install was accepted"
fi
grep -q '^::error title=runner-update.sh::the package install .*failed (exit 1)%0A.*E: 100%25 broken' "$t/out" ||
    fail "the annotation does not name the package install"
release 2.15.0 "$(printf '0%.0s' $(seq 64))"
if GITHUB_ACTIONS=true update 2.15.0 > "$t/out" 2>&1; then fail "a wrong sha256 was accepted"; fi
grep -q '^::error title=runner-update.sh::the sha256 check' "$t/out" || fail "the annotation does not name the sha256 check"
if GITHUB_ACTIONS=true update none > "$t/out" 2>&1; then fail "a failed release query was accepted"; fi
grep -q '^::error title=runner-update.sh::the release query' "$t/out" || fail "the annotation does not name the release query"
[ "$(started)" = "started 2.13.0 --jitconfig x" ] || fail "a failed update changed run.sh"

# a fresh machine
rm -rf "$HOME/actions-runner" "$HOME"/actions-runner-*
update 2.11.0
[ "$(started)" = "started 2.11.0 --jitconfig x" ] || fail "fresh install"

[ -z "$(find "$HOME" -maxdepth 1 -name '.runner-update.*')" ] || fail "a staging directory was left"
# every job that runs on the pool's machines can leave one that is captured:
# each runs the script (read as text: python3 has no YAML parser)
python3 -I - "$here/../../.github/workflows" <<'EOF' || fail "a job on the pool does not update the runner"
import pathlib, re, sys

bad = []
seen = 0
for wf in sorted(pathlib.Path(sys.argv[1]).glob("*.y*ml")):
    jobs = wf.read_text().partition("\njobs:\n")[2]
    for job in re.split(r"(?m)^(?=  [\w-]+:\s*$)", jobs):
        if not re.search(r"(?m)^    runs-on:.*self-hosted", job):
            continue
        seen += 1
        code = "\n".join(l for l in job.splitlines() if not l.lstrip().startswith("#"))
        if not re.search(r"(?m)(\brun: |\bbash \S*)\S*runner-update\.sh\S* --install-deps$", code):
            bad.append("%s: job %s" % (wf.name, job.split(":")[0].strip()))
if not seen:
    bad.append("no self-hosted job found")
print("\n".join(bad), file=sys.stderr)
sys.exit(bool(bad))
EOF

echo "runner_update_selftest: ok"
