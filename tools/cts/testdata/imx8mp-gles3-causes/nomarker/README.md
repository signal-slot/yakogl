<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# made-up slice without a `## Resets and hangs` section

Verbatim verdict lines, as board.sh x2 prints them (the same line twice, as the README and its tally print it):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0844,000001c2,00000000 back_after=58s
board.sh x2 e01 rc=0 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=1 record=594b0844,000001c2,00000000 back_after=612s
board.sh x2 e01 rc=0 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=1 record=594b0844,000001c2,00000000 back_after=612s
board.sh x2 e02 rc=1 verdict=no_record boot=kexec-dev DEV boot_verdict=complete result=none resets=absent record=absent back_after=1500s
board.sh x2 e03 rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=0 record=absent back_after=?s
board.sh x2 e04 rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none resets=absent record=absent back_after=?s
```

Console scan:

- `tools/cts/imx8mp-console-scan.py` over the 5 consoles: `recoveries 0` on every row but e00, no `NO FINISH` line;
- e00 (srgb blend, depth): `recoveries 2`. Two fence timeouts, each followed by a GPU reset.
- e03 (2d filtering): `recoveries 0`.
