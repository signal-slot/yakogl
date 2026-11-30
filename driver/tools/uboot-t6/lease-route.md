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

`BOARD_HOST` (the root ssh login on the board), `T6_HAND` and the lease's
console come from the environment only. None of them is ever written into a
file, a record or a commit. This file names no address, port or serial
device, and a record never holds one.

## Names used below

Paths are from the checkout's root.

| Name | Meaning |
|---|---|
| `<img>` | the image directory, built from one origin/main commit (`COMMIT`, `SHA256SUMS`) |
| `<probe>` | `t6_cold`, `t6_gpu`, `t6_fw`, `t6_submit`, `gl_test`, `triangle`, or `deqp` for a dEQP row |
| `<name>.bin` | the staged file: a build's `zephyr.bin` copied to `<probe>.bin`, or to `<LABEL>.bin` for a row |
| `<fp>` | the `/boot` fingerprint file. It stays on this host, outside the tree. |
| `<session>` | `records/nanopc-t6/<YYYYMMDD-HHMM>-<name>-<sha8>/` (gitignored) |
| `<rec>` | one run's record: `<session>/<YYYYMMDD-HHMMSS>-t6-uboot-reads` or `<session>/<YYYYMMDD-HHMMSS>-t6-uboot-go`, one per run |
| `<raw>` | `records/nanopc-t6/<YYYYMMDD-HHMM>-<name>-<sha8>-raw/<run>/`: the saved `serial_read` results, one JSON file per read. It sits beside `<session>`, not in it, so step 6's log copy never takes it. |
| `<size>`, `<crc>` | the staged file's size in decimal bytes and its zlib CRC-32 as eight hex digits |

Get `<size>` and `<crc>` on this host:

```sh
stat -c %s <img>/<name>.bin
python3 -I -c 'import sys,zlib;print("%08x"%zlib.crc32(open(sys.argv[1],"rb").read()))' <img>/<name>.bin
```

## Board limits

- Only `/boot/yakogl` is staged, and only through `stage.sh`. Never write
  the eMMC's loader or boot area.
- The only U-Boot commands typed are the ones `prompt-reads.py next` or
  `prompt-go.py check` prints, plus the one space that stops autoboot and
  ctrl-c to drop a mistyped line. Never type `setenv`, `saveenv`,
  `bootcmd` or any environment change. U-Boot's own variables (such as
  `filesize`, which `ext4size` sets) are only read. Never type a command
  from memory. Never send `serial_send_break`.
- No kernel module is loaded or unloaded. Tailscale and sshd are left
  alone.
- One reboot (`systemctl reboot`) per run. Nothing reboots, resets or
  power-cycles the board otherwise.
- A stuck board is reported, not retried. A board that is not back in
  Linux ("needs a person" below) stays as it is. Do not write to the line
  again, do not reboot it again, do not undo the staging. Report it.
- A session stops at its first failure. Record the cause; do not try the
  next image.

## Steps

### 0. Preflight (host only)

```sh
T6_CONSOLE=lease T6_HAND="${T6_HAND:-none}" driver/tools/uboot-t6/preflight.sh <img>
```

Use `T6_HAND` from the environment, or `none` when it does not name anyone
(`none` means "no one at the power switch"). Exit codes: 0 go on; 1 a check
printed `FAIL` (a host result, the board was not touched: fix the host and
run it again); 2 usage. Check (c) uses the local `origin/main` ref, or the
clone-time main ref when there is no fetch access. Check (e) prints the
`console-check.sh` command. Do not run that command on this route: it
opens the line the lease holds. If the uboot-t6 tools changed, run
`driver/tools/uboot-t6/selftest.sh` once.

With `T6_HAND=none`, nobody can cut the power. A run that ends at the
prompt (code 5) or with a started image that never returns (code 10) then
holds the board until someone arrives. This is the reason for the "needs a
person" rule.

### 1. Stage, after the `/boot` fingerprint check

For each image of the session, before its reboot:

```sh
BOARD_HOST="$BOARD_HOST" driver/tools/uboot-t6/stage.sh check <img>/<name>.bin <fp>   # only once <fp> exists
BOARD_HOST="$BOARD_HOST" driver/tools/uboot-t6/stage.sh stage <img>/<name>.bin <fp>
```

The first `stage` writes `<fp>` before anything changes on the board.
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

### 2. Note the offset, then reboot

1. `serial_status`: note its offset as `<start>`. Save every later
   `serial_read` result as its own file under `<raw>`, with `since` set to
   `<start>` or to the last read's `next_offset`. Never skip a read.
2. `ssh "$BOARD_HOST" cat /proc/sys/kernel/random/boot_id`: keep the value
   (only in the session's working memory; it is a UUID and never goes into
   a committed file).
3. `ssh "$BOARD_HOST" systemctl reboot`. This is the command `prompt-lib.sh`
   uses. The ssh connection drops; that is expected.

Write nothing to the line between the reboot and U-Boot's autoboot line.
Armbian logs root in on this UART, so a byte written there could reach a
root shell.

### 3. Stop autoboot

1. `serial_expect` with pattern `Hit any key to stop autoboot`, `since`
   `<start>`. Its cap is 120 s; loop it with `since` at the last
   `next_offset`, for up to 240 s in all (the wrappers' `boot_wait`).
2. As soon as it matches, `serial_write` one space with `newline:"none"`.
   U-Boot's `bootdelay` is 1 s, so make this the very next call, with no
   other call in between, **in the same tool-call block** as the
   `serial_expect` of step 3.1: the lease runs one block's calls in order,
   so the write goes out as soon as the expect returns. A write in the
   next model turn comes too late. Session uboot-s1d (2026-11-30) missed
   autoboot that way twice: once after the autoboot line, and once after
   U-Boot proper's banner, about 500 console bytes earlier. The one-block
   form stopped autoboot (`tools/cts/log/2026-11-30-t6-uboot-s1d-7f8ef00e/`).
   If the expect times out, the space is still written. By then Linux
   has booted and one space with no CR does nothing at its shell.

Results:

- No autoboot line within 240 s: nothing was written. That is run's exit
  12. Check the boot_id (step 5.2) and report.
- U-Boot's prompt `=> ` follows: go on to step 4.
- Linux boots instead (`Starting kernel`, no prompt): that is run's exit 4.
  Write nothing more. Wait for Linux as in step 5, then unstage (step 7),
  stage again (step 1) and retry the run from step 2 **at most once**. A
  second miss stops the session; report it.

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

### 5. After `go` or `reset`, write nothing more

Once the CR after `go` or `reset` is sent, nothing more is written to the
line, whatever comes. The image owns the UART, then Armbian does. The image
returns by PSCI SYSTEM_RESET or by WDT0, and U-Boot's `bootflow scan -lb`
boots Armbian by itself.

1. `serial_expect` with pattern `login:`, looped at its 120 s cap with
   `since` at the last `next_offset`. Wait up to `<N>` (step 1) plus 180 s
   after `go`, or 180 s after `reset`. After `go`, `## Starting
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

### 6. Record, judge, summarise, redact, copy

Make the whole run's transcript from the autoboot line to the end of the
capture:

```sh
python3 -I tools/cts/t6-lease-transcript.py <raw>/full.txt <raw>/*.json --from-offset <start>
```

Then, into `<rec>`:

```sh
python3 -I driver/tools/uboot-t6/prompt-reads.py record <raw>/full.txt <rec>                                  # a reads run
python3 -I driver/tools/uboot-t6/prompt-go.py judge <raw>/full.txt <rec> <name>.bin <size> <crc> <probe>       # a go run
```

`prompt-reads.py record` writes `answers.txt` and `uart.log` (whose first
line says `lease route: typed through the lease console tools, no
typed.log`). Exit codes: 0 the whole plan, `reset` and Linux's login; 3 an
answer was an error (written as read); 5 the plan stopped before `reset`;
6 `reset`, no login in the transcript; 4 refused, nothing written; 2 usage.

`prompt-go.py judge` writes `answers.txt`, `image.log`, `verdict.txt` and
`uart.log` as run does. It uses run's exit codes, as far as the transcript
shows them; see the table below.

If step 5.2 found a new boot_id but the transcript has no login, the
record's 6 or 10 means "no login on the UART" only. Report it the way
`prompt-lib.sh` does: Linux is back (README, "When the UART stream stops").
Write the boot_id check's outcome (new or not, never the value) into
`<rec>/record.txt` by hand.

Then follow README steps 6, 7, 11 and 12:

```sh
T6_ROUTE=uboot driver/tools/kexec-zephyr/t6-verdict.sh <probe> <rec>/image.log   # only to judge a record apart; not for gl_test or deqp
python3 -I tools/cts/t6-uboot-handover-summary.py <reads-rec> <t6_gpu-rec> [<t6_cold-rec>]
tools/cts/t6-uboot-log.sh <session> <YYYY-MM-DD> <name> <sha8>
tools/cts/t6-redact-check.sh tools/cts/log/<YYYY-MM-DD>-t6-uboot-<name>-<sha8>
```

- `t6-verdict.sh`: 0 PASS; 1 FAIL (n of m lines not ok); 2 usage.
- `t6-uboot-handover-summary.py`: 0; 2 usage; 3 an address in the input;
  4 a record unreadable.
- `t6-uboot-log.sh` copies every text file through
  `tools/cts/console-redact.py` and refuses a copy that still holds
  anything it must not. Exit codes: 0 copied; 1 refused (it names the file
  and the kind; fix a copy of the record by hand, or use `--exclude NAME`,
  and run it again); 2 usage or no text file; 3 the destination exists.
- `t6-redact-check.sh` on the copy: 0 clean; 1 a finding (file, line and
  kind, never the text); 2 usage or a missing file.

Nothing of `records/` leaves this host unchecked, and `<raw>` never
leaves it at all.

dEQP rows: `tools/cts/t6-uboot-rows.sh` opens the line itself and cannot
run on this route. Run each row by steps 1 to 7, with `<probe>` set to
`deqp` and `<name>` to `<LABEL>.bin`, and only after `gl_test` passed. A
row's 0 or 11 lets the next row run; any other code stops the session.
Then compare the outcomes with `python3 -I
tools/cts/t6-uboot-deqp-compare.py --uboot <rec>... --armbian
tools/cts/log/2026-11-24-t6-gles2-S?-8ff01055` (README step 9), before
step 6's copy.

### 7. Undo

```sh
BOARD_HOST="$BOARD_HOST" driver/tools/uboot-t6/stage.sh undo <fp>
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
| 4 | autoboot missed, Linux booted | step 7, retry once |
| 5 | stopped at the U-Boot prompt (echo never matched 3 times, no answer, prompt lost) | needs a person |
| 5, Linux back | a go run whose dropped line was followed by `reset` (step 4.4.4), new boot_id | stop the session, step 7 |
| 6 | an answer differed or reset entered, no sign of Linux | needs a person |
| 7 | a command made U-Boot leave the prompt and start Linux | stop the session, step 7 |
| 8 | an answer differed: no `go`, `reset` entered, Armbian back | stop the session, step 7 |
| 9 | `go` not answered (no `## Starting application`) | needs a person unless Linux is back |
| 10 | the image started, no sign of Linux | needs a person |
| 11 | verdict FAIL, Armbian back | record the cause; a dEQP row goes on, otherwise stop |
| 12 | no autoboot line, nothing written | stop, report |

The wrappers' 1, 2, 3, 40 and 41 do not occur here: their checks are
steps 0, 1 and 5.2.

## Needs a person

The board needs a person when:

- the run ends as 5 (except step 4.4.4's 5 with Linux back), 6 or 10,
  or as 9 with no sign of Linux;
- Linux is not back within step 5's wait (no login, no new boot_id);
- a lease tool fails, `t6-lease-transcript.py` exits 3 or 4 while the
  board is at the prompt, or an echo fails 3 times;
- the board answers something the tools did not foresee while it is
  outside Linux.

When that happens:

1. Stop writing.
2. Do not reboot, reset or retry, and do not undo the staging.
3. Report the record directory's name, the code, the last console lines
   (redacted) and `T6_HAND`'s status (`none` or set; never its value).

A stuck board is reported, never retried.
