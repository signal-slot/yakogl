# Verdin iMX95 dEQP-GLES2, rows T6S1R13-T6S1R24 on Zephyr from f00ec7b5

Session S1b of the dEQP-GLES2 tree run of 2026-12-06 (issue #7): rows T6S1R13 to T6S1R24 of
`tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image` rows, unchanged), one Zephyr image per
row, on the Toradex Verdin iMX95 (Mali-G310) on its Mallow carrier, each started by U-Boot's
one-shot hook from the eMMC. Times are host time (JST).

## What ran, against what

- Commit `f00ec7b5` (`f00ec7b5436257747cb36fd89fbe1746e541d597`, on `origin/main`), built from a detached checkout of it:
  stage 1 `tools/cts/cts-build-zephyr.sh` with `BOARD=verdin_imx95/mimx9596/a55` (VK-GL-CTS 93bca018,
  the recipe of `tools/cts/deps.toml` `DEQP_WORK`), the firmware header from `driver/tools/mkmalifw.sh`
  (`MALI_CSFFW`, not committed), stage 2 `tools/cts/imx95-deqp-images.sh tools/cts/mali-gles2-tree.txt <img-dir>`.
- Every `.built` line ends `build=v0.1.0-5773-gf00ec7b543`; every console prints `vi95_deqp: build
  v0.1.0-5773-gf00ec7b543`. Lifetime 600 s (`fed until 600 s of uptime`) plus WDOG3's 60 s.

| label | sha256 of zephyr.bin (`.built`, equal to the staged file read back on the board) |
|---|---|
| T6S1R13 | 02f943b789ca2b9822aca9808048278b5d425a71bbc9173e1e2450a4e8636ff2 |
| T6S1R14 | b91d466f42310977394b44b6622390c6d9e3b6c68420cb921d30554ec7e1a7bc |
| T6S1R15 | 5fe30be65bbeadeaebe855dc2f5ac2bb695d1953f6f445bec6ff4592a4d6e9be |
| T6S1R16 | 82cb44ff726fec227894a06462d889ce98326569bfc6eafe118e6285819425de |
| T6S1R17 | 9778aff320e3818c39e14099343115f9a3d8b8bc27ea35a16eaff908ac4bb78d |
| T6S1R18 | a69faa76dfedd5135d30aab8075030877eea9cc41eeee9284f31f700c2ab8072 |
| T6S1R19 | 7ee46cf3e9840c09fce4f12759bf592504fc31574ed8ab265a254921ee67222a |
| T6S1R20 | 3d0bdfa38c0ca756225730a0ec657aa9e49220f70cf96749b85309c563b6d511 |
| T6S1R21 | 5bc5302b24221ef51b3fec8ba567e2426eca2d09c0bcf2dd41c72a58ab8bcc57 |
| T6S1R22 | 98995f322094e5b40186c9de652c0a49a9dbcb77b299b2f7320d3850f26de70b |
| T6S1R23 | 6ba35eed6ecfd690707ed045bb1bf461330a1234b7bbf544012ccbdd52376f72 |
| T6S1R24 | 04b12c14d2883b4aee8f723c524404249dfce80f5b404aadaf51927edb1cd6e8 |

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
  passes with 12 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit f00ec7b5436257747cb36fd89fbe1746e541d597 --session S1b`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S1R13 | 36 | 36 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 41 |
| 2 | T6S1R14 | 112 | 108 | 4 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 17 | 60 |
| 3 | T6S1R15 | 80 | 74 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 15 | 60 |
| 4 | T6S1R16 | 192 | 192 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 36 | 80 |
| 5 | T6S1R17 | 90 | 90 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 28 | 67 |
| 6 | T6S1R18 | 58 | 15 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 4 | 42 |
| 7 | T6S1R19 | 343 | 244 | 99 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 22 | 62 |
| 8 | T6S1R20 | 336 | 272 | 64 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 23 | 60 |
| 9 | T6S1R21 | 294 | 246 | 48 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 16 | 60 |
| 10 | T6S1R22 | 294 | 247 | 47 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 20 | 60 |
| 11 | T6S1R23 | 203 | 203 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 30 | 67 |
| 12 | T6S1R24 | 374 | 374 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 33 | 81 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S1R13: deqp: summary: 36 cases begun, 36 with a result, 0 without
T6S1R13: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R13: yakogl: draws refused 0
T6S1R13: yk-record: 594b0201 00000001 00000000 00000000
T6S1R13: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3078 ms
T6S1R14: deqp: summary: 112 cases begun, 112 with a result, 0 without
T6S1R14: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R14: yakogl: draws refused 0
T6S1R14: yk-record: 594b0201 00000002 00000000 00000000
T6S1R14: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16599 ms
T6S1R15: deqp: summary: 80 cases begun, 80 with a result, 0 without
T6S1R15: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R15: yakogl: draws refused 0
T6S1R15: yk-record: 594b0201 00000001 00000000 00000000
T6S1R15: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 15001 ms
T6S1R16: deqp: summary: 192 cases begun, 192 with a result, 0 without
T6S1R16: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R16: yakogl: draws refused 0
T6S1R16: yk-record: 594b0201 00000001 00000000 00000000
T6S1R16: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 36363 ms
T6S1R17: deqp: summary: 90 cases begun, 90 with a result, 0 without
T6S1R17: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R17: yakogl: draws refused 0
T6S1R17: yk-record: 594b0201 00000001 00000000 00000000
T6S1R17: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 28295 ms
T6S1R18: deqp: summary: 58 cases begun, 58 with a result, 0 without
T6S1R18: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R18: yakogl: draws refused 0
T6S1R18: yk-record: 594b0201 00000001 00000000 00000000
T6S1R18: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4408 ms
T6S1R19: deqp: summary: 343 cases begun, 343 with a result, 0 without
T6S1R19: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R19: yakogl: draws refused 0
T6S1R19: yk-record: 594b0201 00000002 00000000 00000000
T6S1R19: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 22477 ms
T6S1R20: deqp: summary: 336 cases begun, 336 with a result, 0 without
T6S1R20: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R20: yakogl: draws refused 0
T6S1R20: yk-record: 594b0201 00000002 00000000 00000000
T6S1R20: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 23457 ms
T6S1R21: deqp: summary: 294 cases begun, 294 with a result, 0 without
T6S1R21: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R21: yakogl: draws refused 0
T6S1R21: yk-record: 594b0201 00000002 00000000 00000000
T6S1R21: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16168 ms
T6S1R22: deqp: summary: 294 cases begun, 294 with a result, 0 without
T6S1R22: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R22: yakogl: draws refused 0
T6S1R22: yk-record: 594b0201 00000002 00000000 00000000
T6S1R22: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 19798 ms
T6S1R23: deqp: summary: 203 cases begun, 203 with a result, 0 without
T6S1R23: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R23: yakogl: draws refused 0
T6S1R23: yk-record: 594b0201 00000001 00000000 00000000
T6S1R23: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 30366 ms
T6S1R24: deqp: summary: 374 cases begun, 374 with a result, 0 without
T6S1R24: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R24: yakogl: draws refused 0
T6S1R24: yk-record: 594b0201 00000001 00000000 00000000
T6S1R24: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 33159 ms
```

Session: 2363 cases in `results.tsv`: 2101 Pass, 262 Fail.

## Resets

Row status: 12 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
