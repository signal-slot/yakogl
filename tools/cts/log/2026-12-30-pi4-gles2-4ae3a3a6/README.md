<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-pi4-gles2-4ae3a3a6: Pi 4 dEQP-GLES2 whole tree at 4ae3a3a6

commit: 4ae3a3a6c3f9a010b7104faa9ce9558298b06de9

Measured on the Raspberry Pi 4 (BCM2711 / V3D 4.2). Every image of
`tools/cts/pi4-full-tree.txt`, built by `tools/cts/pi4-deqp-images.sh` and
run by `tools/board.sh pi4 tree` (tryboot), the two commands of
`tools/cts/board-stage.sh pi4 deqp`, run apart so that the board was not held
while the first images built. Files: `<LABEL>.console.txt` (redacted by
`tools/cts/console-redact.py`, terminal colour codes removed, systemd's
`@1000.service` written `@<uid>.service` so it does not read as an address), `<LABEL>.tally.txt`; `cases.tsv` is read from
the consoles by `tools/cts/slices.py cases`.

How the run was not one pass (the runs replaced here stay on the host):

- NS, S3 and S4 first ended `done_lossy` (the console capture dropped result
  lines) and were run again; S3 needed two reruns.
- T4 was on the board when the host command reached its time limit; its
  `tryboot.txt` was put back with the runner's UNDO line and it ran again.
- DR was first refused: the board held a `yakogl-DR.bin` of an earlier run
  (build e7fda03fc). It was moved off the boot partition, then DR ran.

S1 is the only image whose `board.sh` verdict is not `done`: it is `failed`
because dEQP ran past the image's photo deadline
(`docs/notes/v3d-deqp-record-deadline.md`), so the image printed its
`INCOMPLETE` record. dEQP went on to the end: the console's `deqp: summary:`
line has no case without a result, and every case line arrived.
