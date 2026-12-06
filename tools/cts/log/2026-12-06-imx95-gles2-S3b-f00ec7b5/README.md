# Verdin iMX95 dEQP-GLES2, rows T6S3R16-T6S3R30 on Zephyr from f00ec7b5

Session S3b of the dEQP-GLES2 tree run of 2026-12-06 (issue #7): rows T6S3R16 to T6S3R30 of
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
| T6S3R16 | 161d38633877bfc43eeb9abde8f40fc4e3603251747f8c9053415b4235683c61 |
| T6S3R17 | cbb8d5da3d4dd272aa2885be3ab468593f0d053775e66680ba09f14c409d2057 |
| T6S3R18 | 6c92f949d4b907482bee5d8b3e062d35836cd8c90fc476e69a620cff973327aa |
| T6S3R19 | 166ebaa0a0cbfc5a88f167de392fec525f6970057dcf2298fa43c6936af79613 |
| T6S3R20 | aa88fd43d19c7dfcdfaa9f1e5ab0451fb1a1a038111a405e61d34a2a2cc7aa9a |
| T6S3R21 | 66d52357002caaaa3218331e927c48211b15773f095ff458656838a04ff4029d |
| T6S3R22 | 143cc8b0b56de7ef84fe874eedbce1b367843bcab3817d4ceb373a06946fd052 |
| T6S3R23 | d56ba12b7956b47f6c51e9a7d96e60e901701b0fbf86842db9bcdaebdb3307dd |
| T6S3R24 | 9b71c428916684e7870ca74f5c0fa127d57fea9f04bf8750f3a1149a08c6cd94 |
| T6S3R25 | c7c0b526a5faef97bbec05669be2c5647a161f172b644608ea417b68ea4078ec |
| T6S3R26 | d2fbf77e6473c8eacba64eb1939fc7cade5c0a0ccbd6434a148ca7c93e3e2bb1 |
| T6S3R27 | 63786240f1456c1b8c20d7093151af789256d1a2f932fa3a373d43083eb7ab42 |
| T6S3R28 | 37ff18dfb281c6624d0f75ca2b06763475fc30e8961c5f4b6098337b660e4108 |
| T6S3R29 | 5d8e37801ca3507378faac103c70dc9d1ede0fd2e0589d34a8f812df7e6a5941 |
| T6S3R30 | 1f54edd1da07840d5850289a58251d7546360c3261cb0180d4b963ec458d04d7 |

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
  `tools/cts/imx95-uart-slice.py --commit f00ec7b5436257747cb36fd89fbe1746e541d597 --session S3b`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S3R16 | 100 | 73 | 27 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 5 | 42 |
| 2 | T6S3R17 | 300 | 136 | 164 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 14 | 60 |
| 3 | T6S3R18 | 200 | 93 | 107 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 9 | 47 |
| 4 | T6S3R19 | 300 | 225 | 75 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 14 | 60 |
| 5 | T6S3R20 | 100 | 78 | 22 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 5 | 42 |
| 6 | T6S3R21 | 200 | 108 | 92 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 10 | 48 |
| 7 | T6S3R22 | 200 | 46 | 154 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 9 | 48 |
| 8 | T6S3R23 | 400 | 321 | 79 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 22 | 61 |
| 9 | T6S3R24 | 248 | 234 | 14 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 14 | 60 |
| 10 | T6S3R25 | 34 | 21 | 0 | 13 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 41 |
| 11 | T6S3R26 | 34 | 22 | 0 | 12 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 42 |
| 12 | T6S3R27 | 35 | 27 | 0 | 8 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 42 |
| 13 | T6S3R28 | 35 | 28 | 0 | 7 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 41 |
| 14 | T6S3R29 | 35 | 26 | 0 | 9 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 41 |
| 15 | T6S3R30 | 35 | 27 | 0 | 8 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 43 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S3R16: deqp: summary: 100 cases begun, 100 with a result, 0 without
T6S3R16: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R16: yakogl: draws refused 0
T6S3R16: yk-record: 594b0201 00000002 00000000 00000000
T6S3R16: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 5038 ms
T6S3R17: deqp: summary: 300 cases begun, 300 with a result, 0 without
T6S3R17: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R17: yakogl: draws refused 0
T6S3R17: yk-record: 594b0201 00000002 00000000 00000000
T6S3R17: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 14300 ms
T6S3R18: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R18: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R18: yakogl: draws refused 0
T6S3R18: yk-record: 594b0201 00000002 00000000 00000000
T6S3R18: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 9266 ms
T6S3R19: deqp: summary: 300 cases begun, 300 with a result, 0 without
T6S3R19: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R19: yakogl: draws refused 0
T6S3R19: yk-record: 594b0201 00000002 00000000 00000000
T6S3R19: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 14393 ms
T6S3R20: deqp: summary: 100 cases begun, 100 with a result, 0 without
T6S3R20: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R20: yakogl: draws refused 0
T6S3R20: yk-record: 594b0201 00000002 00000000 00000000
T6S3R20: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4811 ms
T6S3R21: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R21: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R21: yakogl: draws refused 0
T6S3R21: yk-record: 594b0201 00000002 00000000 00000000
T6S3R21: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 9678 ms
T6S3R22: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R22: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R22: yakogl: draws refused 0
T6S3R22: yk-record: 594b0201 00000002 00000000 00000000
T6S3R22: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 9300 ms
T6S3R23: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S3R23: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R23: yakogl: draws refused 0
T6S3R23: yk-record: 594b0201 00000002 00000000 00000000
T6S3R23: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 21760 ms
T6S3R24: deqp: summary: 248 cases begun, 248 with a result, 0 without
T6S3R24: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R24: yakogl: draws refused 0
T6S3R24: yk-record: 594b0201 00000002 00000000 00000000
T6S3R24: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 13923 ms
T6S3R25: deqp: summary: 34 cases begun, 34 with a result, 0 without
T6S3R25: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R25: yakogl: draws refused 0
T6S3R25: yk-record: 594b0201 00000001 00000000 00000000
T6S3R25: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 2991 ms
T6S3R26: deqp: summary: 34 cases begun, 34 with a result, 0 without
T6S3R26: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R26: yakogl: draws refused 0
T6S3R26: yk-record: 594b0201 00000001 00000000 00000000
T6S3R26: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 2946 ms
T6S3R27: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R27: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R27: yakogl: draws refused 0
T6S3R27: yk-record: 594b0201 00000001 00000000 00000000
T6S3R27: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3039 ms
T6S3R28: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R28: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R28: yakogl: draws refused 0
T6S3R28: yk-record: 594b0201 00000001 00000000 00000000
T6S3R28: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 2988 ms
T6S3R29: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R29: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R29: yakogl: draws refused 0
T6S3R29: yk-record: 594b0201 00000001 00000000 00000000
T6S3R29: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3049 ms
T6S3R30: deqp: summary: 35 cases begun, 35 with a result, 0 without
T6S3R30: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R30: yakogl: draws refused 0
T6S3R30: yk-record: 594b0201 00000001 00000000 00000000
T6S3R30: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 2978 ms
```

Session: 2256 cases in `results.tsv`: 1465 Pass, 734 Fail, 57 NotSupported.

## Resets

Row status: 15 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.

## Link refusals not in refusals.tsv

`tools/cts/imx95-uart-slice.py` records a refusal only from a console line with the word
"refused". The Mali link refusal "a Mali link whose stages place a varying at different offsets is
not lowered yet" lacks it, so its cases are Fail with no entry in `refusals.tsv`. Their console
lines, verbatim with case, status and row, are in `link-refusals.txt` (the full lines are also in
`console/<LABEL>.log`). The slicer is not changed here.
