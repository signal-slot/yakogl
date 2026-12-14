<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Superseded: i.MX8MP GLES3 rows 86-90 at 05769bf2 (Armadillo-X2)

This slice was `2026-11-imx8mp-gles3-x2-05769bf2-rows86-90`; its files are unchanged.
`../2026-12-14-x2-gles3-05769bf2-rows86-90` replaces it: same entries 85-89, same commit, same image
(`851891a6`), the later run, with the console captured by `tools/board.sh x2` itself, so its verdict
lines carry a read GPU recovery count (`resets=0`) where this slice's said `resets=absent` / `unread`,
which `imx8mp-gles3-merge.py --check` refuses. The record words, the counts and the 360 failing case
names are the same in both.
The name ends in `-superseded` so the `*-rows*` globs of `imx8mp-gles3-merge.py --check` skip it.
