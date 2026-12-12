#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Every vendored file is the upstream file: each third_party/*/UPSTREAM lists
# its files with their sha256, and the files in the tree have those hashes.
# gate-row: row: sha256  third_party files are the upstream files (UPSTREAM)
# gate-row: run: tools/gate/rows/tools-upstream-files.sh
# gate-row: scope: all
set -u
for u in third_party/*/UPSTREAM; do
  (cd "${u%/UPSTREAM}" && awk 'NF==2 && $1 ~ /^[0-9a-f]{64}$/ {print $1 "  " $2}' UPSTREAM | sha256sum --quiet -c -) || exit 1
done
