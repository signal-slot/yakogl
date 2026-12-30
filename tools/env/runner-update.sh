#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# runner-update.sh -- put the newest GitHub Actions runner release on this
# machine. GitHub stops giving jobs to an old runner, so no version is pinned:
# the image build (yakogl-gate.recipe.yaml) runs this, and so does every job
# of .github/workflows/ whose machine can be captured as the image's next
# generation (gate.yml, job `image`).
#
#   tools/env/runner-update.sh [--install-deps]
#
# The pool starts ~/actions-runner/run.sh, and the job that runs this script
# may be running from there. So nothing in use is touched: a release is
# unpacked into ~/actions-runner-<version>, and ~/actions-runner/run.sh is
# then replaced (by rename) with a launcher of that directory. The next
# machine cloned from this one starts the new runner.
#
# --install-deps runs the release's bin/installdependencies.sh with sudo.
# GITHUB_TOKEN, when set, authorizes the release query (the anonymous limit is
# per address, which the lab's machines share). RUNNER_RELEASE_URL replaces
# the query's URL (the self-test).
set -euo pipefail

deps=
case "${1-}" in
    '') ;;
    --install-deps) deps=1 ;;
    *) echo "usage: $0 [--install-deps]" >&2; exit 2 ;;
esac
dir=$HOME/actions-runner
url=${RUNNER_RELEASE_URL:-https://api.github.com/repos/actions/runner/releases/latest}
auth=()
if [ -n "${GITHUB_TOKEN-}" ]; then auth=(-H "Authorization: Bearer $GITHUB_TOKEN"); fi

mkdir -p "$dir"
stage=$(mktemp -d "$HOME/.runner-update.XXXXXX")
trap 'rm -rf "$stage"' EXIT

curl -fsSL --retry 3 "${auth[@]}" -o "$stage/release.json" "$url"
read -r version sha asset < <(python3 -I - "$stage/release.json" <<'EOF'
import json, re, sys

release = json.load(open(sys.argv[1]))
version = release["tag_name"].removeprefix("v")
if not re.fullmatch(r"\d+(\.\d+)+", version):
    sys.exit("runner-update: odd release tag %r" % release["tag_name"])
name = "actions-runner-linux-x64-%s.tar.gz" % version
for a in release["assets"]:
    digest = a.get("digest") or ""
    if a["name"] == name and re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
        print(version, digest[7:], a["browser_download_url"])
        break
else:
    sys.exit("runner-update: release %s has no %s with a sha256" % (version, name))
EOF
)
[ -n "${asset-}" ] || exit 1

# The directory ~/actions-runner/run.sh starts now, and its version.
used=$dir
if [ -f "$dir/run.sh" ]; then
    target=$(sed -n 's/^# runner-update: //p' "$dir/run.sh")
    if [ -n "$target" ]; then used=$dir-$target; fi
fi
have=
if [ -x "$used/bin/Runner.Listener" ]; then have=$("$used/bin/Runner.Listener" --version); fi
if [ -n "$have" ] && [ "$(printf '%s\n%s\n' "$version" "$have" | sort -V | tail -n1)" = "$have" ]; then
    echo "runner-update: $have is installed, the newest release is $version: nothing to do"
    exit 0
fi

curl -fsSL --retry 3 -o "$stage/runner.tar.gz" "$asset"
echo "$sha  $stage/runner.tar.gz" | sha256sum -c --quiet -
mkdir "$stage/runner"
tar -xzf "$stage/runner.tar.gz" -C "$stage/runner"
if [ -n "$deps" ]; then sudo "$stage/runner/bin/installdependencies.sh"; fi
got=$("$stage/runner/bin/Runner.Listener" --version)
[ "$got" = "$version" ] || { echo "runner-update: the unpacked runner says '$got', not $version" >&2; exit 1; }
rm -rf "$stage/runner/_diag"
# the runner's own settings files, when the one in use has them
for f in .env .path; do
    if [ -f "$used/$f" ]; then cp "$used/$f" "$stage/runner/$f"; fi
done
rm -rf "${dir:?}-$version"
mv "$stage/runner" "$dir-$version"

{
    echo '#!/usr/bin/env bash'
    echo '# Written by tools/env/runner-update.sh, which reads the next line.'
    echo "# runner-update: $version"
    printf 'exec %q "$@"\n' "$dir-$version/run.sh"
} > "$stage/run.sh"
chmod +x "$stage/run.sh"
mv "$stage/run.sh" "$dir/run.sh"

# Releases before the one in use are no longer started by anything.
for old in "$dir"-*; do
    if [ "$old" != "$dir-$version" ] && [ "$old" != "$used" ]; then rm -rf "$old"; fi
done
echo "runner-update: ${have:-no runner} -> $version ($dir-$version)"
