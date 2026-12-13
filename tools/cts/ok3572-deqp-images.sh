#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, Forlinx OK3572-C (RK3572, Mali-G310): one image
# per "# image <LABEL>:" block of a table (tools/cts/mali-gles2-tree.txt, the
# NanoPC-T6's rows, which the Verdin iMX95's G310 runs too). The builder is
# tools/cts/deqp-tree-images.sh (its header says the arguments, the
# environment and what the run script provides); this name gives it the
# board ok3572_c. Stage 1 is
# `tools/cts/deps-env.sh --build DEQP_WORK --board ok3572_c`.
#
#   tools/cts/ok3572-deqp-images.sh [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
#   tools/cts/ok3572-deqp-images.sh --run [--dry-run] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]
#   tools/cts/ok3572-deqp-images.sh --merge <out.tsv> <records-dir>...
#   tools/cts/ok3572-deqp-images.sh --help
#
# The slice of a run: tools/cts/ok3572-tree-slice.py (its header). No board,
# no toolchain: tools/cts/ok3572-tree-selftest.sh.
HERE=$(cd "$(dirname "$0")" && pwd)
BUILDER=${OK3572_DEQP_BUILDER:-$HERE/deqp-tree-images.sh}
# ---- --run: the tree on the board, one U-Boot cycle per row -------------------
#
#   tools/cts/ok3572-deqp-images.sh --run [--dry-run] <table> <img-dir> [<out-dir>]
#
# --run runs the images of <img-dir> (built by this script from <table>:
# <img-dir>/<LABEL>/zephyr/zephyr.bin) on the OK3572-C, one row after the
# other, each one `tools/board.sh ok3572-c run <image> <out-dir> <LABEL>`:
# the image staged on /userdata, read back, Linux's reboot, the typed
# one-shot at U-Boot's prompt (go, or reset), the image's run, Linux back
# from a new boot, the staged file removed (board.sh's header; every limit of
# that route is board.sh's own: only /userdata is written, nothing is stored
# in U-Boot's environment, every path ends in go or reset). The rows are the
# builder's own --dry-run of <table>, in the table's order. <out-dir> is the
# tree's record directory, default $OK3572_RECORDS, else
# records/ok3572-c/<table's name without .txt> of this checkout (gitignored);
# each row's run directory in it is board.sh's
# <YYYYMMDD-HHMM>-<LABEL>-<sha8> (sha8: the image's sha256). Any other
# directory must lie outside every checkout, or be one git ignores (the
# record holds the board's console). It is resumable: a row whose run
# directory for the same image has an INDEX.txt is skipped, so the same
# command after a stop goes on from the first row not yet run. A row with no
# image (not built) is named and left. --dry-run passes board.sh's --dry-run
# per row (nothing touches the board, nothing is written). Everything comes
# from the environment, by name; no value is printed or written:
#
#   The board: BOARD_HOST (user@host), else RESOURCE_OK3572_C_SSH, the lease
#   of resource:ok3572-c.
#   The console: BOARD_UART, as board.sh takes it: host:port of the
#   console's bridge (raw TCP) or a local device (the helper types the
#   route itself, unattended), or file:<path> when the farm's serial server
#   holds the bridge (docs/notes/ok3572-c-uboot-route.md, "When the farm's
#   serial server holds the bridge"): then each row waits for the session
#   agent to stop the autoboot and type that row's <run-dir>/typed-lines.txt
#   through the server, and to append the console to the file; this script
#   names each row's run directory as the row starts. Without BOARD_UART:
#   exit 2.
#
# After every row tools/cts/ok3572_tree_row.py reads the row's console
# (console.txt) and writes <run-dir>/console-row.txt, the header and one line
# "<label> <status> <seconds> <P/F/NS/W> <exit line>"; the statuses are
# t6-console-row.py's: done (the image's own PSCI reset), reset (WDT0, a fatal
# error, the board starting again before the end), hang, noboot (no line of
# the image), console-lost (the board came back into Linux, meta.txt back=1,
# and the capture has no start or no end: U-Boot not stopped, board.sh's
# no_prompt, is one). At the end <out-dir>/console-rows.tsv holds one such
# line per row of <out-dir>/tree.txt with a run directory (its newest), and
# one line is printed: "ok3572-deqp-images: --run: console: N of M rows:
# done D, reset R, hang H, console-lost X, noboot B, not run L".
#
# board.sh's exit code per row: 0 (done) and 4 (its verdict is not done: a
# dEQP row that failed cases, a prompt not reached) go on to the next row;
# any other stops the tree at that row: 5 (Linux did not come back from a new
# boot: NEEDS-PERSON, nothing more is sent to the board), 3 (refused before
# the reboot: the console busy, the board not answering), 2 (refused: usage,
# a leftover stage). <out-dir>/INCOMPLETE.txt then says at which row and why,
# the rows incomplete (run, the board not back: their run directories) and
# the rows left, and the command that resumes; the same lines go to stdout and
# the exit code is board.sh's. A row recorded incomplete is skipped by the
# resume (it has its INDEX.txt): to run it again, move its run directory out
# of <out-dir> first. A tree that ends with no incomplete row and no row left
# removes INCOMPLETE.txt and prints "the tree is complete" (exit 0); one that
# went through every row but left some unfinished (no image, or recorded
# incomplete) writes INCOMPLETE.txt and exits 1. Every
# board.sh line is also kept in <out-dir>/run-<date>.log. OK3572_BOARD_SH
# replaces tools/board.sh and OK3572_DEQP_BUILDER the builder (the self-test's
# seams).
#
# Rerunning only some rows (use a new <out-dir>: a row with an INDEX.txt there
# is skipped):
#   --rows FILE            the rows named in FILE: one label per line, the
#                          first field of a line (a console-rows.tsv works);
#                          blank lines, # lines and the header 'label' are
#                          ignored. A label that is not a row of the table: exit 2.
#   --rerun-lost-of DIR    the rows with status console-lost or noboot in
#                          DIR/console-rows.tsv (an earlier records
#                          directory); none: exit 2.
#
# Merging a rerun into the earlier run's per-case results:
#   tools/cts/ok3572-deqp-images.sh --merge <out.tsv> <earlier-records-dir> <rerun-dir>...
# is t6-console-row.py's --merge through ok3572_tree_row.py (the OK3572-C's
# lines). The slice of the records: tools/cts/ok3572-tree-slice.py.
OK_TAG="ok3572-deqp-images: --run:"

ok_run() {
	local dry=0 a pos=() table img out repo p log rc=0 rowsf= lostof= want=() prev= labels=() lab im st rd n
	for a in "$@"; do
		case "$prev" in
		--rows) rowsf=$a; prev=; continue ;;
		--rerun-lost-of) lostof=$a; prev=; continue ;;
		esac
		case "$a" in
		--dry-run) dry=1 ;;
		--rows | --rerun-lost-of) prev=$a ;;
		-*) echo "$OK_TAG unknown option $a" >&2; return 2 ;;
		*) pos+=("$a") ;;
		esac
	done
	rdie() { echo "$OK_TAG $*" >&2; exit 2; }
	[ -z "$prev" ] || rdie "$prev needs an argument"
	[ -z "$rowsf" ] || [ -z "$lostof" ] || rdie "--rows and --rerun-lost-of are two ways to name the rows: give one"
	repo=$(cd "$HERE/../.." && pwd)
	if [ ${#pos[@]} = 2 ]; then
		p=${pos[0]##*/}
		pos+=("${OK3572_RECORDS:-$repo/records/ok3572-c/${p%.txt}}")
	fi
	[ ${#pos[@]} = 3 ] || rdie "usage: $0 --run [--dry-run] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]"
	table=${pos[0]} img=${pos[1]} out=${pos[2]}
	[ -f "$table" ] || rdie "no table $table"
	[ -d "$img" ] || rdie "no image directory $img (build it first: $0 $table $img)"
	# the rows: the builder's own resolver, in the table's order
	mapfile -t labels < <("$BUILDER" ok3572_c --dry-run "$table" "$img" | cut -d' ' -f1)
	[ ${#labels[@]} != 0 ] || rdie "no row of $table resolved (the builder's message is above)"
	if [ -n "$rowsf" ]; then
		[ -f "$rowsf" ] || rdie "no row list $rowsf"
		mapfile -t want < <(sed -e 's/\r$//' "$rowsf" | awk 'NF && $1 !~ /^#/ && $1 != "label" {print $1}')
		[ ${#want[@]} != 0 ] || rdie "no row named in $rowsf"
	elif [ -n "$lostof" ]; then
		[ -f "$lostof/console-rows.tsv" ] || rdie "no $lostof/console-rows.tsv (the earlier run's verdicts)"
		mapfile -t want < <(awk -F'\t' 'NR > 1 && ($2 == "console-lost" || $2 == "noboot") {print $1}' "$lostof/console-rows.tsv")
		[ ${#want[@]} != 0 ] || rdie "$lostof/console-rows.tsv has no console-lost or noboot row: nothing to rerun"
	fi
	if [ -n "$rowsf$lostof" ]; then
		for a in "${want[@]}"; do
			grep -qxF -- "$a" <<<"$(printf '%s\n' "${labels[@]}")" || rdie "row $a is not a row of $table"
		done
		local cutl=()
		for lab in "${labels[@]}"; do
			grep -qxF -- "$lab" <<<"$(printf '%s\n' "${want[@]}")" && cutl+=("$lab")
		done
		labels=("${cutl[@]}")
		echo "$OK_TAG only ${#labels[@]} row(s): ${labels[*]}"
	fi
	# the record directory: outside any checkout, or ignored by it (records/)
	p=$out
	while [ ! -d "$p" ]; do p=$(dirname "$p"); done
	if [ "$(git -C "$p" rev-parse --is-inside-work-tree 2>/dev/null)" = true ] &&
		! git -C "$p" check-ignore -q -- "$(realpath -m "$out")" 2>/dev/null; then
		rdie "$out is inside a git checkout and not ignored by it: the record holds the board's console, which is never committed; use records/ok3572-c (the default) or a directory outside it"
	fi
	# the board
	if [ -z "${BOARD_HOST:-}" ] && [ -n "${RESOURCE_OK3572_C_SSH:-}" ]; then
		export BOARD_HOST=$RESOURCE_OK3572_C_SSH
		echo "$OK_TAG board: RESOURCE_OK3572_C_SSH (the lease; value not shown)"
	fi
	[ -n "${BOARD_HOST:-}" ] || rdie "no board: set BOARD_HOST, or lease resource:ok3572-c (RESOURCE_OK3572_C_SSH)"
	# the console
	local filemode=0
	case "${BOARD_UART:-}" in
	'') rdie "no console: set BOARD_UART (host:port of the console's bridge, a local device, or file:<path> when the farm's serial server holds the bridge)" ;;
	file:?*) filemode=1; echo "$OK_TAG console: BOARD_UART=file:... (the farm's serial server holds the bridge: the session agent stops the autoboot and types each row's typed-lines.txt; value not shown)" ;;
	*) echo "$OK_TAG console: BOARD_UART (the helper types the route itself; value not shown)" ;;
	esac
	local bsh=${OK3572_BOARD_SH:-$repo/tools/board.sh}
	local resume="$0 --run${rowsf:+ --rows $rowsf}${lostof:+ --rerun-lost-of $lostof} $table $img $out"
	if [ "$dry" = 1 ]; then
		for lab in "${labels[@]}"; do
			im=$img/$lab/zephyr/zephyr.bin
			if [ ! -s "$im" ]; then echo "$OK_TAG dry run: $lab: no image $im (not built): left"; continue; fi
			st=$(ok_row_state "$out" "$lab" "$im")
			case "$st" in
			done | incomplete*) echo "$OK_TAG dry run: $lab: has its record (${st%% *}): skipped"; continue ;;
			esac
			echo "$OK_TAG dry run: $lab: bash $bsh --dry-run ok3572-c run $im $out $lab"
			bash "$bsh" --dry-run ok3572-c run "$im" "$out" "$lab" || return $?
		done
		return 0
	fi
	mkdir -p "$out" || rdie "cannot create $out"
	log=$out/run-$(date +%Y%m%d-%H%M%S).log
	: > "$log" || rdie "cannot write $log"
	# tree.txt: the rows of this tree, one "<label>\t<image>" line each
	for lab in "${labels[@]}"; do printf '%s\t%s\n' "$lab" "$img/$lab/zephyr/zephyr.bin"; done > "$out/tree.txt"
	echo "$OK_TAG tree of $table (${#labels[@]} rows), images $img, record $out (board.sh's lines also in $log)"
	n=0
	for lab in "${labels[@]}"; do
		n=$((n + 1))
		im=$img/$lab/zephyr/zephyr.bin
		if [ ! -s "$im" ]; then echo "$OK_TAG $lab: no image $im (not built): left"; continue; fi
		st=$(ok_row_state "$out" "$lab" "$im")
		case "$st" in
		done | incomplete*) echo "$OK_TAG $lab: has its record (${st%% *}): skipped"; continue ;;
		esac
		echo "=== $lab ($n of ${#labels[@]}) $(date '+%F %T')" | tee -a "$log"
		[ "$filemode" = 0 ] || echo "$OK_TAG $lab: file mode: type the lines of $out/<the new run directory of $lab>/typed-lines.txt when board.sh names them"
		rc=0
		bash "$bsh" ok3572-c run "$im" "$out" "$lab" < /dev/null 2>&1 | tee -a "$log"
		rc=${PIPESTATUS[0]}
		echo "=== $lab rc=$rc $(date '+%F %T')" | tee -a "$log"
		rd=$(ok_row_dir "$out" "$lab") && ok_row_classify "$rd" "$lab"
		case "$rc" in 0 | 4) rc=0 ;; *) break ;; esac
	done
	ok_console_rows "$out"
	ok_stop_report "$rc" "$out" "$log" "$resume"
}

# ok_row_dir OUT LABEL: the newest run directory of LABEL in OUT, if any
ok_row_dir() {
	local d
	while IFS= read -r d; do
		d=${d%/}
		[[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-(.+)-[0-9a-f]{8}(\..*)?$ ]] && [ "${BASH_REMATCH[1]}" = "$2" ] && { echo "$d"; return 0; }
	done < <(ls -1dt "$1"/*/ 2>/dev/null)
	return 1
}

# ok_row_classify RUNDIR LABEL: RUNDIR/console-row.txt
ok_row_classify() {
	local rd=$1 lab=$2 back= c tmp
	grep -qx 'back=1' "$rd/meta.txt" 2>/dev/null && [ "$(sed -n 's/^rc_cycle=//p' "$rd/meta.txt" | tail -1)" != 5 ] && back=--back
	tmp=$(mktemp "$rd/.console-row.XXXXXX") || return 1
	python3 -I "$HERE/ok3572_tree_row.py" --header > "$tmp"
	c=
	[ -f "$rd/console.txt" ] && c=$rd/console.txt
	[ -z "$c" ] && [ -f "$rd/console.raw" ] && c=$rd/console.raw
	if [ -n "$c" ]; then
		python3 -I "$HERE/ok3572_tree_row.py" --label "$lab" ${back:+$back} "$c" >> "$tmp"
	elif [ -n "$back" ]; then
		printf '%s\tconsole-lost\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	else
		printf '%s\tnoboot\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	fi
	mv "$tmp" "$rd/console-row.txt"
}

# ok_row_state OUT LABEL IMAGE: done | incomplete <dir> | left
ok_row_state() {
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

# ok_console_rows OUT: OUT/console-rows.tsv and the one-line count
ok_console_rows() {
	local out=$1 lab _i rd n=0 m=0 nd=0 nr=0 nh=0 nb=0 nl=0 nc=0 st
	[ -f "$out/tree.txt" ] || return 0
	python3 -I "$HERE/ok3572_tree_row.py" --header > "$out/console-rows.tsv"
	while IFS=$'\t' read -r lab _i; do
		m=$((m + 1))
		if ! rd=$(ok_row_dir "$out" "$lab"); then nl=$((nl + 1)); continue; fi
		[ -f "$rd/console-row.txt" ] || ok_row_classify "$rd" "$lab"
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
	echo "$OK_TAG console: $n of $m rows: done $nd, reset $nr, hang $nh, console-lost $nc, noboot $nb, not run $nl ($out/console-rows.tsv)"
}

# ok_stop_report RC OUT LOG RESUME: INCOMPLETE.txt and the stop's lines
ok_stop_report() {
	local rc=$1 out=$2 log=$3 resume=$4 lab im st left=() inc=() last why
	while IFS=$'\t' read -r lab im; do
		st=$(ok_row_state "$out" "$lab" "$im")
		case "$st" in
		done) ;;
		incomplete*) inc+=("$lab ${st#incomplete }") ;;
		*) left+=("$lab") ;;
		esac
	done < "$out/tree.txt"
	if [ "$rc" = 0 ] && [ ${#inc[@]} = 0 ] && [ ${#left[@]} = 0 ]; then
		rm -f "$out/INCOMPLETE.txt"
		echo "$OK_TAG the tree is complete: every row of $out/tree.txt has its record"
		return 0
	fi
	last=$(grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | tail -1 | awk '{print $2, $3}')
	case "$rc" in
	0) why="the tree ended, with rows left (no image) or recorded incomplete" ;;
	5) why="NEEDS-PERSON: Linux did not come back from a new boot after the row (board.sh rc 5); nothing more was sent to the board; it needs its power switched (a person at the carrier's switch, or the farm's power unit for the board) and ssh answering before resuming" ;;
	3) why="a row was refused before its reboot (nothing staged or changed on the board for it): the console busy (its bridge takes one client) or the board not answering; see the row's lines in $log" ;;
	2) why="board.sh refused the row (rc 2: usage, the image, or a leftover stage on /userdata); see $log" ;;
	*) why="board.sh ended with rc $rc (see $log)" ;;
	esac
	{
		echo "ok3572-deqp-images --run: INCOMPLETE $(date '+%F %T')"
		echo "stopped: rc $rc${last:+ at ${last% *} (${last#* })}: $why"
		echo "incomplete (run, the board not back: recorded, skipped by a resume; move the directory out of $out to run the row again): ${#inc[@]}"
		for st in ${inc[@]+"${inc[@]}"}; do echo "  ${st%% *} ${st#* }"; done
		echo "left (no finished run): ${#left[@]}${left[*]:+: ${left[*]}}"
		echo "resume: $resume"
		echo "  (the same environment by name: BOARD_HOST or the lease, BOARD_UART)"
	} > "$out/INCOMPLETE.txt"
	sed "s/^/$OK_TAG /" "$out/INCOMPLETE.txt"
	# every row was tried and none stopped the tree, but some are not
	# finished (no image, or recorded incomplete): not a whole tree
	[ "$rc" != 0 ] || return 1
	return "$rc"
}

case "${1:-}" in
--help | -h)
	sed -n '/^# Stage 2 of dEQP/,/^HERE=/p' "$0" | sed '$d; s/^# \{0,1\}//'
	sed -n '/^# ---- --run:/,/^OK_TAG=/p' "$0" | sed '1d; $d; s/^# \{0,1\}//'
	exit 0
	;;
--run)
	shift
	ok_run "$@"
	exit $?
	;;
--merge)
	shift
	[ $# -ge 2 ] || { echo "usage: $0 --merge <out.tsv> <earlier-records-dir> [<rerun-dir>...]" >&2; exit 2; }
	exec python3 -I "$HERE/ok3572_tree_row.py" --merge "$@"
	;;
esac
exec "$BUILDER" ok3572_c "$@"
