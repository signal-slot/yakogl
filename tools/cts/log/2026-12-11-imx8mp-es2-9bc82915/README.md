<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP ES 2.0 regression rows at 9bc82915, measured on the Armadillo-X2

Plan #359 item es2. **Measured on the Armadillo-X2** (Atmark Techno AX2210,
NXP i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin i.MX8MP
(off the farm; same SoC and GPU). The baseline is the Verdin's stage-1 table
`tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv`, unchanged.

One session, 2026-12-11, 17:34 to 18:11 UTC on the host's clock, the 29 rows
of `tools/cts/imx8mp-full-tree.txt`, one jump each (`boot=kexec-dev`, the
crash-route kexec; a development run in `board.sh`'s words, recorded on the X2
by the owner's rule of 2026-11-27).

## What ran

- Commit `9bc82915` (`9bc82915e`), the 9bc82915 campaign's commit, built in a
  clean worktree: `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh
  es2-9bc82915 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt`
  (`armadillo_x2/mimx8ml8/a53`, 29 table rows) over a stage 1 of VK-GL-CTS
  93bca018 built the same day by `tools/cts/deps-env.sh --build --board imx8mp
  IMX8MP_OUT DEQP_STAGE1`. Image sha256
  `e55dd8cd971afaaa1ab6a3599b88687c09a37fd26da8ccf806067889b71d30be`, 10542696
  bytes, footprint 221908992; stamps `YAKOGL_SAMPLE_TREE=9bc82915e
  YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`. Kconfig:
  `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` (the image carries `gc_wdog_arm: armed`).
- The runner and loader are the tip's (`cff840fa`): `tools/board.sh x2 tree`,
  with `kexec_zephyr` and `snvs_lpgpr` built on the host
  (`driver/tools/kexec-zephyr/README.md`; clang with the rust toolchain's
  `ld.lld` for the loader).
- Command shape (names only):
  `NAMES=0 TREE_ROWS=0-28 TREE_IMAGE=<image> BOARD_HOST=<the board resource's ssh destination>
  X2_TOOLS=<dir> X2_KEEP_KEY=1 PATH=tools/cts/x2-ping:$PATH tools/board.sh x2
  tree tools/cts/imx8mp-full-tree.txt <records dir>`. The board is reached by
  ssh alone (no ICMP), so `x2-ping` answers for it. `X2_KEEP_KEY=1`: every
  entry says `key_restore=persisted copy back after the return` with one
  sha256 (`ff97ecf090e0eb62...`).
- No console was captured. The lease's console tool holds the bridge's one
  connection, so `BOARD_UART` and `X2_CONSOLE_LOG` were unset: **recoveries
  and case names were not observed**; the SNVS record is the result. The
  runner's own tally therefore reads no cases (`NoResult`), which is not a
  result: this record has no `results.tsv`.

## One verdict line per entry (`board.sh x2`, as printed)

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0909,00015555,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0913,55555555,00000015 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0890,000005e8,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0884,000003e2,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e8,00000494,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0858,0000044c,00000000 back_after=84s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a2,00000271,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0898,0000076c,00000000 back_after=119s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b080c,00000526,00000000 back_after=101s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087e,0000065f,00000000 back_after=114s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d0,00000088,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00000070,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,00000024,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00000062,000e0000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0860,00000050,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0840,000000c0,00000000 back_after=68s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0874,0000005a,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0834,0000003a,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,00000424,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087e,0000035f,00000000 back_after=128s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b084e,000002c7,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,000000ed,00000009 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,0000018c,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a6,000004f3,00000000 back_after=78s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0874,0000025a,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0836,0000023b,00000000 back_after=106s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c6,000000fe,00050000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c8,000000eb,00000019 back_after=214s (kexec-dev: a development run, never a row)
```

Every entry: `rc=0 verdict=done boot_verdict=complete resets=absent`; the
board was back 32 to 214 s after each jump; the 29 jumps were not retried.

## Reading the records, and the one thing the tool cannot read

`tools/cts/imx8mp-es2-regress.py` reads w1 and w2 of a kind-8 DEQP record
(passed | failed<<16, notsup | other<<16). Entries e00 and e01 print kind 9
(`DEQP_CASES`: two bits a case, 01 = pass), which the tool reports as an
unknown record encoding, exit 2, at e00. This is the same on the
`2026-12-09-x2-gles2-6b7e19ee` record. Read by hand: e00 w1 `00015555` is 9
pairs of `01` (9 of 9 pass); e01 w1 `55555555` and w2 `00000015` are 19 pairs
of `01` (19 of 19 pass). Those are the baseline's 9 and 19. With e00 and e01
given as those counts (a two-line tsv outside the tree) and e02-e28 read as
printed, the tool says `es2 regress: 29/29 entries, 0 worse, 0 missing`, all
29 `same`.

Entries with a non-zero bad count, the same as the baseline: e14 (98 passed,
14 other), e27 (254 passed, 5 other: w2 `00050000`),
and the NotSupported counts of e22 (9) and e28 (25). No entry is worse; none
is better.

The per-entry `meta.txt`, `snvs.txt` and `kexec.log` stay in the raw record
under `records/imx8mp/` on the host (gitignored); the loader log carries the
board's address and the files carry no licence header.
