#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The licence audit (tools/license_audit.py): an SPDX header or an
# allowlist row for every tracked file. Its scope is `licence`, which every
# change reaches, so a diff that reaches no `tools` path (a data file under
# tools/v3d) still meets it: every added or changed file is a tracked file
# the audit reads. The --fail-on classes are written down here once
# (tools/cts/cts-selftest.sh check 57 reads them from this file).
# gate-row: row: tools   licence audit (SPDX header or allowlist row for every tracked file)
# gate-row: run: tools/gate/rows/licence-audit.sh
# gate-row: scope: licence
set -u
exec python3 -I tools/license_audit.py --fail-on missing-spdx,unknown-id,third-party-mismatch,generated-mismatch,unused-license,undecided
