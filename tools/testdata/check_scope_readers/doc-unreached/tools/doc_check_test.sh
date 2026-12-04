#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of doc_check.sh that pins today's document, as
# tools/cts/check-gles3-failures-doc-selftest.sh did before c35b3702: the
# pull request that writes the table into docs/table.md does not run this
# row, and main is red after it.
here=$(cd "$(dirname "$0")" && pwd)
sh "$here/doc_check.sh" "$here/testdata/doc/with-table.md" || { echo "FAIL with-table"; exit 1; }
# today's document lacks the section (exit 2)
sh "$here/doc_check.sh" "$here/../docs/table.md" >/dev/null
[ $? -eq 2 ] || { echo "FAIL: current doc: exit $?"; exit 1; }
echo "doc_check_test: ok"
