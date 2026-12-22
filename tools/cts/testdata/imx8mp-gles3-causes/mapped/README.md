<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# made-up slice: a stopped entry and a recovering entry, each mapped by a cause-map line

```
board.sh x2 e00 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e2,000f0081,00010000 back_after=153s
board.sh x2 e01 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=27 record=594b083a,001200ab,00000000 back_after=111s
board.sh x2 e02 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=3 record=594b083a,001200ab,00000000 back_after=90s
```
