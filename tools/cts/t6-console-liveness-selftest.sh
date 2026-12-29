#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# t6-console-pty.py's liveness (docs/notes/mali-t6-runner.md, "Is the console
# alive?"), no board: the marker logic with a clock of its own (skipped
# markers, a silent link, an ended console command, a new boot, the `end`
# marker, markers cut over two reads), then the bridge itself between a fake
# console command and a reader on its pty (the stream's bridge-loss lines and
# T6_LIVE_LOG's session verdicts), then --row-liveness, the row verdict
# t6-deqp-images.sh --run takes, and last a two-row tree through
# t6-deqp-images.sh --run with a fake board.sh (one row clean, one with
# skipped markers: done and bridge-loss, the console: count line,
# liveness.log, the rerun list, and the refusal of T6_LIVE_S without the one
# console session).
# Usage: t6-console-liveness-selftest.sh [path of t6-console-pty.py]
# gate-row: row: tools   t6-console-liveness-selftest.sh (t6-console-pty.py names a bridge-loss from end-to-end markers)
# gate-row: run: no_board_env bash tools/cts/t6-console-liveness-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool=${1:-$here/t6-console-pty.py}
fail=0
python3 -I - "$tool" <<'PY' || fail=1
import importlib.util, os, subprocess, sys, tempfile

tool = sys.argv[1]
sys.dont_write_bytecode = True  # no __pycache__ beside the tool
spec = importlib.util.spec_from_file_location("t6_console_pty", tool)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
fails = []


def check(what, cond):
    print("%s %s" % ("ok  " if cond else "FAIL", what))
    if not cond:
        fails.append(what)


def unit():
    """A Liveness of cadence 1 s with the record kept in lists."""
    said, rec = [], []
    lv = m.Liveness(1.0, said.append, lambda k, t: rec.append((k, t)))
    return lv, said, rec


def mk(seq, ms=0, end=False):
    return ("T6LIVE %d %d%s\r\n" % (seq, ms, " end" if end else "")).encode()


# --- the logic, its clock given -----------------------------------------
lv, said, rec = unit()
lv.open(0)
for i in range(1, 6):
    lv.feed(mk(i, i * 1000), float(i))
    lv.tick(i + 0.5)
lv.feed(mk(6, 6000, end=True), 6.0)
lv.tick(100.0)  # silence after `end` is the target's own stop
check("markers on time, then `end` and silence: no loss, session observed",
      not said and lv.close(100.0) == "observed")

lv, said, rec = unit()
lv.open(0)
lv.feed(mk(1) + mk(2) + mk(3), 1.0)
lv.feed(mk(7), 2.0)
check("a skipped marker sequence is a loss that names the missing markers",
      len(said) == 1 and "markers 4..6 missing" in said[0])
lv.feed(mk(8), 3.0)
check("markers after a loss do not take it back: session bridge-loss", lv.close(3.0) == "bridge-loss")

lv, said, rec = unit()
lv.open(0)
lv.feed(mk(1), 1.0)
lv.tick(1.0 + m.MISSED * 1.0 - 0.01)
check("no loss while the next marker is still within MISSED cadences", not said)
lv.tick(1.0 + m.MISSED * 1.0 + 0.01)
lv.tick(50.0)
check("a silent link past MISSED cadences is one loss, said once",
      len(said) == 1 and "no liveness marker" in said[0])
lv.feed(mk(2), 60.0)
check("markers that come back after the silence are recorded as resumed",
      any(k == "resumed" for k, _ in rec) and lv.close(60.0) == "bridge-loss")

lv, said, rec = unit()
lv.open(0)
lv.feed(mk(4), 1.0)
lv.console_ended(1.5)
check("the console command ending while a marker is due is a loss",
      len(said) == 1 and "console command ended" in said[0])
lv, said, rec = unit()
lv.console_ended(1.0)
check("the console command ending before any marker is not a loss", not said)

lv, said, rec = unit()
lv.open(0)
for i in range(1, 4):
    lv.feed(mk(i), float(i))
for i in range(1, 4):
    lv.feed(mk(i), 3.0 + i)
check("a sequence that starts again is a new boot of the target, not a loss",
      not said and any(k == "boot" for k, _ in rec) and lv.close(7.0) == "observed")

lv, said, rec = unit()
lv.open(0)
lv.feed(b"deqp: Pass dEQP-GLES2.x T6LI", 1.0)
lv.feed(b"VE 1 100\r\nab", 1.1)
lv.feed(b"c T6LIVE 2 200 tail\r\n", 1.2)
check("a marker cut over two reads and one inside a line are both read",
      lv.close(1.2) == "observed" and lv.last_seq == 2)

lv, said, rec = unit()
lv.open(0)
lv.feed(b"Booting Linux on physical CPU 0x0\r\n", 1.0)
lv.tick(100.0)
check("a session without any marker is no-marker, and nothing is due",
      not said and lv.close(100.0) == "no-marker")

lv, said, rec = unit()
lv.feed(mk(1), 1.0)
lv.tick(10.0)  # the loss happens while no reader has the pty open
lv.open(11.0)
lv.feed(mk(1), 12.0)
check("a loss while no reader had the pty open does not taint the next session",
      len(said) == 1 and lv.close(12.0) == "observed")

# --- the bridge, a fake console and a reader on its pty -----------------
CAD = 0.4  # a marker due every CAD s; the scripts print faster than that
reader = ("import os,sys,time\n"
          "fd=os.open(os.environ['T6_UART'],os.O_RDONLY|os.O_NOCTTY|os.O_NONBLOCK)\n"
          "buf=b'';t=time.time()\n"
          "while time.time()-t<float(sys.argv[2]):\n"
          "  try: buf+=os.read(fd,4096)\n"
          "  except (BlockingIOError, OSError): time.sleep(0.02)\n"
          "open(sys.argv[1],'wb').write(buf)\n")


def bridge(d, name, script, read_s, live=str(CAD), extra=None):
    sh = os.path.join(d, name + ".sh")
    with open(sh, "w") as f:
        f.write("sleep 0.5\n" + script)
    out, log = os.path.join(d, name + ".read"), os.path.join(d, name + ".live")
    env = dict(os.environ, T6_CONSOLE_CMD="sh " + sh, T6_CONSOLE_RESTART_S="30", T6_LIVE_LOG=log)
    env.pop("T6_LIVE_S", None)
    if live is not None:
        env["T6_LIVE_S"] = live
    env.update(extra or {})
    p = subprocess.run([sys.executable, "-I", tool, "run", "--", sys.executable, "-I", "-c", reader, out, str(read_s)],
                       env=env, stderr=subprocess.PIPE, timeout=60)
    data = open(out, "rb").read() if os.path.exists(out) else b""
    lg = open(log).read() if os.path.exists(log) else ""
    return p, data, lg


def marks(a, b, step=0.1, end=False):
    s = "for i in $(seq %d %d); do printf 'T6LIVE %%d %%d\\r\\n' $i $((i*100)); sleep %g; done\n" % (a, b, step)
    if end:
        s += "printf 'T6LIVE %d 0 end\\r\\nt6: deqp done: PSCI SYSTEM_RESET at 1 ms (1 feeds)\\r\\n'\n" % (b + 1)
    return s


LOSS = b"#### t6-console-pty: bridge-loss: "
with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as d:
    p, data, lg = bridge(d, "steady", marks(1, 12, end=True) + "sleep 10\n", 3.5)
    check("bridge: markers end to end then `end`: no bridge-loss line in the stream",
          b"T6LIVE 5 " in data and LOSS not in data)
    check("bridge: T6_LIVE_LOG gives the session the verdict observed", "\tsession\t1 observed:" in lg)
    check("bridge: the summary line counts the sessions by verdict", b"liveness: reader sessions observed 1" in p.stderr)

    p, data, lg = bridge(d, "gap", marks(1, 4) + marks(9, 20) + "sleep 10\n", 3.0)
    check("bridge: skipped markers put a bridge-loss line into the row's stream",
          LOSS + b"markers 5..8 missing" in data)
    check("bridge: and the session is bridge-loss", "\tsession\t1 bridge-loss:" in lg)

    p, data, lg = bridge(d, "silent", marks(1, 5) + "sleep 10\n", 3.5)
    check("bridge: markers that stop while the console command stays up: one bridge-loss line",
          data.count(LOSS) == 1 and LOSS + b"no liveness marker" in data and "\tsession\t1 bridge-loss:" in lg)

    p, data, lg = bridge(d, "resume", marks(1, 4) + "sleep 2\n" + marks(5, 10) + "sleep 10\n", 4.5)
    check("bridge: markers back after a silence: still one loss, recorded resumed, session bridge-loss",
          data.count(LOSS) == 1 and "\tresumed\t" in lg and "\tsession\t1 bridge-loss:" in lg)

    p, data, lg = bridge(d, "ended", marks(1, 4), 2.5)
    check("bridge: the console command ending while a marker is due is a bridge-loss",
          LOSS + b"the console command ended" in data)

    p, data, lg = bridge(d, "reboot", marks(1, 6) + marks(1, 6, end=True) + "sleep 10\n", 3.0)
    check("bridge: a new boot (the sequence starts again) is no loss",
          LOSS not in data and "\tboot\t" in lg and "\tsession\t1 observed:" in lg)

    p, data, lg = bridge(d, "off", marks(1, 5) + "sleep 10\n", 3.0, live=None)
    check("bridge: without T6_LIVE_S nothing is watched: no line, no record, the stream relayed",
          LOSS not in data and b"T6LIVE 3 " in data and lg == "" and b"liveness:" not in p.stderr)

    p, data, lg = bridge(d, "bad", "true\n", 0.1, live="soon")
    check("bridge: a T6_LIVE_S that is not a number: exit 2 before anything starts",
          p.returncode == 2 and b"T6_LIVE_S" in p.stderr)

    # --- the row's verdict: t6-deqp-images.sh --run's call ----------------
    def row(text, status, live):
        c = os.path.join(d, "row.console")
        open(c, "w").write(text)
        env = dict(os.environ)
        env.pop("T6_LIVE_S", None)
        if live:
            env["T6_LIVE_S"] = live
        r = subprocess.run([sys.executable, "-I", tool, "--row-liveness", c, status], env=env,
                           stdout=subprocess.PIPE, timeout=30)
        return r.returncode, r.stdout.decode().rstrip("\n").split("\t")

    rc, v = row("T6:A\nT6LIVE 1 1000\n#### t6-console-pty: bridge-loss: markers 2..3 missing (x)\n"
                "t6: deqp done: PSCI SYSTEM_RESET at 9 ms (9 feeds)\n", "done", "2")
    check("row: a console with a bridge-loss line is bridge-loss even when it reached its end",
          rc == 0 and v[0] == "bridge-loss" and v[1].startswith("markers 2..3 missing"))
    rc, v = row("T6:A\nT6LIVE 1 1000\nT6LIVE 2 2000 end\nt6: deqp done: PSCI SYSTEM_RESET at 9 ms\n", "done", "2")
    check("row: markers end to end keep the row's own status", v == ["done", ""])
    rc, v = row("T6:A\nT6LIVE 1 1000\nT6LIVE 2 2000\n", "hang", "2")
    check("row: markers on time to the capture's end and no end line stay a hang (the link was alive)",
          v == ["hang", ""])
    rc, v = row("T6:A\n*** Booting Zephyr OS\n", "hang", "2")
    check("row: liveness on and no marker at all: bridge-loss, not hang", v[0] == "bridge-loss")
    rc, v = row("nothing of the image\n", "noboot", "2")
    check("row: liveness on, no marker, noboot: stays noboot", v == ["noboot", ""])
    rc, v = row("T6:A\n*** Booting Zephyr OS\n", "console-lost", None)
    check("row: liveness off and no bridge-loss line: the status is kept", v == ["console-lost", ""])

print("t6-console-liveness self-test: %s" % ("all passed" if not fails else "%d failed" % len(fails)))
sys.exit(1 if fails else 0)
PY

# ---- the runner: a two-row tree through t6-deqp-images.sh --run ----------
W=$(mktemp -d "${TMPDIR:-/tmp}/t6live.XXXXXX") || exit 1
trap 'rm -rf "$W"' EXIT
chk() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
printf '# image R1:\ndEQP-GLES2.R1.*\n# image R2:\ndEQP-GLES2.R2.*\n' > "$W/tree.txt"
for l in R1 R2; do
	mkdir -p "$W/img/$l/zephyr"
	echo "image $l" > "$W/img/$l/zephyr/zephyr.bin"
done
# the console: what the row named in $CUR prints (a new boot per row, its
# markers counted from 1); R2's link loses markers 5..8; end-<row> is the
# image's `end` marker and its reset line, once
cat > "$W/console.sh" <<'EOF'
i=0 last=
while :; do
	cur=$(cat "$CUR" 2>/dev/null)
	case $cur in
	R1 | R2)
		[ "$cur" = "$last" ] || i=0
		last=$cur i=$((i + 1))
		[ "$cur" = R2 ] && [ $i = 5 ] && i=9
		printf 'T6:A\r\nT6LIVE %d %d\r\ndeqp: Pass dEQP-GLES2.%s.x\r\n' $i $((i * 100)) "$cur" ;;
	end-*)
		[ "$cur" = "$last" ] || printf 'T6LIVE %d 0 end\r\ndeqp: done: 1 passed, 0 failed, 0 not supported, 0 warnings\r\nt6: deqp done: PSCI SYSTEM_RESET at 1234 ms (3 feeds)\r\n' $((i + 1))
		last=$cur ;;
	esac
	sleep 0.1
done
EOF
# `board.sh nanopc-t6 tree` cut down: per row a run directory, its uart.log
# read from the pty while the row runs, the board back in Armbian after it
cat > "$W/board.sh" <<'EOF'
#!/bin/bash
[ "$1" = --dry-run ] && { grep '^# image ' "$4" | sed 's/^# image \([^:]*\):.*/DRY row \1/'; exit 0; }
table=$3 out=$4
mkdir -p "$out"
awk -v dir="$TREE_IMAGE_DIR" '/^# image /{l=$3; sub(/:$/,"",l); next} /^#|^$/{next}
	{printf "%s\t%s/%s/zephyr/zephyr.bin\t-\t%s\n", l, dir, l, $0}' "$table" > "$out/tree.txt"
while IFS=$'\t' read -r lab img _ _; do
	echo "=== $lab ($(basename "$img")) $(date '+%F %T')"
	rd=$out/$(date +%Y%m%d-%H%M)-$lab-$(sha256sum "$img" | cut -c1-8)
	mkdir -p "$rd"
	cat "${BOARD_UART:-$T6_UART}" > "$rd/uart.log" &
	c=$!
	sleep 0.3
	echo "$lab" > "$CUR"
	sleep 2
	echo "end-$lab" > "$CUR"
	sleep 1
	kill $c
	wait $c 2> /dev/null
	echo back=1 > "$rd/meta.txt"
	echo "row done" > "$rd/INDEX.txt"
	echo "=== $lab rc=0 $(date '+%F %T')"
done < "$out/tree.txt"
EOF
unset T6_RECORDS T6_ROW_TIMEOUT T6_HAND T6_UNATTENDED T6_UART BOARD_UART T6_SCREEN BOARD_SCREEN T6_LIVE_LOG \
	RESOURCE_NANOPC_T6_SSH RESOURCE_NANOPC_T6_CONSOLE_HOST RESOURCE_NANOPC_T6_CONSOLE_PORT \
	RESOURCE_SERIAL_NANOPC_T6_HOST RESOURCE_SERIAL_NANOPC_T6_PORT T6_CONSOLE_LEASE MALI_SHADER_NIR
S=$here/t6-deqp-images.sh
export CUR=$W/cur T6_POLL_S=1 BOARD_HOST=selftest KEXEC_ZEPHYR=$W/k MMIO_RD=$W/m T6_BOARD_SH=$W/board.sh T6_LIVE_S=0.5
out=$(T6_CONSOLE_CMD="sh $W/console.sh" timeout -k 5 60 bash "$S" --run "$W/tree.txt" "$W/img" "$W/rec" 2>&1)
rc=$?
st=$(tail -n +2 "$W/rec/console-rows.tsv" 2> /dev/null | cut -f1,2 | paste -sd' ')
chk "runner: the clean row is done, the row with skipped markers bridge-loss (rc $rc; $st)" \
	'[ $rc = 0 ] && [ "$st" = "R1	done R2	bridge-loss" ]'
chk "runner: the bridge-loss row's exit line names the missing markers" \
	'grep -q "^R2	bridge-loss	.*markers 5\.\.8 missing" "$W/rec/console-rows.tsv"'
chk "runner: the console: line counts it as bridge-loss, not as a hang" \
	'grep -qF "hang 0, console-lost 0, noboot 0, not run 0, bridge-loss 1" <<<"$out"'
chk "runner: <out-dir>/liveness.log has a session observed and one bridge-loss" \
	'grep -q "	session	.* observed:" "$W/rec/liveness.log" && grep -q "	session	.* bridge-loss:" "$W/rec/liveness.log"'
out=$(T6_CONSOLE_CMD="sh $W/console.sh" timeout -k 5 60 bash "$S" --run --dry-run --rerun-lost-of "$W/rec" "$W/tree.txt" "$W/img" "$W/rec2" 2>&1)
chk "runner: --rerun-lost-of takes the bridge-loss row" 'grep -qF "only 1 row(s): R2" <<<"$out"'
out=$(T6_UART=/dev/null timeout -k 5 60 bash "$S" --run "$W/tree.txt" "$W/img" "$W/rec3" 2>&1)
rc=$?
chk "runner: T6_LIVE_S with the per-row T6_UART path is refused, exit 2 (rc $rc)" \
	'[ $rc = 2 ] && grep -qF "T6_LIVE_S needs the one console session" <<<"$out"'
if [ $fail = 0 ]; then echo "t6-console-liveness-selftest: all ok"; else echo "t6-console-liveness-selftest: FAILED"; fi
exit $fail
