<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The lease route: a T6 U-Boot session through the lease's serial tools

The serial adapter on the T6's debug UART takes one client at a time. When
the farm's console server (the lease) holds that slot, `prompt-reads.sh
--go` and `prompt-go.sh --go` cannot open the line: their exit 40, or
`console-check.sh` exit 6 or 7. This runbook does the same session by hand,
as the Pi 4 sessions did (`tools/cts/log/2026-11-pi4-gles3-fad0558a-rerun/README.md`,
"Method"). The agent reaches the console through the lease's MCP tools
`serial_status`, `serial_write`, `serial_expect` and `serial_read`. The
repository's tools still decide everything they can decide without the
line:

- what to type next: `prompt-reads.py next`, `prompt-go.py check`;
- the record and the verdict: `prompt-reads.py record`, `prompt-go.py judge`;
- the transcript those tools read: `tools/cts/t6-lease-transcript.py`, made
  from the saved `serial_read` output;
- the dEQP rows' judging: `tools/cts/t6-uboot-rows.sh` in its lease mode
  (step 6), which judges the runs' transcripts and never touches the board;
- staging and its undo, the summary, the redaction check and the log copy.

`prompt-go.py check` and `judge` came with 14ce5fedd ("uboot-t6:
prompt-go.py check and judge modes for the lease console route"), and
`prompt-reads.py next` and `record` take an earlier boot's `Starting
kernel` as run does since 287f2006f. An image built from a main older than
14ce5fedd is still run with this checkout's tools: the tools only read
transcripts and never go into the image.

The agent only carries bytes and follows the rules below. It never picks a
U-Boot command itself. `README.md`'s "Session runbook" and "Board rules"
still apply; this file replaces only the way the console is reached (README
steps 2, 4, 5 and 8).

`BOARD_HOST` (the root ssh login on the board), `T6_HAND` and `T6_POWER`
(step 0, the same power lease `prompt-reads.sh --go` and `prompt-go.sh --go`
take through `t6_power_form`) and the lease's console come from the
environment only. None of them is ever written into a file, a record or a
commit. This file names no address, port or serial device, and a record
never holds one.

## Names used below

Paths are from the checkout's root.

| Name | Meaning |
|---|---|
| `<img>` | the image directory, built from one origin/main commit (`COMMIT`, `SHA256SUMS`) |
| `<probe>` | `t6_cold`, `t6_gpu`, `t6_fw`, `t6_submit`, `gl_test`, `triangle`, or `deqp` for a dEQP row |
| `<name>.bin` | the staged file: a build's `zephyr.bin` copied to `<probe>.bin`, or to `<LABEL>.bin` for a row |
| `<fp>` | the `/boot` fingerprint file: `$T6_RECORD_DIR/t6-boot.fingerprint` (or `$T6_FINGERPRINT`), in `<session>`, so the next item's `undo` finds it; `undo` refuses (exit 4) without it. Export `T6_RECORD_DIR=<session>` once at the start of the session and leave the argument out: stage, the go runs and undo all find the file there. An explicit `<fp>` argument and `$T6_FINGERPRINT` still override it (the argument first). |
| `<session>` | `records/nanopc-t6/<YYYYMMDD-HHMM>-<name>-<sha8>/` (gitignored) |
| `<rec>` | one run's record: `<session>/<YYYYMMDD-HHMMSS>-t6-uboot-reads` or `<session>/<YYYYMMDD-HHMMSS>-t6-uboot-go`, one per run |
| `<raw>` | `records/nanopc-t6/<YYYYMMDD-HHMM>-<name>-<sha8>-raw/<run>/`: the saved `serial_read` results, one JSON file per read. It sits beside `<session>`, not in it, so step 6's log copy never takes it. |
| `<size>`, `<crc>` | the staged file's size in decimal bytes and its zlib CRC-32 as eight hex digits |

Get `<size>` and `<crc>` on this host:

```sh
stat -c %s <img>/<name>.bin
python3 -I -c 'import sys,zlib;print("%08x"%zlib.crc32(open(sys.argv[1],"rb").read()))' <img>/<name>.bin
```

## Waiting on the line: 25 s per expect

The lease's `serial_expect` does not wait to the cap its argument names:
the tool fails on its own with `The operation timed out.` well before its
120 s (seen in uboot-s2e). Every `serial_expect` on this route therefore
waits at most 25 s and is repeated -- `since` at the last `next_offset`,
every read saved as usual -- until the total this file states for that
wait is spent. The totals below do not change, only the pieces: the 240 s
autoboot wait is a round of 25 s expects, and the `<N>` plus 180 s login
wait a loop of them. If the tool fails twice within one wait, the
connection has lost its stream: "One run per console connection after a
loss", and step 4a for what to write down.

## One run per console connection after a loss

The lease keeps one connection to the adapter, and once that connection
has lost bytes it stays silent (issue #11874; the stalls of uboot-s1e and
uboot-s2e were that, not the board). Once a loss has been seen anywhere in
the session -- step 2.0's token did not come back, a stall of step 4a, a
run that ended 13 -- the session's runs move to a new console connection
(a new lease), and each connection made after a loss carries one run: if
that run loses bytes too, stop and report; do not churn through leases. In
particular code 4 whose boot output was lost (the stream was already gone,
not the key) and code 13 end the item where they stand: the retry and the
next image run on a new lease, never on the connection that lost the
bytes.

## Board limits

- Only `/boot/yakogl` is staged, and only through `stage.sh`. Never write
  the eMMC's loader or boot area.
- The only U-Boot commands typed are the ones `prompt-reads.py next` or
  `prompt-go.py check` prints, plus the three ctrl-u that stop autoboot
  (step 3) and ctrl-c to drop a mistyped line or to see whether U-Boot
  still answers after a stall (step 4a). Never type `setenv`, `saveenv`,
  `bootcmd` or any environment change. U-Boot's own variables (such as
  `filesize`, which `ext4size` sets) are only read. Never type a command
  from memory. Never send `serial_send_break`.
- No kernel module is loaded or unloaded. Tailscale and sshd are left
  alone.
- One reboot (`systemctl reboot`) per run. Nothing reboots, resets or
  power-cycles the board otherwise. The one exception is the farm's
  power-cycle resource for a stuck board ("Recovering a stuck board"):
  freeing the board is not a run and never a retry.
- A stuck board is reported, not retried. A board that is not back in
  Linux ("needs a person" below) stays as it is, or is freed once by the
  power-cycle resource when that resource is leased ("Recovering a stuck
  board"). Otherwise: do not write to the line again, do not reboot it
  again, do not undo the staging. Report it.
- A session stops at its first failure. Record the cause; do not try the
  next image.

## Steps

### 0. Preflight (host only)

Every U-Boot-route session leases `nanopc-t6-power` together with
`nanopc-t6` and `nanopc-t6-console`, so a stall has a recovery path that
needs no person. Declare it to the preflight:

```sh
T6_CONSOLE=lease T6_HAND=none T6_POWER=lease:nanopc-t6-power driver/tools/uboot-t6/preflight.sh <img>
```

With a person at the switch, `T6_HAND=<who>` (from the environment) takes
the place of `T6_HAND=none T6_POWER=...`. `T6_HAND=none` without `T6_POWER`
is a `FAIL`: the route reboots the board into U-Boot, and a session with
neither a person nor the leased switch strands the board at the prompt when
the console stalls (session 7 did). `T6_POWER` only declares the lease; the
preflight does not check the farm, so lease the three resources first.
Exit codes: 0 go on; 1 a check printed `FAIL` (a host result, the board was
not touched: fix the host and run it again); 2 usage. Check (c) uses the
local `origin/main` ref, or the clone-time main ref when there is no fetch
access. Check (e) prints the `console-check.sh` command; running it first
is step 1 of README's "The same session on the lease route", and its exit
6 or 7 is this route's sign (the lease's console server holds the
adapter's slot). While the lease holds the slot that script cannot prove
byte flow, so the gate before every reboot stays step 2.0's token check.
If the uboot-t6 tools changed, run `driver/tools/uboot-t6/selftest.sh` once.

Recovery is at most one power cycle through the leased switch, back to
Armbian, judged by a new boot_id over ssh. It is never a retry of the
image. A board that does not come back after that is reported as needing a
person ("Recovering a stuck board"). "A new lease per image" is disproven
as a fix for the stream loss (sessions 6 and 7; #11874): the loss is in the
serial adapter behind `nanopc-t6-console`, not in the lease. The switch is
a recovery path, not a cure for the loss.

### 1. Stage, after the `/boot` fingerprint check

For each image of the session, before its reboot:

```sh
export T6_RECORD_DIR=<session>   # once, at the start of the session
BOARD_HOST="$BOARD_HOST" driver/tools/uboot-t6/stage.sh check <img>/<name>.bin   # only once the fingerprint exists
BOARD_HOST="$BOARD_HOST" driver/tools/uboot-t6/stage.sh stage <img>/<name>.bin
```

The first `stage` writes `$T6_RECORD_DIR/t6-boot.fingerprint` before anything changes on the board.
After that, `stage` and `check` go on only if `/boot` still matches `<fp>`.
Exit codes: 0 go on; 1 the copy or a stock file differs; 2 usage or a
missing tool; 3 refused, nothing written. Anything other than 0 stops the
session; run step 7 (undo).

Then print what the run will type, as a check of the plan (nothing is
written anywhere):

```sh
python3 -I driver/tools/uboot-t6/prompt-reads.py plan                       # a reads run
python3 -I driver/tools/uboot-t6/prompt-go.py plan <name>.bin <size> <crc>  # a go run
BOARD_HOST="$BOARD_HOST" driver/tools/uboot-t6/prompt-go.sh <img>/<name>.bin <probe>  # dry run, no --go
```

`prompt-go.sh` without `--go` does its image checks (watchdog marker, link
address, window, `T6:G` line, the staged copy's sha256) and prints `the
image ends by <N> s after go at the latest`. Keep `<N>`: it is step 5's
wait for the image. If the dry run refuses (exit 3), do not run the image.

### 2.0. Stream check before every reboot

Before step 2 of every run -- the session's first, a retry, every next
image -- prove that the lease's connection still carries bytes, so no
reboot is aimed at a connection that has already gone silent. As
`console-check.sh` does, write one token line to the board's console
device over ssh and expect it on the line:

```sh
token=$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')          # 16 hex digits
ssh "$BOARD_HOST" "printf '\r\n#### lease-check $token\r\n' >/dev/ttyS2"
```

Nothing runs from that line: `####` starts a comment at the root shell
Armbian logs in on this UART, which is the same form `console-check.sh`
writes. Then `serial_expect` the token (the random part, not the
`#### lease-check` prefix), `since` at the last `next_offset`, 10 s.

- The token arrives: the connection carries bytes. Go on to step 2.
- It does not: stop before the reboot. The connection lost its stream, not
  the board: it stayed in Armbian and needs no person. Run step 7's undo,
  report the cause (issue #11874), and the next attempt runs on a new
  console connection (a new lease), as "One run per console connection
  after a loss" says.

### 2. Note the offset, then reboot

1. `serial_status`: note its offset as `<start>`. Save every later
   `serial_read` result as its own file under `<raw>`, with `since` set to
   `<start>` or to the last read's `next_offset`. Never skip a read.
2. `ssh "$BOARD_HOST" cat /proc/sys/kernel/random/boot_id`: keep the value
   (only in the session's working memory; it is a UUID and never goes into
   a committed file).
3. `ssh "$BOARD_HOST" systemctl reboot`. This is the command `prompt-lib.sh`
   uses. The ssh connection drops; that is expected.

Write nothing to the line between the reboot and step 3's block, and in
that block nothing but ctrl-u (0x15). Armbian logs root in on this UART, so
a byte written there could reach a root shell; ctrl-u is the one key that
is harmless wherever it lands (step 3, "Why ctrl-u").

### 3. Stop autoboot

U-Boot's `bootdelay` is 1 s (section 4 of the hand-over note) and is never
changed. One model turn is longer than that, so the key must not wait for
the autoboot line. It is sent once U-Boot proper has set up its console
after relocation, and U-Boot keeps it in the UART until it looks for a key.

1. Right after step 2.3, send one tool-call block of exactly these four
   calls, in this order and with nothing between them:

   | # | Call | Arguments |
   |---|---|---|
   | a | `serial_expect` | pattern `uclasses`, `since` `<start>`, 25 s |
   | b | `serial_write` | `^U` with `escape`, `newline:"none"` |
   | c | `serial_write` | `^U` with `escape`, `newline:"none"` |
   | d | `serial_write` | `^U` with `escape`, `newline:"none"` |

   The lease runs one block's calls in order, so b goes out as soon as a
   returns (checked at Armbian's root shell in uboot-s1d, record
   `20261130-184632-t6-uboot-reads`). `uclasses` is in U-Boot proper's
   `Core:  <n> devices, <m> uclasses, devicetree: ...` line. SPL, TF-A
   and Linux do not print that word. Write `^U` in the same escape form
   as step 4.4.4's `^C`. If the lease does not take `^U` as the one byte
   0x15, do not send another key in its place: stop and report it (a
   space or any printable key left over would stand before the first
   command's echo).
2. If a timed out (no `uclasses` within its 25 s), b to d went out anyway,
   and that is harmless (below). Send the same block again, `since` at the
   last `next_offset`: every round is one `serial_expect` of 25 s plus the
   three ctrl-u. Stop after 240 s in all (the wrappers' `boot_wait`).
3. Then `serial_expect` with pattern `=> `, `since` at a's match offset
   (or a's `next_offset`), and read on as in step 4.1.
4. Note in `<rec>/record.txt` the stream offsets of the `uclasses` match,
   of the autoboot line and of the prompt or of `Starting kernel`. They
   show how much of the window the block used.

Why this works: these are U-Boot v2026.07's lines (upstream tag
`v2026.07`, commit ece349ade297; the board runs `U-Boot
2026.07_armbian`, whose `Hit any key to stop autoboot: %d` line is
upstream's unkeyed form). Armbian's own U-Boot patches were not read.

- `common/board_r.c:659-661`: in `init_sequence_r`, `serial_initialize`
  (the console UART probed again after relocation) runs right before
  `dm_announce`, which prints the `Core: ... uclasses` line
  (`common/board_r.c:552`). So a byte sent after `uclasses` is seen
  reaches the UART after its last probe.
- `drivers/serial/ns16550.c:217-249` with `include/ns16550.h:154-156`:
  the probe (`ns16550_serial_probe`, `ns16550.c:520`) calls
  `ns16550_init`, which writes FCR with `UART_FCR_RXSR`, the receive FIFO
  reset. Bytes that arrive before that probe (in SPL, TF-A, or U-Boot
  before relocation) are dropped, not kept. The T6's UART2 is
  `snps,dw-apb-uart` (`ns16550.c:601`), with a 64-byte receive FIFO.
- `common/autoboot.c:376-390`, `abortboot_single_key`: it prints
  `Hit any key to stop autoboot: %d` (`print_boot_delay`, line 373), then
  checks `tstc()` **before** the countdown. A key already waiting is
  consumed by `getchar()` and stops autoboot at once. The countdown loop
  (lines 392-411) only adds the 1 s. Nothing flushes input on this path:
  `console_flush_stdin` runs only on the keyed path with
  `CONFIG_AUTOBOOT_FLUSH_STDIN` (lines 342-348). The board's line is the
  unkeyed one; the keyed path prints `CONFIG_AUTOBOOT_PROMPT`, by default
  `Autoboot in %d seconds` (`boot/Kconfig:1600-1602`).
- Between the probe and `abortboot`, only `ctrlc()`
  (`common/console.c:901`) would eat a byte, and it treats anything other
  than 0x03 as nothing. No `ctrlc()` call was found in the MMC, env,
  driver-core, serial, clock, pinctrl, power or ethernet code that runs
  in between. The three writes cover a byte lost anyway.

So the window runs from the `Core:` line to the end of the 1 s countdown:
MMC, environment, console and network set-up, plus `bootdelay`. Before
this, the key had to land within the countdown alone, after the autoboot
line. Session uboot-s1d (2026-11-30) missed that twice by one model turn,
the first time waiting on U-Boot proper's banner. That banner is printed
before relocation, so a key sent then is lost to the FIFO reset. Try 2
then made it with the expect and the write in one block
(`tools/cts/log/2026-11-30-t6-uboot-s1d-7f8ef00e/`).

Why ctrl-u: `abortboot_single_key` takes any key and consumes only one.
The other two stay in the FIFO and reach U-Boot's command line. There
ctrl-u erases the line: `cread_line_process_ch`
(`common/cli_readline.c:354-358`, `BEGINNING_OF_LINE` and
`ERASE_TO_EOL`, lines 205-219) prints nothing on an empty line, and so
does the editing-off reader (`cli_readline.c:585-592`). With
`CONFIG_CMDLINE_FLUSH_STDIN`, `cli_loop` drops them instead
(`common/cli.c:299-300`). Either way the console shows `=> ` with
nothing after it, so the first command's echo check (step 4.4) still
holds. A space would stand before that echo; ctrl-c would print
`<INTERRUPT>` lines that `prompt-go.py check` reads as commands outside
the route. If a timed-out expect sends ctrl-u early, it reaches Linux's
tty or shell (line kill, nothing runs without a CR). SPL and TF-A do not
read the console, and the FIFO reset drops it before U-Boot proper.

Results:

- No `uclasses` and no autoboot line within 240 s: that is run's exit 12.
  Only ctrl-u went out. Check the boot_id (step 5.2) and report.
- `=> ` follows `Hit any key to stop autoboot: 0` with nothing after it:
  go on to step 4.
- `=> ` with any bytes after it before the first command: type nothing.
  Ask the decision tool (step 4.2 and 4.3); it decides what comes next.
- Linux boots instead (`Starting kernel` or `bootflow` lines, no prompt):
  that is run's exit 4. Write nothing more. Wait for Linux as in step 5,
  then unstage (step 7), stage again (step 1) and retry the run from
  step 2 **at most once**, with this same block. A second miss stops the
  session. When instead no boot bytes at all came while waiting (no
  `uclasses`, no autoboot line, no `Starting kernel`: the stream went
  silent, not the key missed), this is code 4 with lost boot output --
  "One run per console connection after a loss" ends the item here, and
  the retry runs on a new lease, never on this connection. Report both runs' offsets (3.4) and the farm need of the
  report's "expect-and-write" issue: a lease call that writes a byte
  on a pattern, without a model turn between them.

### 4. Type the plan one command at a time

Repeat until the decision tool prints `go`, `reset` or nothing to type:

1. `serial_read` from the last `next_offset` until the console sits at a
   fresh `=> ` prompt. The answer to the last command is complete only
   when a prompt line follows it.
2. Make the transcript of the run so far from every saved read:

   ```sh
   python3 -I tools/cts/t6-lease-transcript.py <raw>/transcript.txt <raw>/*.json --from-offset <start>
   ```

   It decodes `\xNN` escapes back to bytes, joins the reads by offset,
   drops CR, NUL and 0xFF, and starts at the autoboot line. Exit codes: 0
   written; 2 usage; 3 input unusable (unreadable, no console text, no
   autoboot line); 4 the bytes are not one unbroken run (an offset gap or
   overlap, a length that does not match the offsets, a `truncated` read
   it cannot place). On 3 or 4, nothing more is typed: that is "needs a
   person" if the board is at the prompt.
3. Ask what comes next:

   ```sh
   python3 -I driver/tools/uboot-t6/prompt-reads.py next <raw>/transcript.txt                        # a reads run
   python3 -I driver/tools/uboot-t6/prompt-go.py check <raw>/transcript.txt <name>.bin <size> <crc>  # a go run
   ```

   `prompt-reads.py next` prints the one command on stdout and its reason
   on stderr. Exit codes: 0 a command printed; 3 an answer is an error, and
   `reset` is printed (type it); 4 nothing may be typed (a command out of
   the plan, text past `Starting kernel`, no prompt yet, an answer not
   complete, or `reset` already entered); 2 usage.

   `prompt-go.py check` prints the command alone on its first line, and a
   `# ` reason after it. Exit codes: 0 the next command of the route (`go
   0x10000000` only after all five answers matched); 8 an answer differed
   or a command was out of order, and `reset` is printed; 4 a command
   outside the route is in the transcript, and `reset` is printed when the
   transcript ends at a prompt, otherwise `none`; 5 `none` (no prompt yet,
   the last answer not closed, or `go` or `reset` already entered); 7
   `none`, U-Boot started Linux; 2 usage.

   On a 4 or 5 caused by an incomplete answer, read on (step 4.1) and ask
   again. A 4 for any other cause, or a 7, means type nothing more: go to
   step 5 if Linux is booting, otherwise the board needs a person.
4. Type the printed command:
   1. `serial_write` the command exactly as printed, `newline:"none"`.
   2. `serial_read` from the offset before that write, decode it the same
      way, and compare the echo with the command.
   3. If the echo equals the command exactly, byte for byte, with nothing
      before or after it, `serial_write` an empty text with
      `newline:"cr"`. The command is now entered.
   4. If it does not, do not send CR. Send ctrl-c (`serial_write` `^C`
      with `escape`, `newline:"none"`). U-Boot prints `<INTERRUPT>` and a
      fresh prompt. What comes next differs by run:
      - A reads run: `prompt-reads.py next` passes over a line dropped
        with ctrl-c (`=> ...<INTERRUPT>` with no answer). Read up to the
        fresh prompt (4.1) and type the same command again from 4.4.1.
      - A go run: `prompt-go.py check` does not pass over a dropped line.
        It reads `=> ...<INTERRUPT>` as a command outside the route and
        exits 4 with `reset`. Ask it again after the fresh prompt (4.1 to
        4.3) and type the `reset` it prints by these same rules. The run
        then has no `go`, and `prompt-go.py judge` gives it 5 ("not in
        go_allowed"). If step 5.2 finds a new boot_id, write in
        `<rec>/record.txt` by hand that a mistyped line was dropped, that
        `reset` was entered and that Linux is back. That run stops the
        session like an 8.
   5. After 3 attempts at one command without a matching echo, stop
      writing. The board stays at the U-Boot prompt, which is run's exit 5:
      it needs a person. On a go run this counts the attempts at `reset`
      after a dropped line.

A go run ends this step with `go 0x10000000`, or with `reset` after an
answer differed (code 8) or a line was dropped (4.4.4). A reads run ends
with `reset`.

If step 4.1's reads stop bringing bytes while U-Boot answers a command,
go to step 4a. Do not type on.

### 4a. The stream stops after a large answer (issue #11874)

The network serial adapter can stop passing bytes after a large burst. In
uboot-s1d it happened after `dm tree` (844 devices): no byte came for 15
minutes, while the adapter still answered `busy` (the lease held its
slot). A new connection to the adapter works again (README, "When the
UART stream stops"). The bytes sent during the stall are lost. The
prompt-reads plan therefore reads the `md.l` words first and puts the
large-output commands last, bounded (item reads-order-stall): a stall
then costs only the answer it hit. `printenv` is a large-output command too
(s1e stalled on it, the third command, before any `md.l`); the lease route
skips it, `clk dump` and `dm tree` by default (`T6_READS_LARGE=last` adds
them), and keeps a total answer-byte budget, `T6_READS_BUDGET` (default
6000, 0 none): past it `prompt-reads.py next` offers no more optional
command, says so in one line and goes on to `reset`; then go on to the
probes.

A stall means: the last command's CR was sent, no fresh `=> ` came, and
`serial_read` from the last `next_offset` returns no new byte for 60 s.
At 1500000 baud even `dm tree`'s answer takes well under a second.

1. Write nothing. Do not send CR: an empty line at U-Boot's prompt runs the
   last command again (`md.l`, or the large answer that stalled). Do not
   send `reset`, and never cut power or reset the board.
2. `serial_status`: note the offset and what it says about the
   connection. Save it under `<raw>` like a read.
3. Reattach once: make the lease open a new connection to the adapter,
   if its tools can do that without giving up the lease (for example
   when `serial_status` shows the connection closed and the lease
   reconnects). Never connect to the adapter yourself and never start
   anything on a farm node. If the lease's tools cannot reattach, the
   board needs a person: stop here and report it, with the farm need of
   the report's "lease reattach" issue.
4. After the reattach, `serial_status` again: its offset is `<re>`. Save
   every later read under `<raw>/reattach/`, not `<raw>`, so the gap
   never enters a transcript. `serial_read` from `<re>` for 10 s.
5. Send one ctrl-c (`^C` with `escape`, `newline:"none"`), the key of
   step 4.4.4, and `serial_expect` `=> ` from `<re>`, 30 s in all (each
   expect at most 25 s). At U-Boot's
   prompt it prints `<INTERRUPT>` and a fresh `=> `.
   - No fresh `=> `: the board's state is unknown. It needs a person; stop.
   - A fresh `=> `: U-Boot still answers. Make the transcript from the
     reads before the stall only (`<raw>/*.json`, which run without a gap
     up to the stall) and keep the run's record (step 6).
6. Ending the run after a fresh `=> `:
   - A reads run: whatever reads-order-stall's `prompt-reads.py` says.
     If `prompt-reads.py next` on the pre-stall transcript prints
     `reset`, type it as step 4.4 does (the echo check), then go to
     step 5. If it prints no command, the board needs a person.
   - A go run before `go`: `prompt-go.py check` on the pre-stall
     transcript decides in the same way; type only `reset`, and only
     when it prints `reset`.
   - After `go` or `reset` nothing is ever written (step 5). A stall
     there only means the UART stream is gone. Linux back is judged by
     the boot_id over ssh (step 5.2).
7. In `<rec>/record.txt`, write by hand: the command that stalled, the
   offset of its CR, the stall's length, the reattach and `<re>`, the
   ctrl-c, what was typed after it, and the boot_id outcome (new or
   not, never the value). The session stops after this run, like any
   failure. Undo the staging (step 7) only if Linux is back.

A second stall in the same run is not reattached again: stop and report,
board as it is.

### 5. After `go` or `reset`, write nothing more

Once the CR after `go` or `reset` is sent, nothing more is written to the
line, whatever comes. The image owns the UART, then Armbian does. The image
returns by PSCI SYSTEM_RESET or by WDT0, and U-Boot's `bootflow scan -lb`
boots Armbian by itself.

1. `serial_expect` with pattern `login:`, each expect at most 25 s
   ("Waiting on the line"), `since` at the last `next_offset`. Wait up to
   `<N>` (step 1) plus 180 s after `go`, or 180 s after `reset`, in all.
   After `go`, `## Starting
   application` must appear first; without it the run is code 9. Save
   every read under `<raw>` as before.
2. `ssh "$BOARD_HOST" cat /proc/sys/kernel/random/boot_id` and compare the
   result with step 2's value.
   - A new boot_id means Linux is back, even with no login on the UART.
     The adapter can stop its stream inside the kernel's output (issue
     #11874).
   - The same boot_id, or no answer: the board did not come back.
   - No login on the UART and no new boot_id: the board needs a person.
     That is code 6 after `reset` and code 10 after a started image.
     Report it and do not retry.

   Keep the outcome (new or not, never the value): it is what step 6
   passes to `prompt-go.py judge` as `--linux-back`, and step 6 passes
   that flag only when a new boot_id was seen.

### 6. Record, judge, summarise, redact, copy

Make the whole run's transcript from the autoboot line to the end of the
capture:

```sh
python3 -I tools/cts/t6-lease-transcript.py <raw>/full.txt <raw>/*.json --from-offset <start>
```

Then, into `<rec>`:

```sh
python3 -I driver/tools/uboot-t6/prompt-reads.py record <raw>/full.txt <rec>                                  # a reads run
python3 -I driver/tools/uboot-t6/prompt-go.py judge <raw>/full.txt <rec> <name>.bin <size> <crc> <probe>        # a go run
#   append --linux-back to the judge line only when step 5.2 saw a new boot_id
```

`prompt-reads.py record` writes `answers.txt` and `uart.log` (whose first
line says `lease route: typed through the lease console tools, no
typed.log`). Exit codes: 0 the whole plan, `reset` and Linux's login; 3 an
answer was an error (written as read); 5 the plan stopped before `reset`;
6 `reset`, no login in the transcript; 4 refused, nothing written; 2 usage.

`prompt-go.py judge` writes `answers.txt`, `image.log`, `verdict.txt` and
`uart.log` as run does. It uses run's exit codes, as far as the transcript
shows them; see the table below. With `--linux-back` (step 5.2 saw a new
boot_id) it knows that a capture ending without the probe's end line and
without a login lost its bytes rather than lost the image: each expected
line not seen is `unread`, not `missing`, `verdict.txt` ends `VERDICT
<probe> UNREAD (console lost N bytes after go)` and judge exits 13 -- not
a verdict. A line that was seen and fails keeps `VERDICT <probe> FAIL` and
exit 11. Without the flag the same capture stays exit 10, as before.
`prompt-reads.py record` has no such flag: a reads run is judged as
before.

If step 5.2 found a new boot_id but the transcript has no login, a 6 or a
10 from these tools means "no login on the UART" only, and a go run judged
with `--linux-back` is not 10 for lost bytes: UNREAD (13) when the image's
output was lost, 11 when a line seen failed. A go run whose `verdict.txt`
still ends `VERDICT <probe> PASS` with no login exits 10 from judge; with
a new boot_id the route reports it as 0 (PASS, Linux back), the way
`prompt-go.sh` maps it. Reads runs keep their 6. In every such case report
the run the way `prompt-lib.sh` does: Linux is back (README, "When the
UART stream stops"). Write the boot_id check's outcome (new or not, never
the value) into `<rec>/record.txt` by hand.

Then follow README steps 6, 7, 11 and 12:

```sh
T6_ROUTE=uboot driver/tools/kexec-zephyr/t6-verdict.sh <probe> <rec>/image.log   # only to judge a record apart; not for gl_test or deqp
python3 -I tools/cts/t6-uboot-handover-summary.py [--handover-from <earlier go record>] <reads-rec> <go-rec> [<go-rec>...]
tools/cts/t6-uboot-log.sh --slice --commit <sha40> --sums <img>/SHA256SUMS --note "<what the session did>" <YYYY-MM-DD> <name> <sha8> RECORD-DIR...
tools/cts/t6-redact-check.sh tools/cts/log/<YYYY-MM-DD>-t6-uboot-<name>-<sha8>
```

- `t6-verdict.sh`: 0 PASS; 1 FAIL (n of m lines not ok); 2 usage.
- `t6-uboot-handover-summary.py`: 0; 2 usage; 3 an address in the input;
  4 a record unreadable. `--handover-from PRIOR` names an earlier go
  record (normally a `t6_gpu` one from a previous session's slice) for a
  session whose own records do not repeat the hand-over lines -- for
  instance one with fewer than two GO records of its own: those lines then
  come from PRIOR, each ending `[from PRIOR]`, with PRIOR's verdict
  listed; the WDT0, stop, GIC, CNTFRQ and feeder lines still come from the
  session's GO records (README, "The same session on the lease route",
  step 8).
- `t6-uboot-log.sh --slice` copies every record directory through
  `tools/cts/console-redact.py` into one slice directory, beside a
  `slice.txt` (board=t6, set=uboot, result=none), `COMMIT`, `README.txt`,
  `SHA256SUMS` and a `.license` per file, then runs
  `python3 -I tools/cts/slices.py check`. `--commit` is the full hash the
  images were built from and starts with `<sha8>`; `--sums` the built
  images' `SHA256SUMS` lines; `--note` the README.txt text (the default is
  one generic line). Exit codes: 0 copied; 1 refused (a secret survived
  the redaction or the slice check failed; it names the file and the kind;
  fix a copy of the record by hand, or use `--exclude NAME`, and run it
  again); 2 usage, a bad argument, no text file or two records with one
  base name; 3 the destination exists. One record at a time, without
  `--slice`, copies a single record directory (README step 12).
- `t6-redact-check.sh` on the copy: 0 clean; 1 a finding (file, line and
  kind, never the text); 2 usage or a missing file.

Nothing of `records/` leaves this host unchecked, and `<raw>` never
leaves it at all.

dEQP rows: run each row by steps 1 to 7, with `<probe>` set to `deqp`
and `<name>` to `<LABEL>.bin`, and only after `gl_test` passed. The stop
rules are the direct route's: a row's 0 or 11 (Armbian back) lets the
next row run; 13 (UNREAD: the row ran, Linux came back, its output was
lost -- not a verdict) stops the session and the row is not run again on
that console connection; any other code stops the session as before.
(step 6's per-run `prompt-go.py judge` gives each row's code.)

The rows' judging and tally are one command once the runs are done:
`tools/cts/t6-uboot-rows.sh` runs on this route in its lease mode. Put
each row's whole transcript (the `full.txt` step 6 made) at
`<dir>/<LABEL>.txt`, and an empty `<dir>/<LABEL>.linux-back` beside it
when step 5.2 saw a new boot_id for that row, then run

    T6_CONSOLE=lease T6_LEASE_TRANSCRIPTS=<dir> \
      tools/cts/t6-uboot-rows.sh <img> <out-dir> <LABEL>...

which runs `prompt-go.py judge` on each transcript into
`<out-dir>/<LABEL>.rec` and writes `<out-dir>/rows.tsv`, one line per
row; it touches no board and `--go` is refused (exit 2). A label with no
transcript yet stops the run (exit 3) without a row: make the transcript
and rerun; labels rows.tsv already holds with 0 or 11 are skipped, so
the rerun resumes.
Then compare the outcomes with `python3 -I
tools/cts/t6-uboot-deqp-compare.py --uboot <out-dir> --armbian
tools/cts/log/2026-11-24-t6-gles2-S?-8ff01055` (README step 9), before
the slice's copy.

### 7. Undo

```sh
BOARD_HOST="$BOARD_HOST" driver/tools/uboot-t6/stage.sh undo   # T6_RECORD_DIR as exported at the start
```

Run it when the session ends, passed or stopped, and after a missed
autoboot (step 3). It needs Armbian back. If the board is not back in
Linux, do not undo; the board needs a person. Exit codes: 0 `/boot/yakogl`
removed and `/boot` as before; 1 `/boot/yakogl` removed, but a stock file
differs (named; a kernel update does this); 2 usage; 3 refused.

## Exit codes of a run

There is no wrapper on this route, so the codes are the ones
`prompt-go.py judge` and `prompt-reads.py record` give, or the ones the
agent reaches by these steps. Each has one meaning, as in `README.md`
("The route", "Prompt reads"):

| Code | Meaning | Next |
|---|---|---|
| 0 | the plan done or verdict PASS, Armbian back | next image |
| 4 | autoboot missed, Linux booted | step 7, retry once (step 3); a second 4 stops the session; with the boot output lost, no retry on this connection (one run per connection) |
| 5 | stopped at the U-Boot prompt (echo never matched 3 times, no answer, prompt lost) | needs a person |
| 5, Linux back | a go run whose dropped line was followed by `reset` (step 4.4.4), new boot_id | stop the session, step 7 |
| 5, stall | the stream stopped (step 4a); `record.txt` says whether `reset` was typed after the reattach and whether Linux is back | Linux back: stop the session, step 7; otherwise needs a person |
| 6 | an answer differed or reset entered, no sign of Linux | needs a person |
| 7 | a command made U-Boot leave the prompt and start Linux | stop the session, step 7 |
| 8 | an answer differed: no `go`, `reset` entered, Armbian back | stop the session, step 7 |
| 9 | `go` not answered (no `## Starting application`) | needs a person unless Linux is back |
| 10 | the image started, no sign of Linux | needs a person |
| 11 | verdict FAIL, Armbian back | record the cause; a dEQP row goes on, otherwise stop |
| 12 | no autoboot line; nothing but step 3's ctrl-u written | stop, report |
| 13 | the image started, Linux is back by boot_id, and its output was not captured: `VERDICT <probe> UNREAD` (step 6's `--linux-back`); not a verdict, no line seen failed | stop the session and run step 7's undo; the next run needs a new console connection (a new lease) |

The wrappers' 1, 2, 3, 40 and 41 do not occur here: their checks are
steps 0, 1 and 5.2. A stuck board (5, or 6, 9, 10 or 12 with no new
boot_id after step 5's wait) with the farm's power-cycle resource leased
is freed as "Recovering a stuck board" describes; that is not a retry.

## Needs a person

The board needs a person when:

- the run ends as 5 (except step 4.4.4's 5 with Linux back), 6 or 10,
  or as 9 with no sign of Linux;
- Linux is not back within step 5's wait (no login, no new boot_id);
- a lease tool fails, `t6-lease-transcript.py` exits 3 or 4 while the
  board is at the prompt, or an echo fails 3 times;
- the stream stopped (step 4a) and the lease could not reattach, no
  fresh `=> ` answered the ctrl-c, the decision tool printed no `reset`,
  or it stopped a second time;
- the board answers something the tools did not foresee while it is
  outside Linux.

When that happens:

1. Stop writing.
2. Do not reboot, reset or retry, and do not undo the staging.
3. If the run ends stuck (5, or 6, 9, 10 or 12 with no new boot_id after
   step 5's wait) and the farm's power-cycle resource for the T6 is
   leased (it always is: step 0), free the board as "Recovering a stuck
   board" describes, once. That is the only case in which this route
   touches the board's power.
4. Report the record directory's name, the code, the last console lines
   (redacted) and `T6_HAND`'s status (`none` or set; never its value) and whether the
   power switch was leased.

A stuck board is reported, never retried.

## Recovering a stuck board

The farm's power-cycle device for the T6 (resource `nanopc-t6-power`, its
tools offered while the board is leased) is used only to free a board
that cannot be left where it is: after exit 5 (the board sits at the
U-Boot prompt), or after exit 6, 9, 10 or 12 with no new boot_id once
step 5's wait has run out. It is never a retry of the run and never a
shortcut around a console loss ("One run per console connection after a
loss"): cut power once, and only to bring the board back to Armbian.
After the power cycle:

1. Wait over ssh for a new boot_id. No U-Boot command is typed, nothing
   is written to the line.
2. Run step 7's undo.
3. Keep the session stopped, as the exit code says. The next run, from
   any item, happens on a new console connection, which does not cure the
   loss (see step 0).

At most one power cycle, judged by a new boot_id over ssh; never a retry
of the image. If no new boot_id shows after it, do not cycle again: report
the board as needing a person. Write the power cycle and its outcome (the
code, the new boot_id: new or not, never the value) into `<rec>/record.txt`
by hand. A session that somehow has no leased switch and no person
(`T6_HAND=none`, no `T6_POWER`) is refused by step 0; "needs a person"
stands as written for it: report and do not touch.
