<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 129-133 (entries 128-132)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-03, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-x2-05769bf2-rows129-133`, rows 129-133 of `tools/cts/imx8mp-gles3-tree.txt` (entries 128-132, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261203-1454-es3-05769bf2-rows129-133-464ea9ed`.

## What ran

Run 2026-12-03, 14:54-15:03 UTC (the board's clock): rows 129-133 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=128-132`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 2e3c05422524e7c8480d51af27f58aadde08c397b223ad1607a27c290161099e x2/es3-05769bf2/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-05769bf2.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     233864 KB       256 MB     89.21%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 05769bf2c24a00a8c69c608c2310c0edab3f807c --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows129-133-<image sha8>`):

```
TREE_ROWS=128-132 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e128 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b0,000202f6,00000000 back_after=63s (kexec-dev: a development run, never a row)
board.sh x2 e129 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a6,00000273,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e130 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f6,0000031b,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e131 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08da,0000030d,00000000 back_after=117s (kexec-dev: a development run, never a row)
board.sh x2 e132 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,000000f0,00000000 back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e128 | 0 | done | absent | 63s | - | 1 | 760 | 758 | 2 | 0 | 0 | - |
| e129 | 0 | done | absent | 54s | - | 0 | 627 | 627 | 0 | 0 | 0 | - |
| e130 | 0 | done | absent | 56s | - | 0 | 795 | 795 | 0 | 0 | 0 | - |
| e131 | 0 | done | absent | 117s | - | 0 | 781 | 781 | 0 | 0 | 0 | - |
| e132 | 0 | done | absent | 61s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e128: 2 failing: crc:423d; dEQP-GLES3.functional.uniform_api.random.83
- e129: none named
- e130: none named
- e131: none named
- e132: none named

## Console

Not captured by `tools/board.sh` (`BOARD_UART` unset): the X2's UART2 reached this session only through
connected's serial-console lease of the console resource (target `x2-console`, read through the console
MCP), which holds the bridge's one client connection. That console was read, never written, and nothing
from it is committed (no `console.txt`, `e<NN>.console.txt` or `console-scan.txt`).

How it was read: every boot of the slice (the five rows and e128's one name page, six boots) was searched
right after it ended, before it dropped out of the MCP's 1 MiB buffer, with the regular expression
`recovering the GPU \(|gc_wdog_arm: (FAILED|feeding bound|proof)|ZEPHYR FATAL|deqp: summary...`, each search
starting where the previous boot's summary ended. The offsets of consecutive summaries never jumped by
more than the buffer, so no boot's span was skipped.

**No GPU recovery, no watchdog end and no fatal error was printed in any of the six boots.** Each boot
printed the dEQP totals and its summary line, and they agree with the record words and `results.tsv`:

```
e128 deqp: summary: 760 cases begun, 760 with a result, 0 without   (done: 758 passed, 2 failed, 0 not supported; the same in its page)
e129 deqp: summary: 627 cases begun, 627 with a result, 0 without   (done: 627 passed, 0 failed, 0 not supported)
e130 deqp: summary: 795 cases begun, 795 with a result, 0 without   (done: 795 passed, 0 failed, 0 not supported)
e131 deqp: summary: 781 cases begun, 781 with a result, 0 without   (done: 781 passed, 0 failed, 0 not supported)
e132 deqp: summary: 240 cases begun, 240 with a result, 0 without   (done: 240 passed, 0 failed, 0 not supported)
```

(Every boot also printed `complete=1` and `0 warnings`.) `resets=absent` is `board.sh`'s; the recovery
count above is from the MCP read, not from a `console-scan.txt`. Every run ended with the image's own
reset, so WDOG1 expiring on a hung image is still not observed on the X2.

The console of `e128-p0` (a full rerun of e128) shows its two fails by name, each after the line
`I: yakogl: online shaderc: link error: the constant registers the two stages need (...: uniforms and
literals) exceed the 320 this GPU has`:

```
deqp: Fail dEQP-GLES3.functional.uniform_api.random.23     (vertex 0, fragment 377)
deqp: Fail dEQP-GLES3.functional.uniform_api.random.83     (vertex 372, fragment 0)
```

## Session notes

- **Board and image.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, off the farm since
  2026-11-16 (owner's rule of 2026-11-27). The image is the campaign commit's (`05769bf2`), built for
  `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `gc_wdog_arm: armed`)
  from a clean worktree of `05769bf2`, with a gles3 stage 1 built in the same session from VK-GL-CTS
  `93bca01`. The stage 1 libraries (`2fff5184`, `7b842c95`) and the table conf (`5b7a6123`) are byte for
  byte those of `rows01-13`; `zephyr.bin` has the same size (16,593,552 bytes) and sha256 **`464ea9ed`**,
  the same as `rows17-34`'s build and not `rows01-13`'s `851891a6` (a build-host difference, not the
  commit; c1 asks for one commit, recipe "Campaign commit and image"). The runner and the loader
  `kexec_zephyr` and `snvs_lpgpr` come from the integration tip `1e5d190c` (`clang -c`, linked with
  `aarch64-zephyr-elf-ld.bfd`; no lld on the host). `board.sh` read the image's build as
  `YAKOGL_SAMPLE_TREE=05769bf2c`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`, footprint
  239,476,736 bytes. This slice ran right after `rows52-57` in the same session.
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh`, `X2_KEEP_KEY=1`, `X2_STOP_APPS=1`
  and `RUN_BOUND=800` (`board.sh x2` does not read it), `BOARD_UART` unset, `NAMES` unset (names on). No
  container was running on the board (`containers=0`). One wrapper call, `TREE_ROWS=128-132`, under
  `timeout` with a host-side guard that would stop it after 900 s without a new `=== e` line; the guard
  never fired. It ended rc 0 with `X2_KEEP_KEY: the persisted /root/.ssh/authorized_keys is back as it was`.
- **Per entry** (`meta.txt` timeline; wall time from the `=== eNN` line to its `rc=` line, staging and the
  record read included; Linux uptime when the record was read):

  | entry | start (UTC) | ping lost | ssh back | Linux uptime at the read | wall | pages (window) |
  |---|---|---|---|---|---|---|
  | e128 | 14:54:23 | 9 s | 55 s | 22 s | 77 s | 1 (14:55-14:57, 78 s) |
  | e129 | 14:57:00 | 8 s | 54 s | 19 s | 67 s | - |
  | e130 | 14:58:11 | 9 s | 55 s | 18 s | 67 s | - |
  | e131 | 14:59:22 | 9 s | 115 s | 18 s | 130 s | - |
  | e132 | 15:01:36 | 9 s | 55 s | 22 s | 75 s | - |

  The five rows and one page took 8 min 28 s of wall time (`=== e128` at 14:54:23, `=== e132 rc=0` at
  15:02:51). The longest row is e131: 115 s from the jump to ssh, so about 95 s in the image, far inside the
  600 s WDOG1 window. No row needs re-splitting.
- **Names.** e128's two fails are on one page. One is written `crc:423d`, a CRC with no case in
  `tools/cts/gles3-mustpass.txt`: the console names it `dEQP-GLES3.functional.uniform_api.random.23`, a case
  the mustpass list leaves out but the entry's filter `dEQP-GLES3.functional.uniform_api.random.*` still runs.
  The other is `dEQP-GLES3.functional.uniform_api.random.83` (in the mustpass). Both fail at link time on the
  GC7000UL's 320 constant registers (console lines above).
- **What the counts say.** 3,203 cases begun, 3,201 Pass, 2 Fail, 0 NotSupported, 0 other, 0 without a
  result.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
