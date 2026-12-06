#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# doc_check.sh <document>: exit 0 when the document has a "## Table"
# section, 2 when it lacks one.
grep -q '^## Table$' "$1" || { echo "doc_check: $1 has no Table section"; exit 2; }
