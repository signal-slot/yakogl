<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The NanoPC-T6 dEQP-GLES2 whole-tree runner, unattended

The NanoPC-T6 (RK3588, Mali-G610) runs the dEQP-GLES2 tree as one Zephyr
image per row of `tools/cts/mali-gles2-tree.txt`, each started by a kexec
jump out of Armbian (`driver/tools/kexec-zephyr/nanopc-t6.sh --go`, chained
by `tools/board.sh nanopc-t6 tree`). `tools/cts/t6-deqp-images.sh` builds
one image per commit and writes each row's case list into the case slot of
a copy of it (`CONFIG_DEQP_CASE_SLOT`, `tools/cts/mp2-deqp-slot.py`), and,
with `--run`, runs the tree. The 2026-11-17 run
(`d6cdac887:tools/cts/RESULTS.md`, the `t6_deqp` row) still had a person (`T6_HAND`)
watching the console and stepping it between images. Since plan #387's item
t6-runner-host, `--run` is unattended by default. It reads the console from
the environment, judges every row from its console text with a time limit
per row, and keeps each row's whole console in the records directory.

## The environment (names only)

No value of these variables is printed or written into a record or a file
of the tree. Board addresses, ports and UART paths come from the lease or
the shell, never from the checkout.

| What | Variables, the first one set wins |
| --- | --- |
| The board (ssh, root) | `BOARD_HOST`, else the lease of `target:nanopc-t6`: `RESOURCE_NANOPC_T6_SSH` |
| The console (debug UART, 1500000 8N1, read only) | `T6_CONSOLE_CMD` (a command whose stdout is the console; one session for the whole tree, given to the runner as a pty by `t6-console-pty.py`); else `T6_UART` / `BOARD_UART` (a tty or an `rfc2217://` adapter, opened per row); else the lease of `target:nanopc-t6-console` (resource `serial-nanopc-t6`): `<P>_HOST` and `<P>_PORT` for P = `$T6_CONSOLE_LEASE`, `RESOURCE_NANOPC_T6_CONSOLE`, `RESOURCE_SERIAL_NANOPC_T6`, taken as `rfc2217://` and opened once for the whole tree (below) |
| The records directory | the third argument, else `T6_RECORDS`, else `records/nanopc-t6` of the checkout (gitignored) |
| The row timeout | `T6_ROW_TIMEOUT` seconds (default 1800); `T6_POLL_S` (default 5), how often the row is looked at |
| Legacy, attended | `T6_HAND=<name>`: the person at the power switch. `T6_UNATTENDED=0` without `T6_HAND` is refused |

The images come from a build (`DEQP_WORK`, `ZEPHYR_WS`,
`ZEPHYR_SDK_INSTALL_DIR`; `t6-deqp-images.sh --plan` checks them, and
`tools/cts/README.md` has the build recipe).

## Starting it

```sh
# build (once per commit; a fresh <img-dir> per commit)
tools/cts/t6-deqp-images.sh tools/cts/mali-gles2-tree.txt build/t6-img
# the board and the console from the leases (target:nanopc-t6,
# target:nanopc-t6-console), or BOARD_HOST and T6_CONSOLE_CMD / T6_UART
tools/cts/t6-deqp-images.sh --run --dry-run tools/cts/mali-gles2-tree.txt build/t6-img
tools/cts/t6-deqp-images.sh --run tools/cts/mali-gles2-tree.txt build/t6-img
```

`--dry-run` shows what `board.sh` would do and starts no console command.
`--unattended` and `T6_UNATTENDED=1` are still accepted and change nothing.
The runner hands `nanopc-t6.sh --go` a `T6_HAND` that says nobody is at the
power switch (`nobody (T6_UNATTENDED=1: ...)`, in each row's `record.txt`).
The same command resumes a stopped tree: a row whose run directory has an
`INDEX.txt` is skipped.

## Where the records go

Each row is one run directory,
`records/nanopc-t6/<YYYYMMDD-HHMM>-<label>-<sha8>/` (sha8: the first 8 hex
digits of the image's sha256). It holds `board.sh`'s and the runner's files
(`meta.txt`, `INDEX.txt`, `kexec.log`, `record.txt`, the dmesg files) and:

- `uart.log` and `console.txt`: the row's whole console, from the jump
  until the board is back in Armbian. For a row stopped by the timeout,
  `console.txt` is the runner's live capture up to the stop.
- `console-row.txt`: the verdict of `tools/cts/t6-console-row.py`, a header
  and one line `label status seconds P/F/NS/W exit_line`.

The tree directory (`records/nanopc-t6/` by default) also holds `tree.txt`,
`run-<date>.log` (every line of `board.sh`), `console-rows.tsv` (one verdict
line per row with a run directory) and, when the tree stopped early,
`INCOMPLETE.txt`. `records/` is gitignored. `board.sh` and `--run` accept a
directory inside a checkout only when git ignores it.

## How a row is judged

`t6-console-row.py` reads the image's own lines
(`driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c`, the dEQP sample):

| Status | From the console |
| --- | --- |
| start | `T6:A`, `T6:B console up`, `t6_deqp: build ...` or `*** Booting Zephyr OS` |
| `done` | after the start, `t6: deqp done: PSCI SYSTEM_RESET at N ms` (or `deqp: OK\|FAILED (rc=N)` with nothing after it but the restart) |
| `reset` | after the start and before an end, `t6: feeding stopped at N ms ... (lifetime over\|no progress)`, `board: fatal error`, `t6: WDT0 arming FAILED`, `FATAL ERROR` / `deqp: fatal` / `deqp: exception`, or U-Boot / DDR / Linux booting again |
| `hang` | started, but neither an end nor a reset before the capture closed or the row timeout passed |
| `console-lost` | the board came back into Armbian after the row (`meta.txt` `back=1`, or `record.txt`'s "back in Armbian" line, and no `rc_cycle=5`), but the capture holds no end marker: it has no start (`noboot` otherwise) or stops before the end. The row finished and its console went silent (#11686). It is neither a pass nor a fail |
| `noboot` | no line of the image at all |
| `bridge-loss` | with liveness on (`T6_LIVE_S`): the markers skipped or stopped before the image's `end` marker, or none came. The console did not prove what the row did ("Is the console alive?", below) |

`seconds` is the image's uptime at the end or reset line (or the elapsed
time for a timeout). `P/F/NS/W` comes from
`deqp: done: P passed, F failed, NS not supported, W warnings`.

A row that resets and comes back into Armbian does not stop the tree. Its
verdict is `reset`, and the next row runs. A row whose board does not come
back (the runner's `no Armbian N s after the jump`, rc 5) stops the tree, as
before. A row still running after `T6_ROW_TIMEOUT` seconds also stops it.
In that case `board.sh` and the runner get SIGTERM, and their EXIT traps
release the board lock and the lease. The row's console so far becomes
`console.txt`, and its `console-row.txt` says `hang`. Its `meta.txt` gets
`rc_cycle=5` and `row_timeout=<s>`, and an `INDEX.txt` names the timeout.
The run exits 5.

## What a finished run prints

A complete tree ends with:

```
t6-deqp-images: --run: console: 76 of 76 rows: done 76, reset 0, hang 0, console-lost 0, noboot 0, not run 0 (records/nanopc-t6/console-rows.tsv)
t6-deqp-images: --run: the tree is complete: every row of records/nanopc-t6/tree.txt has its record
```

and exit 0. A tree that stopped early prints the console count line, then
the lines of `INCOMPLETE.txt` prefixed with `t6-deqp-images: --run: `:

```
stopped: rc 5 at <label> (rc=5): row timeout: <label> ran <s> s without its end (T6_ROW_TIMEOUT); ...
incomplete (run, the board not back: recorded, skipped by a resume; ...): 1
  <label> records/nanopc-t6/<YYYYMMDD-HHMM>-<label>-<sha8>
left (no finished run): N: <labels>
resume: tools/cts/t6-deqp-images.sh --run <table> <img-dir> <out-dir>
```

The exit code is `board.sh`'s: 5 for a hang, a reset that did not come back
or a row timeout, 3 for a refusal (a busy console adapter or a board that
does not answer). Unattended, nobody cuts the power, so check that the board
answers over ssh before resuming. To run an incomplete row again, move its
run directory out of the records directory first.

### One console session on the lease path

With the lease (`RESOURCE_NANOPC_T6_CONSOLE_HOST` / `_PORT`, no `T6_CONSOLE_CMD`,
`T6_UART` or `BOARD_UART`) `--run` builds a `T6_CONSOLE_CMD` from the lease's
variable names (the shell expands them; the values are never printed):
`t6-uart-rfc2217.py run -- cat` reads the adapter once, sets 1500000 8N1 and
reopens a silent link, and `t6-console-pty.py` gives `board.sh` a pty of that
stream, exactly as for `T6_CONSOLE_CMD`. The adapter is opened once per tree,
not once per row (#11686: a reopen per row stalled it and lost fast-printing
rows). A busy adapter now shows as a console that produces no bytes
(`t6-console-pty.py` retries it and says so in the stream), so the row ends
`console-lost` or `noboot`, not as a refusal with rc 3. `--dry-run` starts no
session. The raw capture has no host arrival times yet.

### Is the console alive? End-to-end markers, not the adapter's flag

The adapter can lose bytes now and then while it still reports a
connection (plan #435's items t6-console-probe and t6-bridge-marker). Its
`connected` state, and a console command that keeps running, prove nothing
about the bytes of a row. A tree run would then lose rows and not know it.
Fixing the adapter is a person's job. The runner checks the link itself
with markers that only the target can make:

- **The marker.** The target prints `T6LIVE <seq> <ms>` at a fixed cadence:
  `seq` counts up by one from the start of the image, `ms` is its uptime.
  The last marker before the image stops on purpose (its PSCI reset back to
  Linux, or the feeder's stop before WDT0) is `T6LIVE <seq> <ms> end`. The
  bridge reads the marker anywhere in a line (an ISR's printk can land in
  the middle of another line) and across two reads. It never asks for a
  marker, because it writes nothing to the console (the T6's console is a
  root shell in Armbian).
- **The check** (`tools/cts/t6-console-pty.py`, on with `T6_LIVE_S=<cadence>`).
  After a marker that is not an `end` one, the next is due. There are three
  kinds of loss: the sequence skips (markers lost while the link stayed up,
  the case the adapter's flag hides); no marker for three cadences (a
  silent link); or the console command ends. A sequence that starts again
  lower is a new boot, not a loss. Silence after `end` is the target's own
  stop. On a loss the bridge writes `#### t6-console-pty: bridge-loss:
  <why>` into the row's stream. The pty is local, so that line reaches the
  row's `uart.log` even when the link does not. Each reader session (one row
  of the runner) ends as `observed`, `bridge-loss` or `no-marker`.
  `T6_LIVE_LOG` (`<out-dir>/liveness.log` under `--run`) keeps every gap,
  loss and session verdict with the host's time.
- **The row's verdict** (`t6-deqp-images.sh --run`, through
  `t6-console-pty.py --row-liveness`). A row whose console holds a
  bridge-loss line is `bridge-loss`, even if its end line came through
  after the gap, because lines may be missing. So is a row with no marker at
  all while `T6_LIVE_S` is set, unless it is `noboot`. A row counts as seen
  only when its markers came end to end. `bridge-loss` is neither a pass nor
  a fail, and neither a hang nor a reset. The `console:` line counts it on
  its own, and `--rerun-lost-of` takes it, as it takes `console-lost`.
  Markers that kept coming until the capture stopped, with no end line,
  leave a `hang` as it is: the link was alive, so the image really did not
  end.
- **What it is not.** It is not a retry and widens no limit. A row is not
  stopped or run again because of a loss. The bridge names the loss and the
  row runs to its own end. Whether the board came back into Armbian is still
  judged over ssh, and a board that does not come back still stops the tree.
  A hard hang that stops the target's interrupts also stops its markers. The
  console cannot tell that apart from a dead link, so such a row is
  `bridge-loss` (not seen), and the ssh check gives the hang.
- **Where it works.** Only on the one console session (`T6_CONSOLE_CMD` or
  the lease). With `T6_UART` / `BOARD_UART` opened per row, `T6_LIVE_S` is
  refused. The image prints the marker
  (see "The image side" below); an image built before that, such as one
  built at 750dec0b9, prints none, and with `T6_LIVE_S` set every row of it
  would be `bridge-loss`, which is the right verdict for a run that cannot
  prove its rows. Leave `T6_LIVE_S` unset for such an image: the runner
  does not detect the image's age, so "no marker" there means "not proven",
  never a pass.

### The image side: where the markers come from

`feed_tick` in `driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c` (the 1 s
feeder timer) prints `T6LIVE <seq> <ms>` every
`CONFIG_YAKOGL_NANOPC_T6_LIVE_TICKS` ticks (its Kconfig help carries the
same pairing; 0 prints none). `seq` is one atomic counter, so the markers of
the feeder and of the end never repeat or skip. The `end` marker is printed
in two places, each just before the line that stops the image:
`t6_reset_to_linux` before the PSCI SYSTEM_RESET line, and `feed_tick`
before "feeding stopped". The pairing is by design: the runner's
`T6_LIVE_S` is the image's tick count times the feeder's period (1 s), so
the two numbers are set together. A larger `T6_LIVE_S` than the image's
cadence only delays the loss verdict; a smaller one makes the bridge call a
healthy link silent. The WDT proof image has no feeder and prints none.

Self-test, no board: `tools/cts/t6-console-liveness-selftest.sh` (a gate
row of its own). It covers the logic with a clock of its own, the bridge
between a fake console and a reader on its pty, and a two-row tree through
`--run` with a fake `board.sh`.

## The result region: results kept in DRAM across the reset

The serial console bridge cannot be trusted for a tree run (plan #435's
item t6-bridge-live-probe), and fixing the adapter needs a person. The
image therefore also keeps its result lines in a region of DRAM that the
PSCI SYSTEM_RESET back into Armbian does not clear. After the reset the
runner reads the region over ssh and decodes it into the row's console
text. This is design (a) of plan #435's item t6-result-path-read: Linux's
memory map stays as it is, and the region lies below the image's window,
outside every range the image or `nanopc-t6.sh` loads. The UART still
carries every line, so the console stays a second record.

The image side is `driver/zephyr/lib/board/nanopc_t6/t6_result_region.c`
(`CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION`, on by default, with `_ADDR` and
`_SIZE`). The region is not in the image's devicetree
(`driver/boards/friendlyarm/nanopc_t6/nanopc_t6.dts`). The image maps it
only through this file, as device memory (uncached), and a build assert
keeps it outside `zephyr,sram`.

### Layout

The region starts at physical `0x118000` and is `0xe0000` bytes long
(`0x118000`-`0x1f7fff`). Every word is 32 bits, little endian.

Why not `0x110000`, where the region first lay: BL31 keeps its 32 KiB log ring
at `0x110000`-`0x117fff` and SCMI shmem sits at `0x10f000`, so the first
region overlapped firmware that writes across the reset. The new base was
proven by t6-memres-region-read on the board's Armbian: the range was filled
with a nonce pattern through `/dev/mem`, read back with no mismatch, the board
reset through PSCI SYSTEM_RESET (`systemctl reboot`), and the range compared
after boot, twice with different nonces. `0x118000`-`0x1fdfff` came back
unchanged; the only page that changed was `0x1fe000` (the ATAGs), so the region
ends below it. Nothing above `0x200000` in low DRAM is free (Linux System RAM
or reservations). The proof used Linux's reset, not a Zephyr image;
t6-memres-probe2 is the first check over kexec, Zephyr and PSCI.

| Offset | Size | What | Written by |
| --- | --- | --- | --- |
| `0x000` | `0x20` | header slot A | the image |
| `0x020` | `0x20` | header slot B | the image |
| `0x040` | `0x10` | arm block | the runner, before the jump |
| `0x050` | `0xb0` | unused | nobody |
| `0x100` | up to the end | data: the kept lines, each with its `\n` | the image |

A header slot:

| Offset in the slot | Field |
| --- | --- |
| `+0x00` | magic `0x48523654` (`"T6RH"`) |
| `+0x04` | `seq`: the header's number, 1 for the first one of a run |
| `+0x08` | `len`: the bytes of data from `0x100` |
| `+0x0c` | `data_fnv`: FNV-1a 32 over those `len` bytes |
| `+0x10` | `lines`: the lines stored |
| `+0x14` | `lost`: kept lines that were not stored (no room left, or longer than 512 bytes) |
| `+0x18` | `nonce`: the arm block's nonce this run was armed with |
| `+0x1c` | `check`: FNV-1a 32 over the 28 bytes `+0x00` to `+0x1b` |

The arm block:

| Offset in the block | Field |
| --- | --- |
| `+0x00` | magic `0x41523654` (`"T6RA"`) |
| `+0x04` | `nonce`, chosen by the runner, new for each jump |
| `+0x08` | `check`: FNV-1a 32 over the 8 bytes `+0x00` to `+0x07` |
| `+0x0c` | 0 |

FNV-1a 32 is the hash of the case filter's short line (offset basis
`0x811c9dc5`, prime `0x01000193`, one byte at a time). A check covers the
words in their little-endian bytes.

### What the image does

- **Not armed.** If the arm block's magic or check is wrong, the image
  writes nothing to the region and prints `t6: result region 0x<size>@0x<addr>
  not armed: left as it is`. This covers an image started without an arm,
  a runner that predates the region, and a cold boot with whatever the DRAM
  holds.
- **Armed** (at PRE_KERNEL_1 97: after the UART console, before the console
  pace at 98). The image clears slot B's magic and check, then writes slot A
  with `seq` 1, `len` 0 and the arm's nonce. It then puts a printk and
  stdout hook in front of the console, and prints `t6: result region ...
  armed (nonce 0x<nonce>) ...`, a line that is kept like any `t6:` line.
- **Kept lines.** The hook passes every byte on to the UART and gathers
  lines. Thread context and interrupt context each have their own buffer,
  because the feeder's printk can arrive in the middle of a thread's line.
  `\r` is dropped. A line is kept when it starts with one of `deqp: `,
  `t6: `, `t6_deqp: `, `T6:`, `*** Booting Zephyr OS`, `board: `, `E: ` or
  `yakogl-refusal:` (`s_keep[]` in the file). Those are the dEQP result
  lines `deqp: <Status> <case>`, the case filter, `deqp: done:` and `deqp:
  OK|FAILED`, the start, end and reset lines that `t6-console-row.py`
  judges, Zephyr's fatal error lines and the refusal lines that the cause
  map reads. `T6LIVE` markers and other log lines are not kept. The result
  lines of gl_test (`gl_test: `, `t6_gl_test: `) and glmark2 (`glmark2: `,
  `glmark2-frame: `, `glmark2-steps: `, a scene's `[` line and ` FPS: ` rest,
  the score) are kept too; `s_keep[]` says what each prefix is for.
- **Each kept line** is appended to the data area with its `\n`. Then the
  next header (`seq + 1`) is written. The header numbered `n` goes into
  slot A when `n` is odd and into slot B when `n` is even. The check is
  written last, after a barrier. A line that has no room left, or is longer
  than 512 bytes, is not stored. It only raises `lost`, and a header is
  written for it too.

The data only grows, and the slot that is not being written always holds
the last good header. A reset in the middle of a write can therefore lose
at most the line being written.

### What a reader does (the runner's side, not in the image)

1. Before the jump, write the arm block with a new nonce. The image reads
   it uncached, so the write must reach DRAM before the jump (an uncached
   mapping of the range, or a clean of the lines written).
2. After the board is back in Armbian, read the region. A slot is valid
   when its magic and check are right, its nonce is the arm's, `len` is at
   most `0xe0000 - 0x100`, and the FNV-1a 32 of `data[0, len)` equals
   `data_fnv`. Of the valid slots, take the one with the higher `seq`. If
   no slot is valid, the image did not run armed (`noboot`, or an image
   without the region). Never read that as an empty pass.
3. `lost` not 0 means that lines are missing from the record. The row is
   then not whole, as with a console loss.

### The runner's option: T6_RESULT_PATH=memres

`t6-deqp-images.sh --run` takes the rows from the region with
`T6_RESULT_PATH=memres`; `console` (or unset) keeps the console path above,
and any other value is exit 2. With memres the script wraps `board.sh`'s
runner (`T6_RUNNER`, default `nanopc-t6.sh`). It uses the same `BOARD_HOST`
or lease as the run, and `mmio_rd` (an `O_SYNC` mapping of `/dev/mem`, copied
to a fresh directory on the board for each step). Before each jump it zeroes
both header slots, so a slot left by an earlier row never passes for this
one. It then writes the arm block with a new nonce, magic last, and reads
the 20 words back. A failed arm is a refusal before the jump: exit 3, and the
tree stops there. Once the runner's record says the board is back in Armbian,
the script reads the whole region into `memres-region.bin` and runs
`t6-memres-decode.py`, which writes `image-console.txt`. `memres.txt` records
the nonce and what the arm, the read and the decode did. The run directory's
`console.txt` is then the decoded text (the UART capture stays `uart.log`).
The verdict, `console-rows.tsv` and `t6-tree-slice.py` read it, and the
bridge's liveness is not asked, so a dead or flaky bridge does not fail the
row. A row with no decoded text (no valid header, or a failed read) is judged
from its console as before, never as an empty pass. `nanopc-t6.sh` still
proves the UART path before each jump when a console is given.

The region must still be proven on the board. Two things need proof:
Armbian lets the runner read and write the range, and no firmware or
kernel driver writes into the range between the image's reset and the
read. That is plan #435's item t6-memres-probe. The host decoder and the
runner change are the items t6-memres-decode and t6-memres-runner.

### nanopc-t6.sh: gl_test and glmark2 without the console

For a gl_test or glmark2 image `nanopc-t6.sh --go` arms and reads the region
itself, and judges the run from it. It takes this path when the image names
the region at the address the script knows and is one of those two samples;
any other image still needs a proven UART or the screen. The record's
"paths:" line says which evidence the run has.

- **Before the jump** the header slots are cleared, the arm block is written
  and both are read back. If that fails and no UART is proven and no screen
  is set, there is no jump.
- **Back in Armbian** the region goes into `memres-region.bin`, the decoder's
  text into `image-console.txt`, and `t6-verdict.sh gl_test|glmark2` into
  `verdict.txt`. The record's "result:" line is PASS or FAIL with the reason,
  and `--go` exits 0 only for PASS.
- **Never a pass:** a board that is not back in time, a region that was not
  read, a nonce that is not this run's, no valid header, a lost line, and any
  expected line that is missing.

What the UART proof protected, and what stands in for it here:

- *Seeing the result*: the region, whose arm block was read back.
- *Seeing a hang*: WDT0 resets the SoC, and the region holds the lines up to
  the hang and the feeder's "feeding stopped" line, but no end line.
- *Seeing a stop before the region starts* (`T6:A` to `T6:A3`): the region
  stays empty, so the run fails without saying where it stopped. Only Linux's
  watchdog ends such a stop, so `--no-linux-wdt` is refused without a proven
  UART. To find the place, the console is still needed.

With an adapter that is known to be bad, leave `T6_UART` unset. A tty that
does not prove its path is only recorded as "NOT proven", but
`T6_UART=rfc2217://...` goes through `t6-uart-rfc2217.py` first, which stops
when the adapter does not answer. `tools/board.sh nanopc-t6` judges from
`uart.log`, so a run without the console is started with `nanopc-t6.sh`.

### Rerunning the rows whose console was lost

`console-lost` rows are the ones to run again; the runner has no retry of its
own. Use a new records directory (a row with an `INDEX.txt` in the directory is
skipped):

```
# the console-lost rows of an earlier run
tools/cts/t6-deqp-images.sh --run --rerun-lost-of records/nanopc-t6 <table> <img-dir> records/nanopc-t6-rerun1
# or the rows named in a file (one label per line; the first field of a line,
# so a console-rows.tsv works; blank lines, '#' lines and the header are skipped)
tools/cts/t6-deqp-images.sh --run --rows rows.txt <table> <img-dir> records/nanopc-t6-rerun1
```

The table is cut to those rows (its `# image` blocks, in the table's order),
so `tree.txt`, the `console:` line and `console-rows.tsv` cover only them. A
label that is not a row of the table, a missing file, or no `console-lost` row
in the earlier directory is exit 2. `--dry-run` behaves as before: nothing is
touched, no console command is started, and `board.sh --dry-run` is given only
the listed rows. `--rows` and `--rerun-lost-of` are exclusive. Repeat with the
rows still `console-lost` in the new directory (its `console-rows.tsv`).

### Merging a rerun into the earlier run's per-case results

```
tools/cts/t6-deqp-images.sh --merge merged.tsv records/nanopc-t6 records/nanopc-t6-rerun1 [...]
```

(the work is `t6-console-row.py --merge`). It reads every run directory of
the given directories, the earlier run first. This is the rule board-rerun-2
applied by hand. Per row, the captures are ordered from the cleanest (`done`,
`reset`, `hang`, `console-lost`, `noboot`; within a status, more result lines,
then the later directory). Per case, the status comes from the cleanest
capture that has a `deqp: <Status> <case>` line for it. A last line without a
newline is not read, as its name may be cut. `merged.tsv` has `case status row
capture verdict`; the summary line names the rows whose best capture still has
no end. Cases that no capture has are not in the file; the tally counts them
as the cases without a result, as before. The merge reads consoles, not
`results.tsv`.

### Turning the run directories into a slice

```
python3 -I tools/cts/t6-tree-slice.py --part <name> --commit <full sha> --date <YYYY-MM-DD> \
    --out tools/cts/log/<date>-t6-gles2-<name>-<sha8> records/nanopc-t6/<tree> [records/nanopc-t6-rerun1 ...]
```

Per row it takes the capture the merge rule above ranks best (the reruns
after the earlier directory), redacts it (`console-redact.py`) and writes it
as `<label>.console.txt`. It then writes `slice.txt` (`board=t6`,
`set=gles2`, `result=cases`, `scope=rows <labels> of the T6 gles2 tree,
Zephyr images (kexec)`), runs `slices.py cases` and `slices.py check`, and
`mali-slice-redact.py` over the slice. `--rows L1,L2,...` names the rows the
part must cover. A row with no usable capture (none, `noboot`, or a best
capture with no result line) is named on stderr and the exit code is 1; its
cases stay out of `cases.tsv` and `slices.py state --mustpass` shows them as
Unnamed (no Lost status is made up). The image's console carries
`deqp: <Status> <case>` result lines, but not only those: at 750dec0b9 it
also carries the boot and `t6:` marker lines and the driver's and GL's own
log lines, which is what makes a fast-printing row hard for the adapter. The
slice tool reads the `deqp:` lines. dEQP's `Test case` / `  <Status>
(<message>)` lines are not there (`CONFIG_DEQP_ECHO_QPA` is off), so the
detail column of such a slice is empty. Self-test: `tools/cts/t6-tree-slice-selftest.sh`.

## Self-tests (no board)

- `tools/cts/t6-console-row-selftest.sh` (a gate row of its own):
  synthetic consoles through `t6-console-row.py` (pass, reset, timeout,
  noboot, lost console), then a three-row tree with no `T6_HAND` over a fake
  `board.sh`. The rows pass, reset and never end. The row timeout stops the
  last row, and the resume is checked. A second tree has a row with a lost
  console (`console-lost`, counted on its own), then the rerun of the listed
  rows (`--rows`, `--rerun-lost-of`, `--dry-run`) and the `--merge`.
- `tools/cts/t6-console-liveness-selftest.sh` (a gate row of its own): the
  end-to-end markers and the `bridge-loss` verdict (above).
- `tools/cts/t6-deqp-run-selftest.sh` (a gate row of its own): the console through
  `t6-console-pty.py`, the lease variables, the hang and busy stops,
  `INCOMPLETE.txt` and the resume. `records/nanopc-t6` is the default.
  `--rows` and `--rerun-lost-of` cut the table, also in a dry run.
- `tools/cts/t6-memres-decode-selftest.sh` (a gate row of its own): the
  decoder, and `t6_result_region.c` compiled for the host: the lines it
  keeps, the room for a whole glmark2 or gl_test run, and the lost count.
- `driver/tools/kexec-zephyr/board_lock_selftest.sh`: `nanopc-t6.sh` on a
  fake board, the runs judged from the region among them.

## What the first board run of the unattended runner found (2026-12-01, plan #387 board-rerun-2)

- `nanopc-t6.sh` refused every image built after `a6957f560` (the first-feed
  printk) with "more than one watchdog marker": the printk's format string
  also starts with `yakogl-wdt: nanopc_t6 `. The marker grep now takes only
  the `... WDT0 armed at boot` line.
- A host without an aarch64 Linux gcc cannot build `kexec_zephyr` and
  `mmio_rd` (the Zephyr SDK's bare-metal gcc fails at the link). Build them
  natively with the board's own gcc, copy them back, and give the paths as
  `KEXEC_ZEPHYR` and `MMIO_RD`. `t6-deqp-images.sh --run` now does this
  itself when no `CROSS_GCC` is on `PATH` (`tools/cts/README.md`).
- The adapter's link goes silent in the middle of a row (#11686); the
  capture then drops and reopens it (about 30 s), so the end of a short row
  is lost: the verdict was `hang` or `done_lossy` though the board finished.
  Since plan #387's item t6-runner-lostrows such a row is `console-lost`, and
  the rerun and merge modes above take it from there.
  Sometimes the adapter refuses a new connection (rc 3, `REFUSED: cannot
  connect`) and the row is not started. A driver that moves such a row's run
  directory away and runs the same command again (resume) reaches a whole
  console after a few tries; `T6_UART_SILENT_S=300` made the drops rarer.
  The runner itself does not retry; the rows are rerun with `--rerun-lost-of`.
- A row whose image hangs the board hard (T6S1R20, `texture.wrap.*`) is not reset by WDT0 in time; if the board does not come back
  (rc 5) nobody can cut the power from the farm.
- Each built image directory is about 490 MB; keep only `zephyr/zephyr.bin`
  of a finished one (76 images are 37 GB otherwise).

## Console output: paced and short (#11686, #11874)

A row's console is what the runner judges and the slice keeps, so what the
image prints has to fit what the console adapter carries. The adapter (an
ESP32-C3 bridging the debug UART to the tailnet) does not drop bytes here and
there: on long output at the UART's full rate its link goes silent for good,
and only a new connection gets bytes again. A row that printed 100 kB or more
at 1500000 baud lost its end. The rows that could not be captured at all were
the ones that print most per case, not the ones that run longest.

What the image does about it:

- **The pace** (`driver/zephyr/lib/board/nanopc_t6`,
  `CONFIG_YAKOGL_NANOPC_T6_CONSOLE_BPS`, default 5000 bytes/s; 0 turns it
  off). printk and stdout (dEQP's `Test case` lines) keep to that average.
  The pace is paid by the line: a line goes out whole at the UART's rate, or
  `CONFIG_YAKOGL_NANOPC_T6_CONSOLE_BURST` (512) bytes of a longer one, and
  the wait comes after it. Never pause between single bytes. The adapter
  then sends each byte as a packet of its own, and an image that paced byte
  by byte lost the link within seconds of every jump. The wait is a busy
  wait on the arch timer, so it also holds in ISRs. It starts right after
  the console driver (PRE_KERNEL_1), and the image prints `t6: console
  paced: ...` once at boot.
- **The case filter** is one short line (`CONFIG_DEQP_CASE_ECHO_SHORT=y` in
  the deqp sample's `boards/nanopc_t6.conf`): `deqp: case filter: <k>
  pattern(s), <n> bytes, fnv1a32 0x<hash>, first '<pattern>'`. The row's line
  of `tools/cts/mali-gles2-tree.txt` is the whole list; the hash is FNV-1a 32
  over its bytes. This form does not match `deqp: case filter '...'`, so
  `deqp-uart-tally.py` takes no scope from it (the slice's scope is
  `slice.txt`'s). Other boards still print the whole filter.
- **The per-draw lines are gone by default.** The cube-map atlas dump
  (`cube-bind` / `cube(draw)`, `src/gl/draw.rs`) printed a line for every
  draw that sampled a cube map. It is now a debug switch,
  `gl_debug_set_cube_dump(1)`. The Mali back end's `mali: blend shader of
  <Key> built` line (`src/mali/backend.rs`), about 300 bytes for each case of
  a blend row, is printed once and later builds are counted in the close
  record's `log:` line. The `yakogl-refusal:` lines stay. There is one per
  refused compile or link, and the cause map reads them.

The `deqp: <Status> <case>` result lines, the `deqp: done:` line and the
end markers are unchanged.

### Why 5000 bytes/s

Measured on 2026-12-12 from Armbian on the same board: numbered 100-byte lines
written to `/dev/ttyS2` at a set rate, read over the adapter's raw TCP port in
one connection, then counted. Each run was 100 kB, and each rate was tried
three times:

| Rate | Runs that arrived whole | Where the others stopped |
| --- | --- | --- |
| full (1500000 baud) | none | within the first 2 kB |
| 20000 bytes/s, 2 kB bursts | none | 8 to 16 kB |
| 10000 bytes/s (2 extra runs) | none | about 36 kB |
| 5000 bytes/s, line by line | all | - |
| 5000 bytes/s, 2 kB bursts | two | 45 kB |
| 2000 bytes/s | two | 11 kB |

Over about 10000 bytes/s the link stalls within the first tens of
kilobytes. Around 5000 bytes/s, 100 kB usually gets through. Going slower
does not help any further. Longer runs show that the pace makes a stall
rare but does not prevent it: at 5000 bytes/s one 200 kB run stopped after
66 kB, and at 3000 bytes/s one 120 kB run stopped after 92 kB. So the pace
and the shorter output make a stall unlikely within a row, and the capture
still has to reopen a silent link (`t6-uart-rfc2217.py` does, in the
runner's console session).

### What the board showed (2026-12-12, at a branch commit, no slice)

The six S2 rows of `2026-12-11-t6-gles2-S2-750dec0b` that had no end were run
with these images, one image with the case slot. None reached its end.
Every capture lost the link 2 to 7 s after the jump, paced or not: the
byte-paced image, the line-paced image and the same image with the pace off.
After each loss the adapter refused new connections for 10 to 60 s, so
the adapter dropped out rather than overflowed. Within that window the
line-paced image got more of a row through than the byte-paced one. The
stall right after the jump is not made by the output's volume, and no image
change removes it. Later the same day the same adapter also stopped on
plain Armbian output with no jump at all: 5000 bytes/s of numbered lines
through the farm's console server stopped after 22 kB, and the link stayed
dead for more than 80 s. It needs a look at the adapter (its supply and its
firmware) and at what the jump does to the UART line. Until then the
pace and the shorter output only lower the bytes at risk.

