<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gl_test at bfd80701

The serial capture lost bytes: the verdict lines of cases 182 (`fsat`),
183 (`unipad`) and 188 (`predif`) are in neither `GT.console.txt` nor the raw
capture, so `cases.tsv` does not name them. The image's closing
`gl_test: all:` line counts no failed, timed out or skipped case.
