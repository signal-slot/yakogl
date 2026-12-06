# Verdin iMX95 dEQP-GLES2, rows T6S3R01-T6S3R15 on Zephyr from f00ec7b5

Session S3a of the dEQP-GLES2 tree run of 2026-12-06 (issue #7): rows T6S3R01 to T6S3R15 of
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
| T6S3R01 | 7ef6098d6a9b05bf8e99277484dfc46aa57686201f01223502cdcda0134a89d7 |
| T6S3R02 | b0ea8c8ffa2d2326081a450b4ab4af7d04bba9b89b8a75feb9acbd3b2f14884c |
| T6S3R03 | 0feaf03e68b42d0192e2426fd21fa07511a16a0285697410eb2c775c83bf5181 |
| T6S3R04 | 73418222ae4de45757e22d6c1d5587a651d828eae801432a629f8b14d8c38a09 |
| T6S3R05 | 9463fccac0c6c50f66882e35d7ac44ac371c44bb810e7fab6562feb84f7f1725 |
| T6S3R06 | 8c6e669085fde0d43f90f602818b5fd67bef7d20fed691b29f9169a2549619c3 |
| T6S3R07 | 6c04cce23fb863649443dcbb702010b6265e000890e0307979c52dd469623efc |
| T6S3R08 | 1f846703f36b8c654c54492163ed7eba8a79e4e73ee2be047a44bfc79ffe6283 |
| T6S3R09 | 40eb1a11dfe46565ee58280d9fd743f01f160e177c89c04de757cdbeb321eeeb |
| T6S3R10 | 4fdcdb80a6ab2853749c4988712975e22bb59bebe77b9b35f5dd348043b5f6a3 |
| T6S3R11 | 0b35e9e19511910ccb890bde3e3a86735072969380f56bd540157272bee686c2 |
| T6S3R12 | 8f90f2755dbb3202f33de1f9f8a9bd3c51f6f7dab3141abf072145b1e6404fa5 |
| T6S3R13 | db4ee30f585a0633ab87ae768dcc3e5d1cd4d010d001124a0708ced95c9608ec |
| T6S3R14 | 43ff4be02213791b87f13da23a3e6633efb07811b610e2b3ff8b3eb666d12327 |
| T6S3R15 | 2958731fe5fab9abcffe30a3bcce0c5f9b7b5c5a54eec8fb6cf1b703c23ec867 |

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
  `tools/cts/imx95-uart-slice.py --commit f00ec7b5436257747cb36fd89fbe1746e541d597 --session S3a`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S3R01 | 96 | 37 | 16 | 43 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 7 | 48 |
| 2 | T6S3R02 | 160 | 99 | 6 | 55 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 11 | 48 |
| 3 | T6S3R03 | 32 | 25 | 0 | 7 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 42 |
| 4 | T6S3R04 | 64 | 18 | 7 | 39 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 5 | 42 |
| 5 | T6S3R05 | 216 | 100 | 20 | 96 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 14 | 61 |
| 6 | T6S3R06 | 1 | 1 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 0 | 40 |
| 7 | T6S3R07 | 68 | 68 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 41 |
| 8 | T6S3R08 | 208 | 174 | 34 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 13 | 48 |
| 9 | T6S3R09 | 70 | 70 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 5 | 41 |
| 10 | T6S3R10 | 70 | 68 | 2 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 5 | 42 |
| 11 | T6S3R11 | 270 | 227 | 43 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 16 | 60 |
| 12 | T6S3R12 | 324 | 222 | 102 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 19 | 60 |
| 13 | T6S3R13 | 144 | 125 | 19 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 9 | 48 |
| 14 | T6S3R14 | 200 | 26 | 172 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 16 | 60 |
| 15 | T6S3R15 | 300 | 187 | 113 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 15 | 60 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S3R01: deqp: summary: 96 cases begun, 96 with a result, 0 without
T6S3R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R01: yakogl: draws refused 0
T6S3R01: yk-record: 594b0201 00000002 00000000 00000000
T6S3R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 7203 ms
T6S3R02: deqp: summary: 160 cases begun, 160 with a result, 0 without
T6S3R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R02: yakogl: draws refused 0
T6S3R02: yk-record: 594b0201 00000002 00000000 00000000
T6S3R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 10622 ms
T6S3R03: deqp: summary: 32 cases begun, 32 with a result, 0 without
T6S3R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R03: yakogl: draws refused 0
T6S3R03: yk-record: 594b0201 00000001 00000000 00000000
T6S3R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3015 ms
T6S3R04: deqp: summary: 64 cases begun, 64 with a result, 0 without
T6S3R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R04: yakogl: draws refused 0
T6S3R04: yk-record: 594b0201 00000002 00000000 00000000
T6S3R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4997 ms
T6S3R05: deqp: summary: 216 cases begun, 216 with a result, 0 without
T6S3R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R05: yakogl: draws refused 0
T6S3R05: yk-record: 594b0201 00000002 00000000 00000000
T6S3R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 13919 ms
T6S3R06: deqp: summary: 1 cases begun, 1 with a result, 0 without
T6S3R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R06: yakogl: draws refused 0
T6S3R06: yk-record: 594b0201 00000001 00000000 00000000
T6S3R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 418 ms
T6S3R07: deqp: summary: 68 cases begun, 68 with a result, 0 without
T6S3R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R07: yakogl: draws refused 0
T6S3R07: yk-record: 594b0201 00000001 00000000 00000000
T6S3R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4875 ms
T6S3R08: deqp: summary: 208 cases begun, 208 with a result, 0 without
T6S3R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R08: yakogl: draws refused 0
T6S3R08: yk-record: 594b0201 00000002 00000000 00000000
T6S3R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 12672 ms
T6S3R09: deqp: summary: 70 cases begun, 70 with a result, 0 without
T6S3R09: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R09: yakogl: draws refused 0
T6S3R09: yk-record: 594b0201 00000001 00000000 00000000
T6S3R09: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4952 ms
T6S3R10: deqp: summary: 70 cases begun, 70 with a result, 0 without
T6S3R10: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R10: yakogl: draws refused 0
T6S3R10: yk-record: 594b0201 00000002 00000000 00000000
T6S3R10: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 5145 ms
T6S3R11: deqp: summary: 270 cases begun, 270 with a result, 0 without
T6S3R11: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R11: yakogl: draws refused 0
T6S3R11: yk-record: 594b0201 00000002 00000000 00000000
T6S3R11: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 15792 ms
T6S3R12: deqp: summary: 324 cases begun, 324 with a result, 0 without
T6S3R12: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R12: yakogl: draws refused 0
T6S3R12: yk-record: 594b0201 00000002 00000000 00000000
T6S3R12: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 18540 ms
T6S3R13: deqp: summary: 144 cases begun, 144 with a result, 0 without
T6S3R13: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R13: yakogl: draws refused 0
T6S3R13: yk-record: 594b0201 00000002 00000000 00000000
T6S3R13: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 9108 ms
T6S3R14: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R14: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R14: yakogl: draws refused 0
T6S3R14: yk-record: 594b0201 00000002 00000000 00000000
T6S3R14: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 15725 ms
T6S3R15: deqp: summary: 300 cases begun, 300 with a result, 0 without
T6S3R15: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R15: yakogl: draws refused 0
T6S3R15: yk-record: 594b0201 00000002 00000000 00000000
T6S3R15: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 14550 ms
```

Session: 2221 cases in `results.tsv`: 1447 Pass, 534 Fail, 240 NotSupported.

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
