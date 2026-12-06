# Verdin iMX95 dEQP-GLES2, rows T6S4R01-T6S4R08 on Zephyr from f00ec7b5

Session S4 of the dEQP-GLES2 tree run of 2026-12-06 (issue #7): rows T6S4R01 to T6S4R08 of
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
| T6S4R01 | cd9fcc820d0523e0b891c46d253f69409ba99b5a184fad070e104ee4a85ab723 |
| T6S4R02 | 75cabc7202a784e27e2875ed6dc67c17a198a6fb9eb9603115b0b9abbcfbe384 |
| T6S4R03 | e461f169f366717b0fd993fe50f7a78cb6ea3be45156d965371269a825e99bef |
| T6S4R04 | efc4f62a5f47c986d476684b30a0e3f69241d2569c695ff71842e31eb032dff5 |
| T6S4R05 | 2dc164544f6dafe745305cc83d6f370178060674e7348c5929ecf0a10643065e |
| T6S4R06 | b9ba814da8bd49857cea3ef9940dfaa59dcf0966feb8b6efceb9da42ecdca0cf |
| T6S4R07 | e4a80f5b3f0c476be8923a7f70bb6baee394f6d34f9bf2230fad523124ded1a5 |
| T6S4R08 | 19cc226e81902bf4705d2c7707b94f5feab3572d1204a18f33173adefb6d634d |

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
  passes with 8 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit f00ec7b5436257747cb36fd89fbe1746e541d597 --session S4`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S4R01 | 395 | 350 | 45 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 18 | 61 |
| 2 | T6S4R02 | 367 | 323 | 42 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 17 | 60 |
| 3 | T6S4R03 | 380 | 313 | 65 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 18 | 60 |
| 4 | T6S4R04 | 307 | 261 | 27 | 4 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 13 | 60 |
| 5 | T6S4R05 | 480 | 361 | 26 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 17 | 61 |
| 6 | T6S4R06 | 404 | 371 | 12 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 15 | 61 |
| 7 | T6S4R07 | 366 | 341 | 12 | 3 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 15 | 61 |
| 8 | T6S4R08 | 122 | 67 | 35 | 17 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 8 | 48 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S4R01: deqp: summary: 395 cases begun, 395 with a result, 0 without
T6S4R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R01: yakogl: draws refused 0
T6S4R01: yk-record: 594b0201 00000002 00000000 00000000
T6S4R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 18115 ms
T6S4R02: deqp: summary: 367 cases begun, 367 with a result, 0 without
T6S4R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R02: yakogl: draws refused 0
T6S4R02: yk-record: 594b0201 00000002 00000000 00000000
T6S4R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16561 ms
T6S4R03: deqp: summary: 380 cases begun, 380 with a result, 0 without
T6S4R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R03: yakogl: draws refused 0
T6S4R03: yk-record: 594b0201 00000002 00000000 00000000
T6S4R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 17770 ms
T6S4R04: deqp: summary: 307 cases begun, 307 with a result, 0 without
T6S4R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R04: yakogl: draws refused 0
T6S4R04: yk-record: 594b0201 00000002 00000000 00000000
T6S4R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 13352 ms
T6S4R05: deqp: summary: 480 cases begun, 480 with a result, 0 without
T6S4R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R05: yakogl: draws refused 0
T6S4R05: yk-record: 594b0201 00000002 00000000 00000000
T6S4R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16669 ms
T6S4R06: deqp: summary: 404 cases begun, 404 with a result, 0 without
T6S4R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R06: yakogl: draws refused 0
T6S4R06: yk-record: 594b0201 00000002 00000000 00000000
T6S4R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 14666 ms
T6S4R07: deqp: summary: 366 cases begun, 366 with a result, 0 without
T6S4R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R07: yakogl: draws refused 0
T6S4R07: yk-record: 594b0201 00000002 00000000 00000000
T6S4R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 14971 ms
T6S4R08: deqp: summary: 122 cases begun, 122 with a result, 0 without
T6S4R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R08: yakogl: draws refused 0
T6S4R08: yk-record: 594b0201 00000002 00000000 00000000
T6S4R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 8065 ms
```

Session: 2675 cases in `results.tsv`: 2387 Pass, 264 Fail, 24 NotSupported.

## Resets

Row status: 8 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
