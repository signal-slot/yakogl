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
# --install-deps runs the release's bin/installdependencies.sh with sudo. A
# machine that has just started also runs Ubuntu's own daily update, which
# holds apt's locks, and the installer's plain apt-get gives up at once. So it
# gets an apt configuration of its own: package lists and cache in the staging
# directory (apt has no timeout for the lock of the lists), and up to 10
# minutes of waiting for the dpkg lock.
#
# A failure ends the script with a non-zero status and names the part that
# failed; in a GitHub job as an error annotation, which the run's page shows
# without a login (the log needs one).
#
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
part='the start'
finish() {
    local rc=$? text
    exec 2>&3
    cat "$stage/err" >&2
    if [ "$rc" != 0 ]; then
        text="$part failed (exit $rc)"$'\n'$(tail -n 6 "$stage/err")
        if [ -n "${GITHUB_ACTIONS-}" ]; then
            text=${text//'%'/%25} text=${text//$'\r'/%0D} text=${text//$'\n'/%0A}
            echo "::error title=runner-update.sh::$text"
        else
            echo "runner-update: $part failed (exit $rc)" >&2
        fi
    fi
    # apt, as root, made what is in there
    if [ -d "$stage/apt" ]; then sudo rm -rf "$stage/apt" || true; fi
    rm -rf "$stage"
    exit "$rc"
}
# stderr goes to a file until the end, for finish() to quote
exec 3>&2 2> "$stage/err"
trap finish EXIT

part="the release query ($url)"
curl -fsSL --retry 3 "${auth[@]}" -o "$stage/release.json" "$url"
part='reading the release query'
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

part='reading the version of the runner in use'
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

part="the download of $asset"
curl -fsSL --retry 3 -o "$stage/runner.tar.gz" "$asset"
part='the sha256 check of the download'
echo "$sha  $stage/runner.tar.gz" | sha256sum -c --quiet -
part='unpacking the release'
mkdir "$stage/runner"
tar -xzf "$stage/runner.tar.gz" -C "$stage/runner"
if [ -n "$deps" ]; then
    part="the package install (the release's bin/installdependencies.sh)"
    mkdir -p "$stage/apt/lists/partial" "$stage/apt/cache/archives/partial"
    cat > "$stage/apt/apt.conf" <<EOF
DPkg::Lock::Timeout "600";
Dir::State::lists "$stage/apt/lists";
Dir::Cache "$stage/apt/cache";
EOF
    sudo env APT_CONFIG="$stage/apt/apt.conf" "$stage/runner/bin/installdependencies.sh"
fi
part='starting the unpacked runner (bin/Runner.Listener --version)'
got=$("$stage/runner/bin/Runner.Listener" --version)
[ "$got" = "$version" ] || { echo "runner-update: the unpacked runner says '$got', not $version" >&2; exit 1; }
part="putting the release into $dir-$version"
rm -rf "$stage/runner/_diag"
# the runner's own settings files, when the one in use has them
for f in .env .path; do
    if [ -f "$used/$f" ]; then cp "$used/$f" "$stage/runner/$f"; fi
done
rm -rf "${dir:?}-$version"
mv "$stage/runner" "$dir-$version"

part="replacing $dir/run.sh"
{
    echo '#!/usr/bin/env bash'
    echo '# Written by tools/env/runner-update.sh, which reads the next line.'
    echo "# runner-update: $version"
    printf 'exec %q "$@"\n' "$dir-$version/run.sh"
} > "$stage/run.sh"
chmod +x "$stage/run.sh"
mv "$stage/run.sh" "$dir/run.sh"

part='removing the releases no longer used'
# Releases before the one in use are no longer started by anything.
for old in "$dir"-*; do
    if [ "$old" != "$dir-$version" ] && [ "$old" != "$used" ]; then rm -rf "$old"; fi
done
echo "runner-update: ${have:-no runner} -> $version ($dir-$version)"
