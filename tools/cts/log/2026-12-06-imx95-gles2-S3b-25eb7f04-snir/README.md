# Verdin iMX95 dEQP-GLES2, rows T6S3R16-T6S3R30 on Zephyr from 25eb7f04, shader NIR switch on

Session S3b of the dEQP-GLES2 tree run of 2026-12-06 with `CONFIG_YAKOGL_MALI_SHADER_NIR=y` (issue #25324): rows T6S3R16 to T6S3R30 of
`tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image` rows, unchanged), one Zephyr image per
row, on the Toradex Verdin iMX95 (Mali-G310) on its Mallow carrier, each started by U-Boot's
one-shot hook from the eMMC. Times are host time (JST).

## What ran, against what

- Commit `25eb7f04` (`25eb7f044c712bfd38b5476c90639930e7b54b17`, branch `issue/25324`: main with the shader NIR line on top), built from a checkout of it:
  stage 1 `tools/cts/cts-build-zephyr.sh` with `BOARD=verdin_imx95/mimx9596/a55` (VK-GL-CTS 93bca018,
  the recipe of `tools/cts/deps.toml` `DEQP_WORK`), the firmware header from `driver/tools/mkmalifw.sh`
  (`MALI_CSFFW`, not committed), stage 2 `tools/cts/imx95-deqp-images.sh tools/cts/mali-gles2-tree.txt <img-dir>`
  with `-DCONFIG_YAKOGL_MALI_SHADER_NIR=y` added to each image's cmake line (no change to the tree or the table);
  every image's `zephyr/.config` has `CONFIG_YAKOGL_MALI_SHADER_NIR=y`.
- Every `.built` line ends `build=v0.1.0-6172-g25eb7f044c`; every console prints `vi95_deqp: build
  v0.1.0-6172-g25eb7f044c`. Lifetime 600 s (`fed until 600 s of uptime`) plus WDOG3's 60 s.

| label | sha256 of zephyr.bin (`.built`, equal to the staged file read back on the board) |
|---|---|
| T6S3R16 | f17e2abd56876f7df5e498d38abdc30f63a820ba80cf4530e33444b04bb88ecb |
| T6S3R17 | 6d48065a218424ddd40707196415ee17c392c6a8a8bbb9aac4dd039ec62f6a0e |
| T6S3R18 | 10316f6db94fcf3b96336c5c74f84c108e45cd6d7744949eb6e7e2b490863deb |
| T6S3R19 | 24a579ffea40db68e9afe304682e4b5fde06f856c63d098d0b94f99ea3d1ca2f |
| T6S3R20 | c3f943c1a0bdf528a8fe22ec1cb39fe6e909b79f0fb44a68ce5f9c061fa48ca8 |
| T6S3R21 | 70921aa4d7a2206ffde08c704dd914080b0b3a5cdc0c8622aa0d5388dbfa8b92 |
| T6S3R22 | 22bef870824c46a5c387d1a440350d114e815c4f459dbe160fdf966ad280ac23 |
| T6S3R23 | cee560b9dd919a977afb8c22619546ce8968d1b5e5a968a14d5e465ee6120cf7 |
| T6S3R24 | 3156bde2b24506761dbef5874b1a3bf0dde6cb14d47746667af12764cf500eb9 |
| T6S3R25 | d28804b3612e67c260e072bd90e65f5036270b85f113caf791092e88d66109c1 |
| T6S3R26 | d3be733c6e34dc1f4d323186f00c69b1cfd2686d7b130d90f1e34156a9b9ee10 |
| T6S3R27 | fef6ff5bf7f207b083ee0e3fa2cecfda93d8a85c88adf08b303e6e89d8786bd6 |
| T6S3R28 | 362bcb2de0da6dca39a03ed862b8fd8a11c33431b765e90bc6f83a7dbfdd5097 |
| T6S3R29 | 5bc4f7885baa2bbd1c32f753f1170807dbdd66d5566027e66136a2d61f8dada6 |
| T6S3R30 | 2767822b9a2ccb00647afc59a3ae09ce378c80b08dd3bfc0a4279399f948eb68 |

## The route, per row

Host environment: `BOARD_HOST` (ssh to the board's Linux) and the console bridge as an RFC 2217
URL (names only). One console capture ran through the whole session. Per row:

1. ssh: `cat > /var/yakogl/<LABEL>.bin.part`, `sync`, `mv` to `/var/yakogl/<LABEL>.bin`; after
   `echo 3 > /proc/sys/vm/drop_caches` its sha256 equal to the host's;
2. `fw_setenv yako_file /var/yakogl/<LABEL>.bin; fw_setenv yako_once 1`, a marker line
   `yakogl-row-start <LABEL>` written to the console UART, `systemctl reboot`;
3. U-Boot's `bootcmd` (`run yako_hook; bootflow scan -b`) runs the hook: `yakogl-netboot: once=1`,
   `saveenv` (clears `yako_once`), `ext4load mmc 0:2 0xd0000000 <file>`, `yakogl-netboot: go
   0xd0000000`, `dcache off; icache flush; go`;
4. the image ends with PSCI `SYSTEM_RESET`; the board boots its Linux by itself; ssh answers
   from a new `boot_id`; `yako_once` read empty; the staged file removed.

`bootcmd` and the boot partitions were not written. At the end of the session `yako_once` is
empty and `yako_file` is back to the value found at its start.

## Files

- `console/<LABEL>.log`: the row's console from U-Boot's `yakogl-netboot: once=1` to the last
  line before the next `U-Boot SPL` banner, cut from the session capture by the marker line; the
  host time stamps are dropped. `tools/cts/imx95-redact-check.py --fix` then `--check`: clean.
  Each has a `.license` sidecar.
- `rows.tsv`: `tools/cts/imx95-rows-tsv.py --out rows.tsv --lifetime-s 600 console`; `--check`
  passes with 15 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit 25eb7f044c712bfd38b5476c90639930e7b54b17 --session S3b`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S3R16 | 100 | 94 | 6 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 9 | 47 |
| 2 | T6S3R17 | 300 | 225 | 75 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 26 | 63 |
| 3 | T6S3R18 | 200 | 134 | 66 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 14 | 61 |
| 4 | T6S3R19 | 300 | 281 | 19 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 28 | 62 |
| 5 | T6S3R20 | 100 | 95 | 5 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 9 | 48 |
| 6 | T6S3R21 | 200 | 115 | 85 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 12 | 48 |
| 7 | T6S3R22 | 200 | 79 | 121 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 13 | 61 |
| 8 | T6S3R23 | 400 | 400 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 43 | 80 |
| 9 | T6S3R24 | 248 | 248 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 17 | 60 |
| 10 | T6S3R25 | 34 | 34 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 42 |
| 11 | T6S3R26 | 34 | 34 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 42 |
| 12 | T6S3R27 | 35 | 35 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 42 |
| 13 | T6S3R28 | 35 | 35 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 42 |
| 14 | T6S3R29 | 35 | 35 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 41 |
| 15 | T6S3R30 | 35 | 35 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 43 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S3R16: deqp: summary: 100 cases begun, 100 with a result, 0 without
T6S3R16: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R16: yakogl: draws refused 0
T6S3R16: yk-record: 594b0201 00000002 00000000 00000000
T6S3R16: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 9323 ms
T6S3R17: deqp: summary: 300 cases begun, 300 with a result, 0 without
T6S3R17: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R17: yakogl: draws refused 0
T6S3R17: yk-record: 594b0201 00000002 00000000 00000000
T6S3R17: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 26314 ms
T6S3R18: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R18: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R18: yakogl: draws refused 0
T6S3R18: yk-record: 594b0201 00000002 00000000 00000000
T6S3R18: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 13889 ms
T6S3R19: deqp: summary: 300 cases begun, 300 with a result, 0 without
T6S3R19: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R19: yakogl: draws refused 0
T6S3R19: yk-record: 594b0201 00000002 00000000 00000000
T6S3R19: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 27728 ms
T6S3R20: deqp: summary: 100 cases begun, 100 with a result, 0 without
T6S3R20: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R20: yakogl: draws refused 0
T6S3R20: yk-record: 594b0201 00000002 00000000 00000000
T6S3R20: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 9350 ms
T6S3R21: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R21: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R21: yakogl: draws refused 0
T6S3R21: yk-record: 594b0201 00000002 00000000 00000000
T6S3R21: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 12347 ms
T6S3R22: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R22: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R22: yakogl: draws refused 0
T6S3R22: yk-record: 594b0201 00000002 00000000 00000000
T6S3R22: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 12577 ms
T6S3R23: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S3R23: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R23: yakogl: draws refused 0
T6S3R23: yk-record: 594b0201 00000001 00000000 00000000
T6S3R23: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 42572 ms
T6S3R24: deqp: summary: 248 cases begun, 248 with a result, 0 without
T6S3R24: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R24: yakogl: draws refused 0
T6S3R24: yk-record: 594b0201 00000001 00000000 00000000
T6S3R24: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 17340 ms
T6S3R25: deqp: summary: 34 cases begun, 34 with a result, 0 without
T6S3R25: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R25: yakogl: draws refused 0
T6S3R25: yk-record: 594b0201 00000001 00000000 00000000
T6S3R25: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4734 ms
T6S3R26: deqp: summary: 34 cases begun, 34 with a result, 0 without
T6S3R26: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R26: yakogl: draws refused 0
T6S3R26: yk-record: 594b0201 00000001 00000000 00000000
T6S3R26: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4547 ms
T6S3R27: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R27: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R27: yakogl: draws refused 0
T6S3R27: yk-record: 594b0201 00000001 00000000 00000000
T6S3R27: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4912 ms
T6S3R28: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R28: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R28: yakogl: draws refused 0
T6S3R28: yk-record: 594b0201 00000001 00000000 00000000
T6S3R28: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4714 ms
T6S3R29: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R29: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R29: yakogl: draws refused 0
T6S3R29: yk-record: 594b0201 00000001 00000000 00000000
T6S3R29: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4918 ms
T6S3R30: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R30: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R30: yakogl: draws refused 0
T6S3R30: yk-record: 594b0201 00000001 00000000 00000000
T6S3R30: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4696 ms
```

Session: 2256 cases in `results.tsv`: 1879 Pass, 377 Fail.

## Resets

Row status: 15 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
