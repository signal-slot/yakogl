#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Pack job_ref.c's cases with Mesa's own packer and compare the bytes with
# job_ref.expected (the reference src/job.rs's tests include).
#
#   tools/mali/panfrost/job_ref.sh <Mesa 26.2.1 src/panfrost/genxml/v7.xml>
#
# v7.xml is read from the Mesa 26.2.1 release tarball (the one
# third_party/mesa-26.2.1/UPSTREAM names); the generator and its helper
# header are the vendored third_party/mesa-26.2.1/src/panfrost/genxml/
# gen_pack.py and pan_pack_helpers.h. JOB_REF_UPDATE=1 rewrites
# job_ref.expected instead of comparing.
set -euo pipefail
xml=${1:?usage: $0 <Mesa 26.2.1 src/panfrost/genxml/v7.xml>}
xml=$(cd "$(dirname "$xml")" && pwd)/$(basename "$xml")
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
m=$root/third_party/mesa-26.2.1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
PYTHONDONTWRITEBYTECODE=1 python3 -I "$m/src/panfrost/genxml/gen_pack.py" "$xml" > "$tmp/v7_pack.h"
cc -std=gnu11 -O1 -Wall -Werror -DUTIL_ARCH_LITTLE_ENDIAN=1 -DUTIL_ARCH_BIG_ENDIAN=0 \
  -I"$tmp" -I"$m/src/panfrost" -I"$m/src" -I"$m/include" "$here/job_ref.c" -lm -o "$tmp/job_ref"
"$tmp/job_ref" > "$tmp/out"
if [ "${JOB_REF_UPDATE-}" = 1 ]; then
  cp "$tmp/out" "$here/job_ref.expected"
  echo "job_ref.sh: rewrote job_ref.expected ($(wc -l < "$tmp/out") cases)"
else
  diff "$tmp/out" "$here/job_ref.expected" && echo "job_ref.sh: $(wc -l < "$tmp/out") cases match job_ref.expected"
fi
