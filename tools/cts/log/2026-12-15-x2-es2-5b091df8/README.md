<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES2 regression rows, measured on the Armadillo-X2

commit 5b091df8e18fefc73b3ef67908c65072511328c5

These ES 2.0 regression rows were measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with `tools/board.sh x2`, not on the Verdin i.MX8MP, which is off the farm. The rows are entries of `tools/cts/imx8mp-full-tree.txt`; the baseline they are compared with is `tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv` (`python3 -I tools/cts/imx8mp-es2-regress.py <this directory>`). One directory holds all board sessions of the commit; a session adds its entries to it (`tools/cts/x2-es2-slice.py`).

Entries in this directory: 20, 21, 22, 23, 24, 25, 26, 27, 28.

Records (gitignored): `20261215-0604-es2-5b091df8`

## Verdict lines

Verbatim from `tools/board.sh x2`, one per entry:

```
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087e,0000035f,00000000 back_after=130s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b084e,000002c7,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,000000ed,00000009 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,0000018c,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a6,000004f3,00000000 back_after=79s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0874,0000025a,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0836,0000023b,00000000 back_after=102s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c6,000000fe,00050000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c8,000000eb,00000019 back_after=218s (kexec-dev: a development run, never a row)
```

`results.tsv` is the count table of these entries; `cases.tsv` is read from it by `tools/cts/slices.py cases` (`listed=notpass`).
