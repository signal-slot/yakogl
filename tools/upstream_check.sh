#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# upstream_check.sh: every file vendored under third_party/ is the upstream
# file: the sha256 its directory's UPSTREAM records. The gate's row is in
# tools/check.rows.
set -u
cd "$(dirname "$0")/.." || exit 2
for u in third_party/*/UPSTREAM; do
  (cd "${u%/UPSTREAM}" && awk 'NF==2 && $1 ~ /^[0-9a-f]{64}$/ {print $1 "  " $2}' UPSTREAM | sha256sum --quiet -c -) || exit 1
done
