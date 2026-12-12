#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, NanoPC-T6 (RK3588, Mali-G610): one image per
# "# image <LABEL>:" block of a table. The builder is
# tools/cts/deqp-tree-images.sh (its header says the arguments and the
# environment); this name gives it the board nanopc_t6.
#
#   tools/cts/t6-deqp-images.sh [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
#   tools/cts/t6-deqp-images.sh --run [--dry-run] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]
#   tools/cts/t6-deqp-images.sh --merge <out.tsv> <records-dir>...
#   tools/cts/t6-deqp-images.sh --help
#
# --run runs the built images on the board, unattended (the console from the
# environment: the farm's lease or T6_CONSOLE_CMD / T6_UART): its section
# below.
#
# --dry-run is the builder's: "<LABEL> <filter>" per selected row, no
# environment, nothing built (images-selftest.sh 7f compares these lines byte
# for byte, so it stays exactly that and checks no environment of its own).
#
#   tools/cts/t6-deqp-images.sh --plan <table> <img-dir> [LABEL...]
#
# --plan is the check before a rebuild on a machine of one's own (the images
# of a board session do not travel with the checkout). It builds nothing:
# first it checks that the environment names the build needs are set (names
# only, never values: ZEPHYR_WS, ZEPHYR_SDK_INSTALL_DIR and DEQP_WORK — the
# builder reads DEQP_WORK, not DEQP_STAGE1), that DEQP_MODULE answers gles2
# or gles3, and that every LABEL is a row of the table (no LABEL: all rows);
# then it prints, per row, the cmake and ninja commands and the output paths
# as the builder will run them, the rows resolved through the builder's own
# --dry-run. An unknown row, a missing variable, a bad DEQP_MODULE or an
# unreadable table: exit 2 with a message naming it. What a name cannot be
# checked against (a real stage 1 in DEQP_WORK, the west workspace in
# ZEPHYR_WS, driver/src/fw/mali_csffw_blob.h) is refused at build time, as
# before. Self-test without toolchain or board: tools/cts/t6-deqp-images-selftest.sh.
#
# The exit status of a build is the builder's: 0 every selected image built,
# 1 an image was not built (the builder names it; --keep-going goes on past
# it, the builder's header), 2 refused before the first image. A build that
# was not refused (exit 0 or 1; a refused one keeps its code and leaves
# nothing) additionally leaves two files at the top of <img-dir>, for
# driver/tools/uboot-t6/preflight.sh:
#
#   SHA256SUMS  sha256sum format, "<sum>  <LABEL>/zephyr/zephyr.bin" per label
#               of this call whose <LABEL>.built says rc=0 and whose image is
#               not empty. A selected row that failed or came out empty is
#               named on stderr and left out (preflight names it too). The
#               file is merged: a later selective build into the same
#               directory replaces only the lines of the labels it
#               selected and keeps the others.
#   COMMIT      the full hash of this checkout's HEAD, the commit built from.
#               A directory whose COMMIT holds another commit than this
#               checkout's HEAD is refused before building, exit 2 ("use a
#               fresh directory"): images of two commits never mix.
#               No git HEAD (a scratch copy of the scripts, as
#               images-selftest.sh runs them): a warning on stderr, no file,
#               the build's own exit code stands; preflight names it.
#
# --plan also says what a build would write (the SHA256SUMS lines it would
# keep and replace, the COMMIT check). --dry-run stays the builder's bytes.
# --plan and --dry-run write nothing: the dry run stays the builder's output
# byte for byte (images-selftest.sh 7f compares it), so it prints no news of
# what a build "would" write. T6_DEQP_BUILDER replaces the builder script;
# the self-test uses that seam.
HERE=$(cd "$(dirname "$0")" && pwd)
BUILDER=${T6_DEQP_BUILDER:-$HERE/deqp-tree-images.sh}
# --run: T6_HAND's value in an unattended run (what each row's record.txt says is
# at the power switch)
T6_NOBODY="nobody (T6_UNATTENDED=1: an unattended run; a row that does not come back is recorded incomplete, t6-deqp-images.sh INCOMPLETE.txt)"
# ---- --run: the whole tree on the board -------------------------------------
#
#   tools/cts/t6-deqp-images.sh --run [--dry-run] <table> <img-dir> [<out-dir>]
#
# --run runs the images of <img-dir> (built by this script from <table>) on
# the NanoPC-T6, one jump per row, through `tools/board.sh nanopc-t6 tree`
# (TREE_IMAGE_DIR=<img-dir>; each row's jump is driver/tools/kexec-zephyr/
# nanopc-t6.sh --go), unattended: nobody watches the console or steps it.
# <out-dir> is the tree's record directory, default $T6_RECORDS, else
# records/nanopc-t6 of this checkout (gitignored); each row's run directory
# in it is <YYYYMMDD-HHMM>-<label>-<sha8> (sha8: the image's sha256). Any
# other directory must lie outside every checkout, or be one git ignores (the
# record holds the board's dmesg and console bytes, which are never
# committed). It is resumable: a row whose run directory has an INDEX.txt is
# skipped, so the same command after a stop goes on from the first row not
# yet run. --dry-run passes board.sh's --dry-run (nothing touches the board;
# no console command is started). Everything comes from the environment, by
# name; no value of a variable below is printed or written:
#
#   The board: BOARD_HOST (user@host, root), else RESOURCE_NANOPC_T6_SSH, the
#   lease of target:nanopc-t6.
#
#   The console (the debug UART, 1500000 8N1, read only), the first set of:
#     T6_CONSOLE_CMD  a shell command whose stdout is the console's bytes
#                     (whatever the farm provides; write it with the lease's
#                     variable names, the shell expands them). It runs once
#                     for the whole tree under tools/cts/t6-console-pty.py,
#                     which gives the runner a pty as its T6_UART, never
#                     writes to the console, drops the bytes nobody reads
#                     and starts the command again when it ends.
#     T6_UART, BOARD_UART  a local tty, or rfc2217://<host>:<port> of the
#                     network serial adapter (nanopc-t6.sh opens it per row
#                     with t6-uart-rfc2217.py and sets 1500000 8N1).
#     the lease of target:nanopc-t6-console (resource serial-nanopc-t6):
#                     <P>_HOST and <P>_PORT for P = $T6_CONSOLE_LEASE (a
#                     prefix, if set), RESOURCE_NANOPC_T6_CONSOLE,
#                     RESOURCE_SERIAL_NANOPC_T6, taken as
#                     rfc2217://<host>:<port> and opened once for the whole
#                     tree (t6-uart-rfc2217.py inside t6-console-pty.py, as a
#                     T6_CONSOLE_CMD; never once per row). The adapter takes one client:
#                     while another one (the farm's own serial console server
#                     of the lease, a second run) holds it, each row is
#                     refused with "busy" before anything is copied; the stop
#                     says so (below).
#   Without any of them, BOARD_SCREEN or T6_SCREEN (with T6_CRASH=1) is the
#   only path out of the board; with neither, exit 2.
#
#   Nobody is at the power switch (the board has no remote power control):
#   this script gives nanopc-t6.sh --go T6_HAND="nobody (T6_UNATTENDED=1:
#   ...)" and T6_UNATTENDED=1, so each row's record.txt says nobody is there;
#   a row whose board does not come back into Armbian ends as a hang or reset
#   (rc 5), board.sh stops the tree at that row (never keep booting), and this
#   script stops cleanly and records the row incomplete. --unattended and
#   T6_UNATTENDED=1 are accepted and change nothing (the default).
#   Legacy, attended: T6_HAND=<name> (the person who cuts the power when a row
#   hangs) is passed on as before; T6_UNATTENDED=0 without T6_HAND: exit 2.
#
#   The row timeout: T6_ROW_TIMEOUT seconds (default 1800; the runner's own
#   bound is the image's lifetime, 600 s for the dEQP images, + WDT0's period
#   + 180 s, plus its checks) from a row's "=== <label> (" line of board.sh
#   to its "=== <label> rc=" line. A row still running then is stopped:
#   board.sh and the runner get SIGTERM (their EXIT traps release the board
#   lock and the lease), the row's console so far is kept, the row gets
#   meta.txt rc_cycle=5, row_timeout=<s> and an INDEX.txt that says so, and
#   the tree stops as for a hang (rc 5). T6_POLL_S (default 5) is how often
#   the row's state is looked at.
#
# The console of each row: board.sh keeps it as <run-dir>/uart.log and
# console.txt (a row stopped by the timeout: console.txt from the runner's
# live uart.log). After every row tools/cts/t6-console-row.py reads it and
# writes <run-dir>/console-row.txt, the header and one line
# "<label> <status> <seconds> <P/F/NS/W> <exit line>"; status is done (the
# run reached its own PSCI reset), reset (a WDT0 feed stop, a fatal error or
# the board starting again before the end), hang (started, neither by the end
# of the capture or the row timeout) or noboot (no line of the image). At the
# end <out-dir>/console-rows.tsv holds one such line per row of the table
# that has a run directory (its newest), and one line is printed:
# "t6-deqp-images: --run: console: N of M rows: done D, reset R, hang H,
# noboot B, not run L".
#
# When the tree stops before its end (board.sh's exit not 0: a row that hung
# or reset, rc 5; a row timeout, rc 5; a refusal, rc 3, e.g. a busy console
# or a board that does not answer; anything else), <out-dir>/INCOMPLETE.txt
# says at which row and why, lists the rows incomplete (run, not back: their
# run directories), the rows left (no finished run) and the command that
# resumes; the same lines go to stdout, and the exit code is board.sh's (5
# for a row timeout). A row recorded incomplete is skipped by the resume (it
# has its INDEX.txt): to run it again, move its run directory out of
# <out-dir> first. A tree that ends with no incomplete row removes
# INCOMPLETE.txt and prints "the tree is complete". Every board.sh output
# line is also kept in <out-dir>/run-<date>.log. T6_BOARD_SH replaces
# tools/board.sh (the self-tests, tools/cts/t6-deqp-run-selftest.sh and
# t6-console-row-selftest.sh, use that seam with a fake console).
#
# A row whose console went silent (the adapter's link, #11686): when the
# board came back into Armbian after the row (meta.txt back=1, or record.txt's
# "back in Armbian" line, and no rc_cycle=5) but the capture holds no end
# marker, the row's status in console-row.txt and console-rows.tsv is
# console-lost, not hang or noboot (a reset line in the capture stays reset).
# It counts as neither pass nor fail: the console: line has its own count,
# "... done D, reset R, hang H, console-lost X, noboot B, not run L".
#
# Rerunning only some rows (the same command otherwise, same dry-run
# behaviour; use a new <out-dir>, a row with an INDEX.txt there is skipped):
#   --rows FILE            the rows named in FILE: one label per line, the
#                          first field of a line (a console-rows.tsv works);
#                          blank lines, # lines and the header 'label' are
#                          ignored. A label that is not a row of the table: exit 2.
#   --rerun-lost-of DIR    the rows with status console-lost in DIR/console-rows.tsv
#                          (an earlier records directory); none: exit 2.
# The table is cut to those rows (its "# image" blocks, in the table's order);
# board.sh's tree.txt and the console: count then cover only them.
#
# Merging a rerun into the earlier run's per-case results:
#   tools/cts/t6-deqp-images.sh --merge <out.tsv> <earlier-records-dir> <rerun-dir>...
# writes <out.tsv> (case, status, row, capture, verdict): per row the
# cleanest capture of any directory (done, reset, hang, console-lost, noboot;
# then more result lines, then the later directory) and, per case, the status
# of the cleanest capture that has a result line for it; the rule board-rerun-2
# used by hand. t6-console-row.py --merge does it; its header says the details.
# t6_board_helpers REPO: no host cross gcc: copy driver/tools/kexec-zephyr's
# kexec_zephyr.c and mmio_rd.c to the board, build them there with its gcc
# (same flags as nanopc-t6.sh's build_tool), copy the binaries back and export
# KEXEC_ZEPHYR / MMIO_RD for each helper not already set. The sources are
# only read.
t6_board_helpers() {
	local repo=$1 d bd t o=(${BOARD_SSH_OPTS:-}) ret=0
	d=$(mktemp -d "${TMPDIR:-/var/tmp}/t6-helpers.XXXXXX") || return 1
	bd=$(ssh "${o[@]}" -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" 'mktemp -d /tmp/t6-helpers.XXXXXX' </dev/null) || return 1
	for t in kexec_zephyr mmio_rd; do
		scp -q "${o[@]}" -o BatchMode=yes "$repo/driver/tools/kexec-zephyr/$t.c" "$BOARD_HOST:$bd/$t.c" || ret=1
		ssh "${o[@]}" -o BatchMode=yes "$BOARD_HOST" "cd $bd && gcc -O2 -static -nostdlib -ffreestanding -fno-stack-protector -o $t $t.c" </dev/null || ret=1
		scp -q "${o[@]}" -o BatchMode=yes "$BOARD_HOST:$bd/$t" "$d/$t" || ret=1
	done
	ssh "${o[@]}" -o BatchMode=yes "$BOARD_HOST" "rm -rf $bd" </dev/null || true
	[ $ret = 0 ] || return 1
	[ -n "${KEXEC_ZEPHYR:-}" ] || export KEXEC_ZEPHYR=$d/kexec_zephyr
	[ -n "${MMIO_RD:-}" ] || export MMIO_RD=$d/mmio_rd
	echo "t6-deqp-images: --run: helpers: built on the board with its gcc (no host cross gcc)"
}

t6_run() {
	local unatt=${T6_UNATTENDED:-} dry=() a pos=() table img out repo src p h q log rc attended=0
	local rowsf= lostof= want=() prev=
	for a in "$@"; do
		case "$prev" in
		--rows) rowsf=$a; prev=; continue ;;
		--rerun-lost-of) lostof=$a; prev=; continue ;;
		esac
		case "$a" in
		--unattended) unatt=1 ;;
		--dry-run) dry=(--dry-run) ;;
		--rows | --rerun-lost-of) prev=$a ;;
		-*) echo "t6-deqp-images: --run: unknown option $a" >&2; return 2 ;;
		*) pos+=("$a") ;;
		esac
	done
	rdie() { echo "t6-deqp-images: --run: $*" >&2; exit 2; }
	[ -z "$prev" ] || rdie "$prev needs an argument"
	[ -z "$rowsf" ] || [ -z "$lostof" ] || rdie "--rows and --rerun-lost-of are two ways to name the rows: give one"
	repo=$(cd "$HERE/../.." && pwd)
	[ ${#pos[@]} = 2 ] && pos+=("${T6_RECORDS:-$repo/records/nanopc-t6}")
	[ ${#pos[@]} = 3 ] || rdie "usage: $0 --run [--dry-run] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]"
	table=${pos[0]} img=${pos[1]} out=${pos[2]}
	local orig_table=$table
	[ -f "$table" ] || rdie "no table $table"
	[ -d "$img" ] || rdie "no image directory $img (build it first: $0 $table $img)"
	# only some rows: the table is cut to them
	if [ -n "$rowsf" ]; then
		[ -f "$rowsf" ] || rdie "no row list $rowsf"
		mapfile -t want < <(sed -e 's/\r$//' "$rowsf" | awk 'NF && $1 !~ /^#/ && $1 != "label" {print $1}')
	elif [ -n "$lostof" ]; then
		[ -f "$lostof/console-rows.tsv" ] || rdie "no $lostof/console-rows.tsv (the earlier run's verdicts)"
		mapfile -t want < <(awk -F'\t' 'NR > 1 && $2 == "console-lost" {print $1}' "$lostof/console-rows.tsv")
		[ ${#want[@]} != 0 ] || rdie "$lostof/console-rows.tsv has no console-lost row: nothing to rerun"
	fi
	if [ -n "$rowsf$lostof" ]; then
		[ ${#want[@]} != 0 ] || rdie "no row named in $rowsf"
		for a in "${want[@]}"; do
			grep -qxF "# image $a:" <(sed -e 's/^\(# image [^:]*:\).*/\1/' "$table") || rdie "row $a is not a row of $table"
		done
		T6_CUT=$(mktemp "${TMPDIR:-/tmp}/t6rows.XXXXXX") || rdie "cannot make a temporary table"
		awk -v rows="${want[*]}" 'BEGIN { n = split(rows, a, " "); for (i = 1; i <= n; i++) w[a[i]] = 1 }
			/^# image / { l = $3; sub(/:$/, "", l); on = (l in w) }
			on { print }' "$table" > "$T6_CUT"
		trap 'rm -f "$T6_CUT"' EXIT
		table=$T6_CUT
		echo "t6-deqp-images: --run: only ${#want[@]} row(s): ${want[*]}"
	fi
	case "$unatt" in '' | 1) ;; 0) ;; *) rdie "T6_UNATTENDED='$unatt': 1 (the default) or 0 (attended, with T6_HAND)" ;; esac
	local tmo=${T6_ROW_TIMEOUT:-1800} poll=${T6_POLL_S:-5}
	[[ $tmo =~ ^[1-9][0-9]*$ ]] || rdie "T6_ROW_TIMEOUT='$tmo': whole seconds above 0"
	[[ $poll =~ ^[1-9][0-9]*$ ]] || rdie "T6_POLL_S='$poll': whole seconds above 0"
	# the record directory: outside any checkout, or ignored by it (records/)
	p=$out
	while [ ! -d "$p" ]; do p=$(dirname "$p"); done
	if [ "$(git -C "$p" rev-parse --is-inside-work-tree 2>/dev/null)" = true ] &&
		! git -C "$p" check-ignore -q -- "$(realpath -m "$out")" 2>/dev/null; then
		rdie "$out is inside a git checkout and not ignored by it: the record holds the board's dmesg and console bytes, which are never committed; use records/nanopc-t6 (the default) or a directory outside it"
	fi
	# the hand: nobody, unless T6_HAND names someone (legacy, attended)
	if [ -n "${T6_HAND:-}" ] && [ "$T6_HAND" != "$T6_NOBODY" ]; then
		attended=1
		echo "t6-deqp-images: --run: attended (legacy): T6_HAND is set (a hang waits for that person)"
		unset T6_UNATTENDED
	elif [ "$unatt" = 0 ]; then
		rdie "T6_UNATTENDED=0 asks for an attended run: set T6_HAND=<name> too, or unset T6_UNATTENDED (unattended, the default)"
	else
		# nanopc-t6.sh --go wants a name at the switch and writes it into each
		# row's record: in an unattended run that name says nobody is there
		export T6_UNATTENDED=1 T6_HAND=$T6_NOBODY
		echo "t6-deqp-images: --run: unattended: nobody at the power switch; a row that hangs, resets or runs past T6_ROW_TIMEOUT ($tmo s) is recorded incomplete and the tree stops there"
	fi
	# the board
	if [ -z "${BOARD_HOST:-}" ] && [ -n "${RESOURCE_NANOPC_T6_SSH:-}" ]; then
		export BOARD_HOST=$RESOURCE_NANOPC_T6_SSH
		echo "t6-deqp-images: --run: board: RESOURCE_NANOPC_T6_SSH (the lease; value not shown)"
	fi
	[ -n "${BOARD_HOST:-}" ] || rdie "no board: set BOARD_HOST, or lease target:nanopc-t6 (RESOURCE_NANOPC_T6_SSH)"
	# the console
	local bridge=()
	if [ -n "${T6_CONSOLE_CMD:-}" ]; then
		[ -z "${T6_UART:-}${BOARD_UART:-}" ] || rdie "T6_CONSOLE_CMD and T6_UART/BOARD_UART are both set: set one console"
		bridge=(python3 -I "$HERE/t6-console-pty.py" run --)
		src="T6_CONSOLE_CMD (one session for the tree, through t6-console-pty.py)"
	elif [ -n "${T6_UART:-}${BOARD_UART:-}" ]; then
		export BOARD_UART=${BOARD_UART:-$T6_UART}
		case "$BOARD_UART" in
		rfc2217://*) src="$([ -n "${T6_UART:-}" ] && echo T6_UART || echo BOARD_UART): an RFC 2217 adapter (opened per row by t6-uart-rfc2217.py)" ;;
		*) src="$([ -n "${T6_UART:-}" ] && echo T6_UART || echo BOARD_UART): a local tty" ;;
		esac
	else
		for p in ${T6_CONSOLE_LEASE:-} RESOURCE_NANOPC_T6_CONSOLE RESOURCE_SERIAL_NANOPC_T6; do
			h=${p}_HOST q=${p}_PORT
			if [ -n "${!h:-}" ] && [ -n "${!q:-}" ]; then
				# one session for the whole tree (#11686): the adapter is opened
				# once, by t6-uart-rfc2217.py (line set, a silent link detected
				# and reopened), its pty read by cat; t6-console-pty.py gives
				# the runner a pty of that stream, as for T6_CONSOLE_CMD. The
				# values stay in the environment: the shell expands them.
				export T6_CONSOLE_CMD='T6_UART=rfc2217://$'"${h}"':$'"${q}"' exec python3 -I "'"$repo"'/driver/tools/kexec-zephyr/t6-uart-rfc2217.py" run -- sh -c '"'"'exec cat "$T6_UART"'"'"
				bridge=(python3 -I "$HERE/t6-console-pty.py" run --)
				src="the lease, ${p}_HOST and ${p}_PORT: an RFC 2217 adapter (one session for the tree, t6-uart-rfc2217.py under t6-console-pty.py)"
				break
			fi
		done
	fi
	if [ -n "${src:-}" ]; then
		echo "t6-deqp-images: --run: console: $src; values not shown"
	elif [ -n "${BOARD_SCREEN:-}${T6_SCREEN:-}" ]; then
		echo "t6-deqp-images: --run: console: none; the screen only (BOARD_SCREEN/T6_SCREEN, needs T6_CRASH=1)"
	else
		rdie "no console: set T6_CONSOLE_CMD, T6_UART or BOARD_UART, or lease target:nanopc-t6-console (RESOURCE_NANOPC_T6_CONSOLE_HOST/_PORT); or BOARD_SCREEN for the screen only"
	fi
	# the two aarch64 helpers nanopc-t6.sh needs (KEXEC_ZEPHYR, MMIO_RD): from the
	# environment, else from a host cross gcc (CROSS_GCC, default
	# aarch64-linux-gnu-gcc, built by nanopc-t6.sh itself), else built on the
	# board with the board's own gcc (the sources are copied over ssh)
	if [ -z "${KEXEC_ZEPHYR:-}" ] || [ -z "${MMIO_RD:-}" ]; then
		if command -v "${CROSS_GCC:-aarch64-linux-gnu-gcc}" >/dev/null 2>&1; then
			echo "t6-deqp-images: --run: helpers: host cross gcc ${CROSS_GCC:-aarch64-linux-gnu-gcc}"
		elif [ ${#dry[@]} = 1 ]; then
			echo "t6-deqp-images: --run: helpers: no host cross gcc: dry run: kexec_zephyr and mmio_rd would be built on the board with its gcc"
		else
			t6_board_helpers "$repo" || rdie "no host cross gcc (CROSS_GCC) and the on-board build of kexec_zephyr/mmio_rd failed"
		fi
	fi
	local bsh=${T6_BOARD_SH:-$repo/tools/board.sh}
	local resume="$0 --run${rowsf:+ --rows $rowsf}${lostof:+ --rerun-lost-of $lostof} ${orig_table:-$table} $img $out"
	[ "$attended" = 1 ] && resume="T6_HAND=<name> $resume"
	if [ ${#dry[@]} = 1 ]; then
		# the dry run starts no console command (it would take the adapter's
		# client slot): board.sh is given the pty's place by name
		echo "t6-deqp-images: --run: dry run: TREE_IMAGE_DIR=$img${bridge[*]:+ ${bridge[*]}} bash $bsh --dry-run nanopc-t6 tree $table $out"
		if [ ${#bridge[@]} != 0 ]; then
			echo "t6-deqp-images: --run: dry run: the console command is not started; BOARD_UART stands for the pty t6-console-pty.py would give"
			TREE_IMAGE_DIR=$img BOARD_UART="<t6-console-pty.py's pty>" T6_UART_VIA=T6_CONSOLE_CMD bash "$bsh" --dry-run nanopc-t6 tree "$table" "$out"
		else
			TREE_IMAGE_DIR=$img bash "$bsh" --dry-run nanopc-t6 tree "$table" "$out"
		fi
		return $?
	fi
	mkdir -p "$out" || rdie "cannot create $out"
	log=$out/run-$(date +%Y%m%d-%H%M%S).log
	: > "$log" || rdie "cannot write $log"
	echo "t6-deqp-images: --run: tree of $table, images $img, record $out (board.sh's lines also in $log), row timeout $tmo s"
	# board.sh in its own session (setsid): a row timeout stops it and the
	# runner below it, and nothing else; its lines go to the log and, through
	# t6_follow, to stdout. The follower is told to stop only once board.sh
	# has ended, so its last copy holds every line board.sh wrote
	TREE_IMAGE_DIR=$img setsid "${bridge[@]}" bash "$bsh" nanopc-t6 tree "$table" "$out" < /dev/null >> "$log" 2>&1 &
	local bpid=$! fpid
	t6_follow "$log" "$log.end" &
	fpid=$!
	T6_TIMED_OUT=
	t6_watch "$bpid" "$out" "$log" "$tmo" "$poll"
	wait "$bpid"
	rc=$?
	: > "$log.end"
	wait "$fpid"
	rm -f "$log.end"
	if [ -n "$T6_TIMED_OUT" ]; then
		echo "=== ${T6_TIMED_OUT%% *} rc=5 $(date '+%F %T') (row timeout: stopped by t6-deqp-images.sh after ${T6_TIMED_OUT#* } s)" | tee -a "$log"
		rc=5
	fi
	t6_console_rows "$out"
	t6_stop_report "$rc" "$out" "$log" "$resume"
	return "$rc"
}

# t6_follow LOG END: copy LOG to stdout as it grows (every second) until the
# file END exists, then copy the rest and return. END is made after board.sh
# has ended, and is looked for before each copy, so the copy that follows its
# sight takes every byte board.sh wrote. `tail -f --pid` left that to tail's
# own exit: a tail that ends early (an error, a signal) drops the last lines
# with nothing said.
t6_follow() {
	local log=$1 end=$2 off=0 size last=
	while :; do
		[ -e "$end" ] && last=1
		size=$(stat -c %s "$log" 2>/dev/null) || size=$off
		if [ "$size" -gt "$off" ]; then
			dd if="$log" iflag=skip_bytes,count_bytes skip="$off" count=$((size - off)) status=none
			off=$size
		fi
		[ -z "$last" ] || return 0
		sleep 1
	done
}

# t6_row_dir OUT LABEL: the newest run directory of LABEL in OUT, if any
t6_row_dir() {
	local d
	while IFS= read -r d; do
		d=${d%/}
		[[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-(.+)-[0-9a-f]{8}(\..*)?$ ]] && [ "${BASH_REMATCH[1]}" = "$2" ] && { echo "$d"; return 0; }
	done < <(ls -1dt "$1"/*/ 2>/dev/null)
	return 1
}

# t6_row_console RUNDIR: the row's console file (console.txt, uart.log, or
# the runner's live <date>-t6/uart.log while the row runs)
t6_row_console() {
	local f
	for f in "$1/console.txt" "$1/uart.log" "$1"/*-t6/uart.log; do
		[ -f "$f" ] && { echo "$f"; return 0; }
	done
	return 1
}

# t6_row_back RUNDIR: 0 when the board came back into Armbian after the row
# (meta.txt back=1 or record.txt's "back in Armbian" line) and the row was not
# stopped as a hang (rc_cycle=5)
t6_row_back() {
	[ "$(sed -n 's/^rc_cycle=//p' "$1/meta.txt" 2>/dev/null | tail -1)" = 5 ] && return 1
	grep -qx 'back=1' "$1/meta.txt" 2>/dev/null ||
		grep -qE 'back in Armbian [0-9]+ s after the jump' "$1/record.txt" 2>/dev/null
}

# t6_row_classify RUNDIR LABEL [ELAPSED TIMEOUT]: write RUNDIR/console-row.txt
t6_row_classify() {
	local rd=$1 lab=$2 c tmp back=
	t6_row_back "$rd" && back=--back
	tmp=$(mktemp "$rd/.console-row.XXXXXX") || return 1
	python3 -I "$HERE/t6-console-row.py" --header > "$tmp"
	if c=$(t6_row_console "$rd"); then
		python3 -I "$HERE/t6-console-row.py" --label "$lab" ${back:+$back} ${3:+--elapsed "$3" --timeout "$4"} "$c" >> "$tmp"
	elif [ -n "$back" ]; then
		printf '%s\tconsole-lost\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	else
		printf '%s\tnoboot\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	fi
	mv "$tmp" "$rd/console-row.txt"
}

# t6_watch PID OUT LOG TIMEOUT POLL: while board.sh (PID) runs, classify each
# row that ends and stop a row that runs TIMEOUT s; sets T6_TIMED_OUT="<label> <s>"
t6_watch() {
	local pid=$1 out=$2 log=$3 tmo=$4 poll=$5 cur= t0=0 line lab el rd c n=0 seen=0
	while kill -0 "$pid" 2>/dev/null; do
		sleep "$poll"
		# the rows that ended since the last look: their console's verdict
		n=$(grep -acE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log")
		if [ "$n" -gt "$seen" ]; then
			grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | sed -n "$((seen + 1)),\$p" | while read -r _ lab _; do
				rd=$(t6_row_dir "$out" "$lab") && t6_row_classify "$rd" "$lab"
			done
			seen=$n
		fi
		line=$(grep -aE '^=== [A-Za-z0-9_-]+ (\(|rc=)' "$log" | tail -1)
		if [[ $line =~ ^===\ ([A-Za-z0-9_-]+)\ \( ]]; then
			lab=${BASH_REMATCH[1]}
			[ "$lab" = "$cur" ] || { cur=$lab; t0=$(date +%s); }
			el=$(($(date +%s) - t0))
			[ "$el" -ge "$tmo" ] || continue
			# the row's time is up: stop board.sh and the runner (their session)
			T6_TIMED_OUT="$lab $el"
			kill -TERM -- "-$pid" 2>/dev/null
			for c in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
			kill -KILL -- "-$pid" 2>/dev/null
			if rd=$(t6_row_dir "$out" "$lab"); then
				c=$(t6_row_console "$rd") && [ "$c" != "$rd/console.txt" ] && cp "$c" "$rd/console.txt"
				t6_row_classify "$rd" "$lab" "$el" "$tmo"
				printf 'rc_cycle=5\nrow_timeout=%s\n' "$el" >> "$rd/meta.txt"
				[ -f "$rd/INDEX.txt" ] || printf 'row timeout: %s ran %s s (T6_ROW_TIMEOUT %s s) without its "=== %s rc=" line; board.sh and the runner were stopped by t6-deqp-images.sh --run; console: console.txt, verdict: console-row.txt\n' \
					"$lab" "$el" "$tmo" "$lab" > "$rd/INDEX.txt"
			fi
			return 1
		else
			cur=
		fi
	done
	# the last rows' lines may have come after the last look
	grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | sed -n "$((seen + 1)),\$p" | while read -r _ lab _; do
		rd=$(t6_row_dir "$out" "$lab") && t6_row_classify "$rd" "$lab"
	done
	return 0
}

# t6_console_rows OUT: OUT/console-rows.tsv (one line per row of tree.txt
# with a run directory) and the one-line count
t6_console_rows() {
	local out=$1 lab _i _s _f rd n=0 m=0 nd=0 nr=0 nh=0 nb=0 nl=0 nc=0 st
	[ -f "$out/tree.txt" ] || return 0
	python3 -I "$HERE/t6-console-row.py" --header > "$out/console-rows.tsv"
	while IFS=$'\t' read -r lab _i _s _f; do
		m=$((m + 1))
		if ! rd=$(t6_row_dir "$out" "$lab"); then nl=$((nl + 1)); continue; fi
		[ -f "$rd/console-row.txt" ] || t6_row_classify "$rd" "$lab"
		sed -n 2p "$rd/console-row.txt" >> "$out/console-rows.tsv"
		st=$(sed -n 2p "$rd/console-row.txt" | cut -f2)
		n=$((n + 1))
		case "$st" in
		done) nd=$((nd + 1)) ;;
		reset) nr=$((nr + 1)) ;;
		noboot) nb=$((nb + 1)) ;;
		console-lost) nc=$((nc + 1)) ;;
		*) nh=$((nh + 1)) ;;
		esac
	done < "$out/tree.txt"
	echo "t6-deqp-images: --run: console: $n of $m rows: done $nd, reset $nr, hang $nh, console-lost $nc, noboot $nb, not run $nl ($out/console-rows.tsv)"
}

# t6_row_state OUT LABEL IMAGE: done | incomplete <dir> | left
t6_row_state() {
	local out=$1 lab=$2 im=$3 sha8='[0-9a-f]{8}' d st=left
	[ -f "$im" ] && sha8=$(sha256sum "$im" | cut -c1-8)
	for d in "$out"/*/; do
		d=${d%/}
		[[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-(.+)-($sha8)$ ]] && [ "${BASH_REMATCH[1]}" = "$lab" ] || continue
		[ -f "$d/INDEX.txt" ] || continue
		if [ "$(sed -n 's/^rc_cycle=//p' "$d/meta.txt" 2>/dev/null | tail -1)" = 5 ]; then
			st="incomplete $d"
		else
			echo done
			return
		fi
	done
	echo "$st"
}

# t6_stop_report RC OUT LOG RESUME: INCOMPLETE.txt and the stop's lines
t6_stop_report() {
	local rc=$1 out=$2 log=$3 resume=$4 lab im _s _f st left=() inc=() last why d busy
	[ -f "$out/tree.txt" ] || { echo "t6-deqp-images: --run: board.sh stopped (rc $rc) before it wrote $out/tree.txt: nothing ran (its lines: $log)"; return; }
	while IFS=$'\t' read -r lab im _s _f; do
		st=$(t6_row_state "$out" "$lab" "$im")
		case "$st" in
		done) ;;
		incomplete*) inc+=("$lab ${st#incomplete }") ;;
		*) left+=("$lab") ;;
		esac
	done < "$out/tree.txt"
	if [ "$rc" = 0 ] && [ ${#inc[@]} = 0 ]; then
		rm -f "$out/INCOMPLETE.txt"
		echo "t6-deqp-images: --run: the tree is complete: every row of $out/tree.txt has its record"
		return
	fi
	last=$(grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | tail -1 | awk '{print $2, $3}')
	case "$rc" in
	0) why="the tree ended (tally run), with rows recorded incomplete" ;;
	5)
		if [ -n "${T6_TIMED_OUT:-}" ]; then
			why="row timeout: ${T6_TIMED_OUT%% *} ran ${T6_TIMED_OUT#* } s without its end (T6_ROW_TIMEOUT); board.sh and the runner were stopped, the row's console so far is its console.txt; unattended: nobody at the power switch, so check the board answers (ssh) before resuming"
		else
			why="hang or reset: the board did not come back into Armbian after the jump; $([ "${T6_UNATTENDED:-}" = 1 ] && echo "unattended: nobody at the power switch, so the board may stay where the image left it until its power is cut; check it answers (ssh) before resuming" || echo "T6_HAND is to power-cycle it")"
		fi
		;;
	3)
		why="a row was refused before its jump (nothing copied or changed on the board for it)"
		d=$(ls -1dt "$out"/*/ 2>/dev/null | head -1)
		busy=$(grep -ahiE 'busy|another client' "${d%/}/kexec.log" "$log" 2>/dev/null | head -1)
		if [ -n "$busy" ]; then
			why+="; the console is busy: the adapter's one client slot is held (by the farm's serial console server of the lease, or another run); free it, or give the console another way (T6_CONSOLE_CMD), then resume"
		elif grep -aqiE 'does not answer|ssh:|Connection (timed out|refused)|No route to host' "${d%/}/kexec.log" "$log" 2>/dev/null; then
			why+="; the board does not answer (ssh): check it is up before resuming"
		else
			why+="; see ${d%/}/kexec.log and ${d%/}/meta.txt"
		fi
		;;
	*) why="board.sh ended with rc $rc (see $log)" ;;
	esac
	{
		echo "t6-deqp-images --run: INCOMPLETE $(date '+%F %T')"
		echo "stopped: rc $rc${last:+ at ${last% *} (${last#* })}: $why"
		echo "incomplete (run, the board not back: recorded, skipped by a resume; move the directory out of $out to run the row again): ${#inc[@]}"
		for st in ${inc[@]+"${inc[@]}"}; do echo "  ${st%% *} ${st#* }"; done
		echo "left (no finished run): ${#left[@]}${left[*]:+: ${left[*]}}"
		echo "resume: $resume"
		echo "  (the same environment by name: BOARD_HOST or the lease, the console$([ "${T6_UNATTENDED:-}" = 1 ] || echo ", T6_HAND"))"
	} > "$out/INCOMPLETE.txt"
	sed 's/^/t6-deqp-images: --run: /' "$out/INCOMPLETE.txt"
}

if [ "${1:-}" = --help ] || [ "${1:-}" = -h ]; then
	sed -n '/^# Stage 2 of dEQP/,/^HERE=/p' "$0" | sed '$d; s/^# \{0,1\}//'
	sed -n '/^# ---- --run:/,/^t6_run()/p' "$0" | sed '1d; $d; s/^# \{0,1\}//'
	exit 0
fi
if [ "${1:-}" = --run ]; then
	shift
	t6_run "$@"
	exit $?
fi
if [ "${1:-}" = --merge ]; then
	shift
	[ $# -ge 2 ] || { echo "usage: $0 --merge <out.tsv> <earlier-records-dir> [<rerun-dir>...]" >&2; exit 2; }
	exec python3 -I "$HERE/t6-console-row.py" --merge "$@"
fi
if [ "${1:-}" = --dry-run ] || { [ "${1:-}" = --keep-going ] && [ "${2:-}" = --dry-run ]; }; then
	exec "$BUILDER" nanopc_t6 "$@"
fi
if [ "${1:-}" != --plan ]; then
	# images of two commits never mix: an <img-dir> whose COMMIT names
	# another commit than this checkout's HEAD is refused before building.
	OPTS=()
	while [ "${1:-}" = --keep-going ]; do OPTS+=("$1"); shift; done
	HEADSHA=$(git -C "$HERE/../.." rev-parse HEAD 2>/dev/null)
	if [ $# -ge 2 ] && [ -n "$HEADSHA" ] && [ -s "$2/COMMIT" ] &&
		[ "$(head -n1 "$2/COMMIT")" != "$HEADSHA" ]; then
		echo "t6-deqp-images: $2/COMMIT is $(head -n1 "$2/COMMIT" | cut -c1-8), this checkout is ${HEADSHA:0:8}: use a fresh directory, images of two commits must not mix" >&2
		exit 2
	fi
	"$BUILDER" nanopc_t6 "${OPTS[@]+"${OPTS[@]}"}" "$@"
	brc=$?
	# 0: every image built; 1: an image was not built (the builder named
	# it), the two files still list the images that were; any other code:
	# refused before building, the code stands and nothing is written.
	case $brc in 0 | 1) ;; *) exit $brc ;; esac
	# resolve this call's labels through the builder's own --dry-run, one
	# resolver as for --plan, and write the two files; the exit status
	# stays the builder's.
	[ $# -ge 2 ] || exit $brc
	TABLE=$1 OUT=$2
	shift 2
	if [ ! -d "$OUT" ]; then
		echo "t6-deqp-images: no directory $OUT: the builder wrote no image, no SHA256SUMS and no COMMIT" >&2
		exit $brc
	fi
	if ! SEL=$("$BUILDER" nanopc_t6 --dry-run "$TABLE" "$OUT" "$@"); then
		echo "t6-deqp-images: the rows of $TABLE did not resolve after the build" >&2
		exit 2
	fi
	SEL=$(printf '%s\n' "$SEL" | cut -d' ' -f1)
	# keep the lines of the labels this call did not select; the lines of
	# the selected ones are replaced by this call's result.
	: > "$OUT/SHA256SUMS.new"
	if [ -f "$OUT/SHA256SUMS" ]; then
		while IFS= read -r line; do
			[ -n "$line" ] || continue
			k=${line#*  }
			k=${k%%/*}
			case " $(echo $SEL) " in *" $k "*) continue ;; esac
			printf '%s\n' "$line" >> "$OUT/SHA256SUMS.new"
		done < "$OUT/SHA256SUMS"
	fi
	for l in $SEL; do
		img=$OUT/$l/zephyr/zephyr.bin
		if ! grep -q "^$l rc=0 " "$OUT/$l.built" 2>/dev/null || [ ! -s "$img" ]; then
			echo "t6-deqp-images: $l is not listed in SHA256SUMS (no rc=0 build of this call with a non-empty image)" >&2
			continue
		fi
		(cd "$OUT" && sha256sum "$l/zephyr/zephyr.bin") >> "$OUT/SHA256SUMS.new"
	done
	mv "$OUT/SHA256SUMS.new" "$OUT/SHA256SUMS"
	COMMIT=$(git -C "$HERE/../.." rev-parse HEAD 2>/dev/null)
	if [ -n "$COMMIT" ]; then
		echo "$COMMIT" > "$OUT/COMMIT"
		echo "t6-deqp-images: wrote $OUT/SHA256SUMS ($(wc -l < "$OUT/SHA256SUMS") image(s)) and $OUT/COMMIT (${COMMIT:0:8})"
	else
		echo "t6-deqp-images: wrote $OUT/SHA256SUMS ($(wc -l < "$OUT/SHA256SUMS") image(s)); no COMMIT: $(cd "$HERE/../.." && pwd) has no git HEAD (preflight names the missing file)" >&2
	fi
	exit $brc
fi
shift
die() { echo "t6-deqp-images: --plan: $*" >&2; exit 2; }
[ $# -ge 2 ] || die "usage: $0 --plan <table> <img-dir> [LABEL...]"
TABLE=$1 OUT=$2
shift 2
for v in ZEPHYR_WS ZEPHYR_SDK_INSTALL_DIR DEQP_WORK; do
	if [ -z "${!v:-}" ]; then
		hint=
		if [ "$v" = DEQP_WORK ] && [ -n "${DEQP_STAGE1:-}" ]; then
			hint=" (DEQP_STAGE1 is set: the builder reads DEQP_WORK, not DEQP_STAGE1)"
		fi
		die "environment variable $v is not set$hint"
	fi
done
DEQP_MODULE=${DEQP_MODULE:-gles2}
case "$DEQP_MODULE" in
	gles2) ;;
	gles3) ;;
	*) die "DEQP_MODULE must be gles2 or gles3, not '$DEQP_MODULE'" ;;
esac
# the rows through the builder's own --dry-run: one resolver for both modes.
ROWS=$("$HERE/deqp-tree-images.sh" nanopc_t6 --dry-run "$TABLE" "$OUT" "$@") ||
	die "the rows of $TABLE did not resolve (the builder's message is above)"
for l in "$@"; do
	grep -qxF -- "$l" <<<"$(cut -d' ' -f1 <<<"$ROWS")" ||
		die "unknown row $l in $TABLE"
done
[ -n "$ROWS" ] || die "no rows selected in $TABLE"
REPO=$(cd "$HERE/../.." && pwd)
echo "t6-deqp-images: --plan: nothing is built. Rows of $TABLE, images under $OUT."
echo "t6-deqp-images: --plan: environment set: ZEPHYR_WS ZEPHYR_SDK_INSTALL_DIR DEQP_WORK${WEST_VENV:+ WEST_VENV} (values not shown), DEQP_MODULE=$DEQP_MODULE"
printf '%s\n' "$ROWS" | while IFS= read -r line; do
	l=${line%% *}
	rest=${line#"$l" }
	extra=
	if [[ $rest == *" ["*"]"* ]]; then
		extra=${rest##* [}
		extra=${extra%]}
		rest=${rest% [*}
	fi
	echo "$l: filter $rest"
	echo "  cmake -GNinja -S $REPO/driver/samples/zephyr/deqp -B $OUT/$l -DBOARD=nanopc_t6 -DYAKOGL_WERROR=ON -DWEST_PYTHON=<the python west runs with> -DZEPHYR_MODULES=\"\$($HERE/zephyr-modules.sh \"\$ZEPHYR_WS\")\" -DDEQP_SRC=\$DEQP_WORK/cts -DDEQP_BUILD=\$DEQP_WORK/build${extra:+ $extra} \"-DCONFIG_DEQP_CASE=\\\"$rest\\\"\""
	echo "  ninja -C $OUT/$l"
	echo "  image: $OUT/$l/zephyr/zephyr.bin  .built: $OUT/$l.built  log: $OUT/$l.log"
done
HEADSHA=$(git -C "$HERE/../.." rev-parse HEAD 2>/dev/null)
if [ -s "$OUT/COMMIT" ] && [ -n "$HEADSHA" ] && [ "$(head -n1 "$OUT/COMMIT")" != "$HEADSHA" ]; then
	echo "t6-deqp-images: --plan: a build would be refused (exit 2): $OUT/COMMIT is $(head -n1 "$OUT/COMMIT" | cut -c1-8), HEAD is ${HEADSHA:0:8}; use a fresh directory"
else
	echo "t6-deqp-images: --plan: a build would write $OUT/SHA256SUMS: replace the lines of $(printf '%s\n' "$ROWS" | cut -d' ' -f1 | tr '\n' ' ')and keep every other line; COMMIT ${HEADSHA:+${HEADSHA:0:8}}${HEADSHA:-none (no git HEAD)}"
fi
echo "t6-deqp-images: --plan: the builder also exports ZEPHYR_BASE=\$ZEPHYR_WS/zephyr, unsets DEQP_GL_CONFIG_NAME and refuses an existing $OUT/<LABEL>/ (never reused)."
[ "$DEQP_MODULE" = gles3 ] && echo "t6-deqp-images: --plan: after each image check-deqp-images.py runs with --gles3 (the context reports ES 3.0)."
exit 0
