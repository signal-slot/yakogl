<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# `tools/cts/testdata/pi4-slice/`

Synthetic reTerminal (CM4) runs for `tools/cts/pi4-slice-selftest.sh`; no
board ran them and they hold no serial, MAC or address. The commit
`0123456789abcdef0123456789abcdef01234567` is made up.

- `2026-12-08-reterminal-pi4-gles3-01234567-rows01-02/`: a two-image
  dEQP-GLES3 session (A1 with a tally and no console header, B1 with one).
- `2026-12-08-reterminal-pi4-gles2-01234567-rows01-02/`: a two-image
  dEQP-GLES2 session (AL, D).
- `records/20261208-1010-GT-89abcdef/`: a `tools/board.sh reterminal run`
  record of a gl_test image (meta.txt, console.txt, INDEX.txt).
- `records/20261208-1020-GM-89abcdef/`: the same for a glmark2-es2 image
  (the GM row of a common run; a short scene list and a score line).
