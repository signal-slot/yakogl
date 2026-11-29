#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, NanoPC-T6 (RK3588, Mali-G610): one image per
# "# image <LABEL>:" block of a table. The builder is
# tools/cts/deqp-tree-images.sh (its header says the arguments and the
# environment); this name gives it the board nanopc_t6.
#
#   tools/cts/t6-deqp-images.sh [--dry-run] <table> <img-dir> [LABEL...]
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
# A build whose builder exited 0 (a refused build keeps its code and leaves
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
#
#   tools/cts/t6-deqp-images.sh --run [--unattended] [--dry-run] <table> <img-dir> <out-dir>
#
# --run runs the built images on the board, one row after the other: it is
# `TREE_IMAGE_DIR=<img-dir> tools/board.sh nanopc-t6 tree <table> <out-dir>`
# with the board, the console and the hand at the power switch taken from
# the environment, by name (--help lists the names; no value is printed or
# written anywhere). On the farm the console is a serial-over-network
# adapter that the lease names by host and port; it becomes the
# rfc2217://<host>:<port> form that the runner under board.sh
# (driver/tools/kexec-zephyr/nanopc-t6.sh) opens per row, one client at a
# time. A local tty stays possible (BOARD_UART or T6_UART). --unattended is
# for a run with nobody at the board's power switch (an agent's run; the
# board has no remote power control): no T6_HAND is needed, and a row whose
# board does not come back is recorded as incomplete in
# <out-dir>/INCOMPLETE.txt, with the rows left and the command that resumes.
# Self-test without a board: tools/cts/t6-deqp-run-selftest.sh.
HERE=$(cd "$(dirname "$0")" && pwd)
BUILDER=${T6_DEQP_BUILDER:-$HERE/deqp-tree-images.sh}
t6_usage() {
	cat <<'USAGE'
usage: tools/cts/t6-deqp-images.sh [--dry-run] <table> <img-dir> [LABEL...]
       tools/cts/t6-deqp-images.sh --plan <table> <img-dir> [LABEL...]
       tools/cts/t6-deqp-images.sh --run [--unattended] [--dry-run] <table> <img-dir> <out-dir>
       tools/cts/t6-deqp-images.sh --help

The first form builds one NanoPC-T6 Zephyr dEQP image per "# image <LABEL>:"
row of <table> (--dry-run: the rows only); --plan checks the build's
environment and prints its commands. The header of this script has both.

--run runs the built images on the board through
`tools/board.sh nanopc-t6 tree <table> <out-dir>` (TREE_IMAGE_DIR=<img-dir>).
<out-dir> must lie outside any git checkout. Everything else comes from the
environment; values are never printed and never written to a file.

  the board (ssh, user@host), the first that is set:
    BOARD_HOST
    RESOURCE_NANOPC_T6_SSH             the farm's lease of target:nanopc-t6
  the console (the board's debug UART, read only), the first that is set:
    BOARD_UART, T6_UART                a local tty, or rfc2217://<host>:<port>
    <P>_HOST and <P>_PORT              the farm's lease of the console
                                       (target:nanopc-t6-console), a serial
                                       adapter on the network, used as
                                       rfc2217://<host>:<port>. <P> is
                                       $T6_CONSOLE_LEASE if set, else
                                       RESOURCE_NANOPC_T6_CONSOLE, else
                                       RESOURCE_SERIAL_NANOPC_T6
    BOARD_SCREEN, T6_SCREEN            the HDMI capture unit, beside or
                                       instead of the console (board.sh)
  the hand at the power switch, one of:
    T6_HAND=<name>                     an attended run: the person who can
                                       cut the board's power
    --unattended, or T6_UNATTENDED=1   nobody is there (an agent's run)
  passed on to board.sh as they are: TREE_ROWS, T6_CRASH, BOARD_SSH_OPTS,
  T6_RUNNER and the rest of its environment.

--unattended needs no T6_HAND. The record of every row then says "hand at
the power switch: nobody (unattended run ...)". The adapter takes one client
at a time: nothing else may hold the console during the run.

When a row's board does not come back (a hang, or a reset that did not reach
Armbian: rc 5), a row is refused (rc 3) or the board stops answering, the
tree stops there. <out-dir>/INCOMPLETE.txt, printed as well, then names the
row, the reason, the rows left and the command that resumes (the same
command: rows with a finished run are skipped). The exit code is board.sh's.

--run --dry-run contacts no board: it names where the board, the console and
the hand come from, then prints board.sh's own dry run of the tree.

Self-tests without a board: tools/cts/t6-deqp-images-selftest.sh (build,
--plan), tools/cts/t6-deqp-run-selftest.sh (--run on a fake console).
USAGE
}
case "${1:-}" in -h | --help) t6_usage; exit 0 ;; esac
if [ "${1:-}" = --run ]; then
	shift
	rdie() { echo "t6-deqp-images: --run: $*" >&2; exit 2; }
	UNATT=0 RDRY=0
	case "${T6_UNATTENDED:-}" in
		'' | 0) ;;
		1) UNATT=1 ;;
		*) rdie "T6_UNATTENDED must be 1 (nobody at the power switch) or 0/unset" ;;
	esac
	while :; do
		case "${1:-}" in
			--unattended) UNATT=1 ;;
			--dry-run) RDRY=1 ;;
			-h | --help) t6_usage; exit 0 ;;
			-*) rdie "unknown option $1 (--help has the usage)" ;;
			*) break ;;
		esac
		shift
	done
	[ $# -eq 3 ] || rdie "usage: $0 --run [--unattended] [--dry-run] <table> <img-dir> <out-dir> (--help has the environment)"
	TABLE=$1 IMGDIR=$2 OUT=$3
	[ -f "$TABLE" ] || rdie "no table $TABLE"
	[ -d "$IMGDIR" ] || rdie "no image directory $IMGDIR (build it first: $0 <table> <img-dir>)"
	LABELS=$(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); print l }' "$TABLE")
	[ -n "$LABELS" ] || rdie "no '# image <LABEL>:' row in $TABLE"
	BOARD_SH=${T6_BOARD_SH:-$HERE/../board.sh}
	# the board
	if [ -n "${BOARD_HOST:-}" ]; then
		host_from=BOARD_HOST
	elif [ -n "${RESOURCE_NANOPC_T6_SSH:-}" ]; then
		BOARD_HOST=$RESOURCE_NANOPC_T6_SSH host_from=RESOURCE_NANOPC_T6_SSH
	else
		rdie "no board: set BOARD_HOST, or lease target:nanopc-t6 (RESOURCE_NANOPC_T6_SSH)"
	fi
	# the console
	uart_from=
	if [ -n "${BOARD_UART:-}" ]; then
		uart_from=BOARD_UART
	elif [ -n "${T6_UART:-}" ]; then
		BOARD_UART=$T6_UART uart_from=T6_UART
	else
		for p in ${T6_CONSOLE_LEASE:+"$T6_CONSOLE_LEASE"} RESOURCE_NANOPC_T6_CONSOLE RESOURCE_SERIAL_NANOPC_T6; do
			[[ $p =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || rdie "T6_CONSOLE_LEASE must be a variable name prefix (as RESOURCE_NANOPC_T6_CONSOLE)"
			h=${p}_HOST q=${p}_PORT
			if [ -n "${!h:-}" ] && [ -n "${!q:-}" ]; then
				[[ ${!q} =~ ^[0-9]+$ ]] || rdie "$q is not a port number"
				BOARD_UART=rfc2217://${!h}:${!q} uart_from="$h and $q"
				break
			fi
		done
	fi
	case "${BOARD_UART:-}" in
		rfc2217://*) uart_kind="an RFC 2217 serial adapter" ;;
		*) uart_kind="a local tty" ;;
	esac
	if [ -z "$uart_from" ] && [ -z "${BOARD_SCREEN:-}${T6_SCREEN:-}" ]; then
		rdie "no console: set BOARD_UART or T6_UART (a tty, or rfc2217://<host>:<port>), or lease target:nanopc-t6-console (RESOURCE_NANOPC_T6_CONSOLE_HOST and _PORT; another prefix: T6_CONSOLE_LEASE)"
	fi
	# the hand at the power switch
	if [ -n "${T6_HAND:-}" ]; then
		UNATT=0 hand_from="T6_HAND (an attended run)"
	elif [ "$UNATT" = 1 ]; then
		T6_HAND="nobody (unattended run: a board that does not come back is recorded as incomplete and waits for a power cycle)"
		hand_from="nobody (an unattended run)"
	else
		rdie "set T6_HAND=<the person at the board's power switch> for an attended run, or pass --unattended (T6_UNATTENDED=1) for a run with nobody there"
	fi
	export BOARD_HOST T6_HAND TREE_IMAGE_DIR=$IMGDIR
	[ -z "${BOARD_UART:-}" ] || export BOARD_UART
	# scrub: no line of this run names the board or the console's address
	# (a value under 4 characters is left alone: it would match everywhere)
	esc() { printf '%s' "$1" | sed 's/[][\.*^$/]/\\&/g'; }
	SCRUB=()
	uart_hp=${BOARD_UART:-}
	uart_hp=${uart_hp#rfc2217://}
	uart_h=
	[ "$uart_hp" = "${BOARD_UART:-}" ] || uart_h=${uart_hp%:*}
	for pair in "${BOARD_UART:-}|<BOARD_UART>" "$uart_hp|<BOARD_UART>" "$uart_h|<uart-host>" "$BOARD_HOST|<BOARD_HOST>" "${BOARD_HOST#*@}|<board-host>"; do
		v=${pair%%|*}
		[ ${#v} -ge 4 ] || continue
		SCRUB+=(-e "s/$(esc "$v")/${pair#*|}/g")
	done
	scrub() { if [ ${#SCRUB[@]} -gt 0 ]; then sed -u "${SCRUB[@]}"; else cat; fi; }
	resume="$0 --run$([ "$UNATT" = 1 ] && echo " --unattended") $TABLE $IMGDIR $OUT"
	echo "t6-deqp-images: --run: $(printf '%s\n' "$LABELS" | grep -c .) rows of $TABLE, images under $IMGDIR, records under $OUT"
	echo "t6-deqp-images: --run: the board from $host_from; the console from ${uart_from:-no UART (the screen only)}${uart_from:+, $uart_kind}; the hand at the power switch: $hand_from (values not shown)"
	if [ "$RDRY" = 1 ]; then
		echo "t6-deqp-images: --run: --dry-run: no board is contacted; board.sh's own dry run of the tree follows"
		"$BOARD_SH" --dry-run nanopc-t6 tree "$TABLE" "$OUT" 2>&1 < /dev/null | scrub
		exit "${PIPESTATUS[0]}"
	fi
	CAP=$(mktemp "${TMPDIR:-/tmp}/t6run.XXXXXX") || rdie "mktemp failed"
	trap 'rm -f "$CAP"' EXIT
	"$BOARD_SH" nanopc-t6 tree "$TABLE" "$OUT" 2>&1 < /dev/null | scrub | tee "$CAP"
	rc=${PIPESTATUS[0]}
	# a row with a finished run: board.sh's run directory
	# <date>-<time>-<LABEL>-<sha8> with its INDEX.txt
	has_run() { compgen -G "$OUT/[0-9]*-[0-9]*-$1-[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]/INDEX.txt" > /dev/null; }
	if [ "$rc" = 0 ]; then
		norun=
		for l in $LABELS; do has_run "$l" || norun+=" $l"; done
		rm -f "$OUT/INCOMPLETE.txt"
		if [ -n "$norun" ]; then
			echo "t6-deqp-images: --run: the tree ended (rc 0); rows without a run (not built, or outside TREE_ROWS):$norun"
		else
			echo "t6-deqp-images: --run: the tree is complete: every row of $TABLE has a run under $OUT"
		fi
		exit 0
	fi
	# the row the tree stopped at: board.sh's last "=== <LABEL> rc=<N>" line
	stop=$(sed -n 's/^=== \([A-Za-z0-9_-]*\) rc=[0-9]* .*/\1/p' "$CAP" | tail -n 1)
	case "$rc" in
		5) why="incomplete (hang or reset): the board did not come back into Armbian within the runner's bound. Nobody was asked to cut its power; it stays where the image left it until a person power-cycles it" ;;
		3) why="refused before anything changed on the board (the runner's reason is above and in the row's kexec.log)" ;;
		*) why="board.sh ended with rc $rc (the board stopped answering, or a host failure; its message is above)" ;;
	esac
	if grep -qi 'busy' "$CAP"; then
		why+=". The output says 'busy': the console adapter takes one client at a time, and another one holds it"
	fi
	left=
	for l in $LABELS; do
		[ "$l" = "$stop" ] && continue
		has_run "$l" || left+=" $l"
	done
	mkdir -p "$OUT" 2>/dev/null
	{
		echo "NanoPC-T6 tree stopped: $(date '+%F %T')"
		echo "table: $TABLE"
		echo "hand at the power switch: $([ "$UNATT" = 1 ] && echo "nobody (unattended run)" || echo "T6_HAND (attended run)")"
		echo "board.sh rc: $rc"
		echo "stopped at row: ${stop:-none (before the first row ran)}"
		echo "reason: $why"
		echo "rows left (no run yet):${left:- none}"
		echo "to resume:"
		if [ "$rc" = 5 ]; then
			echo "  1. a person power-cycles the board; wait until it is back in Armbian and answers ssh"
		else
			echo "  1. remove the cause named above (the board in Armbian and answering ssh, the console free)"
		fi
		if [ -n "$stop" ] && has_run "$stop"; then
			echo "  2. row $stop has a run directory, its record of this stop. It counts as run and is skipped; to run it again, move that directory out of $OUT first"
		else
			echo "  2. nothing to move: the stopped row left no finished run and is run again"
		fi
		echo "  3. the same command (rows with a finished run are skipped): $resume"
	} > "$OUT/INCOMPLETE.txt" || echo "t6-deqp-images: --run: could not write $OUT/INCOMPLETE.txt" >&2
	echo "t6-deqp-images: --run: the tree stopped (rc $rc). $OUT/INCOMPLETE.txt:"
	sed 's/^/  /' "$OUT/INCOMPLETE.txt" 2>/dev/null
	exit "$rc"
fi
if [ "${1:-}" = --dry-run ]; then
	exec "$BUILDER" nanopc_t6 "$@"
fi
if [ "${1:-}" != --plan ]; then
	# images of two commits never mix: an <img-dir> whose COMMIT names
	# another commit than this checkout's HEAD is refused before building.
	HEADSHA=$(git -C "$HERE/../.." rev-parse HEAD 2>/dev/null)
	if [ $# -ge 2 ] && [ -n "$HEADSHA" ] && [ -s "$2/COMMIT" ] &&
		[ "$(head -n1 "$2/COMMIT")" != "$HEADSHA" ]; then
		echo "t6-deqp-images: $2/COMMIT is $(head -n1 "$2/COMMIT" | cut -c1-8), this checkout is ${HEADSHA:0:8}: use a fresh directory, images of two commits must not mix" >&2
		exit 2
	fi
	"$BUILDER" nanopc_t6 "$@" || exit $?
	# the builder exited 0 (a row may still have failed: its .built says
	# so): resolve this call's labels through the builder's own --dry-run,
	# one resolver as for --plan, and write the two files.
	[ $# -ge 2 ] || exit 0
	TABLE=$1 OUT=$2
	shift 2
	if [ ! -d "$OUT" ]; then
		echo "t6-deqp-images: no directory $OUT: the builder wrote no image, no SHA256SUMS and no COMMIT" >&2
		exit 0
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
	exit 0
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
	printf '%s\n' "$ROWS" | cut -d' ' -f1 | grep -qxF -- "$l" ||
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
	echo "  cmake -GNinja -S $REPO/driver/samples/zephyr/deqp -B $OUT/$l -DBOARD=nanopc_t6 -DYAKOGL_WERROR=ON -DZEPHYR_MODULES=\"\$($HERE/zephyr-modules.sh \"\$ZEPHYR_WS\")\" -DDEQP_SRC=\$DEQP_WORK/cts -DDEQP_BUILD=\$DEQP_WORK/build${extra:+ $extra} \"-DCONFIG_DEQP_CASE=\\\"$rest\\\"\""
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
