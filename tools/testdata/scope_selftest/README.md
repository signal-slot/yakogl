<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

Fixtures of tools/check_scope_selftest.sh. tree/ stands for the repository at
the parent of c35b3702 (the document and the two rows that read it);
record.json is the reads record of main (@COMMIT@ is filled in by the test);
record-dropped.json lost the self-test's read of the document; readers.txt
lists the rows that read docs/es3-cts-failures.md (the row listing).
c35b3702 changed docs/es3-cts-failures.md and docs/es3/am62p-gles3-notpass.tsv.
