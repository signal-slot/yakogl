#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# bir_refs.sh - Mesa 26.2.1's BIR of the arch-7 reference programs
# (tools/mali/testdata/v7), at the three points Mesa prints it, and the
# programs' bytes, drawn on the drm-shim as the Mali-G31. The rules and the
# file format are in tools/mali/bir_refs.py.
#
#   tools/mali/bir_refs.sh [--build-dir <dir>] [--out-dir <dir>] [--jobs <n>] [--scratch <dir>] [<name or glob>...]
set -euo pipefail
exec python3 -I "$(cd "$(dirname "$0")" && pwd)/bir_refs.py" "$@"
