#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of doc_check.sh on fixtures: the checked-in documents under
# tools/testdata/doc/, and a copy written under a scratch directory. It does
# not read docs/table.md (a comment names nothing).
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d) || exit 2
trap 'rm -rf "$t"' EXIT
repo=$t/repo
mkdir -p "$repo/docs"
sh "$here/doc_check.sh" "$here/testdata/doc/with-table.md" || { echo "FAIL with-table"; exit 1; }
sh "$here/doc_check.sh" "$here/testdata/doc/without-table.md" >/dev/null
[ $? -eq 2 ] || { echo "FAIL without-table"; exit 1; }
# a scratch tree with the live document's name: written, then read there
printf '## Table\n' > "$repo/docs/table.md"
sh "$here/doc_check.sh" "$repo/docs/table.md" || { echo "FAIL scratch copy"; exit 1; }
cd "$repo" || exit 2
sh "$here/doc_check.sh" docs/table.md || { echo "FAIL scratch copy, relative"; exit 1; }
echo "doc_check_test: ok"
