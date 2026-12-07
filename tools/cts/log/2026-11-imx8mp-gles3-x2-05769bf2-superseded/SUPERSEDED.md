<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Superseded: i.MX8MP GLES3 rows 35-51 at 05769bf2 (run 2026-12-02, Armadillo-X2)

This slice was `2026-11-imx8mp-gles3-x2-05769bf2-rows35-51`; its files are unchanged
(the README.md and slice.txt still use the old name). It is superseded by
`../2026-11-16-imx8mp-gles3-05769bf2-rows35-51` (run 2026-12-03, Armadillo-X2): same
rows 35-51 (entries 34-50), same commit, the later run, with the per-entry meta files.

The directory is renamed to end in `-superseded`, not `-rows35-51`, on purpose: it stays
out of the `*-imx8mp-gles3-*-rows*` glob that `imx8mp-gles3-merge.py --check` reads, so
the rows range is there once. It stays a top-level slice because
`tools/cts/slices-selftest.sh` requires every directory under tools/cts/log to be one.
